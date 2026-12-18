//! 菜单栏 / 系统托盘：图标、金额文字，以及点击后在图标旁弹出的面板窗口。

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, Rect, WebviewWindow};
use xintiao_core::{CivilDate, user_profile::{AmountBasis, UserProfile}};

pub const TRAY_ID: &str = "xintiao";
pub const PANEL_LABEL: &str = "panel";
pub const MAIN_LABEL: &str = "main";

#[derive(Default)]
pub struct PanelState {
    pinned: AtomicBool,
    opening: AtomicBool,
    authenticating: AtomicBool,
    render_revision: AtomicU64,
}

#[derive(Debug, PartialEq, Eq)]
enum TrayAction { Hide, PlaceAndShow, Raise }

#[derive(Debug, PartialEq, Eq)]
enum LeftClickAction { TogglePanel, ToggleBlur }

fn left_click_action(option_pressed: bool) -> LeftClickAction {
    if option_pressed { LeftClickAction::ToggleBlur } else { LeftClickAction::TogglePanel }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClockMenu { Unavailable, ClockIn, ClockOut, Completed }

fn clock_menu(profile: Option<&UserProfile>, today: CivilDate) -> ClockMenu {
    let Some(profile) = profile else { return ClockMenu::Unavailable };
    let entries = profile.clock_entries.as_deref().unwrap_or(&[]);
    if entries.iter().any(|entry| entry.ended_at.is_none()) {
        ClockMenu::ClockOut
    } else if profile.clock_recording_enabled != Some(true) {
        ClockMenu::Unavailable
    } else if entries.iter().any(|entry| entry.work_date == today) {
        ClockMenu::Completed
    } else {
        ClockMenu::ClockIn
    }
}

struct TrayMenu {
    revision: Mutex<u64>,
    logo: Image<'static>,
    blurred: CheckMenuItem<tauri::Wry>,
    clock_in: MenuItem<tauri::Wry>,
    clock_out: MenuItem<tauri::Wry>,
    gross: CheckMenuItem<tauri::Wry>,
    net: CheckMenuItem<tauri::Wry>,
    housing: CheckMenuItem<tauri::Wry>,
}

impl PanelState {
    pub fn is_pinned(&self) -> bool { self.pinned.load(Ordering::SeqCst) }
    pub fn set_pinned(&self, pinned: bool) { self.pinned.store(pinned, Ordering::SeqCst); }
    pub fn should_hide_on_blur(&self) -> bool {
        !self.is_pinned() && !self.authenticating.load(Ordering::SeqCst)
    }
    pub fn set_authenticating(&self, value: bool) { self.authenticating.store(value, Ordering::SeqCst); }
    fn accept_render_revision(&self, revision: u64) -> bool {
        revision >= self.render_revision.fetch_max(revision, Ordering::SeqCst)
    }
    fn tray_action(&self, visible: bool) -> TrayAction {
        if self.is_pinned() { TrayAction::Raise }
        else if visible { TrayAction::Hide }
        else { TrayAction::PlaceAndShow }
    }
}

pub fn build(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let logo = Image::from_bytes(include_bytes!("../icons/32x32.png"))?;
    let blurred = CheckMenuItem::with_id(app, "blur", "隐藏金额", true, false, None::<&str>)?;
    let clock_in = MenuItem::with_id(app, "clock-in", "上班打卡", false, None::<&str>)?;
    let clock_out = MenuItem::with_id(app, "clock-out", "下班打卡", false, None::<&str>)?;
    let gross = CheckMenuItem::with_id(app, "basis-gross", "税前", true, false, None::<&str>)?;
    let net = CheckMenuItem::with_id(app, "basis-net", "到手", true, false, None::<&str>)?;
    let housing = CheckMenuItem::with_id(app, "basis-housing", "含公积金", true, false, None::<&str>)?;
    let basis = Submenu::with_items(app, "金额口径", true, &[&gross, &net, &housing])?;
    let main = MenuItem::with_id(app, "main", "打开主窗口", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "设置…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出薪跳", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let separator2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&blurred, &clock_in, &clock_out, &basis, &separator, &main, &settings, &separator2, &quit])?;
    app.manage(TrayMenu { revision: Mutex::new(0), logo: logo.clone(), blurred, clock_in, clock_out, gross, net, housing });
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(logo)
        .icon_as_template(false)
        .tooltip("薪跳")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let app = app.clone();
            let id = event.id().as_ref().to_string();
            std::thread::spawn(move || {
                if let Err(error) = menu_action(&app, &id) {
                    show_error(&app, &error);
                }
                let view = app.state::<crate::AppState>().lock().view();
                if let Err(error) = sync_menu(&app, &view) {
                    eprintln!("更新菜单栏菜单失败：{error}");
                }
            });
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } =
                event
            {
                #[cfg(target_os = "macos")]
                let option = objc2_app_kit::NSEvent::modifierFlags_class().contains(objc2_app_kit::NSEventModifierFlags::Option);
                #[cfg(not(target_os = "macos"))]
                let option = false;
                match left_click_action(option) {
                    LeftClickAction::TogglePanel => toggle_panel(tray.app_handle(), rect),
                    LeftClickAction::ToggleBlur => {
                        let app = tray.app_handle().clone();
                        std::thread::spawn(move || {
                            if let Err(error) = menu_action(&app, "blur") { show_error(&app, &error); }
                        });
                    }
                }
            }
        })
        .build(app)
}

pub fn sync_menu(app: &AppHandle, view: &crate::model::AppView) -> tauri::Result<()> {
    let app_handle = app.clone();
    let view = view.clone();
    app.run_on_main_thread(move || {
        if let Err(error) = apply_menu(&app_handle, &view) {
            eprintln!("更新菜单栏菜单失败：{error}");
        }
    })
}

fn apply_menu(app: &AppHandle, view: &crate::model::AppView) -> tauri::Result<()> {
    let Some(menu) = app.try_state::<TrayMenu>() else { return Ok(()) };
    let mut revision = menu.revision.lock().unwrap_or_else(|error| error.into_inner());
    if view.revision < *revision { return Ok(()) }
    let clock = clock_menu(view.profile.as_ref(), view.tick.today);
    menu.blurred.set_checked(view.settings.blurred)?;
    menu.gross.set_checked(view.settings.basis == AmountBasis::Gross)?;
    menu.net.set_checked(view.settings.basis == AmountBasis::NetCash)?;
    menu.housing.set_checked(view.settings.basis == AmountBasis::NetWithHousingFund)?;
    menu.clock_in.set_text(if clock == ClockMenu::Completed { "今日已打卡" } else { "上班打卡" })?;
    menu.clock_in.set_enabled(clock == ClockMenu::ClockIn)?;
    menu.clock_out.set_enabled(clock == ClockMenu::ClockOut)?;
    *revision = view.revision;
    Ok(())
}

pub(crate) fn menu_action(app: &AppHandle, id: &str) -> Result<(), String> {
    match id {
        "blur" => {
            let view = app.state::<crate::AppState>().lock().view();
            crate::apply_settings(app, crate::settings::SettingsPatch {
                blurred: Some(!view.settings.blurred),
                expected_blur_generation: Some(view.privacy_generation),
                ..Default::default()
            })?;
        }
        "basis-gross" | "basis-net" | "basis-housing" => {
            let basis = match id {
                "basis-gross" => AmountBasis::Gross,
                "basis-net" => AmountBasis::NetCash,
                _ => AmountBasis::NetWithHousingFund,
            };
            let mut tabs = app.state::<crate::AppState>().lock().settings.basis_tabs.clone();
            if !tabs.contains(&basis) { tabs.push(basis); }
            crate::apply_settings(app, crate::settings::SettingsPatch { basis: Some(basis), basis_tabs: Some(tabs), ..Default::default() })?;
        }
        "clock-in" | "clock-out" => {
            let state = app.state::<crate::AppState>();
            let mut model = state.lock();
            let view = model.view();
            let choice = clock_menu(view.profile.as_ref(), view.tick.today);
            let action = match (id, choice) {
                ("clock-in", ClockMenu::ClockIn) => crate::clock::Action::In,
                ("clock-out", ClockMenu::ClockOut) => crate::clock::Action::Out,
                _ => return Err("打卡状态已变化，请重新打开菜单核对。".into()),
            };
            let notice = model.clock(action, None)?;
            crate::broadcast(app, &mut model)?;
            drop(model);
            if let Some(notice) = notice {
                use tauri_plugin_dialog::DialogExt;
                app.dialog().message(notice).title("薪跳打卡").show(|_| {});
            }
        }
        "main" => crate::open_main(app, false)?,
        "settings" => crate::open_main(app, true)?,
        "quit" => app.exit(0),
        _ => return Err("未知的菜单操作。".into()),
    }
    Ok(())
}

pub fn toggle_from_shortcut(app: &AppHandle) -> Result<(), String> {
    let tray = app.tray_by_id(TRAY_ID).ok_or("菜单栏图标不可用，无法打开面板。")?;
    let rect = tray.rect().map_err(|error| format!("无法获取菜单栏位置：{error}"))?
        .ok_or("无法获取菜单栏位置，请点击菜单栏图标打开面板。")?;
    toggle_panel(app, rect);
    Ok(())
}

/// 更新托盘上的文字和图标。Windows 托盘不能显示文字，改写到悬停提示里。
pub fn render(app: &AppHandle, text: Option<&str>, shows_icon: bool, revision: u64) -> tauri::Result<()> {
    let app_handle = app.clone();
    let text = text.map(str::to_owned);
    app.run_on_main_thread(move || {
        if !app_handle.state::<PanelState>().accept_render_revision(revision) { return; }
        if let Err(error) = apply_render(&app_handle, text.as_deref(), shows_icon) {
            eprintln!("更新菜单栏失败：{error}");
        }
    })
}

fn apply_render(app: &AppHandle, text: Option<&str>, shows_icon: bool) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return Ok(()) };
    if cfg!(target_os = "macos") {
        tray.set_title(Some(text.unwrap_or("")))?;
        let logo = app.state::<TrayMenu>().logo.clone();
        tray.set_icon(if shows_icon { Some(logo) } else { None })?;
        tray.set_icon_as_template(false)?;
    } else if !cfg!(target_os = "windows") {
        let tooltip = text.map_or("薪跳".to_string(), |t| format!("薪跳 {t}"));
        tray.set_tooltip(Some(tooltip))?;
    }
    Ok(())
}

fn toggle_panel(app: &AppHandle, tray_rect: Rect) {
    let Some(panel) = app.get_webview_window(PANEL_LABEL) else { return };
    let result = match app.state::<PanelState>().tray_action(panel.is_visible().unwrap_or(false)) {
        TrayAction::Hide => panel.hide(),
        TrayAction::Raise => panel.show().and_then(|()| panel.set_focus()),
        TrayAction::PlaceAndShow => {
            if app.state::<PanelState>().opening.swap(true, Ordering::SeqCst) { return; }
            let app = app.clone();
            std::thread::spawn(move || {
                let result = crate::with_window_authorized(&app, "查看薪资面板", || {
                    panel.emit("panel-open", ()).map_err(|error| format!("无法重置面板：{error}"))?;
                    place_panel(&panel, tray_rect).and_then(|()| panel.show()).and_then(|()| panel.set_focus())
                        .map_err(|error| format!("无法显示面板：{error}"))
                });
                app.state::<PanelState>().opening.store(false, Ordering::SeqCst);
                if let Err(error) = result { show_error(&app, &error); }
            });
            return;
        }
    };
    if let Err(error) = result {
        eprintln!("无法显示面板：{error}");
    }
}

pub fn show_error(app: &AppHandle, error: &str) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    app.dialog().message(error).title("薪跳").kind(MessageDialogKind::Warning).show(|_| {});
}

pub fn unpin_panel(panel: &WebviewWindow, state: &PanelState) -> tauri::Result<()> {
    state.set_pinned(false);
    panel.hide()
}

fn panel_height(content: f64, screen: f64) -> Result<f64, String> {
    if !content.is_finite() || content <= 0.0 || !screen.is_finite() || screen <= 0.0 {
        return Err("面板高度无效。".into());
    }
    Ok(content.ceil().clamp(120.0, (screen - 48.0).max(120.0)))
}

pub fn resize_panel(panel: &WebviewWindow, state: &PanelState, content: f64) -> Result<(), String> {
    let scale = panel.scale_factor().map_err(|error| error.to_string())?;
    let size = panel.inner_size().map_err(|error| error.to_string())?.to_logical::<f64>(scale);
    let monitor = panel.current_monitor().map_err(|error| error.to_string())?;
    #[cfg(target_os = "windows")]
    let screen = monitor.map(|monitor| f64::from(monitor.work_area().size.height) / monitor.scale_factor()).unwrap_or(900.0);
    #[cfg(not(target_os = "windows"))]
    let screen = monitor.map(|monitor| f64::from(monitor.size().height) / monitor.scale_factor()).unwrap_or(900.0);
    let height = panel_height(content, screen)?;
    if (size.height - height).abs() < 1.0 { return Ok(()); }
    panel.set_size(tauri::LogicalSize::new(size.width, height)).map_err(|error| format!("无法调整面板高度：{error}"))?;
    if !state.is_pinned() && panel.is_visible().unwrap_or(false) {
        if let Some(rect) = panel.app_handle().tray_by_id(TRAY_ID)
            .and_then(|tray| tray.rect().ok().flatten()) {
            place_panel(panel, rect).map_err(|error| format!("无法调整面板位置：{error}"))?;
        }
    }
    Ok(())
}

#[cfg(any(test, target_os = "windows"))]
fn panel_position(
    tray_position: PhysicalPosition<f64>,
    tray_size: tauri::PhysicalSize<f64>,
    panel_size: tauri::PhysicalSize<f64>,
    area: tauri::PhysicalRect<i32, u32>,
) -> PhysicalPosition<f64> {
    let left = f64::from(area.position.x);
    let top = f64::from(area.position.y);
    let right = left + f64::from(area.size.width);
    let bottom = top + f64::from(area.size.height);
    let x = tray_position.x + tray_size.width / 2.0 - panel_size.width / 2.0;
    let y = if tray_position.y > top + (bottom - top) / 2.0 {
        tray_position.y - panel_size.height - 4.0
    } else {
        tray_position.y + tray_size.height + 4.0
    };
    PhysicalPosition::new(
        x.clamp(left + 8.0, (right - panel_size.width - 8.0).max(left + 8.0)),
        y.clamp(top + 8.0, (bottom - panel_size.height - 8.0).max(top + 8.0)),
    )
}

/// 把面板放在托盘图标旁：图标在屏幕上半部分时放在下方，否则放在上方（Windows 任务栏在底部）。
fn place_panel(panel: &WebviewWindow, tray_rect: Rect) -> tauri::Result<()> {
    let scale = panel.scale_factor()?;
    let position = tray_rect.position.to_physical::<f64>(scale);
    let size = tray_rect.size.to_physical::<f64>(scale);
    let panel_size = panel.outer_size()?;
    #[cfg(target_os = "windows")]
    if let Some(monitor) = panel.app_handle().monitor_from_point(position.x, position.y)? {
        return panel.set_position(panel_position(
            position, size, panel_size.cast(), monitor.work_area().clone(),
        ));
    }
    let (panel_width, panel_height) = (f64::from(panel_size.width), f64::from(panel_size.height));
    let mut x = position.x + size.width / 2.0 - panel_width / 2.0;
    let mut y = position.y + size.height + 4.0;
    if let Some(monitor) = panel.app_handle().monitor_from_point(position.x, position.y)? {
        let origin = monitor.position();
        let bounds = monitor.size();
        let (left, top) = (f64::from(origin.x), f64::from(origin.y));
        let (right, bottom) = (left + f64::from(bounds.width), top + f64::from(bounds.height));
        if position.y - top > (bottom - top) / 2.0 {
            y = position.y - panel_height - 4.0;
        }
        x = x.clamp(left + 8.0, (right - panel_width - 8.0).max(left + 8.0));
        y = y.clamp(top + 8.0, (bottom - panel_height - 8.0).max(top + 8.0));
    }
    panel.set_position(PhysicalPosition::new(x, y))
}

pub fn show_main(app: &AppHandle) -> tauri::Result<()> {
    let Some(main) = app.get_webview_window(MAIN_LABEL) else { return Ok(()) };
    main.show()?;
    main.unminimize()?;
    main.set_focus()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::{PhysicalRect, PhysicalSize};
    use xintiao_core::{CivilDate, Instant, Money};
    use xintiao_core::time_clock::ClockEntry;
    use xintiao_core::user_profile::UserProfile;

    #[test]
    fn clock_menu_reflects_open_and_completed_records() {
        let today = CivilDate::new(2026, 11, 22);
        assert_eq!(clock_menu(None, today), ClockMenu::Unavailable);
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        assert_eq!(clock_menu(Some(&profile), today), ClockMenu::Unavailable);
        profile.clock_recording_enabled = Some(true);
        assert_eq!(clock_menu(Some(&profile), today), ClockMenu::ClockIn);
        let entry = ClockEntry { work_date: today, started_at: Instant::from_unix_seconds(1000.0), ended_at: None };
        profile.clock_entries = Some(vec![entry]);
        assert_eq!(clock_menu(Some(&profile), today), ClockMenu::ClockOut);
        profile.clock_recording_enabled = Some(false);
        assert_eq!(clock_menu(Some(&profile), today), ClockMenu::ClockOut);
        profile.clock_entries = Some(vec![ClockEntry { ended_at: Some(entry.started_at.adding(3600.0)), ..entry }]);
        profile.clock_recording_enabled = Some(true);
        assert_eq!(clock_menu(Some(&profile), today), ClockMenu::Completed);
        assert_eq!(clock_menu(Some(&profile), today.adding_days(1)), ClockMenu::ClockIn);
    }

    #[test]
    fn pinned_panel_stays_open_on_focus_loss_and_tray_click() {
        let panel = PanelState::default();
        assert!(panel.should_hide_on_blur());
        assert_eq!(panel.tray_action(true), TrayAction::Hide);
        assert_eq!(panel.tray_action(false), TrayAction::PlaceAndShow);
        panel.set_authenticating(true);
        assert!(!panel.should_hide_on_blur());
        panel.set_authenticating(false);
        assert!(panel.should_hide_on_blur());
        panel.set_pinned(true);
        assert!(!panel.should_hide_on_blur());
        assert_eq!(panel.tray_action(true), TrayAction::Raise);
        assert_eq!(panel.tray_action(false), TrayAction::Raise);
        panel.set_pinned(false);
        assert!(panel.should_hide_on_blur());
    }

    #[test]
    fn older_tray_updates_cannot_replace_newer_privacy_state() {
        let panel = PanelState::default();
        assert!(panel.accept_render_revision(10));
        assert!(!panel.accept_render_revision(9));
        assert!(panel.accept_render_revision(11));
    }

    #[test]
    fn option_click_uses_privacy_action_instead_of_opening_panel() {
        assert_eq!(left_click_action(true), LeftClickAction::ToggleBlur);
        assert_eq!(left_click_action(false), LeftClickAction::TogglePanel);
    }

    #[test]
    fn panel_height_tracks_content_and_stays_on_screen() {
        assert_eq!(panel_height(390.0, 900.0).unwrap(), 390.0);
        assert_eq!(panel_height(220.0, 900.0).unwrap(), 220.0);
        assert_eq!(panel_height(100.0, 900.0).unwrap(), 120.0);
        assert_eq!(panel_height(1200.0, 700.0).unwrap(), 652.0);
        assert!(panel_height(f64::NAN, 900.0).is_err());
    }

    #[test]
    fn panel_position_stays_in_windows_work_area() {
        let area = PhysicalRect {
            position: PhysicalPosition::new(0, 0),
            size: PhysicalSize::new(1920, 1040),
        };
        let position = panel_position(
            PhysicalPosition::new(1840.0, 1040.0),
            PhysicalSize::new(24.0, 24.0),
            PhysicalSize::new(540.0, 400.0),
            area,
        );
        assert_eq!(position, PhysicalPosition::new(1372.0, 632.0));

        let area = PhysicalRect {
            position: PhysicalPosition::new(-1600, 40),
            size: PhysicalSize::new(1600, 860),
        };
        let position = panel_position(
            PhysicalPosition::new(-1590.0, 0.0),
            PhysicalSize::new(24.0, 24.0),
            PhysicalSize::new(540.0, 400.0),
            area,
        );
        assert_eq!(position, PhysicalPosition::new(-1592.0, 48.0));
    }
}

mod clock;
mod auth;
mod bonus;
mod backup;
mod calendar;
mod capture;
mod deductions;
mod insurance;
mod login_item;
mod model;
mod quotes;
mod reminders;
mod salary;
mod settings;
mod shortcuts;
mod storage;
#[cfg(target_os = "macos")]
mod system_events;
mod tray;

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::UserProfile;

use crate::model::{AppView, Model};
use crate::settings::{SettingsFile, SettingsPatch};
use crate::storage::ProfileStorage;

/// 档案或设置变化后发给所有窗口，载荷是完整的 `AppView`。
const VIEW_EVENT: &str = "view";
/// 每秒发给所有窗口，载荷是 `TickView`。
const TICK_EVENT: &str = "tick";
const PIN_EVENT: &str = "panel-pin";

struct AppState(Mutex<Model>);
struct AuthGate(Mutex<auth::AuthSession>);

struct PendingRestore(Mutex<Option<RestoreCandidate>>);

struct RestoreCandidate {
    token: uuid::Uuid,
    contents: backup::BackupContents,
    baseline: model::BackupBaseline,
    created: std::time::Instant,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RestorePreview {
    token: uuid::Uuid,
    city: String,
}

impl AppState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Model> {
        // 持锁期间发生 panic 后状态仍然可读；继续使用比让整个应用卡死更合适
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[tauri::command]
async fn login_item_status() -> Result<login_item::LoginItemStatus, String> {
    #[cfg(target_os = "macos")]
    { tauri::async_runtime::spawn_blocking(login_item::status).await.map_err(|error| format!("查询登录启动失败：{error}"))? }
    #[cfg(not(target_os = "macos"))]
    { Err("当前平台暂不支持登录启动。".into()) }
}

#[tauri::command]
async fn set_login_item(enabled: bool) -> Result<login_item::LoginItemStatus, String> {
    #[cfg(target_os = "macos")]
    { tauri::async_runtime::spawn_blocking(move || login_item::set(enabled)).await.map_err(|error| format!("设置登录启动失败：{error}"))? }
    #[cfg(not(target_os = "macos"))]
    { let _ = enabled; Err("当前平台暂不支持登录启动。".into()) }
}

#[tauri::command]
fn shortcut_status(app: AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "macos")]
    { shortcuts::status(&app) }
    #[cfg(not(target_os = "macos"))]
    { let _ = app; Err("当前平台暂不支持快捷键设置。".into()) }
}

#[tauri::command]
async fn set_shortcut(
    app: AppHandle,
    action: shortcuts::ShortcutAction,
    expected: shortcuts::ShortcutBinding,
    updated: shortcuts::ShortcutBinding,
) -> Result<AppView, String> {
    #[cfg(target_os = "macos")]
    { tauri::async_runtime::spawn_blocking(move || shortcuts::change(&app, action, expected, updated))
        .await.map_err(|error| format!("设置快捷键失败：{error}"))? }
    #[cfg(not(target_os = "macos"))]
    { let _ = (app, action, expected, updated); Err("当前平台暂不支持快捷键设置。".into()) }
}

#[cfg(target_os = "macos")]
fn authenticate_with_panel(app: &AppHandle, reason: &str) -> Result<(), String> {
    struct AuthenticationFocus<'a>(&'a tray::PanelState);
    impl Drop for AuthenticationFocus<'_> {
        fn drop(&mut self) { self.0.set_authenticating(false); }
    }
    let panel = app.state::<tray::PanelState>();
    panel.set_authenticating(true);
    let _focus = AuthenticationFocus(&panel);
    auth::authenticate(reason)
}

/// 把最新状态发给所有窗口，并立即刷新托盘。
fn broadcast(app: &AppHandle, model: &mut Model) -> Result<AppView, String> {
    let view = model.view();
    let tray_result = tray::render(app, model.tray_text(&view.tick).as_deref(), model.tray_shows_icon(&view.tick), view.revision);
    let menu_result = tray::sync_menu(app, &view);
    let emit_result = app.emit(VIEW_EVENT, &view);
    #[cfg(target_os = "macos")]
    if let Some(worker) = app.try_state::<reminders::macos::Worker>() { worker.refresh(false); }
    tray_result.map_err(|e| format!("更新菜单栏失败：{e}"))?;
    menu_result.map_err(|e| format!("更新菜单栏菜单失败：{e}"))?;
    emit_result.map_err(|e| format!("通知界面失败：{e}"))?;
    Ok(view)
}

#[tauri::command]
async fn set_payday_reminder(app: AppHandle, enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        return tauri::async_runtime::spawn_blocking(move || app.state::<reminders::macos::Worker>().set(enabled))
            .await.map_err(|error| format!("发薪提醒任务失败：{error}"))?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, enabled);
        Err("当前平台暂不支持系统定时发薪提醒。".into())
    }
}

#[tauri::command]
fn refresh_payday_reminder(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        app.state::<reminders::macos::Worker>().refresh(true);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Err("当前平台暂不支持系统定时发薪提醒。".into())
    }
}

#[tauri::command]
fn get_view(state: State<'_, AppState>) -> AppView {
    state.lock().view()
}

#[tauri::command]
fn save_profile(app: AppHandle, state: State<'_, AppState>, profile: UserProfile) -> Result<AppView, String> {
    let mut model = state.lock();
    model.save_profile(profile)?;
    broadcast(&app, &mut model)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ClockResult {
    view: AppView,
    notice: Option<String>,
}

#[tauri::command]
fn clock_action(app: AppHandle, state: State<'_, AppState>, action: clock::Action, expected: Option<xintiao_core::time_clock::ClockEntry>) -> Result<ClockResult, String> {
    let mut model = state.lock();
    let notice = model.clock(action, expected)?;
    let view = broadcast(&app, &mut model)?;
    Ok(ClockResult { view, notice })
}

#[tauri::command]
fn clock_record(app: AppHandle, state: State<'_, AppState>, action: clock::RecordAction) -> Result<AppView, String> {
    let mut model = state.lock();
    model.clock_record(action)?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn clock_overtime_preview(state: State<'_, AppState>, date: xintiao_core::CivilDate) -> Result<clock::OvertimePreview, String> {
    state.lock().clock_overtime_preview(date)
}

#[tauri::command]
fn save_clock_overtime(
    app: AppHandle,
    state: State<'_, AppState>,
    expected: clock::OvertimePreview,
    minutes: i32,
    kind: xintiao_core::overtime::OvertimeKind,
    paid_next_month: bool,
    is_compensated: bool,
    base_override: Option<xintiao_core::Money>,
    multiplier: Option<xintiao_core::Rate>,
    accept_missing_holidays: bool,
) -> Result<ClockResult, String> {
    let mut model = state.lock();
    let notice = model.save_clock_overtime(expected, minutes, kind, paid_next_month, is_compensated, base_override, multiplier, accept_missing_holidays)?;
    let view = broadcast(&app, &mut model)?;
    Ok(ClockResult { view, notice: Some(notice) })
}

#[tauri::command]
fn salary_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    expected: Option<Vec<xintiao_core::user_profile::SalaryChange>>,
    changes: Vec<xintiao_core::user_profile::SalaryChange>,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.salary_changes(expected, changes)?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn employment_start(
    app: AppHandle,
    state: State<'_, AppState>,
    expected_year: Option<i32>,
    expected_month: i32,
    year: i32,
    month: i32,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.employment_start(expected_year, expected_month, year, month)?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn deductions_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    expected: Vec<xintiao_core::special_deductions::SpecialDeductionEntry>,
    entries: Vec<xintiao_core::special_deductions::SpecialDeductionEntry>,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.deductions_changes(expected, entries)?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn insurance_policy(state: State<'_, AppState>) -> Result<insurance::InsurancePolicyView, String> {
    state.lock().insurance_policy()
}

#[tauri::command]
fn insurance_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    expected: insurance::InsuranceSnapshot,
    updated: insurance::InsuranceSnapshot,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.insurance_changes(expected, updated)?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn adjustments_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    expected: Option<Vec<xintiao_core::payroll_adjustment::PayrollAdjustment>>,
    entries: Vec<xintiao_core::payroll_adjustment::PayrollAdjustment>,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.adjustments_changes(expected, entries)?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn allowances_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    expected: Option<Vec<xintiao_core::allowance::Allowance>>,
    entries: Vec<xintiao_core::allowance::Allowance>,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.allowances_changes(expected, entries)?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn equity_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    expected: Option<Vec<xintiao_core::equity_grant::EquityGrant>>,
    grants: Vec<xintiao_core::equity_grant::EquityGrant>,
    confirmed_separate: bool,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.equity_changes(expected, grants, confirmed_separate)?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn espp_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    expected: Option<Vec<xintiao_core::espp::EsppPlan>>,
    plans: Vec<xintiao_core::espp::EsppPlan>,
    confirmed_separate: bool,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.espp_changes(expected, plans, confirmed_separate)?;
    broadcast(&app, &mut model)
}

fn start_quote_refresh(app: &AppHandle, automatic: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut model = state.lock();
    let today = model.tick().0.today;
    let requested = match model.start_quote_refresh(automatic, today) {
        Ok(Some(requested)) => requested,
        Ok(None) => return if automatic { Ok(()) } else { Err("当前没有可刷新的上市计划，或刷新正在进行。".into()) },
        Err(error) => {
            if let Err(problem) = broadcast(app, &mut model) {
                eprintln!("通知行情状态失败：{problem}");
            }
            return Err(error);
        }
    };
    if let Err(error) = broadcast(app, &mut model) {
        eprintln!("通知行情状态失败：{error}");
    }
    drop(model);
    let handle = app.clone();
    std::thread::spawn(move || {
        let result = quotes::fetch_network(&requested);
        let state = handle.state::<AppState>();
        let mut model = state.lock();
        model.finish_quote_refresh(&requested, result);
        if let Err(error) = broadcast(&handle, &mut model) {
            eprintln!("通知行情结果失败：{error}");
        }
    });
    Ok(())
}

#[tauri::command]
fn refresh_quotes(app: AppHandle) -> Result<(), String> {
    start_quote_refresh(&app, false)
}

#[tauri::command]
async fn export_backup(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    password: String,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let contents = state.lock().backup_contents()?;
    let app_data = app.path().app_data_dir().map_err(|error| format!("无法获取应用数据目录：{error}"))?;
    let password = zeroize::Zeroizing::new(password);
    tauri::async_runtime::spawn_blocking(move || {
        let encrypted = backup::encrypt(&contents, &password).map_err(|error| error.to_string())?;
        let selected = app.dialog().file().set_parent(&window).set_file_name("XinTiao-Backup.xintiao")
            .add_filter("薪跳加密备份", &["xintiao"]).blocking_save_file();
        let Some(selected) = selected else { return Ok(None) };
        let path = selected.into_path().map_err(|error| format!("备份路径无效：{error}"))?;
        backup::write_file(&path, &app_data, &encrypted)?;
        Ok(Some(path.file_name().unwrap_or_default().to_string_lossy().into_owned()))
    }).await.map_err(|error| format!("备份任务失败：{error}"))?
}

#[tauri::command]
async fn preview_backup(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    password: String,
) -> Result<Option<RestorePreview>, String> {
    use tauri_plugin_dialog::DialogExt;
    if window.label() != tray::MAIN_LABEL { return Err("只能从主窗口恢复备份。".into()) }
    let baseline = state.lock().backup_baseline();
    let password = zeroize::Zeroizing::new(password);
    tauri::async_runtime::spawn_blocking(move || {
        let selected = app.dialog().file().set_parent(&window)
            .add_filter("薪跳加密备份", &["xintiao"]).blocking_pick_file();
        let Some(selected) = selected else { return Ok(None) };
        let path = selected.into_path().map_err(|error| format!("备份路径无效：{error}"))?;
        let data = backup::read_file(&path)?;
        let contents = backup::decrypt(&data, &password).map_err(|error| error.to_string())?;
        let state = app.state::<AppState>();
        let model = state.lock();
        model.prepare_backup_restore(&contents, &baseline)?;
        let city = contents.profile.custom_city_policy.as_ref().filter(|_| contents.profile.city_id == xintiao_core::custom_city::CUSTOM_CITY_ID)
            .map(|city| city.name.clone()).or_else(|| model.view().cities.into_iter().find(|city| city.id == contents.profile.city_id)
            .map(|city| city.name)).unwrap_or_else(|| contents.profile.city_id.clone());
        drop(model);
        let token = uuid::Uuid::new_v4();
        let pending = app.state::<PendingRestore>();
        *pending.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(RestoreCandidate {
            token, contents, baseline, created: std::time::Instant::now(),
        });
        Ok(Some(RestorePreview { token, city }))
    }).await.map_err(|error| format!("读取备份任务失败：{error}"))?
}

#[tauri::command]
fn cancel_backup_restore(state: State<'_, PendingRestore>, token: uuid::Uuid) {
    let mut pending = state.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if pending.as_ref().is_some_and(|candidate| candidate.token == token) { *pending = None; }
}

#[tauri::command]
async fn restore_backup(app: AppHandle, window: tauri::WebviewWindow, token: uuid::Uuid, confirmed: bool) -> Result<AppView, String> {
    if window.label() != tray::MAIN_LABEL || !confirmed { return Err("请先在主窗口确认恢复备份。".into()) }
    tauri::async_runtime::spawn_blocking(move || {
        let pending = app.state::<PendingRestore>();
        let mut guard = pending.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if !guard.as_ref().is_some_and(|candidate| candidate.token == token) {
            return Err("备份确认已过期，请重新选择文件。".into());
        }
        let candidate = guard.take().expect("checked candidate");
        drop(guard);
        if candidate.created.elapsed() > Duration::from_secs(300) {
            return Err("备份确认已过期，请重新选择文件。".into());
        }
        let state = app.state::<AppState>();
        let mut model = state.lock();
        let result = model.restore_backup(&candidate.contents, &candidate.baseline);
        let view = broadcast(&app, &mut model);
        result?;
        view
    }).await.map_err(|error| format!("恢复备份任务失败：{error}"))?
}

#[tauri::command]
fn confirm_annual_review(
    app: AppHandle,
    state: State<'_, AppState>,
    year: i32,
    expected: UserProfile,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.confirm_annual_review(year, expected)?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn what_if(
    state: State<'_, AppState>,
    year: i32,
    expected: UserProfile,
    city_id: String,
    salary: Option<xintiao_core::Money>,
    salary_from_month: i32,
    housing_rate: Option<xintiao_core::Rate>,
) -> Result<xintiao_core::what_if::WhatIfComparison, String> {
    let scenario = xintiao_core::what_if::WhatIfScenario { salary, salary_from_month, housing_rate };
    state.lock().what_if(year, &expected, &city_id, scenario)
}

#[tauri::command]
fn compare_bonus(
    state: State<'_, AppState>,
    year: i32,
    expected: UserProfile,
    amount: xintiao_core::Money,
    month: i32,
    eligible: bool,
) -> Result<xintiao_core::bonus::BonusComparison, String> {
    state.lock().compare_bonus(year, &expected, amount, month, eligible)
}

#[tauri::command]
fn payslip_detail(state: State<'_, AppState>, year: i32, month: i32, expected: UserProfile) -> Result<model::PayslipDetail, String> {
    state.lock().payslip_detail(year, month, &expected)
}

#[tauri::command]
fn reconcile_payslip(
    state: State<'_, AppState>, year: i32, month: i32, expected: UserProfile, actual: xintiao_core::Money,
) -> Result<xintiao_core::payroll_flow::PayslipReconciliation, String> {
    state.lock().reconcile_payslip(year, month, &expected, actual)
}

#[tauri::command]
fn recommend_bonuses(
    state: State<'_, AppState>,
    year: i32,
    expected: UserProfile,
    eligible_ids: Vec<String>,
    confirmed: bool,
) -> Result<xintiao_core::bonus::BonusRecommendation, String> {
    state.lock().recommend_bonuses(year, &expected, &eligible_ids, confirmed)
}

#[tauri::command]
fn apply_bonus_recommendation(
    app: AppHandle,
    state: State<'_, AppState>,
    year: i32,
    expected: UserProfile,
    eligible_ids: Vec<String>,
    confirmed: bool,
    expected_best: Option<String>,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.apply_bonus_recommendation(year, &expected, &eligible_ids, confirmed, expected_best.as_deref())?;
    broadcast(&app, &mut model)
}

#[tauri::command]
fn bonus_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    expected: Option<Vec<xintiao_core::bonus::BonusEntry>>,
    changes: Vec<xintiao_core::bonus::BonusEntry>,
) -> Result<AppView, String> {
    let mut model = state.lock();
    model.bonus_changes(expected, changes)?;
    broadcast(&app, &mut model)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CalendarView {
    days: Vec<calendar::CalendarDay>,
    holidays_missing: bool,
}

#[tauri::command]
fn calendar_days(state: State<'_, AppState>, year: i32, month: i32) -> Result<CalendarView, String> {
    let (days, holidays_missing) = state.lock().calendar_days(year, month)?;
    Ok(CalendarView { days, holidays_missing })
}

#[tauri::command]
fn sick_preview(state: State<'_, AppState>, request: calendar::SickPreviewRequest) -> Result<calendar::SickPreview, String> {
    state.lock().sick_preview(request)
}

#[tauri::command]
fn calendar_action(
    app: AppHandle,
    state: State<'_, AppState>,
    start: xintiao_core::CivilDate,
    end: xintiao_core::CivilDate,
    action: calendar::CalendarAction,
) -> Result<ClockResult, String> {
    let mut model = state.lock();
    let notice = model.calendar_action(start, end, action)?;
    let view = broadcast(&app, &mut model)?;
    Ok(ClockResult { view, notice: Some(notice) })
}

#[tauri::command]
async fn update_settings(app: AppHandle, settings: SettingsPatch) -> Result<AppView, String> {
    tauri::async_runtime::spawn_blocking(move || apply_settings(&app, settings))
        .await.map_err(|error| format!("更新设置任务失败：{error}"))?
}

fn apply_settings(app: &AppHandle, settings: SettingsPatch) -> Result<AppView, String> {
        let state = app.state::<AppState>();
        let auth_gate = app.state::<AuthGate>();
        let mut guard = if settings.blurred == Some(false) || settings.unlock_policy.is_some() {
            Some(auth_gate.0.lock().map_err(|_| "身份验证任务不可用。")?)
        } else { None };
        #[cfg(not(target_os = "macos"))]
        if settings.unlock_policy.is_some_and(|policy| policy != xintiao_core::unlock_policy::UnlockPolicy::Off)
            || settings.unblur_requires_auth == Some(true) {
            return Err("当前平台暂不支持身份验证。".into());
        }
        let requires_auth = state.lock().reveal_requires_auth(&settings)?;
        let authenticated = if requires_auth {
            #[cfg(target_os = "macos")]
            {
                guard.as_mut().expect("恢复显示需要认证锁").authorize(
                    xintiao_core::unlock_policy::UnlockPolicy::EveryTime,
                    std::time::Instant::now(),
                    || authenticate_with_panel(app, "显示薪跳中的金额"),
                )?;
                true
            }
            #[cfg(not(target_os = "macos"))]
            { return Err("当前平台暂不支持身份验证，无法恢复显示金额。".into()); }
        } else { false };
        let mut model = state.lock();
        let policy_changed = settings.unlock_policy.is_some_and(|policy| policy != model.settings.unlock_policy);
        #[cfg(target_os = "macos")]
        let check_displays = settings.auto_blur_on_external_display == Some(true);
        model.update_settings_authenticated(settings, authenticated)?;
        if policy_changed {
            guard.as_mut().expect("修改验证策略需要认证锁").clear();
        }
        #[cfg(target_os = "macos")]
        if check_displays && app.state::<system_events::DisplayCount>().has_multiple() {
            model.blur_on_external_display();
        }
        broadcast(app, &mut model)
}

#[tauri::command]
fn set_capture_protection(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Result<AppView, String> {
    #[cfg(target_os = "macos")]
    {
        let mut model = state.lock();
        let previous = model.settings.hide_from_capture;
        capture::change(previous, enabled, |value| capture::apply_to_windows(&app, value), |value| model.set_hide_from_capture(value))?;
        broadcast(&app, &mut model)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state, enabled);
        Err("当前平台暂不支持窗口捕获保护。".into())
    }
}

fn with_window_authorized<T>(app: &AppHandle, reason: &str, action: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let gate = app.state::<AuthGate>();
    let mut session = gate.0.lock().map_err(|_| "身份验证任务不可用。")?;
    let policy = app.state::<AppState>().lock().settings.unlock_policy;
    session.authorize(policy, std::time::Instant::now(), || {
        #[cfg(target_os = "macos")]
        { authenticate_with_panel(app, reason) }
        #[cfg(not(target_os = "macos"))]
        { let _ = reason; Err("当前平台暂不支持身份验证。".into()) }
    })?;
    action()
}

fn open_main(app: &AppHandle, settings: bool) -> Result<(), String> {
    let action = || {
        #[cfg(target_os = "macos")]
        app.set_activation_policy(tauri::ActivationPolicy::Regular)
            .map_err(|error| format!("无法显示 Dock 图标：{error}"))?;
        tray::show_main(app).map_err(|error| format!("无法打开主窗口：{error}"))?;
        if settings {
            app.emit_to(tray::MAIN_LABEL, "open-settings", ()).map_err(|error| format!("无法打开设置：{error}"))?;
        }
        Ok(())
    };
    if app.get_webview_window(tray::MAIN_LABEL).is_some_and(|window| window.is_visible().unwrap_or(false)) {
        action()
    } else {
        with_window_authorized(app, "查看薪资明细", action)
    }
}

#[tauri::command]
async fn show_main(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || open_main(&app, false))
        .await.map_err(|error| format!("打开主窗口任务失败：{error}"))?
}

#[tauri::command]
async fn show_main_settings(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || open_main(&app, true))
        .await.map_err(|error| format!("打开设置任务失败：{error}"))?
}

#[tauri::command]
fn hide_panel(app: AppHandle, state: State<'_, tray::PanelState>) -> Result<(), String> {
    if state.is_pinned() { return Ok(()) }
    match app.get_webview_window(tray::PANEL_LABEL) {
        Some(panel) => panel.hide().map_err(|e| format!("无法关闭面板：{e}")),
        None => Ok(()),
    }
}

#[tauri::command]
fn panel_pinned(state: State<'_, tray::PanelState>) -> bool {
    state.is_pinned()
}

#[tauri::command]
fn resize_panel(window: tauri::WebviewWindow, state: State<'_, tray::PanelState>, height: f64) -> Result<(), String> {
    if window.label() != tray::PANEL_LABEL { return Err("只能调整面板高度。".into()); }
    tray::resize_panel(&window, &state, height)
}

#[tauri::command]
fn toggle_panel_pin(window: tauri::WebviewWindow, state: State<'_, tray::PanelState>) -> Result<bool, String> {
    if window.label() != tray::PANEL_LABEL { return Err("只能从面板切换钉住状态。".into()) }
    let pinned = if state.is_pinned() {
        tray::unpin_panel(&window, &state).map_err(|error| format!("无法取消钉住：{error}"))?;
        false
    } else {
        state.set_pinned(true);
        true
    };
    if let Err(error) = window.emit(PIN_EVENT, pinned) { eprintln!("通知面板钉住状态失败：{error}"); }
    Ok(pinned)
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let bundled = app.path().resource_dir()?.join("data");
    if !bundled.join("index.json").exists() {
        return Err(format!("安装包内缺少政策数据：{}", bundled.join("index.json").display()).into());
    }
    let data_dir = app.path().app_data_dir()?;
    let model = Model::new(
        PolicyStore::new(bundled, data_dir.join("policy")),
        ProfileStorage::new(data_dir.join("profile.bin"), &app.config().identifier),
        SettingsFile::new(data_dir.join("settings.json")),
    );
    let needs_main_window = model.needs_onboarding();
    #[cfg(target_os = "macos")]
    if !needs_main_window && !model.settings.keep_in_dock {
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }
    app.manage(AppState(Mutex::new(model)));
    app.manage(AuthGate(Mutex::new(auth::AuthSession::default())));
    app.manage(PendingRestore(Mutex::new(None)));
    app.manage(tray::PanelState::default());
    #[cfg(target_os = "macos")]
    app.manage(shortcuts::Runtime::default());

    let handle = app.handle().clone();
    #[cfg(target_os = "macos")]
    app.manage(reminders::macos::Worker::new(handle.clone()));
    tray::build(&handle)?;
    tray::sync_menu(&handle, &handle.state::<AppState>().lock().view())?;

    let panel = WebviewWindowBuilder::new(app, tray::PANEL_LABEL, WebviewUrl::App("panel".into()))
        .title("薪跳")
        .inner_size(360.0, 600.0)
        .min_inner_size(340.0, 120.0)
        .resizable(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()?;
    #[cfg(target_os = "macos")]
    capture::apply_to_windows(&handle, handle.state::<AppState>().lock().settings.hide_from_capture)
        .map_err(std::io::Error::other)?;
    #[cfg(target_os = "macos")]
    {
        let display_handle = handle.clone();
        let displays = system_events::observe_displays(move || {
            let handle = display_handle.clone();
            std::thread::spawn(move || {
                let state = handle.state::<AppState>();
                let mut model = state.lock();
                if model.blur_on_external_display() {
                    if let Err(error) = broadcast(&handle, &mut model) {
                        eprintln!("外接显示器隐藏金额状态通知失败：{error}");
                    }
                }
            });
        })?;
        if displays.has_multiple() {
            handle.state::<AppState>().lock().blur_on_external_display();
        }
        app.manage(displays);
    }
    // 点到别处时收起面板
    let panel_for_event = panel.clone();
    panel.on_window_event(move |event| {
        let state = panel_for_event.state::<tray::PanelState>();
        match event {
            WindowEvent::Focused(false) if state.should_hide_on_blur() => {
                if let Err(error) = panel_for_event.hide() { eprintln!("无法隐藏面板：{error}"); }
            }
            #[cfg(target_os = "macos")]
            WindowEvent::Focused(true) => {
                panel_for_event.state::<reminders::macos::Worker>().refresh(true);
            }
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if let Err(error) = tray::unpin_panel(&panel_for_event, &state) { eprintln!("无法关闭面板：{error}"); }
                if let Err(error) = panel_for_event.emit(PIN_EVENT, false) { eprintln!("通知面板钉住状态失败：{error}"); }
            }
            _ => {}
        }
    });

    if let Some(main) = app.get_webview_window(tray::MAIN_LABEL) {
        // 关闭主窗口只是收起，应用继续留在菜单栏
        let main_for_event = main.clone();
        main.on_window_event(move |event| {
            #[cfg(target_os = "macos")]
            if let WindowEvent::Focused(true) = event {
                main_for_event.state::<reminders::macos::Worker>().refresh(true);
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if let Err(error) = main_for_event.hide() {
                    eprintln!("无法隐藏主窗口：{error}");
                    return;
                }
                #[cfg(target_os = "macos")]
                if !main_for_event.state::<AppState>().lock().settings.keep_in_dock {
                    if let Err(error) = main_for_event.app_handle().set_activation_policy(tauri::ActivationPolicy::Accessory) {
                        eprintln!("无法隐藏 Dock 图标：{error}");
                    }
                }
            }
        });
        if needs_main_window {
            let handle = handle.clone();
            std::thread::spawn(move || {
                if let Err(error) = open_main(&handle, false) { tray::show_error(&handle, &error); }
            });
        }
    }

    #[cfg(target_os = "macos")]
    {
        let shortcut_handle = handle.clone();
        std::thread::spawn(move || shortcuts::initialize(&shortcut_handle));
        let unlock_handle = handle.clone();
        system_events::observe_screen_unlock(move || {
            let now = xintiao_core::Instant::from_timestamp(jiff::Timestamp::now());
            let handle = unlock_handle.clone();
            std::thread::spawn(move || {
                match handle.state::<AuthGate>().0.lock() {
                    Ok(mut session) => session.clear(),
                    Err(_) => eprintln!("屏幕解锁后无法清除身份验证缓存。"),
                }
                let state = handle.state::<AppState>();
                let mut model = state.lock();
                if model.blur_on_unlock() {
                    if let Err(error) = broadcast(&handle, &mut model) {
                        eprintln!("解锁隐藏金额状态通知失败：{error}");
                    }
                }
                if model.clock_on_unlock(now) {
                    if let Err(error) = broadcast(&handle, &mut model) {
                        eprintln!("解锁打卡状态通知失败：{error}");
                    }
                }
            });
        });
    }

    // 金额由当前时间直接算出，这里只负责每秒把结果推给界面和托盘
    #[cfg(target_os = "macos")]
    handle.state::<reminders::macos::Worker>().refresh(true);
    std::thread::spawn(move || {
        let mut last_menu_day = None;
        #[cfg(target_os = "macos")]
        let mut last_reminder_minute = None;
        loop {
            let state = handle.state::<AppState>();
            let (tick, text, shows_icon, menu_view, revision) = {
                let mut model = state.lock();
                let (tick, year_changed) = model.tick();
                if year_changed {
                    if let Err(error) = handle.emit(VIEW_EVENT, &model.view()) {
                        eprintln!("通知界面年度更新失败：{error}");
                    }
                }
                let menu_view = if last_menu_day != Some(tick.today) {
                    last_menu_day = Some(tick.today);
                    Some(model.view())
                } else { None };
                (tick.clone(), model.tray_text(&tick), model.tray_shows_icon(&tick), menu_view, model.next_revision())
            };
            if let Err(error) = tray::render(&handle, text.as_deref(), shows_icon, revision) {
                eprintln!("更新菜单栏失败：{error}");
            }
            if let Some(view) = menu_view {
                if let Err(error) = tray::sync_menu(&handle, &view) {
                    eprintln!("更新菜单栏菜单失败：{error}");
                }
            }
            if let Err(error) = handle.emit(TICK_EVENT, &tick) {
                eprintln!("通知界面失败：{error}");
            }
            if let Err(error) = start_quote_refresh(&handle, true) {
                eprintln!("自动刷新行情失败：{error}");
            }
            #[cfg(target_os = "macos")]
            {
                let minute = tick.at_ms.div_euclid(60_000);
                if last_reminder_minute != Some(minute) {
                    last_reminder_minute = Some(minute);
                    handle.state::<reminders::macos::Worker>().refresh(false);
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        let handle = app.clone();
        std::thread::spawn(move || {
            if let Err(error) = open_main(&handle, false) { tray::show_error(&handle, &error); }
        });
    }));
    let builder = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init());
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    builder
        .setup(setup)
        .invoke_handler(tauri::generate_handler![get_view, save_profile, clock_action, clock_record, clock_overtime_preview, save_clock_overtime, salary_changes, employment_start, deductions_changes, insurance_policy, insurance_changes, adjustments_changes, allowances_changes, equity_changes, espp_changes, refresh_quotes, export_backup, preview_backup, cancel_backup_restore, restore_backup, set_payday_reminder, refresh_payday_reminder, confirm_annual_review, what_if, compare_bonus, payslip_detail, reconcile_payslip, recommend_bonuses, apply_bonus_recommendation, bonus_changes, calendar_days, sick_preview, calendar_action, update_settings, set_capture_protection, login_item_status, set_login_item, shortcut_status, set_shortcut, show_main, show_main_settings, hide_panel, panel_pinned, resize_panel, toggle_panel_pin, quit])
        .build(tauri::generate_context!())
        .expect("薪跳启动失败")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let RunEvent::Reopen { .. } = event {
                let handle = app.clone();
                std::thread::spawn(move || {
                    if let Err(error) = open_main(&handle, false) { tray::show_error(&handle, &error); }
                });
            }
            #[cfg(not(target_os = "macos"))]
            if let RunEvent::ExitRequested { api, code: None, .. } = event {
                api.prevent_exit();
            }
            #[cfg(not(target_os = "macos"))]
            let _ = app;
        });
}

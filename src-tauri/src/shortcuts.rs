#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn validates_modifiers_and_rejects_duplicate_bindings() {
        let mut shortcuts = ShortcutSettings::default();
        assert!(shortcuts.validate().is_ok());
        shortcuts.panel.accelerator = "KeyH".into();
        assert!(shortcuts.validate().is_err());
        shortcuts.panel.accelerator = shortcuts.blur.accelerator.clone();
        assert!(shortcuts.validate().is_err());
        shortcuts.panel.enabled = false;
        assert!(shortcuts.validate().is_ok());
    }

    #[test]
    fn registration_failure_and_save_failure_preserve_previous_binding() {
        let calls = RefCell::new(Vec::new());
        let failed = change_registration(
            Some("old"), Some("new"),
            |key| { calls.borrow_mut().push(format!("register {key}")); if key == "new" { Err("占用".into()) } else { Ok(()) } },
            |key| { calls.borrow_mut().push(format!("unregister {key}")); Ok(()) },
            || Ok(()),
        );
        assert!(failed.unwrap_err().contains("占用"));
        assert_eq!(*calls.borrow(), vec!["register new"]);
        calls.borrow_mut().clear();
        let failed = change_registration(
            Some("old"), Some("new"),
            |key| { calls.borrow_mut().push(format!("register {key}")); Ok(()) },
            |key| { calls.borrow_mut().push(format!("unregister {key}")); Ok(()) },
            || Err("保存失败".into()),
        );
        assert!(failed.unwrap_err().contains("保存失败"));
        assert_eq!(*calls.borrow(), vec!["register new", "unregister old", "register old", "unregister new"]);
    }
}
use serde::{Deserialize, Serialize};
use tauri_plugin_global_shortcut::{Modifiers, Shortcut};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShortcutBinding {
    pub enabled: bool,
    pub accelerator: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ShortcutSettings {
    pub blur: ShortcutBinding,
    pub panel: ShortcutBinding,
}

impl Default for ShortcutSettings {
    fn default() -> Self {
        Self {
            blur: ShortcutBinding { enabled: true, accelerator: "Control+Alt+Super+KeyH".into() },
            panel: ShortcutBinding { enabled: true, accelerator: "Control+Alt+Super+KeyX".into() },
        }
    }
}

fn parse(accelerator: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = accelerator.parse().map_err(|error| format!("不支持这个组合键：{error}"))?;
    if !shortcut.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) {
        return Err("快捷键必须包含 Command、Control 或 Option。".into());
    }
    Ok(shortcut)
}

impl ShortcutSettings {
    pub fn validate(&self) -> Result<(), String> {
        let blur = parse(&self.blur.accelerator)?;
        let panel = parse(&self.panel.accelerator)?;
        if self.blur.enabled && self.panel.enabled && blur == panel {
            return Err("两个快捷键不能使用同一组合键。".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutAction { Blur, Panel }

impl ShortcutAction {
    fn binding<'a>(self, settings: &'a ShortcutSettings) -> &'a ShortcutBinding {
        match self { Self::Blur => &settings.blur, Self::Panel => &settings.panel }
    }

    fn binding_mut<'a>(self, settings: &'a mut ShortcutSettings) -> &'a mut ShortcutBinding {
        match self { Self::Blur => &mut settings.blur, Self::Panel => &mut settings.panel }
    }
}

fn change_registration(
    previous: Option<&str>,
    next: Option<&str>,
    mut register: impl FnMut(&str) -> Result<(), String>,
    mut unregister: impl FnMut(&str) -> Result<(), String>,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if previous == next { return save() }
    if let Some(key) = next { register(key)?; }
    if let Some(key) = previous {
        if let Err(error) = unregister(key) {
            let rollback = next.and_then(|key| unregister(key).err());
            return Err(match rollback {
                Some(rollback) => format!("{error}；撤销新快捷键失败：{rollback}"),
                None => error,
            });
        }
    }
    if let Err(error) = save() {
        let mut failures = Vec::new();
        if let Some(key) = previous {
            if let Err(failure) = register(key) { failures.push(failure); }
        }
        if let Some(key) = next {
            if let Err(failure) = unregister(key) { failures.push(failure); }
        }
        return Err(if failures.is_empty() { error } else { format!("{error}；恢复快捷键失败：{}", failures.join("；")) });
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::sync::Mutex;
    use tauri::{AppHandle, Manager};
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

    #[derive(Debug, Clone, Default, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Entry {
        pub active: bool,
        pub error: Option<String>,
        #[serde(skip)]
        registered: Option<String>,
    }

    #[derive(Debug, Default, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Status {
        pub initialized: bool,
        pub blur: Entry,
        pub panel: Entry,
    }

    impl Status {
        fn entry(&self, action: ShortcutAction) -> &Entry {
            match action { ShortcutAction::Blur => &self.blur, ShortcutAction::Panel => &self.panel }
        }
        fn entry_mut(&mut self, action: ShortcutAction) -> &mut Entry {
            match action { ShortcutAction::Blur => &mut self.blur, ShortcutAction::Panel => &mut self.panel }
        }
    }

    #[derive(Default)]
    pub struct Runtime(pub Mutex<Status>);

    pub fn status(app: &AppHandle) -> Result<serde_json::Value, String> {
        let runtime = app.state::<Runtime>();
        let status = runtime.0.lock().map_err(|_| "快捷键状态不可用。")?;
        serde_json::to_value(&*status).map_err(|error| format!("读取快捷键状态失败：{error}"))
    }

    fn register(app: &AppHandle, key: &str, action: ShortcutAction) -> Result<(), String> {
        let shortcut = parse(key)?;
        app.global_shortcut().on_shortcut(shortcut, move |app, pressed, event| {
            if event.state != ShortcutState::Pressed { return; }
            let app = app.clone();
            let pressed = *pressed;
            std::thread::spawn(move || {
                let active = {
                    let runtime = app.state::<Runtime>();
                    let Ok(status) = runtime.0.lock() else { return };
                    status.entry(action).registered.as_deref()
                        .and_then(|key| parse(key).ok()) == Some(pressed)
                };
                if !active { return; }
                let result = match action {
                    ShortcutAction::Blur => crate::tray::menu_action(&app, "blur"),
                    ShortcutAction::Panel => crate::tray::toggle_from_shortcut(&app),
                };
                if let Err(error) = result { crate::tray::show_error(&app, &error); }
            });
        }).map_err(|error| format!("快捷键注册失败：{error}"))
    }

    fn unregister(app: &AppHandle, key: &str) -> Result<(), String> {
        app.global_shortcut().unregister(parse(key)?).map_err(|error| format!("无法注销快捷键：{error}"))
    }

    pub fn initialize(app: &AppHandle) {
        let settings = app.state::<crate::AppState>().lock().settings.shortcuts.clone();
        let runtime = app.state::<Runtime>();
        let Ok(mut status) = runtime.0.lock() else { return };
        let validation = settings.validate();
        for action in [ShortcutAction::Blur, ShortcutAction::Panel] {
            let binding = action.binding(&settings);
            if !binding.enabled { continue; }
            let result = validation.clone().and_then(|()| register(app, &binding.accelerator, action));
            let entry = status.entry_mut(action);
            match result {
                Ok(()) => { entry.active = true; entry.registered = Some(binding.accelerator.clone()); }
                Err(error) => entry.error = Some(error),
            }
        }
        status.initialized = true;
        drop(status);
        use tauri::Emitter;
        if let Err(error) = app.emit("shortcut-status", ()) {
            eprintln!("通知快捷键状态失败：{error}");
        }
    }

    pub fn change(
        app: &AppHandle,
        action: ShortcutAction,
        expected: ShortcutBinding,
        updated: ShortcutBinding,
    ) -> Result<crate::model::AppView, String> {
        let runtime = app.state::<Runtime>();
        let mut status = runtime.0.lock().map_err(|_| "快捷键状态不可用。")?;
        if !status.initialized { return Err("快捷键仍在初始化，请稍后重试。".into()); }
        let state = app.state::<crate::AppState>();
        let previous_settings = state.lock().settings.shortcuts.clone();
        if action.binding(&previous_settings) != &expected {
            return Err("快捷键设置已变化，请重新打开设置。".into());
        }
        let mut next_settings = previous_settings.clone();
        *action.binding_mut(&mut next_settings) = updated;
        next_settings.validate()?;
        let entry = status.entry_mut(action);
        let previous = entry.registered.clone();
        let binding = action.binding(&next_settings);
        let next = if binding.enabled { Some(parse(&binding.accelerator)?.to_string()) } else { None };
        let prior = previous.as_deref().map(|key| parse(key).map(|key| key.to_string())).transpose()?;
        let result = change_registration(
            prior.as_deref(), next.as_deref(),
            |key| register(app, key, action),
            |key| unregister(app, key),
            || state.lock().change_shortcuts(&previous_settings, next_settings),
        );
        if let Err(error) = result {
            entry.registered = prior.filter(|key| parse(key).is_ok_and(|shortcut| app.global_shortcut().is_registered(shortcut)));
            entry.active = entry.registered.is_some();
            entry.error = Some(error.clone());
            return Err(error);
        }
        entry.registered = next;
        entry.active = entry.registered.is_some();
        entry.error = None;
        drop(status);
        crate::broadcast(app, &mut state.lock())
    }
}

#[cfg(target_os = "macos")]
pub use macos::{Runtime, change, initialize, status};


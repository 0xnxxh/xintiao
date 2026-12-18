#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn saving_failure_restores_previous_window_protection() {
        let calls = RefCell::new(Vec::new());
        let result = change(false, true, |value| {
            calls.borrow_mut().push(value);
            Ok(())
        }, |_| Err("写入失败".into()));
        assert!(result.unwrap_err().contains("写入失败"));
        assert_eq!(*calls.borrow(), vec![true, false]);
    }

    #[test]
    fn partial_window_failure_also_attempts_rollback() {
        let calls = RefCell::new(Vec::new());
        let result = change(false, true, |value| {
            calls.borrow_mut().push(value);
            if value { Err("窗口失败".into()) } else { Ok(()) }
        }, |_| panic!("不得保存失败的状态"));
        assert!(result.unwrap_err().contains("窗口失败"));
        assert_eq!(*calls.borrow(), vec![true, false]);
    }
}
#[cfg(any(test, target_os = "macos"))]
pub fn change(
    previous: bool,
    next: bool,
    mut apply: impl FnMut(bool) -> Result<(), String>,
    save: impl FnOnce(bool) -> Result<(), String>,
) -> Result<(), String> {
    let result = apply(next).and_then(|()| save(next));
    if let Err(error) = result {
        return match apply(previous) {
            Ok(()) => Err(format!("{error}；已请求恢复之前的窗口保护设置。")),
            Err(rollback) => Err(format!("{error}；恢复之前的窗口保护失败：{rollback}")),
        };
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn apply_to_windows(app: &tauri::AppHandle, enabled: bool) -> Result<(), String> {
    use tauri::Manager;
    for label in [crate::tray::MAIN_LABEL, crate::tray::PANEL_LABEL] {
        let window = app.get_webview_window(label).ok_or_else(|| format!("窗口 {label} 不可用"))?;
        window.set_content_protected(enabled).map_err(|error| format!("无法设置窗口捕获保护：{error}"))?;
    }
    Ok(())
}


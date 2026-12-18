use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LoginItemStatus {
    NotRegistered,
    Enabled,
    RequiresApproval,
    NotFound,
}

#[cfg(any(test, target_os = "macos"))]
fn parse_status(status: isize) -> Result<LoginItemStatus, String> {
    match status {
        0 => Ok(LoginItemStatus::NotRegistered),
        1 => Ok(LoginItemStatus::Enabled),
        2 => Ok(LoginItemStatus::RequiresApproval),
        3 => Ok(LoginItemStatus::NotFound),
        _ => Err(format!("系统返回未知的登录启动状态：{status}")),
    }
}

#[cfg(any(test, target_os = "macos"))]
fn change_status(
    enabled: bool,
    current: LoginItemStatus,
    change: impl FnOnce(bool) -> Result<(), String>,
    read: impl FnOnce() -> Result<LoginItemStatus, String>,
) -> Result<LoginItemStatus, String> {
    let registered = matches!(current, LoginItemStatus::Enabled | LoginItemStatus::RequiresApproval);
    if registered == enabled { return Ok(current) }
    change(enabled)?;
    let updated = read()?;
    if enabled && updated == LoginItemStatus::NotFound {
        return Err("系统仍找不到登录启动服务，请检查应用包和签名。".into());
    }
    Ok(updated)
}

#[cfg(target_os = "macos")]
pub fn status() -> Result<LoginItemStatus, String> {
    use objc2_service_management::SMAppService;
    objc2::rc::autoreleasepool(|_| unsafe { parse_status(SMAppService::mainAppService().status().0) })
}

#[cfg(target_os = "macos")]
pub fn set(enabled: bool) -> Result<LoginItemStatus, String> {
    use objc2_service_management::SMAppService;
    objc2::rc::autoreleasepool(|_| unsafe {
        let service = SMAppService::mainAppService();
        let current = parse_status(service.status().0)?;
        change_status(enabled, current, |value| {
            let result = if value { service.registerAndReturnError() } else { service.unregisterAndReturnError() };
            result.map_err(|error| format!("设置登录启动失败：{}", error.localizedDescription()))
        }, || parse_status(service.status().0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_item_reports_approval_and_never_treats_failure_as_enabled() {
        assert_eq!(parse_status(2).unwrap(), LoginItemStatus::RequiresApproval);
        assert!(parse_status(99).is_err());
        let unchanged = change_status(true, LoginItemStatus::RequiresApproval, |_| panic!("已注册，不应重复注册"), || Ok(LoginItemStatus::Enabled)).unwrap();
        assert_eq!(unchanged, LoginItemStatus::RequiresApproval);
        let failure = change_status(true, LoginItemStatus::NotRegistered, |_| Err("拒绝".into()), || panic!("失败时不应伪装成成功"));
        assert!(failure.unwrap_err().contains("拒绝"));
        let pending = change_status(true, LoginItemStatus::NotRegistered, |enable| {
            assert!(enable);
            Ok(())
        }, || Ok(LoginItemStatus::RequiresApproval)).unwrap();
        assert_eq!(pending, LoginItemStatus::RequiresApproval);
        let disabled = change_status(false, LoginItemStatus::RequiresApproval, |enable| {
            assert!(!enable);
            Ok(())
        }, || Ok(LoginItemStatus::NotRegistered)).unwrap();
        assert_eq!(disabled, LoginItemStatus::NotRegistered);
        let missing = change_status(true, LoginItemStatus::NotFound, |_| Err("签名无效".into()), || panic!("注册失败时不得声称启用"));
        assert!(missing.unwrap_err().contains("签名无效"));
    }
}

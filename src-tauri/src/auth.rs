use std::time::Instant;
use xintiao_core::unlock_policy::UnlockPolicy;

#[derive(Default)]
pub struct AuthSession {
    last_authenticated: Option<Instant>,
}

impl AuthSession {
    pub fn authorize(
        &mut self,
        policy: UnlockPolicy,
        now: Instant,
        authenticate: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let elapsed = self.last_authenticated
            .and_then(|last| now.checked_duration_since(last))
            .map(|duration| duration.as_secs_f64());
        if policy.requires_authentication(elapsed) {
            authenticate()?;
            self.last_authenticated = Some(Instant::now());
        }
        Ok(())
    }

    pub fn clear(&mut self) {
        self.last_authenticated = None;
    }
}

#[cfg(target_os = "macos")]
pub fn authenticate(reason: &str) -> Result<(), String> {
    use std::{sync::mpsc, time::Duration};
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSError, NSString};
    use objc2_local_authentication::{LAContext, LAPolicy};

    objc2::rc::autoreleasepool(|_| {
        let context = unsafe { LAContext::new() };
        let (sender, receiver) = mpsc::channel();
        let callback = RcBlock::new(move |success: Bool, error: *mut NSError| {
            let result = if success.as_bool() {
                Ok(())
            } else {
                let message = unsafe { error.as_ref() }
                    .map(|error| error.localizedDescription().to_string())
                    .unwrap_or_else(|| "系统未通过验证".into());
                Err(format!("身份验证未通过：{message}"))
            };
            let _ = sender.send(result);
        });
        unsafe {
            context.evaluatePolicy_localizedReason_reply(
                LAPolicy::DeviceOwnerAuthentication, &NSString::from_str(reason), &callback,
            );
        }
        match receiver.recv_timeout(Duration::from_secs(120)) {
            Ok(result) => result,
            Err(error) => {
                unsafe { context.invalidate() };
                Err(format!("等待身份验证失败：{error}"))
            }
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use xintiao_core::unlock_policy::UnlockPolicy;

    #[test]
    fn panel_authentication_reuses_only_success_within_the_selected_interval() {
        let start = Instant::now();
        let mut session = AuthSession::default();
        assert!(session.authorize(UnlockPolicy::After1Minute, start, || Err("取消".into())).is_err());
        assert!(session.authorize(UnlockPolicy::After1Minute, start, || Ok(())).is_ok());
        let confirmed = session.last_authenticated.unwrap();
        assert!(session.authorize(UnlockPolicy::After1Minute, confirmed + Duration::from_secs(60), || panic!("不应再次验证")).is_ok());
        assert!(session.authorize(UnlockPolicy::After1Minute, confirmed + Duration::from_secs(61), || Err("取消".into())).is_err());
        assert!(session.authorize(UnlockPolicy::EveryTime, confirmed + Duration::from_secs(20), || Err("取消".into())).is_err());
    }

    #[test]
    fn disabling_or_clearing_session_does_not_create_authorization() {
        let start = Instant::now();
        let mut session = AuthSession::default();
        session.authorize(UnlockPolicy::Off, start, || panic!("关闭验证时不应验证")).unwrap();
        assert!(session.authorize(UnlockPolicy::After5Minutes, start, || Err("取消".into())).is_err());
        session.authorize(UnlockPolicy::EveryTime, start, || Ok(())).unwrap();
        session.clear();
        assert!(session.authorize(UnlockPolicy::After5Minutes, start, || Err("取消".into())).is_err());
    }
}

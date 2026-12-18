//! 规格 3.11：每次打开都验证，或距上次验证超过 1 / 5 / 15 分钟后验证。

use xintiao_core::unlock_policy::UnlockPolicy;

#[test]
fn off_never_asks() {
    assert!(!UnlockPolicy::Off.requires_authentication(None));
    assert!(!UnlockPolicy::Off.requires_authentication(Some(86_400.0)));
}

#[test]
fn every_time_always_asks() {
    assert!(UnlockPolicy::EveryTime.requires_authentication(None));
    assert!(UnlockPolicy::EveryTime.requires_authentication(Some(0.0)));
}

#[test]
fn grace_window() {
    assert!(UnlockPolicy::After5Minutes.requires_authentication(None));
    assert!(!UnlockPolicy::After5Minutes.requires_authentication(Some(299.0)));
    assert!(!UnlockPolicy::After5Minutes.requires_authentication(Some(300.0)));
    assert!(UnlockPolicy::After5Minutes.requires_authentication(Some(301.0)));
    assert!(UnlockPolicy::After1Minute.requires_authentication(Some(61.0)));
    assert!(!UnlockPolicy::After15Minutes.requires_authentication(Some(899.0)));
    // 系统时间被往回拨：不能当作「刚验证过」
    assert!(UnlockPolicy::After15Minutes.requires_authentication(Some(-5.0)));
}

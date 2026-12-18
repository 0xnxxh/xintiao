#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../src/system_events.rs"]
mod system_events;
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../src/clock.rs"]
mod clock;

#[cfg(target_os = "macos")]
fn main() {
    use std::sync::{Arc, Mutex, mpsc};

    use jiff::tz::TimeZone;
    use objc2_foundation::{NSDate, NSDistributedNotificationCenter, NSOperationQueue, NSRunLoop, NSString};
    use xintiao_core::time_clock;
    use xintiao_core::user_profile::UserProfile;
    use xintiao_core::{Instant, Money};

    let name = format!("app.xintiao.test.unlock.{}.{}", std::process::id(), jiff::Timestamp::now().as_nanosecond());
    let queue = NSOperationQueue::mainQueue();
    let (sender, receiver) = mpsc::channel();
    let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
    profile.clock_recording_enabled = Some(true);
    profile.clock_unlock_enabled = Some(true);
    let profile = Arc::new(Mutex::new(profile));
    let state = Arc::clone(&profile);
    let now = Instant::from_timestamp(jiff::Timestamp::now());
    let observer = system_events::register(&name, Some(&queue), move || {
        let mut current = state.lock().unwrap();
        let original = current.clone();
        let applied = clock::unlock(&original, now, &TimeZone::UTC, |updated| {
            *current = updated;
            Ok(())
        });
        let _ = sender.send(applied);
    });
    let center = NSDistributedNotificationCenter::defaultCenter();
    let notification_name = NSString::from_str(&name);
    unsafe {
        center.postNotificationName_object_userInfo_deliverImmediately(&notification_name, None, None, true);
    }
    let run_loop = NSRunLoop::currentRunLoop();
    run_loop.runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(1.0));
    assert_eq!(receiver.try_recv().expect("没有收到私有测试通知").unwrap(), true);
    unsafe {
        center.postNotificationName_object_userInfo_deliverImmediately(&notification_name, None, None, true);
    }
    run_loop.runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.5));
    assert_eq!(receiver.try_recv().expect("没有收到第二次通知").unwrap(), false);
    {
        let mut current = profile.lock().unwrap();
        *current = time_clock::undo(&current, now.adding(30.0)).unwrap();
    }
    unsafe {
        center.postNotificationName_object_userInfo_deliverImmediately(&notification_name, None, None, true);
    }
    run_loop.runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.5));
    assert_eq!(receiver.try_recv().expect("没有收到撤销后的通知").unwrap(), false);
    drop(observer);
    unsafe {
        center.postNotificationName_object_userInfo_deliverImmediately(&notification_name, None, None, true);
    }
    run_loop.runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.5));
    assert!(receiver.try_recv().is_err(), "移除监听后仍收到通知");
    println!("私有分布式通知、自动打卡、去重、撤销及监听移除通过");
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("此检查仅适用于 macOS");
    std::process::exit(1);
}

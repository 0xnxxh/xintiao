use xintiao_core::CivilDate;

pub const TITLE: &str = "发薪日提醒";
pub const BODY: &str = "今天是你设置的发薪日，请以实际到账为准。";
pub const COUNT: usize = 36;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderPlan {
    pub dates: Vec<CivilDate>,
    pub time_zone: String,
    pub missing_holidays: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderStatus {
    pub error: Option<String>,
    pub warning: Option<String>,
}

pub trait ReminderCenter {
    fn alerts_allowed(&mut self) -> Result<bool, String>;
    fn remove_pending(&mut self) -> Result<(), String>;
    fn schedule(&mut self, index: usize, date: CivilDate, time_zone: &str) -> Result<(), String>;
}

pub fn apply_plan(center: &mut impl ReminderCenter, plan: Option<&ReminderPlan>) -> Result<ReminderStatus, String> {
    center.remove_pending().map_err(|error| format!("移除旧提醒失败：{error}"))?;
    let Some(plan) = plan else { return Ok(ReminderStatus::default()) };
    if !center.alerts_allowed()? {
        return Err("发薪日提醒未生效。请在系统设置的「通知」中允许薪跳发送通知。".into());
    }
    for (index, date) in plan.dates.iter().enumerate() {
        if let Err(error) = center.schedule(index, *date, &plan.time_zone) {
            return match center.remove_pending() {
                Ok(()) => Err(format!("安排发薪日提醒失败：{error}")),
                Err(cleanup) => Err(format!("安排发薪日提醒失败：{error}；清除未完成的提醒失败：{cleanup}")),
            };
        }
    }
    Ok(ReminderStatus {
        error: None,
        warning: plan.missing_holidays.then(|| "部分年份的节假日尚未收录，相关提醒按工作制估算；数据更新后请打开薪跳刷新。".into()),
    })
}

pub struct ReminderRunner<C> {
    center: C,
    last: Option<Result<Option<ReminderPlan>, String>>,
    last_succeeded: bool,
}

impl<C: ReminderCenter> ReminderRunner<C> {
    pub fn new(center: C) -> Self { Self { center, last: None, last_succeeded: false } }

    fn should_skip(&self, plan: &Result<Option<ReminderPlan>, String>, force: bool, today: Option<CivilDate>) -> bool {
        if !force && self.last.as_ref() == Some(plan) { return true }
        if !self.last_succeeded { return false }
        if let (Some(Ok(Some(previous))), Ok(Some(next)), Some(today)) = (&self.last, plan, today) {
            return previous.time_zone == next.time_zone
                && previous.missing_holidays == next.missing_holidays
                && previous.dates.first() == Some(&today)
                && !previous.dates.is_empty()
                && previous.dates.len() == next.dates.len()
                && previous.dates[1..] == next.dates[..next.dates.len() - 1];
        }
        false
    }

    fn refresh_at(&mut self, plan: Result<Option<ReminderPlan>, String>, force: bool, today: Option<CivilDate>) -> Option<ReminderStatus> {
        if self.should_skip(&plan, force, today) { return None }
        let unchanged_success = self.last_succeeded && self.last.as_ref() == Some(&plan);
        self.last = Some(plan.clone());
        let result = match &plan {
            Ok(Some(plan)) if unchanged_success => match self.center.alerts_allowed() {
                Ok(true) => Ok(ReminderStatus {
                    error: None,
                    warning: plan.missing_holidays.then(|| "部分年份的节假日尚未收录，相关提醒按工作制估算；数据更新后请打开薪跳刷新。".into()),
                }),
                check => {
                    let error = match check {
                        Ok(false) => "发薪日提醒未生效。请在系统设置的「通知」中允许薪跳发送通知。".into(),
                        Err(error) => error,
                        Ok(true) => unreachable!(),
                    };
                    match self.center.remove_pending() {
                        Ok(()) => Err(error),
                        Err(cleanup) => Err(format!("{error}；移除旧提醒失败：{cleanup}")),
                    }
                }
            },
            Ok(plan) => apply_plan(&mut self.center, plan.as_ref()),
            Err(error) => match self.center.remove_pending() {
                Ok(()) => Err(error.clone()),
                Err(cleanup) => Err(format!("{error}；移除旧提醒失败：{cleanup}")),
            },
        };
        self.last_succeeded = result.is_ok();
        Some(match result {
            Ok(status) => status,
            Err(error) => ReminderStatus { error: Some(error), warning: None },
        })
    }

    #[cfg(test)]
    fn refresh(&mut self, plan: Result<Option<ReminderPlan>, String>, force: bool) -> Option<ReminderStatus> {
        self.refresh_at(plan, force, None)
    }
}

#[cfg(target_os = "macos")]
pub mod macos {
    use std::ptr::NonNull;
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc};
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2::AllocAnyThread;
    use objc2_foundation::{NSArray, NSBundle, NSCalendar, NSCalendarIdentifierGregorian, NSDateComponents, NSError, NSString, NSTimeZone};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNAuthorizationStatus, UNCalendarNotificationTrigger, UNMutableNotificationContent,
        UNNotificationRequest, UNNotificationSetting, UNNotificationSettings, UNNotificationSound, UNUserNotificationCenter,
    };

    use super::{BODY, COUNT, ReminderCenter, TITLE};
    use xintiao_core::CivilDate;
    use tauri::Manager;

    pub struct NativeCenter;

    fn center() -> Result<objc2::rc::Retained<UNUserNotificationCenter>, String> {
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Err("当前运行环境没有应用标识，无法使用系统通知。请从应用包启动。".into());
        }
        Ok(UNUserNotificationCenter::currentNotificationCenter())
    }

    fn error_text(error: *mut NSError) -> Option<String> {
        unsafe { error.as_ref() }.map(|error| error.localizedDescription().to_string())
    }

    pub fn time_zone() -> Result<(jiff::tz::TimeZone, String), String> {
        let name = NSTimeZone::localTimeZone().name().to_string();
        let zone = jiff::tz::TimeZone::get(&name).map_err(|error| format!("无法识别系统时区 {name}：{error}"))?;
        Ok((zone, name))
    }

    pub fn request_permission() -> Result<bool, String> {
        let (sender, receiver) = mpsc::channel();
        let callback = RcBlock::new(move |granted: Bool, error: *mut NSError| {
            let result = match error_text(error) {
                Some(error) => Err(error),
                None => Ok(granted.as_bool()),
            };
            let _ = sender.send(result);
        });
        center()?.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound, &callback,
        );
        receiver.recv_timeout(Duration::from_secs(120)).map_err(|error| format!("等待通知权限结果失败：{error}"))?
    }

    impl ReminderCenter for NativeCenter {
        fn alerts_allowed(&mut self) -> Result<bool, String> {
            let (sender, receiver) = mpsc::channel();
            let callback = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
                let settings = unsafe { settings.as_ref() };
                let status = settings.authorizationStatus();
                let allowed = (status == UNAuthorizationStatus::Authorized || status == UNAuthorizationStatus::Provisional)
                    && settings.alertSetting() == UNNotificationSetting::Enabled;
                let _ = sender.send(allowed);
            });
            center()?.getNotificationSettingsWithCompletionHandler(&callback);
            receiver.recv_timeout(Duration::from_secs(15)).map_err(|error| format!("读取通知权限失败：{error}"))
        }

        fn remove_pending(&mut self) -> Result<(), String> {
            let identifiers: Vec<_> = (0..COUNT).map(|index| NSString::from_str(&format!("xintiao-payday-{index}"))).collect();
            let references: Vec<_> = identifiers.iter().map(|value| &**value).collect();
            center()?.removePendingNotificationRequestsWithIdentifiers(&NSArray::from_slice(&references));
            Ok(())
        }

        fn schedule(&mut self, index: usize, date: CivilDate, time_zone: &str) -> Result<(), String> {
            let zone = NSTimeZone::timeZoneWithName(&NSString::from_str(time_zone)).ok_or("系统时区不可用")?;
            let calendar = NSCalendar::initWithCalendarIdentifier(NSCalendar::alloc(), unsafe { NSCalendarIdentifierGregorian })
                .ok_or("无法创建公历")?;
            calendar.setTimeZone(&zone);
            let components = NSDateComponents::new();
            components.setCalendar(Some(&calendar));
            components.setTimeZone(Some(&zone));
            components.setYear(date.year as isize);
            components.setMonth(date.month as isize);
            components.setDay(date.day as isize);
            components.setHour(9);
            components.setMinute(0);
            let trigger = UNCalendarNotificationTrigger::triggerWithDateMatchingComponents_repeats(&components, false);
            let content = UNMutableNotificationContent::new();
            content.setTitle(&NSString::from_str(TITLE));
            content.setBody(&NSString::from_str(BODY));
            content.setSound(Some(&UNNotificationSound::defaultSound()));
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
                &NSString::from_str(&format!("xintiao-payday-{index}")), &content, Some(&trigger),
            );
            let (sender, receiver) = mpsc::channel();
            let callback = RcBlock::new(move |error: *mut NSError| {
                let _ = sender.send(error_text(error).map_or(Ok(()), Err));
            });
            center()?.addNotificationRequest_withCompletionHandler(&request, Some(&callback));
            receiver.recv_timeout(Duration::from_secs(15)).map_err(|error| format!("等待系统安排提醒失败：{error}"))?
        }
    }

    enum Job {
        Refresh,
        Set(bool, mpsc::Sender<Result<(), String>>),
    }

    pub struct Worker {
        sender: mpsc::Sender<Job>,
        queued: Arc<AtomicBool>,
        force: Arc<AtomicBool>,
    }

    impl Worker {
        pub fn new(app: tauri::AppHandle) -> Self {
            let (sender, receiver) = mpsc::channel();
            let queued = Arc::new(AtomicBool::new(false));
            let force = Arc::new(AtomicBool::new(false));
            let queued_worker = queued.clone();
            let force_worker = force.clone();
            std::thread::spawn(move || {
                let mut runner = super::ReminderRunner::new(NativeCenter);
                while let Ok(job) = receiver.recv() {
                    objc2::rc::autoreleasepool(|_| {
                        match job {
                            Job::Refresh => {
                                queued_worker.store(false, Ordering::SeqCst);
                                let force = force_worker.swap(false, Ordering::SeqCst);
                                if let Err(error) = refresh(&app, &mut runner, force) { eprintln!("发薪提醒更新失败：{error}"); }
                            }
                            Job::Set(enabled, reply) => {
                                let result = set_enabled(&app, &mut runner, enabled);
                                let _ = reply.send(result);
                            }
                        }
                    });
                }
            });
            Self { sender, queued, force }
        }

        pub fn refresh(&self, force: bool) {
            if force { self.force.store(true, Ordering::SeqCst); }
            if !self.queued.swap(true, Ordering::SeqCst) && self.sender.send(Job::Refresh).is_err() {
                self.queued.store(false, Ordering::SeqCst);
                eprintln!("发薪提醒后台任务不可用");
            }
        }

        pub fn set(&self, enabled: bool) -> Result<(), String> {
            let (sender, receiver) = mpsc::channel();
            self.sender.send(Job::Set(enabled, sender)).map_err(|error| format!("发薪提醒后台任务不可用：{error}"))?;
            receiver.recv_timeout(Duration::from_secs(720)).map_err(|error| format!("等待发薪提醒结果失败：{error}"))?
        }
    }

    fn plan(app: &tauri::AppHandle) -> Result<Option<super::ReminderPlan>, String> {
        let state = app.state::<crate::AppState>();
        let model = state.lock();
        if !model.settings.payday_reminder_enabled { return Ok(None) }
        let (zone, name) = time_zone()?;
        let now = xintiao_core::Instant::from_timestamp(jiff::Timestamp::now());
        model.payday_reminder_plan(now, &zone, &name)?.ok_or_else(|| "请先完成薪资设置。".to_string()).map(Some)
    }

    fn publish(app: &tauri::AppHandle, status: Option<super::ReminderStatus>, updating: bool) {
        let state = app.state::<crate::AppState>();
        let mut model = state.lock();
        let changed = status.is_some_and(|status| model.set_reminder_status(status));
        if model.set_reminder_updating(updating) || changed {
            if let Err(error) = crate::broadcast(app, &mut model) { eprintln!("通知发薪提醒状态失败：{error}"); }
        }
    }

    fn refresh(app: &tauri::AppHandle, runner: &mut super::ReminderRunner<NativeCenter>, force: bool) -> Result<(), String> {
        let next = plan(app);
        let today = next.as_ref().ok().and_then(|plan| plan.as_ref()).and_then(|plan| {
            let zone = jiff::tz::TimeZone::get(&plan.time_zone).ok()?;
            xintiao_core::Instant::from_timestamp(jiff::Timestamp::now()).local(&zone).map(|local| local.date)
        });
        if runner.should_skip(&next, force, today) { return Ok(()) }
        publish(app, None, true);
        if let Some(status) = runner.refresh_at(next, force, today) {
            let error = status.error.clone();
            publish(app, Some(status), false);
            if let Some(error) = error { return Err(error) }
        }
        Ok(())
    }

    fn set_enabled(app: &tauri::AppHandle, runner: &mut super::ReminderRunner<NativeCenter>, enabled: bool) -> Result<(), String> {
        if enabled {
            let (zone, name) = time_zone()?;
            let state = app.state::<crate::AppState>();
            let model = state.lock();
            let now = xintiao_core::Instant::from_timestamp(jiff::Timestamp::now());
            model.payday_reminder_plan(now, &zone, &name)?.ok_or("请先完成薪资设置。")?;
            let already_enabled = model.settings.payday_reminder_enabled;
            drop(model);
            if !already_enabled && !request_permission().map_err(|error| format!("请求通知权限失败：{error}"))? {
                return Err("通知权限未开启。请在系统设置的「通知」中允许薪跳发送通知。".into());
            }
            if !runner.center.alerts_allowed()? {
                return Err("通知权限未开启。请在系统设置的「通知」中允许薪跳发送通知。".into());
            }
        }
        let state = app.state::<crate::AppState>();
        let mut model = state.lock();
        model.set_payday_reminder_enabled(enabled)?;
        if let Err(error) = crate::broadcast(app, &mut model) { eprintln!("通知发薪提醒设置失败：{error}"); }
        drop(model);
        refresh(app, runner, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xintiao_core::CivilDate;

    #[derive(Default)]
    struct FakeCenter {
        allowed: bool,
        fail_at: Option<usize>,
        pending: Vec<(usize, CivilDate)>,
        removals: usize,
    }

    impl ReminderCenter for FakeCenter {
        fn alerts_allowed(&mut self) -> Result<bool, String> { Ok(self.allowed) }
        fn remove_pending(&mut self) -> Result<(), String> { self.removals += 1; self.pending.clear(); Ok(()) }
        fn schedule(&mut self, index: usize, date: CivilDate, _: &str) -> Result<(), String> {
            if self.fail_at == Some(index) { return Err("调度失败".into()) }
            self.pending.push((index, date));
            Ok(())
        }
    }

    fn plan() -> ReminderPlan {
        ReminderPlan {
            dates: vec![CivilDate::new(2026, 12, 10), CivilDate::new(2027, 1, 10)],
            time_zone: "Asia/Shanghai".into(),
            missing_holidays: true,
        }
    }

    #[test]
    fn schedules_only_nonfinancial_reminders_and_warns_about_missing_holidays() {
        let mut center = FakeCenter { allowed: true, ..Default::default() };
        let status = apply_plan(&mut center, Some(&plan())).unwrap();
        assert_eq!(center.pending, vec![(0, CivilDate::new(2026, 12, 10)), (1, CivilDate::new(2027, 1, 10))]);
        assert!(status.warning.unwrap().contains("节假日"));
        assert_eq!(TITLE, "发薪日提醒");
        assert!(!BODY.contains("¥"));
    }

    #[test]
    fn denied_or_partial_scheduling_leaves_no_stale_reminders() {
        let mut center = FakeCenter {
            allowed: false, pending: vec![(0, CivilDate::new(2026, 1, 1))], ..Default::default()
        };
        assert!(apply_plan(&mut center, Some(&plan())).is_err());
        assert!(center.pending.is_empty());
        center.allowed = true;
        center.fail_at = Some(1);
        assert!(apply_plan(&mut center, Some(&plan())).is_err());
        assert!(center.pending.is_empty());
    }

    #[test]
    fn disabling_removes_pending_without_requesting_permission() {
        let mut center = FakeCenter { pending: vec![(0, CivilDate::new(2026, 1, 1))], ..Default::default() };
        assert_eq!(apply_plan(&mut center, None).unwrap().warning, None);
        assert!(center.pending.is_empty());
    }

    #[test]
    fn unchanged_plan_is_not_rescheduled_but_changes_are() {
        let mut runner = ReminderRunner::new(FakeCenter { allowed: true, ..Default::default() });
        assert!(runner.refresh(Ok(Some(plan())), false).is_some());
        assert_eq!(runner.center.removals, 1);
        assert!(runner.refresh(Ok(Some(plan())), false).is_none());
        assert_eq!(runner.center.removals, 1);
        assert!(runner.refresh(Ok(Some(plan())), true).is_some());
        assert_eq!(runner.center.removals, 1);
        assert!(runner.refresh(Ok(None), false).is_some());
        assert!(runner.center.pending.is_empty());
    }

    #[test]
    fn due_reminder_is_not_removed_by_refresh_until_the_next_day() {
        let today = CivilDate::new(2026, 12, 10);
        let mut runner = ReminderRunner::new(FakeCenter { allowed: true, ..Default::default() });
        assert!(runner.refresh_at(Ok(Some(plan())), false, Some(today)).is_some());
        let next = ReminderPlan {
            dates: vec![CivilDate::new(2027, 1, 10), CivilDate::new(2027, 2, 10)],
            ..plan()
        };
        assert!(runner.refresh_at(Ok(Some(next.clone())), true, Some(today)).is_none());
        assert_eq!(runner.center.pending[0].1, today);
        assert!(runner.refresh_at(Ok(Some(next)), false, Some(CivilDate::new(2026, 12, 11))).is_some());
        assert_eq!(runner.center.pending[0].1, CivilDate::new(2027, 1, 10));
    }

    #[test]
    fn permission_recheck_does_not_replace_an_unchanged_schedule() {
        let mut runner = ReminderRunner::new(FakeCenter { allowed: true, ..Default::default() });
        assert!(runner.refresh(Ok(Some(plan())), false).is_some());
        assert!(runner.refresh(Ok(Some(plan())), true).is_some());
        assert_eq!(runner.center.removals, 1);
        runner.center.allowed = false;
        assert!(runner.refresh(Ok(Some(plan())), true).unwrap().error.is_some());
        assert!(runner.center.pending.is_empty());
        runner.center.allowed = true;
        assert!(runner.refresh(Ok(Some(plan())), true).unwrap().error.is_none());
        assert_eq!(runner.center.pending.len(), 2);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn system_time_zone_can_be_used_for_reminder_dates() {
        let (_, name) = macos::time_zone().unwrap();
        assert!(!name.is_empty());
    }
}

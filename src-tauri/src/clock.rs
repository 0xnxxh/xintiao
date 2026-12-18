use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use xintiao_core::overtime::OvertimeKind;
use xintiao_core::time_clock::{self, ClockEntry};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::work_calendar::Holidays;
use xintiao_core::{CivilDate, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    In,
    Out,
    OutConfirmed,
    Undo,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RecordAction {
    Save {
        date: CivilDate,
        start_time: String,
        end_date: Option<CivilDate>,
        end_time: Option<String>,
        expected: Option<ClockEntry>,
        confirm_long: bool,
    },
    Remove { date: CivilDate, expected: ClockEntry },
}

fn unchanged_time(original: Instant, date: CivilDate, text: &str, timezone: &TimeZone, allow_other_date: bool) -> bool {
    original.local(timezone).is_some_and(|local| {
        (allow_other_date || local.date == date)
            && (text.trim() == format!("{:02}:{:02}:{:02}", local.hour, local.minute, local.second)
                || (local.second == 0 && text.trim() == format!("{:02}:{:02}", local.hour, local.minute)))
    })
}

pub fn record(
    profile: &UserProfile,
    action: RecordAction,
    now: Instant,
    timezone: &TimeZone,
) -> Result<UserProfile, String> {
    match action {
        RecordAction::Save { date, start_time, end_date, end_time, expected, confirm_long } => {
            let started_at = match expected.filter(|entry| unchanged_time(entry.started_at, date, &start_time, timezone, true)) {
                Some(entry) => entry.started_at,
                None => time_clock::parse_local(date, start_time.trim(), timezone).map_err(|error| error.to_string())?,
            };
            let ended_at = match (end_date, end_time) {
                (Some(end_date), Some(end_time)) => {
                    let original = expected.and_then(|entry| entry.ended_at)
                        .filter(|value| unchanged_time(*value, end_date, &end_time, timezone, false));
                    Some(match original {
                        Some(value) => value,
                        None => time_clock::parse_local(end_date, end_time.trim(), timezone).map_err(|error| error.to_string())?,
                    })
                }
                (None, None) => None,
                _ => return Err("请填写完整的下班日期和时间。".into()),
            };
            let updated = time_clock::save(profile, date, started_at, ended_at, expected.as_ref(), now, timezone)
                .map_err(|error| error.to_string())?;
            if ended_at.is_some_and(|end| end.since(started_at) > 24.0 * 3600.0) && !confirm_long {
                return Err("打卡间隔超过 24 小时，请核对后确认。".into());
            }
            Ok(updated)
        }
        RecordAction::Remove { date, expected } => {
            let matches: Vec<_> = profile.clock_entries.iter().flatten().filter(|entry| entry.work_date == date).collect();
            if matches != [&expected] { return Err("打卡记录已变化，请重新打开。".into()); }
            time_clock::remove(profile, date).map_err(|error| error.to_string())
        }
    }
}

pub fn confirm_target(profile: &UserProfile, expected: Option<&ClockEntry>) -> Result<(), String> {
    let open: Vec<_> = profile.clock_entries.iter().flatten().filter(|entry| entry.ended_at.is_none()).collect();
    if expected.is_none() || open.as_slice() != [expected.unwrap()] {
        return Err("打卡记录已变化，请重新核对。".into());
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OvertimePreview {
    pub entry: ClockEntry,
    pub minutes: i32,
    pub kind: OvertimeKind,
    pub holidays_missing: bool,
}

pub fn overtime_preview(
    profile: &UserProfile,
    date: CivilDate,
    holidays: Option<&Holidays>,
    timezone: &TimeZone,
) -> Result<OvertimePreview, String> {
    let suggestion = time_clock::available_overtime_suggestion(
        profile, date, holidays.unwrap_or(&Holidays::new()), timezone,
    ).map_err(|error| error.to_string())?
        .ok_or("未发现可估算的加班时长，或打卡未结束、已有加班记录。")?;
    let entry = *profile.clock_entries.iter().flatten().find(|entry| entry.work_date == date)
        .ok_or("打卡记录已变化，请重新打开。")?;
    Ok(OvertimePreview {
        entry,
        minutes: suggestion.minutes,
        kind: suggestion.kind,
        holidays_missing: profile.follows_holidays && holidays.is_none(),
    })
}

pub fn check_overtime_preview(
    profile: &UserProfile,
    expected: &OvertimePreview,
    holidays: Option<&Holidays>,
    timezone: &TimeZone,
) -> Result<(), String> {
    match overtime_preview(profile, expected.entry.work_date, holidays, timezone) {
        Ok(current) if current == *expected => Ok(()),
        _ => Err("打卡或加班估算已变化，请重新估算。".into()),
    }
}

#[cfg(any(test, target_os = "macos"))]
pub fn unlock(
    profile: &UserProfile,
    now: Instant,
    timezone: &TimeZone,
    save: impl FnOnce(UserProfile) -> Result<(), String>,
) -> Result<bool, String> {
    let updated = time_clock::clock_in_on_unlock(profile, now, timezone).map_err(|error| error.to_string())?;
    if let Some(updated) = updated {
        save(updated)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn apply(
    profile: &UserProfile,
    action: Action,
    now: Instant,
    timezone: &TimeZone,
    holidays: Result<Option<&Holidays>, String>,
) -> Result<(UserProfile, Option<String>), String> {
    if action == Action::In && profile.clock_recording_enabled != Some(true) {
        return Err("请先在设置中启用打卡。".into());
    }
    if action == Action::Out && profile.clock_entries.iter().flatten()
        .any(|entry| entry.ended_at.is_none() && now.since(entry.started_at) > 24.0 * 3600.0)
    {
        return Err("打卡间隔超过 24 小时，请核对后确认。".into());
    }
    let updated = match action {
        Action::In => time_clock::clock_in(profile, now, timezone),
        Action::Out | Action::OutConfirmed => time_clock::clock_out(profile, now),
        Action::Undo => time_clock::undo(profile, now),
    }
    .map_err(|error| error.to_string())?;
    if action == Action::Undo {
        let changed = profile.clock_undo.as_ref().and_then(|undo| undo.generated_overtime.as_ref()).is_some_and(|item| {
            profile.overtime_entries.as_deref().unwrap_or(&[]).iter().filter(|entry| entry.id == item.id).collect::<Vec<_>>()
                != vec![item]
        });
        return Ok((updated, changed.then(|| "自动加班记录已修改或删除，撤销下班时未处理，请核对。".into())));
    }
    if !matches!(action, Action::Out | Action::OutConfirmed)
        || profile.clock_recording_enabled != Some(true) || profile.clock_auto_overtime_enabled != Some(true) {
        return Ok((updated, None));
    }
    let date = updated.clock_undo.as_ref().expect("下班打卡应生成撤销记录").entry.work_date;
    if profile.overtime_entries.as_deref().unwrap_or(&[]).iter().any(|entry| entry.date == date) {
        return Ok((updated, Some("当日已有加班记录，未重复生成。".into())));
    }
    let result = holidays.and_then(|data| {
        time_clock::record_automatic_overtime(&updated, data, timezone).map_err(|error| error.to_string())
    });
    match result {
        Ok(with_overtime) => {
            let notice = match with_overtime.clock_undo.as_ref().and_then(|undo| undo.generated_overtime.as_ref()) {
                Some(_) => "已自动记录加班，请核对时长、类型和休息时间。".into(),
                None => "没有可自动记录的加班时长。".into(),
            };
            Ok((with_overtime, Some(notice)))
        }
        Err(error) => Ok((updated, Some(format!("下班已记录，自动加班未保存：{error}")))),
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;
    use xintiao_core::time_clock;
    use xintiao_core::user_profile::UserProfile;
    use xintiao_core::{Instant, Money};

    use super::*;

    #[test]
    fn clock_overtime_preview_is_not_saved_and_rejects_stale_records_and_conflicts() {
        let timezone = TimeZone::UTC;
        let date = CivilDate::new(2026, 11, 18);
        let start = time_clock::parse_local(date, "09:00", &timezone).unwrap();
        let end = time_clock::parse_local(date, "19:30", &timezone).unwrap();
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        profile.schedule = xintiao_core::earnings_clock::WorkSchedule::new(9 * 3600, 18 * 3600);
        profile.clock_entries = Some(vec![ClockEntry { work_date: date, started_at: start, ended_at: Some(end) }]);
        let preview = overtime_preview(&profile, date, None, &timezone).unwrap();
        assert_eq!(preview.minutes, 90);
        assert!(preview.holidays_missing);
        assert!(profile.overtime_entries.is_none());
        assert!(check_overtime_preview(&profile, &preview, None, &timezone).is_ok());
        let mut changed = profile.clone();
        changed.clock_entries.as_mut().unwrap()[0].ended_at = Some(end.adding(60.0));
        assert!(check_overtime_preview(&changed, &preview, None, &timezone).is_err());
        let holidays = Holidays::new();
        assert!(check_overtime_preview(&profile, &preview, Some(&holidays), &timezone).is_err());
        changed = profile.clone();
        changed.overtime_entries = Some(vec![xintiao_core::overtime::OvertimeEntry::new(date, 30, xintiao_core::overtime::OvertimeKind::Weekday)]);
        assert!(check_overtime_preview(&changed, &preview, None, &timezone).is_err());
        profile.clock_entries.as_mut().unwrap()[0].ended_at = None;
        assert!(overtime_preview(&profile, date, None, &timezone).is_err());
    }

    #[test]
    fn unlock_event_saves_only_once_and_reports_write_failure() {
        let timezone = TimeZone::UTC;
        let date = CivilDate::new(2026, 11, 18);
        let start = time_clock::parse_local(date, "09:00", &timezone).unwrap();
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let mut saved = None;
        assert_eq!(unlock(&profile, start, &timezone, |updated| { saved = Some(updated); Ok(()) }).unwrap(), false);
        assert!(saved.is_none());
        profile.clock_recording_enabled = Some(true);
        profile.clock_unlock_enabled = Some(true);
        assert!(unlock(&profile, start, &timezone, |_| Err("存储失败".into())).unwrap_err().contains("存储失败"));
        assert!(profile.clock_entries.is_none());
        assert!(unlock(&profile, start, &timezone, |updated| { saved = Some(updated); Ok(()) }).unwrap());
        let recorded = saved.unwrap();
        assert_eq!(recorded.clock_entries.as_ref().unwrap()[0].started_at, start);
        let undone = time_clock::undo(&recorded, start.adding(30.0)).unwrap();
        assert!(!unlock(&undone, start.adding(120.0), &timezone, |_| panic!("撤销后当天不能再次自动打卡")).unwrap());
        assert!(unlock(&recorded, start.adding(86400.0), &timezone, |_| panic!("未下班时不能覆盖记录")).is_err());
    }

    #[test]
    fn manual_clock_records_preserve_seconds_and_reject_stale_edits() {
        let timezone = TimeZone::UTC;
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let date = xintiao_core::CivilDate::new(2026, 11, 18);
        let now = time_clock::parse_local(date, "23:00", &timezone).unwrap();
        let action = RecordAction::Save {
            date, start_time: "09:30:25".into(), end_date: Some(date), end_time: Some("18:00".into()),
            expected: None, confirm_long: false,
        };
        let recorded = record(&profile, action, now, &timezone).unwrap();
        let original = recorded.clock_entries.as_ref().unwrap()[0];
        let changed = record(&recorded, RecordAction::Save {
            date, start_time: "09:30:25".into(), end_date: Some(date), end_time: Some("19:00".into()),
            expected: Some(original), confirm_long: false,
        }, now, &timezone).unwrap();
        assert_eq!(changed.clock_entries.as_ref().unwrap()[0].started_at, original.started_at);
        assert!(record(&changed, RecordAction::Remove { date, expected: original }, now, &timezone).is_err());
        assert_eq!(profile.clock_entries, None);
    }

    #[test]
    fn manual_clock_edit_preserves_fractional_seconds_when_picker_omits_zero_seconds() {
        let timezone = TimeZone::UTC;
        let date = CivilDate::new(2026, 11, 18);
        let start = time_clock::parse_local(date, "09:30", &timezone).unwrap().adding(0.25);
        let end = time_clock::parse_local(date, "18:00", &timezone).unwrap();
        let original = ClockEntry { work_date: date, started_at: start, ended_at: Some(end) };
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        profile.clock_entries = Some(vec![original]);
        let changed = record(&profile, RecordAction::Save {
            date, start_time: "09:30".into(), end_date: Some(date), end_time: Some("18:01".into()),
            expected: Some(original), confirm_long: false,
        }, end.adding(3600.0), &timezone).unwrap();
        assert_eq!(changed.clock_entries.as_ref().unwrap()[0].started_at, start);
    }

    #[test]
    fn manual_clock_records_reject_future_and_require_long_shift_confirmation() {
        let timezone = TimeZone::UTC;
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let date = xintiao_core::CivilDate::new(2026, 11, 18);
        let next = date.adding_days(1);
        let now = time_clock::parse_local(next, "22:00", &timezone).unwrap();
        let action = |confirm_long| RecordAction::Save {
            date, start_time: "09:00".into(), end_date: Some(next), end_time: Some("10:00".into()),
            expected: None, confirm_long,
        };
        assert!(record(&profile, action(false), now, &timezone).is_err());
        assert!(record(&profile, action(true), now, &timezone).is_ok());
        let future = RecordAction::Save {
            date, start_time: "09:00".into(), end_date: Some(next), end_time: Some("23:00".into()),
            expected: None, confirm_long: true,
        };
        assert!(record(&profile, future, now, &timezone).is_err());
    }

    #[test]
    fn late_clock_out_requires_confirmation_and_can_end_after_disabling_recording() {
        let timezone = TimeZone::UTC;
        let mut profile = UserProfile::new("beijing", Money::from_yuan(30_000));
        profile.clock_recording_enabled = Some(true);
        let start = Instant::from_unix_seconds(1_773_649_200.0);
        let (mut started, _) = apply(&profile, Action::In, start, &timezone, Ok(None)).unwrap();
        started.clock_recording_enabled = Some(false);
        let end = start.adding(25.0 * 3600.0);
        assert!(apply(&started, Action::Out, end, &timezone, Ok(None)).unwrap_err().contains("超过 24 小时"));
        assert!(started.clock_entries.as_ref().unwrap()[0].ended_at.is_none());
        let (ended, _) = apply(&started, Action::OutConfirmed, end, &timezone, Ok(None)).unwrap();
        assert_eq!(ended.clock_entries.as_ref().unwrap()[0].ended_at, Some(end));
        assert!(apply(&profile, Action::In, end, &timezone, Ok(None)).is_ok());
        assert!(apply(&started, Action::In, end, &timezone, Ok(None)).is_err());
    }

    #[test]
    fn late_clock_out_confirmation_rejects_a_changed_open_record() {
        let timezone = TimeZone::UTC;
        let mut profile = UserProfile::new("beijing", Money::from_yuan(30_000));
        profile.clock_recording_enabled = Some(true);
        let start = Instant::from_unix_seconds(1_773_649_200.0);
        let (mut started, _) = apply(&profile, Action::In, start, &timezone, Ok(None)).unwrap();
        let expected = started.clock_entries.as_ref().unwrap()[0];
        assert!(confirm_target(&started, Some(&expected)).is_ok());
        started.clock_entries.as_mut().unwrap()[0].started_at = start.adding(60.0);
        assert!(confirm_target(&started, Some(&expected)).is_err());
        assert!(confirm_target(&started, None).is_err());
    }

    #[test]
    fn clock_in_out_and_undo_preserve_records() {
        let timezone = TimeZone::UTC;
        let mut profile = UserProfile::new("beijing", Money::from_yuan(30_000));
        profile.clock_recording_enabled = Some(true);
        let start = Instant::from_unix_seconds(1_773_649_200.0);
        let (started, _) = apply(&profile, Action::In, start, &timezone, Ok(None)).unwrap();
        let end = start.adding(36_000.0);
        let (ended, _) = apply(&started, Action::Out, end, &timezone, Ok(None)).unwrap();
        assert_eq!(ended.clock_entries.as_ref().unwrap()[0].ended_at, Some(end));
        let (undone, _) = apply(&ended, Action::Undo, end.adding(10.0), &timezone, Ok(None)).unwrap();
        assert_eq!(undone.clock_entries.as_ref().unwrap()[0].ended_at, None);
        assert!(time_clock::undo_candidate(&undone, end.adding(10.0)).is_none());
    }

    #[test]
    fn missing_holidays_does_not_discard_clock_out() {
        let timezone = TimeZone::UTC;
        let mut profile = UserProfile::new("beijing", Money::from_yuan(30_000));
        profile.clock_recording_enabled = Some(true);
        profile.clock_auto_overtime_enabled = Some(true);
        let start = Instant::from_unix_seconds(1_773_649_200.0);
        let (started, _) = apply(&profile, Action::In, start, &timezone, Ok(None)).unwrap();
        let end = start.adding(36_000.0);
        let (ended, notice) = apply(&started, Action::Out, end, &timezone, Ok(None)).unwrap();
        assert_eq!(ended.clock_entries.as_ref().unwrap()[0].ended_at, Some(end));
        assert!(notice.unwrap().contains("自动加班未保存"));
    }

    #[test]
    fn auto_overtime_is_removed_on_undo_unless_user_changed_it() {
        let timezone = TimeZone::UTC;
        let mut profile = UserProfile::new("beijing", Money::from_yuan(30_000));
        profile.clock_recording_enabled = Some(true);
        profile.clock_auto_overtime_enabled = Some(true);
        let start = Instant::from_unix_seconds(1_773_649_200.0);
        let (started, _) = apply(&profile, Action::In, start, &timezone, Ok(None)).unwrap();
        let end = start.adding(43_200.0);
        let holidays = Holidays::new();
        let (ended, notice) = apply(&started, Action::Out, end, &timezone, Ok(Some(&holidays))).unwrap();
        assert!(notice.unwrap().contains("已自动记录"));
        assert_eq!(ended.overtime_entries.as_ref().unwrap().len(), 1);
        let (undone, _) = apply(&ended, Action::Undo, end.adding(10.0), &timezone, Ok(None)).unwrap();
        assert!(undone.overtime_entries.as_ref().unwrap().is_empty());

        let mut changed = ended;
        changed.overtime_entries.as_mut().unwrap()[0].minutes += 1;
        let (undone, notice) = apply(&changed, Action::Undo, end.adding(10.0), &timezone, Ok(None)).unwrap();
        assert_eq!(undone.overtime_entries.as_ref().unwrap().len(), 1);
        assert!(notice.unwrap().contains("已修改或删除"));
    }
}

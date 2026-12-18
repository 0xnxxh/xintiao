mod common;

use common::*;
use jiff::tz::TimeZone;
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind, OvertimeRules};
use xintiao_core::time_clock::{clock_in, live_overtime, parse_local};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::work_calendar::{HolidayKind, Holidays};

fn calendar() -> TimeZone {
    TimeZone::fixed(jiff::tz::offset(8))
}

#[test]
fn live_estimate_uses_billing_rules_without_saving() {
    let tz = calendar();
    let date = day(2026, 11, 18);
    let start = parse_local(date, "09:30", &tz).unwrap();
    let now = parse_local(date, "19:15", &tz).unwrap();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    profile.clock_auto_overtime_enabled = Some(true);
    profile = clock_in(&profile, start, &tz).unwrap();
    let estimate = live_overtime(&profile, now, Some(&Holidays::new()), &tz).unwrap().unwrap();
    assert_eq!(estimate.entry.minutes, 45);
    assert_eq!(estimate.paid_minutes, 0);
    assert_eq!(estimate.fee, yuan(0));
    assert_eq!(profile.overtime_entries, None);
}

#[test]
fn live_estimate_avoids_duplicates_and_requires_holiday_data() {
    let tz = calendar();
    let date = day(2026, 11, 18);
    let start = parse_local(date, "09:30", &tz).unwrap();
    let now = parse_local(date, "20:00", &tz).unwrap();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    profile.clock_auto_overtime_enabled = Some(true);
    profile = clock_in(&profile, start, &tz).unwrap();
    assert!(live_overtime(&profile, now, None, &tz).is_err());
    profile.overtime_entries = Some(vec![OvertimeEntry::new(date, 60, OvertimeKind::Weekday)]);
    assert_eq!(live_overtime(&profile, now, Some(&Holidays::new()), &tz), Ok(None));
    profile.clock_recording_enabled = Some(false);
    profile.overtime_entries = None;
    assert_eq!(live_overtime(&profile, now, Some(&Holidays::new()), &tz), Ok(None));
}

#[test]
fn rest_day_and_earlier_monthly_cap_apply() {
    let tz = calendar();
    let date = day(2026, 11, 18);
    let start = parse_local(date, "09:00", &tz).unwrap();
    let now = parse_local(date, "11:00", &tz).unwrap();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    let mut rules = OvertimeRules::standard();
    rules.monthly_cap_minutes = Some(120);
    profile.overtime_rules = Some(rules);
    profile.overtime_entries = Some(vec![
        OvertimeEntry::new(day(2026, 11, 17), 60, OvertimeKind::Weekday),
        OvertimeEntry::new(day(2026, 11, 19), 60, OvertimeKind::Weekday),
    ]);
    profile = clock_in(&profile, start, &tz).unwrap();
    let holidays = Holidays::from([(date, HolidayKind::Statutory)]);
    let estimate = live_overtime(&profile, now, Some(&holidays), &tz).unwrap().unwrap();
    assert_eq!(estimate.entry.kind, OvertimeKind::StatutoryHoliday);
    assert_eq!(estimate.entry.minutes, 120);
    assert_eq!(estimate.paid_minutes, 60);
    assert_eq!(estimate.fee, yuan(300));
}

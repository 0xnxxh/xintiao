mod common;

use common::*;
use jiff::tz::TimeZone;
use xintiao_core::earnings_clock::WorkSchedule;
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind};
use xintiao_core::time_clock::{clock_in, clock_out, parse_local, record_automatic_overtime, undo};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::work_calendar::{HolidayKind, Holidays};
use xintiao_core::{Instant, Money};

fn local() -> TimeZone {
    TimeZone::fixed(jiff::tz::offset(8))
}

fn closed_profile() -> UserProfile {
    let tz = local();
    let date = day(2026, 11, 18);
    let start = parse_local(date, "09:30", &tz).unwrap();
    let end = parse_local(date, "20:00", &tz).unwrap();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    profile = clock_in(&profile, start, &tz).unwrap();
    clock_out(&profile, end).unwrap()
}

fn no_holidays() -> Holidays {
    Holidays::new()
}

/// 下班打卡 30 秒后（仍在可撤销时间内）。
fn undo_time(profile: &UserProfile) -> Instant {
    profile.clock_undo.as_ref().map(|u| u.recorded_at).unwrap().adding(30.0)
}

fn first_overtime(profile: &UserProfile) -> Option<&OvertimeEntry> {
    profile.overtime_entries.as_ref().and_then(|e| e.first())
}

#[test]
fn automatic_overtime_is_opt_in_and_persists_with_undo() {
    let tz = local();
    let mut profile = closed_profile();
    assert_eq!(profile.clock_auto_overtime_enabled, None);
    assert_eq!(record_automatic_overtime(&profile, Some(&no_holidays()), &tz).unwrap().overtime_entries, None);
    profile.clock_auto_overtime_enabled = Some(true);
    let recorded = record_automatic_overtime(&profile, Some(&no_holidays()), &tz).unwrap();
    let overtime = first_overtime(&recorded).unwrap();
    assert_eq!(overtime.minutes, 90);
    assert_eq!(overtime.kind, OvertimeKind::Weekday);
    assert_eq!(overtime.clock_derived, Some(true));
    assert_eq!(recorded.overtime_results().unwrap().first().map(|r| r.fee), Some(yuan(150)));
    let restored: UserProfile = serde_json::from_slice(&serde_json::to_vec(&recorded).unwrap()).unwrap();
    assert_eq!(restored.clock_auto_overtime_enabled, Some(true));
    let undone = undo(&restored, undo_time(&restored)).unwrap();
    assert_eq!(undone.clock_entries.as_ref().and_then(|e| e.first()).and_then(|e| e.ended_at), None);
    assert_eq!(undone.overtime_entries.as_ref().map(|e| e.is_empty()), Some(true));
}

#[test]
fn legacy_profile_and_undo_decode_without_new_fields() {
    let mut old = closed_profile();
    old.overtime_entries = Some(vec![OvertimeEntry::new(day(2026, 11, 18), 45, OvertimeKind::Weekday)]);
    let data = serde_json::to_vec(&old).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&data).unwrap();
    let json = value.as_object().unwrap();
    assert!(json.get("clockAutoOvertimeEnabled").is_none());
    let undo = json.get("clockUndo").and_then(|v| v.as_object()).unwrap();
    assert!(undo.get("generatedOvertime").is_none());
    let entries = json.get("overtimeEntries").and_then(|v| v.as_array()).unwrap();
    assert!(entries.iter().all(|e| e.is_object()));
    assert!(entries.first().and_then(|e| e.get("clockDerived")).is_none());
    let restored: UserProfile = serde_json::from_slice(&data).unwrap();
    assert_eq!(restored.clock_auto_overtime_enabled, None);
    assert_eq!(restored.clock_undo.as_ref().and_then(|u| u.generated_overtime.as_ref()), None);
    assert_eq!(first_overtime(&restored).and_then(|e| e.clock_derived), None);
}

#[test]
fn existing_or_edited_overtime_is_never_overwritten_or_removed() {
    let tz = local();
    let mut profile = closed_profile();
    profile.clock_auto_overtime_enabled = Some(true);
    let date = day(2026, 11, 18);
    let manual = OvertimeEntry { paid_next_month: true, ..OvertimeEntry::new(date, 60, OvertimeKind::Weekday) };
    profile.overtime_entries = Some(vec![manual.clone()]);
    let skipped = record_automatic_overtime(&profile, Some(&no_holidays()), &tz).unwrap();
    assert_eq!(skipped.overtime_entries, Some(vec![manual.clone()]));
    let manual_undo = undo(&skipped, undo_time(&skipped)).unwrap();
    assert_eq!(manual_undo.overtime_entries, Some(vec![manual]));

    profile.overtime_entries = None;
    let mut recorded = record_automatic_overtime(&profile, Some(&no_holidays()), &tz).unwrap();
    recorded.overtime_entries.as_mut().unwrap()[0].minutes = 120;
    let edited = recorded.overtime_entries.clone();
    let undone = undo(&recorded, undo_time(&recorded)).unwrap();
    assert_eq!(undone.overtime_entries, edited);

    recorded.overtime_entries = Some(vec![]);
    let deleted_undo = undo(&recorded, undo_time(&recorded)).unwrap();
    assert_eq!(deleted_undo.overtime_entries.as_ref().map(|e| e.is_empty()), Some(true));
}

#[test]
fn missing_holidays_and_invalid_time_do_not_fabricate_overtime() {
    let tz = local();
    let mut profile = closed_profile();
    profile.clock_auto_overtime_enabled = Some(true);
    assert!(record_automatic_overtime(&profile, None, &tz).is_err());
    assert!(profile.clock_entries.as_ref().and_then(|e| e.first()).and_then(|e| e.ended_at).is_some());
    assert_eq!(profile.overtime_entries, None);
    profile.follows_holidays = false;
    let recorded = record_automatic_overtime(&profile, None, &tz).unwrap();
    assert_eq!(first_overtime(&recorded).map(|e| e.minutes), Some(90));
}

#[test]
fn rest_day_and_disabled_recording_respect_rules() {
    let tz = local();
    let mut profile = closed_profile();
    profile.clock_auto_overtime_enabled = Some(true);
    let date = day(2026, 11, 18);
    let holidays = Holidays::from([(date, HolidayKind::Statutory)]);
    let rest = record_automatic_overtime(&profile, Some(&holidays), &tz).unwrap();
    assert_eq!(first_overtime(&rest).map(|e| e.kind), Some(OvertimeKind::StatutoryHoliday));
    assert_eq!(first_overtime(&rest).map(|e| e.minutes), Some(630));
    profile.clock_recording_enabled = Some(false);
    assert_eq!(record_automatic_overtime(&profile, Some(&no_holidays()), &tz).unwrap().overtime_entries, None);
}

#[test]
fn short_overtime_is_recorded_but_still_subject_to_threshold() {
    let tz = local();
    let date = day(2026, 11, 18);
    let start = parse_local(date, "09:30", &tz).unwrap();
    let end = parse_local(date, "18:50", &tz).unwrap();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    profile = clock_in(&profile, start, &tz).unwrap();
    profile = clock_out(&profile, end).unwrap();
    profile.clock_auto_overtime_enabled = Some(true);
    let recorded = record_automatic_overtime(&profile, Some(&no_holidays()), &tz).unwrap();
    assert_eq!(first_overtime(&recorded).map(|e| e.minutes), Some(20));
    assert_eq!(recorded.overtime_results().unwrap().first().map(|r| r.paid_minutes), Some(0));
    assert_eq!(recorded.overtime_results().unwrap().first().map(|r| r.fee), Some(Money::ZERO));
}

#[test]
fn overnight_clock_out_records_overtime_on_the_work_date() {
    let tz = local();
    let date = day(2026, 12, 31);
    let start = parse_local(date, "22:00", &tz).unwrap();
    let end = parse_local(day(2027, 1, 1), "07:15", &tz).unwrap();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.start_year = Some(2026);
    profile.clock_recording_enabled = Some(true);
    profile.clock_auto_overtime_enabled = Some(true);
    profile.schedule = WorkSchedule::new(22 * 3600, 6 * 3600);
    profile = clock_in(&profile, start, &tz).unwrap();
    profile = clock_out(&profile, end).unwrap();
    let recorded = record_automatic_overtime(&profile, Some(&no_holidays()), &tz).unwrap();
    assert_eq!(first_overtime(&recorded).map(|e| e.date), Some(date));
    assert_eq!(first_overtime(&recorded).map(|e| e.minutes), Some(75));
    assert_eq!(first_overtime(&recorded).map(OvertimeEntry::payment_month), Some(day(2026, 12, 1)));
}

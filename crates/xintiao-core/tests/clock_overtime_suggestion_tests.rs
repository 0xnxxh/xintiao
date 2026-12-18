mod common;

use std::collections::BTreeMap;

use common::*;
use jiff::tz::TimeZone;
use xintiao_core::earnings_clock::WorkSchedule;
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind};
use xintiao_core::time_clock::{
    ClockEntry, ClockOvertimeSuggestion, available_overtime_suggestion, clock_in, clock_out, overtime_suggestion,
    parse_local, undo,
};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::work_calendar::{HolidayKind, Holidays, WorkCalendar};
use xintiao_core::{CivilDate, Instant, Result};

fn local() -> TimeZone {
    TimeZone::fixed(jiff::tz::offset(8))
}

fn time(date: CivilDate, text: &str) -> Instant {
    parse_local(date, text, &local()).unwrap()
}

/// 标准工时、默认日历、东八区下的加班建议。
fn standard_suggestion(entry: &ClockEntry) -> Result<Option<ClockOvertimeSuggestion>> {
    overtime_suggestion(entry, &WorkSchedule::STANDARD, &WorkCalendar::default(), &local())
}

#[test]
fn weekday_uses_actual_time_after_scheduled_end() {
    let date = day(2026, 11, 18);
    let start = time(date, "09:30");
    let end = time(date, "20:07:45");
    let entry = ClockEntry { work_date: date, started_at: start, ended_at: Some(end) };
    let suggestion = standard_suggestion(&entry).unwrap().unwrap();
    assert_eq!(suggestion.minutes, 97);
    assert_eq!(suggestion.kind, OvertimeKind::Weekday);
    let late_start = ClockEntry { work_date: date, started_at: time(date, "19:00"), ended_at: Some(end) };
    assert_eq!(standard_suggestion(&late_start).unwrap().map(|s| s.minutes), Some(67));
    let early_end = ClockEntry { work_date: date, started_at: start, ended_at: Some(time(date, "18:30")) };
    assert_eq!(standard_suggestion(&early_end), Ok(None));
    let short_end = ClockEntry { work_date: date, started_at: start, ended_at: Some(time(date, "18:30:59")) };
    assert_eq!(standard_suggestion(&short_end), Ok(None));
}

#[test]
fn rest_and_statutory_days_use_the_entire_clock_interval() {
    let date = day(2026, 11, 21);
    let entry = ClockEntry { work_date: date, started_at: time(date, "09:00"), ended_at: Some(time(date, "12:45")) };
    let rest = standard_suggestion(&entry).unwrap().unwrap();
    assert_eq!(rest.kind, OvertimeKind::RestDay);
    assert_eq!(rest.minutes, 225);
    let holiday =
        WorkCalendar { holidays: Holidays::from([(date, HolidayKind::Statutory)]), ..WorkCalendar::default() };
    let statutory = overtime_suggestion(&entry, &WorkSchedule::STANDARD, &holiday, &local()).unwrap().unwrap();
    assert_eq!(statutory.kind, OvertimeKind::StatutoryHoliday);
    assert_eq!(statutory.minutes, 225);
    let adjusted = WorkCalendar {
        holidays: Holidays::from([(date, HolidayKind::Statutory)]),
        overrides: BTreeMap::from([(date, true)]),
        ..WorkCalendar::default()
    };
    assert_eq!(overtime_suggestion(&entry, &WorkSchedule::STANDARD, &adjusted, &local()), Ok(None));
}

#[test]
fn overnight_shift_uses_prior_work_date_across_years() {
    let date = day(2026, 12, 31);
    let entry = ClockEntry {
        work_date: date,
        started_at: time(date, "22:00"),
        ended_at: Some(time(day(2027, 1, 1), "07:15")),
    };
    let suggestion =
        overtime_suggestion(&entry, &WorkSchedule::new(22 * 3600, 6 * 3600), &WorkCalendar::default(), &local())
            .unwrap()
            .unwrap();
    assert_eq!(suggestion.kind, OvertimeKind::Weekday);
    assert_eq!(suggestion.minutes, 75);
}

#[test]
fn unfinished_or_invalid_clock_records_are_rejected() {
    let date = day(2026, 11, 18);
    let start = time(date, "09:30");
    let unfinished = ClockEntry { work_date: date, started_at: start, ended_at: None };
    assert!(standard_suggestion(&unfinished).is_err());
    let wrong_date =
        ClockEntry { work_date: date.adding_days(-1), started_at: start, ended_at: Some(time(date, "20:00")) };
    assert!(standard_suggestion(&wrong_date).is_err());
    let long_rest_date = day(2026, 11, 21);
    let long_rest_start = time(long_rest_date, "09:00");
    let long_rest = ClockEntry {
        work_date: long_rest_date,
        started_at: long_rest_start,
        ended_at: Some(long_rest_start.adding(25.0 * 3600.0)),
    };
    assert!(standard_suggestion(&long_rest).is_err());
}

#[test]
fn nonexistent_or_repeated_scheduled_end_is_not_guessed() {
    let new_york = TimeZone::get("America/New_York").unwrap();
    let date = day(2026, 3, 7);
    let start = parse_local(date, "22:00", &new_york).unwrap();
    let end = parse_local(day(2026, 3, 8), "04:00", &new_york).unwrap();
    let entry = ClockEntry { work_date: date, started_at: start, ended_at: Some(end) };
    let saturday_work = WorkCalendar { overrides: BTreeMap::from([(date, true)]), ..WorkCalendar::default() };
    assert!(
        overtime_suggestion(&entry, &WorkSchedule::new(22 * 3600, 2 * 3600 + 30 * 60), &saturday_work, &new_york)
            .is_err()
    );
    let autumn_date = day(2026, 10, 31);
    let autumn_start = parse_local(autumn_date, "22:00", &new_york).unwrap();
    let autumn_end = parse_local(day(2026, 11, 1), "04:00", &new_york).unwrap();
    let autumn_entry = ClockEntry { work_date: autumn_date, started_at: autumn_start, ended_at: Some(autumn_end) };
    assert!(
        overtime_suggestion(
            &autumn_entry,
            &WorkSchedule::new(22 * 3600, 3600 + 30 * 60),
            &WorkCalendar { overrides: BTreeMap::from([(autumn_date, true)]), ..WorkCalendar::default() },
            &new_york,
        )
        .is_err()
    );
}

#[test]
fn completed_clock_suggestion_does_not_duplicate_an_existing_record() {
    let tz = local();
    let date = day(2026, 11, 18);
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    let start = time(date, "09:30");
    let end = time(date, "19:30");
    let no_holidays = Holidays::new();
    profile = clock_in(&profile, start, &tz).unwrap();
    assert_eq!(available_overtime_suggestion(&profile, date, &no_holidays, &tz), Ok(None));
    profile = clock_out(&profile, end).unwrap();
    assert_eq!(
        available_overtime_suggestion(&profile, date, &no_holidays, &tz).unwrap().map(|s| s.minutes),
        Some(60)
    );
    profile.overtime_entries = Some(vec![OvertimeEntry::new(date, 30, OvertimeKind::Weekday)]);
    assert_eq!(available_overtime_suggestion(&profile, date, &no_holidays, &tz), Ok(None));
    let restored = undo(&profile, end.adding(30.0)).unwrap();
    assert_eq!(available_overtime_suggestion(&restored, date, &no_holidays, &tz), Ok(None));
}

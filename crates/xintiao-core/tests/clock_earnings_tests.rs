mod common;

use std::collections::BTreeMap;

use common::*;
use jiff::civil::date;
use jiff::tz::{self, TimeZone};
use rust_decimal::Decimal;
use xintiao_core::earnings_clock::{EarningsClock, WorkSchedule, WorkState};
use xintiao_core::time_clock::{self, ClockEntry};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::work_calendar::{DayType, WorkCalendar};
use xintiao_core::{Instant, Money};

fn zone() -> TimeZone {
    TimeZone::fixed(tz::offset(8))
}

fn local(tz: &TimeZone, year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Instant {
    let local = date(year, month, day).at(hour, minute, 0, 0);
    Instant::from_timestamp(tz.to_ambiguous_timestamp(local).unambiguous().expect("本地时间应有效"))
}

fn time(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Instant {
    local(&zone(), year, month, day, hour, minute)
}

fn record(start: Instant, end: Option<Instant>) -> ClockEntry {
    let profile = UserProfile::new("fixture", yuan(21_000));
    let started = time_clock::clock_in(&profile, start, &zone()).unwrap();
    let profile = match end {
        Some(end) => time_clock::clock_out(&started, end).unwrap(),
        None => started,
    };
    profile.clock_entries.as_ref().and_then(|e| e.first().copied()).unwrap()
}

fn standard_clock() -> EarningsClock {
    EarningsClock::new(WorkCalendar::default(), WorkSchedule::STANDARD)
}

fn amount(_: i32, _: i32) -> Option<Money> {
    Some(yuan(21_000))
}

#[test]
fn waits_for_clock_in_then_accrues_and_pauses_for_unpaid_break() {
    let tz = zone();
    let clock = standard_clock();
    let date = day(2026, 11, 18);
    let waiting = clock.punched_snapshot(time(2026, 11, 18, 11, 0), &[], &tz, amount);
    assert_eq!(waiting.state, WorkState::WaitingForClockIn);
    assert_eq!(waiting.today, Decimal::ZERO);
    let entry = record(time(2026, 11, 18, 10, 0), None);
    let working = clock.punched_snapshot(time(2026, 11, 18, 11, 0), &[entry], &tz, amount);
    assert_eq!(working.work_date, date);
    assert_eq!(working.paid_seconds_today, 3600);
    assert_eq!(working.today, Decimal::from(125));
    assert_eq!(working.month_to_date, Decimal::from(12_125));
    let lunch = clock.punched_snapshot(time(2026, 11, 18, 12, 30), &[entry], &tz, amount);
    assert_eq!(lunch.state, WorkState::LunchBreak { seconds_to_resume: 1800 });
    assert_eq!(lunch.today, Decimal::from(250));
    let after = clock.punched_snapshot(time(2026, 11, 18, 13, 30), &[entry], &tz, amount);
    assert_eq!(after.today, dec("312.5"));
}

#[test]
fn early_clock_out_completes_day_and_late_shift_stops_at_planned_end() {
    let tz = zone();
    let clock = standard_clock();
    let start = time(2026, 11, 18, 10, 0);
    let active = record(start, None);
    let after_end = clock.punched_snapshot(time(2026, 11, 18, 20, 0), &[active], &tz, amount);
    assert_eq!(after_end.state, WorkState::WaitingForClockOut);
    assert_eq!(after_end.paid_seconds_today, 7 * 3600 + 30 * 60);
    assert_eq!(after_end.today, dec("937.5"));
    let ended = record(start, Some(time(2026, 11, 18, 11, 0)));
    let early = clock.punched_snapshot(time(2026, 11, 18, 11, 1), &[ended], &tz, amount);
    assert_eq!(early.state, WorkState::ClockedOut);
    assert_eq!(early.paid_seconds_today, 8 * 3600);
    assert_eq!(early.today, Decimal::from(1000));
}

#[test]
fn rest_day_does_not_generate_pay_and_old_days_remain_estimated() {
    let tz = zone();
    let clock = standard_clock();
    let entry = record(time(2026, 11, 21, 10, 0), None);
    let rest = clock.punched_snapshot(time(2026, 11, 21, 11, 0), &[entry], &tz, amount);
    assert_eq!(rest.state, WorkState::RestDay { day_type: DayType::RestDay, next_workday: Some(day(2026, 11, 23)) });
    assert_eq!(rest.today, Decimal::ZERO);
    assert_eq!(rest.month_to_date, Decimal::from(15_000));
}

#[test]
fn overnight_shift_uses_starting_date_until_clocked_out() {
    let tz = zone();
    let schedule = WorkSchedule::with_lunch(22 * 3600, 6 * 3600, 3600, 2 * 3600, false);
    let clock = EarningsClock::new(WorkCalendar::default(), schedule);
    let start = time(2026, 11, 30, 22, 0);
    let active = record(start, None);
    let break_time = clock.punched_snapshot(time(2026, 12, 1, 1, 30), &[active], &tz, amount);
    assert_eq!(break_time.work_date, day(2026, 11, 30));
    assert_eq!(break_time.state, WorkState::LunchBreak { seconds_to_resume: 1800 });
    assert_eq!(break_time.paid_seconds_today, 3 * 3600);
    let overdue = clock.punched_snapshot(time(2026, 12, 1, 7, 0), &[active], &tz, amount);
    assert_eq!(overdue.work_date, day(2026, 12, 1));
    assert_eq!(overdue.state, WorkState::WaitingForClockIn);
    assert_eq!(overdue.today, Decimal::ZERO);
    let ended = record(start, Some(time(2026, 12, 1, 7, 0)));
    let next = clock.punched_snapshot(time(2026, 12, 1, 8, 0), &[ended], &tz, amount);
    assert_eq!(next.work_date, day(2026, 12, 1));
    assert_eq!(next.state, WorkState::WaitingForClockIn);
}

#[test]
fn missed_daytime_clock_out_does_not_block_next_days_estimate() {
    let tz = zone();
    let clock = standard_clock();
    let active = record(time(2026, 11, 18, 10, 0), None);
    let next = clock.punched_snapshot(time(2026, 11, 19, 10, 0), &[active], &tz, |_, _| Some(yuan(21_000)));
    assert_eq!(next.work_date, day(2026, 11, 19));
    assert_eq!(next.state, WorkState::WaitingForClockIn);
    assert_eq!(next.month_to_date, Decimal::from(13_000));
}

#[test]
fn missing_previous_year_is_explicitly_unavailable() {
    let tz = zone();
    let schedule = WorkSchedule::new(22 * 3600, 6 * 3600);
    let clock = EarningsClock::new(WorkCalendar::default(), schedule);
    let entry = record(time(2025, 12, 31, 22, 0), None);
    let snapshot = clock.punched_snapshot(time(2026, 1, 1, 1, 0), &[entry], &tz, |year, _| {
        (year == 2026).then(|| yuan(21_000))
    });
    assert_eq!(snapshot.work_date, day(2025, 12, 31));
    assert_eq!(snapshot.state, WorkState::ClockAmountUnavailable);
    assert!(!snapshot.amount_available);
}

#[test]
fn invalid_schedules_and_future_open_records_do_not_produce_amounts() {
    let tz = zone();
    let now = time(2026, 11, 18, 11, 0);
    let entry = record(time(2026, 11, 18, 12, 0), None);
    let normal = standard_clock();
    assert!(!normal.punched_snapshot(now, &[entry], &tz, amount).amount_available);
    let invalid = EarningsClock::new(WorkCalendar::default(), WorkSchedule::with_lunch(0, 3600, 0, 3600, false));
    assert!(!invalid.punched_snapshot(now, &[], &tz, amount).amount_available);
}

#[test]
fn daylight_saving_gaps_do_not_produce_amounts() {
    let new_york = TimeZone::get("America/New_York").expect("应能找到纽约时区");
    let start = local(&new_york, 2026, 3, 8, 1, 0);
    let now = start.adding(30.0 * 60.0);
    let profile = time_clock::clock_in(&UserProfile::new("fixture", yuan(21_000)), start, &new_york).unwrap();
    let work_calendar =
        WorkCalendar { overrides: BTreeMap::from([(day(2026, 3, 8), true)]), ..WorkCalendar::default() };
    let clock = EarningsClock::new(work_calendar, WorkSchedule::new(3600, 9000));
    let entries = profile.clock_entries.as_ref().unwrap();
    assert!(!clock.punched_snapshot(now, entries, &new_york, |_, _| Some(yuan(21_000))).amount_available);
}

#[test]
fn hourly_estimate_uses_clock_interval_including_break_and_overtime() {
    let tz = zone();
    let clock = standard_clock();
    let start = time(2026, 11, 18, 9, 30);
    let entry = record(start, None);
    let first = start.adding(30.0);
    let first_snapshot = clock.punched_snapshot(first, &[entry], &tz, amount);
    assert_eq!(first_snapshot.clock_hourly_rate(&entry, first, Decimal::ZERO), None);
    let lunch = time(2026, 11, 18, 12, 30);
    let lunch_snapshot = clock.punched_snapshot(lunch, &[entry], &tz, amount);
    assert_eq!(
        lunch_snapshot.clock_hourly_rate(&entry, lunch, Decimal::ZERO),
        Some(lunch_snapshot.today / Decimal::from(3))
    );
    let end = time(2026, 11, 18, 19, 30);
    let finished = record(start, Some(end));
    let finished_snapshot = clock.punched_snapshot(end, &[finished], &tz, amount);
    assert_eq!(finished_snapshot.clock_hourly_rate(&finished, end, Decimal::ZERO), Some(Decimal::from(100)));
    assert_eq!(
        finished_snapshot.clock_hourly_rate(&finished, end.adding(3600.0), Decimal::ZERO),
        Some(Decimal::from(100))
    );
}

#[test]
fn hourly_estimate_rejects_unavailable_wrong_day_and_rest_day() {
    let tz = zone();
    let clock = standard_clock();
    let start = time(2026, 11, 18, 9, 30);
    let entry = record(start, None);
    let now = time(2026, 11, 18, 11, 30);
    let unavailable = clock.punched_snapshot(now, &[entry], &tz, |_, _| None);
    assert_eq!(unavailable.clock_hourly_rate(&entry, now, Decimal::ZERO), None);
    let another_day = clock.punched_snapshot(time(2026, 11, 19, 11, 30), &[], &tz, amount);
    assert_eq!(another_day.clock_hourly_rate(&entry, now, Decimal::ZERO), None);
    let rest_entry = record(time(2026, 11, 21, 9, 30), None);
    let rest_now = time(2026, 11, 21, 11, 30);
    let rest = clock.punched_snapshot(rest_now, &[rest_entry], &tz, amount);
    assert_eq!(rest.clock_hourly_rate(&rest_entry, rest_now, Decimal::ZERO), None);
    let scheduled = clock.snapshot(day(2026, 11, 18), 11 * 3600 + 1800, |_, _| yuan(21_000));
    assert_eq!(scheduled.clock_hourly_rate(&entry, now, Decimal::ZERO), None);
    let scheduled_break = clock.snapshot(day(2026, 11, 18), 12 * 3600 + 1800, |_, _| yuan(21_000));
    assert_eq!(scheduled_break.clock_hourly_rate(&entry, time(2026, 11, 18, 12, 30), Decimal::ZERO), None);
}

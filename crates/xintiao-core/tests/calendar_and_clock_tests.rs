mod common;

use common::*;
use rust_decimal::Decimal;
use xintiao_core::earnings_clock::{EarningsClock, WorkSchedule, WorkState};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::work_calendar::{DayType, HolidayKind, Holidays, WeekPattern, WorkCalendar};
use xintiao_core::{CivilDate, Money};

// CivilDateTests

#[test]
fn weekday_and_round_trip() {
    assert_eq!(day(2026, 11, 17).weekday(), 2); // 周二
    assert_eq!(day(1970, 1, 1).weekday(), 4);
    assert_eq!(day(2024, 2, 29).adding_days(1), day(2024, 3, 1));
    assert_eq!(day(2026, 12, 31).adding_days(1), day(2027, 1, 1));
    for n in (-800_000..=800_000).step_by(997) {
        assert_eq!(CivilDate::from_day_number(n).day_number(), n);
    }
    assert_eq!(CivilDate::parse("2026-02-29"), None);
    assert_eq!(CivilDate::parse("2026-2-9"), None);
    assert_eq!(CivilDate::parse("2026-10-01").map(|d| d.to_string()), Some("2026-10-01".to_string()));
}

// WorkCalendarTests

fn with_pattern(pattern: WeekPattern) -> WorkCalendar {
    WorkCalendar { pattern, ..Default::default() }
}

#[test]
fn weekend_rule() {
    let cal = WorkCalendar::default();
    assert_eq!(cal.workdays(2026, 11).len(), 21);
    assert_eq!(with_pattern(WeekPattern::SingleRest).workdays(2026, 11).len(), 25);
}

#[test]
fn holidays_and_overrides() {
    let mut cal = WorkCalendar {
        holidays: Holidays::from([
            (day(2026, 11, 2), HolidayKind::Statutory),     // 周一
            (day(2026, 11, 3), HolidayKind::AdjustedRest),  // 周二
            (day(2026, 11, 7), HolidayKind::MakeupWorkday), // 周六
        ]),
        ..Default::default()
    };
    assert_eq!(cal.day_type(day(2026, 11, 2)), DayType::StatutoryHoliday);
    assert_eq!(cal.day_type(day(2026, 11, 3)), DayType::AdjustedRest);
    assert_eq!(cal.day_type(day(2026, 11, 7)), DayType::MakeupWorkday);
    assert_eq!(cal.workdays(2026, 11).len(), 20);
    cal.overrides.insert(day(2026, 11, 2), true);
    cal.overrides.insert(day(2026, 11, 4), false);
    assert_eq!(cal.day_type(day(2026, 11, 2)), DayType::Workday);
    assert_eq!(cal.day_type(day(2026, 11, 4)), DayType::RestDay);
    cal.follows_holidays = false;
    assert_eq!(cal.day_type(day(2026, 11, 3)), DayType::Workday);
    assert_eq!(cal.day_type(day(2026, 11, 7)), DayType::RestDay);
}

#[test]
fn big_small_week_alternates() {
    let cal = with_pattern(WeekPattern::BigSmallWeek { big_week_containing: day(2026, 11, 17) });
    assert!(cal.is_workday(day(2026, 11, 21))); // 大周周六
    assert!(!cal.is_workday(day(2026, 11, 28))); // 小周周六
    assert!(cal.is_workday(day(2026, 12, 5)));
    assert!(!cal.is_workday(day(2026, 11, 14))); // 往前推也交替
    assert!(cal.is_workday(day(2026, 11, 7)));
    assert!(!cal.is_workday(day(2026, 11, 22))); // 周日始终休息
}

/// 设置页的「本周是大周 / 小周」：按今天所在的周指定，之后自动交替（规格 3.6）。
#[test]
fn big_small_week_set_from_current_week() {
    let today = day(2026, 11, 17); // 周二
    let big = WeekPattern::big_small_week(today, true);
    assert_eq!(big.is_big_week(today), Some(true));
    assert_eq!(big.is_big_week(day(2026, 11, 22)), Some(true)); // 同一周的周日
    assert_eq!(big.is_big_week(day(2026, 11, 23)), Some(false)); // 下周一
    assert!(with_pattern(big).is_workday(day(2026, 11, 21)));

    let small = WeekPattern::big_small_week(today, false);
    assert_eq!(small.is_big_week(today), Some(false));
    assert!(!with_pattern(small.clone()).is_workday(day(2026, 11, 21)));
    assert!(with_pattern(small.clone()).is_workday(day(2026, 11, 28)));
    assert!(with_pattern(small).is_workday(day(2026, 11, 14))); // 上周是大周

    assert_eq!(WeekPattern::DoubleRest.is_big_week(today), None);
}

// EarningsClockTests

fn clock() -> EarningsClock {
    EarningsClock::new(WorkCalendar::default(), WorkSchedule::STANDARD)
}

fn salary(_year: i32, _month: i32) -> Money {
    yuan(30_000)
}

fn at(h: i32, m: i32, s: i32) -> i32 {
    h * 3600 + m * 60 + s
}

fn hour(h: i32) -> i32 {
    at(h, 0, 0)
}

#[test]
fn schedule_basics() {
    assert_eq!(WorkSchedule::STANDARD.paid_seconds_per_day(), 8 * 3600);
    let paid_lunch = WorkSchedule::with_lunch(hour(9), hour(18), hour(12), hour(13), true);
    assert_eq!(paid_lunch.paid_seconds_per_day(), 9 * 3600);
}

/// 规格 3.7 例：月薪 30,000，22 个工作日（2026 年 12 月按周末规则是 23 天，这里用 2026 年 9 月 = 22 天）。
#[test]
fn per_second_matches_spec_example() {
    let clock = clock();
    assert_eq!(clock.calendar.workdays(2026, 9).len(), 22);
    let s = clock.snapshot(day(2026, 9, 1), hour(10), salary);
    assert_eq!(s.per_second, Decimal::from(30_000) / Decimal::from(633_600));
    assert_eq!(s.today, Decimal::from(30_000) * Decimal::from(1800) / Decimal::from(633_600));
}

#[test]
fn states_through_the_day() {
    let clock = clock();
    let d = day(2026, 11, 17);
    let state = |t: i32| clock.snapshot(d, t, salary).state;
    assert_eq!(state(hour(8)), WorkState::BeforeWork { seconds_to_start: 5400 });
    assert_eq!(state(at(9, 30, 0)), WorkState::Working { seconds_to_end: 9 * 3600 });
    assert_eq!(state(at(12, 30, 0)), WorkState::LunchBreak { seconds_to_resume: 1800 });
    assert_eq!(state(hour(13)), WorkState::Working { seconds_to_end: at(5, 30, 0) });
    assert_eq!(state(at(18, 30, 0)), WorkState::OffWork);
    let sat = clock.snapshot(day(2026, 11, 21), hour(10), salary);
    assert_eq!(sat.state, WorkState::RestDay { day_type: DayType::RestDay, next_workday: Some(day(2026, 11, 23)) });
    assert_eq!(sat.today, Decimal::ZERO);
}

#[test]
fn lunch_pauses_earnings() {
    let clock = clock();
    let d = day(2026, 11, 17);
    let a = clock.snapshot(d, hour(12), salary).today;
    let b = clock.snapshot(d, at(12, 59, 59), salary).today;
    assert_eq!(a, b);
    assert_eq!(a, Decimal::from(30_000) * Decimal::from(9000) / Decimal::from(21 * 28_800));
}

#[test]
fn saved_custom_break_stops_the_clock_and_changes_paid_duration() {
    let mut profile = UserProfile::new("fixture", yuan(21_000));
    profile.schedule.lunch_start = Some(at(11, 30, 0));
    profile.schedule.lunch_end = Some(hour(13));
    let restored: UserProfile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let clock = EarningsClock::new(restored.work_calendar(Holidays::new()), restored.schedule);
    let date = day(2026, 11, 18);
    let start = clock.snapshot(date, at(11, 30, 0), salary);
    let during = clock.snapshot(date, at(12, 30, 0), salary);
    assert_eq!(restored.schedule.paid_seconds_per_day(), 7 * 3600 + 30 * 60);
    assert_eq!(during.state, WorkState::LunchBreak { seconds_to_resume: 1800 });
    assert_eq!(during.today, start.today);
}

#[test]
fn disabling_break_preserves_custom_times_and_old_schedules_decode() {
    let mut schedule = WorkSchedule::with_lunch(hour(9), hour(18), at(11, 30, 0), hour(13), false);
    schedule.set_break_enabled(false);
    assert_eq!(schedule.paid_seconds_per_day(), 9 * 3600);
    let restored: WorkSchedule = serde_json::from_slice(&serde_json::to_vec(&schedule).unwrap()).unwrap();
    assert!(!restored.break_enabled());
    assert_eq!(restored.lunch_start, Some(at(11, 30, 0)));
    let mut reenabled = restored;
    reenabled.set_break_enabled(true);
    assert_eq!(reenabled.lunch_start, Some(at(11, 30, 0)));
    assert_eq!(reenabled.lunch_end, Some(hour(13)));
    assert_eq!(reenabled.paid_seconds_per_day(), 7 * 3600 + 30 * 60);

    let old_data = r#"{"start":32400,"end":64800,"lunchStart":43200,"lunchEnd":46800,"lunchPaid":false}"#;
    let old_schedule: WorkSchedule = serde_json::from_str(old_data).unwrap();
    assert!(old_schedule.break_enabled());
    assert_eq!(old_schedule.paid_seconds_per_day(), 8 * 3600);
}

#[test]
fn overnight_break_uses_the_following_day() {
    let schedule = WorkSchedule::with_lunch(hour(22), hour(6), hour(1), hour(2), false);
    let clock = EarningsClock::new(WorkCalendar::default(), schedule);
    let snapshot = clock.snapshot(day(2026, 11, 21), at(1, 30, 0), salary);
    assert_eq!(schedule.paid_seconds_per_day(), 7 * 3600);
    assert_eq!(snapshot.work_date, day(2026, 11, 20));
    assert_eq!(snapshot.state, WorkState::LunchBreak { seconds_to_resume: 1800 });
}

#[test]
fn break_starting_before_shift_is_clipped_to_its_overlap() {
    let day_shift = WorkSchedule::with_lunch(at(9, 30, 0), hour(18), hour(9), hour(10), false);
    assert_eq!(day_shift.unpaid_break(), Some(at(9, 30, 0)..hour(10)));
    assert_eq!(day_shift.paid_seconds_per_day(), 8 * 3600);

    let night = WorkSchedule::with_lunch(hour(22), hour(6), hour(21), hour(1), false);
    assert_eq!(night.unpaid_break(), Some(hour(22)..(24 * 3600 + hour(1))));
    assert_eq!(night.paid_seconds_per_day(), 5 * 3600);
}

/// 月内守恒：最后一个工作日下班时本月累计恰好等于当月金额。
#[test]
fn month_conservation() {
    let clock = clock();
    for (y, m, last) in [(2026, 11, 30), (2026, 2, 27), (2026, 12, 31)] {
        let amount = fen(2_345_678);
        let s = clock.snapshot(day(y, m, last), at(18, 30, 0), |_, _| amount);
        assert_eq!(s.month_to_date, amount.decimal());
        let first = clock.snapshot(day(y, m, 1), 0, |_, _| amount);
        assert_eq!(first.month_to_date, Decimal::ZERO);
    }
}

/// 夜班 22:00–06:00，凌晨仍归属前一天；月末最后一班跨到下月 1 日仍算上月。
#[test]
fn overnight_shift() {
    let night = EarningsClock::new(WorkCalendar::default(), WorkSchedule::new(hour(22), hour(6)));
    assert_eq!(night.schedule.paid_seconds_per_day(), 8 * 3600);
    // 2026-11-30 周一的班，12-01 凌晨 03:00
    let s = night.snapshot(day(2026, 12, 1), hour(3), salary);
    assert_eq!(s.work_date, day(2026, 11, 30));
    assert_eq!(s.state, WorkState::Working { seconds_to_end: 3 * 3600 });
    let end = night.snapshot(day(2026, 12, 1), hour(6), salary);
    assert_eq!(end.work_date, day(2026, 12, 1));
    assert_eq!(end.state, WorkState::BeforeWork { seconds_to_start: 16 * 3600 });
    // 周六凌晨仍在周五的班次里
    let sat = night.snapshot(day(2026, 11, 21), hour(1), salary);
    assert_eq!(sat.work_date, day(2026, 11, 20));
    // 周一凌晨不在班次里（周日不上班）
    let mon = night.snapshot(day(2026, 11, 23), hour(1), salary);
    assert_eq!(mon.work_date, day(2026, 11, 23));
}

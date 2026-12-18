mod common;

use common::*;
use rust_decimal::Decimal;
use xintiao_core::CivilDate;
use xintiao_core::earnings_clock::{EarningsClock, WorkSchedule};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::work_calendar::{DayType, HolidayKind, Holidays, WorkCalendar};

#[test]
fn grid_starts_on_monday_and_contains_only_the_selected_month() {
    let grid = CivilDate::month_grid(2026, 11);
    assert_eq!(grid.len(), 42);
    assert!(grid[..6].iter().all(Option::is_none));
    assert_eq!(grid[6], Some(day(2026, 11, 1)));
    assert_eq!(grid[35], Some(day(2026, 11, 30)));
    assert!(grid[grid.len() - 6..].iter().all(Option::is_none));
    assert_eq!(grid.iter().flatten().count(), 30);
}

#[test]
fn grid_handles_leap_years_and_exact_weeks() {
    let leap = CivilDate::month_grid(2024, 2);
    assert_eq!(leap.len(), 35);
    assert_eq!(leap[3], Some(day(2024, 2, 1)));
    assert_eq!(leap[31], Some(day(2024, 2, 29)));
    let exact = CivilDate::month_grid(2021, 2);
    assert_eq!(exact.len(), 28);
    assert_eq!(*exact.first().unwrap(), Some(day(2021, 2, 1)));
    assert_eq!(*exact.last().unwrap(), Some(day(2021, 2, 28)));
}

#[test]
fn single_day_overrides_change_workdays_and_clock_without_losing_holiday_kind() {
    let holiday = day(2026, 11, 2);
    let saturday = day(2026, 11, 21);
    let mut calendar =
        WorkCalendar { holidays: Holidays::from([(holiday, HolidayKind::Statutory)]), ..Default::default() };
    assert_eq!(calendar.day_type(holiday), DayType::StatutoryHoliday);
    assert_eq!(calendar.workdays(2026, 11).len(), 20);
    calendar.overrides.insert(holiday, true);
    calendar.overrides.insert(saturday, true);
    assert_eq!(calendar.day_type(holiday), DayType::Workday);
    assert_eq!(calendar.holidays.get(&holiday), Some(&HolidayKind::Statutory));
    assert_eq!(calendar.workdays(2026, 11).len(), 22);
    let clock = EarningsClock::new(calendar.clone(), WorkSchedule::STANDARD);
    let snapshot = clock.snapshot(saturday, 18 * 3600 + 30 * 60, |_, _| yuan(22_000));
    assert_eq!(snapshot.today, Decimal::from(1_000));
    calendar.overrides.remove(&holiday);
    assert_eq!(calendar.day_type(holiday), DayType::StatutoryHoliday);
}

#[test]
fn saved_override_restores_and_can_return_to_default() {
    let saturday = day(2026, 11, 21);
    let mut profile = UserProfile::new("fixture", yuan(22_000));
    profile.day_overrides.insert(saturday, true);
    let data = serde_json::to_vec(&profile).unwrap();
    let mut restored: UserProfile = serde_json::from_slice(&data).unwrap();
    assert!(restored.work_calendar(Holidays::new()).is_workday(saturday));
    assert_eq!(restored.work_calendar(Holidays::new()).workdays(2026, 11).len(), 22);
    restored.day_overrides.remove(&saturday);
    assert!(!restored.work_calendar(Holidays::new()).is_workday(saturday));
    assert_eq!(restored.work_calendar(Holidays::new()).workdays(2026, 11).len(), 21);
}

use jiff::Timestamp;
use jiff::tz::TimeZone;
use xintiao_core::Instant;
use xintiao_core::payday::{PaydayAdjustment, payday_reminder_dates};
use xintiao_core::work_calendar::WorkCalendar;

fn time_zone() -> TimeZone {
    TimeZone::get("Asia/Shanghai").unwrap()
}

fn date(year: i16, month: i8, day: i8, hour: i8) -> Instant {
    let zoned = jiff::civil::date(year, month, day).at(hour, 0, 0, 0).to_zoned_datetime(time_zone()).unwrap();
    Instant::from_timestamp(zoned.timestamp())
}

fn now() -> Instant {
    Instant::from_timestamp(Timestamp::now())
}

#[test]
fn includes_today_only_before_nine_and_clamps_month_end() {
    let tz = time_zone();
    let reminders =
        payday_reminder_dates(31, date(2027, 1, 31, 8), &tz, 3, PaydayAdjustment::None, &WorkCalendar::default())
            .unwrap();
    assert_eq!(reminders, vec![date(2027, 1, 31, 9), date(2027, 2, 28, 9), date(2027, 3, 31, 9)]);
    let later =
        payday_reminder_dates(31, date(2027, 1, 31, 9), &tz, 2, PaydayAdjustment::None, &WorkCalendar::default())
            .unwrap();
    assert_eq!(later, vec![date(2027, 2, 28, 9), date(2027, 3, 31, 9)]);
}

#[test]
fn handles_leap_year_and_year_boundary() {
    let reminders = payday_reminder_dates(
        30,
        date(2027, 12, 31, 12),
        &time_zone(),
        3,
        PaydayAdjustment::None,
        &WorkCalendar::default(),
    )
    .unwrap();
    assert_eq!(reminders, vec![date(2028, 1, 30, 9), date(2028, 2, 29, 9), date(2028, 3, 30, 9)]);
}

#[test]
fn next_months_early_payment_can_fall_in_current_month() {
    let reminders = payday_reminder_dates(
        1,
        date(2026, 7, 31, 8),
        &time_zone(),
        2,
        PaydayAdjustment::PreviousWorkday,
        &WorkCalendar { follows_holidays: false, ..Default::default() },
    )
    .unwrap();
    assert_eq!(reminders, vec![date(2026, 7, 31, 9), date(2026, 9, 1, 9)]);
}

#[test]
fn rejects_invalid_configuration() {
    let tz = time_zone();
    let calendar = WorkCalendar::default();
    assert!(payday_reminder_dates(0, now(), &tz, 3, PaydayAdjustment::None, &calendar).is_err());
    assert!(payday_reminder_dates(32, now(), &tz, 3, PaydayAdjustment::None, &calendar).is_err());
    assert!(payday_reminder_dates(10, now(), &tz, 0, PaydayAdjustment::None, &calendar).is_err());
}

mod common;

use std::collections::BTreeSet;

use common::*;
use rust_decimal::Decimal;
use uuid::Uuid;
use xintiao_core::earnings_clock::WorkSchedule;
use xintiao_core::leave::{DayDivisor, LeaveDuration, LeaveEntry, LeaveKind, LeaveRules, calendar_day_gross};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payslip_text::payslip_text;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{SalaryChange, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{HolidayKind, Holidays, HolidaysByYear, WeekPattern};
use xintiao_core::year_projection::{MonthResult, project};
use xintiao_core::{Money, ProjectionError};

/// 仓库正式数据里的全国政策（没有下载目录）。
fn national() -> NationalPolicy {
    let downloaded = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloaded).national().expect("全国政策应能加载")
}

fn no_holidays() -> HolidaysByYear {
    HolidaysByYear::new()
}

fn months_with(
    profile: &UserProfile,
    options: &YearInputOptions,
    holidays: &HolidaysByYear,
) -> Vec<Option<MonthResult>> {
    let city = fixture_city();
    let input = profile.year_input(2026, &national(), &city, options, holidays).unwrap();
    project(&input, &city, &test_rules()).unwrap()
}

fn months(profile: &UserProfile) -> Vec<Option<MonthResult>> {
    months_with(profile, &YearInputOptions::default(), &no_holidays())
}

fn baseline(profile: &UserProfile) -> Vec<Option<MonthResult>> {
    months_with(profile, &YearInputOptions { include_leave: false, ..Default::default() }, &no_holidays())
}

fn profile() -> UserProfile {
    UserProfile::new("fixture", yuan(17_400))
}

fn leave(date: xintiao_core::CivilDate, kind: LeaveKind, duration: LeaveDuration, payment: &str) -> LeaveEntry {
    LeaveEntry::new(date, kind, duration, rate(payment))
}

fn round_trip(profile: &UserProfile) -> UserProfile {
    serde_json::from_slice(&serde_json::to_vec(profile).unwrap()).unwrap()
}

fn is_projection_error<T>(result: Result<T, ProjectionError>) -> bool {
    result.is_err()
}

fn deductions(profile: &UserProfile) -> Vec<Money> {
    profile.leave_results(&no_holidays()).unwrap().iter().map(|r| r.deduction).collect()
}

#[test]
fn calendar_recognizes_full_and_partial_leave_by_paid_work_time() {
    let standard_day = 8 * 60 * 60;
    assert!(LeaveDuration::FullDay.covers_whole_workday(standard_day));
    assert!(!LeaveDuration::HalfDay.covers_whole_workday(standard_day));
    assert!(!LeaveDuration::Minutes(120).covers_whole_workday(standard_day));
    assert!(LeaveDuration::Minutes(480).covers_whole_workday(standard_day));
    assert!(LeaveDuration::Minutes(360).covers_whole_workday(6 * 60 * 60));
    assert!(!LeaveDuration::Minutes(120).covers_whole_workday(0));
}

#[test]
fn full_half_and_hourly_leave_keep_their_actual_payroll_effects() {
    let mut profile = profile();
    profile.leave_entries = Some(vec![
        leave(day(2026, 2, 2), LeaveKind::Unpaid, LeaveDuration::FullDay, "0"),
        leave(day(2026, 2, 3), LeaveKind::Sick, LeaveDuration::HalfDay, "0.6"),
        leave(day(2026, 2, 4), LeaveKind::Personal, LeaveDuration::Minutes(120), "0"),
        leave(day(2026, 2, 5), LeaveKind::Paid, LeaveDuration::FullDay, "1"),
    ]);
    let results = profile.leave_results(&no_holidays()).unwrap();
    assert_eq!(results.iter().map(|r| r.days).collect::<Vec<_>>(), [dec("1"), dec("0.5"), dec("0.25"), dec("1")]);
    assert_eq!(
        results.iter().map(|r| r.deduction).collect::<Vec<_>>(),
        [yuan(800), yuan(160), yuan(200), Money::ZERO]
    );
    let months = months(&profile);
    let baseline = baseline(&profile);
    let february = months[1].as_ref().unwrap();
    let original = baseline[1].as_ref().unwrap();
    assert_eq!(february.gross, original.gross - yuan(1_160));
    assert_eq!(february.employee_insurance, original.employee_insurance);
    assert_eq!(february.net_cash, original.net_cash - yuan(1_160) + original.total_tax() - february.total_tax());
}

#[test]
fn calendar_gross_estimate_deducts_only_the_selected_days_leave() {
    let salary = yuan(17_400);
    let divisor = dec("21.75");
    assert_eq!(calendar_day_gross(salary, divisor, yuan(800)), Some(dec("0")));
    assert_eq!(calendar_day_gross(salary, divisor, yuan(160)), Some(dec("640")));
    assert_eq!(calendar_day_gross(salary, divisor, yuan(200)), Some(dec("600")));
    assert_eq!(calendar_day_gross(salary, divisor, Money::ZERO), Some(dec("800")));
    assert_eq!(calendar_day_gross(salary, dec("20"), yuan(800)), Some(dec("70")));
    assert_eq!(calendar_day_gross(salary, dec("22"), yuan(800)), Some(dec("0")));
    assert_eq!(calendar_day_gross(salary, Decimal::ZERO, Money::ZERO), None);
}

#[test]
fn leave_uses_salary_duration_and_payment_rate() {
    let mut profile = profile();
    profile.salary_changes = Some(vec![SalaryChange { year: 2026, month: 2, salary: yuan(34_800) }]);
    profile.leave_entries = Some(vec![
        leave(day(2026, 1, 5), LeaveKind::Personal, LeaveDuration::FullDay, "0"),
        leave(day(2026, 1, 6), LeaveKind::Sick, LeaveDuration::HalfDay, "0.6"),
        leave(day(2026, 2, 6), LeaveKind::Unpaid, LeaveDuration::Minutes(120), "0"),
        leave(day(2026, 2, 9), LeaveKind::Paid, LeaveDuration::FullDay, "1"),
    ]);
    let results = deductions(&profile);
    assert_eq!(results, [yuan(800), yuan(160), yuan(400), Money::ZERO]);
    let decoded = round_trip(&profile);
    assert_eq!(decoded, profile);
    assert_eq!(deductions(&decoded), results);
}

#[test]
fn leave_reduces_gross_and_cumulative_income_but_not_contribution_base() {
    let mut profile = profile();
    profile.leave_entries = Some(vec![leave(day(2026, 2, 5), LeaveKind::Personal, LeaveDuration::FullDay, "0")]);
    let months = months(&profile);
    let baseline = baseline(&profile);
    let feb = months[1].as_ref().unwrap();
    let original = baseline[1].as_ref().unwrap();
    assert_eq!(feb.gross, original.gross - yuan(800));
    assert_eq!(feb.tax.cumulative_income, original.tax.cumulative_income - yuan(800));
    assert_eq!(feb.tax.cumulative_taxable, original.tax.cumulative_taxable - yuan(800));
    assert_eq!(feb.employee_insurance, original.employee_insurance);
    assert_eq!(feb.net_cash, original.net_cash - yuan(800) + original.tax.tax - feb.tax.tax);
    assert_eq!(
        months[2].as_ref().unwrap().tax.cumulative_income,
        baseline[2].as_ref().unwrap().tax.cumulative_income - yuan(800)
    );
    assert!(payslip_text(2026, feb).contains("2026-02-05 事假扣款：800.00 元"));
}

#[test]
fn invalid_entries_and_employment_dates_are_rejected() {
    let mut profile = profile();
    let date = day(2026, 2, 5);
    let valid = leave(date, LeaveKind::Personal, LeaveDuration::FullDay, "0");
    for invalid in [
        leave(date, LeaveKind::Personal, LeaveDuration::Minutes(0), "0"),
        leave(date, LeaveKind::Personal, LeaveDuration::Minutes(90), "0"),
        leave(date, LeaveKind::Personal, LeaveDuration::Minutes(481), "0"),
        leave(date, LeaveKind::Sick, LeaveDuration::HalfDay, "2"),
        leave(day(2026, 2, 30), LeaveKind::Paid, LeaveDuration::FullDay, "1"),
    ] {
        profile.leave_entries = Some(vec![invalid]);
        assert!(is_projection_error(profile.leave_results(&no_holidays())));
    }
    profile.leave_entries = Some(vec![valid.clone(), valid.clone()]);
    assert!(is_projection_error(profile.leave_results(&no_holidays())));
    profile.leave_entries = Some(vec![valid]);
    profile.start_year = Some(2026);
    profile.start_month = 3;
    assert!(is_projection_error(profile.leave_results(&no_holidays())));
}

#[test]
fn work_schedule_changes_recalculate_hours_and_reject_too_short_days() {
    let mut profile = profile();
    profile.leave_entries = Some(vec![leave(day(2026, 3, 5), LeaveKind::Unpaid, LeaveDuration::Minutes(240), "0")]);
    assert_eq!(deductions(&profile)[0], yuan(400));
    profile.schedule = WorkSchedule::new(9 * 3600, 15 * 3600);
    assert_eq!(deductions(&profile)[0], fen(53_333));
    profile.schedule = WorkSchedule::new(9 * 3600, 12 * 3600);
    assert!(is_projection_error(profile.leave_results(&no_holidays())));
}

#[test]
fn large_leave_deduction_can_produce_negative_pay() {
    let mut profile = profile();
    profile.leave_entries = Some(
        (1..=28).map(|d| leave(day(2026, 2, d), LeaveKind::Unpaid, LeaveDuration::FullDay, "0")).collect(),
    );
    let months = months(&profile);
    let feb = months[1].as_ref().unwrap();
    assert_eq!(feb.gross, yuan(-5_000));
    assert!(feb.net_cash < Money::ZERO);
    assert_eq!(feb.tax.tax, Money::ZERO);
}

#[test]
fn configured_rates_are_defaults_and_do_not_rewrite_existing_entries() {
    let mut profile = profile();
    let mut rules = LeaveRules::standard();
    rules.sick_payment_rate = rate("0.8");
    rules.personal_payment_rate = rate("0.2");
    profile.leave_rules = Some(rules.clone());
    profile.leave_entries = Some(vec![leave(day(2026, 1, 5), LeaveKind::Sick, LeaveDuration::FullDay, "0.6")]);
    let decoded = round_trip(&profile);
    assert_eq!(decoded.leave_rules.as_ref().map(|r| r.payment_rate(LeaveKind::Sick)), Some(rate("0.8")));
    assert_eq!(decoded.leave_rules.as_ref().map(|r| r.payment_rate(LeaveKind::Personal)), Some(rate("0.2")));
    assert_eq!(deductions(&decoded)[0], yuan(320));
    rules.sick_payment_rate = rate("2");
    profile.leave_rules = Some(rules);
    assert!(is_projection_error(profile.leave_results(&no_holidays())));
}

#[test]
fn workday_divisor_uses_holiday_and_overrides_in_the_leave_month() {
    let mut profile = profile();
    let mut rules = LeaveRules::standard();
    rules.day_divisor = DayDivisor::ScheduledWorkdays;
    profile.leave_rules = Some(rules);
    let date = day(2026, 1, 5);
    profile.leave_entries = Some(vec![leave(date, LeaveKind::Personal, LeaveDuration::FullDay, "0")]);
    let holiday = day(2026, 1, 1);
    let makeup = day(2026, 1, 4);
    let holidays = HolidaysByYear::from([(
        2026,
        Holidays::from([(holiday, HolidayKind::Statutory), (makeup, HolidayKind::MakeupWorkday)]),
    )]);
    profile.day_overrides.insert(day(2026, 1, 2), false);
    let results = profile.leave_results(&holidays).unwrap();
    let result = results.first().unwrap();
    assert_eq!(result.divisor, dec("21"));
    assert_eq!(result.deduction, fen(82_857));
    assert!(!result.holidays_missing);
    let missing_results = profile.leave_results(&no_holidays()).unwrap();
    let missing = missing_results.first().unwrap();
    assert_eq!(missing.divisor, dec("21"));
    assert!(missing.holidays_missing);

    let months = months_with(&profile, &YearInputOptions::default(), &holidays);
    let january = months[0].as_ref().unwrap();
    assert_eq!(january.gross, fen(1_657_143));
    assert_eq!(january.leave[0].divisor, dec("21"));
}

#[test]
fn workday_divisor_rejects_months_without_scheduled_days_and_reports_missing_holidays() {
    let mut profile = profile();
    let mut rules = LeaveRules::standard();
    rules.day_divisor = DayDivisor::ScheduledWorkdays;
    profile.leave_rules = Some(rules);
    profile.leave_entries = Some(vec![leave(day(2026, 2, 1), LeaveKind::Paid, LeaveDuration::FullDay, "1")]);
    profile.follows_holidays = false;
    assert!(!profile.leave_results(&no_holidays()).unwrap()[0].holidays_missing);
    profile.week_pattern = WeekPattern::Custom { work_weekdays: BTreeSet::new() };
    assert!(is_projection_error(profile.leave_results(&no_holidays())));
}

#[test]
fn missing_holiday_estimate_is_carried_to_later_cumulative_tax() {
    let mut profile = profile();
    let mut rules = LeaveRules::standard();
    rules.day_divisor = DayDivisor::ScheduledWorkdays;
    profile.leave_rules = Some(rules);
    profile.leave_entries = Some(vec![leave(day(2026, 2, 5), LeaveKind::Personal, LeaveDuration::FullDay, "0")]);
    let months = months(&profile);
    assert_eq!(months[0].as_ref().map(|m| m.leave_holiday_estimate_affects_tax), Some(false));
    assert_eq!(months[1].as_ref().map(|m| m.leave_holiday_estimate_affects_tax), Some(true));
    let march = months[2].as_ref().unwrap();
    assert!(march.leave_holiday_estimate_affects_tax);
    assert!(payslip_text(2026, march).contains("此前月份请假扣款按缺少节假日的工作安排估算"));
}

#[test]
fn holiday_coverage_is_checked_per_year_and_legacy_profiles_keep_defaults() {
    let legacy = profile();
    let mut profile = round_trip(&legacy);
    assert_eq!(profile.leave_rules, None);
    let mut rules = LeaveRules::standard();
    rules.day_divisor = DayDivisor::ScheduledWorkdays;
    profile.leave_rules = Some(rules);
    profile.leave_entries = Some(vec![
        leave(day(2026, 1, 5), LeaveKind::Personal, LeaveDuration::FullDay, "0"),
        leave(day(2027, 1, 5), LeaveKind::Personal, LeaveDuration::FullDay, "0"),
    ]);
    let holidays = HolidaysByYear::from([(2026, Holidays::from([(day(2026, 1, 1), HolidayKind::Statutory)]))]);
    let results = profile.leave_results(&holidays).unwrap();
    assert_eq!(results.iter().map(|r| r.divisor).collect::<Vec<_>>(), [dec("21"), dec("21")]);
    assert_eq!(results.iter().map(|r| r.holidays_missing).collect::<Vec<_>>(), [false, true]);
}

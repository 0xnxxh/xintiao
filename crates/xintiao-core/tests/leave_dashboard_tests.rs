mod common;

use common::*;
use jiff::civil::date;
use jiff::tz::{self, TimeZone};
use rust_decimal::Decimal;
use uuid::Uuid;
use xintiao_core::bonus::{BonusEntry, BonusMethod};
use xintiao_core::dashboard::{ClockInput, Dashboard, DashboardInput};
use xintiao_core::earnings_clock::{EarningsClock, WorkSchedule};
use xintiao_core::leave::{LeaveDuration, LeaveEntry, LeaveKind, LeaveResult};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::time_clock::ClockEntry;
use xintiao_core::user_profile::{AmountBasis, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{HolidaysByYear, WorkCalendar};
use xintiao_core::year_projection::{self, MonthResult};
use xintiao_core::{CivilDate, Instant, Money, Rate};

type Months = Vec<Option<MonthResult>>;

const STANDARD: &WorkSchedule = &WorkSchedule::STANDARD;
const NET_BASES: [AmountBasis; 2] = [AmountBasis::NetCash, AmountBasis::NetWithHousingFund];

/// 仓库 data/ 下的正式全国政策（没有下载目录）。
fn repository_national() -> NationalPolicy {
    let downloaded = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloaded).national().expect("正式全国政策应能读取")
}

fn project(profile: &UserProfile, options: YearInputOptions) -> Months {
    let city = fixture_city();
    let national = repository_national();
    let input = profile.year_input(2026, &national, &city, &options, &HolidaysByYear::new()).unwrap();
    year_projection::project(&input, &city, &national.tax_rules).unwrap()
}

struct Projections {
    baseline: Months,
    with_leave: Months,
    with_leave_and_bonuses: Months,
}

fn projections(profile: &UserProfile) -> Projections {
    let without_overtime = YearInputOptions { include_overtime: false, ..YearInputOptions::default() };
    Projections {
        baseline: project(
            profile,
            YearInputOptions { include_leave: false, include_bonuses: false, ..without_overtime },
        ),
        with_leave: project(profile, YearInputOptions { include_bonuses: false, ..without_overtime }),
        with_leave_and_bonuses: project(profile, without_overtime),
    }
}

fn leave_results(profile: &UserProfile) -> Vec<LeaveResult> {
    profile.leave_results(&HolidaysByYear::new()).unwrap()
}

fn entry(date: CivilDate, kind: LeaveKind, duration: LeaveDuration) -> LeaveEntry {
    LeaveEntry::new(date, kind, duration, Rate::new(Decimal::ZERO))
}

/// 某月（下标从 0 起）的结果；该月必须存在。
fn at(months: &[Option<MonthResult>], index: usize) -> &MonthResult {
    months[index].as_ref().unwrap()
}

fn total(months: &[Option<MonthResult>], basis: AmountBasis) -> Decimal {
    months.iter().fold(Decimal::ZERO, |sum, m| sum + m.as_ref().map_or(Decimal::ZERO, |r| r.amount(basis).decimal()))
}

fn tolerance() -> Decimal {
    dec("0.000001")
}

#[test]
fn net_leave_affects_the_day_and_reconciles_to_monthly_and_annual_projections() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.leave_entries = Some(vec![
        entry(day(2026, 2, 5), LeaveKind::Personal, LeaveDuration::FullDay),
        entry(day(2026, 11, 18), LeaveKind::Personal, LeaveDuration::HalfDay),
    ]);
    let result = projections(&profile);
    let leave = leave_results(&profile);
    let calendar = WorkCalendar::default();
    for basis in NET_BASES {
        let dashboard = |date: CivilDate, hour: i32, leave_results: &[LeaveResult]| {
            Dashboard::make(&DashboardInput {
                leave: leave_results,
                leave_months: if leave_results.is_empty() { None } else { Some(&result.with_leave) },
                ..DashboardInput::new(date, hour * 3600, basis, &result.baseline, &calendar, STANDARD, 10)
            })
        };
        let date = day(2026, 11, 18);
        let plain = dashboard(date, 11, &[]);
        let adjusted = dashboard(date, 11, &leave);
        let daily = at(&result.baseline, 10).amount(basis).decimal() / Decimal::from(21);
        let deduction = daily.min(leave[1].deduction.decimal());
        let expected_daily_impact = deduction * Decimal::from(90) / Decimal::from(480);
        let expected_tax_impact =
            at(&result.baseline, 10).tax.tax.decimal() - at(&result.with_leave, 10).tax.tax.decimal();
        assert!((adjusted.snapshot.today - (plain.snapshot.today - expected_daily_impact)).abs() < tolerance());
        assert!(
            (adjusted.snapshot.month_to_date
                - (plain.snapshot.month_to_date - expected_daily_impact + expected_tax_impact))
                .abs()
                < tolerance()
        );
        let november_end = dashboard(day(2026, 11, 30), 19, &leave);
        assert_eq!(november_end.snapshot.month_to_date, at(&result.with_leave, 10).amount(basis).decimal());
        let year_end = dashboard(day(2026, 12, 31), 19, &leave);
        assert_eq!(year_end.year_to_date, total(&result.with_leave, basis));
    }
}

#[test]
fn leave_tax_and_bonus_interaction_reconcile_without_double_counting() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.leave_entries = Some(vec![
        entry(day(2026, 3, 18), LeaveKind::Personal, LeaveDuration::FullDay),
        entry(day(2026, 11, 18), LeaveKind::Personal, LeaveDuration::HalfDay),
    ]);
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 3, "奖金", yuan(100_000), BonusMethod::Integrated)]);
    let result = projections(&profile);
    let leave = leave_results(&profile);
    let bonus_without_leave = project(
        &profile,
        YearInputOptions { include_overtime: false, include_leave: false, ..YearInputOptions::default() },
    );
    assert_ne!(
        at(&result.with_leave_and_bonuses, 2).total_tax() - at(&result.with_leave, 2).total_tax(),
        at(&bonus_without_leave, 2).total_tax() - at(&result.baseline, 2).total_tax()
    );
    assert!((3..12).any(|i| at(&result.baseline, i).total_tax() != at(&result.with_leave, i).total_tax()));
    let calendar = WorkCalendar::default();
    for basis in NET_BASES {
        let adjusted = |date: CivilDate, second_of_day: i32| {
            Dashboard::make(&DashboardInput {
                bonus_months: Some(&result.with_leave_and_bonuses),
                leave: &leave,
                leave_months: Some(&result.with_leave),
                ..DashboardInput::new(date, second_of_day, basis, &result.baseline, &calendar, STANDARD, 10)
            })
        };
        let plain = |date: CivilDate| {
            Dashboard::make(&DashboardInput::new(date, 0, basis, &result.baseline, &calendar, STANDARD, 10))
        };
        let before_payday = adjusted(day(2026, 3, 9), 0);
        let on_payday = adjusted(day(2026, 3, 10), 0);
        let tax_impact = at(&result.baseline, 2).tax.tax.decimal() - at(&result.with_leave, 2).tax.tax.decimal();
        let bonus_impact = at(&result.with_leave_and_bonuses, 2).amount(basis).decimal()
            - at(&result.with_leave, 2).amount(basis).decimal();
        let baseline_before = plain(day(2026, 3, 9));
        let baseline_on = plain(day(2026, 3, 10));
        assert_eq!(before_payday.snapshot.month_to_date, baseline_before.snapshot.month_to_date);
        assert_eq!(on_payday.snapshot.month_to_date, baseline_on.snapshot.month_to_date + tax_impact + bonus_impact);
        let year_end = adjusted(day(2026, 12, 31), 19 * 3600);
        assert_eq!(year_end.year_to_date, total(&result.with_leave_and_bonuses, basis));
    }
}

#[test]
fn negative_monthly_net_does_not_animate_and_still_reconciles() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.payroll_adjustments =
        Some(vec![PayrollAdjustment::new("扣款", AdjustmentKind::AfterTaxDeduction, yuan(30_000), 11, 11)]);
    profile.leave_entries = Some(vec![entry(day(2026, 11, 18), LeaveKind::Personal, LeaveDuration::FullDay)]);
    let result = projections(&profile);
    let leave = leave_results(&profile);
    let calendar = WorkCalendar::default();
    for basis in NET_BASES {
        assert!(at(&result.with_leave, 10).amount(basis) < Money::ZERO);
        let make = |d: i32, hour: i32| {
            Dashboard::make(&DashboardInput {
                leave: &leave,
                leave_months: Some(&result.with_leave),
                ..DashboardInput::new(day(2026, 11, d), hour * 3600, basis, &result.baseline, &calendar, STANDARD, 10)
            })
        };
        let day_of_leave = make(18, 11);
        assert_eq!(day_of_leave.snapshot.today, Decimal::ZERO);
        assert_eq!(day_of_leave.snapshot.per_second, Decimal::ZERO);
        let end = make(30, 19);
        assert_eq!(end.snapshot.month_to_date, at(&result.with_leave, 10).amount(basis).decimal());
    }
}

#[test]
fn leave_can_make_positive_baseline_net_negative() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.leave_entries =
        Some((1..=30).map(|d| entry(day(2026, 11, d), LeaveKind::Unpaid, LeaveDuration::FullDay)).collect());
    let result = projections(&profile);
    let leave = leave_results(&profile);
    let calendar = WorkCalendar::default();
    for basis in NET_BASES {
        assert!(at(&result.baseline, 10).amount(basis) > Money::ZERO);
        assert!(at(&result.with_leave, 10).amount(basis) < Money::ZERO);
        let make = |d: i32, hour: i32| {
            Dashboard::make(&DashboardInput {
                leave: &leave,
                leave_months: Some(&result.with_leave),
                ..DashboardInput::new(day(2026, 11, d), hour * 3600, basis, &result.baseline, &calendar, STANDARD, 10)
            })
        };
        let day_of_leave = make(18, 11);
        assert_eq!(day_of_leave.snapshot.today, Decimal::ZERO);
        assert_eq!(day_of_leave.snapshot.per_second, Decimal::ZERO);
        let end = make(30, 19);
        assert_eq!(end.snapshot.month_to_date, at(&result.with_leave, 10).amount(basis).decimal());
    }
}

#[test]
fn missing_leave_tax_projection_is_not_reported_as_an_estimate() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.leave_entries = Some(vec![entry(day(2026, 11, 18), LeaveKind::Personal, LeaveDuration::FullDay)]);
    let result = projections(&profile);
    let leave = leave_results(&profile);
    let calendar = WorkCalendar::default();
    let dashboard = Dashboard::make(&DashboardInput {
        leave: &leave,
        ..DashboardInput::new(
            day(2026, 11, 18),
            11 * 3600,
            AmountBasis::NetCash,
            &result.baseline,
            &calendar,
            STANDARD,
            10,
        )
    });
    assert!(!dashboard.snapshot.amount_available);
    assert!(!dashboard.year_to_date_available);
}

#[test]
fn incomplete_leave_projection_is_not_reported_as_an_estimate() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.leave_entries = Some(vec![entry(day(2026, 11, 18), LeaveKind::Personal, LeaveDuration::FullDay)]);
    let result = projections(&profile);
    let mut incomplete = result.with_leave.clone();
    incomplete[10] = None;
    let leave = leave_results(&profile);
    let calendar = WorkCalendar::default();
    let dashboard = Dashboard::make(&DashboardInput {
        leave: &leave,
        leave_months: Some(&incomplete),
        ..DashboardInput::new(
            day(2026, 11, 18),
            11 * 3600,
            AmountBasis::NetCash,
            &result.baseline,
            &calendar,
            STANDARD,
            10,
        )
    });
    assert!(!dashboard.snapshot.amount_available);
    assert!(!dashboard.year_to_date_available);
}

#[test]
fn no_leave_preserves_negative_baseline_behavior() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.payroll_adjustments =
        Some(vec![PayrollAdjustment::new("扣款", AdjustmentKind::AfterTaxDeduction, yuan(30_000), 11, 11)]);
    let result = projections(&profile);
    let calendar = WorkCalendar::default();
    let clock = EarningsClock::new(WorkCalendar::default(), WorkSchedule::STANDARD);
    let baseline =
        clock.snapshot(day(2026, 11, 18), 11 * 3600, |_, month| at(&result.baseline, (month - 1) as usize).net_cash);
    let dashboard = Dashboard::make(&DashboardInput {
        bonus_months: Some(&result.with_leave_and_bonuses),
        leave_months: Some(&result.with_leave),
        ..DashboardInput::new(
            day(2026, 11, 18),
            11 * 3600,
            AmountBasis::NetCash,
            &result.baseline,
            &calendar,
            STANDARD,
            10,
        )
    });
    assert_eq!(dashboard.snapshot.today, baseline.today);
    assert_eq!(dashboard.snapshot.per_second, baseline.per_second);
}

#[test]
fn payday_after_last_workday_and_overnight_month_boundary_reconcile() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.leave_entries = Some(vec![entry(day(2026, 5, 31), LeaveKind::Personal, LeaveDuration::FullDay)]);
    let result = projections(&profile);
    let leave = leave_results(&profile);
    let schedule = WorkSchedule::new(22 * 3600, 6 * 3600);
    let calendar = WorkCalendar::default();
    for basis in NET_BASES {
        let make = |date: CivilDate, second_of_day: i32| {
            Dashboard::make(&DashboardInput {
                leave: &leave,
                leave_months: Some(&result.with_leave),
                ..DashboardInput::new(date, second_of_day, basis, &result.baseline, &calendar, &schedule, 31)
            })
        };
        let before = make(day(2026, 5, 30), 12 * 3600);
        let end = make(day(2026, 5, 31), 12 * 3600);
        assert_eq!(end.snapshot.month_to_date, at(&result.with_leave, 4).amount(basis).decimal());
        assert_eq!(
            end.snapshot.month_to_date,
            before.snapshot.month_to_date - leave[0].deduction.decimal()
                + at(&result.baseline, 4).total_tax().decimal()
                - at(&result.with_leave, 4).total_tax().decimal()
        );
        let june = make(day(2026, 6, 1), 3600);
        assert_eq!(june.year_to_date, total(&result.with_leave[..5], basis));
    }
}

#[test]
fn leave_adjusts_clock_linked_net_earnings() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.leave_entries = Some(vec![entry(day(2026, 11, 18), LeaveKind::Personal, LeaveDuration::HalfDay)]);
    let result = projections(&profile);
    let leave = leave_results(&profile);
    let zone = TimeZone::fixed(tz::offset(8));
    let now = Instant::from_timestamp(
        zone.to_ambiguous_timestamp(date(2026, 11, 18).at(11, 0, 0, 0)).unambiguous().expect("本地时间应有效"),
    );
    let clock_entry = ClockEntry { work_date: day(2026, 11, 18), started_at: now.adding(-3600.0), ended_at: None };
    let calendar = WorkCalendar::default();
    for basis in NET_BASES {
        let dashboard = Dashboard::make(&DashboardInput {
            clock_input: Some(ClockInput { now, entries: &[clock_entry], time_zone: zone.clone() }),
            leave: &leave,
            leave_months: Some(&result.with_leave),
            ..DashboardInput::new(
                clock_entry.work_date,
                11 * 3600,
                basis,
                &result.baseline,
                &calendar,
                STANDARD,
                10,
            )
        });
        let daily = at(&result.baseline, 10).amount(basis).decimal() / Decimal::from(21);
        assert!(
            (dashboard.snapshot.today
                - Decimal::ZERO.max(daily - leave[0].deduction.decimal()) / Decimal::from(8))
            .abs()
                < tolerance()
        );
    }
}

#[test]
fn overnight_shift_uses_prior_month_and_new_year_totals() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.leave_entries = Some(vec![
        entry(day(2026, 1, 2), LeaveKind::Personal, LeaveDuration::FullDay),
        entry(day(2026, 11, 30), LeaveKind::Personal, LeaveDuration::HalfDay),
    ]);
    let result = projections(&profile);
    let leave = leave_results(&profile);
    let schedule = WorkSchedule::new(22 * 3600, 6 * 3600);
    let calendar = WorkCalendar::default();
    for basis in NET_BASES {
        let make = |date: CivilDate, second_of_day: i32, payday: i32| {
            Dashboard::make(&DashboardInput {
                bonus_months: Some(&result.with_leave_and_bonuses),
                leave: &leave,
                leave_months: Some(&result.with_leave),
                ..DashboardInput::new(date, second_of_day, basis, &result.baseline, &calendar, &schedule, payday)
            })
        };
        let midnight = make(day(2026, 12, 1), 3600, 10);
        assert_eq!(midnight.snapshot.work_date, day(2026, 11, 30));
        let end = make(day(2026, 12, 1), 6 * 3600, 10);
        assert_eq!(end.year_to_date, total(&result.with_leave[..11], basis));
        let new_year = make(day(2026, 1, 1), 3600, 1);
        assert_eq!(new_year.snapshot.work_date, day(2025, 12, 31));
        assert_eq!(
            new_year.year_to_date,
            at(&result.baseline, 0).total_tax().decimal() - at(&result.with_leave, 0).total_tax().decimal()
        );
    }
}

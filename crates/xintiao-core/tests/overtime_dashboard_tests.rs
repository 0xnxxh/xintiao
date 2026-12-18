mod common;

use common::*;
use jiff::civil::date;
use jiff::tz::{self, TimeZone};
use rust_decimal::Decimal;
use uuid::Uuid;
use xintiao_core::bonus::{BonusEntry, BonusMethod};
use xintiao_core::dashboard::{ClockInput, Dashboard, DashboardInput};
use xintiao_core::earnings_clock::WorkSchedule;
use xintiao_core::leave::{LeaveDuration, LeaveEntry, LeaveKind};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::time_clock::ClockEntry;
use xintiao_core::user_profile::{AmountBasis, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{HolidaysByYear, WorkCalendar};
use xintiao_core::year_projection::{self, MonthResult};
use xintiao_core::{CivilDate, Instant, Rate};

type Months = Vec<Option<MonthResult>>;

const STANDARD: &WorkSchedule = &WorkSchedule::STANDARD;

/// 仓库 data/ 下的正式全国政策（没有下载目录）。
fn repository_national() -> NationalPolicy {
    let downloaded = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloaded).national().expect("正式全国政策应能读取")
}

fn project(profile: &UserProfile, year: i32, options: YearInputOptions) -> Months {
    let city = fixture_city();
    let national = repository_national();
    let input = profile.year_input(year, &national, &city, &options, &HolidaysByYear::new()).unwrap();
    year_projection::project(&input, &city, &national.tax_rules).unwrap()
}

struct Projections {
    baseline: Months,
    leave: Months,
    bonuses: Months,
    overtime: Months,
}

fn projections(profile: &UserProfile, year: i32) -> Projections {
    let run = |overtime: bool, leave: bool, bonuses: bool| {
        project(
            profile,
            year,
            YearInputOptions {
                include_overtime: overtime,
                include_leave: leave,
                include_bonuses: bonuses,
                ..YearInputOptions::default()
            },
        )
    };
    Projections {
        baseline: run(false, false, false),
        leave: run(false, true, false),
        bonuses: run(false, true, true),
        overtime: run(true, true, true),
    }
}

/// 某月（下标从 0 起）的结果；该月必须存在。
fn at(months: &[Option<MonthResult>], index: usize) -> &MonthResult {
    months[index].as_ref().unwrap()
}

fn amount(months: &[Option<MonthResult>], index: usize, basis: AmountBasis) -> Decimal {
    at(months, index).amount(basis).decimal()
}

#[test]
fn manual_overtime_enters_totals_on_payday_without_changing_today() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.overtime_entries = Some(vec![
        OvertimeEntry::new(day(2026, 11, 18), 120, OvertimeKind::Weekday),
        OvertimeEntry { paid_next_month: true, ..OvertimeEntry::new(day(2026, 11, 21), 120, OvertimeKind::RestDay) },
        OvertimeEntry { is_compensated: true, ..OvertimeEntry::new(day(2026, 11, 22), 120, OvertimeKind::RestDay) },
    ]);
    let result = projections(&profile, 2026);
    let calendar = WorkCalendar::default();
    for basis in AmountBasis::ALL {
        let dashboard = |date: CivilDate, include_overtime: bool| {
            Dashboard::make(&DashboardInput {
                bonus_months: Some(&result.bonuses),
                leave_months: Some(&result.leave),
                overtime_months: if include_overtime { Some(&result.overtime) } else { None },
                ..DashboardInput::new(date, 11 * 3600, basis, &result.baseline, &calendar, STANDARD, 10)
            })
        };
        let before = day(2026, 11, 9);
        assert_eq!(dashboard(before, true).year_to_date, dashboard(before, false).year_to_date);
        let payday = day(2026, 11, 10);
        let added = amount(&result.overtime, 10, basis) - amount(&result.bonuses, 10, basis);
        let adjusted = dashboard(payday, true);
        let plain = dashboard(payday, false);
        assert_eq!(adjusted.snapshot.today, plain.snapshot.today);
        assert_eq!(adjusted.snapshot.per_second, plain.snapshot.per_second);
        assert_eq!(adjusted.snapshot.month_to_date, plain.snapshot.month_to_date + added);
        assert_eq!(adjusted.year_to_date, plain.year_to_date + added);
        if basis == AmountBasis::Gross {
            assert_eq!(added, Decimal::from(300));
        }
        let december = day(2026, 12, 10);
        let december_added = amount(&result.overtime, 11, basis) - amount(&result.bonuses, 11, basis);
        assert_eq!(
            dashboard(december, true).snapshot.month_to_date,
            dashboard(december, false).snapshot.month_to_date + december_added
        );
        if basis == AmountBasis::Gross {
            assert_eq!(december_added, Decimal::from(400));
        }
    }
}

#[test]
fn overtime_leave_and_bonus_taxes_reconcile_without_double_counting() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.overtime_entries = Some(vec![OvertimeEntry {
        base_override: Some(yuan(3_480_000)),
        ..OvertimeEntry::new(day(2026, 3, 18), 120, OvertimeKind::Weekday)
    }]);
    profile.leave_entries = Some(vec![LeaveEntry::new(
        day(2026, 3, 18),
        LeaveKind::Personal,
        LeaveDuration::HalfDay,
        Rate::new(Decimal::ZERO),
    )]);
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 3, "奖金", yuan(100_000), BonusMethod::Integrated)]);
    let result = projections(&profile, 2026);
    let leave = profile.leave_results(&HolidaysByYear::new()).unwrap();
    assert!((3..12).any(|i| at(&result.overtime, i).total_tax() != at(&result.bonuses, i).total_tax()));
    let overtime_alone = project(
        &profile,
        2026,
        YearInputOptions { include_leave: false, include_bonuses: false, ..YearInputOptions::default() },
    );
    assert_ne!(
        at(&result.overtime, 2).total_tax() - at(&result.bonuses, 2).total_tax(),
        at(&overtime_alone, 2).total_tax() - at(&result.baseline, 2).total_tax()
    );
    let calendar = WorkCalendar::default();
    for basis in AmountBasis::ALL {
        let make = |date: CivilDate, second_of_day: i32, include_overtime: bool| {
            Dashboard::make(&DashboardInput {
                bonus_months: Some(&result.bonuses),
                leave: &leave,
                leave_months: Some(&result.leave),
                overtime_months: if include_overtime { Some(&result.overtime) } else { None },
                ..DashboardInput::new(date, second_of_day, basis, &result.baseline, &calendar, STANDARD, 10)
            })
        };
        let overtime_day = make(day(2026, 3, 18), 11 * 3600, true);
        let plain = make(day(2026, 3, 18), 11 * 3600, false);
        assert_eq!(overtime_day.snapshot.today, plain.snapshot.today);
        let april = make(day(2026, 4, 10), 0, true);
        let april_plain = make(day(2026, 4, 10), 0, false);
        // 本月累计加上再减去上万元的金额时，十进制最后一位可能舍入，见 `assert_same_amount`
        assert_same_amount(
            april.snapshot.month_to_date,
            april_plain.snapshot.month_to_date + amount(&result.overtime, 3, basis) - amount(&result.bonuses, 3, basis),
        );
        let year_end = make(day(2026, 12, 31), 19 * 3600, true);
        assert_eq!(
            year_end.year_to_date,
            result
                .overtime
                .iter()
                .fold(Decimal::ZERO, |sum, m| sum + m.as_ref().map_or(Decimal::ZERO, |r| r.amount(basis).decimal()))
        );
    }
}

fn next_year_overtime_profile() -> UserProfile {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.start_year = Some(2026);
    profile.overtime_entries = Some(vec![OvertimeEntry {
        paid_next_month: true,
        ..OvertimeEntry::new(day(2026, 12, 31), 120, OvertimeKind::Weekday)
    }]);
    profile
}

#[test]
fn prior_year_overtime_is_included_in_next_year_payment_month() {
    let profile = next_year_overtime_profile();
    let result = projections(&profile, 2027);
    let calendar = WorkCalendar::default();
    let make = |date: CivilDate| {
        Dashboard::make(&DashboardInput {
            bonus_months: Some(&result.bonuses),
            leave_months: Some(&result.leave),
            overtime_months: Some(&result.overtime),
            ..DashboardInput::new(date, 0, AmountBasis::Gross, &result.baseline, &calendar, STANDARD, 10)
        })
    };
    let before = make(day(2027, 1, 9));
    let payday = make(day(2027, 1, 10));
    assert_eq!(payday.year_to_date, before.year_to_date + Decimal::from(300));
}

#[test]
fn incomplete_overtime_projection_is_unavailable() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.overtime_entries = Some(vec![OvertimeEntry::new(day(2026, 11, 18), 120, OvertimeKind::Weekday)]);
    let result = projections(&profile, 2026);
    let mut incomplete = result.overtime.clone();
    incomplete[10] = None;
    let calendar = WorkCalendar::default();
    let dashboard = Dashboard::make(&DashboardInput {
        bonus_months: Some(&result.bonuses),
        leave_months: Some(&result.leave),
        overtime_months: Some(&incomplete),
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
fn overnight_new_year_and_clock_linkage_preserve_payday_estimates() {
    let profile = next_year_overtime_profile();
    let result = projections(&profile, 2027);
    let zone = TimeZone::fixed(tz::offset(8));
    let now = Instant::from_timestamp(
        zone.to_ambiguous_timestamp(date(2027, 1, 1).at(1, 0, 0, 0)).unambiguous().expect("本地时间应有效"),
    );
    let entry = ClockEntry { work_date: day(2026, 12, 31), started_at: now.adding(-3.0 * 3600.0), ended_at: None };
    let calendar = WorkCalendar::default();
    let schedule = WorkSchedule::new(22 * 3600, 6 * 3600);
    let dashboard = Dashboard::make(&DashboardInput {
        bonus_months: Some(&result.bonuses),
        clock_input: Some(ClockInput { now, entries: &[entry], time_zone: zone.clone() }),
        leave_months: Some(&result.leave),
        overtime_months: Some(&result.overtime),
        ..DashboardInput::new(day(2027, 1, 1), 3600, AmountBasis::Gross, &result.baseline, &calendar, &schedule, 1)
    });
    assert!(!dashboard.snapshot.amount_available);
    assert!(dashboard.year_to_date_available);
    assert_eq!(dashboard.year_to_date, Decimal::from(300));
}

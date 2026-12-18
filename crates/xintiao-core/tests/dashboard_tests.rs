mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use jiff::civil::date;
use jiff::tz::{self, TimeZone};
use rust_decimal::Decimal;
use uuid::Uuid;
use xintiao_core::bonus::{BonusEntry, BonusMethod};
use xintiao_core::city_policy::CityPolicy;
use xintiao_core::contributions::ItemOverride;
use xintiao_core::dashboard::{ClockInput, Dashboard, DashboardInput};
use xintiao_core::earnings_clock::{WorkSchedule, WorkState};
use xintiao_core::leave::{DayDivisor, LeaveDuration, LeaveEntry, LeaveKind, LeaveRules};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::special_deductions::{DeductionShare, SpecialDeductionEntry, SpecialDeductionKind};
use xintiao_core::time_clock::{self, ClockEntry};
use xintiao_core::user_profile::{AmountBasis, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{HolidaysByYear, WeekPattern, WorkCalendar};
use xintiao_core::year_projection::{self, MonthResult};
use xintiao_core::{Instant, Money, Rate};

type Months = Vec<Option<MonthResult>>;

const STANDARD: &WorkSchedule = &WorkSchedule::STANDARD;

fn zone() -> TimeZone {
    TimeZone::fixed(tz::offset(8))
}

fn local(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Instant {
    let local = date(year, month, day).at(hour, minute, 0, 0);
    Instant::from_timestamp(zone().to_ambiguous_timestamp(local).unambiguous().expect("本地时间应有效"))
}

/// 仓库 data/ 下的正式全国政策（没有下载目录）。
fn repository_national() -> NationalPolicy {
    let downloaded = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloaded).national().expect("正式全国政策应能读取")
}

fn project(profile: &UserProfile, national: &NationalPolicy, city: &CityPolicy, options: YearInputOptions) -> Months {
    let input = profile.year_input(2026, national, city, &options, &HolidaysByYear::new()).unwrap();
    year_projection::project(&input, city, &national.tax_rules).unwrap()
}

fn months() -> Months {
    let profile = UserProfile::new("fixture", yuan(20_000));
    project(&profile, &national_fixture(), &fixture_city(), YearInputOptions::default())
}

/// 某月（下标从 0 起）按所选口径的金额；该月必须存在。
fn amount(months: &[Option<MonthResult>], index: usize, basis: AmountBasis) -> Decimal {
    months[index].as_ref().unwrap().amount(basis).decimal()
}

fn total(months: &[Option<MonthResult>], basis: AmountBasis) -> Decimal {
    months.iter().fold(Decimal::ZERO, |sum, m| sum + m.as_ref().map_or(Decimal::ZERO, |r| r.amount(basis).decimal()))
}

fn without_leave() -> YearInputOptions {
    YearInputOptions { include_leave: false, ..YearInputOptions::default() }
}

fn without_bonuses() -> YearInputOptions {
    YearInputOptions { include_bonuses: false, ..YearInputOptions::default() }
}

fn zero_rate() -> Rate {
    Rate::new(Decimal::ZERO)
}

fn scheduled_workday_rules() -> LeaveRules {
    LeaveRules {
        day_divisor: DayDivisor::ScheduledWorkdays,
        personal_payment_rate: zero_rate(),
        unpaid_payment_rate: zero_rate(),
        sick_payment_rate: rate("0.6"),
        paid_payment_rate: Rate::new(Decimal::ONE),
        sick_tiers: None,
    }
}

#[test]
fn profile_round_trips_through_json() {
    let mut p = UserProfile::new("fixture", fen(1_234_567));
    p.week_pattern = WeekPattern::BigSmallWeek { big_week_containing: day(2026, 11, 17) };
    p.special_deductions = vec![SpecialDeductionEntry::months(
        SpecialDeductionKind::ChildEducation { children: 2, share: DeductionShare::Half },
        3,
        12,
    )];
    p.day_overrides = BTreeMap::from([(day(2026, 11, 21), true)]);
    p.insurance_overrides =
        BTreeMap::from([("housing".to_string(), ItemOverride { employee_rate: Some(rate("0.07")), ..Default::default() })]);
    let back: UserProfile = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    assert_eq!(back, p);
}

#[test]
fn year_to_date_at_year_end_equals_annual_total() {
    let m = months();
    let calendar = WorkCalendar::default();
    for basis in AmountBasis::ALL {
        let d = Dashboard::make(&DashboardInput::new(day(2026, 12, 31), 19 * 3600, basis, &m, &calendar, STANDARD, 10));
        let total: Money = m.iter().map(|r| r.as_ref().unwrap().amount(basis)).sum();
        assert_eq!(d.year_to_date, total.decimal());
    }
}

#[test]
fn mid_month_figures() {
    let m = months();
    let calendar = WorkCalendar::default();
    // 2026-11-17 周二 13:30：当天已过 3 个带薪小时；11 月 21 个工作日，此前 11 个
    let d = Dashboard::make(&DashboardInput::new(
        day(2026, 11, 17),
        13 * 3600 + 1800,
        AmountBasis::Gross,
        &m,
        &calendar,
        STANDARD,
        10,
    ));
    assert_eq!(d.snapshot.today, Decimal::from(20_000) * Decimal::from(3 * 3600) / Decimal::from(21 * 28_800));
    assert_eq!(
        d.year_to_date,
        Decimal::from(200_000)
            + Decimal::from(20_000) * Decimal::from(11 * 28_800 + 3 * 3600) / Decimal::from(21 * 28_800)
    );
    assert_eq!(d.housing_fund_year_to_date, yuan(48_000));
    assert_eq!(d.days_to_payday, 23); // 12 月 10 日
    let net = Dashboard::make(&DashboardInput::new(
        day(2026, 11, 17),
        13 * 3600 + 1800,
        AmountBasis::NetCash,
        &m,
        &calendar,
        STANDARD,
        10,
    ));
    assert!(net.snapshot.per_second < d.snapshot.per_second);
}

#[test]
fn gross_leave_reduces_the_recorded_day_and_preserves_monthly_and_yearly_totals() {
    let city = fixture_city();
    let national = national_fixture();
    let mut profile = UserProfile::new("fixture", yuan(21_000));
    profile.leave_rules = Some(scheduled_workday_rules());
    profile.leave_entries =
        Some(vec![LeaveEntry::new(day(2026, 11, 18), LeaveKind::Unpaid, LeaveDuration::FullDay, zero_rate())]);
    let baseline = project(&profile, &national, &city, without_leave());
    let results = profile.leave_results(&HolidaysByYear::new()).unwrap();
    let calendar = WorkCalendar::default();
    let dashboard = |d: i32, hour: i32| {
        Dashboard::make(&DashboardInput {
            leave: &results,
            ..DashboardInput::new(day(2026, 11, d), hour * 3600, AmountBasis::Gross, &baseline, &calendar, STANDARD, 10)
        })
    };
    assert_eq!(dashboard(17, 19).snapshot.month_to_date, Decimal::from(12_000));
    assert_eq!(dashboard(18, 11).snapshot.today, Decimal::ZERO);
    assert_eq!(dashboard(18, 11).snapshot.per_second, Decimal::ZERO);
    assert_eq!(dashboard(18, 19).snapshot.month_to_date, Decimal::from(12_000));
    assert_eq!(dashboard(19, 19).snapshot.month_to_date, Decimal::from(13_000));
    assert_eq!(dashboard(30, 19).snapshot.month_to_date, Decimal::from(20_000));
    assert_eq!(dashboard(30, 19).year_to_date, Decimal::from(230_000));
    let december = Dashboard::make(&DashboardInput {
        leave: &results,
        ..DashboardInput::new(day(2026, 12, 1), 19 * 3600, AmountBasis::Gross, &baseline, &calendar, STANDARD, 10)
    });
    assert!(
        (december.year_to_date - (Decimal::from(230_000) + Decimal::from(21_000) / Decimal::from(23))).abs()
            < dec("0.000001")
    );
}

#[test]
fn gross_leave_can_make_the_month_negative_while_daily_accrual_remains_nonnegative() {
    let city = fixture_city();
    let national = national_fixture();
    let mut profile = UserProfile::new("fixture", yuan(21_000));
    profile.leave_entries = Some(
        (1..=30)
            .map(|d| LeaveEntry::new(day(2026, 11, d), LeaveKind::Unpaid, LeaveDuration::FullDay, zero_rate()))
            .collect(),
    );
    let baseline = project(&profile, &national, &city, without_leave());
    let leave = profile.leave_results(&HolidaysByYear::new()).unwrap();
    let calendar = WorkCalendar::default();
    let end = Dashboard::make(&DashboardInput {
        leave: &leave,
        ..DashboardInput::new(day(2026, 11, 30), 19 * 3600, AmountBasis::Gross, &baseline, &calendar, STANDARD, 10)
    });
    assert_eq!(end.snapshot.today, Decimal::from(1_000) - leave.last().unwrap().deduction.decimal());
    assert!(end.snapshot.per_second > Decimal::ZERO);
    assert_eq!(
        end.snapshot.month_to_date,
        Decimal::from(21_000) - leave.iter().fold(Decimal::ZERO, |sum, l| sum + l.deduction.decimal())
    );
    assert!(end.snapshot.month_to_date < Decimal::ZERO);
}

#[test]
fn gross_bonus_remains_payday_based_when_leave_is_recorded() {
    let city = fixture_city();
    let national = repository_national();
    let mut profile = UserProfile::new("fixture", yuan(21_000));
    profile.leave_entries =
        Some(vec![LeaveEntry::new(day(2026, 11, 18), LeaveKind::Personal, LeaveDuration::HalfDay, zero_rate())]);
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 11, "奖金", yuan(10_000), BonusMethod::Integrated)]);
    let baseline = project(
        &profile,
        &national,
        &city,
        YearInputOptions { include_leave: false, include_bonuses: false, ..YearInputOptions::default() },
    );
    let bonuses = project(&profile, &national, &city, without_leave());
    let leave = profile.leave_results(&HolidaysByYear::new()).unwrap();
    let calendar = WorkCalendar::default();
    let dashboard = |d: i32, bonus_months: Option<&[Option<MonthResult>]>| {
        Dashboard::make(&DashboardInput {
            bonus_months,
            leave: &leave,
            ..DashboardInput::new(day(2026, 11, d), 19 * 3600, AmountBasis::Gross, &baseline, &calendar, STANDARD, 10)
        })
    };
    assert_eq!(dashboard(9, Some(&bonuses)).year_to_date, dashboard(9, None).year_to_date);
    assert_eq!(dashboard(18, Some(&bonuses)).snapshot.today, dashboard(18, None).snapshot.today);
    assert_eq!(dashboard(18, Some(&bonuses)).year_to_date, dashboard(18, None).year_to_date + Decimal::from(10_000));
}

#[test]
fn gross_leave_handles_rest_days_and_deductions_larger_than_daily_income() {
    let city = fixture_city();
    let national = national_fixture();
    let mut profile = UserProfile::new("fixture", yuan(21_000));
    profile.leave_entries = Some(vec![
        LeaveEntry::new(day(2026, 11, 18), LeaveKind::Unpaid, LeaveDuration::FullDay, zero_rate()),
        LeaveEntry::new(day(2026, 11, 21), LeaveKind::Unpaid, LeaveDuration::FullDay, zero_rate()),
    ]);
    let baseline = project(&profile, &national, &city, without_leave());
    let leave = profile.leave_results(&HolidaysByYear::new()).unwrap();
    let calendar = WorkCalendar {
        pattern: WeekPattern::Custom { work_weekdays: BTreeSet::from_iter(1..=7) },
        overrides: BTreeMap::from([(day(2026, 11, 21), false)]),
        ..WorkCalendar::default()
    };
    let make = |d: i32, second_of_day: i32| {
        Dashboard::make(&DashboardInput {
            leave: &leave,
            ..DashboardInput::new(day(2026, 11, d), second_of_day, AmountBasis::Gross, &baseline, &calendar, STANDARD, 10)
        })
    };
    let leave_day = make(18, 19 * 3600);
    assert!(leave[0].deduction.decimal() > Decimal::from(21_000) / Decimal::from(29));
    assert_eq!(leave_day.snapshot.today, Decimal::ZERO);
    assert_eq!(
        leave_day.snapshot.month_to_date,
        Decimal::from(21_000) * Decimal::from(18) / Decimal::from(29) - leave[0].deduction.decimal()
    );
    let rest = make(21, 12 * 3600);
    assert_eq!(rest.snapshot.today, Decimal::ZERO);
    assert_eq!(
        rest.snapshot.month_to_date,
        Decimal::from(21_000) * Decimal::from(20) / Decimal::from(29)
            - leave[0].deduction.decimal()
            - leave[1].deduction.decimal()
    );
    let end = make(30, 19 * 3600);
    assert_eq!(
        end.snapshot.month_to_date,
        Decimal::from(21_000) - leave.iter().fold(Decimal::ZERO, |sum, l| sum + l.deduction.decimal())
    );
}

#[test]
fn gross_leave_works_with_clock_linkage_and_net_requires_its_projection() {
    let city = fixture_city();
    let national = national_fixture();
    let mut profile = UserProfile::new("fixture", yuan(21_000));
    profile.leave_rules = Some(scheduled_workday_rules());
    profile.leave_entries =
        Some(vec![LeaveEntry::new(day(2026, 11, 18), LeaveKind::Personal, LeaveDuration::HalfDay, zero_rate())]);
    let baseline = project(&profile, &national, &city, without_leave());
    let leave = profile.leave_results(&HolidaysByYear::new()).unwrap();
    let start = local(2026, 11, 18, 9, 30);
    let now = local(2026, 11, 18, 11, 30);
    let clocked = time_clock::clock_in(&profile, start, &zone()).unwrap();
    let clock_input = ClockInput { now, entries: clocked.clock_entries.as_ref().unwrap(), time_zone: zone() };
    let calendar = WorkCalendar::default();
    let make = |basis: AmountBasis| {
        Dashboard::make(&DashboardInput {
            clock_input: Some(clock_input.clone()),
            leave: &leave,
            ..DashboardInput::new(day(2026, 11, 18), 11 * 3600 + 1800, basis, &baseline, &calendar, STANDARD, 10)
        })
    };
    let gross = make(AmountBasis::Gross);
    assert_eq!(gross.snapshot.today, Decimal::from(125));
    assert_eq!(gross.snapshot.month_to_date, Decimal::from(12_125));
    let net = make(AmountBasis::NetCash);
    assert!(!net.snapshot.amount_available);
    assert!(!net.year_to_date_available);
}

#[test]
fn clock_linkage_is_opt_in_and_works_for_all_amount_bases() {
    let projections = months();
    let now = local(2026, 11, 18, 11, 0);
    let start = now.adding(-3600.0);
    let profile = time_clock::clock_in(&UserProfile::new("fixture", yuan(20_000)), start, &zone()).unwrap();
    let entries = profile.clock_entries.as_ref().unwrap();
    let calendar = WorkCalendar::default();
    for basis in AmountBasis::ALL {
        let scheduled = Dashboard::make(&DashboardInput::new(
            day(2026, 11, 18),
            11 * 3600,
            basis,
            &projections,
            &calendar,
            STANDARD,
            10,
        ));
        let linked = Dashboard::make(&DashboardInput {
            clock_input: Some(ClockInput { now, entries, time_zone: zone() }),
            ..DashboardInput::new(day(2026, 11, 18), 11 * 3600, basis, &projections, &calendar, STANDARD, 10)
        });
        let month_amount = amount(&projections, 10, basis);
        assert_eq!(linked.snapshot.state, WorkState::ClockedIn { seconds_to_end: 7 * 3600 + 1800 });
        assert_eq!(linked.snapshot.today, month_amount / Decimal::from(21 * 8));
        assert_eq!(
            linked.year_to_date,
            (0..10).fold(Decimal::ZERO, |sum, i| sum + amount(&projections, i, basis)) + linked.snapshot.month_to_date
        );
        assert_eq!(scheduled.snapshot.paid_seconds_today, 5400);
        assert_eq!(linked.snapshot.paid_seconds_today, 3600);
    }
}

#[test]
fn clock_linkage_keeps_bonus_payday_and_shows_missing_previous_year() {
    let city = fixture_city();
    let national = repository_national();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 1, "奖金", yuan(10_000), BonusMethod::Integrated)]);
    let baseline = project(&profile, &national, &city, without_bonuses());
    let bonus = project(&profile, &national, &city, YearInputOptions::default());
    let now = local(2026, 1, 1, 1, 0);
    let start = now.adding(-3.0 * 3600.0);
    let clocked = time_clock::clock_in(&profile, start, &zone()).unwrap();
    let calendar = WorkCalendar::default();
    let schedule = WorkSchedule::new(22 * 3600, 6 * 3600);
    let result = Dashboard::make(&DashboardInput {
        bonus_months: Some(&bonus),
        clock_input: Some(ClockInput { now, entries: clocked.clock_entries.as_ref().unwrap(), time_zone: zone() }),
        ..DashboardInput::new(day(2026, 1, 1), 3600, AmountBasis::Gross, &baseline, &calendar, &schedule, 1)
    });
    assert!(!result.snapshot.amount_available);
    assert!(result.year_to_date_available);
    assert_eq!(result.year_to_date, Decimal::from(10_000));
}

#[test]
fn missed_clock_out_keeps_current_totals_available_as_estimates() {
    let projections = months();
    let now = local(2026, 11, 18, 11, 0);
    let profile =
        time_clock::clock_in(&UserProfile::new("fixture", yuan(20_000)), now.adding(-86_400.0), &zone()).unwrap();
    let calendar = WorkCalendar::default();
    let dashboard = Dashboard::make(&DashboardInput {
        clock_input: Some(ClockInput { now, entries: profile.clock_entries.as_ref().unwrap(), time_zone: zone() }),
        ..DashboardInput::new(day(2026, 11, 18), 11 * 3600, AmountBasis::Gross, &projections, &calendar, STANDARD, 10)
    });
    assert_eq!(dashboard.snapshot.state, WorkState::WaitingForClockIn);
    assert!(dashboard.snapshot.amount_available);
    assert!(dashboard.year_to_date_available);
    assert_eq!(dashboard.snapshot.today, Decimal::ZERO);
    assert_eq!(
        dashboard.snapshot.month_to_date,
        amount(&projections, 10, AmountBasis::Gross) * Decimal::from(12) / Decimal::from(21)
    );
}

#[test]
fn mismatched_clock_date_still_makes_current_totals_unavailable() {
    let projections = months();
    let now = local(2026, 11, 18, 11, 0);
    let entry = ClockEntry { work_date: day(2026, 11, 18), started_at: now.adding(-86_400.0), ended_at: None };
    let calendar = WorkCalendar::default();
    let dashboard = Dashboard::make(&DashboardInput {
        clock_input: Some(ClockInput { now, entries: &[entry], time_zone: zone() }),
        ..DashboardInput::new(day(2026, 11, 18), 11 * 3600, AmountBasis::Gross, &projections, &calendar, STANDARD, 10)
    });
    assert_eq!(dashboard.snapshot.state, WorkState::ClockAmountUnavailable);
    assert!(!dashboard.snapshot.amount_available);
    assert!(!dashboard.year_to_date_available);
}

#[test]
fn payday_clamps_to_month_length() {
    let m = months();
    let calendar = WorkCalendar::default();
    let d = Dashboard::make(&DashboardInput::new(day(2026, 2, 10), 0, AmountBasis::Gross, &m, &calendar, STANDARD, 31));
    assert_eq!(d.days_to_payday, 18); // 2 月 28 日
    let e = Dashboard::make(&DashboardInput::new(day(2026, 12, 20), 0, AmountBasis::Gross, &m, &calendar, STANDARD, 10));
    assert_eq!(e.days_to_payday, 21); // 次年 1 月 10 日
}

#[test]
fn bonuses_and_their_withholding_impact_enter_totals_on_payday_without_changing_today() {
    let city = fixture_city();
    let national = repository_national();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![
        BonusEntry::new(2026, 1, "年终奖", yuan(36_000), BonusMethod::Separate),
        BonusEntry::new(2026, 2, "绩效奖", yuan(160_000), BonusMethod::Integrated),
    ]);
    let baseline = project(&profile, &national, &city, without_bonuses());
    let with_bonuses = project(&profile, &national, &city, YearInputOptions::default());
    let calendar = WorkCalendar::default();
    for basis in AmountBasis::ALL {
        let dashboard = |date, bonus_months: Option<&[Option<MonthResult>]>| {
            Dashboard::make(&DashboardInput {
                bonus_months,
                ..DashboardInput::new(date, 0, basis, &baseline, &calendar, STANDARD, 10)
            })
        };
        let before = dashboard(day(2026, 1, 9), Some(&with_bonuses));
        let before_baseline = dashboard(day(2026, 1, 9), None);
        assert_eq!(before.snapshot.month_to_date, before_baseline.snapshot.month_to_date);
        assert_eq!(before.year_to_date, before_baseline.year_to_date);

        let paid = dashboard(day(2026, 1, 10), Some(&with_bonuses));
        let paid_baseline = dashboard(day(2026, 1, 10), None);
        let january_delta = amount(&with_bonuses, 0, basis) - amount(&baseline, 0, basis);
        assert_eq!(
            january_delta,
            if basis == AmountBasis::Gross { Decimal::from(36_000) } else { Decimal::from(34_920) }
        );
        assert_eq!(paid.snapshot.today, paid_baseline.snapshot.today);
        assert_eq!(paid.snapshot.per_second, paid_baseline.snapshot.per_second);
        assert_eq!(paid.snapshot.month_to_date, paid_baseline.snapshot.month_to_date + january_delta);
        assert_eq!(paid.year_to_date, paid_baseline.year_to_date + january_delta);
        let now = local(2026, 1, 10, 12, 0);
        let linked = Dashboard::make(&DashboardInput {
            bonus_months: Some(&with_bonuses),
            clock_input: Some(ClockInput { now, entries: &[], time_zone: zone() }),
            ..DashboardInput::new(day(2026, 1, 10), 12 * 3600, basis, &baseline, &calendar, STANDARD, 10)
        });
        let linked_plain = Dashboard::make(&DashboardInput {
            clock_input: Some(ClockInput { now, entries: &[], time_zone: zone() }),
            ..DashboardInput::new(day(2026, 1, 10), 12 * 3600, basis, &baseline, &calendar, STANDARD, 10)
        });
        assert_eq!(linked.snapshot.month_to_date, linked_plain.snapshot.month_to_date + january_delta);
        assert_eq!(linked.year_to_date, linked_plain.year_to_date + january_delta);

        let later_month: usize = (3..=12)
            .find(|m| {
                with_bonuses[m - 1].as_ref().unwrap().amount(basis) != baseline[m - 1].as_ref().unwrap().amount(basis)
            })
            .or((basis == AmountBasis::Gross).then_some(3))
            .expect("应有受奖金影响的后续月份");
        let current_delta = amount(&with_bonuses, later_month - 1, basis) - amount(&baseline, later_month - 1, basis);
        let earlier_delta = (0..later_month - 1)
            .fold(Decimal::ZERO, |sum, i| sum + amount(&with_bonuses, i, basis) - amount(&baseline, i, basis));
        for d in [9, 10] {
            let date = day(2026, later_month as i32, d);
            let actual = dashboard(date, Some(&with_bonuses));
            let plain = dashboard(date, None);
            let payable_delta = if d == 10 { current_delta } else { Decimal::ZERO };
            assert_eq!(actual.snapshot.month_to_date, plain.snapshot.month_to_date + payable_delta);
            assert_eq!(actual.year_to_date, plain.year_to_date + earlier_delta + payable_delta);
        }
        let end = Dashboard::make(&DashboardInput {
            bonus_months: Some(&with_bonuses),
            ..DashboardInput::new(day(2026, 12, 31), 19 * 3600, basis, &baseline, &calendar, STANDARD, 10)
        });
        assert_eq!(end.year_to_date, total(&with_bonuses, basis));
    }
}

#[test]
fn bonus_payday_clamps_and_uses_civil_date_during_overnight_shift() {
    let city = fixture_city();
    let national = repository_national();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 2, "奖金", yuan(10_000), BonusMethod::Integrated)]);
    let baseline = project(&profile, &national, &city, without_bonuses());
    let with_bonuses = project(&profile, &national, &city, YearInputOptions::default());
    let default_calendar = WorkCalendar::default();
    let clamped = Dashboard::make(&DashboardInput {
        bonus_months: Some(&with_bonuses),
        ..DashboardInput::new(day(2026, 2, 28), 0, AmountBasis::Gross, &baseline, &default_calendar, STANDARD, 31)
    });
    let plain = Dashboard::make(&DashboardInput::new(
        day(2026, 2, 28),
        0,
        AmountBasis::Gross,
        &baseline,
        &default_calendar,
        STANDARD,
        31,
    ));
    assert_eq!(clamped.snapshot.month_to_date, plain.snapshot.month_to_date + Decimal::from(10_000));

    let overnight = WorkSchedule::new(22 * 3600, 6 * 3600);
    let date = day(2026, 2, 1);
    let calendar = WorkCalendar { overrides: BTreeMap::from([(day(2026, 1, 31), true)]), ..WorkCalendar::default() };
    let night = Dashboard::make(&DashboardInput {
        bonus_months: Some(&with_bonuses),
        ..DashboardInput::new(date, 3600, AmountBasis::Gross, &baseline, &calendar, &overnight, 1)
    });
    let night_plain =
        Dashboard::make(&DashboardInput::new(date, 3600, AmountBasis::Gross, &baseline, &calendar, &overnight, 1));
    assert_eq!(night.snapshot.work_date, day(2026, 1, 31));
    assert_eq!(night.snapshot.month_to_date, night_plain.snapshot.month_to_date);
    assert_eq!(night.year_to_date, night_plain.year_to_date + Decimal::from(10_000));

    if let Some(entries) = profile.bonus_entries.as_mut() {
        entries[0].month = 1;
    }
    let january_bonus = project(&profile, &national, &city, YearInputOptions::default());
    let new_year_night = Dashboard::make(&DashboardInput {
        bonus_months: Some(&january_bonus),
        ..DashboardInput::new(day(2026, 1, 1), 3600, AmountBasis::Gross, &baseline, &default_calendar, &overnight, 1)
    });
    assert_eq!(new_year_night.snapshot.work_date, day(2025, 12, 31));
    assert_eq!(new_year_night.year_to_date, Decimal::from(10_000));
    assert_eq!(new_year_night.snapshot.month_to_date, Decimal::ZERO);
}

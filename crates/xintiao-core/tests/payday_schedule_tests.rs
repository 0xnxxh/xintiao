mod common;

use std::collections::BTreeSet;

use common::*;
use rust_decimal::Decimal;
use xintiao_core::bonus::{BonusEntry, BonusMethod};
use xintiao_core::dashboard::{Dashboard, DashboardInput};
use xintiao_core::earnings_clock::WorkSchedule;
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payday::{PaydayAdjustment, payday_date};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{AmountBasis, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{HolidayKind, Holidays, HolidaysByYear, WeekPattern, WorkCalendar};
use xintiao_core::year_projection::{MonthResult, project};

/// 仓库 data/ 下的正式全国政策。
fn repository_national() -> NationalPolicy {
    PolicyStore::new(data_dir(), std::env::temp_dir().join(format!("xintiao-no-downloads-{}", uuid::Uuid::new_v4())))
        .national()
        .unwrap()
}

fn ignoring_holidays() -> WorkCalendar {
    WorkCalendar { follows_holidays: false, ..Default::default() }
}

fn no_workdays() -> WorkCalendar {
    WorkCalendar {
        pattern: WeekPattern::Custom { work_weekdays: BTreeSet::new() },
        follows_holidays: false,
        ..Default::default()
    }
}

/// 用测试市和正式全国政策推演 2026 年。
fn project_2026(profile: &UserProfile, national: &NationalPolicy, options: &YearInputOptions) -> Vec<Option<MonthResult>> {
    let city = fixture_city();
    let input = profile.year_input(2026, national, &city, options, &HolidaysByYear::new()).unwrap();
    project(&input, &city, &national.tax_rules).unwrap()
}

#[test]
fn weekend_can_move_before_or_after() {
    let calendar = ignoring_holidays();
    assert_eq!(payday_date(2026, 8, 1, PaydayAdjustment::PreviousWorkday, &calendar), Ok(day(2026, 7, 31)));
    assert_eq!(payday_date(2026, 8, 1, PaydayAdjustment::NextWorkday, &calendar), Ok(day(2026, 8, 3)));
    assert_eq!(payday_date(2026, 8, 1, PaydayAdjustment::None, &calendar), Ok(day(2026, 8, 1)));
}

#[test]
fn respects_holidays_makeup_days_and_overrides() {
    let mut calendar = WorkCalendar {
        holidays: Holidays::from([
            (day(2026, 10, 1), HolidayKind::Statutory),
            (day(2026, 10, 2), HolidayKind::Statutory),
            (day(2026, 10, 3), HolidayKind::MakeupWorkday),
        ]),
        ..Default::default()
    };
    calendar.overrides.insert(day(2026, 9, 30), false);
    assert_eq!(payday_date(2026, 10, 1, PaydayAdjustment::PreviousWorkday, &calendar), Ok(day(2026, 9, 29)));
    assert_eq!(payday_date(2026, 10, 1, PaydayAdjustment::NextWorkday, &calendar), Ok(day(2026, 10, 3)));
}

#[test]
fn no_workdays_fails_instead_of_guessing() {
    let calendar = no_workdays();
    assert!(payday_date(2026, 8, 1, PaydayAdjustment::PreviousWorkday, &calendar).is_err());
}

#[test]
fn dashboard_does_not_report_an_invented_payday_without_workdays() {
    let national = repository_national();
    let profile = UserProfile::new("fixture", yuan(20_000));
    let months = project_2026(&profile, &national, &YearInputOptions::default());
    let calendar = no_workdays();
    let mut input =
        DashboardInput::new(day(2026, 8, 1), 0, AmountBasis::Gross, &months, &calendar, &WorkSchedule::STANDARD, 1);
    input.payday_adjustment = PaydayAdjustment::PreviousWorkday;
    let dashboard = Dashboard::make(&input);
    assert!(!dashboard.payday_available);
    assert_eq!(dashboard.days_to_payday, -1);
    assert!(!dashboard.snapshot.amount_available);
    assert!(!dashboard.year_to_date_available);
}

#[test]
fn adjusted_rule_round_trips_and_old_profile_uses_original_date() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    assert_eq!(profile.payday_adjustment, None);
    profile.payday_adjustment = Some(PaydayAdjustment::NextWorkday);
    let decoded: UserProfile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    assert_eq!(decoded.payday_adjustment, Some(PaydayAdjustment::NextWorkday));
}

#[test]
fn dashboard_counts_bonus_on_adjusted_date_across_month() {
    let national = repository_national();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 8, "奖金", yuan(10_000), BonusMethod::Integrated)]);
    let baseline =
        project_2026(&profile, &national, &YearInputOptions { include_bonuses: false, ..Default::default() });
    let with_bonus = project_2026(&profile, &national, &YearInputOptions::default());
    let calendar = ignoring_holidays();
    let dashboard = |date| {
        let mut input =
            DashboardInput::new(date, 0, AmountBasis::Gross, &baseline, &calendar, &WorkSchedule::STANDARD, 1);
        input.bonus_months = Some(&with_bonus);
        input.payday_adjustment = PaydayAdjustment::PreviousWorkday;
        Dashboard::make(&input)
    };
    let before = dashboard(day(2026, 7, 30));
    let on_payday = dashboard(day(2026, 7, 31));
    assert_eq!(before.days_to_payday, 1);
    assert_eq!(on_payday.days_to_payday, 0);
    assert!(on_payday.year_to_date - before.year_to_date > Decimal::from(10_000));
    assert!(on_payday.snapshot.month_to_date - before.snapshot.month_to_date > Decimal::from(10_000));
}

#[test]
fn delayed_bonus_moves_to_next_month_without_being_counted_early() {
    let national = repository_national();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 5, "奖金", yuan(10_000), BonusMethod::Integrated)]);
    let baseline =
        project_2026(&profile, &national, &YearInputOptions { include_bonuses: false, ..Default::default() });
    let with_bonus = project_2026(&profile, &national, &YearInputOptions::default());
    let calendar = ignoring_holidays();
    let dashboard = |date, basis: AmountBasis, include_bonus: bool| {
        let mut input = DashboardInput::new(date, 0, basis, &baseline, &calendar, &WorkSchedule::STANDARD, 31);
        input.bonus_months = include_bonus.then_some(with_bonus.as_slice());
        input.payday_adjustment = PaydayAdjustment::NextWorkday;
        Dashboard::make(&input)
    };
    let may = day(2026, 5, 31);
    let june = day(2026, 6, 1);
    for basis in AmountBasis::ALL {
        let expected = with_bonus[4].as_ref().unwrap().amount(basis).decimal()
            - baseline[4].as_ref().unwrap().amount(basis).decimal();
        assert_eq!(dashboard(may, basis, true).year_to_date, dashboard(may, basis, false).year_to_date);
        assert_eq!(dashboard(may, basis, true).days_to_payday, 1);
        assert_eq!(dashboard(june, basis, true).year_to_date - dashboard(june, basis, false).year_to_date, expected);
        assert_eq!(
            dashboard(june, basis, true).snapshot.month_to_date
                - dashboard(june, basis, false).snapshot.month_to_date,
            expected
        );
    }
}

mod common;

use common::*;
use uuid::Uuid;
use xintiao_core::annual_net_trend::AnnualNetTrend;
use xintiao_core::bonus::{BonusEntry, BonusMethod};
use xintiao_core::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{self, MonthResult, YearInput};
use xintiao_core::Money;

fn input(profile: &UserProfile) -> YearInput {
    let downloads = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    let national = PolicyStore::new(data_dir(), downloads).national().expect("正式全国数据应能读取");
    profile
        .year_input(2026, &national, &fixture_city(), &YearInputOptions::default(), &HolidaysByYear::new())
        .unwrap()
}

fn project(input: &YearInput) -> Vec<Option<MonthResult>> {
    year_projection::project(input, &fixture_city(), &test_rules()).unwrap()
}

fn trend(input: &YearInput, months: &[Option<MonthResult>]) -> Vec<Option<AnnualNetTrend>> {
    AnnualNetTrend::calculate(input, months, &fixture_city(), &test_rules()).unwrap()
}

#[test]
fn tracks_twelve_months_and_uses_the_projected_net_and_bracket() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 3;
    let year_input = input(&profile);
    let months = project(&year_input);
    let trend = trend(&year_input, &months);
    assert_eq!(trend.len(), 12);
    assert_eq!(trend[0], None);
    assert_eq!(trend[1], None);
    assert_eq!(trend[2].map(|t| t.net_cash), Some(fen(1_527_909)));
    assert_eq!(trend[2].and_then(|t| t.bonus_increment), None);
    assert_eq!(trend[2].map(|t| t.bracket_jumped), months[2].as_ref().map(|m| m.bracket_jumped));
    assert_eq!(trend[11].map(|t| t.net_cash), months[11].as_ref().map(|m| m.net_cash));
}

#[test]
fn separates_bonus_by_removing_only_that_months_bonuses() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![
        BonusEntry::new(2026, 1, "奖金", yuan(36_000), BonusMethod::Separate),
        BonusEntry::new(2026, 3, "绩效", yuan(10_000), BonusMethod::Integrated),
        BonusEntry::new(2026, 3, "季度奖金", yuan(5_000), BonusMethod::Integrated),
    ]);
    let year_input = input(&profile);
    let months = project(&year_input);
    let trend = trend(&year_input, &months);
    assert_eq!(trend[0].and_then(|t| t.bonus_increment), Some(yuan(34_920)));
    assert_eq!(trend[0].and_then(|t| t.non_bonus_cash), Some(fen(1_527_909)));
    assert_eq!(trend[1].and_then(|t| t.bonus_increment), None);
    let mut without_march = year_input.clone();
    without_march.bonuses.retain(|b| b.entry.month != 3);
    let baseline = project(&without_march)[2].clone().expect("基准 3 月应有结果");
    let march = months[2].as_ref().expect("3 月应有结果");
    assert_eq!(trend[2].and_then(|t| t.bonus_increment), Some(march.net_cash - baseline.net_cash));
    assert_eq!(trend[2].and_then(|t| t.non_bonus_cash), Some(baseline.net_cash));
    assert_eq!(trend[2].map(|t| t.bracket_jumped), Some(march.bracket_jumped));
}

#[test]
fn negative_baseline_cannot_be_represented_as_a_stacked_bar() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 1, "奖金", yuan(36_000), BonusMethod::Separate)]);
    profile.payroll_adjustments =
        Some(vec![PayrollAdjustment::new("扣项", AdjustmentKind::AfterTaxDeduction, yuan(20_000), 1, 1)]);
    let year_input = input(&profile);
    let months = project(&year_input);
    let trend = trend(&year_input, &months);
    let january = trend[0].expect("1 月应有结果");
    assert!(january.net_cash > Money::ZERO);
    assert_eq!(january.bonus_increment, Some(yuan(34_920)));
    assert!(january.non_bonus_cash.unwrap() < Money::ZERO);
    assert!(!january.can_stack_bonus());
}

#[test]
fn prior_integrated_bonus_remains_in_the_comparison() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![
        BonusEntry::new(2026, 1, "奖金一", yuan(36_000), BonusMethod::Integrated),
        BonusEntry::new(2026, 3, "奖金二", yuan(15_000), BonusMethod::Integrated),
    ]);
    let year_input = input(&profile);
    let months = project(&year_input);
    let trend = trend(&year_input, &months);
    let mut without_march = year_input.clone();
    without_march.bonuses.retain(|b| b.entry.month != 3);
    let baseline = project(&without_march)[2].clone().expect("基准 3 月应有结果");
    let mut without_any = year_input.clone();
    without_any.bonuses = vec![];
    let unrelated_baseline = project(&without_any)[2].clone().expect("无奖金基准 3 月应有结果");
    assert_ne!(baseline.net_cash, unrelated_baseline.net_cash);
    assert_eq!(trend[2].and_then(|t| t.non_bonus_cash), Some(baseline.net_cash));
    assert_eq!(
        trend[2].and_then(|t| t.bonus_increment),
        Some(months[2].as_ref().unwrap().net_cash - baseline.net_cash)
    );
}

#[test]
fn rejects_missing_months_and_keeps_negative_net_amounts() {
    let city = fixture_city();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.payroll_adjustments =
        Some(vec![PayrollAdjustment::new("扣项", AdjustmentKind::AfterTaxDeduction, yuan(30_000), 1, 1)]);
    let year_input = input(&profile);
    let months = project(&year_input);
    let trend = trend(&year_input, &months);
    assert_eq!(trend[0].unwrap().net_cash, fen(-1_472_091));
    assert_eq!(trend[0].unwrap().bonus_increment, None);
    assert!(AnnualNetTrend::calculate(&year_input, &months[..months.len() - 1], &city, &test_rules()).is_err());
}

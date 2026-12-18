mod common;

use common::*;
use rust_decimal::Decimal;
use uuid::Uuid;
use xintiao_core::bonus::{BonusEntry, BonusMethod};
use xintiao_core::contributions::InsuranceSettings;
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use xintiao_core::payroll_flow::PayrollFlow;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{self, MonthChange, MonthResult, YearInput};
use xintiao_core::Money;

/// 仓库 data/ 下的正式全国数据（没有下载过的更新）。
fn store_national() -> NationalPolicy {
    let downloads = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloads).national().expect("正式全国数据应能读取")
}

fn plain_input() -> YearInput {
    YearInput::new(
        2026,
        vec![MonthChange::new(1, yuan(20_000))],
        vec![MonthChange::new(1, InsuranceSettings::new(yuan(20_000), yuan(20_000)))],
    )
}

fn project(adjustments: Vec<PayrollAdjustment>) -> MonthResult {
    let mut input = plain_input();
    input.adjustments = adjustments;
    year_projection::project(&input, &fixture_city(), &test_rules()).unwrap()[0].clone().expect("1 月应有结果")
}

fn profile_months(profile: &UserProfile) -> Vec<Option<MonthResult>> {
    let city = fixture_city();
    let input = profile
        .year_input(2026, &store_national(), &city, &YearInputOptions::default(), &HolidaysByYear::new())
        .unwrap();
    year_projection::project(&input, &city, &test_rules()).unwrap()
}

#[test]
fn ordinary_month_reconciles_and_uses_cost_as_the_hundred_yuan_base() {
    let flow = PayrollFlow::of_month(&project(vec![]));
    assert_eq!(flow.employer_cost, yuan(27_480));
    assert_eq!(flow.gross, yuan(20_000));
    assert_eq!(flow.employer_insurance, yuan(7_480));
    assert_eq!(flow.employee_insurance, yuan(4_403));
    assert_eq!(flow.tax, fen(31_791));
    assert_eq!(flow.other_net_deduction, Money::ZERO);
    assert_eq!(flow.net_cash, fen(1_527_909));
    assert_eq!(flow.amount_per_hundred(flow.net_cash), Some(dec("55.60")));
    assert!(flow.can_show_composition());
}

#[test]
fn positive_other_net_deduction_is_part_of_the_composition() {
    let adjustments = vec![
        PayrollAdjustment::new("税前扣除项", AdjustmentKind::DeductiblePayment, yuan(200), 1, 1),
        PayrollAdjustment::new("税后扣项", AdjustmentKind::AfterTaxDeduction, yuan(100), 1, 1),
        PayrollAdjustment::new("税后加项", AdjustmentKind::AfterTaxAddition, yuan(50), 1, 1),
    ];
    let flow = PayrollFlow::of_month(&project(adjustments));
    assert_eq!(flow.other_net_deduction, yuan(250));
    assert_eq!(
        flow.employer_cost,
        flow.net_cash + flow.employee_insurance + flow.tax + flow.employer_insurance + flow.other_net_deduction
    );
    assert!(flow.can_show_composition());
    assert_eq!(flow.amount_per_hundred(flow.other_net_deduction), Some(dec("0.91")));
}

#[test]
fn annual_flow_aggregates_employed_months_and_recorded_bonus() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 11;
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 12, "奖金", yuan(36_000), BonusMethod::Separate)]);
    profile.payroll_adjustments = Some(vec![
        PayrollAdjustment::new("税后加项", AdjustmentKind::AfterTaxAddition, yuan(500), 11, 11),
        PayrollAdjustment::new("税后扣项", AdjustmentKind::AfterTaxDeduction, yuan(250), 12, 12),
    ]);
    let months = profile_months(&profile);
    let flow = PayrollFlow::of_months(&months);
    assert_eq!(flow.gross, yuan(76_000));
    assert_eq!(flow.employer_insurance, yuan(14_960));
    assert_eq!(flow.employer_cost, yuan(90_960));
    assert_eq!(flow.employee_insurance, yuan(8_806));
    assert_eq!(flow.tax, fen(171_582));
    assert_eq!(flow.other_net_deduction, yuan(-250));
    assert_eq!(flow.net_cash, fen(6_572_818));
    assert!(!flow.can_show_composition());
    assert_eq!(
        flow.employer_cost,
        flow.net_cash + flow.employee_insurance + flow.tax + flow.employer_insurance + flow.other_net_deduction
    );
}

#[test]
fn annual_composition_uses_all_monthly_results() {
    let months = year_projection::project(&plain_input(), &fixture_city(), &test_rules()).unwrap();
    let flow = PayrollFlow::of_months(&months);
    assert_eq!(flow.employer_cost, yuan(329_760));
    assert_eq!(flow.gross, yuan(240_000));
    assert_eq!(flow.employer_insurance, yuan(89_760));
    assert_eq!(flow.employee_insurance, yuan(52_836));
    assert_eq!(flow.tax, fen(1_019_640));
    assert_eq!(flow.net_cash, fen(17_696_760));
    assert_eq!(flow.other_net_deduction, Money::ZERO);
    assert!(flow.can_show_composition());
    assert_eq!(flow.employer_cost, flow.net_cash + flow.employee_insurance + flow.tax + flow.employer_insurance);
}

#[test]
fn other_adjustments_and_separate_bonus_reconcile_without_double_counting() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 1, "奖金", yuan(36_000), BonusMethod::Separate)]);
    profile.payroll_adjustments = Some(vec![
        PayrollAdjustment::new("税前加项", AdjustmentKind::TaxableAddition, yuan(500), 1, 1),
        PayrollAdjustment::new("税前扣除项", AdjustmentKind::DeductiblePayment, yuan(200), 1, 1),
        PayrollAdjustment::new("税后扣项", AdjustmentKind::AfterTaxDeduction, yuan(100), 1, 1),
        PayrollAdjustment::new("税后加项", AdjustmentKind::AfterTaxAddition, yuan(600), 1, 1),
    ]);
    let months = profile_months(&profile);
    let month = months[0].as_ref().expect("1 月应有结果");
    let flow = PayrollFlow::of_month(month);
    assert_eq!(flow.gross, yuan(56_500));
    assert_eq!(flow.tax, month.tax.tax + yuan(1_080));
    assert_eq!(flow.other_net_deduction, yuan(-300));
    assert_eq!(
        flow.employer_cost,
        flow.net_cash + flow.employee_insurance + flow.tax + flow.employer_insurance + flow.other_net_deduction
    );
    assert!(flow.amount_per_hundred(flow.other_net_deduction).unwrap() < Decimal::ZERO);
    assert!(!flow.can_show_composition());
}

#[test]
fn negative_cash_and_nonpositive_cost_cannot_produce_misleading_ring() {
    let adjustment = PayrollAdjustment::new("扣项", AdjustmentKind::AfterTaxDeduction, yuan(30_000), 1, 1);
    let mut month = project(vec![adjustment]);
    let negative_cash = PayrollFlow::of_month(&month);
    assert!(negative_cash.net_cash < Money::ZERO);
    assert_eq!(negative_cash.other_net_deduction, yuan(30_000));
    assert!(!negative_cash.can_show_composition());
    assert_eq!(
        negative_cash.employer_cost,
        negative_cash.net_cash
            + negative_cash.employee_insurance
            + negative_cash.tax
            + negative_cash.employer_insurance
            + negative_cash.other_net_deduction
    );
    month.employer_cost = Money::ZERO;
    let zero_cost = PayrollFlow::of_month(&month);
    assert_eq!(zero_cost.amount_per_hundred(zero_cost.net_cash), None);
    assert!(!zero_cost.can_show_composition());
    month.employer_cost = yuan(-1);
    assert_eq!(PayrollFlow::of_month(&month).amount_per_hundred(month.net_cash), None);
}

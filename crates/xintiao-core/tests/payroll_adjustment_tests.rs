mod common;

use common::*;
use xintiao_core::contributions::InsuranceSettings;
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{MonthChange, MonthResult, YearInput, project};
use xintiao_core::{Money, ProjectionError};

/// 仓库 data/ 下的正式全国政策。
fn repository_national() -> NationalPolicy {
    PolicyStore::new(data_dir(), std::env::temp_dir().join(format!("xintiao-no-downloads-{}", uuid::Uuid::new_v4())))
        .national()
        .unwrap()
}

fn profile() -> UserProfile {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.payroll_adjustments = Some(vec![
        PayrollAdjustment::new("餐补", AdjustmentKind::TaxableAddition, yuan(1_000), 2, 3),
        PayrollAdjustment::new("税优险", AdjustmentKind::DeductiblePayment, yuan(200), 2, 3),
        PayrollAdjustment::new("报销补贴", AdjustmentKind::AfterTaxAddition, yuan(300), 2, 3),
        PayrollAdjustment::new("工会费", AdjustmentKind::AfterTaxDeduction, yuan(100), 2, 3),
    ]);
    profile
}

fn project_profile(profile: &UserProfile, year: i32) -> Vec<Option<MonthResult>> {
    let city = fixture_city();
    let input = profile
        .year_input(year, &repository_national(), &city, &YearInputOptions::default(), &HolidaysByYear::new())
        .unwrap();
    project(&input, &city, &test_rules()).unwrap()
}

#[test]
fn adjustments_apply_only_during_their_months_and_do_not_change_bases() {
    let months = project_profile(&profile(), 2026);
    let month = |index: usize| months[index].as_ref();
    assert_eq!(month(0).map(|m| m.gross), Some(yuan(20_000)));
    assert_eq!(month(0).map(|m| m.adjustments.is_empty()), Some(true));
    assert_eq!(month(1).map(|m| m.base_salary), Some(yuan(20_000)));
    assert_eq!(month(1).map(|m| m.gross), Some(yuan(21_000)));
    assert_eq!(month(1).map(|m| m.adjustments.len()), Some(4));
    assert_eq!(
        month(1).and_then(|m| m.contributions.iter().find(|l| l.item_id == "pension")).map(|l| l.base),
        Some(yuan(20_000))
    );
    assert_eq!(month(1).map(|m| m.tax.cumulative_income), Some(yuan(41_000)));
    assert_eq!(month(1).map(|m| m.tax.cumulative_other_deductions), Some(yuan(200)));
    assert_eq!(month(1).map(|m| m.tax.tax), Some(fen(34_191)));
    assert_eq!(month(1).map(|m| m.net_cash), Some(fen(1_625_509)));
    assert_eq!(month(2).map(|m| m.gross), Some(yuan(21_000)));
    assert_eq!(month(3).map(|m| m.gross), Some(yuan(20_000)));
    assert_eq!(month(3).map(|m| m.adjustments.is_empty()), Some(true));
}

#[test]
fn adjustments_survive_profile_round_trip() {
    let original = profile();
    let decoded: UserProfile = serde_json::from_slice(&serde_json::to_vec(&original).unwrap()).unwrap();
    assert_eq!(decoded, original);
    let months = project_profile(&decoded, 2027);
    assert_eq!(months[0].as_ref().map(|m| m.gross), Some(yuan(20_000)));
    assert_eq!(months[1].as_ref().map(|m| m.gross), Some(yuan(21_000)));
}

#[test]
fn invalid_adjustments_are_rejected() {
    let city = fixture_city();
    let insurance = InsuranceSettings::new(yuan(20_000), yuan(20_000));
    for adjustment in [
        PayrollAdjustment::new("", AdjustmentKind::TaxableAddition, yuan(100), 1, 12),
        PayrollAdjustment::new("餐补", AdjustmentKind::TaxableAddition, Money::ZERO, 1, 12),
        PayrollAdjustment::new("餐补", AdjustmentKind::TaxableAddition, yuan(100), 7, 6),
    ] {
        let mut input = YearInput::new(
            2026,
            vec![MonthChange::new(1, yuan(20_000))],
            vec![MonthChange::new(1, insurance.clone())],
        );
        input.adjustments = vec![adjustment];
        let result: Result<_, ProjectionError> = project(&input, &city, &test_rules());
        assert!(result.is_err());
    }
}

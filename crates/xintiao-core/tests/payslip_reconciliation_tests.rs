mod common;

use common::*;
use xintiao_core::bonus::{BonusEntry, BonusMethod};
use xintiao_core::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use xintiao_core::payroll_flow::PayslipReconciliation;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{MonthResult, project};
use xintiao_core::{Money, ProjectionError};

/// 用测试市、正式全国政策数据和测试税率规则推演 2026 年 1 月。
fn january(profile: &UserProfile) -> MonthResult {
    let city = fixture_city();
    let national = PolicyStore::new(
        data_dir(),
        std::env::temp_dir().join(format!("xintiao-no-downloads-{}", uuid::Uuid::new_v4())),
    )
    .national()
    .unwrap();
    let input =
        profile.year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    project(&input, &city, &test_rules()).unwrap().swap_remove(0).expect("1 月应有结果")
}

#[test]
fn compares_actual_with_the_selected_month_including_bonus_and_adjustments() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.payroll_adjustments = Some(vec![
        PayrollAdjustment::new("交通补贴", AdjustmentKind::TaxableAddition, yuan(1_000), 1, 1),
        PayrollAdjustment::new("餐费", AdjustmentKind::AfterTaxDeduction, yuan(100), 1, 1),
    ]);
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 1, "年终奖", yuan(36_000), BonusMethod::Separate)]);
    let january = january(&profile);
    let expected = fen(5_106_909);
    assert_eq!(january.net_cash, expected);
    let higher = PayslipReconciliation::compare(fen(5_107_010), &january).unwrap();
    assert_eq!(higher.estimated, expected);
    assert_eq!(higher.actual, fen(5_107_010));
    assert_eq!(higher.difference, fen(101));
    assert_eq!(PayslipReconciliation::compare(expected, &january).unwrap().difference, Money::ZERO);
    assert_eq!(PayslipReconciliation::compare(yuan(50_000), &january).unwrap().difference, fen(-106_909));
    assert_eq!(
        profile.bonus_entries.as_ref().and_then(|entries| entries.first()).map(|entry| entry.method),
        Some(BonusMethod::Separate)
    );
}

#[test]
fn accepts_negative_net_and_reports_overflow_instead_of_crashing() {
    let mut profile = UserProfile::new("fixture", yuan(1_000));
    profile.payroll_adjustments =
        Some(vec![PayrollAdjustment::new("扣款", AdjustmentKind::AfterTaxDeduction, yuan(5_000), 1, 1)]);
    let month = january(&profile);
    assert!(month.net_cash < Money::ZERO);
    let comparison = PayslipReconciliation::compare(yuan(-3_000), &month).unwrap();
    assert_eq!(comparison.difference, yuan(-3_000) - month.net_cash);
    let overflow: Result<PayslipReconciliation, ProjectionError> =
        PayslipReconciliation::compare(fen(i64::MAX), &month);
    assert!(overflow.is_err());
}

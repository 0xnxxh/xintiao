mod common;

use common::*;
use uuid::Uuid;
use xintiao_core::bonus::BonusComparison;
use xintiao_core::leave::{LeaveDuration, LeaveEntry, LeaveKind};
use xintiao_core::national_policy::{NationalPolicy, load_national};
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{self, MonthResult, YearInput};
use xintiao_core::Money;

/// 仓库 data/ 下的正式全国数据（没有下载过的更新）。
fn store_national() -> NationalPolicy {
    let downloads = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloads).national().expect("正式全国数据应能读取")
}

fn year_input(profile: &UserProfile, national: &NationalPolicy) -> YearInput {
    profile
        .year_input(2026, national, &fixture_city(), &YearInputOptions::default(), &HolidaysByYear::new())
        .unwrap()
}

#[test]
fn official_bonus_tax_uses_unrounded_monthly_thresholds() {
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    assert_eq!(policy.tax(yuan(36_000)), Ok(yuan(1_080)));
    assert_eq!(policy.tax(fen(3_600_001)), Ok(yuan(3_390)));
    assert_eq!(policy.tax(yuan(36_001)), Ok(fen(339_010)));
    assert_eq!(policy.tax(yuan(144_000)), Ok(yuan(14_190)));
    assert_eq!(policy.tax(fen(14_400_001)), Ok(yuan(27_390)));
}

#[test]
fn compares_full_year_withholding_and_cash_using_existing_payroll() {
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    let profile = UserProfile::new("fixture", yuan(20_000));
    let city = fixture_city();
    let input = year_input(&profile, &national);
    let comparison = BonusComparison::calculate(yuan(36_000), 7, &input, &city, &test_rules(), policy).unwrap();
    assert_eq!(comparison.integrated.annual_withholding, fen(1_571_280));
    assert_eq!(comparison.separate.annual_withholding, fen(1_127_640));
    assert_eq!(comparison.integrated.annual_net_cash, fen(20_745_120));
    assert_eq!(comparison.separate.annual_net_cash, fen(21_188_760));
    assert_eq!(comparison.separate_tax, yuan(1_080));
    assert!(input.adjustments.is_empty());
}

#[test]
fn identifies_nearest_safe_amount_in_tax_cliff() {
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    assert_eq!(policy.nearest_safe_amount(yuan(36_000)), Ok(None));
    assert_eq!(policy.nearest_safe_amount(yuan(36_001)), Ok(Some(yuan(36_000))));
    assert_eq!(policy.nearest_safe_amount(yuan(38_500)), Ok(Some(fen(3_856_667))));
    assert_eq!(policy.nearest_safe_amount(fen(3_856_667)), Ok(None));
    let brackets = policy.monthly_table.brackets();
    for bracket in &brackets[..brackets.len() - 1] {
        let boundary = Money::from_fen(bracket.up_to.expect("除最后一级外都有上限").fen * 12);
        let first_cent = Money::from_fen(boundary.fen + 1);
        assert!(policy.tax(first_cent).unwrap() > policy.tax(boundary).unwrap());
        assert_eq!(policy.nearest_safe_amount(first_cent), Ok(Some(boundary)));
    }
}

#[test]
fn rejects_invalid_amounts_months_and_policy_dates() {
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    let city = fixture_city();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 3;
    let input = year_input(&profile, &national);
    for (amount, month) in [(Money::ZERO, 3), (yuan(100_000_001), 3), (yuan(1), 2), (yuan(1), 13)] {
        assert!(BonusComparison::calculate(amount, month, &input, &city, &test_rules(), policy).is_err());
    }
    let mut future = input.clone();
    future.year = 2028;
    assert!(BonusComparison::calculate(yuan(1), 3, &future, &city, &test_rules(), policy).is_err());
    let mut invalid_start = input.clone();
    invalid_start.start_month = 13;
    assert!(BonusComparison::calculate(yuan(1), 3, &invalid_start, &city, &test_rules(), policy).is_err());
}

#[test]
fn bonus_policy_is_optional_for_older_data_and_validated_when_present() {
    let legacy = load_national(national_fixture_json().as_bytes()).unwrap();
    assert!(legacy.bonus_policy.is_none());
    let mut national = store_national();
    if let Some(policy) = national.bonus_policy.as_mut() {
        policy.source = "missing".into();
    }
    assert!(national.validate().iter().any(|i| i.contains("奖金政策来源")));
    let mut json = serde_json::to_value(store_national()).unwrap();
    json["bonusPolicy"]["monthlyTable"][0]["rate"] = "0".into();
    let rejected = serde_json::from_value::<xintiao_core::national_policy::NationalPolicy>(json).unwrap_err();
    assert!(rejected.to_string().contains("税率表"), "应因税率表不合规而被拒绝，实际：{rejected}");
    if let Some(policy) = national.bonus_policy.as_mut() {
        policy.effective_from = day(2024, 1, 15);
    }
    assert!(national.validate().iter().any(|i| i.contains("完整月份")));
}

#[test]
fn comparison_includes_existing_leave_and_overtime_without_changing_the_profile() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.leave_entries =
        Some(vec![LeaveEntry::new(day(2026, 1, 5), LeaveKind::Personal, LeaveDuration::FullDay, rate("0"))]);
    profile.overtime_entries = Some(vec![OvertimeEntry::new(day(2026, 1, 6), 120, OvertimeKind::Weekday)]);
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    let city = fixture_city();
    let input = year_input(&profile, &national);
    let baseline: Vec<MonthResult> =
        year_projection::project(&input, &city, &test_rules()).unwrap().into_iter().flatten().collect();
    assert_eq!(baseline[0].gross, yuan(16_900));
    let result = BonusComparison::calculate(yuan(36_000), 12, &input, &city, &test_rules(), policy).unwrap();
    let baseline_net: Money = baseline.iter().map(|m| m.net_cash).sum();
    assert_eq!(result.separate.annual_net_cash, baseline_net + yuan(34_920));
    assert_eq!(profile.leave_entries.as_ref().map(Vec::len), Some(1));
    assert_eq!(profile.overtime_entries.as_ref().map(Vec::len), Some(1));
}

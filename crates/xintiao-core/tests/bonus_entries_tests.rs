mod common;

use common::*;
use uuid::Uuid;
use xintiao_core::bonus::{BonusComparison, BonusEntry, BonusMethod};
use xintiao_core::leave::{LeaveDuration, LeaveEntry, LeaveKind};
use xintiao_core::national_policy::{NationalPolicy, load_national};
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind};
use xintiao_core::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use xintiao_core::payslip_text::payslip_text;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{self, MonthResult, YearInput};
use xintiao_core::{Money, ProjectionError};

/// 仓库 data/ 下的正式全国数据（没有下载过的更新）。
fn store_national() -> NationalPolicy {
    let downloads = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloads).national().expect("正式全国数据应能读取")
}

fn year_input(profile: &UserProfile, year: i32, national: &NationalPolicy) -> Result<YearInput, ProjectionError> {
    profile.year_input(year, national, &fixture_city(), &YearInputOptions::default(), &HolidaysByYear::new())
}

fn without_bonuses(profile: &UserProfile, national: &NationalPolicy) -> Result<YearInput, ProjectionError> {
    let options = YearInputOptions { include_bonuses: false, ..Default::default() };
    profile.year_input(2026, national, &fixture_city(), &options, &HolidaysByYear::new())
}

fn project(input: &YearInput) -> Vec<Option<MonthResult>> {
    year_projection::project(input, &fixture_city(), &test_rules()).unwrap()
}

fn bonus(year: i32, month: i32, name: &str, amount: Money, method: BonusMethod) -> BonusEntry {
    BonusEntry::new(year, month, name, amount, method)
}

#[test]
fn recorded_bonuses_affect_gross_withholding_and_cash_in_the_payment_month() {
    let national = store_national();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![
        bonus(2026, 1, "年终奖", yuan(36_000), BonusMethod::Separate),
        bonus(2026, 2, "绩效奖", yuan(10_000), BonusMethod::Integrated),
    ]);
    let restored: UserProfile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    assert_eq!(restored, profile);
    let months = project(&year_input(&restored, 2026, &national).unwrap());
    let baseline = project(&without_bonuses(&restored, &national).unwrap());
    let january = months[0].as_ref().expect("1 月应有结果");
    let february = months[1].as_ref().expect("2 月应有结果");
    let baseline_january = baseline[0].as_ref().expect("基准 1 月应有结果");
    assert_eq!(january.gross, yuan(56_000));
    assert_eq!(january.tax.cumulative_income, yuan(20_000));
    assert_eq!(january.separate_bonus_tax, yuan(1_080));
    assert_eq!(january.total_tax(), january.tax.tax + yuan(1_080));
    assert_eq!(january.net_cash, baseline_january.net_cash + yuan(34_920));
    assert_eq!(january.employee_insurance, baseline_january.employee_insurance);
    assert_eq!(february.gross, yuan(30_000));
    assert_eq!(february.tax.cumulative_income, yuan(50_000));
    assert_eq!(february.separate_bonus_tax, Money::ZERO);
    assert!(payslip_text(2026, january).contains("年终奖（单独计税）：36000.00 元"));
    assert!(payslip_text(2026, january).contains("奖金单独计税：1080.00 元"));
}

#[test]
fn multiple_bonuses_must_respect_year_method_and_employment_rules() {
    let national = store_national();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 3;
    let valid = bonus(2026, 3, "年终奖", yuan(36_000), BonusMethod::Separate);
    for invalid in [
        bonus(2026, 2, "绩效", yuan(1), BonusMethod::Integrated),
        bonus(2026, 3, " ", yuan(1), BonusMethod::Integrated),
        bonus(2026, 3, "绩效", Money::ZERO, BonusMethod::Integrated),
        bonus(2028, 1, "绩效", yuan(1), BonusMethod::Separate),
    ] {
        let year = invalid.year;
        profile.bonus_entries = Some(vec![invalid]);
        assert!(year_input(&profile, year, &national).is_err());
    }
    profile.bonus_entries = Some(vec![valid.clone(), bonus(2026, 5, "另一笔", yuan(1), BonusMethod::Separate)]);
    assert!(year_input(&profile, 2026, &national).is_err());
    profile.bonus_entries = Some(vec![valid.clone(), valid.clone()]);
    assert!(year_input(&profile, 2026, &national).is_err());
    profile.bonus_entries = Some(vec![valid.clone(), bonus(2027, 1, "下一年", yuan(1), BonusMethod::Separate)]);
    assert_eq!(year_input(&profile, 2027, &national).unwrap().bonuses.len(), 1);
    profile.bonus_entries = Some(vec![valid, bonus(2028, 1, "未来绩效", yuan(1), BonusMethod::Integrated)]);
    assert_eq!(year_input(&profile, 2028, &national).unwrap().bonuses.len(), 1);
    profile.bonus_entries = Some(vec![bonus(2025, 12, "入职前", yuan(1), BonusMethod::Integrated)]);
    assert!(year_input(&profile, 2026, &national).is_err());
}

#[test]
fn comparison_cannot_assume_a_second_separate_bonus() {
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    let city = fixture_city();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![bonus(2026, 1, "已单独计税", yuan(36_000), BonusMethod::Separate)]);
    let input = year_input(&profile, 2026, &national).unwrap();
    assert!(BonusComparison::calculate(yuan(10_000), 7, &input, &city, &test_rules(), policy).is_err());
}

#[test]
fn legacy_profiles_and_policies_support_integrated_bonuses() {
    let national = load_national(national_fixture_json().as_bytes()).unwrap();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    let legacy_data = serde_json::to_string(&profile).unwrap();
    assert!(!legacy_data.contains("bonusEntries"));
    let legacy: UserProfile = serde_json::from_str(&legacy_data).unwrap();
    assert!(legacy.bonus_entries.is_none());
    profile.bonus_entries = Some(vec![bonus(2026, 4, "绩效奖", yuan(10_000), BonusMethod::Integrated)]);
    let input = year_input(&profile, 2026, &national).unwrap();
    let months = project(&input);
    assert_eq!(months[3].as_ref().map(|m| m.gross), Some(yuan(30_000)));
    assert!(year_input(&profile, 2027, &national).unwrap().bonuses.is_empty());
    profile.bonus_entries.as_mut().unwrap()[0].method = BonusMethod::Separate;
    assert!(year_input(&profile, 2026, &national).is_err());
    assert!(without_bonuses(&profile, &national).unwrap().bonuses.is_empty());
}

#[test]
fn comparison_includes_recorded_integrated_bonus_once() {
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    let city = fixture_city();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.bonus_entries = Some(vec![bonus(2026, 4, "已保存", yuan(10_000), BonusMethod::Integrated)]);
    let input = year_input(&profile, 2026, &national).unwrap();
    let baseline: Vec<MonthResult> = project(&input).into_iter().flatten().collect();
    let comparison = BonusComparison::calculate(yuan(36_000), 7, &input, &city, &test_rules(), policy).unwrap();
    assert_eq!(
        comparison.separate.annual_net_cash,
        baseline.iter().map(|m| m.net_cash).sum::<Money>() + yuan(34_920)
    );
    let mut expected = input.clone();
    expected.adjustments.push(PayrollAdjustment::new("额外奖金", AdjustmentKind::TaxableAddition, yuan(36_000), 7, 7));
    let integrated: Vec<MonthResult> = project(&expected).into_iter().flatten().collect();
    assert_eq!(comparison.integrated.annual_net_cash, integrated.iter().map(|m| m.net_cash).sum::<Money>());
    assert_eq!(comparison.integrated.annual_withholding, integrated.iter().map(MonthResult::total_tax).sum::<Money>());
}

#[test]
fn bonus_coexists_with_overtime_and_leave() {
    let national = store_national();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.leave_entries =
        Some(vec![LeaveEntry::new(day(2026, 1, 5), LeaveKind::Personal, LeaveDuration::FullDay, rate("0"))]);
    profile.overtime_entries = Some(vec![OvertimeEntry::new(day(2026, 1, 6), 120, OvertimeKind::Weekday)]);
    let baseline = project(&year_input(&profile, 2026, &national).unwrap());
    profile.bonus_entries = Some(vec![bonus(2026, 1, "奖金", yuan(36_000), BonusMethod::Separate)]);
    let months = project(&year_input(&profile, 2026, &national).unwrap());
    let january = months[0].as_ref().expect("1 月应有结果");
    let baseline_january = baseline[0].as_ref().expect("基准 1 月应有结果");
    assert_eq!(january.gross, baseline_january.gross + yuan(36_000));
    assert_eq!(january.tax.tax, baseline_january.tax.tax);
    assert_eq!(january.net_cash, baseline_january.net_cash + yuan(34_920));
    assert_eq!(
        months[1].as_ref().map(|m| m.tax.cumulative_income),
        baseline[1].as_ref().map(|m| m.tax.cumulative_income)
    );
}

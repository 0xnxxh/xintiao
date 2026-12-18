mod common;

use common::*;
use xintiao_core::contributions::InsuranceSettings;
use xintiao_core::year_projection::{AnnuitySettings, MonthChange, MonthResult, MonthlyDeduction, YearInput, project};
use xintiao_core::{CivilDate, Money, ProjectionError};

fn settings(base: i64) -> InsuranceSettings {
    InsuranceSettings::new(yuan(base), yuan(base))
}

fn all_months(input: &YearInput) -> Vec<MonthResult> {
    project(input, &fixture_city(), &test_rules()).unwrap().into_iter().map(Option::unwrap).collect()
}

/// 测试市、月薪 20,000：养老 1,600 + 医疗 403 + 公积金 2,400 = 4,403；每月应纳税所得额 10,597。
#[test]
fn full_year_with_bracket_jump() {
    let input =
        YearInput::new(2026, vec![MonthChange::new(1, yuan(20_000))], vec![MonthChange::new(1, settings(20_000))]);
    let r = all_months(&input);
    assert_eq!(r.len(), 12);
    assert_eq!(r[0].employee_insurance, yuan(4_403));
    assert_eq!(r[0].tax.tax, fen(31_791)); // 10,597 × 3%
    assert_eq!(r[0].net_cash, fen(2_000_000 - 440_300 - 31_791));
    assert_eq!(r[0].housing_fund_deposit, yuan(4_800));
    assert_eq!(r[0].net_with_housing_fund, r[0].net_cash + yuan(4_800));
    assert_eq!(r[0].employer_cost, yuan(20_000 + 3_200 + 1_800 + 80 + 2_400));
    // 第 4 个月累计 42,388 > 36,000，税率 3% → 10%
    assert_eq!(r.iter().filter(|m| m.bracket_jumped).map(|m| m.month).collect::<Vec<_>>(), vec![4]);
    assert_eq!(r[3].tax.tax, fen(4_238_800 / 10 - 252_000 - 3 * 31_791));
    // 全年个税 = 年度税率表直接算 127,164 × 10% − 2,520
    assert_eq!(r.iter().map(|m| m.tax.tax).sum::<Money>(), fen(1_271_640 - 252_000));
}

#[test]
fn mid_year_join_raise_and_base_adjustment() {
    let mut input = YearInput::new(
        2026,
        vec![MonthChange::new(3, yuan(20_000)), MonthChange::new(9, yuan(50_000))],
        vec![MonthChange::new(3, settings(20_000)), MonthChange::new(9, settings(50_000))],
    );
    input.start_month = 3;
    let r = project(&input, &fixture_city(), &test_rules()).unwrap();
    assert!(r[0].is_none() && r[1].is_none());
    assert_eq!(r[2].as_ref().unwrap().tax.cumulative_taxable, yuan(10_597)); // 从入职月开始累计
    assert_eq!(r[7].as_ref().unwrap().gross, yuan(20_000));
    assert_eq!(r[8].as_ref().unwrap().gross, yuan(50_000));
    // 9 月已是 2026-07 版本：养老基数上限 35,000
    let pension = r[8].as_ref().unwrap().contributions.iter().find(|l| l.item_id == "pension").unwrap();
    assert_eq!(pension.base, yuan(35_000));
    assert_eq!(pension.effective_from, CivilDate::new(2026, 7, 1));
}

/// 公积金基数 36,000 × 12% = 4,320，免税上限 = 基数上限 36,000 × 12% = 4,320，恰好不超；
/// 开启补充公积金 5% 后个人合计 6,120，超出的 1,800 计税。
#[test]
fn housing_fund_exempt_cap() {
    let mut s = settings(50_000);
    let base =
        YearInput::new(2026, vec![MonthChange::new(1, yuan(50_000))], vec![MonthChange::new(1, s.clone())]);
    let a = all_months(&base).swap_remove(0);
    assert_eq!(a.housing_fund_taxable, Money::ZERO);
    assert_eq!(a.housing_fund_exempt_cap, yuan(4_320));
    s.enabled_optional.insert("housing-sup".into());
    let mut with_sup = base.clone();
    with_sup.insurance = vec![MonthChange::new(1, s)];
    let b = all_months(&with_sup).swap_remove(0);
    assert_eq!(b.housing_fund_taxable, yuan(1_800));
    assert_eq!(b.housing_fund_employer_taxable, yuan(1_800));
    assert_eq!(b.tax.cumulative_taxable, a.tax.cumulative_taxable + yuan(1_800));
    assert_eq!(b.housing_fund_deposit, yuan((4_320 + 1_800) * 2));
}

#[test]
fn employer_housing_contributions_above_tax_free_limit_are_taxable_income() {
    let mut settings = settings(20_000);
    settings.overrides.insert("housing".into(), xintiao_core::contributions::ItemOverride {
        employee_rate: Some(rate("0.15")), employer_rate: Some(rate("0.15")), ..Default::default()
    });
    let input = YearInput::new(2026, vec![MonthChange::new(1, yuan(20_000))], vec![MonthChange::new(1, settings)]);
    let january = all_months(&input).remove(0);
    assert_eq!(january.housing_fund_taxable, yuan(600));
    assert_eq!(january.housing_fund_employer_taxable, yuan(600));
    assert_eq!(january.tax.cumulative_taxable, yuan(11_197));
    assert_eq!(january.tax.tax, fen(33_591));
    assert_eq!(january.net_cash, fen(1_466_109));
}

#[test]
fn special_deductions_and_annuity() {
    let mut input =
        YearInput::new(2026, vec![MonthChange::new(1, yuan(20_000))], vec![MonthChange::new(1, settings(20_000))]);
    input.special_additional =
        vec![MonthlyDeduction { name: "住房租金".into(), amount: yuan(1_500), from_month: 2, to_month: 3 }];
    input.annuity = Some(AnnuitySettings { employee_rate: rate("0.05"), employer_rate: rate("0.08") });
    let r = all_months(&input);
    assert_eq!(
        r.iter().map(|m| m.special_additional).take(4).collect::<Vec<_>>(),
        vec![Money::ZERO, yuan(1_500), yuan(1_500), Money::ZERO]
    );
    assert_eq!(r[0].annuity_employee, yuan(1_000));
    assert_eq!(r[0].annuity_exempt, yuan(800)); // 只有 4% 免税
    assert_eq!(r[0].tax.cumulative_taxable, yuan(10_597 - 800));
    assert_eq!(r[0].employee_insurance, yuan(5_403));
    assert_eq!(r[0].employer_cost, yuan(27_480 + 1_600));
}

#[test]
fn missing_salary_is_an_error() {
    let input =
        YearInput::new(2026, vec![MonthChange::new(3, yuan(20_000))], vec![MonthChange::new(1, settings(20_000))]);
    assert_eq!(
        project(&input, &fixture_city(), &test_rules()).err(),
        Some(ProjectionError::InvalidInput("1 月没有月薪".into()))
    );
}

mod common;

use common::*;
use xintiao_core::contributions::InsuranceSettings;
use xintiao_core::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use xintiao_core::payslip_text::payslip_text;
use xintiao_core::year_projection::{AnnuitySettings, MonthChange, MonthResult, YearInput, project};

fn base_input() -> YearInput {
    YearInput::new(
        2026,
        vec![MonthChange::new(1, yuan(20_000))],
        vec![MonthChange::new(1, InsuranceSettings::new(yuan(20_000), yuan(20_000)))],
    )
}

fn january(input: &YearInput) -> MonthResult {
    project(input, &fixture_city(), &test_rules()).unwrap().swap_remove(0).expect("1 月应有结果")
}

#[test]
fn includes_monthly_results_and_adjustments() {
    let mut input = base_input();
    input.adjustments = vec![
        PayrollAdjustment::new("交通补贴", AdjustmentKind::TaxableAddition, yuan(1_000), 1, 1),
        PayrollAdjustment::new("餐费", AdjustmentKind::AfterTaxDeduction, yuan(100), 1, 1),
    ];
    let month = january(&input);
    let text = payslip_text(2026, &month);

    assert!(text.contains("2026 年 1 月工资明细（估算）"));
    assert!(text.contains("月薪：20000.00 元"));
    assert!(text.contains("交通补贴（税前加项）：1000.00 元"));
    assert!(text.contains("餐费（税后扣项）：100.00 元"));
    assert!(text.contains("税前收入：21000.00 元"));
    assert!(text.contains("个人五险一金：4403.00 元"));
    assert!(text.contains("本月个税：347.91 元"));
    assert!(text.contains("到手现金：16149.09 元"));
    assert!(text.contains("公司缴纳"));
    assert!(text.contains("公积金账户入账：4800.00 元"));
    assert!(text.contains("估算结果，以工资条和个人所得税 App 为准"));
}

#[test]
fn includes_annuity_in_both_contribution_sections() {
    let mut input = base_input();
    input.annuity = Some(AnnuitySettings { employee_rate: rate("0.05"), employer_rate: rate("0.08") });
    let month = january(&input);
    let text = payslip_text(2026, &month);

    assert!(text.contains("企业年金（个人）：1000.00 元"));
    assert!(text.contains("企业年金（公司）：1600.00 元"));
}

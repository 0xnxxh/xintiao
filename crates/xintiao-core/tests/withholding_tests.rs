mod common;

use common::*;
use xintiao_core::Money;
use xintiao_core::cumulative_withholding::{CumulativeWithholding, MonthTaxInput};

// MoneyTests

#[test]
fn parses_decimal_strings() {
    assert_eq!(Money::parse("35283"), Some(fen(3_528_300)));
    assert_eq!(Money::parse("3390.10"), Some(fen(339_010)));
    assert_eq!(Money::parse("0.5"), Some(fen(50)));
    assert_eq!(Money::parse("-12.34"), Some(fen(-1234)));
    assert_eq!(Money::parse("1.234"), None);
    assert_eq!(Money::parse("abc"), None);
    assert_eq!(Money::parse("1e3"), None);
}

#[test]
fn multiplies_by_rate_rounding_half_up() {
    // 0.005 × 1 分的边界：12,345.67 × 0.5% = 61.72835 → 61.73
    assert_eq!(fen(1_234_567).times(dec("0.005")), fen(6173));
    // 恰好半分向上
    assert_eq!(fen(50).times(dec("0.01")), fen(1));
    assert_eq!(fen(49).times(dec("0.01")), fen(0));
}

// WithholdingTests

fn withholding() -> CumulativeWithholding {
    CumulativeWithholding::new(annual_table(), yuan(5_000))
}

fn income_only(income: Money) -> MonthTaxInput {
    MonthTaxInput {
        income,
        exempt_insurance: Money::ZERO,
        special_additional: Money::ZERO,
        other_deductions: Money::ZERO,
    }
}

/// 规格 3.3 算例：月薪 30,000，个人五险一金 5,000，专项附加扣除 1,500。
#[test]
fn spec_example_bracket_jump() {
    let mut w = withholding();
    let month = MonthTaxInput {
        income: yuan(30_000),
        exempt_insurance: yuan(5_000),
        special_additional: yuan(1_500),
        other_deductions: Money::ZERO,
    };
    let (r1, r2, r3) = (w.add(month), w.add(month), w.add(month));
    assert_eq!(r1.cumulative_taxable, yuan(18_500));
    assert_eq!(r1.tax, yuan(555));
    assert_eq!(r2.cumulative_taxable, yuan(37_000));
    assert_eq!(r2.cumulative_tax_due, yuan(1_180));
    assert_eq!(r2.tax, yuan(625));
    assert_eq!(r3.cumulative_taxable, yuan(55_500));
    assert_eq!(r3.cumulative_tax_due, yuan(3_030));
    assert_eq!(r3.tax, yuan(1_850));
    assert_eq!(r1.rate, rate("0.03"));
    assert_eq!(r2.rate, rate("0.10"));
    assert_eq!(r2.previous_rate, Some(rate("0.03")));
}

/// 结果里带着公式代入的各项累计值，界面点开数字时原样展示（规格 5.7）。
#[test]
fn result_carries_cumulative_terms_of_the_formula() {
    let mut w = withholding();
    let month = MonthTaxInput {
        income: yuan(30_000),
        exempt_insurance: yuan(5_000),
        special_additional: yuan(1_500),
        other_deductions: yuan(200),
    };
    w.add(month);
    w.add(month);
    let r = w.add(month);
    assert_eq!(r.months, 3);
    assert_eq!(r.cumulative_income, yuan(90_000));
    assert_eq!(r.cumulative_standard_deduction, yuan(15_000));
    assert_eq!(r.cumulative_exempt_insurance, yuan(15_000));
    assert_eq!(r.cumulative_special_additional, yuan(4_500));
    assert_eq!(r.cumulative_other_deductions, yuan(600));
    assert_eq!(
        r.cumulative_income
            - r.cumulative_standard_deduction
            - r.cumulative_exempt_insurance
            - r.cumulative_special_additional
            - r.cumulative_other_deductions,
        r.cumulative_taxable
    );
    assert_eq!(r.previously_withheld() + r.tax, r.cumulative_withheld);
}

#[test]
fn boundary_belongs_to_lower_bracket() {
    let table = annual_table();
    assert_eq!(table.tax(yuan(36_000)), yuan(1_080));
    assert_eq!(table.tax(fen(3_600_001)), fen(108_000)); // 36,000.01×10%−2,520=1,080.001
    assert_eq!(table.tax(yuan(1_000_000)), yuan(268_080));
    assert_eq!(table.tax(yuan(-100)), Money::ZERO);
}

/// 应预扣税额为负时本月按 0 扣，不退税；已扣累计不回退。
#[test]
fn negative_month_withholds_zero_and_never_refunds() {
    let mut w = withholding();
    let r1 = w.add(income_only(yuan(30_000)));
    assert_eq!(r1.tax, yuan(750));
    // 第二个月没有收入：累计应纳税所得额降到 20,000，累计应扣 600 < 已扣 750
    let r2 = w.add(income_only(Money::ZERO));
    assert_eq!(r2.tax, Money::ZERO);
    assert_eq!(r2.cumulative_withheld, yuan(750));
    // 第三个月 5,000：累计 20,000，仍不补不退
    let r3 = w.add(income_only(yuan(5_000)));
    assert_eq!(r3.tax, Money::ZERO);
    // 第四个月 15,000：累计 30,000 → 应扣 900，本月补 150
    let r4 = w.add(income_only(yuan(15_000)));
    assert_eq!(r4.tax, yuan(150));
}

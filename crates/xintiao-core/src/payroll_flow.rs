use serde::Serialize;
use rust_decimal::{Decimal, RoundingStrategy};

use crate::city_policy::InsuranceKind;
use crate::error::{ProjectionError, Result};
use crate::money::Money;
use crate::payroll_adjustment::AdjustmentKind;
use crate::year_projection::MonthResult;

fn percent(part: Money, whole: Money) -> Decimal {
    (Decimal::from(part.fen) * Decimal::ONE_HUNDRED / Decimal::from(whole.fen))
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// 工资去向：公司成本拆成到手、个人缴纳、个税、公司缴纳和其他净扣除。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayrollFlow {
    pub employer_cost: Money,
    pub gross: Money,
    pub employer_insurance: Money,
    pub employee_insurance: Money,
    pub tax: Money,
    pub other_net_deduction: Money,
    pub net_cash: Money,
}

impl PayrollFlow {
    pub fn of_month(month: &MonthResult) -> PayrollFlow {
        PayrollFlow::of(std::iter::once(month))
    }

    pub fn of_months(months: &[Option<MonthResult>]) -> PayrollFlow {
        PayrollFlow::of(months.iter().flatten())
    }

    fn of<'a>(months: impl Iterator<Item = &'a MonthResult>) -> PayrollFlow {
        let results: Vec<&MonthResult> = months.collect();
        let total = |f: &dyn Fn(&MonthResult) -> Money| -> Money { results.iter().map(|m| f(m)).sum() };
        let adjustments = results.iter().flat_map(|m| &m.adjustments).fold(Money::ZERO, |total, item| match item.kind {
            AdjustmentKind::TaxableAddition => total,
            AdjustmentKind::DeductiblePayment | AdjustmentKind::AfterTaxDeduction => total + item.amount,
            AdjustmentKind::AfterTaxAddition => total - item.amount,
        });
        // 不计税补贴是税后加项；ESPP 缴款扣除、未用完的部分退回
        let exempt_allowances: Money =
            results.iter().flat_map(|m| &m.allowances).filter(|a| !a.allowance.taxable).map(|a| a.amount).sum();
        let espp: Money = results
            .iter()
            .flat_map(|m| &m.espp)
            .map(|e| e.contribution - e.estimate().map_or(Money::ZERO, |estimate| estimate.refund))
            .sum();
        PayrollFlow {
            employer_cost: total(&|m| m.employer_cost),
            gross: total(&|m| m.gross),
            employer_insurance: total(&|m| m.employer_insurance),
            employee_insurance: total(&|m| m.employee_insurance),
            tax: total(&MonthResult::total_tax),
            other_net_deduction: adjustments - exempt_allowances + espp,
            net_cash: total(&|m| m.net_cash),
        }
    }

    pub fn can_show_composition(&self) -> bool {
        self.employer_cost > Money::ZERO
            && [self.net_cash, self.employee_insurance, self.tax, self.employer_insurance, self.other_net_deduction]
                .iter()
                .all(|m| *m >= Money::ZERO)
    }

    /// 公司每花 100 元里这一项占多少，保留两位小数。
    pub fn amount_per_hundred(&self, amount: Money) -> Option<Decimal> {
        (self.employer_cost > Money::ZERO).then(|| percent(amount, self.employer_cost))
    }
}

/// 年度账单：当年在本单位的汇总数字。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualBill {
    pub employment_months: usize,
    pub gross: Money,
    pub tax: Money,
    pub net_cash: Money,
    pub housing_fund_deposit: Money,
    pub pension_employee: Money,
    pub tax_rate_percent: Option<Decimal>,
}

impl AnnualBill {
    pub fn new(months: &[Option<MonthResult>]) -> AnnualBill {
        let results: Vec<&MonthResult> = months.iter().flatten().collect();
        let gross: Money = results.iter().map(|m| m.gross).sum();
        let tax: Money = results.iter().map(|m| m.total_tax()).sum();
        AnnualBill {
            employment_months: results.len(),
            gross,
            tax,
            net_cash: results.iter().map(|m| m.net_cash).sum(),
            housing_fund_deposit: results.iter().map(|m| m.housing_fund_deposit).sum(),
            pension_employee: results
                .iter()
                .flat_map(|m| &m.contributions)
                .filter(|c| c.kind == InsuranceKind::Pension)
                .map(|c| c.employee)
                .sum(),
            tax_rate_percent: (gross > Money::ZERO).then(|| percent(tax, gross)),
        }
    }
}

/// 工资条核对：实发金额与预计到手的差额。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayslipReconciliation {
    pub estimated: Money,
    pub actual: Money,
    pub difference: Money,
}

impl PayslipReconciliation {
    pub fn compare(actual: Money, month: &MonthResult) -> Result<PayslipReconciliation> {
        let difference = actual
            .fen
            .checked_sub(month.net_cash.fen)
            .ok_or_else(|| ProjectionError::invalid("实发金额与预计到手的差额超出可计算范围"))?;
        Ok(PayslipReconciliation { estimated: month.net_cash, actual, difference: Money::from_fen(difference) })
    }
}

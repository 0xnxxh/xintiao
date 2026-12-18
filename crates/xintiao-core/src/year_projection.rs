use serde::Serialize;
use std::collections::HashSet;

use crate::allowance::AllowanceResult;
use crate::bonus::{BonusMethod, BonusResult};
use crate::city_policy::{CityPolicy, InsuranceKind};
use crate::civil_date::CivilDate;
use crate::contributions::{ContributionLine, InsuranceSettings};
use crate::cumulative_withholding::{CumulativeWithholding, MonthTaxInput, MonthTaxResult};
use crate::equity_grant::EquityVest;
use crate::error::{ProjectionError, Result};
use crate::espp::{EsppMonth, TaxMethod};
use crate::leave::LeaveResult;
use crate::money::Money;
use crate::national_policy::TaxRules;
use crate::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use crate::rate::Rate;

/// 从某月起生效的值。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MonthChange<V> {
    pub from_month: i32,
    pub value: V,
}

impl<V> MonthChange<V> {
    pub fn new(from_month: i32, value: V) -> MonthChange<V> {
        MonthChange { from_month, value }
    }
}

/// 每月固定金额的扣除项（专项附加扣除等），带生效起止月份（含）。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyDeduction {
    pub name: String,
    pub amount: Money,
    pub from_month: i32,
    pub to_month: i32,
}

impl MonthlyDeduction {
    /// 全年（1 至 12 月）生效。
    pub fn new(name: impl Into<String>, amount: Money) -> MonthlyDeduction {
        MonthlyDeduction { name: name.into(), amount, from_month: 1, to_month: 12 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnnuitySettings {
    pub employee_rate: Rate,
    pub employer_rate: Rate,
}

#[derive(Debug, Clone)]
pub struct YearInput {
    pub year: i32,
    /// 当年在本单位开始任职的月份；年中入职从该月开始累计
    pub start_month: i32,
    /// 月薪及年内调薪。必须有 from_month <= start_month 的一条
    pub salary: Vec<MonthChange<Money>>,
    /// 五险一金设置及年内变化（如调整月改基数）
    pub insurance: Vec<MonthChange<InsuranceSettings>>,
    pub special_additional: Vec<MonthlyDeduction>,
    pub adjustments: Vec<PayrollAdjustment>,
    pub leave: Vec<LeaveResult>,
    pub bonuses: Vec<BonusResult>,
    pub allowances: Vec<AllowanceResult>,
    pub espp: Vec<EsppMonth>,
    pub equity_vests: Vec<EquityVest>,
    pub annuity: Option<AnnuitySettings>,
}

impl YearInput {
    /// 从 1 月起任职、没有其他加减项的全年输入；其余字段按需直接赋值。
    pub fn new(year: i32, salary: Vec<MonthChange<Money>>, insurance: Vec<MonthChange<InsuranceSettings>>) -> Self {
        YearInput {
            year,
            start_month: 1,
            salary,
            insurance,
            special_additional: Vec::new(),
            adjustments: Vec::new(),
            leave: Vec::new(),
            bonuses: Vec::new(),
            allowances: Vec::new(),
            espp: Vec::new(),
            equity_vests: Vec::new(),
            annuity: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthResult {
    pub month: i32,
    /// 税前收入
    pub gross: Money,
    pub base_salary: Money,
    pub adjustments: Vec<PayrollAdjustment>,
    pub leave: Vec<LeaveResult>,
    pub bonuses: Vec<BonusResult>,
    pub separate_bonus_tax: Money,
    pub allowances: Vec<AllowanceResult>,
    pub espp: Vec<EsppMonth>,
    pub equity_vests: Vec<EquityVest>,
    pub vest_integrated_income: Money,
    pub vest_separate_income: Money,
    /// ESPP 折扣收益：非现金，不计入税前收入和到手现金，只计入应纳税所得
    pub espp_integrated_gain: Money,
    pub espp_separate_gain: Money,
    /// 当年至本月按股权激励单独计税的累计收入
    pub cumulative_equity_income: Money,
    /// 本月股权激励单独计税税额
    pub equity_tax: Money,
    pub leave_holiday_estimate_affects_tax: bool,
    pub contributions: Vec<ContributionLine>,
    /// 企业年金个人、单位缴费
    pub annuity_employee: Money,
    pub annuity_employer: Money,
    /// 个人五险一金（含补充公积金、企业年金）
    pub employee_insurance: Money,
    /// 公司缴纳的五险一金（含企业年金）
    pub employer_insurance: Money,
    /// 专项扣除：个人五险一金中免税的部分（不含年金）
    pub exempt_insurance: Money,
    /// 公积金个人缴存的免税上限：min(缴存基数, 上年度月均工资 3 倍) × 12%
    pub housing_fund_exempt_cap: Money,
    /// 公积金个人缴存超出免税上限、需计税的部分
    pub housing_fund_taxable: Money,
    pub housing_fund_employer_taxable: Money,
    pub annuity_exempt: Money,
    pub special_additional: Money,
    pub tax: MonthTaxResult,
    /// 到手现金
    pub net_cash: Money,
    /// 公积金账户当月入账（个人 + 公司，含补充公积金）
    pub housing_fund_deposit: Money,
    /// 到手含公积金
    pub net_with_housing_fund: Money,
    /// 公司成本
    pub employer_cost: Money,
    /// 本月预扣率高于上月（跳档）
    pub bracket_jumped: bool,
}

impl MonthResult {
    pub fn total_tax(&self) -> Money {
        self.tax.tax + self.separate_bonus_tax + self.equity_tax
    }
}

fn value_at<'a, V>(changes: &'a [MonthChange<V>], month: i32, what: &str) -> Result<&'a V> {
    // 同一个月有多条时取排在最前的一条
    let mut best: Option<&MonthChange<V>> = None;
    for c in changes.iter().filter(|c| c.from_month <= month) {
        if best.is_none_or(|b| c.from_month > b.from_month) {
            best = Some(c);
        }
    }
    best.map(|c| &c.value).ok_or_else(|| ProjectionError::invalid(format!("{month} 月没有{what}")))
}

/// 一次算出当年逐月结果。下标 0 = 1 月；入职前的月份为 None。
pub fn project(input: &YearInput, city: &CityPolicy, rules: &TaxRules) -> Result<Vec<Option<MonthResult>>> {
    if !(1..=12).contains(&input.start_month) {
        return Err(ProjectionError::invalid("入职月份必须在 1~12 之间"));
    }
    let mut adjustment_ids = HashSet::new();
    for item in &input.adjustments {
        let ok = !item.name.trim().is_empty()
            && item.amount > Money::ZERO
            && (1..=12).contains(&item.from_month)
            && (item.from_month..=12).contains(&item.to_month)
            && adjustment_ids.insert(item.id);
        if !ok {
            return Err(ProjectionError::invalid("其他加减项的名称、金额、月份或标识不正确"));
        }
    }

    let mut withholding = CumulativeWithholding::new(rules.annual_table.clone(), rules.standard_deduction_per_month);
    let mut leave_holiday_estimate_affects_tax = false;
    let mut cumulative_equity_income = Money::ZERO;
    let mut equity_tax_paid = Money::ZERO;
    let mut results = Vec::with_capacity(12);
    for month in 1..=12 {
        if month < input.start_month {
            results.push(None);
            continue;
        }
        let date = CivilDate::new(input.year, month, 1);
        let base_salary = *value_at(&input.salary, month, "月薪")?;
        let adjustments: Vec<PayrollAdjustment> = input
            .adjustments
            .iter()
            .filter(|a| (a.from_month..=a.to_month).contains(&month))
            .cloned()
            .collect();
        let total = |kind: AdjustmentKind| -> Money {
            adjustments.iter().filter(|a| a.kind == kind).map(|a| a.amount).sum()
        };
        let leave: Vec<LeaveResult> = input
            .leave
            .iter()
            .filter(|l| l.entry.date.month == month && l.entry.date.year == input.year)
            .cloned()
            .collect();
        let bonuses: Vec<BonusResult> = input
            .bonuses
            .iter()
            .filter(|b| b.entry.month == month && b.entry.year == input.year)
            .cloned()
            .collect();
        let bonus_gross: Money = bonuses.iter().map(|b| b.entry.amount).sum();
        let separate_gross: Money =
            bonuses.iter().filter(|b| b.entry.method == BonusMethod::Separate).map(|b| b.entry.amount).sum();
        let separate_bonus_tax: Money = bonuses.iter().map(|b| b.separate_tax).sum();
        let leave_deduction: Money = leave.iter().map(|l| l.deduction).sum();
        leave_holiday_estimate_affects_tax = leave_holiday_estimate_affects_tax
            || leave.iter().any(|l| l.holidays_missing && l.deduction > Money::ZERO);
        let allowances: Vec<AllowanceResult> =
            input.allowances.iter().filter(|a| a.month == month).cloned().collect();
        let taxable_allowance: Money = allowances.iter().filter(|a| a.allowance.taxable).map(|a| a.amount).sum();
        let exempt_allowance: Money = allowances.iter().filter(|a| !a.allowance.taxable).map(|a| a.amount).sum();
        let espp: Vec<EsppMonth> = input.espp.iter().filter(|e| e.month == month).cloned().collect();
        let espp_gain = |method: TaxMethod| -> Money {
            espp.iter()
                .filter(|e| e.plan.tax_method == method)
                .map(|e| e.purchase.as_ref().and_then(|p| p.estimate.as_ref()).map_or(Money::ZERO, |e| e.gain))
                .sum()
        };
        let espp_integrated_gain = espp_gain(TaxMethod::Integrated);
        let espp_separate_gain = espp_gain(TaxMethod::Separate);
        let equity_vests: Vec<EquityVest> = input
            .equity_vests
            .iter()
            .filter(|v| v.tranche.date.month == month && v.tranche.date.year == input.year)
            .cloned()
            .collect();
        let vest_income = |method: TaxMethod| -> Money {
            equity_vests
                .iter()
                .filter(|v| v.grant.tax_method == method)
                .map(|v| v.taxable_value().unwrap_or(Money::ZERO))
                .sum()
        };
        let vest_integrated_income = vest_income(TaxMethod::Integrated);
        let vest_separate_income = vest_income(TaxMethod::Separate);
        let espp_contribution: Money = espp.iter().map(|e| e.contribution).sum();
        let espp_refund: Money = espp
            .iter()
            .map(|e| e.purchase.as_ref().and_then(|p| p.estimate.as_ref()).map_or(Money::ZERO, |e| e.refund))
            .sum();
        // 一个纳税年度内多次取得股权激励的，合并计算：本次税额 = 累计收入对应税额 − 此前已纳税额
        cumulative_equity_income += espp_separate_gain + vest_separate_income;
        let equity_tax = (rules.annual_table.tax(cumulative_equity_income) - equity_tax_paid).max(Money::ZERO);
        equity_tax_paid += equity_tax;
        let gross = base_salary + total(AdjustmentKind::TaxableAddition) + taxable_allowance + bonus_gross
            - leave_deduction;
        let deductible_payments = total(AdjustmentKind::DeductiblePayment);
        let settings = value_at(&input.insurance, month, "五险一金设置")?;
        let lines = city.contributions(date, settings)?;
        let exempt_base_cap = city.exempt_base_cap_on(date).ok_or(ProjectionError::NoExemptBaseCap(date))?;

        // 公积金（含补充公积金）个人缴存的免税上限：基数不超过月均工资 3 倍、比例合计不超过 12%
        let housing: Vec<&ContributionLine> = lines
            .iter()
            .filter(|l| matches!(l.kind, InsuranceKind::HousingFund | InsuranceKind::SupplementalHousingFund))
            .collect();
        let housing_employee: Money = housing.iter().map(|l| l.employee).sum();
        let housing_employer: Money = housing.iter().map(|l| l.employer).sum();
        let housing_base = housing.iter().map(|l| l.base).max().unwrap_or(Money::ZERO);
        let housing_cap = housing_base.min(exempt_base_cap).times(rules.housing_fund_exempt_rate_cap.value);
        let housing_exempt = housing_employee.min(housing_cap);
        let housing_fund_employer_taxable = (housing_employer - housing_cap).max(Money::ZERO);

        let mut annuity_employee = Money::ZERO;
        let mut annuity_employer = Money::ZERO;
        let mut annuity_exempt = Money::ZERO;
        if let Some(a) = input.annuity {
            annuity_employee = base_salary.times(a.employee_rate.value);
            annuity_employer = base_salary.times(a.employer_rate.value);
            annuity_exempt =
                annuity_employee.min(base_salary.min(exempt_base_cap).times(rules.annuity_exempt_rate_cap.value));
        }

        let employee_lines: Money = lines.iter().map(|l| l.employee).sum();
        let employer_lines: Money = lines.iter().map(|l| l.employer).sum();
        let exempt_insurance = employee_lines - housing_employee + housing_exempt;
        let special: Money = input
            .special_additional
            .iter()
            .filter(|d| (d.from_month..=d.to_month).contains(&month))
            .map(|d| d.amount)
            .sum();

        let tax = withholding.add(MonthTaxInput {
            income: gross - separate_gross + espp_integrated_gain + vest_integrated_income + housing_fund_employer_taxable,
            exempt_insurance,
            special_additional: special,
            other_deductions: annuity_exempt + deductible_payments,
        });
        let employee_insurance = employee_lines + annuity_employee;
        let employer_insurance = employer_lines + annuity_employer;
        let net_cash = gross - employee_insurance - tax.tax - separate_bonus_tax - equity_tax - deductible_payments
            + total(AdjustmentKind::AfterTaxAddition)
            - total(AdjustmentKind::AfterTaxDeduction)
            + exempt_allowance
            - espp_contribution
            + espp_refund;
        let deposit: Money = housing.iter().map(|l| l.employee + l.employer).sum();
        let housing_fund_taxable = housing_employee - housing_exempt;
        drop(housing);
        results.push(Some(MonthResult {
            month,
            gross,
            base_salary,
            adjustments,
            leave,
            bonuses,
            separate_bonus_tax,
            allowances,
            espp,
            equity_vests,
            vest_integrated_income,
            vest_separate_income,
            espp_integrated_gain,
            espp_separate_gain,
            cumulative_equity_income,
            equity_tax,
            leave_holiday_estimate_affects_tax,
            contributions: lines,
            annuity_employee,
            annuity_employer,
            employee_insurance,
            employer_insurance,
            exempt_insurance,
            housing_fund_exempt_cap: housing_cap,
            housing_fund_taxable,
            housing_fund_employer_taxable,
            annuity_exempt,
            special_additional: special,
            tax,
            net_cash,
            housing_fund_deposit: deposit,
            net_with_housing_fund: net_cash + deposit,
            employer_cost: gross + employer_insurance,
            bracket_jumped: tax.previous_rate.is_some_and(|previous| tax.rate > previous),
        }));
    }
    Ok(results)
}

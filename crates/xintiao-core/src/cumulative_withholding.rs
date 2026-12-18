use serde::Serialize;
use crate::money::Money;
use crate::rate::Rate;
use crate::tax_table::TaxTable;

/// 某个月进入累计预扣计算的各项金额。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MonthTaxInput {
    /// 当月税前收入（工资、税前加项、并入综合所得的奖金、加班费，已减请假扣款）
    pub income: Money,
    /// 专项扣除：个人五险一金中免税的部分
    pub exempt_insurance: Money,
    /// 专项附加扣除
    pub special_additional: Money,
    /// 其他扣除：企业年金免税部分、税优健康险、个人养老金等
    pub other_deductions: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthTaxResult {
    /// 含本月在内、当年在本单位已累计的月数
    pub months: i32,
    /// 公式代入的各项累计值：累计收入 − 累计减除费用 − 累计专项扣除 − 累计专项附加扣除 − 累计其他扣除
    pub cumulative_income: Money,
    pub cumulative_standard_deduction: Money,
    pub cumulative_exempt_insurance: Money,
    pub cumulative_special_additional: Money,
    pub cumulative_other_deductions: Money,
    /// 累计应纳税所得额（可为负）
    pub cumulative_taxable: Money,
    /// 本月适用的预扣率与速算扣除数
    pub rate: Rate,
    pub quick_deduction: Money,
    /// 上一个月适用的预扣率；首月为 None。与 rate 不同即「跳档」。
    pub previous_rate: Option<Rate>,
    /// 按累计应纳税所得额算出的累计应扣税额
    pub cumulative_tax_due: Money,
    /// 本月预扣税额，不小于 0
    pub tax: Money,
    /// 含本月在内的累计已预扣税额
    pub cumulative_withheld: Money,
}

impl MonthTaxResult {
    /// 本月之前已预扣的税额
    pub fn previously_withheld(&self) -> Money {
        self.cumulative_withheld - self.tax
    }
}

/// 累计预扣法（国家税务总局公告 2018 年第 61 号）。在同一任职单位内按月依次调用 `add`。
#[derive(Debug, Clone)]
pub struct CumulativeWithholding {
    table: TaxTable,
    standard_deduction_per_month: Money,
    cumulative_taxable: Money,
    cumulative_withheld: Money,
    previous_rate: Option<Rate>,
    months: i32,
    income: Money,
    exempt_insurance: Money,
    special_additional: Money,
    other_deductions: Money,
}

impl CumulativeWithholding {
    pub fn new(table: TaxTable, standard_deduction_per_month: Money) -> CumulativeWithholding {
        CumulativeWithholding {
            table,
            standard_deduction_per_month,
            cumulative_taxable: Money::ZERO,
            cumulative_withheld: Money::ZERO,
            previous_rate: None,
            months: 0,
            income: Money::ZERO,
            exempt_insurance: Money::ZERO,
            special_additional: Money::ZERO,
            other_deductions: Money::ZERO,
        }
    }

    pub fn table(&self) -> &TaxTable {
        &self.table
    }

    pub fn standard_deduction_per_month(&self) -> Money {
        self.standard_deduction_per_month
    }

    pub fn cumulative_taxable(&self) -> Money {
        self.cumulative_taxable
    }

    pub fn cumulative_withheld(&self) -> Money {
        self.cumulative_withheld
    }

    pub fn add(&mut self, m: MonthTaxInput) -> MonthTaxResult {
        self.months += 1;
        self.income += m.income;
        self.exempt_insurance += m.exempt_insurance;
        self.special_additional += m.special_additional;
        self.other_deductions += m.other_deductions;
        self.cumulative_taxable += m.income
            - self.standard_deduction_per_month
            - m.exempt_insurance
            - m.special_additional
            - m.other_deductions;
        let bracket = self.table.bracket(self.cumulative_taxable);
        let due = self.table.tax(self.cumulative_taxable);
        // 小于 0 时本月按 0 扣，不退税，差额留到年度汇算
        let tax = (due - self.cumulative_withheld).max(Money::ZERO);
        self.cumulative_withheld += tax;
        let previous_rate = self.previous_rate.replace(bracket.rate);
        MonthTaxResult {
            months: self.months,
            cumulative_income: self.income,
            cumulative_standard_deduction: Money::from_fen(
                self.standard_deduction_per_month.fen * i64::from(self.months),
            ),
            cumulative_exempt_insurance: self.exempt_insurance,
            cumulative_special_additional: self.special_additional,
            cumulative_other_deductions: self.other_deductions,
            cumulative_taxable: self.cumulative_taxable,
            rate: bracket.rate,
            quick_deduction: bracket.quick_deduction,
            previous_rate,
            cumulative_tax_due: due,
            tax,
            cumulative_withheld: self.cumulative_withheld,
        }
    }
}

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::bonus::BonusPolicy;
use crate::city_policy::{PolicyDataError, PolicySource, check_format, decode};
use crate::civil_date::CivilDate;
use crate::money::Money;
use crate::policy_validator::source_issues;
use crate::rate::Rate;
use crate::special_deductions::SpecialDeductionStandards;
use crate::tax_table::TaxTable;
use crate::work_calendar::HolidayKind;

/// 全国通用的个税参数。正式数值来自 data/national.json。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaxRules {
    /// 综合所得年度税率表（累计预扣用）
    pub annual_table: TaxTable,
    /// 减除费用，每月
    pub standard_deduction_per_month: Money,
    /// 公积金个人缴存免税的比例上限（12%）；基数上限见 `CityPolicy::exempt_base_cap`
    pub housing_fund_exempt_rate_cap: Rate,
    /// 企业年金个人缴费免税比例上限（4%）
    pub annuity_exempt_rate_cap: Rate,
}

/// 上市公司股权激励单独计税：不并入当年综合所得，全额单独适用综合所得税率表，年内多次合并计算。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EquityIncentivePolicy {
    pub effective_from: CivilDate,
    pub effective_to: CivilDate,
    pub source: String,
}

/// 全国通用数据文件（data/national.json）：个税税率表和扣除标准。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NationalPolicy {
    pub format_version: i32,
    pub sources: BTreeMap<String, PolicySource>,
    pub tax_rules: TaxRules,
    pub tax_rules_source: String,
    pub special_deductions: SpecialDeductionStandards,
    pub special_deductions_source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bonus_policy: Option<BonusPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equity_incentive_policy: Option<EquityIncentivePolicy>,
}

impl NationalPolicy {
    pub fn validate(&self) -> Vec<String> {
        let mut issues = source_issues(&self.sources);
        for key in [&self.tax_rules_source, &self.special_deductions_source] {
            if !self.sources.contains_key(key) {
                issues.push(format!("来源 {key} 不存在"));
            }
        }
        if self.tax_rules.standard_deduction_per_month <= Money::ZERO {
            issues.push("减除费用必须为正".into());
        }
        if let Some(bonus) = &self.bonus_policy {
            if !self.sources.contains_key(&bonus.source) {
                issues.push(format!("奖金政策来源 {} 不存在", bonus.source));
            }
            if bonus.effective_from > bonus.effective_to
                || bonus.effective_from.day != 1
                || bonus.effective_to.day
                    != CivilDate::days_in_month(bonus.effective_to.year, bonus.effective_to.month)
            {
                issues.push("奖金政策有效期须覆盖完整月份".into());
            }
            let brackets = bonus.monthly_table.brackets();
            if let Some(problem) = TaxTable::problem(brackets) {
                issues.push(format!("奖金税率表：{problem}"));
            }
            let bad_bracket = brackets.iter().any(|b| {
                b.rate.value <= Decimal::ZERO
                    || b.rate.value >= Decimal::ONE
                    || b.quick_deduction < Money::ZERO
                    || b.up_to.is_some_and(|up_to| up_to <= Money::ZERO || up_to.fen > i64::MAX / 12)
            });
            if bad_bracket || brackets.first().map(|b| b.quick_deduction) != Some(Money::ZERO) {
                issues.push("奖金税率表的级距、比例或速算扣除数不正确".into());
            }
        }
        if let Some(equity) = &self.equity_incentive_policy {
            if !self.sources.contains_key(&equity.source) {
                issues.push(format!("股权激励政策来源 {} 不存在", equity.source));
            }
            if !equity.effective_from.is_valid()
                || !equity.effective_to.is_valid()
                || equity.effective_from > equity.effective_to
            {
                issues.push("股权激励政策有效期不正确".into());
            }
        }
        issues
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HolidayDay {
    pub date: CivilDate,
    pub name: String,
    pub kind: HolidayKind,
}

/// 某一年的节假日安排（data/holidays/<年>.json）。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HolidayYear {
    pub format_version: i32,
    pub year: i32,
    pub sources: BTreeMap<String, PolicySource>,
    /// 国务院办公厅放假通知在 sources 里的键
    pub notice_source: String,
    pub days: Vec<HolidayDay>,
}

impl HolidayYear {
    /// 日期重复时保留先出现的一条。
    pub fn by_date(&self) -> HashMap<CivilDate, HolidayKind> {
        let mut map = HashMap::new();
        for d in &self.days {
            map.entry(d.date).or_insert(d.kind);
        }
        map
    }

    pub fn validate(&self) -> Vec<String> {
        let mut issues = source_issues(&self.sources);
        if !self.sources.contains_key(&self.notice_source) {
            issues.push(format!("来源 {} 不存在", self.notice_source));
        }
        if self.days.is_empty() {
            issues.push("没有任何节假日".into());
        }
        if self.days.iter().map(|d| d.date).collect::<BTreeSet<_>>().len() != self.days.len() {
            issues.push("日期重复".into());
        }
        for d in &self.days {
            if d.date.year != self.year {
                issues.push(format!("{} 不在 {} 年内", d.date, self.year));
            }
            if d.name.is_empty() {
                issues.push(format!("{} 缺节日名称", d.date));
            }
            // 补班日只会安排在周末
            if d.kind == HolidayKind::MakeupWorkday && d.date.weekday() <= 5 {
                issues.push(format!("{} 是工作日，不应标为补班日", d.date));
            }
        }
        issues
    }
}

pub fn load_national(data: &[u8]) -> Result<NationalPolicy, PolicyDataError> {
    check_format(data)?;
    let policy: NationalPolicy = decode(data)?;
    let issues = policy.validate();
    if !issues.is_empty() {
        return Err(PolicyDataError::Invalid(issues));
    }
    Ok(policy)
}

pub fn load_holidays(data: &[u8]) -> Result<HolidayYear, PolicyDataError> {
    check_format(data)?;
    let holidays: HolidayYear = decode(data)?;
    let issues = holidays.validate();
    if !issues.is_empty() {
        return Err(PolicyDataError::Invalid(issues));
    }
    Ok(holidays)
}

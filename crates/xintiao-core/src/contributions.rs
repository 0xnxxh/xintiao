use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::city_policy::{CityPolicy, InsuranceKind, PolicyItem, RoundingUnit};
use crate::civil_date::CivilDate;
use crate::error::ContributionError;
use crate::money::Money;
use crate::rate::Rate;

/// 用户对某个缴费项目的手动覆盖。None 的字段沿用默认。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<Money>,
    /// 自定义基数是否仍夹在当地上下限之间（规格 5.8：由用户选择是否截断）
    pub clamp_base: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_rate: Option<Rate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employer_rate: Option<Rate>,
}

impl Default for ItemOverride {
    fn default() -> Self {
        ItemOverride { base: None, clamp_base: true, employee_rate: None, employer_rate: None }
    }
}

impl ItemOverride {
    fn is_empty(&self) -> bool {
        self.base.is_none() && self.employee_rate.is_none() && self.employer_rate.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InsuranceSettings {
    /// 社保申报基数（夹取前）。默认等于月薪
    pub social_base: Money,
    /// 公积金申报基数（夹取前）。很多公司与社保基数不同
    pub housing_base: Money,
    pub overrides: BTreeMap<String, ItemOverride>,
    /// 可选方案组 → 选中的项目 id；未选时用组内第一个
    pub choices: BTreeMap<String, String>,
    /// 已开启的可选项目（如补充公积金）
    pub enabled_optional: BTreeSet<String>,
}

impl InsuranceSettings {
    pub fn new(social_base: Money, housing_base: Money) -> InsuranceSettings {
        InsuranceSettings {
            social_base,
            housing_base,
            overrides: BTreeMap::new(),
            choices: BTreeMap::new(),
            enabled_optional: BTreeSet::new(),
        }
    }
}

/// 一个缴费项目当月的计算结果，保留代入的数值以便界面展示公式和来源。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContributionLine {
    pub item_id: String,
    pub name: String,
    pub kind: InsuranceKind,
    /// 实际计算用的基数
    pub base: Money,
    pub employer_base: Money,
    pub employer_declared_base: Money,
    pub employer_base_min: Money,
    pub employer_base_max: Option<Money>,
    /// 夹取前的申报基数，以及当地该项目的基数上下限
    pub declared_base: Money,
    pub base_min: Money,
    pub base_max: Option<Money>,
    pub no_base_clamp: bool,
    /// 金额取整单位
    pub rounding: RoundingUnit,
    pub employee_rate: Rate,
    pub employer_rate: Rate,
    pub employee_fixed: Money,
    pub employer_fixed: Money,
    pub employee_annual_fixed: Money,
    pub employer_annual_fixed: Money,
    pub employee: Money,
    pub employer: Money,
    /// 是否被用户手动覆盖（界面显示「已自定义」）
    pub customized: bool,
    /// 申报基数被上下限截断
    pub base_clamped: bool,
    pub source: String,
    pub note: Option<String>,
    pub effective_from: CivilDate,
}

impl CityPolicy {
    /// 当月参加的缴费项目（已按可选方案和可选项目筛选）。
    pub fn active_items(&self, s: &InsuranceSettings) -> Vec<&PolicyItem> {
        self.items
            .iter()
            .filter(|item| {
                if item.optional == Some(true) && !s.enabled_optional.contains(&item.id) {
                    return false;
                }
                let Some(group) = &item.choice_group else { return true };
                let chosen = s.choices.get(group).map(String::as_str).unwrap_or_else(|| {
                    self.items
                        .iter()
                        .find(|i| i.choice_group.as_ref() == Some(group))
                        .map(|i| i.id.as_str())
                        .expect("组内至少有当前项目")
                });
                item.id == chosen
            })
            .collect()
    }

    pub fn contributions(
        &self,
        date: CivilDate,
        s: &InsuranceSettings,
    ) -> Result<Vec<ContributionLine>, ContributionError> {
        self.active_items(s)
            .into_iter()
            .map(|item| {
                let v = item
                    .version(date)
                    .ok_or_else(|| ContributionError::NoVersion { item_id: item.id.clone(), date })?;
                let o = s.overrides.get(&item.id).copied().unwrap_or_default();
                let is_housing =
                    matches!(item.kind, InsuranceKind::HousingFund | InsuranceKind::SupplementalHousingFund);
                let declared = o.base.unwrap_or(if is_housing { s.housing_base } else { s.social_base });
                let clamped = if v.no_base_clamp == Some(true) { declared } else {
                    let minimum = declared.max(v.base_min);
                    v.base_max.map_or(minimum, |max| minimum.min(max))
                };
                let base = if o.base.is_some() && !o.clamp_base { declared } else { clamped };
                let employer_declared = v.employer_base.unwrap_or(declared);
                let employer_min = v.employer_base_min.unwrap_or(v.base_min);
                let employer_max = v.employer_base_max.or(v.base_max);
                let employer_clamped = if v.no_base_clamp == Some(true) { employer_declared } else {
                    let minimum = employer_declared.max(employer_min);
                    employer_max.map_or(minimum, |max| minimum.min(max))
                };
                let employer_base = if v.employer_base.is_none() && o.base.is_some() && !o.clamp_base { employer_declared } else { employer_clamped };
                let employee_rate = o.employee_rate.unwrap_or(v.employee_rate);
                let employer_rate = o.employer_rate.unwrap_or(if v.employer_matches_employee == Some(true) {
                    employee_rate
                } else {
                    v.employer_rate
                });
                let rounding = v.rounding.unwrap_or(RoundingUnit::Fen);
                let employee_fixed = v.employee_fixed.unwrap_or(Money::ZERO);
                let employer_fixed = v.employer_fixed.unwrap_or(Money::ZERO);
                let employee_annual_fixed = if v.annual_fixed_month == Some(date.month) { v.employee_annual_fixed.unwrap_or(Money::ZERO) } else { Money::ZERO };
                let employer_annual_fixed = if v.annual_fixed_month == Some(date.month) { v.employer_annual_fixed.unwrap_or(Money::ZERO) } else { Money::ZERO };
                Ok(ContributionLine {
                    item_id: item.id.clone(),
                    name: item.name.clone(),
                    kind: item.kind,
                    base,
                    employer_base,
                    employer_declared_base: employer_declared,
                    employer_base_min: employer_min,
                    employer_base_max: employer_max,
                    declared_base: declared,
                    base_min: v.base_min,
                    base_max: v.base_max,
                    no_base_clamp: v.no_base_clamp == Some(true),
                    rounding,
                    employee_rate,
                    employer_rate,
                    employee_fixed,
                    employer_fixed,
                    employee_annual_fixed,
                    employer_annual_fixed,
                    employee: rounding.round(Decimal::from(base.fen) * employee_rate.value) + employee_fixed + employee_annual_fixed,
                    employer: rounding.round(Decimal::from(employer_base.fen) * employer_rate.value) + employer_fixed + employer_annual_fixed,
                    customized: !o.is_empty(),
                    base_clamped: base != declared,
                    source: v.source.clone(),
                    note: v.note.clone(),
                    effective_from: v.effective_from,
                })
            })
            .collect()
    }
}

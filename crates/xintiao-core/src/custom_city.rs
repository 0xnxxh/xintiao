use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::city_policy::{CityPolicy, DatedAmount, InsuranceKind, ItemVersion, PolicyItem, PolicySource, RoundingUnit};
use crate::{CivilDate, Money, Rate};

pub const CUSTOM_CITY_ID: &str = "custom";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCityItem {
    pub kind: InsuranceKind,
    pub base_min: Money,
    pub base_max: Money,
    #[serde(default)]
    pub no_base_clamp: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employer_base: Option<Money>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employer_base_min: Option<Money>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employer_base_max: Option<Money>,
    pub employee_rate: Rate,
    pub employer_rate: Rate,
    pub employee_fixed: Money,
    pub employer_fixed: Money,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annual_fixed_month: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_annual_fixed: Option<Money>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employer_annual_fixed: Option<Money>,
    pub rounding: RoundingUnit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCityPolicy {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub province: Option<String>,
    pub rent_deduction: Money,
    pub versions: Vec<CustomCityVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCityVersion {
    pub effective_from: CivilDate,
    pub effective_to: CivilDate,
    pub exempt_base_cap: Money,
    pub minimum_wage: Money,
    pub items: Vec<CustomCityItem>,
}

impl CustomCityPolicy {
    pub fn to_city_policy(&self) -> Result<CityPolicy, String> {
        let kinds = [
            InsuranceKind::Pension, InsuranceKind::Medical, InsuranceKind::Unemployment,
            InsuranceKind::Injury, InsuranceKind::Maternity, InsuranceKind::HousingFund,
        ];
        let limit = Money::from_yuan(100_000_000);
        if self.name.trim().is_empty() || self.name.chars().count() > 30
            || self.name.chars().any(char::is_control)
            || self.province.as_ref().is_some_and(|province| province.trim().is_empty() || province.chars().count() > 30 || province.chars().any(char::is_control))
            || ![Money::from_yuan(800), Money::from_yuan(1100), Money::from_yuan(1500)].contains(&self.rent_deduction)
            || self.versions.is_empty() || self.versions.len() > 50
        {
            return Err("自定义城市的名称、有效期、扣除标准或缴费项目不完整。".into());
        }
        let mut versions = self.versions.clone();
        versions.sort_by_key(|version| version.effective_from);
        for (index, version) in versions.iter().enumerate() {
            if !version.effective_from.is_valid() || !version.effective_to.is_valid()
                || version.effective_from > version.effective_to
                || version.effective_from.day != 1
                || version.effective_to.day != CivilDate::days_in_month(version.effective_to.year, version.effective_to.month)
                || index > 0 && versions[index - 1].effective_to >= version.effective_from
                || version.exempt_base_cap <= Money::ZERO || version.exempt_base_cap > limit
                || version.minimum_wage <= Money::ZERO || version.minimum_wage > limit
                || version.items.len() != kinds.len()
                || version.items.iter().map(|item| item.kind).collect::<BTreeSet<_>>() != kinds.into_iter().collect()
            {
                return Err("自定义城市的缴费时段须按整月填写，且不能重叠；请检查有效期、金额和缴费项目。".into());
            }
            for item in &version.items {
                if item.base_min < Money::ZERO || item.base_max < item.base_min || item.base_max > limit
                || item.employee_fixed < Money::ZERO || item.employee_fixed > limit
                || item.employer_fixed < Money::ZERO || item.employer_fixed > limit
                || item.employer_base.is_some_and(|base| base <= Money::ZERO || base > limit)
                || match (item.employer_base_min, item.employer_base_max) {
                    (None, None) => false,
                    (Some(min), Some(max)) => item.no_base_clamp || min < Money::ZERO || max < min || max > limit,
                    _ => true,
                }
                || match (item.annual_fixed_month, item.employee_annual_fixed, item.employer_annual_fixed) {
                    (None, None, None) => false,
                    (Some(month), Some(employee), Some(employer)) =>
                        !(1..=12).contains(&month) || employee < Money::ZERO || employee > limit || employer < Money::ZERO || employer > limit,
                    _ => true,
                }
                || [item.employee_rate, item.employer_rate].iter().any(|rate| rate.value < Decimal::ZERO || rate.value > Decimal::ONE)
                {
                    return Err("自定义缴费基数、固定额或比例无效，请检查各项目。".into());
                }
            }
        }
        let mut items = Vec::new();
        for kind in kinds {
            let (id, name) = match kind {
                InsuranceKind::Pension => ("custom-pension", "养老保险"),
                InsuranceKind::Medical => ("custom-medical", "医疗保险"),
                InsuranceKind::Unemployment => ("custom-unemployment", "失业保险"),
                InsuranceKind::Injury => ("custom-injury", "工伤保险"),
                InsuranceKind::Maternity => ("custom-maternity", "生育保险"),
                InsuranceKind::HousingFund => ("custom-housing", "住房公积金"),
                _ => return Err("自定义缴费项目不受支持。".into()),
            };
            items.push(PolicyItem {
                id: id.into(), name: name.into(), kind, choice_group: None, optional: None,
                versions: versions.iter().map(|version| {
                    let item = version.items.iter().find(|item| item.kind == kind).expect("validated kinds");
                    ItemVersion {
                    effective_from: version.effective_from, effective_to: Some(version.effective_to),
                    base_min: item.base_min, base_max: Some(item.base_max),
                    no_base_clamp: item.no_base_clamp.then_some(true),
                    employer_base: item.employer_base,
                    employer_base_min: item.employer_base_min, employer_base_max: item.employer_base_max,
                    employee_rate: item.employee_rate, employer_rate: item.employer_rate,
                    employee_fixed: Some(item.employee_fixed), employer_fixed: Some(item.employer_fixed),
                    annual_fixed_month: item.annual_fixed_month, employee_annual_fixed: item.employee_annual_fixed,
                    employer_annual_fixed: item.employer_annual_fixed,
                    employee_rate_range: None, employer_matches_employee: None, employer_rate_options: None,
                    rounding: Some(item.rounding), source: "user".into(), note: Some("用户自行填写，请核对当地规定及单位实际缴纳情况。".into()),
                }}).collect(),
            });
        }
        let source = PolicySource {
            authority: "用户填写".into(), title: "自定义数据（未经官方核验）".into(),
            doc_number: None, url: String::new(), published_on: versions[0].effective_from, checked_on: versions[0].effective_from,
        };
        let dated = |version: &CustomCityVersion, amount| DatedAmount {
            effective_from: version.effective_from, effective_to: Some(version.effective_to), amount, source: "user".into(),
        };
        Ok(CityPolicy {
            format_version: 1, id: CUSTOM_CITY_ID.into(), name: self.name.trim().into(),
            rent_deduction: self.rent_deduction, rent_deduction_source: "user".into(),
            sources: BTreeMap::from([("user".into(), source)]), items,
            exempt_base_cap: versions.iter().map(|version| dated(version, version.exempt_base_cap)).collect(),
            minimum_wage: versions.iter().map(|version| dated(version, version.minimum_wage)).collect(),
        })
    }
}

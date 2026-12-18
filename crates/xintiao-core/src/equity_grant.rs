use std::collections::HashSet;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::bonus::MAXIMUM_AMOUNT;
use crate::civil_date::CivilDate;
use crate::error::{ProjectionError, Result};
use crate::espp::TaxMethod;
use crate::money::Money;
use crate::national_policy::NationalPolicy;
use crate::rate::Rate;
use crate::text::has_control_characters;
use crate::user_profile::UserProfile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GrantSource {
    Onboarding,
    Employment,
}

impl GrantSource {
    pub const ALL: [GrantSource; 2] = [GrantSource::Onboarding, GrantSource::Employment];

    pub fn label(self) -> &'static str {
        match self {
            GrantSource::Onboarding => "入职授予",
            GrantSource::Employment => "在职授予",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tranche {
    pub id: Uuid,
    pub date: CivilDate,
    pub shares: Rate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taxable_value: Option<Money>,
    pub estimated: bool,
}

impl Tranche {
    /// 尚未填写计税价值、按估值处理的归属批次。
    pub fn new(date: CivilDate, shares: Rate) -> Tranche {
        Tranche { id: Uuid::new_v4(), date, shares, taxable_value: None, estimated: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EquityGrant {
    pub id: Uuid,
    pub name: String,
    pub source: GrantSource,
    pub total_shares: Rate,
    pub tax_method: TaxMethod,
    pub tranches: Vec<Tranche>,
}

impl EquityGrant {
    pub fn new(
        name: impl Into<String>,
        source: GrantSource,
        total_shares: Rate,
        tax_method: TaxMethod,
        tranches: Vec<Tranche>,
    ) -> EquityGrant {
        EquityGrant { id: Uuid::new_v4(), name: name.into(), source, total_shares, tax_method, tranches }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let trimmed = self.name.trim();
        let billion = Decimal::from(1_000_000_000);
        let ok = !trimmed.is_empty()
            && trimmed.chars().count() <= 30
            && !has_control_characters(&self.name)
            && self.total_shares.value > Decimal::ZERO
            && self.total_shares.value <= billion
            && !self.tranches.is_empty()
            && self.tranches.len() <= 240
            && self.tranches.iter().map(|t| t.id).collect::<HashSet<_>>().len() == self.tranches.len();
        if !ok {
            return Err(ProjectionError::invalid("股权授予的名称、授予股数或归属批次不正确"));
        }
        let mut shares = Decimal::ZERO;
        for tranche in &self.tranches {
            let ok = tranche.date.is_valid()
                && tranche.shares.value > Decimal::ZERO
                && tranche.shares.value <= self.total_shares.value
                && tranche.taxable_value.is_none_or(|v| v >= Money::ZERO && v <= MAXIMUM_AMOUNT);
            if !ok {
                return Err(ProjectionError::invalid(format!(
                    "股权授予「{trimmed}」的归属日期、股数或计税价值不正确"
                )));
            }
            shares += tranche.shares.value;
        }
        if shares > self.total_shares.value {
            return Err(ProjectionError::invalid(format!("股权授予「{trimmed}」的归属股数合计不能超过授予股数")));
        }
        Ok(())
    }
}

/// 某一批次在归属月的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EquityVest {
    pub grant: EquityGrant,
    pub tranche: Tranche,
}

impl EquityVest {
    pub fn id(&self) -> Uuid {
        self.tranche.id
    }

    pub fn taxable_value(&self) -> Option<Money> {
        self.tranche.taxable_value
    }
}

impl UserProfile {
    pub fn equity_vests(&self, year: i32, first_month: i32, national: &NationalPolicy) -> Result<Vec<EquityVest>> {
        let grants = self.equity_grants.as_deref().unwrap_or(&[]);
        if grants.len() > 100 || grants.iter().map(|g| g.id).collect::<HashSet<_>>().len() != grants.len() {
            return Err(ProjectionError::invalid("股权授予数量过多或标识重复"));
        }
        let mut ids = HashSet::new();
        let mut results = Vec::new();
        for grant in grants {
            grant.validate()?;
            for tranche in &grant.tranches {
                if !ids.insert(tranche.id) {
                    return Err(ProjectionError::invalid("股权归属批次标识不能重复"));
                }
                if let Some(start_year) = self.start_year
                    && (tranche.date.year < start_year
                        || (tranche.date.year == start_year && tranche.date.month < self.start_month))
                {
                    return Err(ProjectionError::invalid("股权归属日期不能早于入职月份"));
                }
                if tranche.date.year != year || tranche.date.month < first_month {
                    continue;
                }
                if grant.tax_method == TaxMethod::Separate && tranche.taxable_value.is_some_and(|v| v > Money::ZERO) {
                    let policy = national
                        .equity_incentive_policy
                        .as_ref()
                        .ok_or_else(|| ProjectionError::invalid("当前全国政策数据未包含股权激励单独计税规则"))?;
                    if !(policy.effective_from <= tranche.date && tranche.date <= policy.effective_to) {
                        return Err(ProjectionError::invalid("股权归属日期不在单独计税政策的已核实有效期内"));
                    }
                }
                results.push(EquityVest { grant: grant.clone(), tranche: tranche.clone() });
            }
        }
        results.sort_by_key(|v| v.tranche.date);
        Ok(results)
    }
}

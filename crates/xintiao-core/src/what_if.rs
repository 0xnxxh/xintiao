use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

use crate::bonus::MAXIMUM_AMOUNT;
use crate::city_policy::{CityPolicy, InsuranceKind};
use crate::civil_date::CivilDate;
use crate::error::{ProjectionError, Result};
use crate::money::Money;
use crate::national_policy::NationalPolicy;
use crate::rate::Rate;
use crate::user_profile::{SalaryChange, UserProfile, YearInputOptions};
use crate::work_calendar::HolidaysByYear;
use crate::year_projection::{self, MonthResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatIfTotals {
    pub gross: Money,
    pub employee_insurance: Money,
    pub tax: Money,
    pub net_cash: Money,
    pub housing_fund_deposit: Money,
}

impl WhatIfTotals {
    fn new(months: &[MonthResult]) -> WhatIfTotals {
        WhatIfTotals {
            gross: months.iter().map(|m| m.gross).sum(),
            employee_insurance: months.iter().map(|m| m.employee_insurance).sum(),
            tax: months.iter().map(MonthResult::total_tax).sum(),
            net_cash: months.iter().map(|m| m.net_cash).sum(),
            housing_fund_deposit: months.iter().map(|m| m.housing_fund_deposit).sum(),
        }
    }
}

/// 「假如」试算的假设条件；都不填时只是换城市对比。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WhatIfScenario {
    pub salary: Option<Money>,
    pub salary_from_month: i32,
    pub housing_rate: Option<Rate>,
}

impl Default for WhatIfScenario {
    fn default() -> Self {
        WhatIfScenario { salary: None, salary_from_month: 1, housing_rate: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatIfComparison {
    pub current: WhatIfTotals,
    pub hypothetical: WhatIfTotals,
    pub leave_holiday_estimate_affects_tax: bool,
}

impl WhatIfComparison {
    pub fn calculate(
        profile: &UserProfile,
        year: i32,
        national: &NationalPolicy,
        current_city: &CityPolicy,
        hypothetical_city: &CityPolicy,
        what_if: &WhatIfScenario,
        leave_holidays: &HolidaysByYear,
    ) -> Result<WhatIfComparison> {
        if current_city.id != profile.city_id {
            return Err(ProjectionError::invalid("当前城市与档案不一致"));
        }
        let options = YearInputOptions::default();
        let current_input = profile.year_input(year, national, current_city, &options, leave_holidays)?;
        let current_months: Vec<MonthResult> =
            year_projection::project(&current_input, current_city, &national.tax_rules)?.into_iter().flatten().collect();
        let mut scenario = profile.clone();
        if hypothetical_city.id != profile.city_id {
            scenario.city_id = hypothetical_city.id.clone();
            scenario.social_base = None;
            scenario.housing_base = None;
            scenario.insurance_overrides = BTreeMap::new();
            scenario.insurance_choices = BTreeMap::new();
            scenario.enabled_optional_items = BTreeSet::new();
        }
        if let Some(salary) = what_if.salary {
            let from = what_if.salary_from_month;
            if !(salary > Money::ZERO && salary <= MAXIMUM_AMOUNT && (current_input.start_month..=12).contains(&from)) {
                return Err(ProjectionError::invalid(
                    "假设月薪须大于 0 且不超过 1 亿元，生效月须在入职月及以后",
                ));
            }
            let mut changes: Vec<SalaryChange> = scenario
                .salary_changes
                .unwrap_or_default()
                .into_iter()
                .filter(|c| c.year != year || c.month < from)
                .collect();
            changes.push(SalaryChange { year, month: from, salary });
            scenario.salary_changes = Some(changes);
        }
        if let Some(housing_rate) = what_if.housing_rate {
            let settings = scenario.insurance_settings();
            let housing: Vec<_> = hypothetical_city
                .active_items(&settings)
                .into_iter()
                .filter(|i| i.kind == InsuranceKind::HousingFund)
                .collect();
            let [item] = housing[..] else {
                return Err(ProjectionError::invalid("目标城市没有唯一的住房公积金项目，无法设置比例"));
            };
            for month in current_input.start_month..=12 {
                let range = item
                    .version(CivilDate::new(year, month, 1))
                    .and_then(|v| v.employee_rate_range)
                    .ok_or_else(|| ProjectionError::invalid(format!("{month} 月缺少公积金比例范围，无法试算")))?;
                if !(range.min <= housing_rate && housing_rate <= range.max) {
                    return Err(ProjectionError::invalid(format!("公积金比例不在 {month} 月当地可选范围内")));
                }
            }
            scenario.insurance_overrides.entry(item.id.clone()).or_default().employee_rate = Some(housing_rate);
        }
        let hypothetical_input = scenario.year_input(year, national, hypothetical_city, &options, leave_holidays)?;
        let hypothetical_months: Vec<MonthResult> =
            year_projection::project(&hypothetical_input, hypothetical_city, &national.tax_rules)?
                .into_iter()
                .flatten()
                .collect();
        Ok(WhatIfComparison {
            current: WhatIfTotals::new(&current_months),
            hypothetical: WhatIfTotals::new(&hypothetical_months),
            leave_holiday_estimate_affects_tax: current_months
                .iter()
                .chain(&hypothetical_months)
                .any(|m| m.leave_holiday_estimate_affects_tax),
        })
    }
}

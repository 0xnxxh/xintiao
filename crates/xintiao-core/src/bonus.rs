use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::city_policy::CityPolicy;
use crate::civil_date::CivilDate;
use crate::error::{ProjectionError, Result};
use crate::money::Money;
use crate::national_policy::TaxRules;
use crate::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use crate::tax_table::TaxTable;
use crate::year_projection::{self, MonthResult, YearInput};

/// 单笔金额上限：1 亿元。
pub(crate) const MAXIMUM_AMOUNT: Money = Money::from_yuan(100_000_000);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BonusMethod {
    Integrated,
    Separate,
}

impl BonusMethod {
    pub const ALL: [BonusMethod; 2] = [BonusMethod::Integrated, BonusMethod::Separate];

    pub fn label(self) -> &'static str {
        match self {
            BonusMethod::Integrated => "并入综合所得",
            BonusMethod::Separate => "单独计税",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BonusEntry {
    pub id: Uuid,
    pub year: i32,
    pub month: i32,
    pub name: String,
    pub amount: Money,
    pub method: BonusMethod,
}

impl BonusEntry {
    pub fn new(year: i32, month: i32, name: impl Into<String>, amount: Money, method: BonusMethod) -> BonusEntry {
        BonusEntry { id: Uuid::new_v4(), year, month, name: name.into(), amount, method }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BonusResult {
    pub entry: BonusEntry,
    pub separate_tax: Money,
}

/// 全年一次性奖金单独计税政策。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BonusPolicy {
    pub effective_from: CivilDate,
    pub effective_to: CivilDate,
    pub source: String,
    pub monthly_table: TaxTable,
}

impl BonusPolicy {
    pub(crate) fn covers(&self, date: CivilDate) -> bool {
        self.effective_from <= date && date <= self.effective_to
    }

    pub fn tax(&self, amount: Money) -> Result<Money> {
        if amount <= Money::ZERO || amount > MAXIMUM_AMOUNT {
            return Err(ProjectionError::invalid("奖金金额须大于 0 且不超过 1 亿元"));
        }
        let bracket = self
            .monthly_table
            .brackets()
            .iter()
            .find(|b| b.up_to.is_none_or(|up_to| i128::from(amount.fen) <= i128::from(up_to.fen) * 12))
            .expect("税率表最后一级没有上限");
        Ok(amount.times(bracket.rate.value) - bracket.quick_deduction)
    }

    /// 奖金刚越过某一档临界点、到手反而变少时，离当前金额最近的不吃亏金额；不存在这种情况时为 None。
    pub fn nearest_safe_amount(&self, amount: Money) -> Result<Option<Money>> {
        let current_net = amount - self.tax(amount)?;
        let brackets = self.monthly_table.brackets();
        for index in 0..brackets.len().saturating_sub(1) {
            let Some(limit) = brackets[index].up_to else { continue };
            let boundary = Money::from_fen(limit.fen * 12);
            let next_limit = brackets[index + 1].up_to.map_or(MAXIMUM_AMOUNT, |m| Money::from_fen(m.fen * 12));
            if !(amount > boundary && amount <= next_limit) {
                continue;
            }
            let boundary_net = boundary - self.tax(boundary)?;
            if current_net >= boundary_net {
                return Ok(None);
            }
            let mut lower = amount.fen;
            let mut upper = next_limit.fen.min(MAXIMUM_AMOUNT.fen);
            if upper > lower {
                let upper_amount = Money::from_fen(upper);
                if upper_amount - self.tax(upper_amount)? < boundary_net {
                    return Ok(Some(boundary));
                }
                while lower < upper {
                    let middle = lower + (upper - lower) / 2;
                    let candidate = Money::from_fen(middle);
                    if candidate - self.tax(candidate)? >= boundary_net {
                        upper = middle;
                    } else {
                        lower = middle + 1;
                    }
                }
                if lower - amount.fen < amount.fen - boundary.fen {
                    return Ok(Some(Money::from_fen(lower)));
                }
            }
            return Ok(Some(boundary));
        }
        Ok(None)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BonusScenario {
    pub annual_withholding: Money,
    pub annual_net_cash: Money,
}

impl BonusScenario {
    fn of(months: &[MonthResult]) -> BonusScenario {
        BonusScenario {
            annual_withholding: months.iter().map(MonthResult::total_tax).sum(),
            annual_net_cash: months.iter().map(|m| m.net_cash).sum(),
        }
    }
}

fn employed_months(input: &YearInput, city: &CityPolicy, rules: &TaxRules) -> Result<Vec<MonthResult>> {
    Ok(year_projection::project(input, city, rules)?.into_iter().flatten().collect())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BonusComparison {
    pub integrated: BonusScenario,
    pub separate: BonusScenario,
    pub separate_tax: Money,
    pub nearest_safe_amount: Option<Money>,
    pub leave_holiday_estimate_affects_tax: bool,
}

impl BonusComparison {
    pub fn calculate(
        amount: Money,
        month: i32,
        input: &YearInput,
        city: &CityPolicy,
        rules: &TaxRules,
        policy: &BonusPolicy,
    ) -> Result<BonusComparison> {
        if !(1..=12).contains(&input.start_month) || !(input.start_month..=12).contains(&month) {
            return Err(ProjectionError::invalid("奖金发放月份须在入职月份及以后"));
        }
        if input.bonuses.iter().any(|b| b.entry.method == BonusMethod::Separate) {
            return Err(ProjectionError::invalid("本年已有单独计税奖金，不能再试算另一笔单独计税"));
        }
        if !policy.covers(CivilDate::new(input.year, month, 1)) {
            return Err(ProjectionError::invalid("发放月份不在单独计税政策的已核实有效期内"));
        }
        let tax = policy.tax(amount)?;
        let baseline = employed_months(input, city, rules)?;
        let mut merged = input.clone();
        merged.adjustments.push(PayrollAdjustment::new("奖金试算", AdjustmentKind::TaxableAddition, amount, month, month));
        let integrated_months = employed_months(&merged, city, rules)?;
        let base = BonusScenario::of(&baseline);
        Ok(BonusComparison {
            integrated: BonusScenario::of(&integrated_months),
            separate: BonusScenario {
                annual_withholding: base.annual_withholding + tax,
                annual_net_cash: base.annual_net_cash + amount - tax,
            },
            separate_tax: tax,
            nearest_safe_amount: policy.nearest_safe_amount(amount)?,
            leave_holiday_estimate_affects_tax: baseline.iter().any(|m| m.leave_holiday_estimate_affects_tax),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BonusRecommendationOption {
    pub separate_bonus_id: Option<Uuid>,
    pub scenario: BonusScenario,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BonusRecommendation {
    pub current: BonusScenario,
    pub options: Vec<BonusRecommendationOption>,
    pub best: BonusRecommendationOption,
    pub leave_holiday_estimate_affects_tax: bool,
}

impl BonusRecommendation {
    pub fn calculate(
        input: &YearInput,
        city: &CityPolicy,
        rules: &TaxRules,
        policy: &BonusPolicy,
        eligible_ids: &HashSet<Uuid>,
    ) -> Result<BonusRecommendation> {
        let entries: Vec<BonusEntry> = input.bonuses.iter().map(|b| b.entry.clone()).collect();
        let ids: HashSet<Uuid> = entries.iter().map(|e| e.id).collect();
        let valid = !eligible_ids.is_empty()
            && eligible_ids.is_subset(&ids)
            && ids.len() == entries.len()
            && (1..=12).contains(&input.start_month)
            && entries.iter().all(|e| e.year == input.year && (input.start_month..=12).contains(&e.month));
        if !valid {
            return Err(ProjectionError::invalid("请至少选择一笔本年度、入职后可单独计税的奖金"));
        }

        let project = |year_input: &YearInput| -> Result<(BonusScenario, bool)> {
            let months = employed_months(year_input, city, rules)?;
            Ok((BonusScenario::of(&months), months.iter().any(|m| m.leave_holiday_estimate_affects_tax)))
        };

        let (current, estimate_affects_tax) = project(input)?;
        let mut merged = input.clone();
        merged.bonuses = entries
            .iter()
            .map(|entry| BonusResult {
                entry: BonusEntry { method: BonusMethod::Integrated, ..entry.clone() },
                separate_tax: Money::ZERO,
            })
            .collect();
        let (integrated, _) = project(&merged)?;
        let mut options = vec![BonusRecommendationOption { separate_bonus_id: None, scenario: integrated }];
        for (index, entry) in entries.iter().enumerate().filter(|(_, e)| eligible_ids.contains(&e.id)) {
            if !policy.covers(CivilDate::new(entry.year, entry.month, 1)) {
                return Err(ProjectionError::invalid(format!(
                    "「{}」发放月份不在单独计税政策的已核实有效期内",
                    entry.name
                )));
            }
            let mut candidate = merged.clone();
            candidate.bonuses[index] = BonusResult {
                entry: BonusEntry { method: BonusMethod::Separate, ..entry.clone() },
                separate_tax: policy.tax(entry.amount)?,
            };
            let (scenario, _) = project(&candidate)?;
            options.push(BonusRecommendationOption { separate_bonus_id: Some(entry.id), scenario });
        }
        let mut best = options[0];
        for option in &options[1..] {
            if option.scenario.annual_net_cash > best.scenario.annual_net_cash {
                best = *option;
            }
        }
        Ok(BonusRecommendation { current, options, best, leave_holiday_estimate_affects_tax: estimate_affects_tax })
    }
}

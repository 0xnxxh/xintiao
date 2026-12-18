use serde::Serialize;
use crate::city_policy::CityPolicy;
use crate::error::{ProjectionError, Result};
use crate::money::Money;
use crate::national_policy::TaxRules;
use crate::year_projection::{self, MonthResult, YearInput};

/// 全年到手趋势里的一个月。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualNetTrend {
    pub month: i32,
    pub net_cash: Money,
    pub bracket_jumped: bool,
    pub bonus_increment: Option<Money>,
    pub non_bonus_cash: Option<Money>,
}

impl AnnualNetTrend {
    /// 奖金增量和不含奖金的到手都不为负时，才能把奖金叠在柱子上显示。
    pub fn can_stack_bonus(&self) -> bool {
        matches!((self.bonus_increment, self.non_bonus_cash), (Some(b), Some(c)) if b >= Money::ZERO && c >= Money::ZERO)
    }

    pub fn calculate(
        input: &YearInput,
        months: &[Option<MonthResult>],
        city: &CityPolicy,
        rules: &TaxRules,
    ) -> Result<Vec<Option<AnnualNetTrend>>> {
        if months.len() != 12 {
            return Err(ProjectionError::invalid("全年到手趋势需要 12 个月的工资推演"));
        }
        months
            .iter()
            .enumerate()
            .map(|(index, result)| {
                let Some(result) = result else { return Ok(None) };
                if result.month != index as i32 + 1 {
                    return Err(ProjectionError::invalid("全年到手趋势的月份与工资推演不一致"));
                }
                let mut increment = None;
                let mut baseline = None;
                if !result.bonuses.is_empty() {
                    let mut without_bonus = input.clone();
                    without_bonus.bonuses.retain(|b| b.entry.month != result.month);
                    let comparison = year_projection::project(&without_bonus, city, rules)?
                        .into_iter()
                        .nth(index)
                        .flatten()
                        .ok_or_else(|| {
                            ProjectionError::invalid(format!("无法计算 {} 月不含奖金的到手金额", result.month))
                        })?;
                    baseline = Some(comparison.net_cash);
                    increment = Some(result.net_cash - comparison.net_cash);
                }
                Ok(Some(AnnualNetTrend {
                    month: result.month,
                    net_cash: result.net_cash,
                    bracket_jumped: result.bracket_jumped,
                    bonus_increment: increment,
                    non_bonus_cash: baseline,
                }))
            })
            .collect()
    }
}

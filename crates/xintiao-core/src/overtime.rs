use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::city_policy::CityPolicy;
use crate::civil_date::CivilDate;
use crate::error::{ProjectionError, Result};
use crate::money::Money;
use crate::national_policy::NationalPolicy;
use crate::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use crate::rate::Rate;
use crate::user_profile::{AmountBasis, UserProfile, YearInputOptions};
use crate::work_calendar::HolidaysByYear;
use crate::year_projection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OvertimeUnit {
    Minute,
    HalfHour,
    Hour,
}

impl OvertimeUnit {
    pub const ALL: [OvertimeUnit; 1] = [OvertimeUnit::Hour];

    pub fn minutes(self) -> i32 {
        match self {
            OvertimeUnit::Minute => 1,
            OvertimeUnit::HalfHour => 30,
            OvertimeUnit::Hour => 60,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OvertimeRules {
    pub unit: OvertimeUnit,
    pub weekday_threshold_minutes: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_cap_minutes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monthly_cap_minutes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_base: Option<Money>,
    pub weekday_multiplier: Rate,
    pub rest_day_multiplier: Rate,
    pub statutory_multiplier: Rate,
}

impl OvertimeRules {
    pub fn standard() -> OvertimeRules {
        OvertimeRules {
            unit: OvertimeUnit::Hour,
            weekday_threshold_minutes: 60,
            daily_cap_minutes: None,
            monthly_cap_minutes: None,
            fixed_base: None,
            weekday_multiplier: OvertimeKind::Weekday.default_multiplier(),
            rest_day_multiplier: OvertimeKind::RestDay.default_multiplier(),
            statutory_multiplier: OvertimeKind::StatutoryHoliday.default_multiplier(),
        }
    }

    pub fn multiplier(&self, kind: OvertimeKind) -> Rate {
        match kind {
            OvertimeKind::Weekday => self.weekday_multiplier,
            OvertimeKind::RestDay => self.rest_day_multiplier,
            OvertimeKind::StatutoryHoliday => self.statutory_multiplier,
        }
    }

    pub fn validate(&self) -> Result<()> {
        let ok = self.unit == OvertimeUnit::Hour
            && (0..=1440).contains(&self.weekday_threshold_minutes) && self.weekday_threshold_minutes % 60 == 0
            && self.daily_cap_minutes.is_none_or(|m| (60..=1440).contains(&m) && m % 60 == 0)
            && self.monthly_cap_minutes.is_none_or(|m| (60..=44_640).contains(&m) && m % 60 == 0)
            && self.fixed_base.is_none_or(|b| b > Money::ZERO)
            && self.weekday_multiplier.value > Decimal::ZERO
            && self.rest_day_multiplier.value > Decimal::ZERO
            && self.statutory_multiplier.value > Decimal::ZERO;
        if ok { Ok(()) } else { Err(ProjectionError::invalid("加班门槛和封顶须按整小时填写，且基数和倍数须有效")) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OvertimeResult {
    pub entry: OvertimeEntry,
    pub paid_minutes: i32,
    pub fee: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OvertimeKind {
    Weekday,
    RestDay,
    StatutoryHoliday,
}

impl OvertimeKind {
    pub const ALL: [OvertimeKind; 3] = [OvertimeKind::Weekday, OvertimeKind::RestDay, OvertimeKind::StatutoryHoliday];

    pub fn default_multiplier(self) -> Rate {
        match self {
            OvertimeKind::Weekday => Rate::new(Decimal::new(15, 1)),
            OvertimeKind::RestDay => Rate::new(Decimal::TWO),
            OvertimeKind::StatutoryHoliday => Rate::new(Decimal::from(3)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OvertimeEntry {
    pub id: Uuid,
    pub date: CivilDate,
    pub minutes: i32,
    pub kind: OvertimeKind,
    pub is_compensated: bool,
    pub paid_next_month: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_override: Option<Money>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multiplier: Option<Rate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_derived: Option<bool>,
}

impl OvertimeEntry {
    pub fn new(date: CivilDate, minutes: i32, kind: OvertimeKind) -> OvertimeEntry {
        OvertimeEntry {
            id: Uuid::new_v4(),
            date,
            minutes,
            kind,
            is_compensated: false,
            paid_next_month: false,
            base_override: None,
            multiplier: None,
            clock_derived: None,
        }
    }

    /// 加班费计入哪个月的工资（该月 1 日）。
    pub fn payment_month(&self) -> CivilDate {
        if !self.paid_next_month {
            CivilDate::new(self.date.year, self.date.month, 1)
        } else if self.date.month == 12 {
            CivilDate::new(self.date.year + 1, 1, 1)
        } else {
            CivilDate::new(self.date.year, self.date.month + 1, 1)
        }
    }

    pub fn fee(&self, salary: Money, rules: &OvertimeRules) -> Result<Money> {
        Ok(self.calculate(salary, rules, rules.monthly_cap_minutes)?.fee)
    }

    pub(crate) fn calculate(
        &self,
        salary: Money,
        rules: &OvertimeRules,
        remaining_minutes: Option<i32>,
    ) -> Result<OvertimeResult> {
        rules.validate()?;
        let base = self.base_override.or(rules.fixed_base).unwrap_or(salary);
        let rate = self.multiplier.unwrap_or_else(|| rules.multiplier(self.kind));
        let ok = self.date.is_valid()
            && !(self.date.year == 9999 && self.date.month == 12 && self.paid_next_month)
            && (1..=1440).contains(&self.minutes)
            && (self.clock_derived == Some(true) || self.minutes % 60 == 0)
            && (!self.is_compensated || self.kind == OvertimeKind::RestDay)
            && salary > Money::ZERO
            && base > Money::ZERO
            && rate.value > Decimal::ZERO;
        if !ok {
            return Err(ProjectionError::invalid("加班日期、时长、类型、基数或倍数不正确"));
        }
        let below_threshold = self.kind == OvertimeKind::Weekday && self.minutes < rules.weekday_threshold_minutes;
        let mut eligible = if self.is_compensated || below_threshold { 0 } else { self.minutes };
        if let Some(cap) = rules.daily_cap_minutes {
            eligible = eligible.min(cap);
        }
        if let Some(remaining) = remaining_minutes {
            eligible = eligible.min(remaining);
        }
        let unit = rules.unit.minutes();
        let paid_minutes = eligible / unit * unit;
        let out_of_range = || ProjectionError::invalid("加班费超出可计算范围");
        let hours = Decimal::from(paid_minutes) / Decimal::from(60);
        let factor = hours.checked_mul(rate.value).ok_or_else(out_of_range)? / Decimal::from(174);
        let amount = Decimal::from(base.fen).checked_mul(factor).ok_or_else(out_of_range)?;
        let rounded = amount.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
        let fen = rounded.to_i64().filter(|fen| *fen >= 0).ok_or_else(out_of_range)?;
        Ok(OvertimeResult { entry: self.clone(), paid_minutes, fee: Money::from_fen(fen) })
    }
}

/// 某个月按「类型 + 倍数」分组的加班汇总；调休（不计费）单独成组，倍数为 None。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OvertimeSummary {
    pub kind: OvertimeKind,
    pub multiplier: Option<Rate>,
    pub actual_minutes: i32,
    pub paid_minutes: i32,
    pub fee: Money,
    pub next_month_fee: Money,
}

impl OvertimeSummary {
    pub fn is_compensated(&self) -> bool {
        self.multiplier.is_none()
    }

    pub fn month(profile: &UserProfile, year: i32, month: i32) -> Result<Vec<OvertimeSummary>> {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
            return Err(ProjectionError::invalid("加班汇总月份不正确"));
        }
        let rules = profile.overtime_rules.clone().unwrap_or_else(OvertimeRules::standard);
        let overflow = || ProjectionError::invalid("加班汇总金额超出可计算范围");
        let mut groups: Vec<OvertimeSummary> = Vec::new();
        let mut total_fee: i64 = 0;
        for result in profile.overtime_results()? {
            let entry = &result.entry;
            if entry.date.year != year || entry.date.month != month {
                continue;
            }
            let multiplier =
                if entry.is_compensated { None } else { Some(entry.multiplier.unwrap_or(rules.multiplier(entry.kind))) };
            let index = match groups.iter().position(|g| g.kind == entry.kind && g.multiplier == multiplier) {
                Some(index) => index,
                None => {
                    groups.push(OvertimeSummary {
                        kind: entry.kind,
                        multiplier,
                        actual_minutes: 0,
                        paid_minutes: 0,
                        fee: Money::ZERO,
                        next_month_fee: Money::ZERO,
                    });
                    groups.len() - 1
                }
            };
            let group = &mut groups[index];
            group.actual_minutes += entry.minutes;
            group.paid_minutes += result.paid_minutes;
            let next = if entry.paid_next_month { result.fee.fen } else { 0 };
            group.fee = Money::from_fen(group.fee.fen.checked_add(result.fee.fen).ok_or_else(overflow)?);
            group.next_month_fee = Money::from_fen(group.next_month_fee.fen.checked_add(next).ok_or_else(overflow)?);
            total_fee = total_fee.checked_add(result.fee.fen).ok_or_else(overflow)?;
        }
        // 先按类型，再按倍数从低到高；调休排在同类型的最后
        groups.sort_by(|a, b| {
            a.kind.cmp(&b.kind).then_with(|| match (a.multiplier, b.multiplier) {
                (Some(l), Some(r)) => l.cmp(&r),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
        });
        Ok(groups)
    }
}

/// 今天这笔加班（已记录或实时估算）对发放月三种口径金额的影响。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OvertimeTodayImpact {
    pub work_date: CivilDate,
    pub gross: Money,
    pub net_cash: Money,
    pub net_with_housing_fund: Money,
}

impl OvertimeTodayImpact {
    pub fn amount(&self, basis: AmountBasis) -> Money {
        match basis {
            AmountBasis::Gross => self.gross,
            AmountBasis::NetCash => self.net_cash,
            AmountBasis::NetWithHousingFund => self.net_with_housing_fund,
        }
    }

    pub fn calculate(
        profile: &UserProfile,
        entry: &OvertimeEntry,
        fee: Money,
        recorded: bool,
        national: &NationalPolicy,
        city: &CityPolicy,
        leave_holidays: &HolidaysByYear,
    ) -> Result<OvertimeTodayImpact> {
        if fee < Money::ZERO {
            return Err(ProjectionError::invalid("加班费不能为负"));
        }
        let payment = entry.payment_month();
        let mut without =
            profile.year_input(payment.year, national, city, &YearInputOptions::default(), leave_holidays)?;
        let mut with = without.clone();
        if fee > Money::ZERO {
            if recorded {
                let matching: Vec<&PayrollAdjustment> =
                    without.adjustments.iter().filter(|a| a.id == entry.id).collect();
                let unchanged = matching.len() == 1
                    && matching[0].kind == AdjustmentKind::TaxableAddition
                    && matching[0].amount == fee
                    && matching[0].from_month == payment.month
                    && matching[0].to_month == payment.month;
                if !unchanged {
                    return Err(ProjectionError::invalid("加班记录或计算结果已变化，请核对"));
                }
                without.adjustments.retain(|a| a.id != entry.id);
            } else {
                with.adjustments.push(PayrollAdjustment {
                    id: entry.id,
                    name: "实时加班估算".into(),
                    kind: AdjustmentKind::TaxableAddition,
                    amount: fee,
                    from_month: payment.month,
                    to_month: payment.month,
                });
            }
        }
        let before = year_projection::project(&without, city, &national.tax_rules)?;
        let after = year_projection::project(&with, city, &national.tax_rules)?;
        let index = (payment.month - 1) as usize;
        let (Some(old), Some(new)) = (&before[index], &after[index]) else {
            return Err(ProjectionError::invalid("加班发放月没有工资推演"));
        };
        Ok(OvertimeTodayImpact {
            work_date: entry.date,
            gross: new.gross - old.gross,
            net_cash: new.net_cash - old.net_cash,
            net_with_housing_fund: new.net_with_housing_fund - old.net_with_housing_fund,
        })
    }
}

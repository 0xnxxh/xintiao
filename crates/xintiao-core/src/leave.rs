use std::collections::HashSet;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::city_policy::{CityPolicy, DatedAmount, PolicySource};
use crate::civil_date::CivilDate;
use crate::earnings_clock::WorkSchedule;
use crate::error::{ProjectionError, Result};
use crate::money::Money;
use crate::rate::Rate;
use crate::text::valid_name;
use crate::user_profile::UserProfile;
use crate::work_calendar::HolidaysByYear;

fn unit_interval(rate: Rate) -> bool {
    rate.value >= Decimal::ZERO && rate.value <= Decimal::ONE
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomLeaveType {
    pub id: Uuid,
    pub name: String,
    pub payment_rate: Rate,
}

impl CustomLeaveType {
    pub fn new(name: impl Into<String>, payment_rate: Rate) -> CustomLeaveType {
        CustomLeaveType { id: Uuid::new_v4(), name: name.into(), payment_rate }
    }

    pub fn validate(types: &[CustomLeaveType]) -> Result<()> {
        let mut ids = HashSet::new();
        let mut names: HashSet<String> = LeaveKind::BUILT_IN.iter().map(|k| k.label().to_lowercase()).collect();
        for t in types {
            let name = t.name.trim().to_lowercase();
            if !(valid_name(&t.name) && unit_interval(t.payment_rate) && ids.insert(t.id) && names.insert(name)) {
                return Err(ProjectionError::invalid(
                    "自定义请假类型名称须为 1 至 30 个字符且不能重复，支付比例须为 0% 至 100%",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SickLeaveTier {
    pub start_day: i32,
    pub payment_rate: Rate,
}

/// 病假工资的参考下限：当地最低工资的 80%。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SickPayMinimum {
    pub minimum_wage: DatedAmount,
    pub source: PolicySource,
    pub monthly_floor: Money,
    pub below_floor: bool,
}

impl SickPayMinimum {
    /// 该日期没有适用的最低工资数据时返回 None。
    pub fn assess(city: &CityPolicy, date: CivilDate, salary: Money, payment_rate: Rate) -> Result<Option<Self>> {
        if !(date.is_valid() && salary > Money::ZERO && unit_interval(payment_rate)) {
            return Err(ProjectionError::invalid("病假日期、月薪或支付比例不正确"));
        }
        let Some(minimum) = city.minimum_wage.iter().find(|m| m.covers(date)) else {
            return Ok(None);
        };
        let source = city
            .sources
            .get(&minimum.source)
            .filter(|_| minimum.amount > Money::ZERO)
            .ok_or_else(|| ProjectionError::invalid("最低工资政策数据或来源无效"))?;
        let floor = minimum.amount.times(Decimal::new(8, 1));
        Ok(Some(SickPayMinimum {
            minimum_wage: minimum.clone(),
            source: source.clone(),
            monthly_floor: floor,
            below_floor: salary.times(payment_rate.value) < floor,
        }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DayDivisor {
    Standard,
    ScheduledWorkdays,
}

impl DayDivisor {
    pub const ALL: [DayDivisor; 2] = [DayDivisor::Standard, DayDivisor::ScheduledWorkdays];
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaveRules {
    pub day_divisor: DayDivisor,
    pub personal_payment_rate: Rate,
    pub unpaid_payment_rate: Rate,
    pub sick_payment_rate: Rate,
    pub paid_payment_rate: Rate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sick_tiers: Option<Vec<SickLeaveTier>>,
}

impl LeaveRules {
    pub fn standard() -> LeaveRules {
        LeaveRules {
            day_divisor: DayDivisor::Standard,
            personal_payment_rate: Rate::new(Decimal::ZERO),
            unpaid_payment_rate: Rate::new(Decimal::ZERO),
            sick_payment_rate: Rate::new(Decimal::new(6, 1)),
            paid_payment_rate: Rate::new(Decimal::ONE),
            sick_tiers: None,
        }
    }

    /// 自定义请假类型的支付比例由该类型提供，对 `LeaveKind::Custom` 调用会 panic。
    pub fn payment_rate(&self, kind: LeaveKind) -> Rate {
        match kind {
            LeaveKind::Personal => self.personal_payment_rate,
            LeaveKind::Unpaid => self.unpaid_payment_rate,
            LeaveKind::Sick => self.sick_payment_rate,
            LeaveKind::Paid => self.paid_payment_rate,
            LeaveKind::Custom => panic!("自定义请假类型的支付比例由该类型提供"),
        }
    }

    pub fn validate(&self) -> Result<()> {
        let rates =
            [self.personal_payment_rate, self.unpaid_payment_rate, self.sick_payment_rate, self.paid_payment_rate];
        if !rates.into_iter().all(unit_interval) {
            return Err(ProjectionError::invalid("请假支付比例须在 0% 至 100% 之间"));
        }
        let mut previous_day = 1;
        for tier in self.sick_tiers.iter().flatten() {
            if !(tier.start_day > previous_day && unit_interval(tier.payment_rate)) {
                return Err(ProjectionError::invalid(
                    "病假分档起始天数须大于 1 且按顺序递增，支付比例须为 0% 至 100%",
                ));
            }
            previous_day = tier.start_day;
        }
        Ok(())
    }

    /// 连续病假第 N 天适用的支付比例；start 是这段病假的第一天。
    pub fn sick_payment_rate_on(&self, date: CivilDate, start: CivilDate) -> Result<Rate> {
        self.validate()?;
        if !(date.is_valid() && start.is_valid() && start <= date) {
            return Err(ProjectionError::invalid("病假起始日期须为有效日期，且不能晚于请假日期"));
        }
        let day = date.day_number() - start.day_number() + 1;
        Ok(self
            .sick_tiers
            .iter()
            .flatten()
            .rev()
            .find(|t| t.start_day <= day)
            .map_or(self.sick_payment_rate, |t| t.payment_rate))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LeaveKind {
    Personal,
    Unpaid,
    Sick,
    Paid,
    Custom,
}

impl LeaveKind {
    pub const ALL: [LeaveKind; 5] =
        [LeaveKind::Personal, LeaveKind::Unpaid, LeaveKind::Sick, LeaveKind::Paid, LeaveKind::Custom];
    pub const BUILT_IN: [LeaveKind; 4] = [LeaveKind::Personal, LeaveKind::Unpaid, LeaveKind::Sick, LeaveKind::Paid];

    pub fn label(self) -> &'static str {
        match self {
            LeaveKind::Personal => "事假",
            LeaveKind::Unpaid => "无薪假",
            LeaveKind::Sick => "病假",
            LeaveKind::Paid => "带薪假",
            LeaveKind::Custom => "自定义请假",
        }
    }

    /// 自定义请假类型的支付比例由该类型提供，对 `Custom` 调用会 panic。
    pub fn default_payment_rate(self) -> Rate {
        match self {
            LeaveKind::Personal | LeaveKind::Unpaid => Rate::new(Decimal::ZERO),
            LeaveKind::Sick => Rate::new(Decimal::new(6, 1)),
            LeaveKind::Paid => Rate::new(Decimal::ONE),
            LeaveKind::Custom => panic!("自定义请假类型的支付比例由该类型提供"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "LeaveDurationRepr", into = "LeaveDurationRepr")]
pub enum LeaveDuration {
    FullDay,
    HalfDay,
    Minutes(i32),
}

/// 档案文件里的写法，与原 macOS 版一致：`{"fullDay":{}}`、`{"minutes":{"_0":90}}`。
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum LeaveDurationRepr {
    FullDay {},
    HalfDay {},
    Minutes {
        #[serde(rename = "_0")]
        minutes: i32,
    },
}

impl From<LeaveDurationRepr> for LeaveDuration {
    fn from(repr: LeaveDurationRepr) -> Self {
        match repr {
            LeaveDurationRepr::FullDay {} => LeaveDuration::FullDay,
            LeaveDurationRepr::HalfDay {} => LeaveDuration::HalfDay,
            LeaveDurationRepr::Minutes { minutes } => LeaveDuration::Minutes(minutes),
        }
    }
}

impl From<LeaveDuration> for LeaveDurationRepr {
    fn from(duration: LeaveDuration) -> Self {
        match duration {
            LeaveDuration::FullDay => LeaveDurationRepr::FullDay {},
            LeaveDuration::HalfDay => LeaveDurationRepr::HalfDay {},
            LeaveDuration::Minutes(minutes) => LeaveDurationRepr::Minutes { minutes },
        }
    }
}

impl LeaveDuration {
    pub fn covers_whole_workday(self, paid_seconds_per_day: i32) -> bool {
        match self {
            LeaveDuration::FullDay => true,
            LeaveDuration::HalfDay => false,
            LeaveDuration::Minutes(minutes) => {
                paid_seconds_per_day > 0 && minutes >= (paid_seconds_per_day + 59) / 60
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaveEntry {
    pub id: Uuid,
    pub date: CivilDate,
    pub kind: LeaveKind,
    pub duration: LeaveDuration,
    pub payment_rate: Rate,
    #[serde(rename = "customTypeID", skip_serializing_if = "Option::is_none")]
    pub custom_type_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_type_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_sick_monthly_pay: Option<Money>,
}

impl LeaveEntry {
    pub fn new(date: CivilDate, kind: LeaveKind, duration: LeaveDuration, payment_rate: Rate) -> LeaveEntry {
        LeaveEntry {
            id: Uuid::new_v4(),
            date,
            kind,
            duration,
            payment_rate,
            custom_type_id: None,
            custom_type_name: None,
            minimum_sick_monthly_pay: None,
        }
    }

    pub fn display_name(&self) -> &str {
        match (&self.kind, &self.custom_type_name) {
            (LeaveKind::Custom, Some(name)) => name,
            _ => self.kind.label(),
        }
    }

    pub(crate) fn calculate(
        &self,
        salary: Money,
        schedule: &WorkSchedule,
        divisor: Decimal,
        holidays_missing: bool,
    ) -> Result<LeaveResult> {
        let paid_seconds = schedule.paid_seconds_per_day();
        if !(self.date.is_valid()
            && salary > Money::ZERO
            && divisor > Decimal::ZERO
            && unit_interval(self.payment_rate)
            && (1..=86_400).contains(&paid_seconds))
        {
            return Err(ProjectionError::invalid("请假日期、月薪、支付比例或每日带薪时长不正确"));
        }
        if self.kind == LeaveKind::Custom {
            let named = self.custom_type_name.as_deref().is_some_and(valid_name);
            if self.custom_type_id.is_none() || !named {
                return Err(ProjectionError::invalid("自定义请假记录缺少有效的类型名称或标识"));
            }
        } else if self.custom_type_id.is_some() || self.custom_type_name.is_some() {
            return Err(ProjectionError::invalid("非自定义请假记录不能包含自定义类型"));
        }
        if let Some(floor) = self.minimum_sick_monthly_pay
            && (self.kind != LeaveKind::Sick || floor <= Money::ZERO)
        {
            return Err(ProjectionError::invalid("病假参考下限须为正金额，且只能用于病假"));
        }
        let days = match self.duration {
            LeaveDuration::FullDay => Decimal::ONE,
            LeaveDuration::HalfDay => Decimal::new(5, 1),
            LeaveDuration::Minutes(minutes) => {
                if !((60..=1440).contains(&minutes) && minutes % 60 == 0 && minutes * 60 <= paid_seconds) {
                    return Err(ProjectionError::invalid("请假时长须按整小时填写，且不超过每日带薪时长"));
                }
                Decimal::from(minutes * 60) / Decimal::from(paid_seconds)
            }
        };
        let salary_fen = Decimal::from(salary.fen);
        let unpaid_share = Decimal::ONE - self.payment_rate.value;
        let out_of_range = || ProjectionError::invalid("请假扣款超出可计算范围");
        let amount = match self.minimum_sick_monthly_pay {
            Some(floor) => {
                let monthly_deduction = salary_fen
                    .checked_mul(unpaid_share)
                    .ok_or_else(out_of_range)?
                    .min((salary_fen - Decimal::from(floor.fen)).max(Decimal::ZERO));
                (monthly_deduction / divisor).checked_mul(days)
            }
            None => (salary_fen / divisor).checked_mul(days).and_then(|v| v.checked_mul(unpaid_share)),
        }
        .ok_or_else(out_of_range)?;
        let rounded = amount.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
        let fen = rounded.to_i64().filter(|fen| *fen >= 0).ok_or_else(out_of_range)?;
        Ok(LeaveResult { entry: self.clone(), days, divisor, holidays_missing, deduction: Money::from_fen(fen) })
    }
}

/// 日历上某一天的税前估算：日薪减去当天的请假扣款，不为负。
pub fn calendar_day_gross(base_salary: Money, day_divisor: Decimal, leave_deduction: Money) -> Option<Decimal> {
    if day_divisor <= Decimal::ZERO {
        return None;
    }
    Some((base_salary.decimal() / day_divisor - leave_deduction.decimal()).max(Decimal::ZERO))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaveResult {
    pub entry: LeaveEntry,
    pub days: Decimal,
    pub divisor: Decimal,
    pub holidays_missing: bool,
    pub deduction: Money,
}

/// 批量请假：把一段日期展开成逐日记录，并在写入档案前整体校验。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaveBatch {
    pub entries: Vec<LeaveEntry>,
    pub skipped_dates: Vec<CivilDate>,
    pub missing_holiday_years: Vec<i32>,
}

#[derive(Debug, Clone)]
pub struct LeaveBatchRequest<'a> {
    pub start: CivilDate,
    pub end: CivilDate,
    pub kind: LeaveKind,
    pub duration: LeaveDuration,
    pub payment_rate: Rate,
    pub include_rest_days: bool,
    pub custom_type: Option<&'a CustomLeaveType>,
    pub sick_leave_start: Option<CivilDate>,
    pub minimum_sick_pay_city: Option<&'a CityPolicy>,
}

impl LeaveBatch {
    pub fn prepare(
        profile: &UserProfile,
        request: &LeaveBatchRequest<'_>,
        holidays_by_year: &HolidaysByYear,
    ) -> Result<LeaveBatch> {
        let LeaveBatchRequest { start, end, kind, duration, payment_rate, include_rest_days, .. } = *request;
        let rules = profile.leave_rules.clone().unwrap_or_else(LeaveRules::standard);
        if kind == LeaveKind::Custom {
            let known =
                request.custom_type.is_some_and(|t| profile.custom_leave_types.iter().flatten().any(|c| c == t));
            if !known {
                return Err(ProjectionError::invalid("自定义请假类型已变化，请重新选择"));
            }
        } else if request.custom_type.is_some() {
            return Err(ProjectionError::invalid("请选择与请假类型一致的规则"));
        }
        if !(start.is_valid() && end.is_valid() && start <= end) {
            return Err(ProjectionError::invalid("请填写有效的开始和结束日期，结束日期不能早于开始日期"));
        }
        if let Some(sick_start) = request.sick_leave_start {
            if kind != LeaveKind::Sick {
                return Err(ProjectionError::invalid("病假分档仅适用于病假"));
            }
            rules.sick_payment_rate_on(start, sick_start)?;
        }
        if let Some(city) = request.minimum_sick_pay_city
            && (kind != LeaveKind::Sick || city.id != profile.city_id)
        {
            return Err(ProjectionError::invalid("病假参考下限仅适用于当前城市的病假"));
        }
        let length = end.day_number() - start.day_number() + 1;
        if length > 366 {
            return Err(ProjectionError::invalid("批量请假的日期范围不能超过 366 天"));
        }

        let mut dates = Vec::new();
        let mut skipped = Vec::new();
        for offset in 0..length {
            let date = start.adding_days(offset);
            let calendar = profile.work_calendar(holidays_by_year.get(&date.year).cloned().unwrap_or_default());
            if include_rest_days || calendar.is_workday(date) {
                dates.push(date);
            } else {
                skipped.push(date);
            }
        }
        if dates.is_empty() {
            return Err(ProjectionError::invalid("所选范围内没有需要记录的日期"));
        }
        let existing: HashSet<CivilDate> = profile.leave_entries.iter().flatten().map(|e| e.date).collect();
        let conflicts: Vec<CivilDate> = dates.iter().copied().filter(|d| existing.contains(d)).collect();
        if !conflicts.is_empty() {
            let examples: Vec<String> = conflicts.iter().take(3).map(CivilDate::to_string).collect();
            return Err(ProjectionError::invalid(format!(
                "{}{}已有请假记录；请调整范围或逐日编辑",
                examples.join("、"),
                if conflicts.len() > 3 { "等" } else { "" }
            )));
        }

        let mut entries = Vec::with_capacity(dates.len());
        for date in dates {
            let rate = match request.sick_leave_start {
                Some(sick_start) => rules.sick_payment_rate_on(date, sick_start)?,
                None => payment_rate,
            };
            let floor = match request.minimum_sick_pay_city {
                Some(city) => {
                    let salary = profile.salary_on(date);
                    let guidance = SickPayMinimum::assess(city, date, salary, rate)?.ok_or_else(|| {
                        ProjectionError::invalid(format!("{date} 缺少适用的最低工资数据，无法应用参考下限"))
                    })?;
                    if guidance.monthly_floor > salary {
                        return Err(ProjectionError::invalid(format!(
                            "{date} 的参考下限高于月薪，无法仅通过减少请假扣款达到下限"
                        )));
                    }
                    Some(guidance.monthly_floor)
                }
                None => None,
            };
            entries.push(LeaveEntry {
                id: Uuid::new_v4(),
                date,
                kind,
                duration,
                payment_rate: rate,
                custom_type_id: request.custom_type.map(|t| t.id),
                custom_type_name: request.custom_type.map(|t| t.name.clone()),
                minimum_sick_monthly_pay: floor,
            });
        }
        let mut candidate = profile.clone();
        candidate.leave_entries.get_or_insert_default().extend(entries.iter().cloned());
        candidate.leave_results(holidays_by_year)?;

        let needs_holidays =
            profile.follows_holidays && (!include_rest_days || rules.day_divisor == DayDivisor::ScheduledWorkdays);
        let missing = if needs_holidays {
            (start.year..=end.year).filter(|y| !holidays_by_year.contains_key(y)).collect()
        } else {
            Vec::new()
        };
        Ok(LeaveBatch { entries, skipped_dates: skipped, missing_holiday_years: missing })
    }
}

use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::bonus::MAXIMUM_AMOUNT;
use crate::civil_date::CivilDate;
use crate::error::{ProjectionError, Result};
use crate::money::Money;
use crate::text::has_control_characters;
use crate::user_profile::UserProfile;
use crate::work_calendar::{HolidayKind, HolidaysByYear};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AllowanceCategory {
    OneTime,
    Recurring,
    PerDay,
    Meal,
    Transport,
    Communication,
    Travel,
    Housing,
    Other,
}

impl AllowanceCategory {
    pub const ALL: [AllowanceCategory; 9] = [
        AllowanceCategory::OneTime,
        AllowanceCategory::Recurring,
        AllowanceCategory::PerDay,
        AllowanceCategory::Meal,
        AllowanceCategory::Transport,
        AllowanceCategory::Communication,
        AllowanceCategory::Travel,
        AllowanceCategory::Housing,
        AllowanceCategory::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AllowanceCategory::Meal => "餐补",
            AllowanceCategory::Transport => "车补",
            AllowanceCategory::Communication => "通信补贴",
            AllowanceCategory::Travel => "出差补贴",
            AllowanceCategory::Housing => "住房补贴",
            AllowanceCategory::OneTime => "一次性",
            AllowanceCategory::Recurring => "周期性",
            AllowanceCategory::PerDay => "按实际天数",
            AllowanceCategory::Other => "其他补贴",
        }
    }

    /// 新建时预选的计算方式和计税属性，用户可逐条修改。
    pub fn default_mode(self) -> AllowanceMode {
        match self {
            AllowanceCategory::Meal | AllowanceCategory::Transport => AllowanceMode::PerAttendedWorkday,
            AllowanceCategory::Travel | AllowanceCategory::PerDay => AllowanceMode::PerTripDay,
            AllowanceCategory::Communication
            | AllowanceCategory::Housing
            | AllowanceCategory::Other
            | AllowanceCategory::Recurring => AllowanceMode::Monthly,
            AllowanceCategory::OneTime => AllowanceMode::ByMonth,
        }
    }

    pub fn default_taxable(self) -> bool {
        self != AllowanceCategory::Travel
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AllowanceMode {
    Monthly,
    PerAttendedWorkday,
    PerTripDay,
    ByMonth,
}

impl AllowanceMode {
    pub const ALL: [AllowanceMode; 4] =
        [AllowanceMode::Monthly, AllowanceMode::PerAttendedWorkday, AllowanceMode::PerTripDay, AllowanceMode::ByMonth];

    pub fn label(self) -> &'static str {
        match self {
            AllowanceMode::Monthly => "每月固定金额",
            AllowanceMode::PerAttendedWorkday => "按出勤工作日",
            AllowanceMode::PerTripDay => "按出差天数",
            AllowanceMode::ByMonth => "逐月填写金额",
        }
    }
}

/// 周期性补贴的发放间隔，档案里写成月数（1、3、6、12）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AllowancePeriod {
    Monthly,
    Quarterly,
    HalfYearly,
    Yearly,
}

impl AllowancePeriod {
    pub const ALL: [AllowancePeriod; 4] =
        [AllowancePeriod::Monthly, AllowancePeriod::Quarterly, AllowancePeriod::HalfYearly, AllowancePeriod::Yearly];

    pub fn months(self) -> i32 {
        match self {
            AllowancePeriod::Monthly => 1,
            AllowancePeriod::Quarterly => 3,
            AllowancePeriod::HalfYearly => 6,
            AllowancePeriod::Yearly => 12,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AllowancePeriod::Monthly => "每月",
            AllowancePeriod::Quarterly => "每季度",
            AllowancePeriod::HalfYearly => "每半年",
            AllowancePeriod::Yearly => "每年",
        }
    }
}

impl Serialize for AllowancePeriod {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_i32(self.months())
    }
}

impl<'de> Deserialize<'de> for AllowancePeriod {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let months = i32::deserialize(deserializer)?;
        AllowancePeriod::ALL
            .into_iter()
            .find(|p| p.months() == months)
            .ok_or_else(|| serde::de::Error::custom(format!("补贴周期不正确：{months}")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonthAmount {
    pub year: i32,
    pub month: i32,
    pub amount: Money,
}

/// 补贴（规格 3.2）：每月固定、按出勤工作日、按出差天数或逐月填写。计税属性由用户确认。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Allowance {
    pub id: Uuid,
    pub name: String,
    pub category: AllowanceCategory,
    pub mode: AllowanceMode,
    /// true：计入税前收入并计税；false：不计税，直接加到到手现金
    pub taxable: bool,
    /// 每月固定金额，或按日计时的每日标准；逐月填写时为 None
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<Money>,
    /// 仅逐月填写时使用
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month_amounts: Option<Vec<MonthAmount>>,
    /// 每年生效的起止月份（含）；逐月填写时不使用
    pub from_month: i32,
    pub to_month: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_weekends: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_holidays: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period: Option<AllowancePeriod>,
}

impl Allowance {
    /// 全年生效、没有金额的补贴；金额和其余字段按需直接赋值。
    pub fn new(name: impl Into<String>, category: AllowanceCategory, mode: AllowanceMode, taxable: bool) -> Self {
        Allowance {
            id: Uuid::new_v4(),
            name: name.into(),
            category,
            mode,
            taxable,
            amount: None,
            month_amounts: None,
            from_month: 1,
            to_month: 12,
            exclude_weekends: None,
            exclude_holidays: None,
            period: None,
        }
    }

    /// 界面分组：一次性、周期性或按实际天数。
    pub fn group(&self) -> AllowanceCategory {
        match self.category {
            AllowanceCategory::OneTime | AllowanceCategory::Recurring | AllowanceCategory::PerDay => self.category,
            _ => {
                if matches!(self.mode, AllowanceMode::PerAttendedWorkday | AllowanceMode::PerTripDay) {
                    AllowanceCategory::PerDay
                } else {
                    AllowanceCategory::Recurring
                }
            }
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let trimmed = self.name.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 30 || has_control_characters(&self.name) {
            return Err(ProjectionError::invalid("补贴名称须为 1 至 30 个字符"));
        }
        if !(1..=12).contains(&self.from_month) || !(self.from_month..=12).contains(&self.to_month) {
            return Err(ProjectionError::invalid(format!("补贴「{trimmed}」的起止月份不正确")));
        }
        if self.category == AllowanceCategory::OneTime && self.mode != AllowanceMode::ByMonth {
            return Err(ProjectionError::invalid(format!("一次性补贴「{trimmed}」须逐月填写，避免每年重复")));
        }
        if self.category == AllowanceCategory::PerDay
            && !matches!(self.mode, AllowanceMode::PerAttendedWorkday | AllowanceMode::PerTripDay)
        {
            return Err(ProjectionError::invalid(format!(
                "按实际天数的补贴「{trimmed}」须选择出勤工作日或出差天数"
            )));
        }
        if self.category == AllowanceCategory::Recurring
            && !matches!(self.mode, AllowanceMode::Monthly | AllowanceMode::ByMonth)
        {
            return Err(ProjectionError::invalid(format!("周期性补贴「{trimmed}」须选择每月固定或逐月填写")));
        }
        let in_range = |amount: Money| amount > Money::ZERO && amount <= MAXIMUM_AMOUNT;
        match self.mode {
            AllowanceMode::Monthly | AllowanceMode::PerAttendedWorkday | AllowanceMode::PerTripDay => {
                let no_month_amounts = self.month_amounts.as_ref().is_none_or(Vec::is_empty);
                if !(self.amount.is_some_and(in_range) && no_month_amounts) {
                    return Err(ProjectionError::invalid(format!(
                        "补贴「{trimmed}」须填写大于 0 且不超过 1 亿元的金额"
                    )));
                }
            }
            AllowanceMode::ByMonth => {
                let items = self.month_amounts.as_deref().unwrap_or(&[]);
                let months: HashSet<(i32, i32)> = items.iter().map(|i| (i.year, i.month)).collect();
                let ok = self.amount.is_none()
                    && !items.is_empty()
                    && months.len() == items.len()
                    && items
                        .iter()
                        .all(|i| (1..=9999).contains(&i.year) && (1..=12).contains(&i.month) && in_range(i.amount));
                if !ok {
                    return Err(ProjectionError::invalid(format!(
                        "补贴「{trimmed}」的逐月金额须大于 0 且不超过 1 亿元，月份不能重复"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// 某项补贴在某个月的计算结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowanceResult {
    pub allowance: Allowance,
    pub month: i32,
    /// 按日计时的计入天数；其他方式为 None
    pub days: Option<i32>,
    pub amount: Money,
    /// 出勤工作日因缺少节假日数据而按工作制估算
    pub holidays_missing: bool,
    pub eligible_trip_dates: Option<BTreeSet<CivilDate>>,
}

impl AllowanceResult {
    pub fn id(&self) -> String {
        format!("{}-{}", self.allowance.id, self.month)
    }
}

impl UserProfile {
    pub fn mark_business_trip(&self, start: CivilDate, end: CivilDate) -> Result<UserProfile> {
        if !(start.is_valid() && end.is_valid() && start <= end && end.day_number() - start.day_number() <= 3659) {
            return Err(ProjectionError::invalid("出差日期不正确，时段不能超过 3660 天"));
        }
        let mut updated = self.clone();
        let dates = updated.business_trip_dates.get_or_insert_default();
        for day in start.day_number()..=end.day_number() {
            dates.insert(CivilDate::from_day_number(day));
        }
        Ok(updated)
    }

    /// 当年各月的补贴。出勤工作日 = 计划工作日 − 全天请假的工作日；请假始终计入，
    /// 所以不含请假的基准推演里补贴也已按出勤减少。
    pub fn allowance_results(
        &self,
        year: i32,
        first_month: i32,
        holidays_by_year: &HolidaysByYear,
    ) -> Result<Vec<AllowanceResult>> {
        let allowances = self.allowances.as_deref().unwrap_or(&[]);
        let no_trips = BTreeSet::new();
        let trips = self.business_trip_dates.as_ref().unwrap_or(&no_trips);
        if !trips.iter().all(CivilDate::is_valid) {
            return Err(ProjectionError::invalid("出差日期不正确"));
        }
        if allowances.iter().map(|a| a.id).collect::<HashSet<_>>().len() != allowances.len() {
            return Err(ProjectionError::invalid("补贴标识不能重复"));
        }
        if !(1..=9999).contains(&year) || !(1..=12).contains(&first_month) {
            return Err(ProjectionError::invalid("补贴计算的年份或入职月份不正确"));
        }
        let year_holidays = holidays_by_year.get(&year);
        let calendar = self.work_calendar(year_holidays.cloned().unwrap_or_default());
        let holidays_missing = self.follows_holidays && year_holidays.is_none();
        let paid_seconds = self.schedule.paid_seconds_per_day();
        let full_day_leave: HashSet<CivilDate> = self
            .leave_entries
            .iter()
            .flatten()
            .filter(|e| e.duration.covers_whole_workday(paid_seconds))
            .map(|e| e.date)
            .collect();
        let mut results = Vec::new();
        for allowance in allowances {
            allowance.validate()?;
            if allowance.mode == AllowanceMode::ByMonth {
                for item in allowance.month_amounts.iter().flatten() {
                    if let Some(start_year) = self.start_year
                        && (item.year < start_year || (item.year == start_year && item.month < self.start_month))
                    {
                        return Err(ProjectionError::invalid(format!(
                            "补贴「{}」的月份不能早于入职月份",
                            allowance.name
                        )));
                    }
                    if item.year == year && item.month >= first_month {
                        results.push(AllowanceResult {
                            allowance: allowance.clone(),
                            month: item.month,
                            days: None,
                            amount: item.amount,
                            holidays_missing: false,
                            eligible_trip_dates: None,
                        });
                    }
                }
                continue;
            }
            let Some(rate) = allowance.amount else { continue };
            for month in first_month.max(allowance.from_month)..=allowance.to_month {
                match allowance.mode {
                    AllowanceMode::Monthly => {
                        let period = allowance.period.unwrap_or(AllowancePeriod::Monthly).months();
                        if (month - allowance.from_month) % period != 0 {
                            continue;
                        }
                        results.push(AllowanceResult {
                            allowance: allowance.clone(),
                            month,
                            days: None,
                            amount: rate,
                            holidays_missing: false,
                            eligible_trip_dates: None,
                        });
                    }
                    AllowanceMode::PerAttendedWorkday => {
                        let days =
                            calendar.workdays(year, month).iter().filter(|d| !full_day_leave.contains(d)).count() as i32;
                        if days > 0 {
                            results.push(AllowanceResult {
                                allowance: allowance.clone(),
                                month,
                                days: Some(days),
                                amount: Money::from_fen(rate.fen * i64::from(days)),
                                holidays_missing,
                                eligible_trip_dates: None,
                            });
                        }
                    }
                    AllowanceMode::PerTripDay => {
                        let month_trips: Vec<CivilDate> =
                            trips.iter().copied().filter(|d| d.year == year && d.month == month).collect();
                        let eligible: BTreeSet<CivilDate> = month_trips
                            .iter()
                            .copied()
                            .filter(|date| {
                                let holiday = year_holidays.and_then(|h| h.get(date));
                                let rest_holiday =
                                    matches!(holiday, Some(HolidayKind::Statutory | HolidayKind::AdjustedRest));
                                !(allowance.exclude_weekends == Some(true) && date.weekday() >= 6)
                                    && !(allowance.exclude_holidays == Some(true) && rest_holiday)
                            })
                            .collect();
                        if !month_trips.is_empty() {
                            let days = eligible.len() as i32;
                            results.push(AllowanceResult {
                                allowance: allowance.clone(),
                                month,
                                days: Some(days),
                                amount: Money::from_fen(rate.fen * i64::from(days)),
                                holidays_missing: allowance.exclude_holidays == Some(true) && year_holidays.is_none(),
                                eligible_trip_dates: Some(eligible),
                            });
                        }
                    }
                    AllowanceMode::ByMonth => {}
                }
            }
        }
        Ok(results)
    }
}

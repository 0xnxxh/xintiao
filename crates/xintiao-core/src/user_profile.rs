use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::allowance::{Allowance, AllowanceMode};
use crate::bonus::{BonusEntry, BonusMethod, BonusResult, MAXIMUM_AMOUNT};
use crate::city_policy::CityPolicy;
use crate::civil_date::CivilDate;
use crate::contributions::{InsuranceSettings, ItemOverride};
use crate::earnings_clock::WorkSchedule;
use crate::equity_grant::EquityGrant;
use crate::error::{ProjectionError, Result};
use crate::espp::EsppPlan;
use crate::leave::{CustomLeaveType, DayDivisor, LeaveEntry, LeaveResult, LeaveRules};
use crate::money::Money;
use crate::national_policy::NationalPolicy;
use crate::overtime::{OvertimeEntry, OvertimeResult, OvertimeRules};
use crate::payday::PaydayAdjustment;
use crate::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
use crate::special_deductions::SpecialDeductionEntry;
use crate::time_clock::{ClockEntry, ClockUndo};
use crate::work_calendar::{Holidays, HolidaysByYear, WeekPattern, WorkCalendar};
use crate::year_projection::{MonthChange, MonthResult, YearInput};

/// 看板口径（规格第 2 节）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AmountBasis {
    Gross,
    NetCash,
    NetWithHousingFund,
}

impl AmountBasis {
    pub const ALL: [AmountBasis; 3] = [AmountBasis::Gross, AmountBasis::NetCash, AmountBasis::NetWithHousingFund];
}

impl MonthResult {
    pub fn amount(&self, basis: AmountBasis) -> Money {
        match basis {
            AmountBasis::Gross => self.gross,
            AmountBasis::NetCash => self.net_cash,
            AmountBasis::NetWithHousingFund => self.net_with_housing_fund,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SalaryChange {
    pub year: i32,
    pub month: i32,
    pub salary: Money,
}

/// 用户填写的全部信息。只存在本机。字段名和写法与原 macOS 版的档案文件一致。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserProfile {
    #[serde(rename = "cityID")]
    pub city_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_city_policy: Option<crate::custom_city::CustomCityPolicy>,
    pub monthly_salary: Money,
    /// 当年在本单位开始任职的月份
    pub start_month: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_annual_review_year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub salary_changes: Option<Vec<SalaryChange>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payroll_adjustments: Option<Vec<PayrollAdjustment>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowances: Option<Vec<Allowance>>,
    /// 出差日期；按出差天数计的补贴使用
    #[serde(skip_serializing_if = "Option::is_none")]
    pub business_trip_dates: Option<BTreeSet<CivilDate>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub espp_plans: Option<Vec<EsppPlan>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equity_grants: Option<Vec<EquityGrant>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overtime_entries: Option<Vec<OvertimeEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overtime_rules: Option<OvertimeRules>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leave_entries: Option<Vec<LeaveEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leave_rules: Option<LeaveRules>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_leave_types: Option<Vec<CustomLeaveType>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bonus_entries: Option<Vec<BonusEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_recording_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_unlock_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_unlock_clock_in_date: Option<CivilDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_earnings_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_auto_overtime_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_entries: Option<Vec<ClockEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_undo: Option<ClockUndo>,
    /// 社保、公积金申报基数；None 表示按月薪
    #[serde(skip_serializing_if = "Option::is_none")]
    pub social_base: Option<Money>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub housing_base: Option<Money>,
    pub insurance_overrides: BTreeMap<String, ItemOverride>,
    pub insurance_choices: BTreeMap<String, String>,
    pub enabled_optional_items: BTreeSet<String>,
    pub special_deductions: Vec<SpecialDeductionEntry>,
    pub schedule: WorkSchedule,
    pub week_pattern: WeekPattern,
    pub follows_holidays: bool,
    /// 单日调整：true 改为上班，false 改为休息
    #[serde(with = "crate::pair_map")]
    pub day_overrides: BTreeMap<CivilDate, bool>,
    pub payday: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payday_adjustment: Option<PaydayAdjustment>,
}

/// `UserProfile::year_input` 里各类记录是否计入。默认全部计入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct YearInputOptions {
    pub include_overtime: bool,
    pub include_leave: bool,
    pub include_bonuses: bool,
    pub include_equity_vests: bool,
    pub include_trip_allowances: bool,
}

impl Default for YearInputOptions {
    fn default() -> Self {
        YearInputOptions {
            include_overtime: true,
            include_leave: true,
            include_bonuses: true,
            include_equity_vests: true,
            include_trip_allowances: true,
        }
    }
}

fn change_order(a: &SalaryChange, b: &SalaryChange) -> std::cmp::Ordering {
    (a.year, a.month).cmp(&(b.year, b.month))
}

impl UserProfile {
    pub fn new(city_id: impl Into<String>, monthly_salary: Money) -> UserProfile {
        UserProfile {
            city_id: city_id.into(),
            custom_city_policy: None,
            monthly_salary,
            start_month: 1,
            start_year: None,
            last_annual_review_year: None,
            salary_changes: None,
            payroll_adjustments: None,
            allowances: None,
            business_trip_dates: None,
            espp_plans: None,
            equity_grants: None,
            overtime_entries: None,
            overtime_rules: None,
            leave_entries: None,
            leave_rules: None,
            custom_leave_types: None,
            bonus_entries: None,
            clock_recording_enabled: None,
            clock_unlock_enabled: None,
            last_unlock_clock_in_date: None,
            clock_earnings_enabled: None,
            clock_auto_overtime_enabled: None,
            clock_entries: None,
            clock_undo: None,
            social_base: None,
            housing_base: None,
            insurance_overrides: BTreeMap::new(),
            insurance_choices: BTreeMap::new(),
            enabled_optional_items: BTreeSet::new(),
            special_deductions: Vec::new(),
            schedule: WorkSchedule::STANDARD,
            week_pattern: WeekPattern::DoubleRest,
            follows_holidays: true,
            day_overrides: BTreeMap::new(),
            payday: 10,
            payday_adjustment: None,
        }
    }

    pub fn insurance_settings(&self) -> InsuranceSettings {
        self.insurance_settings_for(self.monthly_salary)
    }

    fn insurance_settings_for(&self, salary: Money) -> InsuranceSettings {
        InsuranceSettings {
            social_base: self.social_base.unwrap_or(salary),
            housing_base: self.housing_base.unwrap_or(salary),
            overrides: self.insurance_overrides.clone(),
            choices: self.insurance_choices.clone(),
            enabled_optional: self.enabled_optional_items.clone(),
        }
    }

    pub fn needs_annual_review(&self, year: i32) -> bool {
        (1..=9999).contains(&year) && self.last_annual_review_year.is_none_or(|last| year > last)
    }

    pub fn confirm_annual_review(&self, year: i32) -> Result<UserProfile> {
        if !((1..=9999).contains(&year) && self.last_annual_review_year.is_none_or(|last| year >= last)) {
            return Err(ProjectionError::invalid("确认年份无效或早于已确认年份"));
        }
        let mut updated = self.clone();
        updated.last_annual_review_year = Some(year);
        Ok(updated)
    }

    /// 某天适用的月薪：该月及之前最近一次调薪，没有则为初始月薪。
    pub fn salary_on(&self, date: CivilDate) -> Money {
        let mut latest: Option<&SalaryChange> = None;
        for change in self.salary_changes.iter().flatten() {
            if (change.year, change.month) <= (date.year, date.month)
                && latest.is_none_or(|l| change_order(change, l).is_gt())
            {
                latest = Some(change);
            }
        }
        latest.map_or(self.monthly_salary, |c| c.salary)
    }

    /// 某年的首个任职月份：入职年份之后的年份从 1 月算起。
    fn first_month(&self, year: i32) -> i32 {
        match self.start_year {
            Some(start_year) if year > start_year => 1,
            _ => self.start_month,
        }
    }

    fn before_start(&self, year: i32, month: i32) -> bool {
        self.start_year.is_some_and(|start_year| year < start_year) || month < self.first_month(year)
    }

    pub fn overtime_results(&self) -> Result<Vec<OvertimeResult>> {
        let rules = self.overtime_rules.clone().unwrap_or_else(OvertimeRules::standard);
        rules.validate()?;
        let mut used_by_month: HashMap<(i32, i32), i32> = HashMap::new();
        let mut dates = HashSet::new();
        let mut results = Vec::new();
        let mut entries: Vec<&OvertimeEntry> = self.overtime_entries.iter().flatten().collect();
        entries.sort_by_key(|e| e.date);
        for entry in entries {
            if !dates.insert(entry.date) {
                return Err(ProjectionError::invalid("同一天不能有多条加班记录"));
            }
            if self.before_start(entry.date.year, entry.date.month) {
                return Err(ProjectionError::invalid("加班日期不能早于入职月份"));
            }
            if self.start_year.is_none()
                && self.start_month > 1
                && entry.date.month == 12
                && entry.paid_next_month
                && !entry.is_compensated
            {
                return Err(ProjectionError::invalid("请先在设置中确认入职年份，再记录次年发放的加班费"));
            }
            let work_month = (entry.date.year, entry.date.month);
            let used = used_by_month.get(&work_month).copied().unwrap_or(0);
            let remaining = rules.monthly_cap_minutes.map(|cap| (cap - used).max(0));
            let result = entry.calculate(self.salary_on(entry.date), &rules, remaining)?;
            used_by_month.insert(work_month, used + result.paid_minutes);
            results.push(result);
        }
        Ok(results)
    }

    pub fn leave_results(&self, holidays_by_year: &HolidaysByYear) -> Result<Vec<LeaveResult>> {
        let rules = self.leave_rules.clone().unwrap_or_else(LeaveRules::standard);
        rules.validate()?;
        CustomLeaveType::validate(self.custom_leave_types.as_deref().unwrap_or(&[]))?;
        let mut dates = HashSet::new();
        let mut ids = HashSet::new();
        let mut entries: Vec<&LeaveEntry> = self.leave_entries.iter().flatten().collect();
        entries.sort_by_key(|e| e.date);
        let mut results = Vec::with_capacity(entries.len());
        for entry in entries {
            if !(dates.insert(entry.date) && ids.insert(entry.id)) {
                return Err(ProjectionError::invalid("同一天不能有多条请假记录，记录标识不能重复"));
            }
            if self.before_start(entry.date.year, entry.date.month) {
                return Err(ProjectionError::invalid("请假日期不能早于入职月份"));
            }
            if !entry.date.is_valid() {
                return Err(ProjectionError::invalid("请假日期不正确"));
            }
            let year_holidays = holidays_by_year.get(&entry.date.year);
            let missing =
                rules.day_divisor == DayDivisor::ScheduledWorkdays && self.follows_holidays && year_holidays.is_none();
            let divisor = match rules.day_divisor {
                DayDivisor::Standard => Decimal::new(2175, 2),
                DayDivisor::ScheduledWorkdays => {
                    let calendar = self.work_calendar(year_holidays.cloned().unwrap_or_default());
                    let days = calendar.workdays(entry.date.year, entry.date.month).len();
                    if days == 0 {
                        return Err(ProjectionError::invalid(format!(
                            "{} 年 {} 月没有计划工作日，无法计算请假扣款",
                            entry.date.year, entry.date.month
                        )));
                    }
                    Decimal::from(days as i64)
                }
            };
            results.push(entry.calculate(self.salary_on(entry.date), &self.schedule, divisor, missing)?);
        }
        Ok(results)
    }

    pub fn bonus_results(&self, year: i32, national: &NationalPolicy) -> Result<Vec<BonusResult>> {
        let entries = self.bonus_entries.as_deref().unwrap_or(&[]);
        let mut ids = HashSet::new();
        let mut separate_years = HashSet::new();
        for entry in entries {
            let ok = ids.insert(entry.id)
                && (1..=9999).contains(&entry.year)
                && (1..=12).contains(&entry.month)
                && !entry.name.trim().is_empty()
                && entry.amount > Money::ZERO
                && entry.amount <= MAXIMUM_AMOUNT;
            if !ok {
                return Err(ProjectionError::invalid("奖金名称、金额、发放日期或标识不正确"));
            }
            if self.before_start(entry.year, entry.month) {
                return Err(ProjectionError::invalid("奖金发放月份不能早于入职月份"));
            }
            if entry.method == BonusMethod::Separate && !separate_years.insert(entry.year) {
                return Err(ProjectionError::invalid("同一年只能有一笔奖金选择单独计税"));
            }
        }
        entries
            .iter()
            .filter(|e| e.year == year)
            .map(|entry| {
                if entry.method != BonusMethod::Separate {
                    return Ok(BonusResult { entry: entry.clone(), separate_tax: Money::ZERO });
                }
                let policy = national
                    .bonus_policy
                    .as_ref()
                    .ok_or_else(|| ProjectionError::invalid("当前全国政策数据未包含奖金单独计税规则"))?;
                if !policy.covers(CivilDate::new(entry.year, entry.month, 1)) {
                    return Err(ProjectionError::invalid("奖金发放月份不在单独计税政策的已核实有效期内"));
                }
                Ok(BonusResult { entry: entry.clone(), separate_tax: policy.tax(entry.amount)? })
            })
            .collect()
    }

    /// 把档案换算成某一年的推演输入。`leave_holidays` 用于请假除数和按出勤、出差计的补贴。
    pub fn year_input(
        &self,
        year: i32,
        national: &NationalPolicy,
        city: &CityPolicy,
        options: &YearInputOptions,
        leave_holidays: &HolidaysByYear,
    ) -> Result<YearInput> {
        if !(1..=12).contains(&self.start_month) {
            return Err(ProjectionError::invalid("入职月份必须在 1~12 之间"));
        }
        if self.start_year.is_some_and(|start_year| year < start_year) {
            return Err(ProjectionError::invalid("所选年份早于入职年份"));
        }
        let mut changes: Vec<SalaryChange> = self.salary_changes.clone().unwrap_or_default();
        changes.sort_by(change_order);
        let mut dates = HashSet::new();
        for change in &changes {
            if !(change.year > 0 && (1..=12).contains(&change.month) && change.salary > Money::ZERO) {
                return Err(ProjectionError::invalid("调薪日期或金额不正确"));
            }
            if !dates.insert((change.year, change.month)) {
                return Err(ProjectionError::invalid("同一个月不能有多条调薪"));
            }
        }
        let first_month = self.first_month(year);
        let initial_salary = changes
            .iter()
            .rev()
            .find(|c| (c.year, c.month) <= (year, first_month))
            .map_or(self.monthly_salary, |c| c.salary);
        let mut salary = vec![MonthChange::new(first_month, initial_salary)];
        salary.extend(
            changes.iter().filter(|c| c.year == year && c.month > first_month).map(|c| MonthChange::new(c.month, c.salary)),
        );
        let insurance = salary
            .iter()
            .map(|change| MonthChange::new(change.from_month, self.insurance_settings_for(change.value)))
            .collect();
        let mut adjustments = self.payroll_adjustments.clone().unwrap_or_default();
        if options.include_overtime {
            for result in self.overtime_results()? {
                let payment = result.entry.payment_month();
                if payment.year == year && result.fee > Money::ZERO {
                    adjustments.push(PayrollAdjustment {
                        id: result.entry.id,
                        name: format!("{} 加班费", result.entry.date),
                        kind: AdjustmentKind::TaxableAddition,
                        amount: result.fee,
                        from_month: payment.month,
                        to_month: payment.month,
                    });
                }
            }
        }
        let special_additional =
            national.special_deductions.monthly_deductions(&self.special_deductions, city.rent_deduction)?;
        let leave = if options.include_leave {
            self.leave_results(leave_holidays)?.into_iter().filter(|l| l.entry.date.year == year).collect()
        } else {
            Vec::new()
        };
        let bonuses = if options.include_bonuses { self.bonus_results(year, national)? } else { Vec::new() };
        let allowances = self
            .allowance_results(year, first_month, leave_holidays)?
            .into_iter()
            .filter(|a| options.include_trip_allowances || a.allowance.mode != AllowanceMode::PerTripDay)
            .collect();
        let espp = self.espp_months(year, first_month, national)?;
        let equity_vests =
            if options.include_equity_vests { self.equity_vests(year, first_month, national)? } else { Vec::new() };
        Ok(YearInput {
            year,
            start_month: first_month,
            salary,
            insurance,
            special_additional,
            adjustments,
            leave,
            bonuses,
            allowances,
            espp,
            equity_vests,
            annuity: None,
        })
    }

    pub fn work_calendar(&self, holidays: Holidays) -> WorkCalendar {
        WorkCalendar {
            pattern: self.week_pattern.clone(),
            follows_holidays: self.follows_holidays,
            holidays,
            overrides: self.day_overrides.clone(),
        }
    }
}

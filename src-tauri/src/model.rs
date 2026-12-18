//! 应用状态：档案、政策数据和由它们算出的全年推演。界面只读取这里给出的视图。

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;
use xintiao_core::allowance::AllowanceMode;
use xintiao_core::city_policy::{CityPolicy, PolicyDataError};
use xintiao_core::dashboard::{ClockInput, Dashboard, DashboardInput};
use xintiao_core::error::{ContributionError, ProjectionError, SpecialDeductionError};
use xintiao_core::leave::{DayDivisor, LeaveResult, LeaveRules};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payday::PaydayAdjustment;
use xintiao_core::policy_store::{IndexCity, PolicyStore, PolicyStoreError};
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{HolidaysByYear, WorkCalendar};
use xintiao_core::year_projection::{self, MonthResult};
use xintiao_core::{CivilDate, Instant};

use crate::settings::{MenuBarStyle, Settings, SettingsFile, SettingsPatch};
use crate::storage::{ProfileStorage, StorageError};
use crate::clock::{self, Action};
use crate::calendar::{self, CalendarAction, CalendarDay, SickPreview, SickPreviewRequest};

pub const HIDDEN: &str = "••••";

/// 计算过程中可能出现的各类错误，统一翻译成界面上能直接读的话。
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error(transparent)]
    Projection(#[from] ProjectionError),
    #[error(transparent)]
    Store(#[from] PolicyStoreError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl ModelError {
    fn describe(&self, city: Option<&CityPolicy>) -> String {
        match self {
            ModelError::Projection(error) => describe_projection(error, city),
            ModelError::Store(error) => describe_store(error),
            ModelError::Storage(error) => error.to_string(),
        }
    }
}

fn describe_projection(error: &ProjectionError, city: Option<&CityPolicy>) -> String {
    match error {
        ProjectionError::InvalidInput(message) => message.clone(),
        ProjectionError::NoExemptBaseCap(date) => format!(
            "政策数据缺少 {} 年 {} 月的公积金免税基数上限，当地新标准可能尚未公布或收录，暂时无法计算。",
            date.year, date.month
        ),
        ProjectionError::Contribution(ContributionError::NoVersion { item_id, date }) => {
            let name = city.and_then(|c| c.items.iter().find(|i| &i.id == item_id)).map_or(item_id, |i| &i.name);
            format!(
                "政策数据缺少 {} 年 {} 月「{name}」的缴费标准，当地新标准可能尚未公布或收录，暂时无法计算。",
                date.year, date.month
            )
        }
        ProjectionError::SpecialDeduction(SpecialDeductionError::LoanAndRentOverlap { month }) => {
            format!("{month} 月同时有住房贷款利息和住房租金扣除，两者只能选一个。")
        }
        ProjectionError::SpecialDeduction(SpecialDeductionError::SharedElderlyAmountExceedsCap { cap }) => {
            format!("赡养老人分摊额超过上限 ¥ {}。", format_money(cap.decimal(), 2))
        }
        ProjectionError::SpecialDeduction(SpecialDeductionError::InvalidMonths) => {
            "专项附加扣除的起止月份无效。".into()
        }
    }
}

fn describe_store(error: &PolicyStoreError) -> String {
    match error {
        PolicyStoreError::UnknownCity(id) => format!("政策库不包含城市「{id}」，请在设置中重新选择工作城市。"),
        PolicyStoreError::MissingFile(path) => format!("缺少政策数据文件：{path}。"),
        PolicyStoreError::InvalidIndex(issues) => format!("政策数据索引无效：{}。", issues.join("；")),
        PolicyStoreError::Data(PolicyDataError::UnsupportedFormat { found, supported }) => {
            format!("政策数据格式版本 {found} 高于本版支持的 {supported}，请更新薪跳。")
        }
        PolicyStoreError::Data(PolicyDataError::Invalid(issues)) => {
            format!("政策数据校验未通过：{}。", issues.join("；"))
        }
        other => other.to_string(),
    }
}

/// 金额显示：向下取到指定小数位，整数部分每三位加逗号。
pub fn format_money(value: Decimal, digits: u32) -> String {
    let rounded = value.round_dp_with_strategy(digits, RoundingStrategy::ToNegativeInfinity);
    let text = format!("{:.*}", digits as usize, rounded.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if rounded.is_sign_negative() && !rounded.is_zero() { "-" } else { "" };
    if fraction.is_empty() { format!("{sign}{grouped}") } else { format!("{sign}{grouped}.{fraction}") }
}

/// 某个档案在某一年的全部推演结果。
struct Computed {
    city: CityPolicy,
    calendar: WorkCalendar,
    payday_calendar: WorkCalendar,
    payday_missing_holiday_years: BTreeSet<i32>,
    /// 当年没有节假日数据，只按周末规则推算
    holidays_missing: bool,
    /// 含全部记录的逐月工资
    months: Vec<Option<MonthResult>>,
    annual_trend: Result<Vec<Option<xintiao_core::annual_net_trend::AnnualNetTrend>>, String>,
    espp_summary: Option<Result<xintiao_core::espp::EsppSummary, String>>,
    /// 不含请假、奖金、加班的基准推演，以及逐层加回的几份，供看板计算累计
    clock_months: Vec<Option<MonthResult>>,
    clock_leave_months: Vec<Option<MonthResult>>,
    clock_bonus_months: Vec<Option<MonthResult>>,
    clock_payroll_months: Vec<Option<MonthResult>>,
    clock_leave_results: Vec<LeaveResult>,
}

pub struct Model {
    view_revision: std::sync::atomic::AtomicU64,
    privacy_generation: u64,
    store: PolicyStore,
    storage: ProfileStorage,
    settings_file: SettingsFile,
    time_zone: TimeZone,
    pub settings: Settings,
    profile: Option<UserProfile>,
    cities: Vec<IndexCity>,
    national: Option<NationalPolicy>,
    computed: Option<Computed>,
    computed_year: i32,
    unlock_clock_message: Option<ClockMessage>,
    quote_refreshing: bool,
    quote_error: Option<String>,
    quote_attempted_day: Option<CivilDate>,
    reminder_status: crate::reminders::ReminderStatus,
    reminder_updating: bool,
    privacy_error: Option<String>,
    /// 读取数据或计算失败的原因；有值时界面显示错误而不是金额
    problem: Option<String>,
}

#[derive(Clone, PartialEq)]
pub struct BackupBaseline {
    profile: Option<UserProfile>,
    settings: Settings,
    problem: Option<String>,
}

pub struct BackupRestore {
    profile: UserProfile,
    settings: Settings,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CityChoice {
    pub id: String,
    pub name: String,
    pub province: Option<String>,
    pub reference_year: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockMessage {
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualBillView {
    pub bill: xintiao_core::payroll_flow::AnnualBill,
    pub flow: xintiao_core::payroll_flow::PayrollFlow,
    pub can_show_composition: bool,
    pub leave_holiday_estimate: bool,
    pub trip_holiday_estimate: bool,
    pub equity_missing_value: bool,
    pub has_espp: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayslipSource {
    pub label: String,
    pub source: xintiao_core::city_policy::PolicySource,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayslipDetail {
    pub text: String,
    pub sources: Vec<PayslipSource>,
    pub overtime: Vec<PayslipOvertime>,
    pub flow: xintiao_core::payroll_flow::PayrollFlow,
    pub can_show_composition: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayslipOvertime {
    pub entry: xintiao_core::overtime::OvertimeEntry,
    pub paid_minutes: i32,
    pub fee: xintiao_core::Money,
    pub base: xintiao_core::Money,
    pub multiplier: xintiao_core::Rate,
    pub unit_minutes: i32,
    pub weekday_threshold_minutes: i32,
    pub daily_cap_minutes: Option<i32>,
    pub monthly_cap_minutes: Option<i32>,
    pub monthly_remaining_minutes: Option<i32>,
}

impl AnnualBillView {
    fn new(months: &[Option<MonthResult>]) -> Self {
        let flow = xintiao_core::payroll_flow::PayrollFlow::of_months(months);
        Self {
            bill: xintiao_core::payroll_flow::AnnualBill::new(months),
            can_show_composition: flow.can_show_composition(),
            flow,
            leave_holiday_estimate: months.iter().flatten().any(|month| month.leave_holiday_estimate_affects_tax),
            trip_holiday_estimate: months.iter().flatten().flat_map(|month| &month.allowances)
                .any(|item| item.holidays_missing && item.allowance.mode == AllowanceMode::PerTripDay),
            equity_missing_value: months.iter().flatten().flat_map(|month| &month.equity_vests)
                .any(|vest| vest.taxable_value().is_none()),
            has_espp: months.iter().flatten().any(|month| !month.espp.is_empty()),
        }
    }
}

/// 界面需要的完整状态。档案或设置变化后重新取一次。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppView {
    pub revision: u64,
    pub privacy_generation: u64,
    pub needs_onboarding: bool,
    pub problem: Option<String>,
    pub settings: Settings,
    pub cities: Vec<CityChoice>,
    pub profile: Option<UserProfile>,
    pub is_macos: bool,
    pub unlock_clock_supported: bool,
    pub unlock_clock_message: Option<ClockMessage>,
    pub city_name: Option<String>,
    pub computed_year: i32,
    pub holidays_missing: bool,
    pub payday_holidays_missing: bool,
    pub months: Vec<Option<MonthResult>>,
    pub annual_bill: Option<AnnualBillView>,
    pub annual_trend: Option<Vec<Option<xintiao_core::annual_net_trend::AnnualNetTrend>>>,
    pub annual_trend_error: Option<String>,
    pub espp_summary: Option<xintiao_core::espp::EsppSummary>,
    pub espp_summary_error: Option<String>,
    pub quote_refreshing: bool,
    pub quote_error: Option<String>,
    pub reminder_supported: bool,
    pub reminder_status: crate::reminders::ReminderStatus,
    pub reminder_updating: bool,
    pub privacy_error: Option<String>,
    pub capture_supported: bool,
    pub tick: TickView,
}

/// 每秒变化的部分。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TickView {
    /// 算出这些数字的时刻（Unix 毫秒），界面据此在两次刷新之间插值
    pub at_ms: i64,
    pub today: CivilDate,
    pub dashboard: Option<Dashboard>,
    pub dashboards: BasisDashboards,
    /// 今天已过的带薪时长占全天的比例
    pub day_progress: f64,
    /// 看板所属的工作日有请假记录
    pub on_leave: bool,
    /// 当天的带薪秒数是否仍在增加（工作中），界面只在这时让数字连续滚动
    pub earning: bool,
    pub can_undo_clock: bool,
    pub missed_clock_out: Option<xintiao_core::time_clock::MissedClockOut>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasisDashboards {
    pub gross: Option<Dashboard>,
    pub net_cash: Option<Dashboard>,
    pub net_with_housing_fund: Option<Dashboard>,
}

fn current_instant() -> Instant {
    Instant::from_timestamp(Timestamp::now())
}

impl Model {
    pub fn new(
        store: PolicyStore,
        storage: ProfileStorage,
        settings_file: SettingsFile,
    ) -> Model {
        let mut model = Model {
            view_revision: std::sync::atomic::AtomicU64::new(0),
            privacy_generation: 0,
            store,
            storage,
            settings_file,
            time_zone: TimeZone::system(),
            settings: Settings::default(),
            profile: None,
            cities: Vec::new(),
            national: None,
            computed: None,
            computed_year: 0,
            unlock_clock_message: None,
            quote_refreshing: false,
            quote_error: None,
            quote_attempted_day: None,
            reminder_status: crate::reminders::ReminderStatus::default(),
            reminder_updating: false,
            privacy_error: None,
            problem: None,
        };
        match model.settings_file.load() {
            Ok(settings) => model.settings = settings,
            Err(message) => model.problem = Some(message),
        }
        let loaded: Result<(), ModelError> = (|| {
            model.cities = model.store.available_cities()?;
            model.profile = model.storage.load()?;
            Ok(())
        })();
        if let Err(error) = loaded {
            model.problem = Some(format!("读取数据失败：{}", error.describe(None)));
        }
        if model.problem.is_none() {
            model.recompute(current_instant());
        }
        model
    }

    fn local_date(&self, now: Instant) -> CivilDate {
        now.local(&self.time_zone).expect("系统时间须在可表示的范围内").date
    }

    pub fn needs_onboarding(&self) -> bool {
        self.profile.is_none() && self.problem.is_none()
    }

    pub fn save_profile(&mut self, profile: UserProfile) -> Result<(), String> {
        if profile.city_id == xintiao_core::custom_city::CUSTOM_CITY_ID
            && self.profile.as_ref().is_none_or(|current| current.city_id != profile.city_id
                || current.custom_city_policy != profile.custom_city_policy)
        {
            let national = self.store.national().map_err(|error| ModelError::from(error).describe(None))?;
            crate::backup::validate_bounds(&profile, &national)?;
            self.compute(&profile, self.local_date(current_instant()).year)?;
        }
        self.storage.save(&profile).map_err(|e| format!("保存失败：{e}"))?;
        self.profile = Some(profile);
        self.problem = None;
        self.recompute(current_instant());
        Ok(())
    }

    fn city_for_profile(&self, profile: &UserProfile, city_id: &str) -> Result<CityPolicy, String> {
        if city_id == xintiao_core::custom_city::CUSTOM_CITY_ID {
            return profile.custom_city_policy.as_ref().ok_or("请先填写自定义城市的缴费数据。")?.to_city_policy();
        }
        self.store.city(city_id).map_err(|error| ModelError::from(error).describe(None))
    }

    pub fn backup_contents(&self) -> Result<crate::backup::BackupContents, String> {
        if self.settings.blurred { return Err("请先恢复显示金额，再导出备份。".into()) }
        if self.problem.is_some() { return Err("当前档案不可用，无法导出备份。".into()) }
        let profile = self.profile.clone().ok_or("请先完成薪资设置。")?;
        Ok(crate::backup::BackupContents {
            profile,
            basis: self.settings.basis,
            menu_bar_style: self.settings.menu_bar_style,
            totals_display: self.settings.totals_display,
        })
    }

    pub fn backup_baseline(&self) -> BackupBaseline {
        BackupBaseline { profile: self.profile.clone(), settings: self.settings.clone(), problem: self.problem.clone() }
    }

    pub fn prepare_backup_restore(
        &self, contents: &crate::backup::BackupContents, expected: &BackupBaseline,
    ) -> Result<BackupRestore, String> {
        if self.backup_baseline() != *expected {
            return Err("当前档案或设置已变化，请重新选择备份并确认。".into());
        }
        let national = self.store.national().map_err(|error| ModelError::from(error).describe(None))?;
        crate::backup::validate_bounds(&contents.profile, &national)?;
        self.compute(&contents.profile, self.local_date(current_instant()).year)?;
        let mut settings = self.settings.clone();
        settings.blurred = true;
        settings.basis = contents.basis;
        if !settings.basis_tabs.contains(&contents.basis) { settings.basis_tabs.push(contents.basis); }
        settings.menu_bar_style = contents.menu_bar_style;
        settings.totals_display = contents.totals_display;
        Ok(BackupRestore { profile: contents.profile.clone(), settings })
    }

    pub fn restore_backup(&mut self, contents: &crate::backup::BackupContents, expected: &BackupBaseline) -> Result<(), String> {
        let restored = self.prepare_backup_restore(contents, expected)?;
        let result = crate::backup::commit_restore(
            &self.settings, &restored.settings,
            |settings| self.settings_file.save(settings),
            || self.storage.save(&restored.profile).map_err(|error| error.to_string()),
        );
        if let Err(error) = result {
            if error.settings_changed {
                self.settings = restored.settings;
                self.privacy_generation += 1;
            }
            return Err(error.message);
        }
        self.settings = restored.settings;
        self.privacy_generation += 1;
        self.profile = Some(restored.profile);
        self.problem = None;
        self.recompute(current_instant());
        Ok(())
    }

    fn prepare_employment_start(
        &self, expected_year: Option<i32>, expected_month: i32, year: i32, month: i32,
    ) -> Result<UserProfile, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if profile.start_year != expected_year || profile.start_month != expected_month {
            return Err("入职信息已变化，请重新打开设置。".into());
        }
        if year != self.computed_year || !(1..=12).contains(&month) {
            return Err("入职年份或月份无效，请重新打开设置。".into());
        }
        let mut updated = profile.clone();
        updated.start_year = Some(year);
        updated.start_month = month;
        self.compute(&updated, year)?;
        Ok(updated)
    }

    pub fn employment_start(
        &mut self, expected_year: Option<i32>, expected_month: i32, year: i32, month: i32,
    ) -> Result<(), String> {
        let updated = self.prepare_employment_start(expected_year, expected_month, year, month)?;
        self.save_profile(updated)
    }

    fn prepare_deductions_update(
        &self,
        expected: &[xintiao_core::special_deductions::SpecialDeductionEntry],
        entries: Vec<xintiao_core::special_deductions::SpecialDeductionEntry>,
    ) -> Result<UserProfile, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let national = self.store.national().map_err(|error| ModelError::from(error).describe(None))?;
        let city = self.city_for_profile(profile, &profile.city_id)?;
        crate::deductions::update(profile, &national, &city, expected, entries)
    }

    pub fn deductions_changes(
        &mut self,
        expected: Vec<xintiao_core::special_deductions::SpecialDeductionEntry>,
        entries: Vec<xintiao_core::special_deductions::SpecialDeductionEntry>,
    ) -> Result<(), String> {
        let updated = self.prepare_deductions_update(&expected, entries)?;
        self.save_profile(updated)
    }

    pub fn insurance_policy(&self) -> Result<crate::insurance::InsurancePolicyView, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let city = self.city_for_profile(profile, &profile.city_id)?;
        crate::insurance::policy_view(profile, &city, self.local_date(current_instant()))
    }

    pub fn insurance_changes(
        &mut self,
        expected: crate::insurance::InsuranceSnapshot,
        updated: crate::insurance::InsuranceSnapshot,
    ) -> Result<(), String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let city = self.city_for_profile(profile, &profile.city_id)?;
        let changed = crate::insurance::update(profile, &city, &expected, updated)?;
        self.compute(&changed, self.local_date(current_instant()).year)?;
        self.save_profile(changed)
    }

    fn prepare_adjustments_update(
        &self,
        expected: Option<Vec<xintiao_core::payroll_adjustment::PayrollAdjustment>>,
        mut entries: Vec<xintiao_core::payroll_adjustment::PayrollAdjustment>,
    ) -> Result<UserProfile, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if profile.payroll_adjustments != expected {
            return Err("其他加减项已变化，请重新打开。".into());
        }
        let mut ids = std::collections::HashSet::new();
        let mut total = 0_i128;
        for entry in &mut entries {
            entry.name = entry.name.trim().to_string();
            if entry.name.is_empty() || entry.name.chars().count() > 30
                || entry.name.chars().any(char::is_control)
                || entry.amount <= xintiao_core::Money::ZERO
                || !(1..=12).contains(&entry.from_month)
                || !(entry.from_month..=12).contains(&entry.to_month)
                || !ids.insert(entry.id) {
                return Err("其他加减项的名称、金额、月份或标识不正确。".into());
            }
            total += i128::from(entry.amount.fen);
        }
        if total > i128::from(xintiao_core::Money::from_yuan(100_000_000).fen) {
            return Err("其他加减项金额合计不能超过 1 亿元。".into());
        }
        let mut updated = profile.clone();
        updated.payroll_adjustments = (!entries.is_empty()).then_some(entries);
        self.compute(&updated, self.computed_year)?;
        Ok(updated)
    }

    pub fn adjustments_changes(
        &mut self,
        expected: Option<Vec<xintiao_core::payroll_adjustment::PayrollAdjustment>>,
        entries: Vec<xintiao_core::payroll_adjustment::PayrollAdjustment>,
    ) -> Result<(), String> {
        let updated = self.prepare_adjustments_update(expected, entries)?;
        self.save_profile(updated)
    }

    fn prepare_allowances_update(
        &self,
        expected: Option<Vec<xintiao_core::allowance::Allowance>>,
        mut entries: Vec<xintiao_core::allowance::Allowance>,
    ) -> Result<UserProfile, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if profile.allowances != expected {
            return Err("补贴已变化，请重新打开。".into());
        }
        for entry in &mut entries {
            entry.name = entry.name.trim().to_string();
        }
        let mut updated = profile.clone();
        updated.allowances = (!entries.is_empty()).then_some(entries);
        self.compute(&updated, self.computed_year)?;
        Ok(updated)
    }

    pub fn allowances_changes(
        &mut self,
        expected: Option<Vec<xintiao_core::allowance::Allowance>>,
        entries: Vec<xintiao_core::allowance::Allowance>,
    ) -> Result<(), String> {
        let updated = self.prepare_allowances_update(expected, entries)?;
        self.save_profile(updated)
    }

    fn prepare_equity_update(
        &self,
        expected: Option<Vec<xintiao_core::equity_grant::EquityGrant>>,
        mut grants: Vec<xintiao_core::equity_grant::EquityGrant>,
        confirmed_separate: bool,
    ) -> Result<UserProfile, String> {
        use xintiao_core::espp::TaxMethod;
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if self.settings.blurred {
            return Err("请先恢复显示金额，再编辑股权授予。".into());
        }
        if profile.equity_grants != expected {
            return Err("股权授予已变化，请重新打开。".into());
        }
        let national = self.store.national().map_err(|error| ModelError::from(error).describe(None))?;
        for grant in &mut grants {
            grant.name = grant.name.trim().to_string();
            let changed = !expected.as_ref().is_some_and(|items| items.contains(grant));
            if changed && grant.tax_method == TaxMethod::Separate {
                if !confirmed_separate {
                    return Err("请确认符合股权激励单独计税条件。".into());
                }
                for tranche in grant.tranches.iter().filter(|item| item.taxable_value.is_some_and(|value| value > xintiao_core::Money::ZERO)) {
                    let policy = national.equity_incentive_policy.as_ref().ok_or("当前政策数据未包含股权激励单独计税规则。")?;
                    if tranche.date < policy.effective_from || tranche.date > policy.effective_to {
                        return Err("股权归属日期不在单独计税政策的已核实有效期内。".into());
                    }
                }
            }
        }
        let mut updated = profile.clone();
        updated.equity_grants = (!grants.is_empty()).then_some(grants);
        self.compute(&updated, self.computed_year)?;
        Ok(updated)
    }

    pub fn equity_changes(
        &mut self,
        expected: Option<Vec<xintiao_core::equity_grant::EquityGrant>>,
        grants: Vec<xintiao_core::equity_grant::EquityGrant>,
        confirmed_separate: bool,
    ) -> Result<(), String> {
        let updated = self.prepare_equity_update(expected, grants, confirmed_separate)?;
        self.save_profile(updated)
    }

    fn prepare_espp_update(
        &self,
        expected: Option<Vec<xintiao_core::espp::EsppPlan>>,
        mut plans: Vec<xintiao_core::espp::EsppPlan>,
        confirmed_separate: bool,
    ) -> Result<UserProfile, String> {
        use xintiao_core::espp::TaxMethod;
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if self.settings.blurred {
            return Err("请先恢复显示金额，再编辑 ESPP 计划。".into());
        }
        if profile.espp_plans != expected {
            return Err("ESPP 计划已变化，请重新打开。".into());
        }
        for plan in &mut plans {
            plan.name = plan.name.trim().to_string();
            plan.code = plan.code.trim().to_string();
            let previously_separate = expected.iter().flatten()
                .any(|item| item.id == plan.id && item.tax_method == TaxMethod::Separate);
            if plan.tax_method == TaxMethod::Separate && !confirmed_separate && !previously_separate {
                return Err("请先确认单位按股权激励单独计税。".into());
            }
        }
        let mut updated = profile.clone();
        updated.espp_plans = (!plans.is_empty()).then_some(plans);
        self.compute(&updated, self.computed_year)?;
        Ok(updated)
    }

    pub fn espp_changes(
        &mut self,
        expected: Option<Vec<xintiao_core::espp::EsppPlan>>,
        plans: Vec<xintiao_core::espp::EsppPlan>,
        confirmed_separate: bool,
    ) -> Result<(), String> {
        let updated = self.prepare_espp_update(expected, plans, confirmed_separate)?;
        self.save_profile(updated)
    }

    pub fn start_quote_refresh(&mut self, automatic: bool, today: CivilDate) -> Result<Option<Vec<xintiao_core::espp::EsppPlan>>, String> {
        if self.quote_refreshing || self.problem.is_some()
            || (automatic && (!self.settings.quote_auto_refresh || self.settings.quote_auto_refresh_day == Some(today)
                || self.quote_attempted_day == Some(today))) {
            return Ok(None);
        }
        let plans = self.profile.as_ref().and_then(|profile| profile.espp_plans.as_ref())
            .filter(|plans| plans.iter().any(|plan| plan.quote_symbol().is_some())).cloned();
        let Some(plans) = plans else { return Ok(None) };
        if automatic {
            self.quote_attempted_day = Some(today);
            let mut settings = self.settings.clone();
            settings.quote_auto_refresh_day = Some(today);
            if let Err(error) = self.settings_file.save(&settings) {
                let message = format!("无法记录自动刷新日期，未联网：{error}");
                self.quote_error = Some(message.clone());
                return Err(message);
            }
            self.settings = settings;
        }
        self.quote_error = None;
        self.quote_refreshing = true;
        Ok(Some(plans))
    }

    fn prepare_quote_update(
        &self,
        requested: &[xintiao_core::espp::EsppPlan],
        quotes: &std::collections::HashMap<uuid::Uuid, xintiao_core::espp::Quote>,
    ) -> Result<Option<UserProfile>, String> {
        let Some(mut updated) = self.profile.clone() else { return Ok(None) };
        let Some(plans) = updated.espp_plans.as_mut() else { return Ok(None) };
        if crate::quotes::merge(requested, plans, quotes) == 0 { return Ok(None) }
        self.compute(&updated, self.local_date(current_instant()).year)?;
        Ok(Some(updated))
    }

    pub fn finish_quote_refresh(&mut self, requested: &[xintiao_core::espp::EsppPlan], result: crate::quotes::RefreshResult) {
        let mut failures = result.failures;
        let stale = result.quotes.iter().any(|(id, _)| {
            let original = requested.iter().find(|plan| plan.id == *id);
            let current = self.profile.as_ref().and_then(|profile| profile.espp_plans.as_ref())
                .and_then(|plans| plans.iter().find(|plan| plan.id == *id));
            match (original, current) {
                (Some(original), Some(current)) => original.quote_symbol() != current.quote_symbol()
                    || original.currency != current.currency || original.quote != current.quote,
                _ => true,
            }
        });
        if stale {
            failures.push("部分计划在刷新期间已变化，未覆盖其价格，请重新刷新。".into());
        }
        match self.prepare_quote_update(requested, &result.quotes) {
            Ok(Some(updated)) => {
                if let Err(error) = self.save_profile(updated) {
                    failures.push(format!("取得的价格未能保存：{error}"));
                }
            }
            Ok(None) => {}
            Err(error) => failures.push(format!("取得的价格无法用于计算，未保存：{error}")),
        }
        self.quote_refreshing = false;
        self.quote_error = (!failures.is_empty()).then(|| failures.join("\n"));
    }

    fn prepare_annual_review(&self, year: i32, expected: &UserProfile) -> Result<UserProfile, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if self.settings.blurred {
            return Err("请先恢复显示金额，再核对本年设置。".into());
        }
        if self.problem.is_some() {
            return Err("请先处理当前计算错误，再确认年度设置。".into());
        }
        if year != self.computed_year || !profile.needs_annual_review(year) || profile != expected {
            return Err("年度设置已变化，请重新核对。".into());
        }
        profile.confirm_annual_review(year).map_err(|error| error.to_string())
    }

    pub fn confirm_annual_review(&mut self, year: i32, expected: UserProfile) -> Result<(), String> {
        let updated = self.prepare_annual_review(year, &expected)?;
        self.save_profile(updated)
    }

    pub fn what_if(
        &self,
        year: i32,
        expected: &UserProfile,
        hypothetical_city_id: &str,
        scenario: xintiao_core::what_if::WhatIfScenario,
    ) -> Result<xintiao_core::what_if::WhatIfComparison, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if self.settings.blurred {
            return Err("请先恢复显示金额，再进行试算。".into());
        }
        if year != self.computed_year || profile != expected {
            return Err("档案或年份已变化，请重新试算。".into());
        }
        let national = self.store.national().map_err(|error| ModelError::from(error).describe(None))?;
        let city = self.city_for_profile(profile, &profile.city_id)?;
        let hypothetical_city = self.city_for_profile(profile, hypothetical_city_id)?;
        let holidays = self.leave_holidays(profile, year).map_err(|error| error.describe(Some(&city)))?;
        xintiao_core::what_if::WhatIfComparison::calculate(profile, year, &national, &city, &hypothetical_city, &scenario, &holidays)
            .map_err(|error| describe_projection(&error, Some(&hypothetical_city)))
    }

    pub fn compare_bonus(
        &self,
        year: i32,
        expected: &UserProfile,
        amount: xintiao_core::Money,
        month: i32,
        eligible: bool,
    ) -> Result<xintiao_core::bonus::BonusComparison, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if self.settings.blurred {
            return Err("请先恢复显示金额，再进行试算。".into());
        }
        if year != self.computed_year || profile != expected {
            return Err("档案或年份已变化，请重新试算。".into());
        }
        if !eligible {
            return Err("请先确认单独计税资格及本年度使用情况。".into());
        }
        let national = self.store.national().map_err(|error| ModelError::from(error).describe(None))?;
        let city = self.city_for_profile(profile, &profile.city_id)?;
        let policy = national.bonus_policy.as_ref().ok_or("当前政策数据未包含奖金单独计税规则。")?;
        let holidays = self.leave_holidays(profile, year).map_err(|error| error.describe(Some(&city)))?;
        let input = profile.year_input(year, &national, &city, &YearInputOptions::default(), &holidays)
            .map_err(|error| describe_projection(&error, Some(&city)))?;
        xintiao_core::bonus::BonusComparison::calculate(amount, month, &input, &city, &national.tax_rules, policy)
            .map_err(|error| describe_projection(&error, Some(&city)))
    }

    fn payslip_month(&self, year: i32, month: i32, expected: &UserProfile) -> Result<&MonthResult, String> {
        if self.settings.blurred {
            return Err("请先恢复显示金额，再查看工资明细。".into());
        }
        if year != self.computed_year || self.profile.as_ref() != Some(expected) {
            return Err("档案或年份已变化，请重新打开工资明细。".into());
        }
        if !(1..=12).contains(&month) {
            return Err("月份不正确。".into());
        }
        self.computed.as_ref().and_then(|value| value.months.get((month - 1) as usize))
            .and_then(Option::as_ref).ok_or_else(|| "当前月份无法查看工资明细。".into())
    }

    pub fn payslip_detail(&self, year: i32, month: i32, expected: &UserProfile) -> Result<PayslipDetail, String> {
        let result = self.payslip_month(year, month, expected)?;
        let computed = self.computed.as_ref().ok_or("当前工资明细不可用。")?;
        let national = self.national.as_ref().ok_or("全国政策不可用。")?;
        let mut sources = Vec::new();
        for item in &result.contributions {
            let source = computed.city.sources.get(&item.source).ok_or("缴费政策来源不可用。")?;
            sources.push(PayslipSource { label: item.name.clone(), source: source.clone() });
        }
        let source = national.sources.get(&national.tax_rules_source).ok_or("个税政策来源不可用。")?;
        sources.push(PayslipSource { label: "累计预扣个税".into(), source: source.clone() });
        let flow = xintiao_core::payroll_flow::PayrollFlow::of_month(result);
        let rules = expected.overtime_rules.clone().unwrap_or_else(xintiao_core::overtime::OvertimeRules::standard);
        let mut used_by_month = BTreeMap::<(i32, i32), i32>::new();
        let mut overtime = Vec::new();
        for item in expected.overtime_results().map_err(|error| error.to_string())? {
            let work_month = (item.entry.date.year, item.entry.date.month);
            let used = used_by_month.entry(work_month).or_default();
            let remaining = rules.monthly_cap_minutes.map(|cap| (cap - *used).max(0));
            *used += item.paid_minutes;
            let payment = item.entry.payment_month();
            if payment.year != year || payment.month != month { continue; }
            overtime.push(PayslipOvertime {
                base: item.entry.base_override.or(rules.fixed_base).unwrap_or_else(|| expected.salary_on(item.entry.date)),
                multiplier: item.entry.multiplier.unwrap_or_else(|| rules.multiplier(item.entry.kind)),
                entry: item.entry, paid_minutes: item.paid_minutes, fee: item.fee,
                unit_minutes: rules.unit.minutes(), weekday_threshold_minutes: rules.weekday_threshold_minutes,
                daily_cap_minutes: rules.daily_cap_minutes, monthly_cap_minutes: rules.monthly_cap_minutes,
                monthly_remaining_minutes: remaining,
            });
        }
        let mut text = xintiao_core::payslip_text::payslip_text(year, result);
        for item in &overtime {
            let kind = match item.entry.kind {
                xintiao_core::overtime::OvertimeKind::Weekday => "工作日",
                xintiao_core::overtime::OvertimeKind::RestDay => "休息日",
                xintiao_core::overtime::OvertimeKind::StatutoryHoliday => "法定假日",
            };
            let caps = format!("日封顶 {}，月封顶 {}，本次月剩余 {}",
                item.daily_cap_minutes.map_or("不限".into(), |minutes| format!("{minutes} 分钟")),
                item.monthly_cap_minutes.map_or("不限".into(), |minutes| format!("{minutes} 分钟")),
                item.monthly_remaining_minutes.map_or("不限".into(), |minutes| format!("{minutes} 分钟")));
            text.push_str(&format!(
                "\n{} {kind}加班：实际 {} 分钟，计费 {} 分钟；基数 {} 元 ÷ 174 × {} 倍；每 {} 分钟向下取整，金额按分四舍五入；工作日门槛 {} 分钟；{caps}；{}；加班费 {} 元。",
                item.entry.date, item.entry.minutes, item.paid_minutes, item.base.decimal_string(), item.multiplier,
                item.unit_minutes, item.weekday_threshold_minutes,
                if item.entry.is_compensated { "调休不计费" } else if item.entry.paid_next_month { "次月发放" } else { "当月发放" },
                item.fee.decimal_string(),
            ));
        }
        Ok(PayslipDetail {
            text,
            sources,
            overtime,
            can_show_composition: flow.can_show_composition(),
            flow,
        })
    }

    pub fn reconcile_payslip(
        &self, year: i32, month: i32, expected: &UserProfile, actual: xintiao_core::Money,
    ) -> Result<xintiao_core::payroll_flow::PayslipReconciliation, String> {
        let result = self.payslip_month(year, month, expected)?;
        xintiao_core::payroll_flow::PayslipReconciliation::compare(actual, result)
            .map_err(|error| error.to_string())
    }

    pub fn recommend_bonuses(
        &self,
        year: i32,
        expected: &UserProfile,
        eligible_ids: &[String],
        confirmed: bool,
    ) -> Result<xintiao_core::bonus::BonusRecommendation, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if self.settings.blurred {
            return Err("请先恢复显示金额，再进行试算。".into());
        }
        if year != self.computed_year || profile != expected {
            return Err("档案或年份已变化，请重新试算。".into());
        }
        if !confirmed {
            return Err("请先确认所选奖金的单独计税资格及年度使用情况。".into());
        }
        let selected: std::collections::HashSet<_> = eligible_ids.iter().collect();
        let ids: std::collections::HashSet<_> = profile.bonus_entries.iter().flatten()
            .filter(|entry| entry.year == year && selected.contains(&entry.id.to_string()))
            .map(|entry| entry.id).collect();
        if ids.len() != eligible_ids.len() {
            return Err("请选择有效且不重复的本年度奖金。".into());
        }
        let national = self.store.national().map_err(|error| ModelError::from(error).describe(None))?;
        let city = self.city_for_profile(profile, &profile.city_id)?;
        let policy = national.bonus_policy.as_ref().ok_or("当前政策数据未包含奖金单独计税规则。")?;
        let holidays = self.leave_holidays(profile, year).map_err(|error| error.describe(Some(&city)))?;
        let input = profile.year_input(year, &national, &city, &YearInputOptions::default(), &holidays)
            .map_err(|error| describe_projection(&error, Some(&city)))?;
        xintiao_core::bonus::BonusRecommendation::calculate(&input, &city, &national.tax_rules, policy, &ids)
            .map_err(|error| describe_projection(&error, Some(&city)))
    }

    fn prepare_recommended_bonus_update(
        &self,
        year: i32,
        expected: &UserProfile,
        eligible_ids: &[String],
        confirmed: bool,
        expected_best: Option<&str>,
    ) -> Result<UserProfile, String> {
        let result = self.recommend_bonuses(year, expected, eligible_ids, confirmed)?;
        if result.best.separate_bonus_id.map(|id| id.to_string()).as_deref() != expected_best {
            return Err("推荐方案已变化，请重新比较。".into());
        }
        let mut updated = expected.clone();
        for entry in updated.bonus_entries.iter_mut().flatten().filter(|entry| entry.year == year) {
            entry.method = if Some(entry.id) == result.best.separate_bonus_id {
                xintiao_core::bonus::BonusMethod::Separate
            } else {
                xintiao_core::bonus::BonusMethod::Integrated
            };
        }
        self.compute(&updated, year)?;
        Ok(updated)
    }

    pub fn apply_bonus_recommendation(
        &mut self,
        year: i32,
        expected: &UserProfile,
        eligible_ids: &[String],
        confirmed: bool,
        expected_best: Option<&str>,
    ) -> Result<(), String> {
        let updated = self.prepare_recommended_bonus_update(year, expected, eligible_ids, confirmed, expected_best)?;
        self.save_profile(updated)
    }

    pub fn clock(&mut self, action: Action, expected: Option<xintiao_core::time_clock::ClockEntry>) -> Result<Option<String>, String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        if action == Action::OutConfirmed {
            clock::confirm_target(profile, expected.as_ref())?;
        }
        let now = current_instant();
        let holidays = if matches!(action, Action::Out | Action::OutConfirmed)
            && profile.clock_recording_enabled == Some(true)
            && profile.clock_auto_overtime_enabled == Some(true)
            && profile.follows_holidays
        {
            match profile.clock_entries.as_deref().unwrap_or(&[]).iter().find(|entry| entry.ended_at.is_none()) {
                Some(entry) => self.store.holidays(entry.work_date.year)
                    .map(|data| data.map(|year| year.by_date()))
                    .map_err(|error| ModelError::from(error).describe(None)),
                None => Ok(None),
            }
        } else {
            Ok(None)
        };
        let holiday_ref = holidays.as_ref().map(|value| value.as_ref()).map_err(Clone::clone);
        let (updated, notice) = clock::apply(profile, action, now, &self.time_zone, holiday_ref)?;
        self.save_profile(updated)?;
        self.unlock_clock_message = None;
        Ok(notice)
    }

    pub fn clock_record(&mut self, action: clock::RecordAction) -> Result<(), String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let updated = clock::record(profile, action, current_instant(), &self.time_zone)?;
        self.save_profile(updated)?;
        self.unlock_clock_message = None;
        Ok(())
    }

    pub fn clock_overtime_preview(&self, date: CivilDate) -> Result<clock::OvertimePreview, String> {
        if self.settings.blurred { return Err("请先恢复显示金额。".into()); }
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let holidays = self.calendar_holidays([date.year])?;
        clock::overtime_preview(profile, date, holidays.get(&date.year), &self.time_zone)
    }

    pub fn save_clock_overtime(
        &mut self,
        expected: clock::OvertimePreview,
        minutes: i32,
        kind: xintiao_core::overtime::OvertimeKind,
        paid_next_month: bool,
        is_compensated: bool,
        base_override: Option<xintiao_core::Money>,
        multiplier: Option<xintiao_core::Rate>,
        accept_missing_holidays: bool,
    ) -> Result<String, String> {
        if self.settings.blurred { return Err("请先恢复显示金额。".into()); }
        let date = expected.entry.work_date;
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let holidays = self.calendar_holidays([date.year])?;
        clock::check_overtime_preview(profile, &expected, holidays.get(&date.year), &self.time_zone)?;
        if expected.holidays_missing && !accept_missing_holidays {
            return Err("该年节假日未收录，请核对后确认按工作制估算。".into());
        }
        self.calendar_action(date, date, CalendarAction::Overtime {
            minutes, kind: Some(kind), paid_next_month, is_compensated, base_override, multiplier,
            accept_missing_holidays,
        })
    }

    #[cfg(target_os = "macos")]
    pub fn clock_on_unlock(&mut self, now: Instant) -> bool {
        let Some(profile) = self.profile.clone() else { return false };
        let timezone = TimeZone::system();
        self.time_zone = timezone.clone();
        match clock::unlock(&profile, now, &timezone, |updated| self.save_profile(updated)) {
            Ok(false) => false,
            Ok(true) => {
                self.unlock_clock_message = Some(match &self.problem {
                    Some(problem) => ClockMessage { text: format!("解锁打卡已记录，但{problem}"), is_error: true },
                    None => ClockMessage { text: "已在解锁时自动记录上班，请核对时间。".into(), is_error: false },
                });
                true
            }
            Err(error) => {
                self.unlock_clock_message = Some(ClockMessage { text: format!("解锁自动打卡失败：{error}"), is_error: true });
                true
            }
        }
    }

    pub fn salary_changes(
        &mut self,
        expected: Option<Vec<xintiao_core::user_profile::SalaryChange>>,
        changes: Vec<xintiao_core::user_profile::SalaryChange>,
    ) -> Result<(), String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let updated = crate::salary::update(profile, expected, changes)?;
        self.compute(&updated, self.local_date(current_instant()).year)?;
        self.save_profile(updated)
    }

    pub fn bonus_changes(
        &mut self,
        expected: Option<Vec<xintiao_core::bonus::BonusEntry>>,
        changes: Vec<xintiao_core::bonus::BonusEntry>,
    ) -> Result<(), String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let national = self.store.national().map_err(|error| ModelError::from(error).describe(None))?;
        let updated = crate::bonus::update(profile, &national, expected, changes)?;
        self.compute(&updated, self.local_date(current_instant()).year)?;
        self.save_profile(updated)
    }

    fn calendar_holidays(&self, years: impl IntoIterator<Item = i32>) -> Result<HolidaysByYear, String> {
        let mut holidays = HolidaysByYear::new();
        for year in years {
            if !(1..=9999).contains(&year) {
                return Err("日历年份无效。".into());
            }
            if let Some(data) = self.store.holidays(year).map_err(|error| ModelError::from(error).describe(None))? {
                holidays.insert(year, data.by_date());
            }
        }
        Ok(holidays)
    }

    pub fn calendar_days(&self, year: i32, month: i32) -> Result<(Vec<CalendarDay>, bool), String> {
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let holidays = self.calendar_holidays([year])?;
        let missing = !holidays.contains_key(&year);
        Ok((calendar::days(profile, year, month, &holidays)?, missing))
    }

    pub fn sick_preview(&self, request: SickPreviewRequest) -> Result<SickPreview, String> {
        if !(request.start.is_valid() && request.end.is_valid() && request.start <= request.end
            && request.end.day_number() - request.start.day_number() < 366) {
            return Err("请选择不超过 366 天的有效日期范围。".into());
        }
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let city = self.city_for_profile(profile, &profile.city_id)?;
        let holidays = self.calendar_holidays(request.start.year..=request.end.year)?;
        calendar::sick_preview(profile, &city, &request, &holidays)
    }

    pub fn calendar_action(&mut self, start: CivilDate, end: CivilDate, action: CalendarAction) -> Result<String, String> {
        if !(start.is_valid() && end.is_valid() && start <= end && end.day_number() - start.day_number() < 366) {
            return Err("请选择不超过 366 天的有效日期范围。".into());
        }
        let profile = self.profile.as_ref().ok_or("请先完成薪资设置。")?;
        let mut years: BTreeSet<i32> = (start.year..=end.year).collect();
        years.extend(profile.leave_entries.iter().flatten().map(|entry| entry.date.year));
        let holidays = self.calendar_holidays(years)?;
        let city = if matches!(&action, CalendarAction::Leave { expected_sick_preview: Some(_), .. }
            | CalendarAction::EditLeave { expected_sick_preview: Some(_), .. }) {
            Some(self.city_for_profile(profile, &profile.city_id)?)
        } else {
            None
        };
        let (updated, notice) = calendar::apply_with_city(profile, start, end, action, &holidays, city.as_ref())?;
        self.save_profile(updated)?;
        Ok(notice)
    }

    #[cfg(test)]
    pub fn update_settings(&mut self, patch: SettingsPatch) -> Result<(), String> {
        self.update_settings_authenticated(patch, false)
    }

    pub fn reveal_requires_auth(&self, patch: &SettingsPatch) -> Result<bool, String> {
        if patch.blurred == Some(false) && patch.expected_blur_generation != Some(self.privacy_generation) {
            return Err("隐私状态已变化，请重新确认是否显示金额。".into());
        }
        Ok(patch.blurred == Some(false) && self.settings.unblur_requires_auth)
    }

    pub fn update_settings_authenticated(&mut self, patch: SettingsPatch, authenticated: bool) -> Result<(), String> {
        if self.reveal_requires_auth(&patch)? && !authenticated {
            return Err("恢复显示金额前需要验证身份。".into());
        }
        if self.settings.blurred && self.settings.unblur_requires_auth && patch.unblur_requires_auth == Some(false) {
            return Err("请先验证身份并恢复显示金额，再关闭身份验证。".into());
        }
        let changes_blur = patch.blurred.is_some();
        let mut settings = self.settings.clone();
        patch.apply(&mut settings);
        settings.validate()?;
        self.settings_file.save(&settings)?;
        self.settings = settings;
        if changes_blur { self.privacy_generation += 1; }
        self.privacy_error = None;
        Ok(())
    }

    pub fn change_shortcuts(
        &mut self,
        expected: &crate::shortcuts::ShortcutSettings,
        updated: crate::shortcuts::ShortcutSettings,
    ) -> Result<(), String> {
        if &self.settings.shortcuts != expected {
            return Err("快捷键设置已变化，请重新打开设置。".into());
        }
        updated.validate()?;
        let mut settings = self.settings.clone();
        settings.shortcuts = updated;
        self.settings_file.save(&settings)?;
        self.settings = settings;
        Ok(())
    }

    #[cfg(any(test, target_os = "macos"))]
    pub fn blur_on_unlock(&mut self) -> bool {
        self.auto_blur(self.settings.auto_blur_on_screen_unlock)
    }

    #[cfg(any(test, target_os = "macos"))]
    pub fn blur_on_external_display(&mut self) -> bool {
        self.auto_blur(self.settings.auto_blur_on_external_display)
    }

    #[cfg(any(test, target_os = "macos"))]
    fn auto_blur(&mut self, enabled: bool) -> bool {
        if !enabled { return false }
        self.privacy_generation += 1;
        if self.settings.blurred { return true }
        self.settings.blurred = true;
        self.privacy_error = self.settings_file.save(&self.settings).err()
            .map(|error| format!("金额已隐藏，但无法保存隐私状态；下次启动后请检查：{error}"));
        true
    }

    pub fn set_payday_reminder_enabled(&mut self, enabled: bool) -> Result<(), String> {
        let mut settings = self.settings.clone();
        settings.payday_reminder_enabled = enabled;
        self.settings_file.save(&settings)?;
        self.settings = settings;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub fn set_hide_from_capture(&mut self, enabled: bool) -> Result<(), String> {
        let mut settings = self.settings.clone();
        settings.hide_from_capture = enabled;
        self.settings_file.save(&settings)?;
        self.settings = settings;
        Ok(())
    }

    pub fn set_reminder_status(&mut self, status: crate::reminders::ReminderStatus) -> bool {
        if self.reminder_status == status { return false }
        self.reminder_status = status;
        true
    }

    pub fn set_reminder_updating(&mut self, updating: bool) -> bool {
        if self.reminder_updating == updating { return false }
        self.reminder_updating = updating;
        true
    }

    pub fn payday_reminder_plan(
        &self, now: Instant, zone: &TimeZone, zone_name: &str,
    ) -> Result<Option<crate::reminders::ReminderPlan>, String> {
        let Some(profile) = &self.profile else { return Ok(None) };
        let computed = self.computed.as_ref().ok_or_else(|| self.problem.clone().unwrap_or_else(|| "当前档案无法计算发薪日。".into()))?;
        let adjustment = profile.payday_adjustment.unwrap_or_default();
        let dates = xintiao_core::payday::payday_reminder_dates(
            profile.payday, now, zone, crate::reminders::COUNT, adjustment, &computed.payday_calendar,
        ).map_err(|error| error.to_string())?;
        let dates: Vec<CivilDate> = dates.into_iter().map(|instant| instant.local(zone).map(|local| local.date)
            .ok_or_else(|| "无法确定发薪日提醒的本地日期。".to_string())).collect::<Result<_, _>>()?;
        let missing_holidays = adjustment != PaydayAdjustment::None && profile.follows_holidays
            && dates.iter().any(|date| computed.payday_missing_holiday_years.contains(&date.year));
        Ok(Some(crate::reminders::ReminderPlan { dates, time_zone: zone_name.into(), missing_holidays }))
    }

    /// 请假按计划工作日折算、补贴按出勤工作日计算时需要的节假日。
    fn leave_holidays(&self, profile: &UserProfile, year: i32) -> Result<HolidaysByYear, ModelError> {
        let mut years = BTreeSet::new();
        let rules = profile.leave_rules.clone().unwrap_or_else(LeaveRules::standard);
        if profile.follows_holidays && rules.day_divisor == DayDivisor::ScheduledWorkdays {
            years.extend(profile.leave_entries.iter().flatten().map(|e| e.date.year));
        }
        let needs_current_year = profile.allowances.iter().flatten().any(|a| {
            (a.mode == AllowanceMode::PerAttendedWorkday && profile.follows_holidays)
                || (a.mode == AllowanceMode::PerTripDay && a.exclude_holidays == Some(true))
        });
        if needs_current_year {
            years.insert(year);
        }
        let mut result = HolidaysByYear::new();
        for year in years {
            if let Some(holidays) = self.store.holidays(year)? {
                result.insert(year, holidays.by_date());
            }
        }
        Ok(result)
    }

    /// 失败时返回已经翻译好的说明。
    fn compute(&self, profile: &UserProfile, year: i32) -> Result<(NationalPolicy, Computed), String> {
        let national = self.store.national().map_err(|e| ModelError::from(e).describe(None))?;
        let city = self.city_for_profile(profile, &profile.city_id)?;
        let rest = || -> Result<Computed, ModelError> {
            let holidays = self.store.holidays(year)?;
            let current = holidays.as_ref().map(|h| h.by_date()).unwrap_or_default();
            let mut payday_holidays = current.clone();
            let mut missing_years: BTreeSet<i32> = if holidays.is_none() { BTreeSet::from([year]) } else { BTreeSet::new() };
            if profile.payday_adjustment.unwrap_or_default() != PaydayAdjustment::None && profile.follows_holidays {
                for holiday_year in (year - 2).max(1)..=(year + 5).min(9999) {
                    if holiday_year == year {
                        continue;
                    }
                    match self.store.holidays(holiday_year)? {
                        Some(data) => payday_holidays.extend(data.by_date()),
                        None => {
                            missing_years.insert(holiday_year);
                        }
                    }
                }
            }
            let leave_holidays = self.leave_holidays(profile, year)?;
            let clock_leave_results: Vec<LeaveResult> =
                profile.leave_results(&leave_holidays)?.into_iter().filter(|l| l.entry.date.year == year).collect();
            let project = |options: &YearInputOptions| -> Result<Vec<Option<MonthResult>>, ModelError> {
                let input = profile.year_input(year, &national, &city, options, &leave_holidays)?;
                Ok(year_projection::project(&input, &city, &national.tax_rules)?)
            };
            let input = profile.year_input(year, &national, &city, &YearInputOptions::default(), &leave_holidays)?;
            let months = year_projection::project(&input, &city, &national.tax_rules)?;
            let annual_trend = xintiao_core::annual_net_trend::AnnualNetTrend::calculate(&input, &months, &city, &national.tax_rules)
                .map_err(|error| describe_projection(&error, Some(&city)));
            let espp_summary = profile.espp_plans.as_ref().filter(|plans| !plans.is_empty()).map(|_| {
                xintiao_core::espp::EsppSummary::calculate(&input, &months, &city, &national.tax_rules)
                    .map_err(|error| describe_projection(&error, Some(&city)))
            });
            let mut without_trip = input;
            without_trip.allowances.retain(|a| a.allowance.mode != AllowanceMode::PerTripDay);
            let clock_payroll_months = year_projection::project(&without_trip, &city, &national.tax_rules)?;
            let base = YearInputOptions {
                include_overtime: false,
                include_leave: false,
                include_bonuses: false,
                include_equity_vests: false,
                include_trip_allowances: false,
            };
            Ok(Computed {
                calendar: profile.work_calendar(current),
                payday_calendar: profile.work_calendar(payday_holidays),
                payday_missing_holiday_years: missing_years,
                holidays_missing: holidays.is_none(),
                months,
                annual_trend,
                espp_summary,
                clock_months: project(&base)?,
                clock_leave_months: project(&YearInputOptions { include_leave: true, ..base })?,
                clock_bonus_months: project(&YearInputOptions { include_leave: true, include_bonuses: true, ..base })?,
                clock_payroll_months,
                clock_leave_results,
                city: city.clone(),
            })
        };
        match rest() {
            Ok(computed) => Ok((national, computed)),
            Err(error) => Err(error.describe(Some(&city))),
        }
    }

    fn recompute(&mut self, now: Instant) {
        let Some(profile) = self.profile.clone() else { return };
        let year = self.local_date(now).year;
        self.computed_year = year;
        match self.compute(&profile, year) {
            Ok((national, computed)) => {
                self.national = Some(national);
                self.computed = Some(computed);
                self.problem = None;
            }
            Err(message) => {
                self.computed = None;
                self.problem = Some(format!("计算失败：{message}"));
            }
        }
    }

    fn dashboard_for_basis(&self, now: Instant, basis: xintiao_core::user_profile::AmountBasis) -> Option<Dashboard> {
        let (profile, computed) = (self.profile.as_ref()?, self.computed.as_ref()?);
        let local = now.local(&self.time_zone)?;
        let mut input = DashboardInput::new(
            local.date,
            local.second_of_day(),
            basis,
            &computed.clock_months,
            &computed.calendar,
            &profile.schedule,
            profile.payday,
        );
        input.bonus_months = Some(&computed.clock_bonus_months);
        input.payday_adjustment = profile.payday_adjustment.unwrap_or_default();
        input.payday_calendar = Some(&computed.payday_calendar);
        if profile.clock_recording_enabled == Some(true) && profile.clock_earnings_enabled == Some(true) {
            input.clock_input = Some(ClockInput {
                now,
                entries: profile.clock_entries.as_deref().unwrap_or(&[]),
                time_zone: self.time_zone.clone(),
            });
        }
        input.leave = &computed.clock_leave_results;
        input.leave_months = Some(&computed.clock_leave_months);
        input.overtime_months = Some(&computed.clock_payroll_months);
        input.trip_months = Some(&computed.months);
        input.trip_dates = profile.business_trip_dates.as_ref();
        Some(Dashboard::make(&input))
    }

    /// 每秒调用一次：跨年时重新推演，并给出当前时刻的数字。
    pub fn tick(&mut self) -> (TickView, bool) {
        self.tick_at(current_instant())
    }

    fn tick_at(&mut self, now: Instant) -> (TickView, bool) {
        let year_changed = self.profile.is_some() && self.local_date(now).year != self.computed_year;
        if year_changed {
            self.recompute(now);
        }
        (self.tick_view(now), year_changed)
    }

    fn tick_view(&self, now: Instant) -> TickView {
        use xintiao_core::earnings_clock::WorkState;
        use xintiao_core::user_profile::AmountBasis;
        let dashboards = BasisDashboards {
            gross: self.dashboard_for_basis(now, AmountBasis::Gross),
            net_cash: self.dashboard_for_basis(now, AmountBasis::NetCash),
            net_with_housing_fund: self.dashboard_for_basis(now, AmountBasis::NetWithHousingFund),
        };
        let dashboard = match self.settings.basis {
            AmountBasis::Gross => &dashboards.gross,
            AmountBasis::NetCash => &dashboards.net_cash,
            AmountBasis::NetWithHousingFund => &dashboards.net_with_housing_fund,
        }.clone();
        let paid_per_day = self.profile.as_ref().map_or(0, |p| p.schedule.paid_seconds_per_day());
        let day_progress = match &dashboard {
            Some(d) if paid_per_day > 0 => f64::from(d.snapshot.paid_seconds_today) / f64::from(paid_per_day),
            _ => 0.0,
        };
        let on_leave = dashboard.as_ref().is_some_and(|d| {
            self.computed
                .as_ref()
                .is_some_and(|c| c.clock_leave_results.iter().any(|l| l.entry.date == d.snapshot.work_date))
        });
        let earning = dashboard.as_ref().is_some_and(|d| {
            d.snapshot.amount_available
                && matches!(d.snapshot.state, WorkState::Working { .. } | WorkState::ClockedIn { .. })
        });
        TickView {
            at_ms: (now.unix_seconds() * 1000.0) as i64,
            today: self.local_date(now),
            dashboard,
            dashboards,
            day_progress,
            on_leave,
            earning,
            can_undo_clock: self.profile.as_ref().is_some_and(|profile| {
                xintiao_core::time_clock::undo_candidate(profile, now).is_some()
            }),
            missed_clock_out: self.profile.as_ref().and_then(|profile| {
                xintiao_core::time_clock::missed_clock_out(
                    profile.clock_entries.as_deref().unwrap_or(&[]), &profile.schedule, now, &self.time_zone,
                )
            }),
        }
    }

    pub fn next_revision(&self) -> u64 {
        self.view_revision.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    pub fn view(&self) -> AppView {
        let computed = self.computed.as_ref();
        let payday_adjusted = self.profile.as_ref().is_some_and(|p| {
            p.follows_holidays && p.payday_adjustment.unwrap_or_default() != PaydayAdjustment::None
        });
        AppView {
            revision: self.next_revision(),
            privacy_generation: self.privacy_generation,
            needs_onboarding: self.needs_onboarding(),
            problem: self.problem.clone(),
            settings: self.settings.clone(),
            cities: self.cities.iter().map(|c| CityChoice { id: c.id.clone(), name: c.name.clone(), province: c.province.clone(), reference_year: c.reference_year.clone() })
                .chain(self.profile.as_ref().filter(|profile| profile.city_id == xintiao_core::custom_city::CUSTOM_CITY_ID)
                    .and_then(|profile| profile.custom_city_policy.as_ref())
                    .map(|city| CityChoice { id: xintiao_core::custom_city::CUSTOM_CITY_ID.into(), name: city.name.clone(), province: city.province.clone(), reference_year: None }))
                .chain(self.profile.as_ref().filter(|profile| !self.cities.iter().any(|city| city.id == profile.city_id))
                    .and_then(|profile| profile.city_id.strip_prefix("province:").and_then(|rest| rest.split_once(':'))
                        .map(|(province, name)| CityChoice { id: profile.city_id.clone(), name: name.into(), province: Some(province.into()), reference_year: None })))
                .collect(),
            profile: self.profile.clone(),
            is_macos: cfg!(target_os = "macos"),
            unlock_clock_supported: cfg!(target_os = "macos"),
            unlock_clock_message: self.unlock_clock_message.clone(),
            city_name: computed.map(|c| c.city.name.clone()),
            computed_year: self.computed_year,
            holidays_missing: computed.is_some_and(|c| c.holidays_missing),
            payday_holidays_missing: payday_adjusted
                && computed.is_some_and(|c| {
                    [self.computed_year, self.computed_year + 1]
                        .iter()
                        .any(|y| c.payday_missing_holiday_years.contains(y))
                }),
            months: computed.map(|c| c.months.clone()).unwrap_or_default(),
            annual_bill: computed.map(|c| AnnualBillView::new(&c.months)),
            annual_trend: computed.and_then(|c| c.annual_trend.as_ref().ok()).cloned(),
            annual_trend_error: computed.and_then(|c| c.annual_trend.as_ref().err()).cloned(),
            espp_summary: computed.and_then(|c| c.espp_summary.as_ref()).and_then(|result| result.as_ref().ok()).cloned(),
            espp_summary_error: computed.and_then(|c| c.espp_summary.as_ref()).and_then(|result| result.as_ref().err()).cloned(),
            quote_refreshing: self.quote_refreshing,
            quote_error: self.quote_error.clone(),
            reminder_supported: cfg!(target_os = "macos"),
            reminder_status: self.reminder_status.clone(),
            reminder_updating: self.reminder_updating,
            privacy_error: self.privacy_error.clone(),
            capture_supported: cfg!(target_os = "macos"),
            tick: self.tick_view(current_instant()),
        }
    }

    /// 菜单栏（或托盘提示）上显示的文字；None 表示只显示图标。
    pub fn tray_text(&self, tick: &TickView) -> Option<String> {
        let Some(d) = &tick.dashboard else {
            return self.problem.as_ref().map(|_| "!".to_string());
        };
        let available = d.snapshot.amount_available;
        let amount =
            || if self.settings.blurred { HIDDEN.to_string() } else { format_money(d.snapshot.today, 2) };
        match self.settings.menu_bar_style {
            MenuBarStyle::Icon => None,
            MenuBarStyle::Progress => {
                Some(if available { format!("{}%", (tick.day_progress * 100.0) as i64) } else { "—".into() })
            }
            MenuBarStyle::Amount => Some(if available { format!("¥ {}", amount()) } else { "—".into() }),
            MenuBarStyle::IconAmount => Some(if available { amount() } else { "—".into() }),
        }
    }

    /// 菜单栏是否显示图标：只显示金额的样式在有数字时不带图标。
    pub fn tray_shows_icon(&self, tick: &TickView) -> bool {
        self.settings.menu_bar_style != MenuBarStyle::Amount || tick.dashboard.is_none()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rust_decimal::Decimal;
    use xintiao_core::Money;
    use xintiao_core::user_profile::AmountBasis;

    use super::*;

    /// 用仓库里的正式政策数据和一个不落盘的档案构造模型。
    fn model_with(profile: UserProfile) -> Model {
        let scratch = std::env::temp_dir().join(format!("xintiao-model-test-{}", std::process::id()));
        let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data");
        let mut model = Model::new(
            PolicyStore::new(data, scratch.join("policy")),
            ProfileStorage::new(scratch.join("profile.bin"), "app.xintiao.model-test"),
            SettingsFile::new(scratch.join("settings.json")),
        );
        assert_eq!(model.problem, None);
        assert!(model.needs_onboarding());
        model.profile = Some(profile);
        model.recompute(current_instant());
        model
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires access to the operating system credential store"]
    fn unlock_clock_persists_and_survives_undo_without_duplicate() {
        let suffix = format!("{}-{}", std::process::id(), jiff::Timestamp::now().as_nanosecond());
        let service = format!("app.xintiao.unlock-test.{suffix}");
        let directory = std::env::temp_dir().join(format!("xintiao-unlock-test-{suffix}"));
        let credential = keyring::Entry::new(&service, "profile-key").unwrap();
        assert!(matches!(credential.get_secret(), Err(keyring::Error::NoEntry)));
        assert!(!directory.exists());
        struct Cleanup { service: String, directory: PathBuf }
        impl Drop for Cleanup {
            fn drop(&mut self) {
                if let Ok(entry) = keyring::Entry::new(&self.service, "profile-key") {
                    let _ = entry.delete_credential();
                }
                let _ = std::fs::remove_dir_all(&self.directory);
            }
        }
        let _cleanup = Cleanup { service: service.clone(), directory: directory.clone() };
        let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data");
        let mut model = Model::new(
            PolicyStore::new(data, directory.join("policy")),
            ProfileStorage::new(directory.join("profile.bin"), &service),
            SettingsFile::new(directory.join("settings.json")),
        );
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        profile.clock_recording_enabled = Some(true);
        profile.clock_unlock_enabled = Some(true);
        model.save_profile(profile).unwrap();
        let now = current_instant();
        assert!(model.clock_on_unlock(now));
        let stored = model.storage.load().unwrap().unwrap();
        assert_eq!(stored.clock_entries.as_ref().unwrap()[0].started_at, now);
        assert!(model.view().unlock_clock_message.as_ref().is_some_and(|message| !message.is_error));
        assert!(!model.clock_on_unlock(now.adding(1.0)));
        model.clock(Action::Undo, None).unwrap();
        let stored = model.storage.load().unwrap().unwrap();
        assert!(stored.clock_entries.as_deref().unwrap_or(&[]).is_empty());
        assert!(stored.last_unlock_clock_in_date.is_some());
        assert!(!model.clock_on_unlock(now.adding(2.0)));
    }

    #[test]
    fn format_money_rounds_down_and_groups() {
        let d = |text: &str| text.parse::<Decimal>().unwrap();
        assert_eq!(format_money(d("1234567.899"), 2), "1,234,567.89");
        assert_eq!(format_money(d("0.005"), 2), "0.00");
        assert_eq!(format_money(d("999.9"), 0), "999");
        assert_eq!(format_money(d("-1234.561"), 2), "-1,234.57");
        assert_eq!(format_money(d("0.03472222"), 4), "0.0347");
    }

    #[test]
    fn tick_provides_independent_basis_dashboards_at_the_same_instant() {
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let mut model = model_with(profile);
        let now = current_instant();
        let tick = model.tick_view(now);
        assert_eq!(tick.dashboards.gross, model.dashboard_for_basis(now, AmountBasis::Gross));
        assert_eq!(tick.dashboards.net_cash, model.dashboard_for_basis(now, AmountBasis::NetCash));
        assert_eq!(tick.dashboards.net_with_housing_fund, model.dashboard_for_basis(now, AmountBasis::NetWithHousingFund));
        assert_eq!(tick.dashboard, tick.dashboards.gross);
        model.settings.basis = AmountBasis::NetCash;
        let net = model.tick_view(now);
        assert_eq!(net.dashboard, tick.dashboards.net_cash);
        assert_eq!(net.dashboards.gross, tick.dashboards.gross);
    }

    #[test]
    fn invalid_panel_settings_do_not_change_saved_settings() {
        let mut model = model_with(UserProfile::new("beijing", Money::from_yuan(20_000)));
        let path = std::env::temp_dir().join(format!("xintiao-panel-settings-{}.json", uuid::Uuid::new_v4()));
        model.settings_file = SettingsFile::new(path.clone());
        let before = model.settings.clone();
        assert!(model.update_settings(SettingsPatch { basis_tabs: Some(vec![AmountBasis::NetCash]), ..Default::default() }).is_err());
        assert_eq!(model.settings, before);
        assert!(!path.exists());
        model.update_settings(SettingsPatch {
            basis: Some(AmountBasis::NetCash),
            basis_tabs: Some(vec![AmountBasis::Gross, AmountBasis::NetCash]),
            keep_in_dock: Some(true),
            ..Default::default()
        }).unwrap();
        assert_eq!(model.settings_file.load().unwrap(), model.settings);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn tick_exposes_missed_clock_out_even_when_recording_is_disabled() {
        let timezone = TimeZone::UTC;
        let date = CivilDate::new(2026, 11, 18);
        let start = xintiao_core::time_clock::parse_local(date, "09:30", &timezone).unwrap();
        let now = xintiao_core::time_clock::parse_local(date.adding_days(1), "09:00", &timezone).unwrap();
        let mut profile = UserProfile::new("beijing", Money::from_yuan(30_000));
        profile.clock_recording_enabled = Some(false);
        profile.clock_entries = Some(vec![xintiao_core::time_clock::ClockEntry {
            work_date: date, started_at: start, ended_at: None,
        }]);
        let mut model = model_with(profile);
        model.time_zone = timezone;
        let tick = serde_json::to_value(model.tick_view(now)).unwrap();
        assert_eq!(tick["missedClockOut"]["entry"]["workDate"], "2026-11-18");
        assert!(tick["missedClockOut"]["suggestedEnd"].is_number());
    }

    #[test]
    fn clock_overtime_save_requires_confirmation_and_rejects_stale_preview_before_writing() {
        let timezone = TimeZone::UTC;
        let date = CivilDate::new(2028, 11, 20);
        let start = xintiao_core::time_clock::parse_local(date, "09:30", &timezone).unwrap();
        let end = xintiao_core::time_clock::parse_local(date, "20:00", &timezone).unwrap();
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        profile.clock_entries = Some(vec![xintiao_core::time_clock::ClockEntry {
            work_date: date, started_at: start, ended_at: Some(end),
        }]);
        let mut model = model_with(profile);
        model.time_zone = timezone;
        let preview = model.clock_overtime_preview(date).unwrap();
        assert!(preview.holidays_missing);
        let save = |model: &mut Model, expected, accept| model.save_clock_overtime(
            expected, 60, xintiao_core::overtime::OvertimeKind::Weekday, false, false, None, None, accept,
        );
        assert!(save(&mut model, preview.clone(), false).unwrap_err().contains("节假日未收录"));
        model.profile.as_mut().unwrap().clock_entries.as_mut().unwrap()[0].ended_at = Some(end.adding(60.0));
        assert!(save(&mut model, preview.clone(), true).unwrap_err().contains("重新估算"));
        model.settings.blurred = true;
        assert!(save(&mut model, preview, true).unwrap_err().contains("恢复显示"));
        assert!(model.profile.as_ref().unwrap().overtime_entries.is_none());
    }

    #[test]
    fn salary_and_bonus_edits_do_not_save_when_payroll_cannot_be_calculated() {
        let profile = UserProfile::new("unknown-city", Money::from_yuan(20_000));
        let mut model = model_with(profile.clone());
        let change = xintiao_core::user_profile::SalaryChange {
            year: 2026, month: 6, salary: Money::from_yuan(25_000),
        };
        assert!(model.salary_changes(None, vec![change]).is_err());
        let bonus = xintiao_core::bonus::BonusEntry::new(
            2026, 6, "奖金", Money::from_yuan(10_000), xintiao_core::bonus::BonusMethod::Integrated,
        );
        assert!(model.bonus_changes(None, vec![bonus]).is_err());
        assert_eq!(model.profile, Some(profile));
    }

    #[test]
    fn valid_salary_and_bonus_changes_pass_payroll_preflight() {
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let model = model_with(profile.clone());
        let year = 2026;
        let change = xintiao_core::user_profile::SalaryChange { year, month: 6, salary: Money::from_yuan(25_000) };
        let updated = crate::salary::update(&profile, None, vec![change]).unwrap();
        let national = model.store.national().unwrap();
        let bonus = xintiao_core::bonus::BonusEntry::new(
            year, 6, "奖金", Money::from_yuan(10_000), xintiao_core::bonus::BonusMethod::Integrated,
        );
        let updated = crate::bonus::update(&updated, &national, None, vec![bonus]).unwrap();
        assert!(model.compute(&updated, year).is_ok());
    }

    /// 界面按这些字段名读取；改动序列化写法时这里会先失败。
    #[test]
    fn view_matches_the_shape_the_frontend_reads() {
        let model = model_with(UserProfile::new("beijing", Money::from_yuan(30_000)));
        assert_eq!(model.problem, None);
        let view = serde_json::to_value(model.view()).unwrap();
        assert_eq!(view["needsOnboarding"], false);
        assert_eq!(view["cityName"], "北京");
        assert_eq!(view["profile"]["cityID"], "beijing");
        assert_eq!(view["profile"]["monthlySalary"], "30000.00");
        assert_eq!(view["settings"]["basis"], "gross");
        assert_eq!(view["settings"]["menuBarStyle"], "amount");
        assert!(view["cities"].as_array().unwrap().iter().any(|c| c["id"] == "beijing" && c["name"] == "北京"));

        let months = view["months"].as_array().unwrap();
        assert_eq!(months.len(), 12);
        let january = &months[0];
        assert_eq!(january["gross"], "30000.00");
        for key in ["employeeInsurance", "netCash", "housingFundDeposit", "separateBonusTax", "equityTax"] {
            assert!(january[key].is_string(), "{key} 应是金额字符串：{january}");
        }
        assert!(january["tax"]["tax"].is_string() && january["tax"]["rate"].is_string());
        assert!(january["bracketJumped"].is_boolean());

        let tick = &view["tick"];
        assert!(tick["atMs"].is_i64() && tick["today"].is_string() && tick["earning"].is_boolean());
        let snapshot = &tick["dashboard"]["snapshot"];
        assert!(snapshot["state"]["kind"].is_string(), "工作状态应带 kind 标签：{snapshot}");
        for key in ["today", "perSecond", "monthToDate"] {
            assert!(snapshot[key].is_string(), "{key} 应是十进制字符串：{snapshot}");
        }
        assert!(tick["dashboard"]["yearToDate"].is_string());
        assert!(tick["dashboard"]["daysToPayday"].is_i64());
    }

    #[test]
    fn reference_city_is_available_in_the_normal_model_and_computes() {
        let model = model_with(UserProfile::new("estimate-gz", Money::from_yuan(20_000)));
        let view = model.view();
        assert_eq!(view.problem, None);
        assert_eq!(view.city_name.as_deref(), Some("广州"));
        assert!(view.cities.iter().any(|city| city.id == "estimate-gz" && city.reference_year.is_some()));
        assert!(view.tick.dashboard.is_some());
        assert_eq!(view.months.len(), 12);
    }

    #[test]
    fn annual_bill_view_uses_current_projection_and_counts_only_employed_months() {
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        profile.start_year = Some(2026);
        profile.start_month = 7;
        let mut model = model_with(profile);
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let view = serde_json::to_value(model.view()).unwrap();
        assert_eq!(view["annualBill"]["bill"]["employmentMonths"], 6);
        assert_eq!(view["annualBill"]["bill"]["gross"], "120000.00");
        assert_eq!(view["annualBill"]["flow"]["gross"], "120000.00");
        assert_eq!(view["annualBill"]["bill"]["netCash"], view["annualBill"]["flow"]["netCash"]);
        assert!(view["annualBill"]["canShowComposition"].is_boolean());
        assert!(view["annualBill"]["leaveHolidayEstimate"].is_boolean());
    }

    #[test]
    fn annual_trend_view_exposes_monthly_net_and_bonus_increment() {
        use xintiao_core::bonus::{BonusEntry, BonusMethod};
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        profile.start_year = Some(2026);
        profile.start_month = 3;
        profile.bonus_entries = Some(vec![BonusEntry::new(2026, 6, "奖金", Money::from_yuan(10_000), BonusMethod::Integrated)]);
        let mut model = model_with(profile);
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let view = model.view();
        let trend = view.annual_trend.unwrap();
        assert_eq!(trend.len(), 12);
        assert!(trend[0].is_none());
        assert_eq!(trend[5].unwrap().net_cash, view.months[5].as_ref().unwrap().net_cash);
        assert!(trend[5].unwrap().bonus_increment.unwrap() > Money::ZERO);
        assert!(view.annual_trend_error.is_none());
    }

    #[test]
    fn payslip_detail_and_reconciliation_use_selected_current_month() {
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let mut model = model_with(profile.clone());
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let detail = model.payslip_detail(2026, 1, &profile).unwrap();
        assert!(detail.text.contains("2026 年 1 月工资明细（估算）"));
        assert!(detail.text.contains("到手现金：15182.09 元"));
        assert!(!detail.sources.is_empty());
        assert_eq!(detail.flow.gross, Money::from_yuan(20_000));
        assert_eq!(detail.flow.net_cash, Money::from_fen(1_518_209));
        assert!(detail.can_show_composition);
        let comparison = model.reconcile_payslip(2026, 1, &profile, Money::from_yuan(16_000)).unwrap();
        assert_eq!(comparison.estimated, Money::from_fen(1_518_209));
        assert_eq!(comparison.difference, Money::from_fen(81_791));
        assert!(model.payslip_detail(2026, 13, &profile).is_err());
        let mut stale = profile.clone();
        stale.monthly_salary = Money::from_yuan(30_000);
        assert!(model.payslip_detail(2026, 1, &stale).is_err());
        model.settings.blurred = true;
        assert!(model.reconcile_payslip(2026, 1, &profile, Money::ZERO).is_err());
    }

    #[test]
    fn payslip_explains_overtime_using_work_month_caps_and_payment_month() {
        use xintiao_core::overtime::{OvertimeEntry, OvertimeKind, OvertimeRules};
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let mut rules = OvertimeRules::standard();
        rules.monthly_cap_minutes = Some(180);
        profile.overtime_rules = Some(rules);
        profile.overtime_entries = Some(vec![
            OvertimeEntry::new(CivilDate::new(2026, 1, 5), 120, OvertimeKind::Weekday),
            OvertimeEntry { paid_next_month: true, ..OvertimeEntry::new(CivilDate::new(2026, 1, 6), 120, OvertimeKind::RestDay) },
        ]);
        let mut model = model_with(profile.clone());
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let february = model.payslip_detail(2026, 2, &profile).unwrap();
        assert_eq!(february.overtime.len(), 1);
        let detail = &february.overtime[0];
        assert_eq!(detail.entry.date, CivilDate::new(2026, 1, 6));
        assert_eq!(detail.paid_minutes, 60);
        assert_eq!(detail.monthly_remaining_minutes, Some(60));
        assert_eq!(detail.base, Money::from_yuan(17_400));
        assert_eq!(detail.fee, Money::from_yuan(200));
        assert!(february.text.contains("2026-01-06"));
        assert!(february.text.contains("月封顶"));
    }

    #[test]
    fn unknown_city_is_reported_instead_of_showing_amounts() {
        let model = model_with(UserProfile::new("nowhere", Money::from_yuan(30_000)));
        assert_eq!(
            model.problem.as_deref(),
            Some("计算失败：政策库不包含城市「nowhere」，请在设置中重新选择工作城市。")
        );
        let view = model.view();
        assert!(view.months.is_empty() && view.tick.dashboard.is_none());
        assert_eq!(model.tray_text(&view.tick).as_deref(), Some("!"));
    }

    #[test]
    fn tray_text_follows_style_and_blur() {
        let mut model = model_with(UserProfile::new("beijing", Money::from_yuan(30_000)));
        let tick = model.view().tick;
        assert!(model.tray_text(&tick).unwrap().starts_with("¥ "));
        assert!(!model.tray_shows_icon(&tick));
        model.settings.blurred = true;
        assert_eq!(model.tray_text(&tick).as_deref(), Some("¥ ••••"));
        model.settings.menu_bar_style = MenuBarStyle::Icon;
        assert_eq!(model.tray_text(&tick), None);
        assert!(model.tray_shows_icon(&tick));
        model.settings.menu_bar_style = MenuBarStyle::Progress;
        assert!(model.tray_text(&tick).unwrap().ends_with('%'));
    }

    /// 首次引导界面提交的档案原样能被后端读懂并算出结果。
    #[test]
    fn onboarding_payload_from_the_frontend_is_accepted() {
        let payload = r#"{"cityID":"beijing","monthlySalary":"30000.5","startMonth":1,"startYear":2026,
            "lastAnnualReviewYear":2026,"insuranceOverrides":{},"insuranceChoices":{},"enabledOptionalItems":[],
            "specialDeductions":[],"schedule":{"start":34200,"end":66600,"lunchStart":43200,"lunchEnd":46800,
            "lunchPaid":false},"weekPattern":{"bigSmallWeek":{"bigWeekContaining":"2026-11-22"}},
            "followsHolidays":true,"dayOverrides":[],"payday":10}"#;
        let profile: UserProfile = serde_json::from_str(payload).unwrap();
        assert_eq!(profile.monthly_salary, Money::from_fen(3_000_050));
        let model = model_with(profile);
        assert_eq!(model.problem, None);
        assert_eq!(model.view().months.len(), 12);
    }

    #[test]
    fn custom_city_is_used_by_projection_insurance_what_if_and_backup() {
        use xintiao_core::city_policy::InsuranceKind;
        use xintiao_core::custom_city::{CustomCityItem, CustomCityPolicy, CustomCityVersion, CUSTOM_CITY_ID};
        use xintiao_core::Rate;
        let year = current_instant().local(&TimeZone::system()).unwrap().date.year;
        let items = [
            (InsuranceKind::Pension, "0.08", "0.16"),
            (InsuranceKind::Medical, "0.02", "0.08"),
            (InsuranceKind::Unemployment, "0.005", "0.005"),
            (InsuranceKind::Injury, "0", "0.002"),
            (InsuranceKind::Maternity, "0", "0.008"),
            (InsuranceKind::HousingFund, "0.12", "0.12"),
        ].into_iter().map(|(kind, employee, employer)| CustomCityItem {
            kind, base_min: Money::from_yuan(2000), base_max: Money::from_yuan(30000),
            no_base_clamp: false,
            employee_rate: Rate::parse(employee).unwrap(), employer_rate: Rate::parse(employer).unwrap(),
            employee_fixed: Money::ZERO, employer_fixed: Money::ZERO,
            employer_base: None, employer_base_min: None, employer_base_max: None,
            annual_fixed_month: None, employee_annual_fixed: None, employer_annual_fixed: None,
            rounding: xintiao_core::city_policy::RoundingUnit::Fen,
        }).collect();
        let mut profile = UserProfile::new(CUSTOM_CITY_ID, Money::from_yuan(20_000));
        profile.custom_city_policy = Some(CustomCityPolicy {
            name: "示例市".into(), province: Some("四川".into()), rent_deduction: Money::from_yuan(1100),
            versions: vec![CustomCityVersion {
                effective_from: CivilDate::new(year, 1, 1), effective_to: CivilDate::new(year, 12, 31),
                exempt_base_cap: Money::from_yuan(30000), minimum_wage: Money::from_yuan(2000), items,
            }],
        });
        let housing = &mut profile.custom_city_policy.as_mut().unwrap().versions[0].items[5];
        housing.employer_base = Some(Money::from_yuan(25000));
        housing.employer_base_min = Some(Money::from_yuan(5000));
        housing.employer_base_max = Some(Money::from_yuan(22000));
        housing.annual_fixed_month = Some(3);
        housing.employee_annual_fixed = Some(Money::from_yuan(120));
        housing.employer_annual_fixed = Some(Money::ZERO);
        let model = model_with(profile.clone());
        assert_eq!(model.problem, None);
        assert_eq!(model.view().city_name.as_deref(), Some("示例市"));
        assert_eq!(model.insurance_policy().unwrap().items.len(), 6);
        assert!(model.what_if(year, &profile, CUSTOM_CITY_ID, Default::default()).is_ok());
        assert!(model.payslip_detail(year, 1, &profile).is_ok());
        let backup = model.backup_contents().unwrap();
        let encrypted = crate::backup::encrypt(&backup, "test-password").unwrap();
        let restored = crate::backup::decrypt(&encrypted, "test-password").unwrap();
        assert_eq!(restored.profile, profile);
        assert!(model.prepare_backup_restore(&restored, &model.backup_baseline()).is_ok());
        let mut invalid = restored;
        invalid.profile.custom_city_policy.as_mut().unwrap().versions[0].items.pop();
        assert!(model.prepare_backup_restore(&invalid, &model.backup_baseline()).is_err());
        let mut expired = profile;
        expired.custom_city_policy.as_mut().unwrap().versions[0].effective_to = CivilDate::new(year, 6, 30);
        assert!(model.compute(&expired, year).is_err());
    }

    #[test]
    fn employment_month_recalculates_and_rejects_stale_or_conflicting_records() {
        use xintiao_core::leave::{LeaveDuration, LeaveEntry, LeaveKind};
        use xintiao_core::Rate;
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        profile.start_year = Some(2026);
        let mut model = model_with(profile.clone());
        model.computed_year = 2026;
        let updated = model.prepare_employment_start(Some(2026), 1, 2026, 3).unwrap();
        let months = model.compute(&updated, 2026).unwrap().1.months;
        assert!(months[0].is_none() && months[1].is_none() && months[2].is_some());
        assert!(model.prepare_employment_start(Some(2025), 1, 2026, 3).is_err());
        profile.leave_entries = Some(vec![LeaveEntry::new(
            CivilDate::new(2026, 2, 2), LeaveKind::Paid, LeaveDuration::FullDay, Rate::parse("1").unwrap(),
        )]);
        model.profile = Some(profile);
        assert!(model.prepare_employment_start(Some(2026), 1, 2026, 3).unwrap_err().contains("请假日期"));
        assert_eq!(model.profile.as_ref().unwrap().start_month, 1);
    }

    #[test]
    fn special_deductions_change_withholding_without_changing_salary() {
        use xintiao_core::special_deductions::{SpecialDeductionEntry, SpecialDeductionKind};
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let model = model_with(profile.clone());
        let before = model.compute(&profile, 2026).unwrap().1.months[0].clone().unwrap();
        let updated = model.prepare_deductions_update(
            &[], vec![SpecialDeductionEntry::new(SpecialDeductionKind::HousingRent)],
        ).unwrap();
        let after = model.compute(&updated, 2026).unwrap().1.months[0].clone().unwrap();
        assert_eq!(after.gross, before.gross);
        assert!(after.tax.tax < before.tax.tax);
        assert!(model.prepare_deductions_update(&updated.special_deductions, vec![]).is_err());
    }

    #[test]
    fn payroll_adjustments_update_only_selected_months_and_reject_stale_changes() {
        use xintiao_core::payroll_adjustment::{AdjustmentKind, PayrollAdjustment};
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let model = model_with(profile.clone());
        let item = PayrollAdjustment::new("餐补", AdjustmentKind::TaxableAddition, Money::from_yuan(1000), 2, 3);
        let updated = model.prepare_adjustments_update(None, vec![item.clone()]).unwrap();
        let months = model.compute(&updated, model.computed_year).unwrap().1.months;
        assert_eq!(months[0].as_ref().unwrap().gross, Money::from_yuan(20_000));
        assert_eq!(months[1].as_ref().unwrap().gross, Money::from_yuan(21_000));
        assert!(model.prepare_adjustments_update(Some(vec![item.clone()]), vec![]).is_err());
        assert!(model.prepare_adjustments_update(None, vec![item.clone(), item]).is_err());
        assert!(profile.payroll_adjustments.is_none());
    }

    #[test]
    fn allowance_changes_recalculate_and_reject_stale_or_invalid_entries() {
        use xintiao_core::allowance::{Allowance, AllowanceCategory, AllowanceMode};
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let model = model_with(profile.clone());
        let mut item = Allowance::new("餐补", AllowanceCategory::Recurring, AllowanceMode::Monthly, true);
        item.amount = Some(Money::from_yuan(1_000));
        item.from_month = 2;
        item.to_month = 3;
        let updated = model.prepare_allowances_update(None, vec![item.clone()]).unwrap();
        let months = model.compute(&updated, model.computed_year).unwrap().1.months;
        assert_eq!(months[0].as_ref().unwrap().gross, Money::from_yuan(20_000));
        assert_eq!(months[1].as_ref().unwrap().gross, Money::from_yuan(21_000));
        assert!(model.prepare_allowances_update(Some(vec![item.clone()]), vec![]).is_err());
        assert!(model.prepare_allowances_update(None, vec![item.clone(), item.clone()]).is_err());
        item.amount = None;
        assert!(model.prepare_allowances_update(None, vec![item]).is_err());
        assert!(profile.allowances.is_none());
    }

    #[test]
    fn equity_grant_update_keeps_stock_value_out_of_cash_and_checks_confirmation() {
        use xintiao_core::equity_grant::{EquityGrant, GrantSource, Tranche};
        use xintiao_core::espp::TaxMethod;
        use xintiao_core::Rate;
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let mut model = model_with(profile.clone());
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let mut tranche = Tranche::new(CivilDate::new(2026, 6, 1), Rate::parse("10").unwrap());
        tranche.taxable_value = Some(Money::from_yuan(12_000));
        let mut grant = EquityGrant::new("RSU", GrantSource::Onboarding, Rate::parse("10").unwrap(), TaxMethod::Integrated, vec![tranche]);
        let before = model.compute(&profile, 2026).unwrap().1.months[5].clone().unwrap();
        let updated = model.prepare_equity_update(None, vec![grant.clone()], false).unwrap();
        let after = model.compute(&updated, 2026).unwrap().1.months[5].clone().unwrap();
        assert_eq!(after.gross, before.gross);
        assert!(after.total_tax() > before.total_tax());
        assert!(after.net_cash < before.net_cash);
        assert!(model.prepare_equity_update(Some(vec![grant.clone()]), vec![], false).is_err());
        grant.tax_method = TaxMethod::Separate;
        assert!(model.prepare_equity_update(None, vec![grant.clone()], false).is_err());
        assert!(model.prepare_equity_update(None, vec![grant.clone()], true).is_ok());
        grant.tranches[0].date = CivilDate::new(2028, 1, 1);
        assert!(model.prepare_equity_update(None, vec![grant.clone()], true).is_err());
        model.settings.blurred = true;
        assert!(model.prepare_equity_update(None, vec![grant], true).is_err());
        assert!(profile.equity_grants.is_none());
    }

    #[test]
    fn espp_changes_recalculate_contributions_and_preserve_stale_data() {
        use xintiao_core::espp::{EsppPlan, TaxMethod};
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let mut model = model_with(profile.clone());
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let mut plan: EsppPlan = serde_json::from_value(serde_json::json!({
            "id": "ff000000-0000-4000-8000-000000000001",
            "name": "测试计划", "market": "manual", "code": "", "currency": "CNY",
            "contributionRate": "0.1", "discountRate": "0.15", "lookback": false,
            "startYear": 2026, "startMonth": 1, "periodMonths": 6, "wholeShares": true,
            "taxMethod": "integrated",
            "quote": { "price": "100", "priceDate": "2026-01-01", "fxRate": "1", "fxDate": "2026-01-01", "manual": true }
        })).unwrap();
        let baseline = model.compute(&profile, 2026).unwrap().1.months;
        let updated = model.prepare_espp_update(None, vec![plan.clone()], false).unwrap();
        let months = model.compute(&updated, 2026).unwrap().1.months;
        assert_eq!(months[0].as_ref().unwrap().net_cash, baseline[0].as_ref().unwrap().net_cash - Money::from_yuan(2_000));
        assert!(months[5].as_ref().unwrap().espp[0].purchase.as_ref().unwrap().estimate.is_some());
        assert!(model.prepare_espp_update(Some(vec![plan.clone()]), vec![], false).is_err());
        assert!(model.prepare_espp_update(None, vec![plan.clone(), plan.clone()], false).is_err());
        plan.tax_method = TaxMethod::Separate;
        assert!(model.prepare_espp_update(None, vec![plan.clone()], false).is_err());
        assert!(model.prepare_espp_update(None, vec![plan], true).is_ok());
        assert!(profile.espp_plans.is_none());
    }

    #[test]
    fn quote_refresh_recalculates_without_overwriting_concurrent_edits() {
        use xintiao_core::espp::EsppPlan;
        let plan: EsppPlan = serde_json::from_value(serde_json::json!({
            "id": "ff000000-0000-4000-8000-000000000001",
            "name": "测试", "market": "shanghai", "code": "600519", "currency": "CNY",
            "contributionRate": "0.1", "discountRate": "0.15", "lookback": false,
            "startYear": 2026, "startMonth": 1, "periodMonths": 6, "wholeShares": true,
            "taxMethod": "integrated"
        })).unwrap();
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        profile.espp_plans = Some(vec![plan.clone()]);
        let mut model = model_with(profile);
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let quote = serde_json::from_value(serde_json::json!({
            "price": "100", "priceDate": "2026-11-20", "fxRate": "1", "fxDate": "2026-11-20", "manual": false
        })).unwrap();
        let quotes = [(plan.id, quote)].into_iter().collect();
        let updated = model.prepare_quote_update(&[plan.clone()], &quotes).unwrap().unwrap();
        let computed = model.compute(&updated, 2026).unwrap();
        let purchase = &computed.1.months[5].as_ref().unwrap().espp[0].purchase;
        assert!(purchase.as_ref().unwrap().estimate.is_some());
        model.profile.as_mut().unwrap().espp_plans.as_mut().unwrap()[0].code = "600000".into();
        assert!(model.prepare_quote_update(&[plan], &quotes).unwrap().is_none());
    }

    #[test]
    fn auto_quote_attempt_occurs_at_most_once_per_local_day() {
        use xintiao_core::espp::EsppPlan;
        let plan: EsppPlan = serde_json::from_value(serde_json::json!({
            "id": "ff000000-0000-4000-8000-000000000001",
            "name": "测试", "market": "shanghai", "code": "600519", "currency": "CNY",
            "contributionRate": "0.1", "discountRate": "0.15", "lookback": false,
            "startYear": 2026, "startMonth": 1, "periodMonths": 6, "wholeShares": true,
            "taxMethod": "integrated"
        })).unwrap();
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        profile.espp_plans = Some(vec![plan]);
        let mut model = model_with(profile);
        let path = std::env::temp_dir().join(format!("xintiao-quote-settings-{}.json", uuid::Uuid::new_v4()));
        model.settings_file = SettingsFile::new(path);
        let today = CivilDate::new(2026, 11, 22);
        assert!(model.start_quote_refresh(true, today).unwrap().is_some());
        assert!(model.start_quote_refresh(true, today).unwrap().is_none());
        model.finish_quote_refresh(&[], crate::quotes::RefreshResult::default());
        assert!(model.start_quote_refresh(true, today).unwrap().is_none());
        assert_eq!(model.settings_file.load().unwrap().quote_auto_refresh_day, Some(today));
        model.update_settings(SettingsPatch { menu_bar_style: Some(MenuBarStyle::Icon), ..Default::default() }).unwrap();
        assert_eq!(model.settings.quote_auto_refresh_day, Some(today));
        model.settings.quote_auto_refresh = false;
        assert!(model.start_quote_refresh(true, CivilDate::new(2026, 11, 23)).unwrap().is_none());
        assert!(model.start_quote_refresh(false, today).unwrap().is_some());
    }

    #[test]
    fn auto_quote_does_not_fetch_when_attempt_date_cannot_be_saved() {
        let plan = serde_json::from_value(serde_json::json!({
            "id": "ff000000-0000-4000-8000-000000000001",
            "name": "测试", "market": "shanghai", "code": "600519", "currency": "CNY",
            "contributionRate": "0.1", "discountRate": "0.15", "lookback": false,
            "startYear": 2026, "startMonth": 1, "periodMonths": 6, "wholeShares": true,
            "taxMethod": "integrated"
        })).unwrap();
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        profile.espp_plans = Some(vec![plan]);
        let mut model = model_with(profile);
        model.settings_file = SettingsFile::new("/dev/null/settings.json".into());
        let today = CivilDate::new(2026, 11, 22);
        assert!(model.start_quote_refresh(true, today).unwrap_err().contains("未联网"));
        assert!(!model.quote_refreshing);
        assert!(model.quote_error.as_ref().unwrap().contains("未联网"));
        assert!(model.start_quote_refresh(true, today).unwrap().is_none());
    }

    #[test]
    fn backup_export_uses_current_profile_and_selected_display_preferences() {
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let mut model = model_with(profile.clone());
        model.settings.basis = xintiao_core::user_profile::AmountBasis::NetCash;
        model.settings.menu_bar_style = MenuBarStyle::Icon;
        let snapshot = model.backup_contents().unwrap();
        assert_eq!(snapshot.profile, profile);
        assert_eq!(snapshot.basis, xintiao_core::user_profile::AmountBasis::NetCash);
        assert_eq!(snapshot.menu_bar_style, MenuBarStyle::Icon);
        model.settings.blurred = true;
        assert!(model.backup_contents().is_err());
        model.settings.blurred = false;
        model.problem = Some("读取失败".into());
        assert!(model.backup_contents().is_err());
    }

    #[test]
    fn backup_restore_preview_validates_profile_and_rejects_stale_baseline() {
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let mut model = model_with(profile.clone());
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let baseline = model.backup_baseline();
        let mut contents = model.backup_contents().unwrap();
        contents.profile.monthly_salary = Money::from_yuan(25_000);
        let restored = model.prepare_backup_restore(&contents, &baseline).unwrap();
        assert_eq!(restored.profile.monthly_salary, Money::from_yuan(25_000));
        assert!(restored.settings.blurred);
        assert_eq!(model.profile.as_ref(), Some(&profile));
        let mut invalid = contents.clone();
        invalid.profile.schedule.start = i32::MAX;
        assert!(model.prepare_backup_restore(&invalid, &baseline).is_err());
        model.settings.menu_bar_style = MenuBarStyle::Icon;
        assert!(model.prepare_backup_restore(&contents, &baseline).is_err());
    }

    #[test]
    fn payday_reminder_plan_uses_saved_payday_and_warns_when_holidays_are_missing() {
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        profile.payday = 31;
        profile.payday_adjustment = Some(PaydayAdjustment::NextWorkday);
        let mut model = model_with(profile);
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let zone = TimeZone::get("Asia/Shanghai").unwrap();
        let now = Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap());
        let plan = model.payday_reminder_plan(now, &zone, "Asia/Shanghai").unwrap().unwrap();
        assert_eq!(plan.dates.len(), 36);
        assert_eq!(plan.dates[0], CivilDate::new(2026, 11, 30));
        assert!(plan.missing_holidays);
        assert_eq!(plan.time_zone, "Asia/Shanghai");
    }

    #[test]
    fn unlock_blur_is_opt_in_and_stale_unrelated_settings_do_not_reveal_amounts() {
        let mut model = model_with(UserProfile::new("beijing", Money::from_yuan(20_000)));
        model.settings_file = SettingsFile::new(std::env::temp_dir().join(format!("xintiao-privacy-{}.json", uuid::Uuid::new_v4())));
        assert!(!model.blur_on_unlock());
        model.update_settings(crate::settings::SettingsPatch { auto_blur_on_screen_unlock: Some(true), ..Default::default() }).unwrap();
        assert!(model.blur_on_unlock());
        model.update_settings(crate::settings::SettingsPatch { menu_bar_style: Some(MenuBarStyle::Icon), ..Default::default() }).unwrap();
        assert!(model.settings.blurred);
        assert!(model.settings_file.load().unwrap().blurred);
    }

    #[test]
    fn unlock_blur_hides_amounts_even_when_settings_cannot_be_saved() {
        let mut model = model_with(UserProfile::new("beijing", Money::from_yuan(20_000)));
        model.settings.auto_blur_on_screen_unlock = true;
        model.settings_file = SettingsFile::new(PathBuf::from("/dev/null/xintiao-settings.json"));
        assert!(model.blur_on_unlock());
        assert!(model.settings.blurred);
        assert!(model.view().privacy_error.is_some());
    }

    #[test]
    fn external_display_blur_is_opt_in_and_does_not_unhide_when_disabled() {
        let mut model = model_with(UserProfile::new("beijing", Money::from_yuan(20_000)));
        model.settings_file = SettingsFile::new(std::env::temp_dir().join(format!("xintiao-screen-{}.json", uuid::Uuid::new_v4())));
        assert!(!model.blur_on_external_display());
        model.update_settings(SettingsPatch { auto_blur_on_external_display: Some(true), ..Default::default() }).unwrap();
        assert!(model.blur_on_external_display());
        model.update_settings(SettingsPatch { auto_blur_on_external_display: Some(false), ..Default::default() }).unwrap();
        assert!(model.settings.blurred);
    }

    #[test]
    fn unlock_event_invalidates_an_older_request_to_reveal_amounts() {
        let mut model = model_with(UserProfile::new("beijing", Money::from_yuan(20_000)));
        model.settings_file = SettingsFile::new(std::env::temp_dir().join(format!("xintiao-reveal-{}.json", uuid::Uuid::new_v4())));
        model.settings.auto_blur_on_screen_unlock = true;
        model.settings.blurred = true;
        let old_generation = model.view().privacy_generation;
        assert!(model.blur_on_unlock());
        let stale = SettingsPatch {
            blurred: Some(false),
            expected_blur_generation: Some(old_generation),
            ..Default::default()
        };
        assert!(model.update_settings(stale).is_err());
        assert!(model.settings.blurred);
        let fresh = SettingsPatch {
            blurred: Some(false),
            expected_blur_generation: Some(model.view().privacy_generation),
            ..Default::default()
        };
        assert!(model.update_settings(fresh).is_ok());
        assert!(!model.settings.blurred);
    }

    #[test]
    fn protected_amounts_require_authentication_and_cannot_disable_protection_while_hidden() {
        let mut model = model_with(UserProfile::new("beijing", Money::from_yuan(20_000)));
        model.settings_file = SettingsFile::new(std::env::temp_dir().join(format!("xintiao-auth-{}.json", uuid::Uuid::new_v4())));
        model.settings.blurred = true;
        model.settings.unblur_requires_auth = true;
        let reveal = || SettingsPatch { blurred: Some(false), expected_blur_generation: Some(0), ..Default::default() };
        assert!(model.update_settings_authenticated(reveal(), false).is_err());
        assert!(model.settings.blurred);
        assert!(model.update_settings_authenticated(SettingsPatch { unblur_requires_auth: Some(false), ..Default::default() }, false).is_err());
        assert!(model.update_settings_authenticated(reveal(), true).is_ok());
        assert!(!model.settings.blurred);
        assert!(model.update_settings_authenticated(SettingsPatch { unblur_requires_auth: Some(false), ..Default::default() }, false).is_ok());
    }

    #[test]
    fn successive_views_have_increasing_revisions_for_out_of_order_delivery() {
        let model = model_with(UserProfile::new("beijing", Money::from_yuan(20_000)));
        assert!(model.view().revision < model.view().revision);
    }

    #[test]
    fn what_if_compares_without_mutating_the_current_profile() {
        use xintiao_core::what_if::WhatIfScenario;
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let model = model_with(profile.clone());
        let scenario = WhatIfScenario { salary: Some(Money::from_yuan(30_000)), salary_from_month: 7, housing_rate: None };
        let result = model.what_if(model.computed_year, &profile, "beijing", scenario).unwrap();
        assert_eq!(result.hypothetical.gross - result.current.gross, Money::from_yuan(60_000));
        assert_eq!(model.profile.as_ref(), Some(&profile));
        let mut stale = profile.clone();
        stale.monthly_salary = Money::from_yuan(21_000);
        assert!(model.what_if(model.computed_year, &stale, "beijing", scenario).is_err());
        assert!(model.what_if(model.computed_year, &profile, "missing-city", scenario).is_err());
    }

    #[test]
    fn bonus_comparison_uses_current_profile_and_rejects_stale_or_hidden_requests() {
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let mut model = model_with(profile.clone());
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let comparison = model.compare_bonus(2026, &profile, Money::from_yuan(36_000), 12, true).unwrap();
        assert_eq!(comparison.separate_tax, Money::from_yuan(1_080));
        assert_eq!(model.profile.as_ref(), Some(&profile));
        let mut stale = profile.clone();
        stale.monthly_salary = Money::from_yuan(30_000);
        assert!(model.compare_bonus(2026, &stale, Money::from_yuan(36_000), 12, true).is_err());
        assert!(model.compare_bonus(2026, &profile, Money::from_yuan(36_000), 12, false).is_err());
        model.settings.blurred = true;
        assert!(model.compare_bonus(2026, &profile, Money::from_yuan(36_000), 12, true).is_err());
    }

    #[test]
    fn bonus_recommendation_requires_confirmed_candidates_and_fresh_profile() {
        use xintiao_core::bonus::{BonusEntry, BonusMethod};
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let entry = BonusEntry::new(2026, 12, "奖金", Money::from_yuan(36_000), BonusMethod::Integrated);
        profile.bonus_entries = Some(vec![entry.clone()]);
        let mut model = model_with(profile.clone());
        model.recompute(Instant::from_timestamp("2026-11-22T04:00:00Z".parse().unwrap()));
        let selected = vec![entry.id.to_string()];
        let result = model.recommend_bonuses(2026, &profile, &selected, true).unwrap();
        assert_eq!(result.options.len(), 2);
        assert_eq!(result.best.separate_bonus_id, Some(entry.id));
        let best_id = entry.id.to_string();
        let updated = model.prepare_recommended_bonus_update(2026, &profile, &selected, true, Some(&best_id)).unwrap();
        assert_eq!(updated.bonus_entries.unwrap()[0].method, BonusMethod::Separate);
        assert!(model.prepare_recommended_bonus_update(2026, &profile, &selected, true, None).is_err());
        assert!(model.recommend_bonuses(2026, &profile, &selected, false).is_err());
        assert!(model.recommend_bonuses(2026, &profile, &["not-an-id".into()], true).is_err());
        let mut stale = profile.clone();
        stale.monthly_salary = Money::from_yuan(30_000);
        assert!(model.recommend_bonuses(2026, &stale, &selected, true).is_err());
        model.settings.blurred = true;
        assert!(model.recommend_bonuses(2026, &profile, &selected, true).is_err());
        assert_eq!(model.profile.as_ref(), Some(&profile));
    }

    #[test]
    fn new_year_refreshes_the_view_and_requires_review_of_current_settings() {
        let mut profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        profile.start_year = Some(2026);
        profile.last_annual_review_year = Some(2026);
        let mut model = model_with(profile.clone());
        model.time_zone = TimeZone::UTC;
        model.recompute(Instant::from_timestamp("2026-12-31T12:00:00Z".parse().unwrap()));
        let (_, changed) = model.tick_at(Instant::from_timestamp("2027-01-01T12:00:00Z".parse().unwrap()));
        assert!(changed);
        assert_eq!(model.view().computed_year, 2027);
        assert!(model.profile.as_ref().unwrap().needs_annual_review(2027));
        let reviewed = model.prepare_annual_review(2027, &profile).unwrap();
        assert_eq!(reviewed.last_annual_review_year, Some(2027));
        assert_eq!(reviewed.special_deductions, profile.special_deductions);
        let mut outdated = profile.clone();
        outdated.monthly_salary = Money::from_yuan(30_000);
        assert!(model.prepare_annual_review(2027, &outdated).is_err());
        model.settings.blurred = true;
        assert!(model.prepare_annual_review(2027, &profile).is_err());
    }

    #[test]
    fn calendar_records_change_the_projected_month_without_overwriting_other_data() {
        use xintiao_core::leave::{LeaveDuration, LeaveKind};
        use xintiao_core::Rate;

        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let model = model_with(profile.clone());
        let date = CivilDate::new(2026, 11, 18);
        let holidays = model.calendar_holidays([2026]).unwrap();
        let before = model.compute(&profile, 2026).unwrap().1.months[10].as_ref().unwrap().gross;
        let (with_leave, _) = calendar::apply(&profile, date, date, CalendarAction::Leave {
            kind: LeaveKind::Personal,
            custom_type_id: None,
            duration: LeaveDuration::FullDay,
            payment_rate: Rate::parse("0").unwrap(),
            include_rest_days: true,
            accept_missing_holidays: false,
            sick_leave_start: None,
            expected_sick_preview: None,
        }, &holidays).unwrap();
        let (with_overtime, _) = calendar::apply(&with_leave, date, date, CalendarAction::Overtime {
            minutes: 60,
            paid_next_month: false,
            accept_missing_holidays: false,
            kind: None,
            is_compensated: false,
            base_override: None,
            multiplier: None,
        }, &holidays).unwrap();
        let after = model.compute(&with_overtime, 2026).unwrap().1.months[10].as_ref().unwrap().gross;
        assert_eq!(after, before - Money::from_yuan(800) + Money::from_yuan(150));
        assert_eq!(with_overtime.leave_entries.unwrap().len(), 1);
        assert!(profile.leave_entries.is_none());
    }
}

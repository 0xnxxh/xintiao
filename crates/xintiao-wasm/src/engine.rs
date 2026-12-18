//! 引擎状态和各项操作。推演的拼装方式与桌面端 src-tauri/src/model.rs 的 `compute`、`tick_view` 相同，
//! 两边都只做拼装，数字全部来自 xintiao-core。

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use jiff::tz::{Offset, TimeZone};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use xintiao_core::allowance::AllowanceMode;
use xintiao_core::annual_net_trend::AnnualNetTrend;
use xintiao_core::bonus::{BonusComparison, BonusEntry, BonusMethod};
use xintiao_core::city_policy::CityPolicy;
use xintiao_core::custom_city::CUSTOM_CITY_ID;
use xintiao_core::dashboard::{ClockInput, Dashboard, DashboardInput};
use xintiao_core::earnings_clock::WorkState;
use xintiao_core::error::ProjectionError;
use xintiao_core::leave::{DayDivisor, LeaveResult, LeaveRules};
use xintiao_core::national_policy::{self, NationalPolicy};
use xintiao_core::payday::PaydayAdjustment;
use xintiao_core::payroll_flow::{AnnualBill, PayrollFlow};
use xintiao_core::payslip_text::payslip_text;
use xintiao_core::policy_store::CityCatalog;
use xintiao_core::user_profile::{AmountBasis, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{Holidays, HolidaysByYear, WorkCalendar};
use xintiao_core::year_projection::{self, MonthResult};
use xintiao_core::{CivilDate, Instant, Money};

use crate::describe;

// 政策数据随引擎一起发布，小程序不再单独读数据文件。
// data/index.json 新增节假日年份后在这里补一行；tests/engine_tests.rs 会检查两边一致。
const NATIONAL: &[u8] = include_bytes!("../../../data/national.json");
const CITIES: &[u8] = include_bytes!("../../../data/cities.json");
const HOLIDAYS: &[&[u8]] =
    &[include_bytes!("../../../data/holidays/2026.json"), include_bytes!("../../../data/holidays/2027.json")];

type Months = Vec<Option<MonthResult>>;

/// 某个档案在某一年的全部推演结果。
struct Computed {
    city: CityPolicy,
    calendar: WorkCalendar,
    payday_calendar: WorkCalendar,
    payday_missing_holiday_years: BTreeSet<i32>,
    holidays_missing: bool,
    /// 含全部记录的逐月工资
    months: Months,
    annual_trend: Result<Vec<Option<AnnualNetTrend>>, String>,
    /// 不含请假、奖金、加班的基准推演，以及逐层加回的几份，供看板计算累计
    clock_months: Months,
    clock_leave_months: Months,
    clock_bonus_months: Months,
    clock_payroll_months: Months,
    clock_leave_results: Vec<LeaveResult>,
}

struct Engine {
    national: NationalPolicy,
    catalog: CityCatalog,
    holidays: BTreeMap<i32, Holidays>,
    /// 最近一次推演，键是档案的 JSON 和年份。每秒取看板时档案不变，不必重算全年。
    cache: Option<(String, i32, Rc<Computed>)>,
}

thread_local! {
    static ENGINE: RefCell<Option<Result<Engine, String>>> = const { RefCell::new(None) };
}

/// 处理一个 JSON 请求 `{"op": …, "args": …}`，返回 `{"ok": …}` 或 `{"error": "原因"}`。
pub fn call(request: &[u8]) -> Vec<u8> {
    let result = ENGINE.with(|cell| match cell.borrow_mut().get_or_insert_with(Engine::load) {
        Ok(engine) => engine.handle(request),
        Err(message) => Err(message.clone()),
    });
    let reply = match result {
        Ok(value) => json!({ "ok": value }),
        Err(message) => json!({ "error": message }),
    };
    serde_json::to_vec(&reply).expect("JSON 值总能序列化")
}

/// 引擎内嵌了哪些年份的节假日。
pub fn embedded_holiday_years() -> Result<Vec<i32>, String> {
    Ok(Engine::load()?.holidays.into_keys().collect())
}

#[derive(Deserialize)]
struct Envelope {
    op: String,
    #[serde(default)]
    args: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewProfileArgs {
    city_id: String,
    monthly_salary: Money,
    year: i32,
}

/// 档案和调用时刻。`offset_seconds` 是用户所在时区相对 UTC 的偏移。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClockArgs {
    profile: UserProfile,
    now_ms: f64,
    offset_seconds: i32,
    basis: AmountBasis,
    /// 仅 `payslip` 使用
    month: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BonusArgs {
    profile: UserProfile,
    now_ms: f64,
    offset_seconds: i32,
    amount: Money,
    month: i32,
    /// 用户已确认单独计税资格及本年度使用情况
    eligible: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveBonusArgs {
    profile: UserProfile,
    now_ms: f64,
    offset_seconds: i32,
    id: Option<String>,
    name: String,
    amount: Money,
    month: i32,
    method: BonusMethod,
    eligible: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoveBonusArgs {
    profile: UserProfile,
    now_ms: f64,
    offset_seconds: i32,
    id: String,
}

#[derive(Deserialize)]
struct CalendarDaysArgs {
    profile: UserProfile,
    year: i32,
    month: i32,
}

#[derive(Deserialize)]
struct CalendarApplyArgs {
    profile: UserProfile,
    start: CivilDate,
    end: CivilDate,
    action: crate::calendar::CalendarAction,
}

#[derive(Deserialize)]
struct SickPreviewArgs {
    profile: UserProfile,
    request: crate::calendar::SickPreviewRequest,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AnnualBillView {
    bill: AnnualBill,
    flow: PayrollFlow,
    can_show_composition: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View<'a> {
    city_name: &'a str,
    year: i32,
    holidays_missing: bool,
    payday_holidays_missing: bool,
    months: &'a Months,
    annual_bill: AnnualBillView,
    annual_trend: Option<&'a Vec<Option<AnnualNetTrend>>>,
    annual_trend_error: Option<&'a String>,
    tick: TickView,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BasisDashboards {
    gross: Dashboard,
    net_cash: Dashboard,
    net_with_housing_fund: Dashboard,
}

/// 每秒变化的部分。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TickView {
    at_ms: i64,
    today: CivilDate,
    /// 所选口径的看板
    dashboard: Dashboard,
    dashboards: BasisDashboards,
    /// 今天已过的带薪时长占全天的比例
    day_progress: f64,
    on_leave: bool,
    /// 当天的带薪秒数是否仍在增加（工作中）
    earning: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Payslip {
    text: String,
    flow: PayrollFlow,
    can_show_composition: bool,
}

fn parse<T: DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|error| format!("请求格式不正确：{error}"))
}

fn output(value: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| format!("结果无法序列化：{error}"))
}

/// 调用时刻对应的本地日期、当天秒数，以及这次调用使用的时区。
struct Moment {
    now: Instant,
    zone: TimeZone,
    date: CivilDate,
    second_of_day: i32,
}

impl Moment {
    fn new(now_ms: f64, offset_seconds: i32) -> Result<Moment, String> {
        let offset = Offset::from_seconds(offset_seconds).map_err(|_| "时区偏移超出范围。".to_string())?;
        let zone = TimeZone::fixed(offset);
        let now = Instant::from_unix_seconds(now_ms / 1000.0);
        let local = now.local(&zone).ok_or("当前时间超出可表示的范围。")?;
        Ok(Moment { now, zone, date: local.date, second_of_day: local.second_of_day() })
    }
}

impl Engine {
    fn load() -> Result<Engine, String> {
        let national = national_policy::load_national(NATIONAL).map_err(|error| describe::data(&error))?;
        let catalog = CityCatalog::load(CITIES).map_err(|error| describe::data(&error))?;
        let mut holidays = BTreeMap::new();
        for data in HOLIDAYS {
            let year = national_policy::load_holidays(data).map_err(|error| describe::data(&error))?;
            holidays.insert(year.year, year.by_date());
        }
        Ok(Engine { national, catalog, holidays, cache: None })
    }

    fn handle(&mut self, request: &[u8]) -> Result<Value, String> {
        let Envelope { op, args } =
            serde_json::from_slice(request).map_err(|error| format!("请求格式不正确：{error}"))?;
        match op.as_str() {
            "cities" => output(self.catalog.available_cities()),
            "newProfile" => output(self.new_profile(parse(args)?)?),
            "view" => self.view(parse(args)?),
            "tick" => {
                let args: ClockArgs = parse(args)?;
                let moment = Moment::new(args.now_ms, args.offset_seconds)?;
                let computed = self.computed(&args.profile, moment.date.year)?;
                output(tick_view(&args.profile, &computed, &moment, args.basis))
            }
            "payslip" => self.payslip(parse(args)?),
            "compareBonus" => self.compare_bonus(parse(args)?),
            "saveBonus" => self.save_bonus(parse(args)?),
            "removeBonus" => self.remove_bonus(parse(args)?),
            "calendarDays" => {
                let args: CalendarDaysArgs = parse(args)?;
                let holidays = self.holidays.iter().map(|(year, days)| (*year, days.clone())).collect();
                output(crate::calendar::days(&args.profile, args.year, args.month, &holidays)?)
            }
            "calendarApply" => {
                let args: CalendarApplyArgs = parse(args)?;
                let city = self.city_for(&args.profile)?;
                let holidays = self.holidays.iter().map(|(year, days)| (*year, days.clone())).collect();
                let (profile, notice) = crate::calendar::apply_with_city(
                    &args.profile, args.start, args.end, args.action, &holidays, Some(&city),
                )?;
                output(json!({ "profile": profile, "notice": notice }))
            }
            "sickPreview" => {
                let args: SickPreviewArgs = parse(args)?;
                let city = self.city_for(&args.profile)?;
                let holidays = self.holidays.iter().map(|(year, days)| (*year, days.clone())).collect();
                output(crate::calendar::sick_preview(&args.profile, &city, &args.request, &holidays)?)
            }
            other => Err(format!("未知操作：{other}")),
        }
    }

    fn city_for(&self, profile: &UserProfile) -> Result<CityPolicy, String> {
        if profile.city_id == CUSTOM_CITY_ID {
            return profile.custom_city_policy.as_ref().ok_or("请先填写自定义城市的缴费数据。")?.to_city_policy();
        }
        self.catalog.city(&profile.city_id).map_err(|error| describe::store(&error))
    }

    /// 首次使用的默认档案，与桌面端引导页相同：从所给年份的 1 月起算。
    fn new_profile(&self, args: NewProfileArgs) -> Result<UserProfile, String> {
        if args.monthly_salary <= Money::ZERO {
            return Err("请填写大于 0 的税前月薪。".into());
        }
        self.catalog.city(&args.city_id).map_err(|error| describe::store(&error))?;
        let mut profile = UserProfile::new(args.city_id, args.monthly_salary);
        profile.start_year = Some(args.year);
        profile.last_annual_review_year = Some(args.year);
        Ok(profile)
    }

    fn computed(&mut self, profile: &UserProfile, year: i32) -> Result<Rc<Computed>, String> {
        let key = serde_json::to_string(profile).map_err(|error| format!("档案无法序列化：{error}"))?;
        if let Some((cached_key, cached_year, computed)) = &self.cache {
            if *cached_key == key && *cached_year == year {
                return Ok(computed.clone());
            }
        }
        let city = self.city_for(profile)?;
        let computed =
            Rc::new(self.compute(profile, year, &city).map_err(|error| describe::projection(&error, &city))?);
        self.cache = Some((key, year, computed.clone()));
        Ok(computed)
    }

    fn leave_holidays(&self, profile: &UserProfile, year: i32) -> HolidaysByYear {
        let mut years = BTreeSet::new();
        let rules = profile.leave_rules.clone().unwrap_or_else(LeaveRules::standard);
        if profile.follows_holidays && rules.day_divisor == DayDivisor::ScheduledWorkdays {
            years.extend(profile.leave_entries.iter().flatten().map(|entry| entry.date.year));
        }
        let needs_current_year = profile.allowances.iter().flatten().any(|allowance| {
            (allowance.mode == AllowanceMode::PerAttendedWorkday && profile.follows_holidays)
                || (allowance.mode == AllowanceMode::PerTripDay && allowance.exclude_holidays == Some(true))
        });
        if needs_current_year {
            years.insert(year);
        }
        years.into_iter().filter_map(|year| Some((year, self.holidays.get(&year)?.clone()))).collect()
    }

    fn compute(&self, profile: &UserProfile, year: i32, city: &CityPolicy) -> Result<Computed, ProjectionError> {
        let national = &self.national;
        let holidays = self.holidays.get(&year);
        let current = holidays.cloned().unwrap_or_default();
        let mut payday_holidays = current.clone();
        let mut missing_years: BTreeSet<i32> = if holidays.is_none() { BTreeSet::from([year]) } else { BTreeSet::new() };
        if profile.payday_adjustment.unwrap_or_default() != PaydayAdjustment::None && profile.follows_holidays {
            for holiday_year in (year - 2).max(1)..=(year + 5).min(9999) {
                if holiday_year == year {
                    continue;
                }
                match self.holidays.get(&holiday_year) {
                    Some(data) => payday_holidays.extend(data.clone()),
                    None => {
                        missing_years.insert(holiday_year);
                    }
                }
            }
        }
        let leave_holidays = self.leave_holidays(profile, year);
        let clock_leave_results: Vec<LeaveResult> =
            profile.leave_results(&leave_holidays)?.into_iter().filter(|leave| leave.entry.date.year == year).collect();
        let project = |options: &YearInputOptions| -> Result<Months, ProjectionError> {
            let input = profile.year_input(year, national, city, options, &leave_holidays)?;
            year_projection::project(&input, city, &national.tax_rules)
        };
        let input = profile.year_input(year, national, city, &YearInputOptions::default(), &leave_holidays)?;
        let months = year_projection::project(&input, city, &national.tax_rules)?;
        let annual_trend = AnnualNetTrend::calculate(&input, &months, city, &national.tax_rules)
            .map_err(|error| describe::projection(&error, city));
        let mut without_trip = input;
        without_trip.allowances.retain(|item| item.allowance.mode != AllowanceMode::PerTripDay);
        let clock_payroll_months = year_projection::project(&without_trip, city, &national.tax_rules)?;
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
            clock_months: project(&base)?,
            clock_leave_months: project(&YearInputOptions { include_leave: true, ..base })?,
            clock_bonus_months: project(&YearInputOptions { include_leave: true, include_bonuses: true, ..base })?,
            clock_payroll_months,
            clock_leave_results,
            city: city.clone(),
        })
    }

    fn view(&mut self, args: ClockArgs) -> Result<Value, String> {
        let moment = Moment::new(args.now_ms, args.offset_seconds)?;
        let year = moment.date.year;
        let computed = self.computed(&args.profile, year)?;
        let flow = PayrollFlow::of_months(&computed.months);
        let payday_adjusted = args.profile.follows_holidays
            && args.profile.payday_adjustment.unwrap_or_default() != PaydayAdjustment::None;
        output(View {
            city_name: &computed.city.name,
            year,
            holidays_missing: computed.holidays_missing,
            payday_holidays_missing: payday_adjusted
                && [year, year + 1].iter().any(|y| computed.payday_missing_holiday_years.contains(y)),
            months: &computed.months,
            annual_bill: AnnualBillView {
                bill: AnnualBill::new(&computed.months),
                can_show_composition: flow.can_show_composition(),
                flow,
            },
            annual_trend: computed.annual_trend.as_ref().ok(),
            annual_trend_error: computed.annual_trend.as_ref().err(),
            tick: tick_view(&args.profile, &computed, &moment, args.basis),
        })
    }

    fn payslip(&mut self, args: ClockArgs) -> Result<Value, String> {
        let moment = Moment::new(args.now_ms, args.offset_seconds)?;
        let year = moment.date.year;
        let computed = self.computed(&args.profile, year)?;
        let number = args.month.ok_or("请求格式不正确：缺少月份")?;
        let month = usize::try_from(number - 1)
            .ok()
            .and_then(|index| computed.months.get(index)?.as_ref())
            .ok_or_else(|| format!("{number} 月没有可显示的工资估算。"))?;
        let flow = PayrollFlow::of_month(month);
        output(Payslip { text: payslip_text(year, month), can_show_composition: flow.can_show_composition(), flow })
    }
}

impl Engine {
    fn save_bonus(&mut self, args: SaveBonusArgs) -> Result<Value, String> {
        if args.method == BonusMethod::Separate && !args.eligible {
            return Err("请先确认单独计税资格及本年度使用情况。".into());
        }
        let year = Moment::new(args.now_ms, args.offset_seconds)?.date.year;
        let mut profile = args.profile;
        let mut entries = profile.bonus_entries.take().unwrap_or_default();
        let mut entry = if let Some(id) = args.id {
            let index = entries.iter().position(|entry| entry.year == year && entry.id.to_string() == id)
                .ok_or("奖金记录已变化，请重新打开。")?;
            entries.remove(index)
        } else {
            BonusEntry::new(year, args.month, "", args.amount, args.method)
        };
        entry.name = args.name.trim().to_string();
        entry.month = args.month;
        entry.amount = args.amount;
        entry.method = args.method;
        entries.push(entry);
        profile.bonus_entries = Some(entries);
        self.computed(&profile, year)?;
        output(profile)
    }

    fn remove_bonus(&mut self, args: RemoveBonusArgs) -> Result<Value, String> {
        let year = Moment::new(args.now_ms, args.offset_seconds)?.date.year;
        let mut profile = args.profile;
        let mut entries = profile.bonus_entries.take().unwrap_or_default();
        let index = entries.iter().position(|entry| entry.year == year && entry.id.to_string() == args.id)
            .ok_or("奖金记录已变化，请重新打开。")?;
        entries.remove(index);
        profile.bonus_entries = (!entries.is_empty()).then_some(entries);
        self.computed(&profile, year)?;
        output(profile)
    }

    /// 比较一笔新增奖金并入综合所得与单独计税的全年结果，不保存档案。
    fn compare_bonus(&self, args: BonusArgs) -> Result<Value, String> {
        if !args.eligible {
            return Err("请先确认单独计税资格及本年度使用情况。".into());
        }
        let year = Moment::new(args.now_ms, args.offset_seconds)?.date.year;
        let city = self.city_for(&args.profile)?;
        let policy = self.national.bonus_policy.as_ref().ok_or("当前政策数据未包含奖金单独计税规则。")?;
        let holidays = self.leave_holidays(&args.profile, year);
        let comparison = args
            .profile
            .year_input(year, &self.national, &city, &YearInputOptions::default(), &holidays)
            .and_then(|input| {
                BonusComparison::calculate(args.amount, args.month, &input, &city, &self.national.tax_rules, policy)
            })
            .map_err(|error| describe::projection(&error, &city))?;
        output(comparison)
    }
}

fn dashboard(profile: &UserProfile, computed: &Computed, moment: &Moment, basis: AmountBasis) -> Dashboard {
    let mut input = DashboardInput::new(
        moment.date,
        moment.second_of_day,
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
            now: moment.now,
            entries: profile.clock_entries.as_deref().unwrap_or(&[]),
            time_zone: moment.zone.clone(),
        });
    }
    input.leave = &computed.clock_leave_results;
    input.leave_months = Some(&computed.clock_leave_months);
    input.overtime_months = Some(&computed.clock_payroll_months);
    input.trip_months = Some(&computed.months);
    input.trip_dates = profile.business_trip_dates.as_ref();
    Dashboard::make(&input)
}

fn tick_view(profile: &UserProfile, computed: &Computed, moment: &Moment, basis: AmountBasis) -> TickView {
    let dashboards = BasisDashboards {
        gross: dashboard(profile, computed, moment, AmountBasis::Gross),
        net_cash: dashboard(profile, computed, moment, AmountBasis::NetCash),
        net_with_housing_fund: dashboard(profile, computed, moment, AmountBasis::NetWithHousingFund),
    };
    let selected = match basis {
        AmountBasis::Gross => &dashboards.gross,
        AmountBasis::NetCash => &dashboards.net_cash,
        AmountBasis::NetWithHousingFund => &dashboards.net_with_housing_fund,
    }
    .clone();
    let paid_per_day = profile.schedule.paid_seconds_per_day();
    let snapshot = &selected.snapshot;
    TickView {
        at_ms: (moment.now.unix_seconds() * 1000.0) as i64,
        today: moment.date,
        day_progress: if paid_per_day > 0 {
            f64::from(snapshot.paid_seconds_today) / f64::from(paid_per_day)
        } else {
            0.0
        },
        on_leave: computed.clock_leave_results.iter().any(|leave| leave.entry.date == snapshot.work_date),
        earning: snapshot.amount_available
            && matches!(snapshot.state, WorkState::Working { .. } | WorkState::ClockedIn { .. }),
        dashboard: selected,
        dashboards,
    }
}

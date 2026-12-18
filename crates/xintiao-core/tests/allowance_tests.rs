mod common;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use common::*;
use rust_decimal::Decimal;
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;
use xintiao_core::allowance::{
    Allowance, AllowanceCategory, AllowanceMode, AllowancePeriod, AllowanceResult, MonthAmount,
};
use xintiao_core::dashboard::{Dashboard, DashboardInput};
use xintiao_core::leave::{LeaveDuration, LeaveEntry, LeaveKind};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payroll_flow::PayrollFlow;
use xintiao_core::payslip_text::payslip_text;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{AmountBasis, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{HolidayKind, Holidays, HolidaysByYear};
use xintiao_core::year_projection::{self, MonthResult};
use xintiao_core::{CivilDate, Money, ProjectionError};

type Months = Vec<Option<MonthResult>>;

/// 仓库 data/ 下的正式全国数据（没有下载过的更新）。
fn store_national() -> NationalPolicy {
    let downloads = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloads).national().expect("正式全国数据应能读取")
}

fn round_trip<T: Serialize + DeserializeOwned>(value: &T) -> T {
    serde_json::from_slice(&serde_json::to_vec(value).expect("应能编码")).expect("应能解码")
}

fn allowance(
    name: &str,
    category: AllowanceCategory,
    mode: AllowanceMode,
    taxable: bool,
    amount: Option<Money>,
) -> Allowance {
    let mut item = Allowance::new(name, category, mode, taxable);
    item.amount = amount;
    item
}

fn by_month(name: &str, category: AllowanceCategory, taxable: bool, month_amounts: Vec<MonthAmount>) -> Allowance {
    let mut item = Allowance::new(name, category, AllowanceMode::ByMonth, taxable);
    item.month_amounts = Some(month_amounts);
    item
}

fn month_amount(year: i32, month: i32, yuan_amount: i64) -> MonthAmount {
    MonthAmount { year, month, amount: yuan(yuan_amount) }
}

fn profile(allowances: Vec<Allowance>) -> UserProfile {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.allowances = Some(allowances);
    profile
}

fn default_holidays() -> HolidaysByYear {
    HashMap::from([(2026, Holidays::new()), (2027, Holidays::new())])
}

fn months_with(profile: &UserProfile, year: i32, holidays: &HolidaysByYear) -> Result<Months, ProjectionError> {
    let city = fixture_city();
    let national = store_national();
    let input = profile.year_input(year, &national, &city, &YearInputOptions::default(), holidays)?;
    year_projection::project(&input, &city, &test_rules())
}

fn months(profile: &UserProfile) -> Result<Months, ProjectionError> {
    months_with(profile, 2026, &default_holidays())
}

fn month(months: &Months, index: usize) -> &MonthResult {
    months[index].as_ref().expect("该月应有结果")
}

fn first_allowance(months: &Months, index: usize) -> Option<&AllowanceResult> {
    months[index].as_ref().and_then(|m| m.allowances.first())
}

fn first_days(months: &Months, index: usize) -> Option<i32> {
    first_allowance(months, index).and_then(|a| a.days)
}

fn allowances_empty(months: &Months, index: usize) -> Option<bool> {
    months[index].as_ref().map(|m| m.allowances.is_empty())
}

fn amounts(months: &Months, index: usize) -> Option<Vec<Money>> {
    months[index].as_ref().map(|m| m.allowances.iter().map(|a| a.amount).collect())
}

fn result_months(profile: &UserProfile, year: i32, first_month: i32) -> Vec<i32> {
    profile
        .allowance_results(year, first_month, &HolidaysByYear::new())
        .unwrap()
        .iter()
        .map(|r| r.month)
        .collect()
}

#[test]
fn recurring_periods_repeat_from_start_month_and_preserve_older_monthly_records() {
    let mut allowance =
        allowance("周期补贴", AllowanceCategory::Recurring, AllowanceMode::Monthly, true, Some(yuan(600)));
    allowance.from_month = 2;
    allowance.to_month = 11;
    let legacy: Allowance = round_trip(&allowance);
    assert_eq!(result_months(&profile(vec![legacy]), 2026, 1), (2..=11).collect::<Vec<i32>>());
    for (period, expected) in [
        (AllowancePeriod::Monthly, vec![2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
        (AllowancePeriod::Quarterly, vec![2, 5, 8, 11]),
        (AllowancePeriod::HalfYearly, vec![2, 8]),
        (AllowancePeriod::Yearly, vec![2]),
    ] {
        allowance.period = Some(period);
        let decoded: Allowance = round_trip(&allowance);
        assert_eq!(result_months(&profile(vec![decoded.clone()]), 2026, 1), expected);
        assert_eq!(
            result_months(&profile(vec![decoded]), 2027, 6),
            expected.iter().copied().filter(|m| *m >= 6).collect::<Vec<i32>>()
        );
    }
}

#[test]
fn broad_categories_preserve_legacy_data_and_one_time_does_not_repeat() {
    let legacy =
        allowance("交通补贴", AllowanceCategory::Transport, AllowanceMode::PerAttendedWorkday, true, Some(yuan(30)));
    let decoded: Allowance = round_trip(&legacy);
    assert_eq!(decoded, legacy);
    assert_eq!(decoded.group(), AllowanceCategory::PerDay);
    assert_eq!(decoded.name, "交通补贴");
    assert_eq!(AllowanceCategory::OneTime.default_mode(), AllowanceMode::ByMonth);
    assert_eq!(AllowanceCategory::Recurring.default_mode(), AllowanceMode::Monthly);
    assert_eq!(AllowanceCategory::PerDay.default_mode(), AllowanceMode::PerTripDay);
    let invalid = allowance("签字费", AllowanceCategory::OneTime, AllowanceMode::Monthly, true, Some(yuan(10_000)));
    assert!(months(&profile(vec![invalid])).is_err());
    let invalid_trip =
        allowance("出差补贴", AllowanceCategory::Recurring, AllowanceMode::PerTripDay, false, Some(yuan(100)));
    assert!(months(&profile(vec![invalid_trip])).is_err());
}

#[test]
fn trip_period_counts_only_marked_dates_including_cross_year_and_weekends() {
    let mut person = profile(vec![allowance(
        "出差补贴",
        AllowanceCategory::PerDay,
        AllowanceMode::PerTripDay,
        false,
        Some(yuan(100)),
    )]);
    person = person.mark_business_trip(day(2026, 12, 31), day(2027, 1, 3)).unwrap();
    person = person.mark_business_trip(day(2027, 1, 2), day(2027, 1, 2)).unwrap();
    assert_eq!(person.business_trip_dates.as_ref().map(BTreeSet::len), Some(4));
    let holidays = default_holidays();
    assert_eq!(
        first_allowance(&months_with(&person, 2026, &holidays).unwrap(), 11).map(|a| a.amount),
        Some(yuan(100))
    );
    assert_eq!(
        first_allowance(&months_with(&person, 2027, &holidays).unwrap(), 0).map(|a| a.amount),
        Some(yuan(300))
    );
    assert_eq!(allowances_empty(&months_with(&person, 2027, &holidays).unwrap(), 1), Some(true));
    assert!(person.mark_business_trip(day(2027, 1, 3), day(2027, 1, 1)).is_err());
    assert!(person.mark_business_trip(day(2027, 2, 30), day(2027, 3, 1)).is_err());
}

#[test]
fn trip_allowance_can_exclude_weekends_and_holiday_rest_days_independently() {
    let mut allowance =
        allowance("出差补贴", AllowanceCategory::PerDay, AllowanceMode::PerTripDay, false, Some(yuan(100)));
    let mut person = profile(vec![allowance.clone()]);
    person.follows_holidays = false;
    person = person.mark_business_trip(day(2026, 3, 7), day(2026, 3, 11)).unwrap();
    let holidays: Holidays = HashMap::from([
        (day(2026, 3, 7), HolidayKind::MakeupWorkday),
        (day(2026, 3, 9), HolidayKind::Statutory),
        (day(2026, 3, 10), HolidayKind::AdjustedRest),
    ]);
    let by_year: HolidaysByYear = HashMap::from([(2026, holidays.clone())]);
    let none = HolidaysByYear::new();
    assert_eq!(first_days(&months_with(&person, 2026, &by_year).unwrap(), 2), Some(5));
    allowance.exclude_weekends = Some(true);
    person.allowances = Some(vec![allowance.clone()]);
    assert_eq!(first_days(&months_with(&person, 2026, &by_year).unwrap(), 2), Some(3));
    allowance.exclude_holidays = Some(true);
    person.allowances = Some(vec![allowance.clone()]);
    let projected = months_with(&person, 2026, &by_year).unwrap();
    let result = first_allowance(&projected, 2).expect("3 月应有出差补贴");
    assert_eq!(result.days, Some(1));
    assert_eq!(result.eligible_trip_dates, Some(BTreeSet::from([day(2026, 3, 11)])));
    assert_eq!(result.amount, yuan(100));
    let city = fixture_city();
    let national = store_national();
    let input = person.year_input(2026, &national, &city, &YearInputOptions::default(), &by_year).unwrap();
    let mut without = input.clone();
    without.allowances.clear();
    let base = year_projection::project(&without, &city, &test_rules()).unwrap();
    let full = year_projection::project(&input, &city, &test_rules()).unwrap();
    let calendar = person.work_calendar(holidays.clone());
    let schedule = person.schedule;
    let trip_dates = person.business_trip_dates.clone().unwrap_or_default();
    let dashboard = |d: i32| {
        let mut input =
            DashboardInput::new(day(2026, 3, d), 19 * 3600, AmountBasis::NetCash, &base, &calendar, &schedule, 20);
        input.trip_months = Some(&full);
        input.trip_dates = Some(&trip_dates);
        Dashboard::make(&input)
    };
    assert_eq!(dashboard(7).trip_today, Decimal::ZERO);
    assert_eq!(dashboard(9).trip_today, Decimal::ZERO);
    assert_eq!(dashboard(10).trip_today, Decimal::ZERO);
    assert_eq!(dashboard(11).trip_today, Decimal::from(100));
    allowance.exclude_weekends = Some(false);
    person.allowances = Some(vec![allowance.clone()]);
    assert_eq!(first_days(&months_with(&person, 2026, &by_year).unwrap(), 2), Some(3));
    assert_eq!(
        first_allowance(&months_with(&person, 2026, &none).unwrap(), 2).map(|a| a.holidays_missing),
        Some(true)
    );
    assert_eq!(round_trip(&person), person);
}

#[test]
fn dashboard_counts_trip_allowance_only_on_trip_dates() {
    let mut person = profile(vec![allowance(
        "出差补贴",
        AllowanceCategory::PerDay,
        AllowanceMode::PerTripDay,
        true,
        Some(yuan(100)),
    )]);
    person = person.mark_business_trip(day(2026, 3, 7), day(2026, 3, 9)).unwrap();
    let city = fixture_city();
    let national = store_national();
    let input =
        person.year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    let mut without = input.clone();
    without.allowances.retain(|a| a.allowance.mode != AllowanceMode::PerTripDay);
    let base = year_projection::project(&without, &city, &test_rules()).unwrap();
    let full = year_projection::project(&input, &city, &test_rules()).unwrap();
    let calendar = person.work_calendar(Holidays::new());
    let trip_dates = person.business_trip_dates.clone().unwrap_or_default();
    let dashboard = |d: i32, include_trip: bool, basis: AmountBasis| {
        let mut input = DashboardInput::new(day(2026, 3, d), 19 * 3600, basis, &base, &calendar, &person.schedule, 10);
        input.trip_months = include_trip.then_some(&full[..]);
        input.trip_dates = Some(&trip_dates);
        Dashboard::make(&input)
    };
    let gross = AmountBasis::Gross;
    assert_eq!(dashboard(6, true, gross).snapshot.month_to_date, dashboard(6, false, gross).snapshot.month_to_date);
    let rest = dashboard(7, true, gross);
    let rest_base = dashboard(7, false, gross);
    assert_eq!(rest.snapshot.today - rest_base.snapshot.today, Decimal::from(100));
    assert_eq!(rest.snapshot.month_to_date - rest_base.snapshot.month_to_date, Decimal::from(100));
    assert_eq!(rest.trip_today, Decimal::from(100));
    assert_eq!(
        dashboard(9, true, gross).snapshot.month_to_date - dashboard(9, false, gross).snapshot.month_to_date,
        Decimal::from(300)
    );
    assert_eq!(
        dashboard(10, true, AmountBasis::NetCash).snapshot.month_to_date
            - dashboard(10, false, AmountBasis::NetCash).snapshot.month_to_date,
        Decimal::from(300) + (month(&base, 2).total_tax() - month(&full, 2).total_tax()).decimal()
    );
    assert_eq!(dashboard(11, true, gross).snapshot.today, dashboard(11, false, gross).snapshot.today);
    assert_eq!(dashboard(11, true, gross).snapshot.per_second, dashboard(11, false, gross).snapshot.per_second);
    let mut year_end_input =
        DashboardInput::new(day(2026, 12, 31), 19 * 3600, AmountBasis::NetCash, &base, &calendar, &person.schedule, 10);
    let base_end = Dashboard::make(&year_end_input);
    year_end_input.trip_months = Some(&full);
    year_end_input.trip_dates = Some(&trip_dates);
    let year_end = Dashboard::make(&year_end_input);
    let expected = full.iter().zip(&base).fold(Decimal::ZERO, |sum, (f, b)| {
        let net = |m: &Option<MonthResult>| m.as_ref().map_or(Money::ZERO, |m| m.net_cash);
        sum + (net(f) - net(b)).decimal()
    });
    assert_eq!(year_end.year_to_date - base_end.year_to_date, expected);
}

#[test]
fn attendance_allowance_skips_full_day_leave_on_workdays() {
    // 2026 年 3 月有 22 个周一至周五
    let mut profile = profile(vec![allowance(
        "餐补",
        AllowanceCategory::Meal,
        AllowanceMode::PerAttendedWorkday,
        true,
        Some(yuan(30)),
    )]);
    let baseline = months(&profile).unwrap();
    assert_eq!(first_days(&baseline, 2), Some(22));
    assert_eq!(month(&baseline, 2).gross, yuan(20_660));
    assert_eq!(first_allowance(&baseline, 2).map(|a| a.holidays_missing), Some(false));

    profile.leave_entries = Some(vec![
        LeaveEntry::new(day(2026, 3, 3), LeaveKind::Paid, LeaveDuration::FullDay, rate("1")),
        LeaveEntry::new(day(2026, 3, 4), LeaveKind::Paid, LeaveDuration::HalfDay, rate("1")),
        LeaveEntry::new(day(2026, 3, 7), LeaveKind::Paid, LeaveDuration::FullDay, rate("1")),
    ]);
    let with_leave = months(&profile).unwrap();
    assert_eq!(first_days(&with_leave, 2), Some(21));
    assert_eq!(first_allowance(&with_leave, 2).map(|a| a.amount), Some(yuan(630)));
    assert_eq!(month(&with_leave, 2).gross, yuan(20_630));
    assert_eq!(
        month(&with_leave, 2).tax.cumulative_income,
        month(&with_leave, 1).tax.cumulative_income + yuan(20_630)
    );
    assert_eq!(
        month(&with_leave, 2).contributions.iter().find(|c| c.item_id == "pension").map(|c| c.base),
        Some(yuan(20_000))
    );

    // 不含请假的基准推演也按出勤计，看板不会多算被请假减少的补贴
    let city = fixture_city();
    let national = store_national();
    let options = YearInputOptions { include_leave: false, ..Default::default() };
    let holidays: HolidaysByYear = HashMap::from([(2026, Holidays::new())]);
    let input = profile.year_input(2026, &national, &city, &options, &holidays).unwrap();
    assert_eq!(input.allowances.iter().find(|a| a.month == 3).and_then(|a| a.days), Some(21));
}

#[test]
fn attendance_allowance_follows_holidays_and_flags_missing_data() {
    let mut profile = profile(vec![allowance(
        "车补",
        AllowanceCategory::Transport,
        AllowanceMode::PerAttendedWorkday,
        true,
        Some(yuan(20)),
    )]);
    let holidays: Holidays = HashMap::from([
        (day(2026, 3, 2), HolidayKind::Statutory),
        (day(2026, 3, 7), HolidayKind::MakeupWorkday),
    ]);
    let by_year: HolidaysByYear = HashMap::from([(2026, holidays)]);
    let none = HolidaysByYear::new();
    assert_eq!(first_days(&months_with(&profile, 2026, &by_year).unwrap(), 2), Some(22));
    profile.day_overrides = BTreeMap::from([(day(2026, 3, 3), false)]);
    assert_eq!(first_days(&months_with(&profile, 2026, &by_year).unwrap(), 2), Some(21));
    assert_eq!(
        first_allowance(&months_with(&profile, 2026, &none).unwrap(), 2).map(|a| a.holidays_missing),
        Some(true)
    );
    profile.follows_holidays = false;
    assert_eq!(
        first_allowance(&months_with(&profile, 2026, &none).unwrap(), 2).map(|a| a.holidays_missing),
        Some(false)
    );
}

#[test]
fn trip_allowance_counts_recorded_days_and_is_not_taxed_when_exempt() {
    let mut profile = profile(vec![allowance(
        "出差补贴",
        AllowanceCategory::Travel,
        AllowanceMode::PerTripDay,
        false,
        Some(yuan(100)),
    )]);
    let baseline = months(&profile).unwrap();
    assert_eq!(allowances_empty(&baseline, 2), Some(true));
    profile.business_trip_dates =
        Some(BTreeSet::from([day(2026, 3, 7), day(2026, 3, 9), day(2026, 4, 1), day(2025, 3, 9)]));
    let result = months(&profile).unwrap();
    assert_eq!(first_days(&result, 2), Some(2));
    assert_eq!(month(&result, 2).gross, yuan(20_000));
    assert_eq!(
        result[2].as_ref().map(MonthResult::total_tax),
        baseline[2].as_ref().map(MonthResult::total_tax)
    );
    assert_eq!(month(&result, 2).net_cash, month(&baseline, 2).net_cash + yuan(200));
    assert_eq!(month(&result, 3).net_cash, month(&baseline, 3).net_cash + yuan(100));
    assert_eq!(result[4].as_ref().map(|m| m.net_cash), baseline[4].as_ref().map(|m| m.net_cash));
    let flow = PayrollFlow::of_month(month(&result, 2));
    assert_eq!(flow.other_net_deduction, yuan(-200));
    assert_eq!(flow.gross, flow.net_cash + flow.employee_insurance + flow.tax + flow.other_net_deduction);
}

#[test]
fn monthly_and_by_month_allowances_apply_to_their_months() {
    let mut communication =
        allowance("通信补贴", AllowanceCategory::Communication, AllowanceMode::Monthly, true, Some(yuan(200)));
    communication.from_month = 3;
    communication.to_month = 9;
    let mut profile = profile(vec![
        communication,
        by_month(
            "住房报销",
            AllowanceCategory::Housing,
            false,
            vec![month_amount(2026, 7, 1_500), month_amount(2026, 8, 800), month_amount(2027, 1, 300)],
        ),
    ]);
    profile.start_month = 6;
    let result = months(&profile).unwrap();
    assert!(result[4].is_none());
    assert_eq!(month(&result, 5).gross, yuan(20_200));
    assert_eq!(amounts(&result, 6), Some(vec![yuan(200), yuan(1_500)]));
    assert_eq!(amounts(&result, 7), Some(vec![yuan(200), yuan(800)]));
    assert_eq!(allowances_empty(&result, 9), Some(true));
    let next = months_with(&profile, 2027, &default_holidays()).unwrap();
    assert_eq!(amounts(&next, 0), Some(vec![yuan(300)]));
    assert_eq!(allowances_empty(&next, 1), Some(true));
    assert_eq!(month(&next, 2).gross, yuan(20_200));
}

#[test]
fn invalid_allowances_are_rejected() {
    let valid = allowance("餐补", AllowanceCategory::Meal, AllowanceMode::Monthly, true, Some(yuan(300)));
    let mut cases: Vec<Vec<Allowance>> = vec![vec![valid.clone(), valid.clone()]];
    let changes: [fn(&mut Allowance); 10] = [
        |a| a.name = " ".into(),
        |a| a.amount = Some(Money::ZERO),
        |a| a.amount = None,
        |a| a.amount = Some(yuan(100_000_001)),
        |a| {
            a.from_month = 7;
            a.to_month = 6;
        },
        |a| a.month_amounts = Some(vec![month_amount(2026, 1, 1)]),
        |a| a.mode = AllowanceMode::ByMonth,
        |a| {
            a.mode = AllowanceMode::ByMonth;
            a.amount = None;
            a.month_amounts = Some(vec![]);
        },
        |a| {
            a.mode = AllowanceMode::ByMonth;
            a.amount = None;
            a.month_amounts = Some(vec![month_amount(2026, 2, 1), month_amount(2026, 2, 2)]);
        },
        |a| {
            a.mode = AllowanceMode::ByMonth;
            a.amount = None;
            a.month_amounts = Some(vec![month_amount(2026, 13, 1)]);
        },
    ];
    for change in changes {
        let mut item = valid.clone();
        change(&mut item);
        cases.push(vec![item]);
    }
    for allowances in cases {
        assert!(months(&profile(allowances.clone())).is_err(), "应被拒绝：{allowances:?}");
    }
    let mut early =
        profile(vec![by_month("报销", AllowanceCategory::Other, false, vec![month_amount(2026, 2, 100)])]);
    early.start_month = 3;
    assert!(months(&early).is_err());
    let mut bad_trip = profile(vec![valid]);
    bad_trip.business_trip_dates = Some(BTreeSet::from([CivilDate::new(2026, 2, 30)]));
    assert!(months(&bad_trip).is_err());
}

#[test]
fn allowances_survive_profile_round_trip_and_appear_on_payslip() {
    let mut original = profile(vec![
        allowance("餐补", AllowanceCategory::Meal, AllowanceMode::PerAttendedWorkday, true, Some(yuan(30))),
        allowance("出差补贴", AllowanceCategory::Travel, AllowanceMode::PerTripDay, false, Some(yuan(100))),
        by_month("住房报销", AllowanceCategory::Housing, false, vec![month_amount(2026, 3, 1_500)]),
    ]);
    original.business_trip_dates = Some(BTreeSet::from([day(2026, 3, 9)]));
    let decoded: UserProfile = round_trip(&original);
    assert_eq!(decoded, original);
    let projected = months_with(&decoded, 2026, &HolidaysByYear::new()).unwrap();
    let march = projected[2].as_ref().expect("3 月应有结果");
    let text = payslip_text(2026, march);
    assert!(text.contains("餐补（计税补贴，22 天）：660.00 元"));
    assert!(text.contains("出差补贴（不计税补贴，1 天）：100.00 元"));
    assert!(text.contains("住房报销（不计税补贴）：1500.00 元"));
    assert!(text.contains("节假日未收录，按出勤工作日计的补贴按工作制和单日调整估算。"));
    let old: UserProfile = round_trip(&UserProfile::new("fixture", yuan(1)));
    assert!(old.allowances.is_none() && old.business_trip_dates.is_none());
}

#[test]
fn category_defaults() {
    assert_eq!(AllowanceCategory::Meal.default_mode(), AllowanceMode::PerAttendedWorkday);
    assert_eq!(AllowanceCategory::Travel.default_mode(), AllowanceMode::PerTripDay);
    assert!(!AllowanceCategory::Travel.default_taxable());
    assert!(AllowanceCategory::Housing.default_taxable());
    assert_eq!(AllowanceCategory::Communication.default_mode(), AllowanceMode::Monthly);
}

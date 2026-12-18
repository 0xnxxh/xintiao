mod common;

use common::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;
use xintiao_core::allowance::{Allowance, AllowanceCategory, AllowanceMode, MonthAmount};
use xintiao_core::dashboard::{Dashboard, DashboardInput};
use xintiao_core::equity_grant::{EquityGrant, GrantSource, Tranche};
use xintiao_core::espp::{Currency, EsppPlan, Market, Quote, TaxMethod};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payslip_text::payslip_text;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{AmountBasis, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{Holidays, HolidaysByYear};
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

fn profile() -> UserProfile {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile
}

fn project_year(profile: &UserProfile, year: i32) -> Result<Months, ProjectionError> {
    let city = fixture_city();
    let national = store_national();
    let input = profile.year_input(year, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new())?;
    year_projection::project(&input, &city, &test_rules())
}

fn project(profile: &UserProfile) -> Result<Months, ProjectionError> {
    project_year(profile, 2026)
}

fn month(months: &Months, index: usize) -> &MonthResult {
    months[index].as_ref().expect("该月应有结果")
}

fn one_time(name: &str, taxable: bool, month: i32, amount: Money) -> Allowance {
    let mut item = Allowance::new(name, AllowanceCategory::OneTime, AllowanceMode::ByMonth, taxable);
    item.month_amounts = Some(vec![MonthAmount { year: 2026, month, amount }]);
    item
}

fn tranche(date: CivilDate, shares: &str, taxable_value: Option<Money>) -> Tranche {
    Tranche { taxable_value, ..Tranche::new(date, rate(shares)) }
}

#[test]
fn cash_onboarding_allowances_are_one_time_and_round_trip() {
    let mut person = profile();
    person.allowances =
        Some(vec![one_time("搬家费", false, 3, yuan(5_000)), one_time("签字费", true, 3, yuan(10_000))]);
    let restored: UserProfile = round_trip(&person);
    assert_eq!(restored, person);
    let baseline = project(&profile()).unwrap();
    let months = project(&restored).unwrap();
    assert_eq!(month(&months, 2).gross, month(&baseline, 2).gross + yuan(10_000));
    assert_eq!(
        month(&months, 2).net_cash,
        month(&baseline, 2).net_cash + yuan(15_000) - (month(&months, 2).total_tax() - month(&baseline, 2).total_tax())
    );
    assert_eq!(
        month(&project_year(&restored, 2027).unwrap(), 2).gross,
        month(&project_year(&profile(), 2027).unwrap(), 2).gross
    );
}

#[test]
fn tranches_are_attributed_to_their_year_and_round_trip() {
    let mut person = profile();
    person.equity_grants = Some(vec![EquityGrant::new(
        "入职 RSU",
        GrantSource::Onboarding,
        rate("100"),
        TaxMethod::Separate,
        vec![
            tranche(day(2026, 3, 10), "25", Some(yuan(30_000))),
            tranche(day(2026, 9, 10), "25", Some(yuan(20_000))),
            tranche(day(2027, 3, 10), "50", None),
        ],
    )]);
    let restored: UserProfile = round_trip(&person);
    assert_eq!(restored, person);
    let baseline = project(&profile()).unwrap();
    let months = project(&restored).unwrap();
    assert_eq!(month(&months, 2).gross, month(&baseline, 2).gross);
    assert_eq!(month(&months, 2).net_cash, month(&baseline, 2).net_cash - yuan(900));
    assert_eq!(month(&months, 8).cumulative_equity_income, yuan(50_000));
    assert_eq!(month(&months, 8).equity_tax, yuan(1_580));
    assert_eq!(month(&months, 8).equity_vests.len(), 1);
    let next = project_year(&restored, 2027).unwrap();
    assert_eq!(month(&next, 2).equity_vests.first().and_then(|v| v.taxable_value()), None);
    assert!(payslip_text(2027, next[2].as_ref().expect("2027 年 3 月应有结果")).contains("尚未填写计税价值"));
}

#[test]
fn separate_vests_and_espp_share_the_same_annual_tax() {
    let mut person = profile();
    person.equity_grants = Some(vec![EquityGrant::new(
        "RSU",
        GrantSource::Onboarding,
        rate("10"),
        TaxMethod::Separate,
        vec![tranche(day(2026, 3, 10), "10", Some(yuan(30_000)))],
    )]);
    let quote = Quote {
        price: rate("100"),
        price_date: day(2026, 6, 1),
        fx_rate: rate("1"),
        fx_date: day(2026, 6, 1),
        manual: true,
        name: None,
    };
    person.espp_plans = Some(vec![EsppPlan {
        id: Uuid::new_v4(),
        name: "ESPP".into(),
        market: Market::Manual,
        code: "".into(),
        currency: Currency::Cny,
        contribution_rate: rate("0.1"),
        discount_rate: rate("0.5"),
        lookback: false,
        start_year: 2026,
        start_month: 1,
        period_months: 6,
        whole_shares: true,
        tax_method: TaxMethod::Separate,
        quote: Some(quote),
        purchases: None,
    }]);
    let months = project(&person).unwrap();
    assert_eq!(month(&months, 2).equity_tax, yuan(900));
    assert_eq!(month(&months, 5).espp_separate_gain, yuan(12_000));
    assert_eq!(month(&months, 5).cumulative_equity_income, yuan(42_000));
    assert_eq!(month(&months, 5).equity_tax, yuan(780));
}

#[test]
fn dashboard_does_not_accrue_vesting_tax_per_second() {
    let mut person = profile();
    person.equity_grants = Some(vec![EquityGrant::new(
        "RSU",
        GrantSource::Employment,
        rate("10"),
        TaxMethod::Integrated,
        vec![tranche(day(2026, 6, 1), "10", Some(yuan(10_000)))],
    )]);
    let city = fixture_city();
    let national = store_national();
    let options = YearInputOptions {
        include_overtime: false,
        include_leave: false,
        include_bonuses: false,
        include_equity_vests: false,
        ..Default::default()
    };
    let base_input = person.year_input(2026, &national, &city, &options, &HolidaysByYear::new()).unwrap();
    let base = year_projection::project(&base_input, &city, &test_rules()).unwrap();
    let full = project(&person).unwrap();
    let calendar = person.work_calendar(Holidays::new());
    let make = |d: i32, with_full: bool| {
        let mut input =
            DashboardInput::new(day(2026, 6, d), 36_000, AmountBasis::NetCash, &base, &calendar, &person.schedule, 10);
        input.overtime_months = with_full.then_some(&full[..]);
        Dashboard::make(&input)
    };
    let dashboard = make(3, true);
    let baseline = make(3, false);
    assert_eq!(dashboard.snapshot.per_second, baseline.snapshot.per_second);
    assert_eq!(dashboard.snapshot.month_to_date, baseline.snapshot.month_to_date);
    let paid = make(10, true);
    let paid_baseline = make(10, false);
    assert_eq!(
        paid.snapshot.month_to_date - paid_baseline.snapshot.month_to_date,
        (month(&full, 5).net_cash - month(&base, 5).net_cash).decimal()
    );
}

#[test]
fn integrated_vesting_changes_tax_not_cash_income() {
    let mut person = profile();
    person.equity_grants = Some(vec![EquityGrant::new(
        "年度授予",
        GrantSource::Employment,
        rate("10"),
        TaxMethod::Integrated,
        vec![tranche(day(2026, 6, 1), "10", Some(yuan(10_000)))],
    )]);
    let baseline = project(&profile()).unwrap();
    let months = project(&person).unwrap();
    assert_eq!(month(&months, 5).gross, month(&baseline, 5).gross);
    assert_eq!(month(&months, 5).tax.cumulative_income, month(&baseline, 5).tax.cumulative_income + yuan(10_000));
    assert_eq!(
        month(&months, 5).net_cash,
        month(&baseline, 5).net_cash - (month(&months, 5).total_tax() - month(&baseline, 5).total_tax())
    );
}

#[test]
fn rejects_invalid_schedules_and_unsupported_separate_tax() {
    let mut person = profile();
    let mut grant = EquityGrant::new(
        "RSU",
        GrantSource::Employment,
        rate("10"),
        TaxMethod::Integrated,
        vec![tranche(day(2026, 3, 1), "11", Some(yuan(100)))],
    );
    person.equity_grants = Some(vec![grant.clone()]);
    assert!(project(&person).is_err());
    grant.tranches[0].shares = rate("10");
    grant.tranches[0].date = day(2028, 3, 1);
    grant.tax_method = TaxMethod::Separate;
    person.equity_grants = Some(vec![grant]);
    assert!(project_year(&person, 2028).is_err());
}

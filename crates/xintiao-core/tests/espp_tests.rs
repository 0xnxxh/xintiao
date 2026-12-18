mod common;

use common::*;
use rust_decimal::Decimal;
use uuid::Uuid;
use xintiao_core::contributions::InsuranceSettings;
use xintiao_core::espp::{
    Currency, EsppMonth, EsppPlan, EsppPurchaseResult, EsppSummary, Estimate, Market, PurchaseRecord, Quote,
    TaxMethod,
};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payroll_flow::PayrollFlow;
use xintiao_core::payslip_text::payslip_text;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{SalaryChange, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{self, MonthChange, MonthResult, YearInput};
use xintiao_core::{Money, ProjectionError};

type Months = Vec<Option<MonthResult>>;

/// 仓库 data/ 下的正式全国数据（没有下载过的更新）。
fn store_national() -> NationalPolicy {
    let downloads = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloads).national().expect("正式全国数据应能读取")
}

/// 并入工资计税、只买整股、没有价格记录的计划。
fn plan() -> EsppPlan {
    EsppPlan {
        id: Uuid::new_v4(),
        name: "公司 ESPP".into(),
        market: Market::Us,
        code: "aapl".into(),
        currency: Currency::Usd,
        contribution_rate: rate("0.1"),
        discount_rate: rate("0.15"),
        lookback: true,
        start_year: 2026,
        start_month: 1,
        period_months: 6,
        whole_shares: true,
        tax_method: TaxMethod::Integrated,
        quote: None,
        purchases: None,
    }
}

fn record(year: i32, month: i32) -> PurchaseRecord {
    PurchaseRecord { year, month, offering_price: None, purchase_date_price: None, fx_rate: None }
}

fn june() -> PurchaseRecord {
    PurchaseRecord {
        year: 2026,
        month: 6,
        offering_price: Some(rate("100")),
        purchase_date_price: Some(rate("120")),
        fx_rate: Some(rate("7")),
    }
}

fn latest() -> Quote {
    Quote {
        price: rate("120"),
        price_date: day(2026, 11, 18),
        fx_rate: rate("7"),
        fx_date: day(2026, 11, 19),
        manual: false,
        name: Some("苹果".into()),
    }
}

fn profile(plans: Vec<EsppPlan>) -> UserProfile {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.espp_plans = Some(plans);
    profile
}

fn year_input(profile: &UserProfile, year: i32, national: &NationalPolicy) -> Result<YearInput, ProjectionError> {
    profile.year_input(year, national, &fixture_city(), &YearInputOptions::default(), &HolidaysByYear::new())
}

fn project(profile: &UserProfile) -> Result<(YearInput, Months), ProjectionError> {
    let city = fixture_city();
    let input = year_input(profile, 2026, &store_national())?;
    let months = year_projection::project(&input, &city, &test_rules())?;
    Ok((input, months))
}

fn month(months: &Months, index: usize) -> &MonthResult {
    months[index].as_ref().expect("该月应有结果")
}

fn first_espp(months: &Months, index: usize) -> Option<&EsppMonth> {
    months[index].as_ref().and_then(|m| m.espp.first())
}

fn first_purchase(months: &Months, index: usize) -> Option<&EsppPurchaseResult> {
    first_espp(months, index).and_then(|e| e.purchase.as_ref())
}

fn first_estimate(months: &Months, index: usize) -> Option<&Estimate> {
    first_purchase(months, index).and_then(|p| p.estimate.as_ref())
}

fn total_tax(months: &Months) -> Money {
    months.iter().flatten().map(MonthResult::total_tax).sum()
}

#[test]
fn espp_summary_reports_overflow_when_total_shares_exceed_decimal_range() {
    let mut tiny_price = plan();
    tiny_price.market = Market::Manual;
    tiny_price.code.clear();
    tiny_price.currency = Currency::Cny;
    tiny_price.period_months = 1;
    tiny_price.discount_rate = rate("0");
    tiny_price.lookback = false;
    tiny_price.quote = Some(Quote {
        price: rate("0.0000000000000000000000001"),
        price_date: day(2026, 1, 1),
        fx_rate: rate("1"),
        fx_date: day(2026, 1, 1),
        manual: true,
        name: None,
    });
    let (input, months) = project(&profile(vec![tiny_price])).unwrap();
    let result = EsppSummary::calculate(&input, &months, &fixture_city(), &test_rules());
    assert!(matches!(result, Err(ProjectionError::InvalidInput(_))));
}

#[test]
fn lookback_purchase_with_recorded_prices_merged_into_salary() {
    let baseline = project(&profile(vec![])).unwrap().1;
    let (input, months) = project(&profile(vec![EsppPlan { purchases: Some(vec![june()]), ..plan() }])).unwrap();
    let may = month(&months, 4);
    let result = month(&months, 5);
    assert_eq!(may.espp.first().map(|e| e.contribution), Some(yuan(2_000)));
    assert!(may.espp.first().and_then(|e| e.purchase.as_ref()).is_none());
    assert_eq!(may.net_cash, month(&baseline, 4).net_cash - yuan(2_000));
    assert_eq!(Some(may.total_tax()), baseline[4].as_ref().map(MonthResult::total_tax));

    let purchase = result.espp.first().and_then(|e| e.purchase.as_ref()).expect("6 月应有购买");
    let estimate = purchase.estimate.as_ref().expect("应有估算");
    assert!(purchase.period_start == day(2026, 1, 1) && purchase.period_end == day(2026, 6, 1));
    assert_eq!(purchase.contributions, yuan(12_000));
    // 购买价 = min(100, 120) × 85% = 85 美元；12000 ÷ 7 ÷ 85 = 20.16，买 20 股
    assert_eq!(estimate.offering_price, Some(dec("100")));
    assert_eq!(estimate.purchase_price, dec("85"));
    assert_eq!(estimate.shares, dec("20"));
    assert_eq!(estimate.cost, yuan(11_900));
    assert_eq!(estimate.refund, yuan(100));
    assert_eq!(estimate.gain, yuan(4_900));
    assert_eq!(estimate.market_value, yuan(16_800));
    assert!(!estimate.uses_latest_quote && !estimate.offering_price_missing);

    // 折扣收益不是现金：税前收入不变，只进入累计应纳税所得（10% 一档，多扣 490 元）
    assert_eq!(result.gross, yuan(20_000));
    assert_eq!(result.espp_integrated_gain, yuan(4_900));
    assert_eq!(result.tax.cumulative_income, yuan(124_900));
    assert_eq!(result.tax.tax, month(&baseline, 5).tax.tax + yuan(490));
    assert_eq!(result.equity_tax, Money::ZERO);
    assert_eq!(result.net_cash, month(&baseline, 5).net_cash - yuan(2_000) + yuan(100) - yuan(490));

    let flow = PayrollFlow::of_month(result);
    assert_eq!(flow.other_net_deduction, yuan(1_900));
    assert_eq!(flow.gross, flow.net_cash + flow.employee_insurance + flow.tax + flow.other_net_deduction);

    // 12 月没有补填价格，也没有最近价格：只扣缴款
    let december = first_purchase(&months, 11).expect("12 月应有购买");
    assert_eq!(december.contributions, yuan(12_000));
    assert!(december.estimate.is_none());
    let summary = EsppSummary::calculate(&input, &months, &fixture_city(), &test_rules()).unwrap();
    assert_eq!(summary.contributions, yuan(24_000));
    assert_eq!(summary.gain, yuan(4_900));
    assert_eq!(summary.shares, dec("20"));
    assert!(summary.missing_price);
    assert_eq!(summary.tax_impact, total_tax(&months) - total_tax(&baseline));
    assert!(summary.tax_impact > Money::ZERO);
}

#[test]
fn unfilled_period_uses_latest_quote_and_flags_estimate() {
    let (input, months) =
        project(&profile(vec![EsppPlan { quote: Some(latest()), purchases: Some(vec![june()]), ..plan() }])).unwrap();
    let estimate = first_estimate(&months, 11).expect("12 月应有估算");
    // 期初价未填：购买价 = 120 × 85% = 102；12000 ÷ 7 ÷ 102 = 16.8，买 16 股
    assert_eq!(estimate.offering_price, None);
    assert_eq!(estimate.purchase_price, dec("102"));
    assert_eq!(estimate.shares, dec("16"));
    assert_eq!(estimate.cost, yuan(11_424));
    assert_eq!(estimate.refund, yuan(576));
    assert_eq!(estimate.gain, yuan(2_016));
    assert!(estimate.uses_latest_quote && estimate.offering_price_missing);
    let summary = EsppSummary::calculate(&input, &months, &fixture_city(), &test_rules()).unwrap();
    assert!(!summary.missing_price && summary.uses_latest_quote);
    assert_eq!(summary.shares, dec("36"));
    assert_eq!(summary.refund, yuan(676));
    let text = payslip_text(2026, month(&months, 11));
    assert!(text.contains("公司 ESPP 缴款（税后扣除）：2000.00 元"));
    assert!(text.contains("公司 ESPP 余款退回：576.00 元"));
    assert!(text.contains("ESPP 折扣收益（非现金，已并入本月应纳税所得）：2016.00 元"));
    assert!(text.contains("公司 ESPP 购买按最近一次价格和汇率估算，实际价格待补填。"));
}

#[test]
fn separate_tax_accumulates_within_year_without_touching_salary_withholding() {
    let baseline = project(&profile(vec![])).unwrap().1;
    let months = project(&profile(vec![EsppPlan {
        tax_method: TaxMethod::Separate,
        quote: Some(latest()),
        purchases: Some(vec![june()]),
        ..plan()
    }]))
    .unwrap()
    .1;
    let june_result = month(&months, 5);
    let december = month(&months, 11);
    assert_eq!(Some(june_result.tax.tax), baseline[5].as_ref().map(|m| m.tax.tax));
    assert_eq!(june_result.espp_separate_gain, yuan(4_900));
    assert_eq!(june_result.equity_tax, yuan(147));
    assert_eq!(june_result.total_tax(), month(&baseline, 5).total_tax() + yuan(147));
    assert_eq!(june_result.net_cash, month(&baseline, 5).net_cash - yuan(2_000) + yuan(100) - yuan(147));
    // 全年累计 4900 + 2016 = 6916，税 207.48，减去 6 月已纳 147
    assert_eq!(december.cumulative_equity_income, yuan(6_916));
    assert_eq!(december.equity_tax, fen(6_048));
    assert_eq!(Some(december.tax.tax), baseline[11].as_ref().map(|m| m.tax.tax));
    let text = payslip_text(2026, december);
    assert!(text.contains("股权激励单独计税：60.48 元"));
}

#[test]
fn separate_tax_crosses_brackets_on_cumulative_income() {
    let item = |month: i32, gain: i64| {
        let estimate = Estimate {
            offering_price: None,
            market_price: Decimal::ONE,
            purchase_price: Decimal::ONE,
            fx_rate: Decimal::ONE,
            shares: Decimal::ONE,
            cost: Money::ZERO,
            refund: Money::ZERO,
            gain: yuan(gain),
            market_value: Money::ZERO,
            uses_latest_quote: false,
            offering_price_missing: false,
        };
        EsppMonth {
            plan: EsppPlan { tax_method: TaxMethod::Separate, ..plan() },
            month,
            contribution: Money::ZERO,
            purchase: Some(EsppPurchaseResult {
                period_start: day(2026, 1, 1),
                period_end: day(2026, 6, 1),
                contributions: Money::ZERO,
                estimate: Some(estimate),
            }),
        }
    };
    let insurance = InsuranceSettings::new(yuan(20_000), yuan(20_000));
    let mut input =
        YearInput::new(2026, vec![MonthChange::new(1, yuan(20_000))], vec![MonthChange::new(1, insurance)]);
    input.espp = vec![item(6, 30_000), item(12, 20_000)];
    let months = year_projection::project(&input, &fixture_city(), &test_rules()).unwrap();
    assert_eq!(months[5].as_ref().map(|m| m.equity_tax), Some(yuan(900)));
    // 累计 50000 × 10% − 2520 = 2480，减去已纳 900
    assert_eq!(months[11].as_ref().map(|m| m.equity_tax), Some(yuan(1_580)));
    assert_eq!(months[6].as_ref().map(|m| m.equity_tax), Some(Money::ZERO));
}

#[test]
fn separate_tax_requires_verified_policy_period() {
    let mut item = EsppPlan { tax_method: TaxMethod::Separate, quote: Some(latest()), ..plan() };
    item.start_year = 2028;
    let mut person = profile(vec![item.clone()]);
    person.start_year = Some(2028);
    let national = store_national();
    assert_eq!(national.equity_incentive_policy.as_ref().map(|p| p.effective_to), Some(day(2027, 12, 31)));
    let source = &national.equity_incentive_policy.as_ref().expect("应有股权激励政策").source;
    assert_eq!(
        national.sources.get(source).and_then(|s| s.doc_number.as_deref()),
        Some("财政部 税务总局公告2023年第25号")
    );
    assert!(year_input(&person, 2028, &national).is_err());
    let mut without_policy = national.clone();
    without_policy.equity_incentive_policy = None;
    item.start_year = 2026;
    person = profile(vec![item.clone()]);
    assert!(year_input(&person, 2026, &without_policy).is_err());
    item.tax_method = TaxMethod::Integrated;
    year_input(&profile(vec![item]), 2026, &without_policy).unwrap();
}

#[test]
fn fractional_shares_and_renminbi_plans() {
    let fractional =
        project(&profile(vec![EsppPlan { whole_shares: false, purchases: Some(vec![june()]), ..plan() }])).unwrap().1;
    let estimate = first_estimate(&fractional, 5).expect("6 月应有估算");
    // 12000 ÷ 7 ÷ 85 = 20.16806…，截到四位小数
    assert_eq!(estimate.shares, dec("20.168"));
    assert_eq!(estimate.cost, fen(1_199_996));
    assert_eq!(estimate.refund, fen(4));

    let mut domestic = EsppPlan {
        purchases: Some(vec![PurchaseRecord { purchase_date_price: Some(rate("50")), ..record(2026, 6) }]),
        ..plan()
    };
    domestic.market = Market::Shanghai;
    domestic.code = "600519".into();
    domestic.currency = Currency::Cny;
    domestic.lookback = false;
    let projected = project(&profile(vec![domestic])).unwrap().1;
    let result = first_estimate(&projected, 5).expect("6 月应有估算");
    // 购买价 42.5 元；12000 ÷ 42.5 = 282.35，买 282 股
    assert_eq!(result.fx_rate, Decimal::ONE);
    assert_eq!(result.shares, dec("282"));
    assert_eq!(result.cost, yuan(11_985));
    assert_eq!(result.gain, yuan(2_115));
    assert!(!result.uses_latest_quote && !result.offering_price_missing);
}

#[test]
fn period_across_years_counts_only_employed_months_and_salary_changes() {
    let mut item = EsppPlan {
        purchases: Some(vec![PurchaseRecord {
            year: 2026,
            month: 2,
            offering_price: Some(rate("100")),
            purchase_date_price: Some(rate("100")),
            fx_rate: Some(rate("7")),
        }]),
        ..plan()
    };
    item.start_year = 2025;
    item.start_month = 9;
    let mut person = profile(vec![item.clone()]);
    person.start_year = Some(2025);
    person.start_month = 11;
    person.salary_changes = Some(vec![SalaryChange { year: 2026, month: 1, salary: yuan(30_000) }]);
    let months = project(&person).unwrap().1;
    assert_eq!(first_espp(&months, 0).map(|e| e.contribution), Some(yuan(3_000)));
    let purchase = first_purchase(&months, 1).expect("2 月应有购买");
    assert!(purchase.period_start == day(2025, 9, 1) && purchase.period_end == day(2026, 2, 1));
    // 2025 年 11、12 月各 2000，2026 年 1、2 月各 3000
    assert_eq!(purchase.contributions, yuan(10_000));
    assert_eq!(first_purchase(&months, 7).map(|p| p.contributions), Some(yuan(18_000)));
    assert!(item.is_purchase_month(2026, 8) && !item.is_purchase_month(2026, 6));
    assert_eq!(item.period(2025, 8), None);
}

#[test]
fn plan_before_start_or_before_employment_has_no_contribution() {
    let mut item = plan();
    item.start_month = 7;
    let mut person = profile(vec![item.clone()]);
    person.start_month = 9;
    let months = project(&person).unwrap().1;
    assert_eq!(first_espp(&months, 8).map(|e| e.contribution), Some(yuan(2_000)));
    assert_eq!(first_purchase(&months, 11).map(|p| p.contributions), Some(yuan(8_000)));
    item.start_year = 2027;
    assert!(project(&profile(vec![item])).unwrap().1.iter().flatten().all(|m| m.espp.is_empty()));
}

#[test]
fn quote_symbols_and_validation() {
    let mut item = plan();
    assert_eq!(item.quote_symbol().as_deref(), Some("usAAPL"));
    item.market = Market::Hk;
    item.code = "700".into();
    item.currency = Currency::Hkd;
    assert_eq!(item.quote_symbol().as_deref(), Some("hk00700"));
    item.market = Market::Shenzhen;
    item.code = "000001".into();
    item.currency = Currency::Cny;
    assert_eq!(item.quote_symbol().as_deref(), Some("sz000001"));
    item.market = Market::Manual;
    assert_eq!(item.quote_symbol(), None);

    let changes: [fn(&mut EsppPlan); 14] = [
        |p| p.name = "".into(),
        |p| p.code = "AAPL US".into(),
        |p| p.currency = Currency::Hkd,
        |p| p.market = Market::Manual,
        |p| p.contribution_rate = rate("0"),
        |p| p.contribution_rate = rate("1.01"),
        |p| p.discount_rate = rate("1"),
        |p| p.period_months = 0,
        |p| p.period_months = 25,
        |p| p.start_month = 13,
        |p| {
            p.quote = Some(Quote {
                price: rate("0"),
                price_date: day(2026, 1, 1),
                fx_rate: rate("7"),
                fx_date: day(2026, 1, 1),
                manual: true,
                name: None,
            })
        },
        |p| p.purchases = Some(vec![PurchaseRecord { purchase_date_price: Some(rate("1")), ..record(2026, 5) }]),
        |p| p.purchases = Some(vec![PurchaseRecord { purchase_date_price: Some(rate("0")), ..record(2026, 6) }]),
        |p| p.purchases = Some(vec![record(2026, 6), record(2026, 6)]),
    ];
    for (index, change) in changes.into_iter().enumerate() {
        let mut invalid = plan();
        change(&mut invalid);
        assert!(project(&profile(vec![invalid])).is_err(), "第 {index} 项改动应被拒绝");
    }
    let duplicate = plan();
    assert!(project(&profile(vec![duplicate.clone(), duplicate])).is_err());
}

#[test]
fn plans_survive_profile_round_trip() {
    let original = profile(vec![EsppPlan { quote: Some(latest()), purchases: Some(vec![june()]), ..plan() }]);
    let data = serde_json::to_string(&original).unwrap();
    assert_eq!(serde_json::from_str::<UserProfile>(&data).unwrap(), original);
    assert!(data.contains(r#""price":"120""#));
    let old: UserProfile =
        serde_json::from_str(&serde_json::to_string(&UserProfile::new("fixture", yuan(1))).unwrap()).unwrap();
    assert!(old.espp_plans.is_none());
}

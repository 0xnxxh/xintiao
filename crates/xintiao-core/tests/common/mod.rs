//! 各测试文件共用的夹具。数字是为了好算而编的，不代表任何真实政策；真实数据在仓库 data/ 下。
#![allow(dead_code)]

use std::path::PathBuf;
use std::str::FromStr;

use rust_decimal::Decimal;
use xintiao_core::city_policy::{CityPolicy, load_city};
use xintiao_core::national_policy::{NationalPolicy, TaxRules, load_national};
use xintiao_core::policy_validator;
use xintiao_core::special_deductions::SpecialDeductionStandards;
use xintiao_core::tax_table::{Bracket, TaxTable};
use xintiao_core::{CivilDate, Money, Rate};

pub fn yuan(value: i64) -> Money {
    Money::from_yuan(value)
}

pub fn fen(value: i64) -> Money {
    Money::from_fen(value)
}

pub fn rate(text: &str) -> Rate {
    Rate::parse(text).unwrap_or_else(|| panic!("比例写法不正确：{text}"))
}

pub fn dec(text: &str) -> Decimal {
    Decimal::from_str(text).unwrap_or_else(|_| panic!("十进制数写法不正确：{text}"))
}

/// 两个展示用金额在 1e-18 元以内视为相等。
///
/// `rust_decimal` 的往返计算可能在最后一位舍入，容差仍足以检出重复计入。
pub fn assert_same_amount(left: Decimal, right: Decimal) {
    let difference = (left - right).abs();
    assert!(difference < Decimal::new(1, 18), "金额不一致：{left} 与 {right} 相差 {difference}");
}

pub fn day(year: i32, month: i32, day: i32) -> CivilDate {
    CivilDate::new(year, month, day)
}

/// 仓库根目录下的 data/（正式政策数据）。
pub fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// 虚构城市。
pub const FIXTURE_JSON: &str = r#"
{
  "formatVersion": 1,
  "id": "fixture",
  "name": "测试市",
  "rentDeduction": "1500",
  "rentDeductionSource": "s1",
  "sources": {
    "s1": {"authority": "测试市人社局", "title": "测试文件", "url": "https://example.gov.cn/doc1",
           "publishedOn": "2025-06-20", "checkedOn": "2026-11-17"}
  },
  "items": [
    {"id": "pension", "name": "养老保险", "kind": "pension", "versions": [
      {"effectiveFrom": "2025-07-01", "effectiveTo": "2026-06-30", "baseMin": "6000", "baseMax": "30000",
       "employeeRate": "0.08", "employerRate": "0.16", "source": "s1"},
      {"effectiveFrom": "2026-07-01", "baseMin": "7000", "baseMax": "35000",
       "employeeRate": "0.08", "employerRate": "0.16", "source": "s1"}]},
    {"id": "medical-1", "name": "医疗保险一档", "kind": "medical", "choiceGroup": "medical", "versions": [
      {"effectiveFrom": "2025-07-01", "baseMin": "6000", "baseMax": "30000",
       "employeeRate": "0.02", "employerRate": "0.09", "employeeFixed": "3", "source": "s1"}]},
    {"id": "medical-2", "name": "医疗保险二档", "kind": "medical", "choiceGroup": "medical", "versions": [
      {"effectiveFrom": "2025-07-01", "baseMin": "10000", "baseMax": "10000",
       "employeeRate": "0.005", "employerRate": "0.015", "source": "s1"}]},
    {"id": "injury", "name": "工伤保险", "kind": "injury", "versions": [
      {"effectiveFrom": "2025-07-01", "baseMin": "6000", "baseMax": "30000",
       "employeeRate": "0", "employerRate": "0.004",
       "employerRateOptions": [{"name": "一类行业", "rate": "0.002"}, {"name": "八类行业", "rate": "0.019"}],
       "source": "s1"}]},
    {"id": "housing", "name": "住房公积金", "kind": "housingFund", "versions": [
      {"effectiveFrom": "2025-07-01", "baseMin": "2500", "baseMax": "36000",
       "employeeRate": "0.12", "employerRate": "0.12", "employeeRateRange": {"min": "0.05", "max": "0.12"},
       "employerMatchesEmployee": true, "rounding": "yuan", "source": "s1"}]},
    {"id": "housing-sup", "name": "补充公积金", "kind": "supplementalHousingFund", "optional": true, "versions": [
      {"effectiveFrom": "2025-07-01", "baseMin": "2500", "baseMax": "36000",
       "employeeRate": "0.05", "employerRate": "0.05", "employeeRateRange": {"min": "0.01", "max": "0.05"},
       "employerMatchesEmployee": true, "source": "s1"}]}
  ],
  "exemptBaseCap": [{"effectiveFrom": "2025-07-01", "amount": "36000", "source": "s1"}],
  "minimumWage": [{"effectiveFrom": "2025-07-01", "amount": "2500", "source": "s1"}]
}
"#;

pub fn fixture_city() -> CityPolicy {
    load_city(FIXTURE_JSON.as_bytes()).expect("夹具城市应通过校验")
}

/// 把夹具改坏一处后重新校验。
pub fn issues(old: &str, new: &str) -> Vec<String> {
    assert!(FIXTURE_JSON.contains(old), "夹具里找不到要替换的片段：{old}");
    let city: CityPolicy = serde_json::from_str(&FIXTURE_JSON.replace(old, new)).expect("改动后仍应能解码");
    policy_validator::validate(&city)
}

pub const SOURCE_JSON: &str = r#""sources": {"s1": {"authority": "测试机构", "title": "测试文件", "url": "https://example.gov.cn/doc",
                   "publishedOn": "2025-01-01", "checkedOn": "2026-11-17"}}"#;

/// 税率表数字取自规格 3.3；其余为测试夹具。
pub fn national_fixture_json() -> String {
    format!(
        r#"{{
  "formatVersion": 1, {SOURCE_JSON},
  "taxRules": {{
    "annualTable": [
      {{"upTo": "36000", "rate": "0.03", "quickDeduction": "0"}},
      {{"upTo": "144000", "rate": "0.1", "quickDeduction": "2520"}},
      {{"upTo": "300000", "rate": "0.2", "quickDeduction": "16920"}},
      {{"upTo": "420000", "rate": "0.25", "quickDeduction": "31920"}},
      {{"upTo": "660000", "rate": "0.3", "quickDeduction": "52920"}},
      {{"upTo": "960000", "rate": "0.35", "quickDeduction": "85920"}},
      {{"rate": "0.45", "quickDeduction": "181920"}}],
    "standardDeductionPerMonth": "5000",
    "housingFundExemptRateCap": "0.12", "annuityExemptRateCap": "0.04"
  }},
  "taxRulesSource": "s1",
  "specialDeductions": {{
    "childEducationPerChild": "2000", "infantCarePerChild": "2000", "elderlySupport": "3000",
    "elderlySupportSharedCap": "1500", "continuingEducationDegree": "400",
    "continuingEducationCertificate": "3600", "housingLoanInterest": "1000"}},
  "specialDeductionsSource": "s1"
}}"#
    )
}

pub fn national_fixture() -> NationalPolicy {
    load_national(national_fixture_json().as_bytes()).expect("全国夹具应通过校验")
}

pub fn holiday_fixture_json() -> String {
    format!(
        r#"{{"formatVersion": 1, "year": 2026, {SOURCE_JSON}, "noticeSource": "s1",
 "days": [{{"date": "2026-11-02", "name": "测试节", "kind": "statutory"}},
          {{"date": "2026-11-03", "name": "测试节", "kind": "adjustedRest"}},
          {{"date": "2026-11-07", "name": "测试节", "kind": "makeupWorkday"}}]}}"#
    )
}

/// 规格 3.3 表格里的专项附加扣除标准。
pub fn test_standards() -> SpecialDeductionStandards {
    SpecialDeductionStandards {
        child_education_per_child: yuan(2_000),
        infant_care_per_child: yuan(2_000),
        elderly_support: yuan(3_000),
        elderly_support_shared_cap: yuan(1_500),
        continuing_education_degree: yuan(400),
        continuing_education_certificate: yuan(3_600),
        housing_loan_interest: yuan(1_000),
    }
}

/// 综合所得年度税率表（规格 3.3）。
pub fn annual_table() -> TaxTable {
    let bracket = |up_to: Option<i64>, r: &str, quick: i64| Bracket {
        up_to: up_to.map(yuan),
        rate: rate(r),
        quick_deduction: yuan(quick),
    };
    TaxTable::new(vec![
        bracket(Some(36_000), "0.03", 0),
        bracket(Some(144_000), "0.10", 2_520),
        bracket(Some(300_000), "0.20", 16_920),
        bracket(Some(420_000), "0.25", 31_920),
        bracket(Some(660_000), "0.30", 52_920),
        bracket(Some(960_000), "0.35", 85_920),
        bracket(None, "0.45", 181_920),
    ])
}

pub fn test_rules() -> TaxRules {
    TaxRules {
        annual_table: annual_table(),
        standard_deduction_per_month: yuan(5_000),
        housing_fund_exempt_rate_cap: rate("0.12"),
        annuity_exempt_rate_cap: rate("0.04"),
    }
}

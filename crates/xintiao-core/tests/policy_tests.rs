mod common;

use std::collections::{BTreeSet, HashMap};

use common::*;
use xintiao_core::city_policy::{PolicyDataError, RoundingUnit, load_city};
use xintiao_core::contributions::{ContributionLine, InsuranceSettings, ItemOverride};
use xintiao_core::error::ContributionError;
use xintiao_core::{CivilDate, Money};

#[test]
fn fixture_is_valid() {
    fixture_city();
}

#[test]
fn rejects_newer_format_without_parsing() {
    let data = br#"{"formatVersion": 2, "somethingNew": true}"#;
    assert_eq!(load_city(data), Err(PolicyDataError::UnsupportedFormat { found: 2, supported: 1 }));
}

#[test]
fn detects_each_kind_of_mistake() {
    let has = |old: &str, new: &str, needle: &str| {
        let found = issues(old, new);
        assert!(found.iter().any(|i| i.contains(needle)), "应报「{needle}」，实际：{found:?}");
    };
    has(r#""baseMin": "7000", "baseMax": "35000""#, r#""baseMin": "7000", "baseMax": "3500""#, "上限低于下限");
    has(r#""effectiveFrom": "2026-07-01", "baseMin": "7000""#, r#""effectiveFrom": "2026-06-30", "baseMin": "7000""#, "重叠");
    has(r#""effectiveFrom": "2026-07-01", "baseMin": "7000""#, r#""effectiveFrom": "2026-07-02", "baseMin": "7000""#, "断档");
    has(
        r#""employeeRate": "0.08", "employerRate": "0.16", "source": "s1"},"#,
        r#""employeeRate": "8", "employerRate": "0.16", "source": "s1"},"#,
        "超出合理范围",
    );
    has("https://example.gov.cn/doc1", "", "缺原文链接");
    has(
        r#""employeeRate": "0.02", "employerRate": "0.09", "employeeFixed": "3", "source": "s1""#,
        r#""employeeRate": "0.02", "employerRate": "0.09", "employeeFixed": "3", "source": "nope""#,
        "来源 nope 不存在",
    );
    has(r#""rentDeduction": "1500""#, r#""rentDeduction": "1200""#, "住房租金");
    has(
        r#""employeeRate": "0.12", "employerRate": "0.12""#,
        r#""employeeRate": "0.13", "employerRate": "0.13""#,
        "不在可选范围内",
    );
}

#[test]
fn malformed_money_fails_decoding() {
    let data = FIXTURE_JSON.replace(r#""baseMin": "7000""#, r#""baseMin": "7,000""#);
    assert!(matches!(load_city(data.as_bytes()), Err(PolicyDataError::Decode(_))));
}

#[test]
fn missing_maximum_is_rejected_but_explicit_null_is_unlimited() {
    let missing = FIXTURE_JSON.replacen(r#""baseMin": "7000", "baseMax": "35000""#, r#""baseMin": "7000""#, 1);
    assert!(matches!(load_city(missing.as_bytes()), Err(PolicyDataError::Decode(_))));
    let unlimited = FIXTURE_JSON.replacen(r#""baseMin": "7000", "baseMax": "35000""#, r#""baseMin": "7000", "baseMax": null"#, 1);
    let city = load_city(unlimited.as_bytes()).unwrap();
    let line = city.contributions(day(2026, 7, 1), &settings(50_000)).unwrap().into_iter()
        .find(|line| line.item_id == "pension").unwrap();
    assert_eq!(line.base, yuan(50_000));
    assert_eq!(line.base_max, None);
    let serialized = serde_json::to_value(&line).unwrap();
    assert_eq!(serialized["baseMax"], serde_json::Value::Null);
}

fn settings(base: i64) -> InsuranceSettings {
    InsuranceSettings::new(yuan(base), yuan(base))
}

fn lines_on(s: &InsuranceSettings, date: CivilDate) -> HashMap<String, ContributionLine> {
    fixture_city().contributions(date, s).unwrap().into_iter().map(|l| (l.item_id.clone(), l)).collect()
}

fn lines(s: &InsuranceSettings) -> HashMap<String, ContributionLine> {
    lines_on(s, day(2026, 3, 1))
}

#[test]
fn defaults() {
    let l = lines(&settings(20_000));
    let keys: BTreeSet<&str> = l.keys().map(String::as_str).collect();
    assert_eq!(keys, BTreeSet::from(["pension", "medical-1", "injury", "housing"]));
    assert_eq!(l["pension"].employee, yuan(1_600));
    assert_eq!(l["pension"].employer, yuan(3_200));
    assert_eq!(l["medical-1"].employee, yuan(403)); // 2% + 固定 3 元
    assert_eq!(l["injury"].employee, Money::ZERO);
    assert_eq!(l["injury"].employer, yuan(80));
    assert_eq!(l["housing"].employee, yuan(2_400));
    assert_eq!(l["housing"].employer, yuan(2_400));
    assert!(!l["pension"].customized);
}

#[test]
fn base_is_clamped_and_version_switches_by_date() {
    let high = settings(50_000);
    assert_eq!(lines_on(&high, day(2026, 6, 30))["pension"].base, yuan(30_000));
    assert_eq!(lines_on(&high, day(2026, 7, 1))["pension"].base, yuan(35_000));
    assert_eq!(lines(&high)["housing"].base, yuan(36_000));
    let l = lines(&settings(4_000));
    assert_eq!(l["pension"].base, yuan(6_000));
    assert!(l["pension"].base_clamped);
    assert_eq!(l["housing"].base, yuan(4_000));
    // 申报基数和当地上下限随结果带出，界面据此解释「为什么扣得比预想多」
    assert_eq!(l["pension"].declared_base, yuan(4_000));
    assert_eq!(l["pension"].base_min, yuan(6_000));
    assert_eq!(l["pension"].base_max, Some(yuan(30_000)));
    assert_eq!(l["pension"].rounding, RoundingUnit::Fen);
    assert_eq!(l["housing"].rounding, RoundingUnit::Yuan);
}

#[test]
fn choice_group_and_optional_items() {
    let mut s = settings(20_000);
    s.choices.insert("medical".into(), "medical-2".into());
    s.enabled_optional.insert("housing-sup".into());
    let l = lines(&s);
    assert!(!l.contains_key("medical-1"));
    assert_eq!(l["medical-2"].base, yuan(10_000)); // 固定基数的方案
    assert_eq!(l["medical-2"].employee, yuan(50));
    assert_eq!(l["housing-sup"].employee, yuan(1_000));
}

#[test]
fn overrides() {
    let mut s = settings(20_000);
    s.overrides.insert("housing".into(), ItemOverride { employee_rate: Some(rate("0.07")), ..Default::default() });
    s.overrides
        .insert("pension".into(), ItemOverride { base: Some(yuan(3_000)), clamp_base: false, ..Default::default() });
    s.overrides.insert("injury".into(), ItemOverride { employer_rate: Some(rate("0.019")), ..Default::default() });
    let l = lines(&s);
    assert_eq!(l["housing"].employee, yuan(1_400));
    assert_eq!(l["housing"].employer, yuan(1_400)); // 双边相同，跟随个人比例
    assert!(l["housing"].customized);
    assert_eq!(l["pension"].base, yuan(3_000)); // 用户选择不截断
    assert_eq!(l["injury"].employer, yuan(380));
    s.overrides.insert("pension".into(), ItemOverride { base: Some(yuan(3_000)), ..Default::default() });
    assert_eq!(lines(&s)["pension"].base, yuan(6_000));
}

#[test]
fn rounding_unit() {
    // 公积金按元取整：12,345 × 12% = 1,481.4 → 1,481
    let l = lines(&settings(12_345));
    assert_eq!(l["housing"].employee, yuan(1_481));
    assert_eq!(l["pension"].employee, fen(98_760));
}

#[test]
fn date_without_version_fails() {
    let result = fixture_city().contributions(day(2025, 6, 30), &settings(20_000));
    assert_eq!(result, Err(ContributionError::NoVersion { item_id: "pension".into(), date: day(2025, 6, 30) }));
}

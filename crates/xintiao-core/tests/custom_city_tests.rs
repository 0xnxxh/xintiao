mod common;

use common::{test_rules, yuan};
use xintiao_core::custom_city::CustomCityPolicy;
use xintiao_core::contributions::InsuranceSettings;
use xintiao_core::year_projection::{project, MonthChange, YearInput};
use xintiao_core::CivilDate;

fn policy() -> CustomCityPolicy {
    serde_json::from_value(serde_json::json!({
        "name": "示例市", "rentDeduction": "1100", "versions": [{
        "effectiveFrom": "2026-01-01", "effectiveTo": "2026-12-31",
        "exemptBaseCap": "30000", "minimumWage": "2000",
        "items": [
            {"kind":"pension", "baseMin":"4000", "baseMax":"30000", "employeeRate":"0.08", "employerRate":"0.16", "employeeFixed":"0", "employerFixed":"0", "rounding":"fen"},
            {"kind":"medical", "baseMin":"4000", "baseMax":"30000", "employeeRate":"0.02", "employerRate":"0.08", "employeeFixed":"3", "employerFixed":"0", "rounding":"fen"},
            {"kind":"unemployment", "baseMin":"4000", "baseMax":"30000", "employeeRate":"0.005", "employerRate":"0.005", "employeeFixed":"0", "employerFixed":"0", "rounding":"fen"},
            {"kind":"injury", "baseMin":"0", "baseMax":"1000000", "employeeRate":"0", "employerRate":"0.002", "employeeFixed":"0", "employerFixed":"0", "rounding":"fen"},
            {"kind":"maternity", "baseMin":"4000", "baseMax":"30000", "employeeRate":"0", "employerRate":"0.008", "employeeFixed":"0", "employerFixed":"0", "rounding":"fen"},
            {"kind":"housingFund", "baseMin":"2000", "baseMax":"30000", "employeeRate":"0.12", "employerRate":"0.12", "employeeFixed":"0", "employerFixed":"0", "rounding":"fen"}
        ]}]
    })).unwrap()
}

#[test]
fn custom_policy_drives_real_projection_and_does_not_extrapolate() {
    let city = policy().to_city_policy().unwrap();
    let settings = InsuranceSettings::new(yuan(20_000), yuan(20_000));
    let input = YearInput::new(2026, vec![MonthChange::new(1, yuan(20_000))], vec![MonthChange::new(1, settings.clone())]);
    let result = project(&input, &city, &test_rules()).unwrap();
    let january = result[0].as_ref().unwrap();
    assert_eq!(january.employee_insurance, yuan(4_503));
    assert_eq!(january.tax.tax, xintiao_core::Money::from_fen(31_491));
    assert_eq!(january.net_cash, xintiao_core::Money::from_fen(1_518_209));
    assert!(city.contributions(CivilDate::new(2027, 1, 1), &settings).is_err());
}

#[test]
fn custom_policy_rejects_missing_duplicate_invalid_and_extreme_values() {
    let mut invalid = policy();
    invalid.versions[0].items.pop();
    assert!(invalid.to_city_policy().is_err());
    let mut invalid = policy();
    invalid.versions[0].items[1].kind = invalid.versions[0].items[0].kind;
    assert!(invalid.to_city_policy().is_err());
    let mut invalid = policy();
    invalid.versions[0].items[0].base_min = yuan(40_000);
    assert!(invalid.to_city_policy().is_err());
    let mut invalid = policy();
    invalid.versions[0].items[0].base_max = xintiao_core::Money::from_fen(i64::MAX);
    assert!(invalid.to_city_policy().is_err());
    let mut invalid = policy();
    invalid.versions[0].effective_to = CivilDate::new(2025, 12, 31);
    assert!(invalid.to_city_policy().is_err());
    let mut value = serde_json::to_value(policy()).unwrap();
    value["versions"][0]["items"][0].as_object_mut().unwrap().remove("employeeRate");
    assert!(serde_json::from_value::<CustomCityPolicy>(value).is_err());
}

#[test]
fn custom_versions_follow_effective_dates_and_reject_overlap() {
    let mut policy = policy();
    policy.versions[0].effective_to = CivilDate::new(2026, 6, 30);
    let mut later = policy.versions[0].clone();
    later.effective_from = CivilDate::new(2026, 7, 1);
    later.effective_to = CivilDate::new(2026, 12, 31);
    later.items[0].employee_rate = xintiao_core::Rate::parse("0.1").unwrap();
    policy.versions.push(later);
    let city = policy.to_city_policy().unwrap();
    let settings = InsuranceSettings::new(yuan(20_000), yuan(20_000));
    assert_eq!(city.contributions(CivilDate::new(2026, 6, 1), &settings).unwrap()[0].employee, yuan(1600));
    assert_eq!(city.contributions(CivilDate::new(2026, 7, 1), &settings).unwrap()[0].employee, yuan(2000));
    policy.versions[1].effective_from = CivilDate::new(2026, 6, 30);
    assert!(policy.to_city_policy().is_err());
    policy.versions[1].effective_from = CivilDate::new(2026, 7, 2);
    assert!(policy.to_city_policy().is_err());
}

#[test]
fn custom_item_can_use_the_declared_base_without_limits() {
    let mut policy = policy();
    let injury = &mut policy.versions[0].items[3];
    injury.no_base_clamp = true;
    injury.base_min = yuan(0);
    injury.base_max = yuan(0);
    let city = policy.to_city_policy().unwrap();
    let settings = InsuranceSettings::new(yuan(20_000), yuan(20_000));
    let lines = city.contributions(CivilDate::new(2026, 1, 1), &settings).unwrap();
    assert_eq!(lines[3].base, yuan(20_000));
    assert_eq!(lines[3].employer, yuan(40));
    assert!(lines[3].no_base_clamp);
}

#[test]
fn custom_policy_supports_employer_base_and_annual_charge() {
    let mut value = serde_json::to_value(policy()).unwrap();
    let housing = &mut value["versions"][0]["items"][5];
    housing["employerBase"] = serde_json::json!("25000");
    housing["employerBaseMin"] = serde_json::json!("5000");
    housing["employerBaseMax"] = serde_json::json!("22000");
    let medical = &mut value["versions"][0]["items"][1];
    medical["annualFixedMonth"] = serde_json::json!(3);
    medical["employeeAnnualFixed"] = serde_json::json!("120");
    medical["employerAnnualFixed"] = serde_json::json!("60");
    let city = serde_json::from_value::<CustomCityPolicy>(value).unwrap().to_city_policy().unwrap();
    let settings = InsuranceSettings::new(yuan(20_000), yuan(20_000));
    let lines = city.contributions(CivilDate::new(2026, 3, 1), &settings).unwrap();
    assert_eq!(lines[1].employee, yuan(523));
    assert_eq!(lines[1].employer, yuan(1660));
    assert_eq!(lines[5].base, yuan(20_000));
    assert_eq!(lines[5].employer_base, yuan(22_000));
    assert_eq!(lines[5].employer, yuan(2640));
    assert_eq!(city.contributions(CivilDate::new(2026, 4, 1), &settings).unwrap()[1].employee, yuan(403));
    let input = YearInput::new(2026, vec![MonthChange::new(1, yuan(20_000))], vec![MonthChange::new(1, settings)]);
    let january = project(&input, &city, &test_rules()).unwrap()[0].clone().unwrap();
    assert_eq!(january.housing_fund_employer_taxable, yuan(240));
}

#[test]
fn custom_policy_rejects_incomplete_employer_range_and_invalid_annual_month() {
    let mut value = serde_json::to_value(policy()).unwrap();
    value["versions"][0]["items"][0]["employerBaseMin"] = serde_json::json!("1000");
    assert!(serde_json::from_value::<CustomCityPolicy>(value).unwrap().to_city_policy().is_err());
    let mut value = serde_json::to_value(policy()).unwrap();
    value["versions"][0]["items"][0]["annualFixedMonth"] = serde_json::json!(13);
    assert!(serde_json::from_value::<CustomCityPolicy>(value).unwrap().to_city_policy().is_err());
}

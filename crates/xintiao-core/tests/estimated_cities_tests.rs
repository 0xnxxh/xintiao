mod common;

use common::*;
use xintiao_core::contributions::InsuranceSettings;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::special_deductions::{SpecialDeductionEntry, SpecialDeductionKind};
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::project;
use xintiao_core::CivilDate;

fn store() -> PolicyStore {
    PolicyStore::new(data_dir(), std::env::temp_dir().join(format!("xintiao-estimates-{}", uuid::Uuid::new_v4())))
}

#[test]
fn directory_regions_without_local_data_inherit_provincial_estimates() {
    let store = store();
    let cities = store.available_cities().unwrap();
    for (province, name) in [
        ("河南", "济源"), ("湖北", "神农架林区"), ("新疆", "石河子"),
        ("新疆", "阿拉尔"), ("新疆", "图木舒克"), ("新疆", "五家渠"),
        ("新疆", "北屯"), ("新疆", "铁门关"), ("新疆", "双河"),
        ("新疆", "可克达拉"), ("新疆", "昆玉"), ("新疆", "胡杨河"),
        ("新疆", "新星"), ("新疆", "白杨"),
    ] {
        let entry = cities.iter().find(|city| city.province.as_deref() == Some(province) && city.name == name)
            .unwrap_or_else(|| panic!("missing {province} {name}"));
        let city = store.city(&entry.id).unwrap();
        assert_eq!(city.name, name);
        let profile = UserProfile::new(entry.id.clone(), yuan(20_000));
        let input = profile.year_input(2026, &store.national().unwrap(), &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
        assert_eq!(project(&input, &city, &store.national().unwrap().tax_rules).unwrap().iter().flatten().count(), 12);
    }
}

#[test]
fn province_fallback_keeps_the_requested_city_and_rejects_unknown_provinces() {
    let store = store();
    let city = store.city("province:江苏:昆山").unwrap();
    assert_eq!(city.name, "昆山");
    assert_eq!(city.id, "province:江苏:昆山");
    assert!(store.city("province:不存在:某市").is_err());
    assert!(store.city("province:江苏:").is_err());
}

#[test]
fn inherited_cities_follow_their_province_data() {
    let store = store();
    let named = store.city("province:河南:济源").unwrap();
    let other = store.city("province:河南:某地区").unwrap();
    assert_eq!(named.items, other.items);
    assert_eq!(named.rent_deduction, other.rent_deduction);
}

#[test]
fn unified_data_rejects_detailed_policy_with_mismatched_identity() {
    let downloaded = std::env::temp_dir().join(format!("xintiao-invalid-city-{}", uuid::Uuid::new_v4()));
    let store = PolicyStore::new(data_dir(), &downloaded);
    let mut index: serde_json::Value = serde_json::from_slice(&std::fs::read(data_dir().join("index.json")).unwrap()).unwrap();
    index["cityData"]["revision"] = (index["cityData"]["revision"].as_u64().unwrap() + 1).into();
    let mut updated: serde_json::Value = serde_json::from_slice(&std::fs::read(data_dir().join("cities.json")).unwrap()).unwrap();
    let city = updated["cities"].as_array_mut().unwrap().iter_mut().find(|city| city["id"] == "beijing").unwrap();
    city["policy"]["id"] = "wrong-id".into();
    let index_bytes = serde_json::to_vec(&index).unwrap();
    let data_bytes = serde_json::to_vec(&updated).unwrap();
    let report = store.update(|path| match path {
        "index.json" => Ok(index_bytes.clone()),
        "cities.json" => Ok(data_bytes.clone()),
        _ => Err(std::io::Error::other(format!("unexpected fetch: {path}")).into()),
    }).unwrap();
    assert!(report.failed.contains_key("cities.json"));
    assert_eq!(store.city("beijing").unwrap().name, "北京");
    let _ = std::fs::remove_dir_all(downloaded);
}

#[test]
fn common_cities_are_available_without_manual_policy_entry() {
    let store = store();
    let cities = store.available_cities().unwrap();
    assert!(cities.len() >= 300);
    for (province, name) in [("广东", "广州"), ("广东", "深圳"), ("浙江", "杭州"), ("吉林", "延边朝鲜族自治州"), ("海南", "琼海"), ("湖北", "潜江")] {
        let city = cities.iter().find(|city| city.province.as_deref() == Some(province) && city.name == name)
            .unwrap_or_else(|| panic!("missing {province} {name}"));
        let policy = store.city(&city.id).unwrap();
        assert_eq!(policy.id, city.id);
        assert!(policy.minimum_wage.is_empty());
        let profile = UserProfile::new(city.id.clone(), yuan(20_000));
        let national = store.national().unwrap();
        let input = profile.year_input(2026, &national, &policy, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
        assert_eq!(project(&input, &policy, &national.tax_rules).unwrap().iter().flatten().count(), 12);
    }
}

#[test]
fn qianjiang_combines_provincial_social_and_local_housing_references() {
    let cities = store().available_cities().unwrap();
    let qianjiang = cities.iter().find(|city| city.name == "潜江" && city.province.as_deref() == Some("湖北")).unwrap();
    let city = store().city(&qianjiang.id).unwrap();
    let lines = city.contributions(CivilDate::new(2026, 11, 1), &InsuranceSettings::new(yuan(30_000), yuan(30_000))).unwrap();
    let pension = lines.iter().find(|line| line.item_id == "pension").unwrap();
    let housing = lines.iter().find(|line| line.item_id == "housing-fund").unwrap();
    assert_eq!(pension.base_max, Some(yuan(22761)));
    assert_eq!(housing.base_min, yuan(1970));
    assert_eq!(housing.base_max, Some(yuan(22204)));
}

#[test]
fn qionghai_uses_provincial_insurance_and_local_housing_limits() {
    let cities = store().available_cities().unwrap();
    let qionghai = cities.iter().find(|city| city.name == "琼海" && city.province.as_deref() == Some("海南")).unwrap();
    let city = store().city(&qionghai.id).unwrap();
    let lines = city.contributions(CivilDate::new(2026, 11, 1), &InsuranceSettings::new(yuan(30_000), yuan(30_000))).unwrap();
    let pension = lines.iter().find(|line| line.item_id == "pension").unwrap();
    let housing = lines.iter().find(|line| line.item_id == "housing-fund").unwrap();
    assert_eq!(pension.base_max, Some(yuan(24762)));
    assert_eq!(housing.base_min, yuan(2070));
    assert_eq!(housing.base_max, Some(fen(2_846_367)));
}

#[test]
fn guangzhou_uses_personal_contributions_for_take_home() {
    let city = store().city("estimate-gz").unwrap();
    let lines = city.contributions(CivilDate::new(2026, 11, 1), &InsuranceSettings::new(yuan(20_000), yuan(20_000))).unwrap();
    let employee = |id: &str| lines.iter().find(|line| line.item_id == id).unwrap().employee;
    assert_eq!(employee("pension"), yuan(1_600));
    assert_eq!(employee("medical"), yuan(400));
    assert_eq!(employee("unemployment"), yuan(40));
    assert_eq!(employee("housing-fund"), yuan(2_400));
    assert_eq!(employee("injury"), yuan(0));
    assert_eq!(employee("maternity"), yuan(0));
}

#[test]
fn xinjiang_medical_keeps_the_minimum_without_capping_high_income() {
    let store = store();
    let entries = store.available_cities().unwrap();
    for name in ["乌鲁木齐", "克拉玛依", "克孜勒苏柯尔克孜自治州"] {
        let entry = entries.iter().find(|city| city.name == name && city.province.as_deref() == Some("新疆")).unwrap();
        let city = store.city(&entry.id).unwrap();
        for (declared, expected) in [(3_000, 5_246), (20_000, 20_000), (40_000, 40_000)] {
            let lines = city.contributions(CivilDate::new(2026, 11, 1), &InsuranceSettings::new(yuan(declared), yuan(declared))).unwrap();
            let medical = lines.iter().find(|line| line.item_id == "medical").unwrap();
            assert_eq!(medical.base, yuan(expected), "{name}, declared {declared}");
            assert_eq!(medical.employee, yuan(expected).times(rate("0.02").value), "{name}, declared {declared}");
            assert_eq!(medical.base_max, None, "{name}");
            if declared == 40_000 {
                assert_eq!(medical.employer_base, yuan(40_000), "{name}");
                assert_eq!(medical.employer_base_max, None, "{name}");
                assert_eq!(lines.iter().find(|line| line.item_id == "pension").unwrap().base, yuan(26_231), "{name}");
            }
        }
    }

    let guangzhou = store.city("estimate-gz").unwrap();
    let lines = guangzhou.contributions(CivilDate::new(2026, 11, 1), &InsuranceSettings::new(yuan(40_000), yuan(40_000))).unwrap();
    assert_eq!(lines.iter().find(|line| line.item_id == "medical").unwrap().base, yuan(31_170));
}

#[test]
fn uncapped_medical_changes_withholding_and_take_home() {
    let store = store();
    let entry = store.available_cities().unwrap().into_iter().find(|city| city.name == "乌鲁木齐").unwrap();
    let city = store.city(&entry.id).unwrap();
    let mut capped_city = city.clone();
    capped_city.items.iter_mut().find(|item| item.id == "medical").unwrap().versions[0].base_max = Some(yuan(26_231));
    let national = store.national().unwrap();
    let profile = UserProfile::new(entry.id, yuan(40_000));
    let holidays = HolidaysByYear::new();
    let uncapped_input = profile.year_input(2026, &national, &city, &YearInputOptions::default(), &holidays).unwrap();
    let capped_input = profile.year_input(2026, &national, &capped_city, &YearInputOptions::default(), &holidays).unwrap();
    let uncapped = project(&uncapped_input, &city, &national.tax_rules).unwrap()[0].clone().unwrap();
    let capped = project(&capped_input, &capped_city, &national.tax_rules).unwrap()[0].clone().unwrap();
    assert_eq!(uncapped.tax.cumulative_exempt_insurance - capped.tax.cumulative_exempt_insurance, fen(27_538));
    assert!(uncapped.net_cash < capped.net_cash);
    assert!(uncapped.tax.tax < capped.tax.tax);
}

#[test]
fn inherited_xinjiang_reference_retains_uncapped_medical() {
    let store = store();
    for id in ["province:新疆:石河子", "province:新疆:某地区"] {
        let city = store.city(id).unwrap();
        let lines = city.contributions(CivilDate::new(2026, 11, 1), &InsuranceSettings::new(yuan(40_000), yuan(40_000))).unwrap();
        let medical = lines.iter().find(|line| line.item_id == "medical").unwrap();
        assert_eq!(medical.base, yuan(40_000), "{id}");
        assert_eq!(medical.base_max, None, "{id}");
    }
}

#[test]
fn weihai_rent_deduction_is_included_in_withholding() {
    let store = store();
    let city = store.city("estimate-wh").unwrap();
    let national = store.national().unwrap();
    assert_eq!(city.rent_deduction, yuan(1_100));

    let mut profile = UserProfile::new(city.id.clone(), yuan(20_000));
    let no_rent = profile.year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    profile.special_deductions = vec![SpecialDeductionEntry::new(SpecialDeductionKind::HousingRent)];
    let with_rent = profile.year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    let no_rent_january = project(&no_rent, &city, &national.tax_rules).unwrap()[0].clone().unwrap();
    let with_rent_january = project(&with_rent, &city, &national.tax_rules).unwrap()[0].clone().unwrap();
    assert_eq!(with_rent_january.tax.cumulative_special_additional, yuan(1_100));
    assert_eq!(no_rent_january.tax.tax - with_rent_january.tax.tax, yuan(33));
}

#[test]
fn current_hubei_reference_uses_the_provincial_social_base() {
    let cities = store().available_cities().unwrap();
    let wuhan = cities.iter().find(|city| city.name == "武汉").unwrap();
    let city = store().city(&wuhan.id).unwrap();
    let lines = city.contributions(CivilDate::new(2026, 11, 1), &InsuranceSettings::new(yuan(30_000), yuan(30_000))).unwrap();
    for id in ["pension", "medical", "unemployment", "maternity", "injury"] {
        let line = lines.iter().find(|line| line.item_id == id).unwrap();
        assert_eq!(line.base_min, yuan(4552), "{id}");
        assert_eq!(line.base_max, Some(yuan(22761)), "{id}");
    }
}

#[test]
fn existing_city_data_remains_preferred_over_estimates() {
    let store = store();
    let cities = store.available_cities().unwrap();
    assert_eq!(cities.iter().filter(|city| city.name == "北京" && city.province.as_deref() == Some("北京")).count(), 1);
    assert!(cities.iter().any(|city| city.id == "beijing"));
    assert!(cities.iter().any(|city| city.id == "suzhou"));
}

#[test]
fn all_available_cities_can_project_a_year() {
    let store = store();
    let national = store.national().unwrap();
    for entry in store.available_cities().unwrap() {
        let city = store.city(&entry.id).unwrap_or_else(|error| panic!("{}: {error}", entry.name));
        let profile = UserProfile::new(entry.id, yuan(20_000));
        let input = profile.year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new())
            .unwrap_or_else(|error| panic!("{}: {error}", entry.name));
        let months = project(&input, &city, &national.tax_rules)
            .unwrap_or_else(|error| panic!("{}: {error}", entry.name));
        assert_eq!(months.iter().flatten().count(), 12, "{}", entry.name);
    }
}

#[test]
fn estimate_updates_are_validated_and_failed_updates_keep_the_previous_version() {
    let downloaded = std::env::temp_dir().join(format!("xintiao-estimate-update-{}", uuid::Uuid::new_v4()));
    let store = PolicyStore::new(data_dir(), &downloaded);
    let mut index: serde_json::Value = serde_json::from_slice(&std::fs::read(data_dir().join("index.json")).unwrap()).unwrap();
    let revision = index["cityData"]["revision"].as_u64().unwrap();
    index["cityData"]["revision"] = (revision + 1).into();
    let mut updated: serde_json::Value = serde_json::from_slice(&std::fs::read(data_dir().join("cities.json")).unwrap()).unwrap();
    updated["cities"].as_array_mut().unwrap().iter_mut().find(|city| city["id"] == "estimate-gz").unwrap()["rent"] = "1100".into();
    let index_bytes = serde_json::to_vec(&index).unwrap();
    let data_bytes = serde_json::to_vec(&updated).unwrap();
    let report = store.update(|path| match path {
        "index.json" => Ok(index_bytes.clone()),
        "cities.json" => Ok(data_bytes.clone()),
        _ => Err(std::io::Error::other(format!("unexpected fetch: {path}")).into()),
    }).unwrap();
    assert!(report.updated.iter().any(|path| path == "cities.json"));
    assert_eq!(store.city("estimate-gz").unwrap().rent_deduction, yuan(1100));
    index["cityData"]["revision"] = (revision + 2).into();
    let invalid_index = serde_json::to_vec(&index).unwrap();
    let report = store.update(|path| match path {
        "index.json" => Ok(invalid_index.clone()),
        "cities.json" => Ok(br#"{"formatVersion":1,"cities":[]}"#.to_vec()),
        _ => Err(std::io::Error::other(format!("unexpected fetch: {path}")).into()),
    }).unwrap();
    assert!(report.failed.contains_key("cities.json"));
    assert_eq!(store.city("estimate-gz").unwrap().rent_deduction, yuan(1100));
    std::fs::remove_dir_all(downloaded).unwrap();
}

#[test]
fn catalog_loaded_from_bytes_matches_the_store() {
    use xintiao_core::policy_store::CityCatalog;

    let store = store();
    let catalog = CityCatalog::load(&std::fs::read(data_dir().join("cities.json")).unwrap()).unwrap();
    let cities = catalog.available_cities();
    assert_eq!(cities, store.available_cities().unwrap());
    for city in &cities {
        assert_eq!(catalog.city(&city.id).unwrap(), store.city(&city.id).unwrap());
    }
    assert_eq!(catalog.city("province:江苏:昆山").unwrap(), store.city("province:江苏:昆山").unwrap());
    assert!(catalog.city("province:不存在:某市").is_err());
    assert!(catalog.city("province:江苏:").is_err());
    assert!(catalog.city("nowhere").is_err());
    assert!(CityCatalog::load(b"{}").is_err());
}

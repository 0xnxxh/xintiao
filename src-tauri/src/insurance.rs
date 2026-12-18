#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use xintiao_core::contributions::ItemOverride;
    use xintiao_core::policy_store::PolicyStore;
    use xintiao_core::user_profile::UserProfile;
    use xintiao_core::{CivilDate, Money, Rate};

    use super::*;

    #[test]
    fn saves_item_overrides_and_optional_insurance_without_losing_other_settings() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let store = PolicyStore::new(data, std::env::temp_dir().join("xintiao-insurance-no-updates"));
        let city = store.city("shanghai").unwrap();
        let mut profile = UserProfile::new("shanghai", Money::from_yuan(20_000));
        profile.insurance_overrides.insert("old-city-item".into(), ItemOverride {
            employee_rate: Some(Rate::parse("0.03").unwrap()), ..Default::default()
        });
        let expected = InsuranceSnapshot::from_profile(&profile);
        let mut updated = expected.clone();
        updated.overrides.insert("housing-fund".into(), ItemOverride {
            employee_rate: Some(Rate::parse("0.08").unwrap()), ..Default::default()
        });
        updated.overrides.insert("pension".into(), ItemOverride {
            base: Some(Money::from_yuan(2000)), clamp_base: false, ..Default::default()
        });
        updated.enabled_optional.insert("supplemental-housing-fund".into());
        let changed = update(&profile, &city, &expected, updated.clone()).unwrap();
        let lines = city.contributions(CivilDate::new(2026, 11, 1), &changed.insurance_settings()).unwrap();
        assert_eq!(lines.iter().find(|line| line.item_id == "pension").unwrap().base, Money::from_yuan(2000));
        assert_eq!(lines.iter().find(|line| line.item_id == "housing-fund").unwrap().employee_rate, Rate::parse("0.08").unwrap());
        assert!(lines.iter().any(|line| line.item_id == "supplemental-housing-fund"));
        assert_eq!(changed.insurance_overrides["old-city-item"], profile.insurance_overrides["old-city-item"]);
        assert_eq!(changed.monthly_salary, profile.monthly_salary);
        assert!(update(&changed, &city, &expected, updated.clone()).is_err());
        let mut salary_changed = profile.clone();
        salary_changed.monthly_salary = Money::from_yuan(25_000);
        assert!(update(&salary_changed, &city, &expected, updated.clone()).is_err());
        let mut invalid = expected.clone();
        invalid.overrides.insert("housing-fund".into(), ItemOverride {
            employee_rate: Some(Rate::parse("1.01").unwrap()), ..Default::default()
        });
        assert!(update(&profile, &city, &expected, invalid).is_err());
        let mut discard = expected.clone();
        discard.overrides = BTreeMap::new();
        discard.enabled_optional = BTreeSet::new();
        assert!(update(&profile, &city, &expected, discard).is_err());
        assert!(profile.enabled_optional_items.is_empty());
    }

    #[test]
    fn policy_view_uses_current_version_and_rejects_unknown_new_choices() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let store = PolicyStore::new(data, std::env::temp_dir().join("xintiao-insurance-no-updates"));
        let city = store.city("beijing").unwrap();
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let view = policy_view(&profile, &city, CivilDate::new(2026, 11, 1)).unwrap();
        let housing = view.items.iter().find(|item| item.id == "housing-fund").unwrap();
        assert_eq!(housing.employee_rate_range.unwrap().min, Rate::parse("0.05").unwrap());
        assert_eq!(housing.employee_rate_range.unwrap().max, Rate::parse("0.12").unwrap());
        assert!(housing.source.is_some());
        let expected = InsuranceSnapshot::from_profile(&profile);
        let mut invalid = expected.clone();
        invalid.choices.insert("medical".into(), "invented".into());
        assert!(update(&profile, &city, &expected, invalid).is_err());
        let mut invalid = expected.clone();
        invalid.enabled_optional.insert("housing-fund".into());
        assert!(update(&profile, &city, &expected, invalid).is_err());
    }

    #[test]
    fn policy_view_exposes_uncapped_medical_without_hiding_its_minimum() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let store = PolicyStore::new(data, std::env::temp_dir().join("xintiao-insurance-no-updates"));
        let city = store.available_cities().unwrap().into_iter().find(|entry| entry.name == "乌鲁木齐").unwrap();
        let policy = store.city(&city.id).unwrap();
        let profile = UserProfile::new(city.id, Money::from_yuan(40_000));
        let view = policy_view(&profile, &policy, CivilDate::new(2026, 11, 1)).unwrap();
        let medical = view.items.iter().find(|item| item.id == "medical").unwrap();
        assert_eq!(medical.base_min, Some(Money::from_yuan(5_246)));
        assert_eq!(medical.base_max, None);
        assert!(!medical.no_base_clamp);
        let item = serde_json::to_value(medical).unwrap();
        assert_eq!(item["baseMax"], serde_json::Value::Null);
    }

    #[test]
    fn policy_view_exposes_independent_employer_base_and_annual_charge() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let store = PolicyStore::new(data, std::env::temp_dir().join("xintiao-insurance-no-updates"));
        let mut city = store.city("beijing").unwrap();
        let version = city.items[0].versions.last_mut().unwrap();
        version.employer_base = Some(Money::from_yuan(25000));
        version.employer_base_min = Some(Money::from_yuan(5000));
        version.employer_base_max = Some(Money::from_yuan(22000));
        version.annual_fixed_month = Some(3);
        version.employee_annual_fixed = Some(Money::from_yuan(120));
        version.employer_annual_fixed = Some(Money::ZERO);
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let view = policy_view(&profile, &city, CivilDate::new(2026, 11, 1)).unwrap();
        let item = &view.items[0];
        assert_eq!(item.employer_base, Some(Money::from_yuan(25000)));
        assert_eq!(item.employer_base_max, Some(Money::from_yuan(22000)));
        assert_eq!(item.annual_fixed_month, Some(3));
        assert_eq!(item.employee_annual_fixed, Some(Money::from_yuan(120)));
    }
}
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use xintiao_core::city_policy::{CityPolicy, PolicySource, RateRange};
use xintiao_core::contributions::ItemOverride;
use xintiao_core::user_profile::{SalaryChange, UserProfile};
use xintiao_core::{CivilDate, Money, Rate};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InsuranceSnapshot {
    pub city_id: String,
    pub monthly_salary: Money,
    pub salary_changes: Option<Vec<SalaryChange>>,
    pub social_base: Option<Money>,
    pub housing_base: Option<Money>,
    pub overrides: BTreeMap<String, ItemOverride>,
    pub choices: BTreeMap<String, String>,
    pub enabled_optional: BTreeSet<String>,
}

impl InsuranceSnapshot {
    pub fn from_profile(profile: &UserProfile) -> Self {
        Self {
            city_id: profile.city_id.clone(),
            monthly_salary: profile.monthly_salary,
            salary_changes: profile.salary_changes.clone(),
            social_base: profile.social_base,
            housing_base: profile.housing_base,
            overrides: profile.insurance_overrides.clone(),
            choices: profile.insurance_choices.clone(),
            enabled_optional: profile.enabled_optional_items.clone(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InsurancePolicyItem {
    pub id: String,
    pub name: String,
    pub optional: bool,
    pub choice_group: Option<String>,
    pub effective_from: Option<CivilDate>,
    pub base_min: Option<Money>,
    pub base_max: Option<Money>,
    pub no_base_clamp: bool,
    pub employer_base: Option<Money>,
    pub employer_base_min: Option<Money>,
    pub employer_base_max: Option<Money>,
    pub employee_rate: Option<Rate>,
    pub employer_rate: Option<Rate>,
    pub employee_fixed: Option<Money>,
    pub employer_fixed: Option<Money>,
    pub annual_fixed_month: Option<i32>,
    pub employee_annual_fixed: Option<Money>,
    pub employer_annual_fixed: Option<Money>,
    pub employee_rate_range: Option<RateRange>,
    pub employer_matches_employee: bool,
    pub source: Option<PolicySource>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InsurancePolicyView {
    pub city_id: String,
    pub city_name: String,
    pub date: CivilDate,
    pub salary: Money,
    pub items: Vec<InsurancePolicyItem>,
}

pub fn policy_view(profile: &UserProfile, city: &CityPolicy, date: CivilDate) -> Result<InsurancePolicyView, String> {
    if city.id != profile.city_id || !date.is_valid() {
        return Err("城市或日期已变化，请重新打开缴费设置。".into());
    }
    Ok(InsurancePolicyView {
        city_id: city.id.clone(),
        city_name: city.name.clone(),
        date,
        salary: profile.salary_on(date),
        items: city.items.iter().map(|item| {
            let version = item.version(date);
            InsurancePolicyItem {
                id: item.id.clone(),
                name: item.name.clone(),
                optional: item.optional == Some(true),
                choice_group: item.choice_group.clone(),
                effective_from: version.map(|value| value.effective_from),
                base_min: version.map(|value| value.base_min),
                base_max: version.and_then(|value| value.base_max),
                no_base_clamp: version.and_then(|value| value.no_base_clamp) == Some(true),
                employer_base: version.and_then(|value| value.employer_base),
                employer_base_min: version.and_then(|value| value.employer_base_min),
                employer_base_max: version.and_then(|value| value.employer_base_max),
                employee_rate: version.map(|value| value.employee_rate),
                employer_rate: version.map(|value| value.employer_rate),
                employee_fixed: version.and_then(|value| value.employee_fixed),
                employer_fixed: version.and_then(|value| value.employer_fixed),
                annual_fixed_month: version.and_then(|value| value.annual_fixed_month),
                employee_annual_fixed: version.and_then(|value| value.employee_annual_fixed),
                employer_annual_fixed: version.and_then(|value| value.employer_annual_fixed),
                employee_rate_range: version.and_then(|value| value.employee_rate_range),
                employer_matches_employee: version.and_then(|value| value.employer_matches_employee) == Some(true),
                source: version.and_then(|value| city.sources.get(&value.source)).cloned(),
            }
        }).collect(),
    })
}

pub fn update(
    profile: &UserProfile,
    city: &CityPolicy,
    expected: &InsuranceSnapshot,
    updated: InsuranceSnapshot,
) -> Result<UserProfile, String> {
    if InsuranceSnapshot::from_profile(profile) != *expected || city.id != profile.city_id || updated.city_id != city.id {
        return Err("城市或缴费设置已变化，请重新打开。".into());
    }
    if updated.monthly_salary != expected.monthly_salary || updated.salary_changes != expected.salary_changes
        || updated.social_base != expected.social_base || updated.housing_base != expected.housing_base {
        return Err("月薪或申报基数不能在此处修改。".into());
    }
    let known_item = |id: &str| city.items.iter().any(|item| item.id == id);
    for (id, value) in expected.overrides.iter().filter(|(id, _)| !known_item(id)) {
        if updated.overrides.get(id) != Some(value) {
            return Err("其他城市的缴费覆盖不能在此处修改。".into());
        }
    }
    for (id, value) in &updated.overrides {
        if !known_item(id) {
            if expected.overrides.get(id) != Some(value) {
                return Err("当前城市不包含该缴费项目。".into());
            }
            continue;
        }
        if value.base.is_some_and(|base| base <= Money::ZERO)
            || [value.employee_rate, value.employer_rate].into_iter().flatten().any(|rate| rate > Rate::parse("1").unwrap()) {
            return Err("缴费基数须为正数，缴费比例须在 0% 至 100% 之间。".into());
        }
    }
    let valid_choice = |group: &str, id: &str| city.items.iter()
        .any(|item| item.id == id && item.choice_group.as_deref() == Some(group));
    for (group, id) in &expected.choices {
        if !valid_choice(group, id) && updated.choices.get(group) != Some(id) {
            return Err("其他城市的缴费方案不能在此处修改。".into());
        }
    }
    for (group, id) in &updated.choices {
        if !valid_choice(group, id) && expected.choices.get(group) != Some(id) {
            return Err("缴费方案与当前城市不匹配。".into());
        }
    }
    let optional_item = |id: &str| city.items.iter().any(|item| item.id == id && item.optional == Some(true));
    for id in expected.enabled_optional.iter().filter(|id| !optional_item(id)) {
        if !updated.enabled_optional.contains(id) {
            return Err("其他城市的可选缴费项目不能在此处修改。".into());
        }
    }
    for id in &updated.enabled_optional {
        if !optional_item(id) && !expected.enabled_optional.contains(id) {
            return Err("当前城市不包含该可选缴费项目。".into());
        }
    }
    let mut profile = profile.clone();
    profile.insurance_overrides = updated.overrides;
    profile.insurance_choices = updated.choices;
    profile.enabled_optional_items = updated.enabled_optional;
    Ok(profile)
}


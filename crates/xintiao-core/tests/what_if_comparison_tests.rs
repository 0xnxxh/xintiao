mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use uuid::Uuid;
use xintiao_core::bonus::{BonusEntry, BonusMethod};
use xintiao_core::city_policy::{CityPolicy, InsuranceKind, RateRange};
use xintiao_core::contributions::ItemOverride;
use xintiao_core::leave::{LeaveDuration, LeaveEntry, LeaveKind};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::special_deductions::{SpecialDeductionEntry, SpecialDeductionKind};
use xintiao_core::user_profile::{SalaryChange, UserProfile, YearInputOptions};
use xintiao_core::what_if::{WhatIfComparison, WhatIfScenario};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{self, MonthResult};
use xintiao_core::{Money, ProjectionError};

/// 仓库 data/ 下的正式全国数据（没有下载过的更新）。
fn store_national() -> NationalPolicy {
    let downloads = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloads).national().expect("正式全国数据应能读取")
}

fn calculate(
    profile: &UserProfile,
    national: &NationalPolicy,
    current_city: &CityPolicy,
    hypothetical_city: &CityPolicy,
    scenario: WhatIfScenario,
) -> Result<WhatIfComparison, ProjectionError> {
    WhatIfComparison::calculate(
        profile,
        2026,
        national,
        current_city,
        hypothetical_city,
        &scenario,
        &HolidaysByYear::new(),
    )
}

fn salary_from(salary: Money, month: i32) -> WhatIfScenario {
    WhatIfScenario { salary: Some(salary), salary_from_month: month, ..Default::default() }
}

fn housing_rate(text: &str) -> WhatIfScenario {
    WhatIfScenario { housing_rate: Some(rate(text)), ..Default::default() }
}

/// 按档案和全国数据里的个税规则推演，只留任职月份。
fn expected_months(profile: &UserProfile, national: &NationalPolicy, city: &CityPolicy) -> Vec<MonthResult> {
    let input =
        profile.year_input(2026, national, city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    year_projection::project(&input, city, &national.tax_rules).unwrap().into_iter().flatten().collect()
}

fn total(months: &[MonthResult], value: impl Fn(&MonthResult) -> Money) -> Money {
    months.iter().map(value).sum()
}

#[test]
fn salary_scenario_changes_only_the_requested_months_without_saving() {
    let city = fixture_city();
    let national = store_national();
    let mut profile = UserProfile::new(city.id.clone(), yuan(20_000));
    profile.salary_changes = Some(vec![SalaryChange { year: 2026, month: 9, salary: yuan(25_000) }]);
    let original = profile.clone();
    let comparison = calculate(&profile, &national, &city, &city, salary_from(yuan(30_000), 7)).unwrap();
    assert_eq!(comparison.current.gross, yuan(260_000));
    assert_eq!(comparison.hypothetical.gross, yuan(300_000));
    assert!(comparison.hypothetical.net_cash > comparison.current.net_cash);
    assert_eq!(profile, original);

    let mut expected_profile = profile.clone();
    expected_profile.salary_changes = Some(vec![SalaryChange { year: 2026, month: 7, salary: yuan(30_000) }]);
    let expected = expected_months(&expected_profile, &national, &city);
    assert_eq!(comparison.hypothetical.tax, total(&expected, MonthResult::total_tax));
    assert_eq!(comparison.hypothetical.net_cash, total(&expected, |m| m.net_cash));
}

#[test]
fn unchanged_scenario_includes_recorded_payroll_and_keeps_explicit_bases() {
    let city = fixture_city();
    let national = store_national();
    let mut profile = UserProfile::new(city.id.clone(), yuan(20_000));
    profile.social_base = Some(yuan(15_000));
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 4, "奖金", yuan(36_000), BonusMethod::Separate)]);
    profile.leave_entries =
        Some(vec![LeaveEntry::new(day(2026, 1, 5), LeaveKind::Personal, LeaveDuration::FullDay, rate("0"))]);
    profile.overtime_entries = Some(vec![OvertimeEntry::new(day(2026, 1, 6), 120, OvertimeKind::Weekday)]);
    let same = calculate(&profile, &national, &city, &city, WhatIfScenario::default()).unwrap();
    assert_eq!(same.current, same.hypothetical);
    let changed = calculate(&profile, &national, &city, &city, salary_from(yuan(25_000), 7)).unwrap();
    let mut expected_profile = profile.clone();
    expected_profile.salary_changes = Some(vec![SalaryChange { year: 2026, month: 7, salary: yuan(25_000) }]);
    let expected = expected_months(&expected_profile, &national, &city);
    assert_eq!(changed.hypothetical.employee_insurance, total(&expected, |m| m.employee_insurance));
    assert_eq!(changed.hypothetical.gross, total(&expected, |m| m.gross));
    assert_eq!(changed.hypothetical.tax, total(&expected, MonthResult::total_tax));
}

#[test]
fn city_switch_uses_new_city_defaults_and_rate_is_validated_for_all_months() {
    let city = fixture_city();
    let national = store_national();
    let mut other = city.clone();
    other.id = "other".into();
    other.rent_deduction = yuan(800);
    let mut profile = UserProfile::new(city.id.clone(), yuan(20_000));
    profile.social_base = Some(yuan(10_000));
    profile.housing_base = Some(yuan(12_000));
    profile.insurance_choices.insert("medical".into(), "medical-2".into());
    profile.enabled_optional_items = BTreeSet::from(["housing-sup".to_string()]);
    profile
        .insurance_overrides
        .insert("housing".into(), ItemOverride { employee_rate: Some(rate("0.05")), ..Default::default() });
    profile.special_deductions = vec![SpecialDeductionEntry::new(SpecialDeductionKind::HousingRent)];
    let original = profile.clone();
    let changed = calculate(&profile, &national, &city, &other, housing_rate("0.08")).unwrap();
    let mut expected_profile = profile.clone();
    expected_profile.city_id = other.id.clone();
    expected_profile.social_base = None;
    expected_profile.housing_base = None;
    expected_profile.insurance_choices = BTreeMap::new();
    expected_profile.enabled_optional_items = BTreeSet::new();
    expected_profile.insurance_overrides = BTreeMap::from([(
        "housing".to_string(),
        ItemOverride { employee_rate: Some(rate("0.08")), ..Default::default() },
    )]);
    let expected = expected_months(&expected_profile, &national, &other);
    assert_eq!(changed.hypothetical.employee_insurance, total(&expected, |m| m.employee_insurance));
    assert_eq!(changed.hypothetical.housing_fund_deposit, total(&expected, |m| m.housing_fund_deposit));
    assert_eq!(changed.hypothetical.tax, total(&expected, MonthResult::total_tax));
    assert_eq!(profile, original);
    assert!(calculate(&profile, &national, &city, &other, housing_rate("0.13")).is_err());
}

#[test]
fn same_city_rate_preserves_other_overrides_and_requires_every_months_policy() {
    let city = fixture_city();
    let national = store_national();
    let mut profile = UserProfile::new(city.id.clone(), yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 3;
    profile.insurance_overrides.insert(
        "housing".into(),
        ItemOverride {
            base: Some(yuan(13_000)),
            clamp_base: false,
            employee_rate: Some(rate("0.06")),
            employer_rate: Some(rate("0.10")),
        },
    );
    let scenario = WhatIfScenario { salary: Some(yuan(30_000)), salary_from_month: 3, housing_rate: Some(rate("0.08")) };
    let comparison = calculate(&profile, &national, &city, &city, scenario).unwrap();
    let mut expected_profile = profile.clone();
    expected_profile.salary_changes = Some(vec![SalaryChange { year: 2026, month: 3, salary: yuan(30_000) }]);
    if let Some(housing) = expected_profile.insurance_overrides.get_mut("housing") {
        housing.employee_rate = Some(rate("0.08"));
    }
    let expected = expected_months(&expected_profile, &national, &city);
    assert_eq!(expected.len(), 10);
    assert_eq!(comparison.hypothetical.housing_fund_deposit, total(&expected, |m| m.housing_fund_deposit));
    assert_eq!(comparison.hypothetical.employee_insurance, total(&expected, |m| m.employee_insurance));

    let mut changed_city = city.clone();
    let index = changed_city
        .items
        .iter()
        .position(|i| i.kind == InsuranceKind::HousingFund)
        .expect("夹具城市应有住房公积金项目");
    let mut later = changed_city.items[index].versions[0].clone();
    changed_city.items[index].versions[0].effective_to = Some(day(2026, 6, 30));
    later.effective_from = day(2026, 7, 1);
    later.employee_rate_range = Some(RateRange { min: rate("0.09"), max: rate("0.12") });
    changed_city.items[index].versions.push(later);
    assert!(calculate(&profile, &national, &city, &changed_city, housing_rate("0.08")).is_err());
    changed_city.items[index].versions[1].employee_rate_range = None;
    assert!(calculate(&profile, &national, &city, &changed_city, housing_rate("0.08")).is_err());
}

#[test]
fn rejects_invalid_dates_amounts_and_mismatched_city() {
    let city = fixture_city();
    let national = store_national();
    let mut profile = UserProfile::new(city.id.clone(), yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 3;
    for (salary, month) in [(Money::ZERO, 3), (yuan(100_000_001), 3), (yuan(10_000), 2), (yuan(10_000), 13)] {
        assert!(calculate(&profile, &national, &city, &city, salary_from(salary, month)).is_err());
    }
    let mut wrong_city = city.clone();
    wrong_city.id = "wrong".into();
    assert!(calculate(&profile, &national, &wrong_city, &city, WhatIfScenario::default()).is_err());
}

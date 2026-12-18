mod common;

use common::*;
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{SalaryChange, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{MonthResult, YearInput, project as project_year};
use xintiao_core::{Money, ProjectionError};

/// 仓库 data/ 下的正式全国政策。
fn repository_national() -> NationalPolicy {
    PolicyStore::new(data_dir(), std::env::temp_dir().join(format!("xintiao-no-downloads-{}", uuid::Uuid::new_v4())))
        .national()
        .unwrap()
}

fn year_input(profile: &UserProfile, year: i32) -> Result<YearInput, ProjectionError> {
    profile.year_input(year, &repository_national(), &fixture_city(), &YearInputOptions::default(), &HolidaysByYear::new())
}

fn project(profile: &UserProfile, year: i32) -> Vec<Option<MonthResult>> {
    project_year(&year_input(profile, year).unwrap(), &fixture_city(), &test_rules()).unwrap()
}

fn gross(months: &[Option<MonthResult>], index: usize) -> Option<Money> {
    months[index].as_ref().map(|m| m.gross)
}

fn base(months: &[Option<MonthResult>], index: usize, item_id: &str) -> Option<Money> {
    months[index].as_ref()?.contributions.iter().find(|l| l.item_id == item_id).map(|l| l.base)
}

fn cumulative_income(months: &[Option<MonthResult>], index: usize) -> Option<Money> {
    months[index].as_ref().map(|m| m.tax.cumulative_income)
}

fn change(year: i32, month: i32, salary: Money) -> SalaryChange {
    SalaryChange { year, month, salary }
}

#[test]
fn salary_changes_affect_income_and_default_bases_from_effective_month() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 3;
    profile.salary_changes = Some(vec![change(2026, 9, yuan(30_000)), change(2026, 6, yuan(25_000))]);
    let months = project(&profile, 2026);
    assert!(months[1].is_none());
    assert_eq!(gross(&months, 2), Some(yuan(20_000)));
    assert_eq!(gross(&months, 4), Some(yuan(20_000)));
    assert_eq!(gross(&months, 5), Some(yuan(25_000)));
    assert_eq!(gross(&months, 8), Some(yuan(30_000)));
    assert_eq!(base(&months, 5, "pension"), Some(yuan(25_000)));
    assert_eq!(base(&months, 8, "housing"), Some(yuan(30_000)));
    assert_eq!(cumulative_income(&months, 5), Some(yuan(85_000)));
}

#[test]
fn manual_bases_do_not_change_with_salary() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.social_base = Some(yuan(18_000));
    profile.housing_base = Some(yuan(16_000));
    profile.salary_changes = Some(vec![change(2026, 6, yuan(30_000))]);
    let months = project(&profile, 2026);
    assert_eq!(gross(&months, 5), Some(yuan(30_000)));
    assert_eq!(base(&months, 5, "pension"), Some(yuan(18_000)));
    assert_eq!(base(&months, 5, "housing"), Some(yuan(16_000)));
}

#[test]
fn next_year_carries_latest_salary_and_starts_from_january() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 3;
    profile.salary_changes = Some(vec![change(2026, 9, yuan(30_000)), change(2027, 4, yuan(35_000))]);
    let months = project(&profile, 2027);
    assert_eq!(gross(&months, 0), Some(yuan(30_000)));
    assert_eq!(cumulative_income(&months, 0), Some(yuan(30_000)));
    assert_eq!(gross(&months, 2), Some(yuan(30_000)));
    assert_eq!(gross(&months, 3), Some(yuan(35_000)));
}

#[test]
fn legacy_profiles_decode_and_keep_their_existing_semantics() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_month = 3;
    let data = serde_json::to_vec(&profile).unwrap();
    let legacy: UserProfile = serde_json::from_slice(&data).unwrap();
    assert_eq!(legacy.start_year, None);
    assert_eq!(legacy.salary_changes, None);
    let months = project(&legacy, 2026);
    assert!(months[1].is_none());
    assert_eq!(gross(&months, 2), Some(yuan(20_000)));
}

#[test]
fn recorded_changes_round_trip_and_apply_at_start_month() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 3;
    profile.salary_changes = Some(vec![change(2026, 2, yuan(23_000)), change(2026, 3, yuan(25_000))]);
    let decoded: UserProfile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    assert_eq!(decoded, profile);
    let months = project(&decoded, 2026);
    assert!(months[1].is_none());
    assert_eq!(gross(&months, 2), Some(yuan(25_000)));
    assert_eq!(base(&months, 2, "housing"), Some(yuan(25_000)));
}

#[test]
fn invalid_or_duplicate_changes_are_rejected() {
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    for changes in [
        vec![change(2026, 13, yuan(30_000))],
        vec![change(2026, 6, Money::ZERO)],
        vec![change(2026, 6, yuan(30_000)), change(2026, 6, yuan(40_000))],
    ] {
        profile.salary_changes = Some(changes);
        assert!(year_input(&profile, 2026).is_err());
    }
}

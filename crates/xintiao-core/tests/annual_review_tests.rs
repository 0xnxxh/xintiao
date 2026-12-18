mod common;

use common::*;
use xintiao_core::ProjectionError;
use xintiao_core::special_deductions::{DeductionShare, SpecialDeductionEntry, SpecialDeductionKind};
use xintiao_core::user_profile::{SalaryChange, UserProfile};

fn round_trip(profile: &UserProfile) -> UserProfile {
    serde_json::from_slice(&serde_json::to_vec(profile).unwrap()).unwrap()
}

#[test]
fn legacy_profile_needs_one_explicit_review_and_preserves_settings() {
    let mut old = UserProfile::new("fixture", yuan(17_400));
    old.salary_changes = Some(vec![SalaryChange { year: 2026, month: 8, salary: yuan(20_000) }]);
    old.special_deductions =
        vec![SpecialDeductionEntry::new(SpecialDeductionKind::HousingLoanInterest { share: DeductionShare::Full })];
    let legacy = round_trip(&old);
    assert_eq!(legacy.last_annual_review_year, None);
    assert!(legacy.needs_annual_review(2026));
    let reviewed = legacy.confirm_annual_review(2026).unwrap();
    assert!(!reviewed.needs_annual_review(2026));
    assert_eq!(reviewed.salary_changes, old.salary_changes);
    assert_eq!(reviewed.special_deductions, old.special_deductions);
    assert_eq!(reviewed.monthly_salary, old.monthly_salary);
    let restored = round_trip(&reviewed);
    assert_eq!(restored.last_annual_review_year, Some(2026));
    assert!(!restored.needs_annual_review(2026));
    assert!(restored.needs_annual_review(2027));
}

#[test]
fn year_transition_does_not_automatically_review_or_roll_back() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.last_annual_review_year = Some(2026);
    assert!(!profile.needs_annual_review(2025));
    assert!(!profile.needs_annual_review(2026));
    assert!(profile.needs_annual_review(2027));
    assert_eq!(profile.last_annual_review_year, Some(2026));
    let rejected: Result<UserProfile, ProjectionError> = profile.confirm_annual_review(2025);
    assert!(rejected.is_err());
    let rejected: Result<UserProfile, ProjectionError> = profile.confirm_annual_review(0);
    assert!(rejected.is_err());
    let reviewed = profile.confirm_annual_review(2027).unwrap();
    assert_eq!(reviewed.last_annual_review_year, Some(2027));
    assert!(!reviewed.needs_annual_review(2027));
    assert!(reviewed.needs_annual_review(2028));
}

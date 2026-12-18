use std::collections::HashSet;

use xintiao_core::Money;
use xintiao_core::user_profile::{SalaryChange, UserProfile};

pub fn update(
    profile: &UserProfile,
    expected: Option<Vec<SalaryChange>>,
    mut changes: Vec<SalaryChange>,
) -> Result<UserProfile, String> {
    if profile.salary_changes != expected {
        return Err("调薪记录已变化，请重新打开。".into());
    }
    let mut months = HashSet::new();
    for change in &changes {
        if !(1..=9999).contains(&change.year) || !(1..=12).contains(&change.month) || change.salary <= Money::ZERO {
            return Err("调薪日期或金额不正确。".into());
        }
        if !months.insert((change.year, change.month)) {
            return Err("同一个月不能有多条调薪。".into());
        }
    }
    changes.sort_by_key(|change| (change.year, change.month));
    let mut updated = profile.clone();
    updated.salary_changes = (!changes.is_empty()).then_some(changes);
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use xintiao_core::user_profile::{SalaryChange, UserProfile};
    use xintiao_core::{CivilDate, Money};

    use super::*;

    #[test]
    fn salary_changes_apply_by_month_and_reject_stale_or_duplicate_updates() {
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let june = SalaryChange { year: 2026, month: 6, salary: Money::from_yuan(25_000) };
        let september = SalaryChange { year: 2026, month: 9, salary: Money::from_yuan(30_000) };
        let updated = update(&profile, None, vec![september, june]).unwrap();
        assert_eq!(updated.salary_on(CivilDate::new(2026, 5, 1)), profile.monthly_salary);
        assert_eq!(updated.salary_on(CivilDate::new(2026, 6, 1)), june.salary);
        assert_eq!(updated.salary_on(CivilDate::new(2026, 9, 1)), september.salary);
        assert!(update(&updated, None, vec![]).is_err());
        assert!(update(&profile, None, vec![june, june]).is_err());
        assert!(update(&profile, None, vec![SalaryChange { salary: Money::ZERO, ..june }]).is_err());
        let expected = updated.salary_changes.clone();
        let removed = update(&updated, expected, vec![september]).unwrap();
        assert_eq!(removed.salary_on(CivilDate::new(2026, 6, 1)), profile.monthly_salary);
        assert_eq!(removed.salary_on(CivilDate::new(2026, 9, 1)), september.salary);
        assert_eq!(profile.salary_changes, None);
    }
}

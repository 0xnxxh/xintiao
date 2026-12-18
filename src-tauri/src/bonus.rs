use std::collections::BTreeSet;

use xintiao_core::bonus::BonusEntry;
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::user_profile::UserProfile;

pub fn update(
    profile: &UserProfile,
    national: &NationalPolicy,
    expected: Option<Vec<BonusEntry>>,
    mut changes: Vec<BonusEntry>,
) -> Result<UserProfile, String> {
    if profile.bonus_entries != expected {
        return Err("奖金记录已变化，请重新打开。".into());
    }
    for entry in &mut changes {
        entry.name = entry.name.trim().to_string();
    }
    let years: BTreeSet<_> = changes.iter().map(|entry| entry.year).collect();
    let mut updated = profile.clone();
    updated.bonus_entries = (!changes.is_empty()).then_some(changes);
    for year in years {
        updated.bonus_results(year, national).map_err(|error| error.to_string())?;
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use xintiao_core::bonus::{BonusEntry, BonusMethod};
    use xintiao_core::policy_store::PolicyStore;
    use xintiao_core::user_profile::UserProfile;
    use xintiao_core::Money;

    use super::*;

    #[test]
    fn bonus_changes_validate_policy_and_preserve_unrelated_records() {
        let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data");
        let national = PolicyStore::new(data, std::env::temp_dir().join(format!("xintiao-bonus-test-{}", std::process::id())))
            .national().unwrap();
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let bonus = BonusEntry::new(2026, 6, "奖金", Money::from_yuan(36_000), BonusMethod::Separate);
        let updated = update(&profile, &national, None, vec![bonus.clone()]).unwrap();
        assert_eq!(updated.bonus_results(2026, &national).unwrap()[0].separate_tax, Money::from_yuan(1080));
        assert_eq!(updated.monthly_salary, profile.monthly_salary);
        assert!(update(&updated, &national, None, vec![]).is_err());
        let another = BonusEntry::new(2026, 7, "奖金", Money::from_yuan(10_000), BonusMethod::Separate);
        assert!(update(&profile, &national, None, vec![bonus.clone(), another]).is_err());
        let future = BonusEntry::new(2028, 1, "奖金", Money::from_yuan(10_000), BonusMethod::Separate);
        assert!(update(&profile, &national, None, vec![future]).is_err());
        assert_eq!(profile.bonus_entries, None);
    }
}

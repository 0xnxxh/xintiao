use xintiao_core::city_policy::CityPolicy;
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::special_deductions::{SpecialDeductionEntry, SpecialDeductionKind};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::Money;

pub fn update(
    profile: &UserProfile,
    national: &NationalPolicy,
    city: &CityPolicy,
    expected: &[SpecialDeductionEntry],
    entries: Vec<SpecialDeductionEntry>,
) -> Result<UserProfile, String> {
    if profile.special_deductions != expected {
        return Err("专项附加扣除已变化，请重新打开。".into());
    }
    for entry in &entries {
        match entry.kind {
            SpecialDeductionKind::ChildEducation { children, .. }
            | SpecialDeductionKind::InfantCare { children, .. } if !(1..=6).contains(&children) => {
                return Err("子女人数须为 1 至 6。".into());
            }
            SpecialDeductionKind::ElderlySupportShared { amount } if amount < Money::ZERO => {
                return Err("赡养老人分摊额不能为负数。".into());
            }
            _ => {}
        }
    }
    for (index, entry) in entries.iter().enumerate() {
        let housing_kind = match entry.kind {
            SpecialDeductionKind::HousingRent => Some("住房租金"),
            SpecialDeductionKind::HousingLoanInterest { .. } => Some("住房贷款利息"),
            _ => None,
        };
        if let Some(name) = housing_kind {
            for other in entries.iter().skip(index + 1) {
                let same_kind = matches!((entry.kind, other.kind),
                    (SpecialDeductionKind::HousingRent, SpecialDeductionKind::HousingRent)
                    | (SpecialDeductionKind::HousingLoanInterest { .. }, SpecialDeductionKind::HousingLoanInterest { .. }));
                if same_kind && entry.from_month <= other.to_month && other.from_month <= entry.to_month {
                    return Err(format!("{name}的扣除月份不能重复。"));
                }
            }
        }
    }
    national.special_deductions.monthly_deductions(&entries, city.rent_deduction)
        .map_err(|error| error.to_string())?;
    for month in 1..=12 {
        let active = entries.iter().filter(|entry| entry.from_month <= month && month <= entry.to_month);
        let mut only_child = 0;
        let mut shared_count = 0;
        let mut shared_total = 0_i128;
        for entry in active {
            match entry.kind {
                SpecialDeductionKind::ElderlySupportOnlyChild => only_child += 1,
                SpecialDeductionKind::ElderlySupportShared { amount } => {
                    shared_count += 1;
                    shared_total += i128::from(amount.fen);
                }
                _ => {}
            }
        }
        if only_child > 1 || (only_child > 0 && shared_count > 0) {
            return Err(format!("{month} 月的赡养老人扣除不能重复或同时选择独生子女与分摊。"));
        }
        if shared_total > i128::from(national.special_deductions.elderly_support_shared_cap.fen) {
            return Err(format!("{month} 月的赡养老人分摊总额超过政策上限。"));
        }
    }
    let mut updated = profile.clone();
    updated.special_deductions = entries;
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xintiao_core::policy_store::PolicyStore;
    use xintiao_core::special_deductions::{DeductionShare, SpecialDeductionKind as Kind};

    #[test]
    fn deductions_update_recalculates_and_rejects_conflicts_without_overwriting_other_data() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let store = PolicyStore::new(data, std::env::temp_dir().join("xintiao-no-policy-updates"));
        let national = store.national().unwrap();
        let city = store.city("beijing").unwrap();
        let profile = UserProfile::new("beijing", Money::from_yuan(20_000));
        let rent = SpecialDeductionEntry::months(Kind::HousingRent, 1, 6);
        let loan = SpecialDeductionEntry::months(Kind::HousingLoanInterest { share: DeductionShare::Full }, 7, 12);
        let updated = update(&profile, &national, &city, &[], vec![rent, loan]).unwrap();
        let amounts = national.special_deductions.monthly_deductions(&updated.special_deductions, city.rent_deduction).unwrap();
        assert_eq!(amounts[0].amount, city.rent_deduction);
        assert_eq!(updated.monthly_salary, profile.monthly_salary);
        assert!(update(&updated, &national, &city, &[], vec![]).is_err());
        let conflicting = SpecialDeductionEntry::months(Kind::HousingRent, 1, 7);
        assert!(update(&profile, &national, &city, &[], vec![conflicting, loan]).is_err());
        let duplicate_rent = SpecialDeductionEntry::months(Kind::HousingRent, 6, 12);
        assert!(update(&profile, &national, &city, &[], vec![rent, duplicate_rent]).is_err());
        let invalid = SpecialDeductionEntry::new(Kind::ChildEducation { children: -1, share: DeductionShare::Full });
        assert!(update(&profile, &national, &city, &[], vec![invalid]).is_err());
        let only = SpecialDeductionEntry::new(Kind::ElderlySupportOnlyChild);
        let shared = SpecialDeductionEntry::new(Kind::ElderlySupportShared { amount: Money::from_yuan(1000) });
        assert!(update(&profile, &national, &city, &[], vec![only, shared]).is_err());
        assert!(update(&profile, &national, &city, &[], vec![shared, shared]).is_err());
        assert!(profile.special_deductions.is_empty());
    }
}

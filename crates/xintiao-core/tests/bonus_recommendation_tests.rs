mod common;

use std::collections::HashSet;

use common::*;
use uuid::Uuid;
use xintiao_core::bonus::{BonusEntry, BonusMethod, BonusRecommendation};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{self, MonthResult, YearInput};
use xintiao_core::Money;

/// 仓库 data/ 下的正式全国数据（没有下载过的更新）。
fn store_national() -> NationalPolicy {
    let downloads = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloads).national().expect("正式全国数据应能读取")
}

fn year_input(profile: &UserProfile, national: &NationalPolicy) -> YearInput {
    profile
        .year_input(2026, national, &fixture_city(), &YearInputOptions::default(), &HolidaysByYear::new())
        .unwrap()
}

fn employed(input: &YearInput) -> Vec<MonthResult> {
    year_projection::project(input, &fixture_city(), &test_rules()).unwrap().into_iter().flatten().collect()
}

fn total_tax(months: &[MonthResult]) -> Money {
    months.iter().map(MonthResult::total_tax).sum()
}

fn net_cash(months: &[MonthResult]) -> Money {
    months.iter().map(|m| m.net_cash).sum()
}

#[test]
fn compares_each_eligible_bonus_and_all_integrated_using_full_year_payroll() {
    let city = fixture_city();
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    let large = BonusEntry::new(2026, 7, "年终奖", yuan(36_000), BonusMethod::Integrated);
    let small = BonusEntry::new(2026, 3, "绩效奖", yuan(10_000), BonusMethod::Separate);
    profile.bonus_entries = Some(vec![large.clone(), small.clone()]);
    let input = year_input(&profile, &national);
    let result =
        BonusRecommendation::calculate(&input, &city, &test_rules(), policy, &HashSet::from([large.id, small.id]))
            .unwrap();
    assert_eq!(result.options.len(), 3);
    assert_eq!(result.best.separate_bonus_id, Some(large.id));
    let current = employed(&input);
    assert_eq!(result.current.annual_withholding, total_tax(&current));
    assert!(result.best.scenario.annual_net_cash > result.current.annual_net_cash);
    assert!(result.best.scenario.annual_net_cash > result.options[0].scenario.annual_net_cash);
    assert_eq!(profile.bonus_entries, Some(vec![large.clone(), small.clone()]));
    for option in &result.options {
        let mut scenario_profile = profile.clone();
        scenario_profile.bonus_entries = Some(
            [&large, &small]
                .into_iter()
                .map(|entry| {
                    let mut entry = entry.clone();
                    entry.method = if Some(entry.id) == option.separate_bonus_id {
                        BonusMethod::Separate
                    } else {
                        BonusMethod::Integrated
                    };
                    entry
                })
                .collect(),
        );
        let scenario_input = year_input(&scenario_profile, &national);
        let months = employed(&scenario_input);
        assert_eq!(option.scenario.annual_withholding, total_tax(&months));
        assert_eq!(option.scenario.annual_net_cash, net_cash(&months));
    }

    let restricted =
        BonusRecommendation::calculate(&input, &city, &test_rules(), policy, &HashSet::from([small.id])).unwrap();
    assert_eq!(restricted.options.len(), 2);
    assert!(restricted.options.iter().all(|o| o.separate_bonus_id != Some(large.id)));
    let entries = profile.bonus_entries.as_mut().unwrap();
    entries[0].method = BonusMethod::Separate;
    entries[1].method = BonusMethod::Integrated;
    let changed_input = year_input(&profile, &national);
    let excluded_current =
        BonusRecommendation::calculate(&changed_input, &city, &test_rules(), policy, &HashSet::from([small.id]))
            .unwrap();
    assert!(excluded_current.best.scenario.annual_net_cash < excluded_current.current.annual_net_cash);
}

#[test]
fn ties_prefer_all_integrated_without_claiming_extra_savings() {
    let city = fixture_city();
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    let mut profile = UserProfile::new("fixture", yuan(1_000));
    let bonus = BonusEntry::new(2026, 12, "奖金", fen(1), BonusMethod::Integrated);
    profile.bonus_entries = Some(vec![bonus.clone()]);
    let input = year_input(&profile, &national);
    let result =
        BonusRecommendation::calculate(&input, &city, &test_rules(), policy, &HashSet::from([bonus.id])).unwrap();
    assert_eq!(result.best.separate_bonus_id, None);
    assert_eq!(result.options[0].scenario.annual_net_cash, result.options[1].scenario.annual_net_cash);
    assert_eq!(result.best.scenario.annual_net_cash, result.current.annual_net_cash);
}

#[test]
fn recommends_all_integrated_when_separate_would_cost_more() {
    let city = fixture_city();
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    let mut profile = UserProfile::new("fixture", yuan(1_000));
    let bonus = BonusEntry::new(2026, 1, "奖金", yuan(10_000), BonusMethod::Integrated);
    profile.bonus_entries = Some(vec![bonus.clone()]);
    let input = year_input(&profile, &national);
    let result =
        BonusRecommendation::calculate(&input, &city, &test_rules(), policy, &HashSet::from([bonus.id])).unwrap();
    assert_eq!(result.best.separate_bonus_id, None);
    assert_eq!(result.best.scenario.annual_withholding, fen(15_291));
    assert_eq!(result.options[1].scenario.annual_withholding, yuan(300));
}

#[test]
fn rejects_unconfirmed_candidates_and_unavailable_policy_dates() {
    let city = fixture_city();
    let national = store_national();
    let policy = national.bonus_policy.as_ref().expect("应有奖金政策");
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    let bonus = BonusEntry::new(2026, 1, "奖金", yuan(10_000), BonusMethod::Integrated);
    profile.bonus_entries = Some(vec![bonus.clone()]);
    let input = year_input(&profile, &national);
    for candidates in [HashSet::new(), HashSet::from([Uuid::new_v4()])] {
        assert!(BonusRecommendation::calculate(&input, &city, &test_rules(), policy, &candidates).is_err());
    }
    let mut expired_policy = policy.clone();
    expired_policy.effective_to = day(2025, 12, 31);
    assert!(
        BonusRecommendation::calculate(&input, &city, &test_rules(), &expired_policy, &HashSet::from([bonus.id]))
            .is_err()
    );
}

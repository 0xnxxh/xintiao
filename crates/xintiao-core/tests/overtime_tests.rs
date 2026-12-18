mod common;

use common::*;
use uuid::Uuid;
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind, OvertimeRules, OvertimeUnit};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{SalaryChange, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{MonthResult, YearInput, project};
use xintiao_core::{CivilDate, Money, Result};

/// 仓库正式数据里的全国政策（没有下载目录）。
fn national() -> NationalPolicy {
    let downloaded = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloaded).national().expect("全国政策应能加载")
}

fn year_input_with(profile: &UserProfile, year: i32, options: &YearInputOptions) -> Result<YearInput> {
    profile.year_input(year, &national(), &fixture_city(), options, &HolidaysByYear::new())
}

fn year_input(profile: &UserProfile, year: i32) -> Result<YearInput> {
    year_input_with(profile, year, &YearInputOptions::default())
}

fn months(input: &YearInput) -> Vec<Option<MonthResult>> {
    project(input, &fixture_city(), &test_rules()).unwrap()
}

fn gross(months: &[Option<MonthResult>], index: usize) -> Option<Money> {
    months[index].as_ref().map(|m| m.gross)
}

fn profile() -> UserProfile {
    UserProfile::new("fixture", yuan(17_400))
}

fn entry(date: CivilDate, minutes: i32, kind: OvertimeKind) -> OvertimeEntry {
    OvertimeEntry::new(date, minutes, kind)
}

fn standard_fee(entry: &OvertimeEntry, salary: Money) -> Result<Money> {
    entry.fee(salary, &OvertimeRules::standard())
}

fn round_trip(profile: &UserProfile) -> UserProfile {
    serde_json::from_slice(&serde_json::to_vec(profile).unwrap()).unwrap()
}

fn paid_minutes(profile: &UserProfile) -> Vec<i32> {
    profile.overtime_results().unwrap().iter().map(|r| r.paid_minutes).collect()
}

#[test]
fn standard_overtime_rules_use_whole_hours() {
    let rules = OvertimeRules::standard();
    assert_eq!(rules.unit, OvertimeUnit::Hour);
    assert_eq!(rules.weekday_threshold_minutes, 60);
}

#[test]
fn subhour_rules_and_manual_entries_are_rejected_but_clock_time_remains_exact() {
    let mut rules = OvertimeRules::standard();
    rules.unit = OvertimeUnit::HalfHour;
    assert!(rules.validate().is_err());
    rules = OvertimeRules::standard();
    rules.weekday_threshold_minutes = 30;
    assert!(rules.validate().is_err());
    rules = OvertimeRules::standard();
    rules.monthly_cap_minutes = Some(90);
    assert!(rules.validate().is_err());
    let manual = entry(day(2026, 11, 18), 90, OvertimeKind::Weekday);
    assert!(manual.fee(yuan(17_400), &OvertimeRules::standard()).is_err());
    let clock = OvertimeEntry { clock_derived: Some(true), ..manual };
    assert_eq!(clock.fee(yuan(17_400), &OvertimeRules::standard()).unwrap(), yuan(150));
}

fn fees(profile: &UserProfile) -> Vec<Money> {
    profile.overtime_results().unwrap().iter().map(|r| r.fee).collect()
}

#[test]
fn entries_use_correct_rates_and_clock_time_is_rounded_to_hours() {
    let salary = yuan(17_400);
    let day = day(2026, 11, 18);
    let weekday = OvertimeEntry { clock_derived: Some(true), ..entry(day, 137, OvertimeKind::Weekday) };
    let rest = entry(day, 120, OvertimeKind::RestDay);
    let statutory = entry(day, 120, OvertimeKind::StatutoryHoliday);
    let compensated = OvertimeEntry { is_compensated: true, ..entry(day, 120, OvertimeKind::RestDay) };
    assert_eq!(standard_fee(&weekday, salary), Ok(yuan(300)));
    assert_eq!(standard_fee(&rest, salary), Ok(yuan(400)));
    assert_eq!(standard_fee(&statutory, salary), Ok(yuan(600)));
    assert_eq!(standard_fee(&compensated, salary), Ok(Money::ZERO));
    assert_eq!(standard_fee(&OvertimeEntry { clock_derived: Some(true), ..entry(day, 29, OvertimeKind::Weekday) }, salary), Ok(Money::ZERO));
    let custom = OvertimeEntry {
        base_override: Some(yuan(34_800)),
        multiplier: Some(rate("2.5")),
        ..entry(day, 60, OvertimeKind::Weekday)
    };
    assert_eq!(standard_fee(&custom, salary), Ok(yuan(500)));
}

#[test]
fn overtime_changes_pay_and_tax_but_not_contribution_base() {
    let mut profile = profile();
    profile.overtime_entries = Some(vec![
        entry(day(2026, 1, 5), 120, OvertimeKind::Weekday),
        OvertimeEntry { paid_next_month: true, ..entry(day(2026, 1, 10), 120, OvertimeKind::RestDay) },
    ]);
    let months = months(&year_input(&profile, 2026).unwrap());
    let baseline = self::months(
        &year_input_with(&profile, 2026, &YearInputOptions { include_overtime: false, ..Default::default() }).unwrap(),
    );
    assert_eq!(gross(&months, 0), Some(yuan(17_700)));
    assert_eq!(gross(&months, 1), Some(yuan(17_800)));
    assert_eq!(gross(&months, 2), Some(yuan(17_400)));
    assert_eq!(
        months[0].as_ref().and_then(|m| m.contributions.iter().find(|c| c.item_id == "pension")).map(|c| c.base),
        Some(yuan(17_400))
    );
    let (feb, original) = (months[1].as_ref().unwrap(), baseline[1].as_ref().unwrap());
    assert_eq!(feb.tax.cumulative_income, original.tax.cumulative_income + yuan(700));
    assert!(feb.net_cash > original.net_cash);
}

#[test]
fn next_year_payment_uses_salary_on_work_date_and_round_trips() {
    let mut profile = profile();
    profile.salary_changes = Some(vec![SalaryChange { year: 2027, month: 1, salary: yuan(34_800) }]);
    profile.overtime_entries =
        Some(vec![OvertimeEntry { paid_next_month: true, ..entry(day(2026, 12, 31), 120, OvertimeKind::Weekday) }]);
    let decoded = round_trip(&profile);
    assert_eq!(decoded, profile);
    let months = months(&year_input(&decoded, 2027).unwrap());
    assert_eq!(gross(&months, 0), Some(yuan(35_100)));
}

#[test]
fn invalid_overtime_entries_are_rejected() {
    let salary = yuan(17_400);
    let day = day(2026, 11, 18);
    for entry in [
        entry(day, 0, OvertimeKind::Weekday),
        entry(day, 1_441, OvertimeKind::Weekday),
        OvertimeEntry { is_compensated: true, ..entry(day, 60, OvertimeKind::StatutoryHoliday) },
        OvertimeEntry { base_override: Some(Money::ZERO), ..entry(day, 60, OvertimeKind::Weekday) },
        OvertimeEntry { multiplier: Some(rate("0")), ..entry(day, 60, OvertimeKind::Weekday) },
        OvertimeEntry {
            multiplier: Some(rate("999999999999999999999999")),
            ..entry(day, 1440, OvertimeKind::Weekday)
        },
    ] {
        assert!(standard_fee(&entry, salary).is_err(), "应拒绝：{entry:?}");
    }
}

#[test]
fn duplicate_days_and_pre_employment_entries_are_rejected() {
    let mut profile = profile();
    let day = day(2026, 3, 10);
    profile.overtime_entries =
        Some(vec![entry(day, 60, OvertimeKind::Weekday), entry(day, 60, OvertimeKind::Weekday)]);
    assert!(year_input(&profile, 2026).is_err());
    profile.overtime_entries = Some(vec![entry(day, 60, OvertimeKind::Weekday)]);
    profile.start_year = Some(2026);
    profile.start_month = 4;
    assert!(year_input(&profile, 2026).is_err());
}

#[test]
fn legacy_start_month_cannot_silently_drop_overtime_payments() {
    let mut profile = profile();
    profile.start_month = 3;
    profile.overtime_entries = Some(vec![entry(day(2026, 2, 20), 60, OvertimeKind::Weekday)]);
    assert!(year_input(&profile, 2026).is_err());
    profile.overtime_entries =
        Some(vec![OvertimeEntry { paid_next_month: true, ..entry(day(2026, 12, 31), 60, OvertimeKind::Weekday) }]);
    assert!(year_input(&profile, 2026).is_err());
    profile.start_year = Some(2026);
    let months = months(&year_input(&profile, 2027).unwrap());
    assert_eq!(gross(&months, 0), Some(yuan(17_550)));
}

#[test]
fn whole_hour_threshold_applies_to_exact_clock_time() {
    let mut profile = profile();
    let mut rules = OvertimeRules::standard();
    rules.weekday_threshold_minutes = 120;
    profile.overtime_rules = Some(rules.clone());
    let short_weekday = OvertimeEntry { clock_derived: Some(true), ..entry(day(2026, 11, 2), 90, OvertimeKind::Weekday) };
    let qualifying_weekday = OvertimeEntry { clock_derived: Some(true), ..entry(day(2026, 11, 3), 150, OvertimeKind::Weekday) };
    let short_rest_day = OvertimeEntry { clock_derived: Some(true), ..entry(day(2026, 11, 7), 20, OvertimeKind::RestDay) };
    profile.overtime_entries = Some(vec![short_weekday, qualifying_weekday, short_rest_day]);
    assert_eq!(paid_minutes(&profile), [0, 120, 0]);
    assert_eq!(fees(&profile), [Money::ZERO, yuan(300), Money::ZERO]);
}

#[test]
fn daily_and_monthly_caps_apply_in_work_date_order() {
    let mut profile = profile();
    let mut rules = OvertimeRules::standard();
    rules.daily_cap_minutes = Some(60);
    rules.monthly_cap_minutes = Some(120);
    profile.overtime_rules = Some(rules);
    let later = OvertimeEntry { paid_next_month: true, ..entry(day(2026, 1, 7), 120, OvertimeKind::RestDay) };
    let compensated = OvertimeEntry { is_compensated: true, ..entry(day(2026, 1, 6), 120, OvertimeKind::RestDay) };
    let earlier = entry(day(2026, 1, 5), 120, OvertimeKind::Weekday);
    let next_month = entry(day(2026, 2, 1), 120, OvertimeKind::RestDay);
    profile.overtime_entries = Some(vec![later.clone(), next_month.clone(), compensated.clone(), earlier.clone()]);
    let results = profile.overtime_results().unwrap();
    assert_eq!(
        results.iter().map(|r| r.entry.date).collect::<Vec<_>>(),
        [earlier.date, compensated.date, later.date, next_month.date]
    );
    assert_eq!(paid_minutes(&profile), [60, 0, 60, 60]);
    assert_eq!(fees(&profile), [yuan(150), Money::ZERO, yuan(200), yuan(200)]);

    let months = months(&year_input(&profile, 2026).unwrap());
    assert_eq!(gross(&months, 0), Some(yuan(17_550)));
    assert_eq!(gross(&months, 1), Some(yuan(17_800)));
}

#[test]
fn global_rates_and_base_respect_per_entry_overrides_and_persist() {
    let mut profile = profile();
    let mut rules = OvertimeRules::standard();
    rules.fixed_base = Some(yuan(34_800));
    rules.weekday_multiplier = rate("2");
    profile.overtime_rules = Some(rules);
    let inherited = entry(day(2026, 11, 2), 60, OvertimeKind::Weekday);
    let customized = OvertimeEntry {
        base_override: Some(yuan(17_400)),
        multiplier: Some(rate("3")),
        ..entry(day(2026, 11, 3), 60, OvertimeKind::Weekday)
    };
    profile.overtime_entries = Some(vec![inherited.clone(), customized]);
    let decoded = round_trip(&profile);
    assert_eq!(decoded, profile);
    assert_eq!(fees(&decoded), [yuan(400), yuan(300)]);
    let old = self::profile();
    let restored_old = round_trip(&old);
    assert_eq!(restored_old.overtime_rules, None);
    assert_eq!(standard_fee(&inherited, restored_old.monthly_salary), Ok(yuan(150)));
}

#[test]
fn invalid_overtime_rules_are_rejected() {
    let mut profile = profile();
    let entry = entry(day(2026, 11, 2), 60, OvertimeKind::Weekday);
    profile.overtime_entries = Some(vec![entry]);
    let mut invalid_rules = Vec::new();
    let mut negative_threshold = OvertimeRules::standard();
    negative_threshold.weekday_threshold_minutes = -1;
    invalid_rules.push(negative_threshold);
    let mut zero_daily_cap = OvertimeRules::standard();
    zero_daily_cap.daily_cap_minutes = Some(0);
    invalid_rules.push(zero_daily_cap);
    let mut zero_rate = OvertimeRules::standard();
    zero_rate.weekday_multiplier = rate("0");
    invalid_rules.push(zero_rate);
    for rules in invalid_rules {
        profile.overtime_rules = Some(rules);
        assert!(profile.overtime_results().is_err());
    }
}

#[test]
fn cap_remainders_are_rounded_down_and_reallocated_after_deletion() {
    let mut profile = profile();
    let mut rules = OvertimeRules::standard();
    rules.daily_cap_minutes = Some(60);
    rules.monthly_cap_minutes = Some(120);
    profile.overtime_rules = Some(rules);
    let first = entry(day(2026, 11, 2), 120, OvertimeKind::Weekday);
    let second = entry(day(2026, 11, 3), 120, OvertimeKind::Weekday);
    let third = entry(day(2026, 11, 4), 120, OvertimeKind::Weekday);
    profile.overtime_entries = Some(vec![third.clone(), first, second.clone()]);
    assert_eq!(paid_minutes(&profile), [60, 60, 0]);
    profile.overtime_entries = Some(vec![third, second]);
    assert_eq!(paid_minutes(&profile), [60, 60]);
}

#[test]
fn standalone_calculation_applies_monthly_cap() {
    let mut rules = OvertimeRules::standard();
    rules.monthly_cap_minutes = Some(60);
    let entry = entry(day(2026, 11, 2), 120, OvertimeKind::Weekday);
    assert_eq!(entry.fee(yuan(17_400), &rules), Ok(yuan(150)));
}

#[test]
fn compensated_cross_year_entry_does_not_require_payment_year_confirmation() {
    let mut profile = profile();
    profile.start_month = 3;
    profile.overtime_entries = Some(vec![OvertimeEntry {
        is_compensated: true,
        paid_next_month: true,
        ..entry(day(2026, 12, 31), 60, OvertimeKind::RestDay)
    }]);
    assert_eq!(profile.overtime_results().unwrap().first().map(|r| r.fee), Some(Money::ZERO));
}

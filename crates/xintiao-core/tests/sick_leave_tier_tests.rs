mod common;

use common::*;
use xintiao_core::leave::{LeaveBatch, LeaveBatchRequest, LeaveDuration, LeaveKind, LeaveRules, SickLeaveTier};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::{CivilDate, Rate};

fn tier(start_day: i32, payment: &str) -> SickLeaveTier {
    SickLeaveTier { start_day, payment_rate: rate(payment) }
}

#[test]
fn tiers_use_inclusive_calendar_days_across_years() {
    let mut rules = LeaveRules::standard();
    rules.sick_payment_rate = rate("0.8");
    rules.sick_tiers = Some(vec![tier(3, "0.6"), tier(5, "0.4")]);
    let start = day(2026, 12, 30);
    assert_eq!(rules.sick_payment_rate_on(start, start), Ok(rate("0.8")));
    assert_eq!(rules.sick_payment_rate_on(day(2026, 12, 31), start), Ok(rate("0.8")));
    assert_eq!(rules.sick_payment_rate_on(day(2027, 1, 1), start), Ok(rate("0.6")));
    assert_eq!(rules.sick_payment_rate_on(day(2027, 1, 3), start), Ok(rate("0.4")));
    assert!(rules.sick_payment_rate_on(day(2026, 12, 29), start).is_err());
    assert!(rules.sick_payment_rate_on(start, day(2026, 2, 30)).is_err());
}

#[test]
fn validates_tier_order_and_rates() {
    let mut rules = LeaveRules::standard();
    for tiers in [
        vec![tier(1, "1")],
        vec![tier(2, "2")],
        vec![tier(3, "1"), tier(3, "0")],
        vec![tier(4, "1"), tier(2, "0")],
    ] {
        rules.sick_tiers = Some(tiers);
        assert!(rules.validate().is_err());
    }
}

#[test]
fn batch_skips_rest_days_but_counts_them_and_snapshots_rates() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.follows_holidays = false;
    let mut rules = LeaveRules::standard();
    rules.sick_payment_rate = rate("0.8");
    rules.sick_tiers = Some(vec![tier(3, "0.6")]);
    profile.leave_rules = Some(rules.clone());
    let friday = day(2026, 11, 20);
    let monday = day(2026, 11, 23);
    let no_holidays = HolidaysByYear::new();
    let prepare = |kind: LeaveKind, payment_rate: Rate, sick_leave_start: Option<CivilDate>| {
        LeaveBatch::prepare(
            &profile,
            &LeaveBatchRequest {
                start: friday,
                end: monday,
                kind,
                duration: LeaveDuration::FullDay,
                payment_rate,
                include_rest_days: false,
                custom_type: None,
                sick_leave_start,
                minimum_sick_pay_city: None,
            },
            &no_holidays,
        )
    };
    let batch = prepare(LeaveKind::Sick, rate("1"), Some(friday)).unwrap();
    assert_eq!(batch.entries.iter().map(|e| e.date).collect::<Vec<_>>(), [friday, monday]);
    assert_eq!(batch.entries.iter().map(|e| e.payment_rate).collect::<Vec<_>>(), [rate("0.8"), rate("0.6")]);
    let manual = prepare(LeaveKind::Sick, rate("0.25"), None).unwrap();
    assert_eq!(manual.entries.iter().map(|e| e.payment_rate).collect::<Vec<_>>(), [rate("0.25"), rate("0.25")]);
    assert!(prepare(LeaveKind::Sick, rate("1"), Some(monday)).is_err());
    assert!(prepare(LeaveKind::Sick, rate("1"), Some(day(2026, 2, 30))).is_err());
    assert!(prepare(LeaveKind::Paid, rate("1"), Some(friday)).is_err());
    profile.leave_entries = Some(batch.entries);
    rules.sick_tiers = Some(vec![]);
    rules.sick_payment_rate = rate("1");
    profile.leave_rules = Some(rules);
    let restored: UserProfile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    assert_eq!(
        restored.leave_results(&no_holidays).unwrap().iter().map(|r| r.deduction).collect::<Vec<_>>(),
        [yuan(160), yuan(320)]
    );
}

#[test]
fn legacy_rules_decode_and_new_rules_round_trip() {
    let legacy = r#"{"dayDivisor":"standard","personalPaymentRate":"0","unpaidPaymentRate":"0","sickPaymentRate":"0.6","paidPaymentRate":"1"}"#;
    let mut rules: LeaveRules = serde_json::from_str(legacy).unwrap();
    assert_eq!(rules.sick_payment_rate_on(day(2026, 1, 5), day(2026, 1, 1)), Ok(rate("0.6")));
    rules.sick_tiers = Some(vec![tier(31, "0.4")]);
    let decoded: LeaveRules = serde_json::from_slice(&serde_json::to_vec(&rules).unwrap()).unwrap();
    assert_eq!(decoded, rules);
}

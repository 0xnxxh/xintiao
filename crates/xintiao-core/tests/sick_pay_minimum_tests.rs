mod common;

use common::*;
use uuid::Uuid;
use xintiao_core::city_policy::CityPolicy;
use xintiao_core::leave::{LeaveBatch, LeaveBatchRequest, LeaveDuration, LeaveEntry, LeaveKind, SickPayMinimum};
use xintiao_core::payslip_text::payslip_text;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::project;
use xintiao_core::{CivilDate, Money, Rate};

fn sick(date: CivilDate, duration: LeaveDuration, payment: &str, floor: Money) -> LeaveEntry {
    LeaveEntry {
        minimum_sick_monthly_pay: Some(floor),
        ..LeaveEntry::new(date, LeaveKind::Sick, duration, rate(payment))
    }
}

fn deductions(profile: &UserProfile) -> Vec<Money> {
    profile.leave_results(&HolidaysByYear::new()).unwrap().iter().map(|r| r.deduction).collect()
}

fn floor_request(
    start: CivilDate,
    end: CivilDate,
    kind: LeaveKind,
    payment_rate: Rate,
    city: &CityPolicy,
) -> LeaveBatchRequest<'_> {
    LeaveBatchRequest {
        start,
        end,
        kind,
        duration: LeaveDuration::FullDay,
        payment_rate,
        include_rest_days: true,
        custom_type: None,
        sick_leave_start: None,
        minimum_sick_pay_city: Some(city),
    }
}

#[test]
fn guidance_uses_dated_city_data_and_distinguishes_missing_and_boundary() {
    let city = fixture_city();
    let date = day(2026, 2, 2);
    let assessment = SickPayMinimum::assess(&city, date, yuan(4000), rate("0.4")).unwrap();
    let guide = assessment.unwrap();
    assert_eq!(guide.minimum_wage.amount, yuan(2500));
    assert_eq!(guide.monthly_floor, yuan(2000));
    assert!(guide.below_floor);
    assert_eq!(guide.source.title, "测试文件");
    let boundary = SickPayMinimum::assess(&city, date, yuan(4000), rate("0.5")).unwrap();
    assert!(!boundary.unwrap().below_floor);
    let rounded = SickPayMinimum::assess(&city, date, yuan(4000), rate("0.499999")).unwrap();
    assert!(!rounded.unwrap().below_floor);
    assert_eq!(SickPayMinimum::assess(&city, day(2025, 6, 30), yuan(4000), rate("0")), Ok(None));
    assert!(SickPayMinimum::assess(&city, day(2026, 2, 30), yuan(4000), rate("0")).is_err());
}

#[test]
fn selected_floor_limits_deductions_and_survives_rule_changes() {
    let mut profile = UserProfile::new("fixture", yuan(4350));
    let floor = yuan(2000);
    profile.leave_entries = Some(vec![
        sick(day(2026, 2, 2), LeaveDuration::FullDay, "0", floor),
        sick(day(2026, 2, 3), LeaveDuration::HalfDay, "0", floor),
        sick(day(2026, 2, 4), LeaveDuration::Minutes(120), "0", floor),
        sick(day(2026, 2, 5), LeaveDuration::FullDay, "0.8", floor),
    ]);
    let expected = [fen(10_805), fen(5_402), fen(2_701), yuan(40)];
    assert_eq!(deductions(&profile), expected);
    let restored: UserProfile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    assert_eq!(restored, profile);
    assert_eq!(deductions(&restored), expected);
    profile.monthly_salary = yuan(1000);
    assert!(deductions(&profile).iter().all(|d| *d == Money::ZERO));
}

#[test]
fn floor_only_allowed_for_sick_leave_and_must_be_positive() {
    let mut profile = UserProfile::new("fixture", yuan(4350));
    for entry in [
        LeaveEntry {
            minimum_sick_monthly_pay: Some(yuan(2000)),
            ..LeaveEntry::new(day(2026, 2, 2), LeaveKind::Paid, LeaveDuration::FullDay, rate("1"))
        },
        sick(day(2026, 2, 2), LeaveDuration::FullDay, "0", Money::ZERO),
    ] {
        profile.leave_entries = Some(vec![entry]);
        assert!(profile.leave_results(&HolidaysByYear::new()).is_err());
    }
}

#[test]
fn batch_applies_each_dates_policy_and_does_not_mask_missing_data() {
    let mut city = fixture_city();
    let original = city.minimum_wage.first().unwrap().clone();
    let mut revised = original;
    city.minimum_wage[0].effective_to = Some(day(2026, 2, 2));
    revised.effective_from = day(2026, 2, 3);
    revised.amount = yuan(3000);
    city.minimum_wage.push(revised);
    let mut profile = UserProfile::new("fixture", yuan(4350));
    profile.follows_holidays = false;
    let no_holidays = HolidaysByYear::new();
    let batch = LeaveBatch::prepare(
        &profile,
        &floor_request(day(2026, 2, 2), day(2026, 2, 3), LeaveKind::Sick, rate("0"), &city),
        &no_holidays,
    )
    .unwrap();
    assert_eq!(
        batch.entries.iter().map(|e| e.minimum_sick_monthly_pay).collect::<Vec<_>>(),
        [Some(yuan(2000)), Some(yuan(2400))]
    );
    profile.leave_entries = Some(batch.entries);
    assert_eq!(deductions(&profile), [fen(10_805), fen(8_966)]);
    let downloaded = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    let national = PolicyStore::new(data_dir(), downloaded).national().unwrap();
    let input = profile.year_input(2026, &national, &city, &YearInputOptions::default(), &no_holidays).unwrap();
    let months = project(&input, &city, &test_rules()).unwrap();
    let february = months[1].as_ref().unwrap();
    assert_eq!(february.gross, yuan(4350) - fen(19_771));
    assert!(payslip_text(2026, february).contains("病假月参考下限：2000.00 元"));
    profile.leave_entries = None;
    profile.monthly_salary = yuan(1000);
    let single = |profile: &UserProfile, kind: LeaveKind, payment: &str, city: &CityPolicy| {
        LeaveBatch::prepare(
            profile,
            &floor_request(day(2026, 2, 2), day(2026, 2, 2), kind, rate(payment), city),
            &no_holidays,
        )
    };
    assert!(single(&profile, LeaveKind::Sick, "0", &city).is_err());
    profile.monthly_salary = yuan(4350);
    assert!(single(&profile, LeaveKind::Paid, "1", &city).is_err());
    city.minimum_wage = vec![];
    assert!(single(&profile, LeaveKind::Sick, "0", &city).is_err());
}

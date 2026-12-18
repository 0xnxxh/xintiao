mod common;

use common::*;
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind, OvertimeRules, OvertimeSummary};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::{CivilDate, Money};

fn entry(date: CivilDate, minutes: i32, kind: OvertimeKind) -> OvertimeEntry {
    OvertimeEntry::new(date, minutes, kind)
}

#[test]
fn groups_actual_rates_and_compensated_time_after_monthly_caps() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    let mut rules = OvertimeRules::standard();
    rules.weekday_multiplier = rate("2");
    rules.monthly_cap_minutes = Some(180);
    profile.overtime_rules = Some(rules);
    profile.overtime_entries = Some(vec![
        entry(day(2026, 11, 2), 120, OvertimeKind::Weekday),
        OvertimeEntry {
            paid_next_month: true,
            multiplier: Some(rate("2.5")),
            ..entry(day(2026, 11, 3), 120, OvertimeKind::Weekday)
        },
        entry(day(2026, 11, 4), 60, OvertimeKind::Weekday),
        OvertimeEntry { is_compensated: true, ..entry(day(2026, 11, 7), 120, OvertimeKind::RestDay) },
        entry(day(2026, 12, 1), 60, OvertimeKind::Weekday),
    ]);
    let groups = OvertimeSummary::month(&profile, 2026, 11).unwrap();
    assert_eq!(groups.len(), 3);
    let normal =
        groups.iter().find(|g| g.kind == OvertimeKind::Weekday && g.multiplier == Some(rate("2"))).unwrap();
    assert_eq!(normal.actual_minutes, 180);
    assert_eq!(normal.paid_minutes, 120);
    assert_eq!(normal.fee, yuan(400));
    assert_eq!(normal.next_month_fee, Money::ZERO);
    let custom = groups.iter().find(|g| g.multiplier == Some(rate("2.5"))).unwrap();
    assert_eq!(custom.actual_minutes, 120);
    assert_eq!(custom.paid_minutes, 60);
    assert_eq!(custom.fee, yuan(250));
    assert_eq!(custom.next_month_fee, yuan(250));
    let compensated = groups.iter().find(|g| g.is_compensated()).unwrap();
    assert_eq!(compensated.kind, OvertimeKind::RestDay);
    assert_eq!(compensated.multiplier, None);
    assert_eq!(compensated.actual_minutes, 120);
    assert_eq!(compensated.paid_minutes, 0);
    assert_eq!(compensated.fee, Money::ZERO);
}

#[test]
fn summary_recalculates_after_rules_change_and_propagates_invalid_records() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.overtime_entries = Some(vec![entry(day(2026, 11, 2), 60, OvertimeKind::Weekday)]);
    assert_eq!(
        OvertimeSummary::month(&profile, 2026, 11).unwrap().first().and_then(|g| g.multiplier),
        Some(rate("1.5"))
    );
    let mut rules = OvertimeRules::standard();
    rules.weekday_multiplier = rate("3");
    profile.overtime_rules = Some(rules);
    assert_eq!(OvertimeSummary::month(&profile, 2026, 11).unwrap().first().map(|g| g.fee), Some(yuan(300)));
    profile.overtime_entries.as_mut().unwrap()[0].minutes = 0;
    assert!(OvertimeSummary::month(&profile, 2026, 11).is_err());
}

#[test]
fn combines_matching_rates_and_separates_work_types_and_years() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.overtime_entries = Some(vec![
        entry(day(2026, 12, 1), 60, OvertimeKind::Weekday),
        OvertimeEntry {
            paid_next_month: true,
            base_override: Some(yuan(34_800)),
            multiplier: Some(rate("1.5")),
            ..entry(day(2026, 12, 2), 60, OvertimeKind::Weekday)
        },
        OvertimeEntry { multiplier: Some(rate("1.5")), ..entry(day(2026, 12, 3), 60, OvertimeKind::RestDay) },
        entry(day(2027, 12, 1), 60, OvertimeKind::Weekday),
    ]);
    let groups = OvertimeSummary::month(&profile, 2026, 12).unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].kind, OvertimeKind::Weekday);
    assert_eq!(groups[0].actual_minutes, 120);
    assert_eq!(groups[0].paid_minutes, 120);
    assert_eq!(groups[0].fee, yuan(450));
    assert_eq!(groups[0].next_month_fee, yuan(300));
    assert_eq!(groups[1].kind, OvertimeKind::RestDay);
    assert_eq!(groups[1].fee, yuan(150));
    assert_eq!(OvertimeSummary::month(&profile, 2027, 12).unwrap().first().map(|g| g.fee), Some(yuan(150)));
    assert!(OvertimeSummary::month(&profile, 2026, 13).is_err());
}

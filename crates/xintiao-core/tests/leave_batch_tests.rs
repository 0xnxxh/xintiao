mod common;

use std::collections::HashSet;

use common::*;
use uuid::Uuid;
use xintiao_core::leave::{DayDivisor, LeaveBatch, LeaveBatchRequest, LeaveDuration, LeaveEntry, LeaveKind, LeaveRules};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{HolidayKind, Holidays, HolidaysByYear};
use xintiao_core::year_projection::{MonthResult, project};
use xintiao_core::{CivilDate, Rate};

/// 仓库正式数据里的全国政策（没有下载目录）。
fn national() -> NationalPolicy {
    let downloaded = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloaded).national().expect("全国政策应能加载")
}

fn request(
    start: CivilDate,
    end: CivilDate,
    kind: LeaveKind,
    duration: LeaveDuration,
    payment_rate: Rate,
    include_rest_days: bool,
) -> LeaveBatchRequest<'static> {
    LeaveBatchRequest {
        start,
        end,
        kind,
        duration,
        payment_rate,
        include_rest_days,
        custom_type: None,
        sick_leave_start: None,
        minimum_sick_pay_city: None,
    }
}

fn empty_2026() -> HolidaysByYear {
    HolidaysByYear::from([(2026, Holidays::new())])
}

fn dates(entries: &[LeaveEntry]) -> Vec<CivilDate> {
    entries.iter().map(|e| e.date).collect()
}

#[test]
fn batch_respects_work_patterns_holidays_and_overrides() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.day_overrides.insert(day(2026, 11, 18), false);
    let holidays = HolidaysByYear::from([(
        2026,
        Holidays::from([(day(2026, 11, 19), HolidayKind::Statutory), (day(2026, 11, 21), HolidayKind::MakeupWorkday)]),
    )]);
    let batch = LeaveBatch::prepare(
        &profile,
        &request(day(2026, 11, 17), day(2026, 11, 23), LeaveKind::Sick, LeaveDuration::HalfDay, rate("0.6"), false),
        &holidays,
    )
    .unwrap();
    assert_eq!(dates(&batch.entries), [day(2026, 11, 17), day(2026, 11, 20), day(2026, 11, 21), day(2026, 11, 23)]);
    assert_eq!(batch.skipped_dates, [day(2026, 11, 18), day(2026, 11, 19), day(2026, 11, 22)]);
    assert!(batch.missing_holiday_years.is_empty());
    assert_eq!(batch.entries.iter().map(|e| e.id).collect::<HashSet<_>>().len(), 4);
    assert!(
        batch
            .entries
            .iter()
            .all(|e| e.kind == LeaveKind::Sick && e.duration == LeaveDuration::HalfDay && e.payment_rate == rate("0.6"))
    );
    profile.leave_entries = Some(batch.entries);
    assert_eq!(
        profile.leave_results(&holidays).unwrap().iter().map(|r| r.deduction).collect::<Vec<_>>(),
        vec![yuan(160); 4]
    );
}

#[test]
fn batch_includes_rest_days_only_when_requested_and_flags_missing_holiday_data() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    let start = day(2026, 12, 31);
    let end = day(2027, 1, 3);
    let holidays = empty_2026();
    let filtered = LeaveBatch::prepare(
        &profile,
        &request(start, end, LeaveKind::Personal, LeaveDuration::Minutes(120), rate("0"), false),
        &holidays,
    )
    .unwrap();
    assert_eq!(dates(&filtered.entries), [start, day(2027, 1, 1)]);
    assert_eq!(filtered.skipped_dates, [day(2027, 1, 2), end]);
    assert_eq!(filtered.missing_holiday_years, [2027]);
    let paid_all = request(start, end, LeaveKind::Paid, LeaveDuration::FullDay, rate("1"), true);
    let all_days = LeaveBatch::prepare(&profile, &paid_all, &holidays).unwrap();
    assert_eq!(dates(&all_days.entries), (0..=3).map(|n| start.adding_days(n)).collect::<Vec<_>>());
    assert!(all_days.skipped_dates.is_empty());
    assert!(all_days.missing_holiday_years.is_empty());

    let mut rules = LeaveRules::standard();
    rules.day_divisor = DayDivisor::ScheduledWorkdays;
    profile.leave_rules = Some(rules);
    let scheduled = LeaveBatch::prepare(&profile, &paid_all, &holidays).unwrap();
    assert_eq!(scheduled.missing_holiday_years, [2027]);
    profile.follows_holidays = false;
    let no_holidays = LeaveBatch::prepare(
        &profile,
        &request(start, end, LeaveKind::Paid, LeaveDuration::FullDay, rate("1"), false),
        &HolidaysByYear::new(),
    )
    .unwrap();
    assert!(no_holidays.missing_holiday_years.is_empty());
}

#[test]
fn conflicts_and_invalid_batches_do_not_change_existing_records() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    let existing = LeaveEntry::new(day(2026, 11, 18), LeaveKind::Paid, LeaveDuration::FullDay, rate("1"));
    profile.leave_entries = Some(vec![existing.clone()]);
    let prepare = |profile: &UserProfile, start: CivilDate, end: CivilDate, duration: LeaveDuration| {
        LeaveBatch::prepare(profile, &request(start, end, LeaveKind::Unpaid, duration, rate("0"), true), &empty_2026())
    };
    let full = LeaveDuration::FullDay;
    assert!(prepare(&profile, day(2026, 11, 17), day(2026, 11, 19), full).is_err());
    assert_eq!(profile.leave_entries, Some(vec![existing.clone()]));
    assert!(prepare(&profile, day(2026, 11, 20), day(2026, 11, 19), full).is_err());
    assert!(prepare(&profile, day(2026, 2, 30), day(2026, 3, 1), full).is_err());
    assert!(prepare(&profile, day(2026, 1, 1), day(2027, 1, 2), full).is_err());
    assert!(prepare(&profile, day(2026, 11, 19), day(2026, 11, 20), LeaveDuration::Minutes(481)).is_err());
    profile.start_year = Some(2026);
    profile.start_month = 12;
    assert!(prepare(&profile, day(2026, 11, 19), day(2026, 11, 20), full).is_err());
    assert_eq!(profile.leave_entries, Some(vec![existing]));
}

#[test]
fn batch_results_round_trip_and_flow_into_payroll() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    let city = fixture_city();
    let national = national();
    let months = |profile: &UserProfile| -> Vec<Option<MonthResult>> {
        let input = profile
            .year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new())
            .unwrap();
        project(&input, &city, &national.tax_rules).unwrap()
    };
    let before = months(&profile);
    let batch = LeaveBatch::prepare(
        &profile,
        &request(day(2026, 2, 26), day(2026, 3, 2), LeaveKind::Unpaid, LeaveDuration::HalfDay, rate("0"), false),
        &empty_2026(),
    )
    .unwrap();
    let mut entries = profile.leave_entries.clone().unwrap_or_default();
    entries.extend(batch.entries);
    profile.leave_entries = Some(entries);
    let restored: UserProfile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let after = months(&restored);
    assert_eq!(restored, profile);
    let (after_feb, before_feb) = (after[1].as_ref().unwrap(), before[1].as_ref().unwrap());
    let (after_mar, before_mar) = (after[2].as_ref().unwrap(), before[2].as_ref().unwrap());
    assert_eq!(after_feb.gross, before_feb.gross - yuan(800));
    assert_eq!(after_mar.gross, before_mar.gross - yuan(400));
    assert_eq!(after_mar.tax.cumulative_income, before_mar.tax.cumulative_income - yuan(1_200));
}

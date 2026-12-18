mod common;

use common::*;
use jiff::civil::date;
use jiff::tz::{self, TimeZone};
use xintiao_core::earnings_clock::WorkSchedule;
use xintiao_core::time_clock::{self, ClockAction, ClockEntry};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::Instant;

fn zone() -> TimeZone {
    TimeZone::fixed(tz::offset(8))
}

fn new_york() -> TimeZone {
    TimeZone::get("America/New_York").expect("应能找到纽约时区")
}

fn local(tz: &TimeZone, year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Instant {
    let local = date(year, month, day).at(hour, minute, 0, 0);
    Instant::from_timestamp(tz.to_ambiguous_timestamp(local).unambiguous().expect("本地时间应有效"))
}

fn time(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Instant {
    local(&zone(), year, month, day, hour, minute)
}

fn profile() -> UserProfile {
    UserProfile::new("fixture", yuan(17_400))
}

fn entries(profile: &UserProfile) -> &[ClockEntry] {
    profile.clock_entries.as_deref().unwrap_or(&[])
}

fn first(profile: &UserProfile) -> Option<ClockEntry> {
    profile.clock_entries.as_ref().and_then(|e| e.first().copied())
}

fn count(profile: &UserProfile) -> Option<usize> {
    profile.clock_entries.as_ref().map(Vec::len)
}

fn round_trip(profile: &UserProfile) -> UserProfile {
    serde_json::from_slice(&serde_json::to_vec(profile).expect("档案应能编码")).expect("档案应能解码")
}

#[test]
fn missed_clock_out_is_suggested_only_after_the_next_day_and_scheduled_end() {
    let tz = zone();
    let profile = profile();
    let day = time_clock::clock_in(&profile, time(2026, 11, 18, 9, 30), &tz).unwrap();
    assert_eq!(
        time_clock::missed_clock_out(entries(&day), &WorkSchedule::STANDARD, time(2026, 11, 18, 23, 0), &tz),
        None
    );
    let missed =
        time_clock::missed_clock_out(entries(&day), &WorkSchedule::STANDARD, time(2026, 11, 19, 8, 0), &tz).unwrap();
    assert_eq!(Some(missed.entry), first(&day));
    assert_eq!(missed.suggested_end, Some(time(2026, 11, 18, 18, 30)));
    assert_eq!(first(&day).and_then(|e| e.ended_at), None);
    let corrected = time_clock::save(
        &day,
        missed.entry.work_date,
        missed.entry.started_at,
        missed.suggested_end,
        Some(&missed.entry),
        time(2026, 11, 19, 8, 0),
        &tz,
    )
    .unwrap();
    assert_eq!(first(&corrected).and_then(|e| e.ended_at), Some(time(2026, 11, 18, 18, 30)));
    assert_eq!(count(&time_clock::clock_in(&corrected, time(2026, 11, 19, 9, 0), &tz).unwrap()), Some(2));
    let finished = time_clock::clock_out(&day, time(2026, 11, 18, 19, 0)).unwrap();
    assert_eq!(
        time_clock::missed_clock_out(entries(&finished), &WorkSchedule::STANDARD, time(2026, 11, 19, 8, 0), &tz),
        None
    );

    let night = time_clock::clock_in(&profile, time(2026, 12, 31, 22, 0), &tz).unwrap();
    let night_schedule = WorkSchedule::new(22 * 3600, 6 * 3600);
    assert_eq!(time_clock::missed_clock_out(entries(&night), &night_schedule, time(2027, 1, 1, 5, 59), &tz), None);
    let overdue = time_clock::missed_clock_out(entries(&night), &night_schedule, time(2027, 1, 1, 6, 0), &tz).unwrap();
    assert_eq!(overdue.suggested_end, Some(time(2027, 1, 1, 6, 0)));
    let midnight = WorkSchedule::new(22 * 3600, 0);
    assert_eq!(
        time_clock::missed_clock_out(entries(&night), &midnight, time(2027, 1, 1, 0, 0), &tz)
            .and_then(|m| m.suggested_end),
        Some(time(2027, 1, 1, 0, 0))
    );
}

#[test]
fn missed_clock_out_does_not_suggest_an_end_before_clock_in_or_an_ambiguous_time() {
    let tz = zone();
    let profile = profile();
    let late = time_clock::clock_in(&profile, time(2026, 11, 18, 20, 0), &tz).unwrap();
    assert_eq!(
        time_clock::missed_clock_out(entries(&late), &WorkSchedule::STANDARD, time(2026, 11, 19, 8, 0), &tz)
            .and_then(|m| m.suggested_end),
        None
    );
    let new_york = new_york();
    let start = local(&new_york, 2026, 3, 7, 22, 0);
    let active = time_clock::clock_in(&profile, start, &new_york).unwrap();
    let now = local(&new_york, 2026, 3, 8, 4, 0);
    let recovery = time_clock::missed_clock_out(
        entries(&active),
        &WorkSchedule::new(22 * 3600, 2 * 3600 + 30 * 60),
        now,
        &new_york,
    )
    .unwrap();
    assert_eq!(recovery.suggested_end, None);
}

#[test]
fn records_actual_times_across_midnight_and_restores_profile() {
    let tz = zone();
    let profile = profile();
    let start = time(2026, 12, 31, 22, 30);
    let end = time(2027, 1, 1, 6, 15);
    let started = time_clock::clock_in(&profile, start, &tz).unwrap();
    let restored = round_trip(&started);
    assert_eq!(first(&restored).map(|e| e.work_date), Some(day(2026, 12, 31)));
    assert_eq!(first(&restored).map(|e| e.started_at), Some(start));
    assert_eq!(first(&restored).and_then(|e| e.ended_at), None);
    let finished = time_clock::clock_out(&restored, end).unwrap();
    let record = first(&finished).unwrap();
    assert_eq!(record.ended_at, Some(end));
    assert_eq!(record.duration().unwrap(), f64::from(7 * 3600 + 45 * 60));
    assert_eq!(round_trip(&finished), finished);
    assert_eq!(profile.clock_entries, None);
}

#[test]
fn elapsed_interval_uses_actual_instants_and_stops_at_clock_out() {
    let tz = zone();
    let start = time(2026, 12, 31, 22, 30);
    let profile = profile();
    let active = time_clock::clock_in(&profile, start, &tz).unwrap();
    let entry = first(&active).unwrap();
    assert_eq!(entry.elapsed(start), Some(0.0));
    assert_eq!(entry.elapsed(start.adding(-1.0)), None);
    assert_eq!(entry.elapsed(start.adding(3600.5)), Some(3600.5));
    let end = time(2027, 1, 1, 6, 15);
    let closed = first(&time_clock::clock_out(&active, end).unwrap()).unwrap();
    assert_eq!(closed.elapsed(end.adding(3600.0)).unwrap(), f64::from(7 * 3600 + 45 * 60));
    assert_eq!(closed.elapsed(end.adding(-1.0)), None);
}

#[test]
fn rejects_duplicate_open_or_same_date_and_invalid_clock_out() {
    let tz = zone();
    let profile = profile();
    let start = time(2026, 11, 18, 9, 0);
    let next = time(2026, 11, 19, 9, 0);
    assert!(time_clock::clock_out(&profile, start).is_err());
    let started = time_clock::clock_in(&profile, start, &tz).unwrap();
    assert!(time_clock::clock_in(&started, next, &tz).is_err());
    assert!(time_clock::clock_out(&started, start).is_err());
    assert!(time_clock::clock_out(&started, start.adding(-1.0)).is_err());
    let finished = time_clock::clock_out(&started, start.adding(60.0)).unwrap();
    assert!(time_clock::clock_in(&finished, start.adding(120.0), &tz).is_err());
    assert_eq!(count(&time_clock::clock_in(&finished, next, &tz).unwrap()), Some(2));
}

#[test]
fn legacy_profiles_decode_with_clock_disabled() {
    let old = profile();
    let restored = round_trip(&old);
    assert_eq!(restored.clock_recording_enabled, None);
    assert_eq!(restored.clock_earnings_enabled, None);
    assert_eq!(restored.clock_entries, None);
    assert_eq!(restored.clock_undo, None);
    let mut enabled = restored;
    enabled.clock_earnings_enabled = Some(true);
    assert_eq!(round_trip(&enabled).clock_earnings_enabled, Some(true));
}

#[test]
fn undo_clock_in_within_one_minute_and_reject_expired_or_clock_rollback() {
    let tz = zone();
    let start = time(2026, 11, 18, 9, 0);
    let profile = profile();
    let started = time_clock::clock_in(&profile, start, &tz).unwrap();
    assert_eq!(
        time_clock::undo_candidate(&started, start.adding(59.999)).map(|u| u.action),
        Some(ClockAction::ClockIn)
    );
    assert_eq!(time_clock::undo_candidate(&started, start.adding(60.0)), None);
    assert_eq!(time_clock::undo_candidate(&started, start.adding(-1.0)), None);
    assert!(time_clock::undo(&started, start.adding(60.0)).is_err());
    assert!(time_clock::undo(&started, start.adding(-1.0)).is_err());
    let undone = time_clock::undo(&started, start.adding(59.999)).unwrap();
    assert_eq!(undone.clock_entries.as_ref().map(Vec::is_empty), Some(true));
    assert_eq!(undone.clock_undo, None);
    assert_eq!(undone.monthly_salary, profile.monthly_salary);
    assert_eq!(count(&time_clock::clock_in(&undone, start.adding(61.0), &tz).unwrap()), Some(1));
}

#[test]
fn undo_clock_out_after_restart_restores_the_cross_day_session() {
    let tz = zone();
    let start = time(2026, 12, 31, 22, 30);
    let end = time(2027, 1, 1, 6, 15);
    let original = profile();
    let active = time_clock::clock_in(&original, start, &tz).unwrap();
    let finished = time_clock::clock_out(&active, end).unwrap();
    let restored = round_trip(&finished);
    assert_eq!(
        time_clock::undo_candidate(&restored, end.adding(30.0)).map(|u| u.action),
        Some(ClockAction::ClockOut)
    );
    let undone = time_clock::undo(&restored, end.adding(30.0)).unwrap();
    assert_eq!(undone.clock_entries, active.clock_entries);
    assert_eq!(undone.clock_undo, None);
    assert_eq!(
        first(&time_clock::clock_out(&undone, end.adding(120.0)).unwrap()).and_then(|e| e.ended_at),
        Some(end.adding(120.0))
    );
}

#[test]
fn undo_cannot_overwrite_edited_deleted_or_conflicting_records() {
    let tz = zone();
    let start = time(2026, 11, 18, 9, 0);
    let end = start.adding(3600.0);
    let now = end.adding(30.0);
    let profile = profile();
    let active = time_clock::clock_in(&profile, start, &tz).unwrap();
    let closed = time_clock::clock_out(&active, end).unwrap();
    let entry = first(&closed).unwrap();
    let edited =
        time_clock::save(&closed, entry.work_date, start, Some(end.adding(-1.0)), Some(&entry), now, &tz).unwrap();
    assert_eq!(time_clock::undo_candidate(&edited, now), None);
    assert!(time_clock::undo(&edited, now).is_err());
    let removed = time_clock::remove(&closed, entry.work_date).unwrap();
    assert_eq!(time_clock::undo_candidate(&removed, now), None);

    let mut changed = closed.clone();
    if let Some(list) = changed.clock_entries.as_mut() {
        list[0].ended_at = Some(end.adding(-1.0));
    }
    assert_eq!(time_clock::undo_candidate(&changed, now), None);
    assert!(time_clock::undo(&changed, now).is_err());
    let mut conflicting = closed.clone();
    if let Some(list) = conflicting.clock_entries.as_mut() {
        list.push(ClockEntry { work_date: day(2026, 11, 19), started_at: end.adding(1.0), ended_at: None });
    }
    assert_eq!(time_clock::undo_candidate(&conflicting, now), None);
    assert!(time_clock::undo(&conflicting, now).is_err());
}

#[test]
fn unrelated_history_edits_do_not_lose_undo_opportunity() {
    let tz = zone();
    let start = time(2026, 11, 18, 9, 0);
    let old_date = day(2026, 11, 17);
    let old_start = time(2026, 11, 17, 9, 0);
    let old_end = time(2026, 11, 17, 18, 0);
    let profile = profile();
    let history = time_clock::save(&profile, old_date, old_start, Some(old_end), None, start, &tz).unwrap();
    let active = time_clock::clock_in(&history, start, &tz).unwrap();
    let old_entry = *entries(&active).iter().find(|e| e.work_date == old_date).unwrap();
    let removed_history = time_clock::remove(&active, old_date).unwrap();
    assert_eq!(
        time_clock::undo_candidate(&removed_history, start.adding(20.0)).map(|u| u.action),
        Some(ClockAction::ClockIn)
    );
    let edited = time_clock::save(
        &active,
        old_date,
        old_start,
        Some(old_end.adding(-60.0)),
        Some(&old_entry),
        start.adding(10.0),
        &tz,
    )
    .unwrap();
    assert_eq!(
        time_clock::undo_candidate(&edited, start.adding(20.0)).map(|u| u.action),
        Some(ClockAction::ClockIn)
    );
    let undone = time_clock::undo(&edited, start.adding(20.0)).unwrap();
    assert_eq!(count(&undone), Some(1));
    assert_eq!(first(&undone).and_then(|e| e.ended_at), Some(old_end.adding(-60.0)));
}

#[test]
fn undo_clock_out_rejects_a_real_backfilled_next_day_conflict() {
    let tz = zone();
    let start = time(2026, 11, 18, 23, 45);
    let end = time(2026, 11, 19, 0, 0);
    let now = end.adding(30.0);
    let profile = profile();
    let active = time_clock::clock_in(&profile, start, &tz).unwrap();
    let closed = time_clock::clock_out(&active, end).unwrap();
    let with_next =
        time_clock::save(&closed, day(2026, 11, 19), end.adding(10.0), Some(end.adding(20.0)), None, now, &tz)
            .unwrap();
    assert_eq!(time_clock::undo_candidate(&with_next, now), None);
    assert!(time_clock::undo(&with_next, now).is_err());
    let without_next = time_clock::remove(&with_next, day(2026, 11, 19)).unwrap();
    assert_eq!(time_clock::undo_candidate(&without_next, now).map(|u| u.action), Some(ClockAction::ClockOut));
    assert_eq!(first(&time_clock::undo(&without_next, now).unwrap()).and_then(|e| e.ended_at), None);
}

#[test]
fn deleting_one_record_does_not_change_other_days() {
    let tz = zone();
    let profile = profile();
    let first_start = time(2026, 11, 18, 9, 0);
    let second = time(2026, 11, 19, 9, 0);
    let started = time_clock::clock_in(&profile, first_start, &tz).unwrap();
    let finished = time_clock::clock_out(&started, first_start.adding(3600.0)).unwrap();
    let active = time_clock::clock_in(&finished, second, &tz).unwrap();
    let removed = time_clock::remove(&active, day(2026, 11, 18)).unwrap();
    assert_eq!(count(&removed), Some(1));
    assert_eq!(first(&removed).map(|e| e.work_date), Some(day(2026, 11, 19)));
    assert_eq!(first(&removed).and_then(|e| e.ended_at), None);
    assert_eq!(count(&active), Some(2));
    assert!(time_clock::remove(&active, day(2026, 11, 20)).is_err());
}

#[test]
fn backfills_and_edits_across_midnight_without_changing_other_records() {
    let tz = zone();
    let profile = profile();
    let now = time(2027, 1, 3, 10, 0);
    let work_date = day(2026, 12, 31);
    let start = time(2026, 12, 31, 22, 30);
    let end = time(2027, 1, 1, 6, 15);
    let backfilled = time_clock::save(&profile, work_date, start, Some(end), None, now, &tz).unwrap();
    let original = first(&backfilled).unwrap();
    let changed_end = time(2027, 1, 1, 7, 0);
    let edited = time_clock::save(&backfilled, work_date, start, Some(changed_end), Some(&original), now, &tz).unwrap();
    assert_eq!(first(&edited).and_then(|e| e.duration()).unwrap(), f64::from(8 * 3600 + 30 * 60));
    assert_eq!(first(&backfilled), Some(original));
    assert_eq!(round_trip(&edited), edited);
    assert!(time_clock::save(&edited, work_date, start, Some(end), Some(&original), now, &tz).is_err());
    assert!(time_clock::save(&edited, work_date, start, Some(end), None, now, &tz).is_err());
}

#[test]
fn validates_clock_dates_and_prevents_overlapping_sessions() {
    let tz = zone();
    let profile = profile();
    let start = time(2026, 11, 18, 22, 0);
    let end = time(2026, 11, 19, 8, 0);
    let now = time(2026, 11, 20, 12, 0);
    let first = time_clock::save(&profile, day(2026, 11, 18), start, Some(end), None, now, &tz).unwrap();
    assert!(
        time_clock::save(
            &first,
            day(2026, 11, 19),
            time(2026, 11, 19, 7, 0),
            Some(time(2026, 11, 19, 9, 0)),
            None,
            now,
            &tz
        )
        .is_err()
    );
    for invalid_end in [start, start.adding(-1.0), now.adding(1.0)] {
        assert!(time_clock::save(&profile, day(2026, 11, 18), start, Some(invalid_end), None, now, &tz).is_err());
    }
    assert!(time_clock::save(&profile, day(2026, 11, 17), start, Some(end), None, now, &tz).is_err());
    assert!(time_clock::save(&profile, day(2026, 11, 18), start, None, None, now, &tz).is_err());
}

#[test]
fn edits_an_open_record_and_rejects_future_or_reopened_times() {
    let tz = zone();
    let start = time(2026, 11, 18, 9, 0);
    let now = time(2026, 11, 18, 18, 0);
    let profile = profile();
    let active = time_clock::clock_in(&profile, start, &tz).unwrap();
    let original = first(&active).unwrap();
    let edited =
        time_clock::save(&active, original.work_date, start.adding(-60.0), None, Some(&original), now, &tz).unwrap();
    assert_eq!(first(&edited).and_then(|e| e.ended_at), None);
    let closed = time_clock::save(
        &edited,
        original.work_date,
        start.adding(-60.0),
        Some(now),
        first(&edited).as_ref(),
        now,
        &tz,
    )
    .unwrap();
    assert_eq!(first(&closed).and_then(|e| e.ended_at), Some(now));
    assert!(time_clock::save(&closed, original.work_date, start, None, first(&closed).as_ref(), now, &tz).is_err());
}

#[test]
fn local_time_parser_rejects_invalid_and_ambiguous_times() {
    let tz = zone();
    let date = day(2026, 11, 18);
    assert_eq!(time_clock::parse_local(date, "09:30", &tz), Ok(time(2026, 11, 18, 9, 30)));
    assert_eq!(time_clock::parse_local(date, "09:30:45", &tz), Ok(time(2026, 11, 18, 9, 30).adding(45.0)));
    for text in ["9:30", "24:00", "12:60", "12:30:60", "12:3", "hello"] {
        assert!(time_clock::parse_local(date, text, &tz).is_err(), "应拒绝 {text}");
    }
    let new_york = new_york();
    assert!(time_clock::parse_local(day(2026, 3, 8), "02:30", &new_york).is_err());
    assert!(time_clock::parse_local(day(2026, 11, 1), "01:30", &new_york).is_err());
    assert!(time_clock::parse_local(day(2026, 2, 29), "12:00", &tz).is_err());
}

#[test]
fn keeps_original_instant_when_editing_after_time_zone_change() {
    let tz = zone();
    let start = time(2026, 11, 18, 0, 30).adding(0.25);
    let finish = start.adding(3600.5);
    let now = finish.adding(60.0);
    let profile = profile();
    let started = time_clock::clock_in(&profile, start, &tz).unwrap();
    let original = first(&started).unwrap();
    let utc = TimeZone::UTC;
    let updated = time_clock::save(
        &started,
        original.work_date,
        original.started_at,
        Some(finish),
        Some(&original),
        now,
        &utc,
    )
    .unwrap();
    assert_eq!(first(&updated).map(|e| e.started_at), Some(start));
    assert_eq!(first(&updated).and_then(|e| e.ended_at), Some(finish));
    assert_eq!(first(&updated).and_then(|e| e.duration()).unwrap(), 3600.5);
}

#[test]
fn permits_adjacent_entries_but_rejects_conflict_with_open_shift() {
    let tz = zone();
    let profile = profile();
    let start = time(2026, 11, 18, 22, 0);
    let boundary = time(2026, 11, 19, 0, 0);
    let now = time(2026, 11, 19, 10, 0);
    let first = time_clock::save(&profile, day(2026, 11, 18), start, Some(boundary), None, now, &tz).unwrap();
    let active = time_clock::clock_in(&first, boundary, &tz).unwrap();
    assert_eq!(count(&active), Some(2));
    let previous = *entries(&active).iter().find(|e| e.work_date == day(2026, 11, 18)).unwrap();
    assert!(
        time_clock::save(&active, previous.work_date, start, Some(boundary.adding(1.0)), Some(&previous), now, &tz)
            .is_err()
    );
}

#[test]
fn rejects_clock_in_during_an_earlier_overnight_record() {
    let tz = zone();
    let profile = profile();
    let previous = time_clock::save(
        &profile,
        day(2026, 11, 18),
        time(2026, 11, 18, 22, 0),
        Some(time(2026, 11, 19, 8, 0)),
        None,
        time(2026, 11, 20, 10, 0),
        &tz,
    )
    .unwrap();
    assert!(time_clock::clock_in(&previous, time(2026, 11, 19, 7, 0), &tz).is_err());
    assert_eq!(count(&time_clock::clock_in(&previous, time(2026, 11, 19, 8, 0), &tz).unwrap()), Some(2));
}

mod common;

use common::*;
use jiff::tz::{self, TimeZone};
use xintiao_core::time_clock;
use xintiao_core::user_profile::UserProfile;
use xintiao_core::Instant;

fn zone() -> TimeZone {
    TimeZone::fixed(tz::offset(8))
}

fn time(d: i32, hour: i32) -> Instant {
    time_clock::parse_local(day(2026, 11, d), &format!("{hour:02}:00"), &zone()).expect("本地时间应有效")
}

fn round_trip(profile: &UserProfile) -> UserProfile {
    serde_json::from_slice(&serde_json::to_vec(profile).expect("档案应能编码")).expect("档案应能解码")
}

#[test]
fn unlock_clock_is_opt_in_and_records_only_once_after_undo_and_reload() {
    let tz = zone();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    let start = time(18, 9);
    let legacy = round_trip(&profile);
    assert_eq!(legacy.clock_unlock_enabled, None);
    assert_eq!(legacy.last_unlock_clock_in_date, None);
    assert_eq!(time_clock::clock_in_on_unlock(&profile, start, &tz).unwrap(), None);
    profile.clock_recording_enabled = Some(true);
    assert_eq!(time_clock::clock_in_on_unlock(&profile, start, &tz).unwrap(), None);
    profile.clock_unlock_enabled = Some(true);
    let started = time_clock::clock_in_on_unlock(&profile, start, &tz).unwrap().unwrap();
    let first = started.clock_entries.as_ref().and_then(|e| e.first().copied());
    assert_eq!(first.map(|e| e.started_at), Some(start));
    assert_eq!(first.map(|e| e.work_date), Some(day(2026, 11, 18)));
    assert_eq!(time_clock::clock_in_on_unlock(&started, time(18, 10), &tz).unwrap(), None);
    let undone = time_clock::undo(&started, start.adding(30.0)).unwrap();
    let restored = round_trip(&undone);
    assert_eq!(time_clock::clock_in_on_unlock(&restored, time(18, 10), &tz).unwrap(), None);
    assert!(time_clock::clock_in_on_unlock(&restored, time(19, 9), &tz).unwrap().is_some());
}

#[test]
fn existing_record_is_preserved_and_previous_open_record_is_reported() {
    let tz = zone();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    profile.clock_unlock_enabled = Some(true);
    profile = time_clock::clock_in(&profile, time(18, 9), &tz).unwrap();
    assert_eq!(time_clock::clock_in_on_unlock(&profile, time(18, 10), &tz).unwrap(), None);
    assert!(time_clock::clock_in_on_unlock(&profile, time(19, 9), &tz).is_err());
    let completed = time_clock::clock_out(&profile, time(18, 18)).unwrap();
    assert_eq!(time_clock::clock_in_on_unlock(&completed, time(18, 19), &tz).unwrap(), None);
    let mut disabled = completed;
    disabled.clock_recording_enabled = Some(false);
    assert_eq!(time_clock::clock_in_on_unlock(&disabled, time(19, 9), &tz).unwrap(), None);
}

#[test]
fn invalid_system_time_is_reported() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    profile.clock_unlock_enabled = Some(true);
    assert!(time_clock::clock_in_on_unlock(&profile, Instant(f64::NAN), &zone()).is_err());
}

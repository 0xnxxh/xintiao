mod common;

use common::*;
use jiff::tz::TimeZone;
use rust_decimal::Decimal;
use uuid::Uuid;
use xintiao_core::dashboard::{ClockInput, Dashboard, DashboardInput};
use xintiao_core::earnings_clock::WorkSchedule;
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::overtime::OvertimeTodayImpact;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::time_clock::{clock_in, clock_out, live_overtime, parse_local, record_automatic_overtime};
use xintiao_core::user_profile::{AmountBasis, UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{Holidays, HolidaysByYear, WorkCalendar};
use xintiao_core::year_projection::{MonthResult, project};
use xintiao_core::Money;

/// 仓库正式数据里的全国政策（没有下载目录）。
fn store_national() -> NationalPolicy {
    let downloaded = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloaded).national().expect("全国政策应能加载")
}

fn local() -> TimeZone {
    TimeZone::fixed(jiff::tz::offset(8))
}

fn projection(profile: &UserProfile, national: &NationalPolicy) -> Vec<Option<MonthResult>> {
    let city = fixture_city();
    let input =
        profile.year_input(2026, national, &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    project(&input, &city, &national.tax_rules).unwrap()
}

/// 与 DashboardTests 的 months() 相同：月薪 2 万、全国夹具。
fn dashboard_months() -> Vec<Option<MonthResult>> {
    projection(&UserProfile::new("fixture", yuan(20_000)), &national_fixture())
}

#[test]
fn active_estimate_uses_actual_tax_and_does_not_change_cumulative_totals() {
    let city = fixture_city();
    let national = store_national();
    let no_holidays = HolidaysByYear::new();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    profile.clock_earnings_enabled = Some(true);
    profile.clock_auto_overtime_enabled = Some(true);
    let day = day(2026, 11, 18);
    let tz = local();
    let start = parse_local(day, "09:30", &tz).unwrap();
    let now = parse_local(day, "20:00", &tz).unwrap();
    profile = clock_in(&profile, start, &tz).unwrap();
    let estimate = live_overtime(&profile, now, Some(&Holidays::new()), &tz).unwrap().unwrap();
    let impact =
        OvertimeTodayImpact::calculate(&profile, &estimate.entry, estimate.fee, false, &national, &city, &no_holidays)
            .unwrap();
    assert_eq!(impact.gross, yuan(150));
    assert!(impact.net_cash < impact.gross);
    assert_eq!(impact.net_cash, impact.net_with_housing_fund);
    let mut projected_profile = profile.clone();
    projected_profile.overtime_entries = Some(vec![estimate.entry.clone()]);
    let projected = projection(&projected_profile, &national);
    let base = projection(&profile, &national);
    assert_eq!(impact.net_cash, projected[10].as_ref().unwrap().net_cash - base[10].as_ref().unwrap().net_cash);
    let calendar = WorkCalendar::default();
    let schedule = WorkSchedule::STANDARD;
    for basis in AmountBasis::ALL {
        let args = ClockInput { now, entries: profile.clock_entries.as_deref().unwrap(), time_zone: tz.clone() };
        let plain = Dashboard::make(&DashboardInput {
            clock_input: Some(args.clone()),
            ..DashboardInput::new(day, 20 * 3600, basis, &base, &calendar, &schedule, 10)
        });
        let live = Dashboard::make(&DashboardInput {
            clock_input: Some(args),
            overtime_today: Some(impact),
            ..DashboardInput::new(day, 20 * 3600, basis, &base, &calendar, &schedule, 10)
        });
        assert_eq!(live.snapshot.today, plain.snapshot.today + impact.amount(basis).decimal());
        assert_eq!(live.snapshot.month_to_date, plain.snapshot.month_to_date);
        assert_eq!(live.year_to_date, plain.year_to_date);
        let first = profile.clock_entries.as_ref().and_then(|e| e.first()).unwrap();
        // 今日金额加上加班估算后再减回，十进制最后一位可能舍入，见 `assert_same_amount`
        assert_same_amount(
            live.snapshot.clock_hourly_rate(first, now, impact.amount(basis).decimal()).expect("应有时薪"),
            plain.snapshot.clock_hourly_rate(first, now, Decimal::ZERO).expect("应有时薪"),
        );
    }
    assert_eq!(profile.overtime_entries, None);
}

#[test]
fn recorded_auto_overtime_has_same_impact_as_live_estimate() {
    let city = fixture_city();
    let national = store_national();
    let no_holidays = HolidaysByYear::new();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    profile.clock_auto_overtime_enabled = Some(true);
    let day = day(2026, 11, 18);
    let tz = local();
    let start = parse_local(day, "09:30", &tz).unwrap();
    let end = parse_local(day, "20:00", &tz).unwrap();
    profile = clock_in(&profile, start, &tz).unwrap();
    let estimate = live_overtime(&profile, end, Some(&Holidays::new()), &tz).unwrap().unwrap();
    let live =
        OvertimeTodayImpact::calculate(&profile, &estimate.entry, estimate.fee, false, &national, &city, &no_holidays)
            .unwrap();
    profile = clock_out(&profile, end).unwrap();
    profile = record_automatic_overtime(&profile, Some(&Holidays::new()), &tz).unwrap();
    let entry = profile.overtime_entries.as_ref().and_then(|e| e.first()).unwrap();
    let recorded =
        OvertimeTodayImpact::calculate(&profile, entry, estimate.fee, true, &national, &city, &no_holidays).unwrap();
    assert_eq!(recorded, live);
    assert!(OvertimeTodayImpact::calculate(&profile, entry, yuan(1), true, &national, &city, &no_holidays).is_err());
}

#[test]
fn billing_threshold_and_caps_remain_effective() {
    let city = fixture_city();
    let national = store_national();
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    profile.clock_recording_enabled = Some(true);
    let day = day(2026, 11, 18);
    let tz = local();
    let start = parse_local(day, "09:30", &tz).unwrap();
    profile = clock_in(&profile, start, &tz).unwrap();
    let before = parse_local(day, "19:29", &tz).unwrap();
    let after = parse_local(day, "19:30", &tz).unwrap();
    let short = live_overtime(&profile, before, Some(&Holidays::new()), &tz).unwrap().unwrap();
    let billed = live_overtime(&profile, after, Some(&Holidays::new()), &tz).unwrap().unwrap();
    assert_eq!(short.fee, Money::ZERO);
    assert_eq!(billed.fee, yuan(150));
    let empty = OvertimeTodayImpact::calculate(
        &profile,
        &short.entry,
        short.fee,
        false,
        &national,
        &city,
        &HolidaysByYear::new(),
    )
    .unwrap();
    assert_eq!(empty.gross, Money::ZERO);
    assert_eq!(empty.net_cash, Money::ZERO);
}

#[test]
fn impact_does_not_apply_to_unlinked_or_other_workdays() {
    let months = dashboard_months();
    let day = day(2026, 11, 18);
    let impact =
        OvertimeTodayImpact { work_date: day, gross: yuan(75), net_cash: yuan(70), net_with_housing_fund: yuan(70) };
    let calendar = WorkCalendar::default();
    let schedule = WorkSchedule::STANDARD;
    let unlinked = Dashboard::make(&DashboardInput {
        overtime_today: Some(impact),
        ..DashboardInput::new(day, 19 * 3600, AmountBasis::Gross, &months, &calendar, &schedule, 10)
    });
    assert_eq!(unlinked.overtime_today, None);
    let tz = local();
    let next_day = common::day(2026, 11, 19);
    let now = parse_local(next_day, "19:00", &tz).unwrap();
    let linked = Dashboard::make(&DashboardInput {
        clock_input: Some(ClockInput { now, entries: &[], time_zone: tz.clone() }),
        overtime_today: Some(impact),
        ..DashboardInput::new(next_day, 19 * 3600, AmountBasis::Gross, &months, &calendar, &schedule, 10)
    });
    assert_eq!(linked.overtime_today, None);
    let same_date = common::day(2026, 11, 18);
    let no_entry_time = parse_local(same_date, "19:00", &tz).unwrap();
    let no_entry = Dashboard::make(&DashboardInput {
        clock_input: Some(ClockInput { now: no_entry_time, entries: &[], time_zone: tz.clone() }),
        overtime_today: Some(impact),
        ..DashboardInput::new(same_date, 19 * 3600, AmountBasis::Gross, &months, &calendar, &schedule, 10)
    });
    assert_eq!(no_entry.overtime_today, None);
}

use std::ops::Range;

use jiff::tz::TimeZone;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::civil_date::CivilDate;
use crate::instant::Instant;
use crate::money::Money;
use crate::time_clock::{self, ClockEntry};
use crate::work_calendar::{DayType, WorkCalendar};

/// 每日工作时间。时间用「自当日 0 点起的秒数」表示；end <= start 表示跨午夜的夜班，
/// 整个班次归属于上班那一天。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkSchedule {
    pub start: i32,
    pub end: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lunch_start: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lunch_end: Option<i32>,
    /// 午休是否计入带薪时长
    pub lunch_paid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    break_disabled: Option<bool>,
}

impl WorkSchedule {
    /// 没有午休的班次；午休时段按需直接赋值。
    pub const fn new(start: i32, end: i32) -> WorkSchedule {
        WorkSchedule { start, end, lunch_start: None, lunch_end: None, lunch_paid: false, break_disabled: None }
    }

    pub const fn with_lunch(start: i32, end: i32, lunch_start: i32, lunch_end: i32, lunch_paid: bool) -> WorkSchedule {
        WorkSchedule {
            start,
            end,
            lunch_start: Some(lunch_start),
            lunch_end: Some(lunch_end),
            lunch_paid,
            break_disabled: None,
        }
    }

    /// 规格 3.6 的默认值：09:30–18:30，午休 12:00–13:00 不计薪。
    pub const STANDARD: WorkSchedule =
        WorkSchedule::with_lunch(9 * 3600 + 1800, 18 * 3600 + 1800, 12 * 3600, 13 * 3600, false);

    pub fn break_enabled(&self) -> bool {
        self.break_disabled != Some(true) && self.lunch_start.is_some() && self.lunch_end.is_some()
    }

    /// 启用时若还没有休息时段，补上默认的 12:00–13:00；停用时保留已填的时间。
    pub fn set_break_enabled(&mut self, enabled: bool) {
        self.break_disabled = Some(!enabled);
        if enabled {
            self.lunch_start = self.lunch_start.or(WorkSchedule::STANDARD.lunch_start);
            self.lunch_end = self.lunch_end.or(WorkSchedule::STANDARD.lunch_end);
        }
    }

    /// 下班时刻相对上班当日 0 点的偏移（夜班会超过 86400）。
    pub fn end_offset(&self) -> i32 {
        if self.end > self.start { self.end } else { self.end + 86_400 }
    }

    /// 不计薪的午休区间（相对上班当日 0 点），已裁剪到班次之内；没有则为 None。
    pub fn unpaid_break(&self) -> Option<Range<i32>> {
        if !self.break_enabled() || self.lunch_paid {
            return None;
        }
        let (ls, le) = (self.lunch_start?, self.lunch_end?);
        let mut s = ls;
        let mut e = if le <= ls { le + 86_400 } else { le };
        if e <= self.start {
            s += 86_400;
            e += 86_400;
        }
        let lo = s.max(self.start);
        let hi = e.min(self.end_offset());
        (lo < hi).then_some(lo..hi)
    }

    pub fn paid_seconds_per_day(&self) -> i32 {
        self.end_offset() - self.start - self.unpaid_break().map_or(0, |b| b.end - b.start)
    }

    /// 到偏移 t 为止已过的带薪秒数。
    pub fn paid_seconds(&self, t: i32) -> i32 {
        let c = t.max(self.start).min(self.end_offset());
        let mut s = c - self.start;
        if let Some(b) = self.unpaid_break() {
            s -= (c.min(b.end) - b.start).max(0);
        }
        s
    }

    pub(crate) fn has_valid_times(&self) -> bool {
        (0..86_400).contains(&self.start) && (0..86_400).contains(&self.end)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum WorkState {
    /// 工作日，尚未到上班时间
    BeforeWork { seconds_to_start: i32 },
    Working { seconds_to_end: i32 },
    /// 不计薪的午休
    LunchBreak { seconds_to_resume: i32 },
    OffWork,
    RestDay { day_type: DayType, next_workday: Option<CivilDate> },
    WaitingForClockIn,
    ClockedIn { seconds_to_end: i32 },
    WaitingForClockOut,
    ClockedOut,
    ClockAmountUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EarningsSnapshot {
    pub state: WorkState,
    /// 当前所属的工作日（夜班在次日凌晨仍属于前一天）
    pub work_date: CivilDate,
    /// 今天已过的带薪秒数
    pub paid_seconds_today: i32,
    /// 每秒金额（元）
    pub per_second: Decimal,
    /// 今日已赚（元）
    pub today: Decimal,
    /// work_date 所在月份的本月累计（元）
    pub month_to_date: Decimal,
    pub amount_available: bool,
    pub is_clock_linked: bool,
}

impl EarningsSnapshot {
    /// 按实际打卡时长折算的时薪（元）；不足一分钟或状态不符时为 None。
    pub fn clock_hourly_rate(&self, entry: &ClockEntry, now: Instant, excluding_overtime: Decimal) -> Option<Decimal> {
        if !(self.is_clock_linked && self.amount_available && entry.work_date == self.work_date) {
            return None;
        }
        let seconds = entry.elapsed(now).filter(|s| *s >= 60.0 && *s < i64::MAX as f64 / 1000.0)?;
        match self.state {
            WorkState::ClockedIn { .. } | WorkState::WaitingForClockOut | WorkState::LunchBreak { .. } => {
                if entry.ended_at.is_some() {
                    return None;
                }
            }
            WorkState::ClockedOut => {
                entry.ended_at?;
            }
            _ => return None,
        }
        let milliseconds = Decimal::from((seconds * 1000.0) as i64);
        Some((self.today - excluding_overtime) * Decimal::from(3_600_000) / milliseconds)
    }
}

/// amount × part ÷ total。先乘后除，保证 part == total 时恰好等于 amount（月内守恒）。
fn fraction(amount: Decimal, part: i64, total: i64) -> Decimal {
    if total > 0 { amount * Decimal::from(part) / Decimal::from(total) } else { Decimal::ZERO }
}

/// 实时金额。所有值由「当前时间」直接算出，不依赖计时器累加（规格 3.7）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarningsClock {
    pub calendar: WorkCalendar,
    pub schedule: WorkSchedule,
}

impl EarningsClock {
    pub fn new(calendar: WorkCalendar, schedule: WorkSchedule) -> EarningsClock {
        EarningsClock { calendar, schedule }
    }

    /// - `date`：当前本地日期
    /// - `second_of_day`：当前本地时间自 0 点起的秒数
    /// - `month_amount`：给定年月按所选口径的当月金额
    pub fn snapshot(
        &self,
        date: CivilDate,
        second_of_day: i32,
        month_amount: impl Fn(i32, i32) -> Money,
    ) -> EarningsSnapshot {
        let schedule = &self.schedule;
        // 夜班：凌晨仍处于前一天的班次内
        let yesterday = date.adding_days(-1);
        let in_overnight_shift = schedule.end_offset() > 86_400
            && second_of_day + 86_400 < schedule.end_offset()
            && self.calendar.is_workday(yesterday);
        let work_date = if in_overnight_shift { yesterday } else { date };
        let t = if in_overnight_shift { second_of_day + 86_400 } else { second_of_day };

        let workdays = self.calendar.workdays(work_date.year, work_date.month);
        let per_day = i64::from(schedule.paid_seconds_per_day());
        let total_seconds = workdays.len() as i64 * per_day;
        let amount = month_amount(work_date.year, work_date.month).decimal();
        let per_second = if total_seconds > 0 { amount / Decimal::from(total_seconds) } else { Decimal::ZERO };
        let days_before = workdays.iter().take_while(|d| **d < work_date).count() as i64;

        let day_type = self.calendar.day_type(work_date);
        if !day_type.is_workday() {
            return EarningsSnapshot {
                state: WorkState::RestDay { day_type, next_workday: self.calendar.next_workday(work_date) },
                work_date,
                paid_seconds_today: 0,
                per_second,
                today: Decimal::ZERO,
                month_to_date: fraction(amount, days_before * per_day, total_seconds),
                amount_available: true,
                is_clock_linked: false,
            };
        }

        let paid = schedule.paid_seconds(t);
        let unpaid_break = schedule.unpaid_break();
        let state = if t < schedule.start {
            WorkState::BeforeWork { seconds_to_start: schedule.start - t }
        } else if t >= schedule.end_offset() {
            WorkState::OffWork
        } else if let Some(b) = unpaid_break.filter(|b| b.contains(&t)) {
            WorkState::LunchBreak { seconds_to_resume: b.end - t }
        } else {
            WorkState::Working { seconds_to_end: schedule.end_offset() - t }
        };
        EarningsSnapshot {
            state,
            work_date,
            paid_seconds_today: paid,
            per_second,
            today: fraction(amount, i64::from(paid), total_seconds),
            month_to_date: fraction(amount, days_before * per_day + i64::from(paid), total_seconds),
            amount_available: true,
            is_clock_linked: false,
        }
    }

    /// 打卡联动的实时金额：今日金额按实际打卡时长累计，封顶为每日带薪时长。
    /// `month_amount` 返回 None 表示该月金额不可用。
    pub fn punched_snapshot(
        &self,
        now: Instant,
        entries: &[ClockEntry],
        time_zone: &TimeZone,
        month_amount: impl Fn(i32, i32) -> Option<Money>,
    ) -> EarningsSnapshot {
        let schedule = &self.schedule;
        let unavailable = |work_date: CivilDate| EarningsSnapshot {
            state: WorkState::ClockAmountUnavailable,
            work_date,
            paid_seconds_today: 0,
            per_second: Decimal::ZERO,
            today: Decimal::ZERO,
            month_to_date: Decimal::ZERO,
            amount_available: false,
            is_clock_linked: true,
        };
        let local = now.local(time_zone).expect("当前时间须在可表示的范围内");
        let today = local.date;
        if !(schedule.has_valid_times() && (1..=86_400).contains(&schedule.paid_seconds_per_day())) {
            return unavailable(today);
        }
        let scheduled = self.snapshot(today, local.second_of_day(), |_, _| Money::ZERO);
        let missed = time_clock::missed_clock_out(entries, schedule, now, time_zone);
        let active = entries.iter().find(|e| {
            e.started_at <= now && e.ended_at.is_none_or(|end| end > now) && missed.as_ref().map(|m| &m.entry) != Some(*e)
        });
        let mut work_date = scheduled.work_date;
        if let Some(active) = active
            && schedule.end_offset() > 86_400
            && active.work_date == today.adding_days(-1)
            && now.since(active.started_at) < 86_400.0
        {
            work_date = active.work_date;
        }
        let workdays = self.calendar.workdays(work_date.year, work_date.month);
        let per_day = i64::from(schedule.paid_seconds_per_day());
        let total_seconds = workdays.len() as i64 * per_day;
        let days_before = workdays.iter().take_while(|d| **d < work_date).count() as i64;
        let Some(amount) = month_amount(work_date.year, work_date.month) else {
            return unavailable(work_date);
        };
        if active.is_some_and(|a| a.work_date != work_date)
            || entries.iter().any(|e| e.ended_at.is_none() && e.started_at > now)
        {
            return unavailable(work_date);
        }
        let money = amount.decimal();
        let per_second = if total_seconds > 0 { money / Decimal::from(total_seconds) } else { Decimal::ZERO };
        let result = |state: WorkState, paid_milliseconds: i64| {
            let total_milliseconds = total_seconds * 1000;
            EarningsSnapshot {
                state,
                work_date,
                paid_seconds_today: (paid_milliseconds / 1000) as i32,
                per_second,
                today: fraction(money, paid_milliseconds, total_milliseconds),
                month_to_date: fraction(money, days_before * per_day * 1000 + paid_milliseconds, total_milliseconds),
                amount_available: true,
                is_clock_linked: true,
            }
        };
        let day_type = self.calendar.day_type(work_date);
        if !day_type.is_workday() {
            return result(WorkState::RestDay { day_type, next_workday: self.calendar.next_workday(work_date) }, 0);
        }
        let Some(entry) = entries.iter().find(|e| e.work_date == work_date && e.started_at <= now) else {
            return result(WorkState::WaitingForClockIn, 0);
        };
        if entry.started_at.local(time_zone).map(|l| l.date) != Some(work_date) {
            return unavailable(work_date);
        }
        if entry.ended_at.is_some_and(|end| end <= now) {
            return result(WorkState::ClockedOut, per_day * 1000);
        }
        let instant = |offset: i32| -> Option<Instant> {
            let date = work_date.adding_days(offset / 86_400);
            let second = offset % 86_400;
            let time = format!("{:02}:{:02}:{:02}", second / 3600, second % 3600 / 60, second % 60);
            time_clock::parse_local(date, &time, time_zone).ok()
        };
        let Some(planned_end) = instant(schedule.end_offset()) else {
            return unavailable(work_date);
        };
        let effective_end = now.min(planned_end);
        let mut elapsed = effective_end.since(entry.started_at).max(0.0);
        let mut break_end: Option<Instant> = None;
        if let Some(unpaid) = schedule.unpaid_break() {
            let (Some(start), Some(end)) = (instant(unpaid.start), instant(unpaid.end)) else {
                return unavailable(work_date);
            };
            elapsed -= effective_end.min(end).since(entry.started_at.max(start)).max(0.0);
            if now >= start && now < end {
                break_end = Some(end);
            }
        }
        let paid = ((per_day as f64).min(elapsed.max(0.0)) * 1000.0) as i64;
        if now >= planned_end || paid >= per_day * 1000 {
            return result(WorkState::WaitingForClockOut, paid);
        }
        if let Some(break_end) = break_end {
            let seconds_to_resume = (break_end.since(now).ceil() as i32).max(0);
            return result(WorkState::LunchBreak { seconds_to_resume }, paid);
        }
        let seconds_to_end = (planned_end.since(now).ceil() as i32).max(0);
        result(WorkState::ClockedIn { seconds_to_end }, paid)
    }
}

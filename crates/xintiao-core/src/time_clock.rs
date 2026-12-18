//! 打卡记录：上下班打卡、补录、撤销，以及由打卡推算加班。
//! 所有涉及「本地日期」的函数都显式传入时区。

use jiff::civil::date;
use jiff::tz::{AmbiguousOffset, TimeZone};
use serde::{Deserialize, Serialize};

use crate::civil_date::CivilDate;
use crate::earnings_clock::WorkSchedule;
use crate::error::{ProjectionError, Result};
use crate::instant::Instant;
use crate::money::Money;
use crate::overtime::{OvertimeEntry, OvertimeKind, OvertimeRules};
use crate::user_profile::UserProfile;
use crate::work_calendar::{DayType, Holidays, WorkCalendar};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockEntry {
    pub work_date: CivilDate,
    pub started_at: Instant,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Instant>,
}

impl ClockEntry {
    pub fn duration(&self) -> Option<f64> {
        self.ended_at.map(|end| end.since(self.started_at))
    }

    /// 截至 now 已打卡的秒数；记录与 now 矛盾（尚未开始、结束晚于 now）时为 None。
    pub fn elapsed(&self, now: Instant) -> Option<f64> {
        if !(now.is_finite() && self.started_at.is_finite() && self.started_at <= now) {
            return None;
        }
        if let Some(end) = self.ended_at
            && !(end.is_finite() && end > self.started_at && end <= now)
        {
            return None;
        }
        let seconds = self.ended_at.unwrap_or(now).since(self.started_at);
        (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClockAction {
    ClockIn,
    ClockOut,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockUndo {
    pub action: ClockAction,
    pub entry: ClockEntry,
    pub recorded_at: Instant,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_overtime: Option<OvertimeEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissedClockOut {
    pub entry: ClockEntry,
    pub suggested_end: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockOvertimeSuggestion {
    pub minutes: i32,
    pub kind: OvertimeKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveOvertimeEstimate {
    pub entry: OvertimeEntry,
    pub paid_minutes: i32,
    pub fee: Money,
}

fn local_date(instant: Instant, tz: &TimeZone) -> Option<CivilDate> {
    instant.local(tz).map(|l| l.date).filter(|d| (1..=9999).contains(&d.year))
}

fn clock_entries(profile: &UserProfile) -> &[ClockEntry] {
    profile.clock_entries.as_deref().unwrap_or(&[])
}

fn has_overtime_on(profile: &UserProfile, date: CivilDate) -> bool {
    profile.overtime_entries.iter().flatten().any(|e| e.date == date)
}

fn end_time_text(schedule: &WorkSchedule) -> String {
    format!("{:02}:{:02}:{:02}", schedule.end / 3600, schedule.end % 3600 / 60, schedule.end % 60)
}

const HOLIDAYS_MISSING: &str = "该年节假日未收录，请在日历核对并手动记录加班";

/// 当天第一次解锁屏幕时自动打上班卡。未开启、当天已打过或已有记录时返回 None。
pub fn clock_in_on_unlock(profile: &UserProfile, now: Instant, tz: &TimeZone) -> Result<Option<UserProfile>> {
    if !(profile.clock_recording_enabled == Some(true) && profile.clock_unlock_enabled == Some(true)) {
        return Ok(None);
    }
    let date = local_date(now, tz).ok_or_else(|| ProjectionError::invalid("打卡时间不正确"))?;
    if profile.last_unlock_clock_in_date == Some(date) || clock_entries(profile).iter().any(|e| e.work_date == date) {
        return Ok(None);
    }
    let mut updated = clock_in(profile, now, tz)?;
    updated.last_unlock_clock_in_date = Some(date);
    Ok(Some(updated))
}

/// 尚未下班时，按「现在下班」估算的加班。`holidays` 为 None 表示该年节假日未收录。
pub fn live_overtime(
    profile: &UserProfile,
    now: Instant,
    holidays: Option<&Holidays>,
    tz: &TimeZone,
) -> Result<Option<LiveOvertimeEstimate>> {
    if !(profile.clock_recording_enabled == Some(true) && now.is_finite()) {
        return Ok(None);
    }
    let open: Vec<&ClockEntry> = clock_entries(profile).iter().filter(|e| e.ended_at.is_none()).collect();
    let [active] = open[..] else { return Ok(None) };
    if active.started_at >= now {
        return Ok(None);
    }
    let date = active.work_date;
    if has_overtime_on(profile, date) {
        return Ok(None);
    }
    if profile.follows_holidays && holidays.is_none() {
        return Err(ProjectionError::invalid(HOLIDAYS_MISSING));
    }
    let ended = ClockEntry { ended_at: Some(now), ..*active };
    let calendar = profile.work_calendar(holidays.cloned().unwrap_or_default());
    let Some(suggestion) = overtime_suggestion(&ended, &profile.schedule, &calendar, tz)? else {
        return Ok(None);
    };
    let entry = OvertimeEntry { clock_derived: Some(true), ..OvertimeEntry::new(date, suggestion.minutes, suggestion.kind) };
    let used: i32 = profile
        .overtime_results()?
        .iter()
        .filter(|r| r.entry.date.year == date.year && r.entry.date.month == date.month && r.entry.date < date)
        .map(|r| r.paid_minutes)
        .sum();
    let rules = profile.overtime_rules.clone().unwrap_or_else(OvertimeRules::standard);
    let remaining = rules.monthly_cap_minutes.map(|cap| (cap - used).max(0));
    let result = entry.calculate(profile.salary_on(date), &rules, remaining)?;
    Ok(Some(LiveOvertimeEstimate { entry, paid_minutes: result.paid_minutes, fee: result.fee }))
}

/// 下班打卡后按打卡时间自动生成加班记录。未开启或当天已有加班记录时原样返回。
pub fn record_automatic_overtime(
    profile: &UserProfile,
    holidays: Option<&Holidays>,
    tz: &TimeZone,
) -> Result<UserProfile> {
    if !(profile.clock_recording_enabled == Some(true) && profile.clock_auto_overtime_enabled == Some(true)) {
        return Ok(profile.clone());
    }
    let undo = profile
        .clock_undo
        .as_ref()
        .filter(|undo| {
            let same_day: Vec<&ClockEntry> =
                clock_entries(profile).iter().filter(|e| e.work_date == undo.entry.work_date).collect();
            undo.action == ClockAction::ClockOut
                && undo.entry.ended_at == Some(undo.recorded_at)
                && same_day == [&undo.entry]
        })
        .ok_or_else(|| ProjectionError::invalid("下班打卡记录已变化，无法自动记录加班"))?;
    let date = undo.entry.work_date;
    if has_overtime_on(profile, date) {
        return Ok(profile.clone());
    }
    if profile.follows_holidays && holidays.is_none() {
        return Err(ProjectionError::invalid(HOLIDAYS_MISSING));
    }
    let calendar = profile.work_calendar(holidays.cloned().unwrap_or_default());
    let Some(suggestion) = overtime_suggestion(&undo.entry, &profile.schedule, &calendar, tz)? else {
        return Ok(profile.clone());
    };
    let overtime =
        OvertimeEntry { clock_derived: Some(true), ..OvertimeEntry::new(date, suggestion.minutes, suggestion.kind) };
    let mut updated = profile.clone();
    updated.overtime_entries.get_or_insert_default().push(overtime.clone());
    updated.overtime_results()?;
    updated.clock_undo = Some(ClockUndo { generated_overtime: Some(overtime), ..undo.clone() });
    Ok(updated)
}

/// 某天已结束的打卡可以推算出的加班；当天已有加班记录或没有完整打卡时为 None。
pub fn available_overtime_suggestion(
    profile: &UserProfile,
    date: CivilDate,
    holidays: &Holidays,
    tz: &TimeZone,
) -> Result<Option<ClockOvertimeSuggestion>> {
    if has_overtime_on(profile, date) {
        return Ok(None);
    }
    let entries: Vec<&ClockEntry> = clock_entries(profile).iter().filter(|e| e.work_date == date).collect();
    if entries.len() > 1 {
        return Err(ProjectionError::invalid("当天有多条打卡记录，请先核对"));
    }
    let Some(entry) = entries.first().filter(|e| e.ended_at.is_some()) else {
        return Ok(None);
    };
    overtime_suggestion(entry, &profile.schedule, &profile.work_calendar(holidays.clone()), tz)
}

/// 工作日从计划下班时间起算，休息日和法定休假日从上班打卡起算；不足一分钟时为 None。
pub fn overtime_suggestion(
    entry: &ClockEntry,
    schedule: &WorkSchedule,
    work_calendar: &WorkCalendar,
    tz: &TimeZone,
) -> Result<Option<ClockOvertimeSuggestion>> {
    let end = entry
        .ended_at
        .filter(|end| {
            entry.started_at.is_finite() && end.is_finite() && *end > entry.started_at && entry.work_date.is_valid()
        })
        .ok_or_else(|| ProjectionError::invalid("请先确认有效的上、下班打卡时间"))?;
    if entry.started_at.local(tz).map(|l| l.date) != Some(entry.work_date) {
        return Err(ProjectionError::invalid("上班打卡日期与当前时区不符，请核对打卡记录"));
    }
    let (kind, overtime_start) = match work_calendar.day_type(entry.work_date) {
        DayType::RestDay | DayType::AdjustedRest => (OvertimeKind::RestDay, entry.started_at),
        DayType::StatutoryHoliday => (OvertimeKind::StatutoryHoliday, entry.started_at),
        DayType::Workday | DayType::MakeupWorkday => {
            let last_day = entry.work_date == CivilDate::new(9999, 12, 31);
            let valid = schedule.has_valid_times()
                && (1..=86_400).contains(&schedule.paid_seconds_per_day())
                && !(last_day && schedule.end_offset() >= 86_400);
            if !valid {
                return Err(ProjectionError::invalid("工作时间设置无效，无法估算加班"));
            }
            let end_date =
                if schedule.end_offset() >= 86_400 { entry.work_date.adding_days(1) } else { entry.work_date };
            let planned_end = parse_local(end_date, &end_time_text(schedule), tz)?;
            (OvertimeKind::Weekday, entry.started_at.max(planned_end))
        }
    };
    let seconds = end.since(overtime_start);
    if seconds < 60.0 {
        return Ok(None);
    }
    if seconds >= 1_441.0 * 60.0 {
        return Err(ProjectionError::invalid("打卡推算的加班时长超过 24 小时，请核对后手动记录"));
    }
    Ok(Some(ClockOvertimeSuggestion { minutes: (seconds / 60.0) as i32, kind }))
}

/// 前一个工作日忘了打下班卡：唯一一条未结束的记录，且已过它的计划下班时间。
pub fn missed_clock_out(
    entries: &[ClockEntry],
    schedule: &WorkSchedule,
    now: Instant,
    tz: &TimeZone,
) -> Option<MissedClockOut> {
    let open: Vec<&ClockEntry> = entries.iter().filter(|e| e.ended_at.is_none()).collect();
    let [entry] = open[..] else { return None };
    if !(now.is_finite()
        && entry.started_at.is_finite()
        && entry.started_at <= now
        && schedule.has_valid_times()
        && entry.work_date.is_valid())
    {
        return None;
    }
    let local = now.local(tz)?;
    let today = local.date;
    if today <= entry.work_date {
        return None;
    }
    let end_date = if schedule.end_offset() >= 86_400 { entry.work_date.adding_days(1) } else { entry.work_date };
    if !(today > end_date || (today == end_date && local.second_of_day() >= schedule.end)) {
        return None;
    }
    let suggested_end = parse_local(end_date, &end_time_text(schedule), tz)
        .ok()
        .filter(|end| *end > entry.started_at && *end <= now);
    Some(MissedClockOut { entry: *entry, suggested_end })
}

/// 最近一次打卡在 60 秒内且记录未被改动时，可以撤销。
pub fn undo_candidate(profile: &UserProfile, now: Instant) -> Option<&ClockUndo> {
    let undo = profile.clock_undo.as_ref()?;
    if !(now.is_finite() && undo.recorded_at.is_finite()) {
        return None;
    }
    let age = now.since(undo.recorded_at);
    if !(0.0..60.0).contains(&age) {
        return None;
    }
    let entries = clock_entries(profile);
    let matching: Vec<&ClockEntry> = entries.iter().filter(|e| e.work_date == undo.entry.work_date).collect();
    if matching != [&undo.entry] {
        return None;
    }
    let valid = match undo.action {
        ClockAction::ClockIn => undo.entry.ended_at.is_none() && undo.entry.started_at == undo.recorded_at,
        ClockAction::ClockOut => {
            undo.entry.ended_at == Some(undo.recorded_at)
                && undo.entry.started_at < undo.recorded_at
                && !entries.iter().any(|e| {
                    e.work_date != undo.entry.work_date && e.ended_at.is_none_or(|end| end > undo.entry.started_at)
                })
        }
    };
    valid.then_some(undo)
}

pub fn undo(profile: &UserProfile, now: Instant) -> Result<UserProfile> {
    let candidate =
        undo_candidate(profile, now).ok_or_else(|| ProjectionError::invalid("撤销已失效或打卡记录已变化"))?;
    let mut updated = profile.clone();
    let mut entries = clock_entries(profile).to_vec();
    let index = entries
        .iter()
        .position(|e| *e == candidate.entry)
        .ok_or_else(|| ProjectionError::invalid("找不到要撤销的打卡记录"))?;
    match candidate.action {
        ClockAction::ClockIn => {
            entries.remove(index);
        }
        ClockAction::ClockOut => {
            entries[index].ended_at = None;
            if let Some(generated) = &candidate.generated_overtime
                && let Some(overtime) = updated.overtime_entries.as_mut()
            {
                let matching: Vec<&OvertimeEntry> = overtime.iter().filter(|e| e.id == generated.id).collect();
                if matching == [generated] {
                    overtime.retain(|e| e.id != generated.id);
                }
            }
        }
    }
    updated.clock_entries = Some(entries);
    updated.clock_undo = None;
    Ok(updated)
}

/// 把本地日期和 "HH:mm" 或 "HH:mm:ss" 换成时刻。因夏令时切换而不存在或重复的本地时间会报错。
pub fn parse_local(civil: CivilDate, time: &str, tz: &TimeZone) -> Result<Instant> {
    let parts: Vec<&str> = time.split(':').collect();
    let well_formed = (parts.len() == 2 || parts.len() == 3)
        && parts.iter().all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit()));
    let fields = well_formed.then(|| (parts[0].parse::<i8>().ok(), parts[1].parse::<i8>().ok()));
    let Some((Some(hour), Some(minute))) = fields.filter(|_| civil.is_valid()) else {
        return Err(ProjectionError::invalid("请输入有效日期和时间（HH:mm 或 HH:mm:ss）"));
    };
    if hour >= 24 || minute >= 60 {
        return Err(ProjectionError::invalid("请输入有效日期和时间（HH:mm 或 HH:mm:ss）"));
    }
    let second: i8 = if parts.len() == 3 { parts[2].parse().unwrap_or(60) } else { 0 };
    if second >= 60 {
        return Err(ProjectionError::invalid("请输入有效时间（HH:mm 或 HH:mm:ss）"));
    }
    let datetime = date(civil.year as i16, civil.month as i8, civil.day as i8).at(hour, minute, second, 0);
    let ambiguous = tz.to_ambiguous_timestamp(datetime);
    match ambiguous.offset() {
        AmbiguousOffset::Unambiguous { .. } => ambiguous
            .unambiguous()
            .map(Instant::from_timestamp)
            .map_err(|_| ProjectionError::invalid("该本地时间不存在，请检查日期、时间和时区")),
        AmbiguousOffset::Gap { .. } => Err(ProjectionError::invalid("该本地时间不存在，请检查日期、时间和时区")),
        AmbiguousOffset::Fold { .. } => {
            Err(ProjectionError::invalid("该本地时间因时钟调整而重复，请选择不重复的时间"))
        }
    }
}

/// 补录或修改某天的打卡。`expected` 是打开编辑界面时看到的记录，用来发现期间的并发改动。
pub fn save(
    profile: &UserProfile,
    date: CivilDate,
    started_at: Instant,
    ended_at: Option<Instant>,
    expected: Option<&ClockEntry>,
    now: Instant,
    tz: &TimeZone,
) -> Result<UserProfile> {
    let entries = clock_entries(profile);
    let matching: Vec<&ClockEntry> = entries.iter().filter(|e| e.work_date == date).collect();
    if matching.len() > 1 || matching.first().copied() != expected {
        return Err(ProjectionError::invalid("打卡记录已变化，请关闭并重新打开"));
    }
    if !(now.is_finite() && started_at.is_finite() && started_at <= now && date.is_valid()) {
        return Err(ProjectionError::invalid("上班时间无效或晚于当前时间"));
    }
    let same_date = started_at.local(tz).map(|l| l.date) == Some(date);
    if !(same_date || expected.map(|e| e.started_at) == Some(started_at)) {
        return Err(ProjectionError::invalid("上班日期须与所选日期一致"));
    }
    if expected.is_none() && ended_at.is_none() {
        return Err(ProjectionError::invalid("补录时须填写下班时间"));
    }
    if expected.is_some_and(|e| e.ended_at.is_some()) && ended_at.is_none() {
        return Err(ProjectionError::invalid("已结束的记录不能重新设为进行中"));
    }
    if let Some(end) = ended_at
        && !(end.is_finite() && end > started_at && end <= now)
    {
        return Err(ProjectionError::invalid("下班时间须晚于上班时间且不晚于当前时间"));
    }
    for entry in entries.iter().filter(|e| e.work_date != date) {
        if ended_at.is_none_or(|end| entry.started_at < end) && entry.ended_at.is_none_or(|end| started_at < end) {
            return Err(ProjectionError::invalid(format!("打卡时间与 {} 的记录重叠", entry.work_date)));
        }
    }
    let mut updated = profile.clone();
    let mut kept: Vec<ClockEntry> = entries.iter().copied().filter(|e| e.work_date != date).collect();
    kept.push(ClockEntry { work_date: date, started_at, ended_at });
    updated.clock_entries = Some(kept);
    if updated.clock_undo.as_ref().is_some_and(|u| u.entry.work_date == date) {
        updated.clock_undo = None;
    }
    Ok(updated)
}

pub fn clock_in(profile: &UserProfile, now: Instant, tz: &TimeZone) -> Result<UserProfile> {
    let entries = clock_entries(profile);
    if entries.iter().any(|e| e.ended_at.is_none()) {
        return Err(ProjectionError::invalid("已有未结束的打卡，请先记录下班"));
    }
    if entries.iter().any(|e| e.ended_at.is_some_and(|end| end > now)) {
        return Err(ProjectionError::invalid("当前时间早于已有打卡的结束时间，请检查系统时间"));
    }
    let date = local_date(now, tz).ok_or_else(|| ProjectionError::invalid("打卡时间不正确"))?;
    if entries.iter().any(|e| e.work_date == date) {
        return Err(ProjectionError::invalid("当天已有打卡记录，每天只能记录一次"));
    }
    let mut updated = profile.clone();
    let entry = ClockEntry { work_date: date, started_at: now, ended_at: None };
    updated.clock_entries.get_or_insert_default().push(entry);
    updated.clock_undo =
        Some(ClockUndo { action: ClockAction::ClockIn, entry, recorded_at: now, generated_overtime: None });
    Ok(updated)
}

pub fn clock_out(profile: &UserProfile, now: Instant) -> Result<UserProfile> {
    let mut entries = clock_entries(profile).to_vec();
    let open: Vec<usize> = (0..entries.len()).filter(|i| entries[*i].ended_at.is_none()).collect();
    let [index] = open[..] else {
        return Err(ProjectionError::invalid(if open.is_empty() {
            "没有未结束的打卡"
        } else {
            "存在多条未结束的打卡，无法记录下班"
        }));
    };
    if !(now.is_finite() && now > entries[index].started_at) {
        return Err(ProjectionError::invalid("下班时间必须晚于上班时间，请检查系统时间"));
    }
    entries[index].ended_at = Some(now);
    let entry = entries[index];
    let mut updated = profile.clone();
    updated.clock_entries = Some(entries);
    updated.clock_undo =
        Some(ClockUndo { action: ClockAction::ClockOut, entry, recorded_at: now, generated_overtime: None });
    Ok(updated)
}

pub fn remove(profile: &UserProfile, date: CivilDate) -> Result<UserProfile> {
    let entries = clock_entries(profile);
    if entries.iter().filter(|e| e.work_date == date).count() != 1 {
        return Err(ProjectionError::invalid("找不到唯一的打卡记录，无法删除"));
    }
    let mut updated = profile.clone();
    updated.clock_entries = Some(entries.iter().copied().filter(|e| e.work_date != date).collect());
    if updated.clock_undo.as_ref().is_some_and(|u| u.entry.work_date == date) {
        updated.clock_undo = None;
    }
    Ok(updated)
}

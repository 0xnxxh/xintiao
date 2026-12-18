use jiff::civil::date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::civil_date::CivilDate;
use crate::error::{ProjectionError, Result};
use crate::instant::Instant;
use crate::work_calendar::WorkCalendar;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaydayAdjustment {
    #[default]
    None,
    PreviousWorkday,
    NextWorkday,
}

impl PaydayAdjustment {
    pub const ALL: [PaydayAdjustment; 3] =
        [PaydayAdjustment::None, PaydayAdjustment::PreviousWorkday, PaydayAdjustment::NextWorkday];
}

/// 某年某月的实际发薪日：名义日期不存在时取月末，再按调整方式顺延或提前到工作日。
pub fn payday_date(
    year: i32,
    month: i32,
    day: i32,
    adjustment: PaydayAdjustment,
    calendar: &WorkCalendar,
) -> Result<CivilDate> {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(ProjectionError::invalid("发薪日不正确"));
    }
    let nominal = CivilDate::new(year, month, day.min(CivilDate::days_in_month(year, month)));
    if adjustment == PaydayAdjustment::None {
        return Ok(nominal);
    }
    let direction = if adjustment == PaydayAdjustment::PreviousWorkday { -1 } else { 1 };
    for offset in 0..=366 {
        let candidate = nominal.adding_days(offset * direction);
        if !(1..=9999).contains(&candidate.year) {
            break;
        }
        if calendar.is_workday(candidate) {
            return Ok(candidate);
        }
    }
    Err(ProjectionError::invalid("发薪日前后一年内没有找到工作日，请检查工作制和单日安排"))
}

/// now 之后的 count 个发薪日提醒时刻（当地 9:00），按时间先后排列。
pub fn payday_reminder_dates(
    payday: i32,
    now: Instant,
    time_zone: &TimeZone,
    count: usize,
    adjustment: PaydayAdjustment,
    work_calendar: &WorkCalendar,
) -> Result<Vec<Instant>> {
    if !(1..=31).contains(&payday) || !(1..=36).contains(&count) {
        return Err(ProjectionError::invalid("发薪日或提醒数量不正确"));
    }
    let current = now
        .local(time_zone)
        .filter(|local| (1..=9999).contains(&local.date.year))
        .ok_or_else(|| ProjectionError::invalid("无法计算发薪日提醒"))?;
    let current_month_index = current.date.year * 12 + current.date.month - 1;
    let mut result: Vec<Instant> = Vec::new();
    for month_index in 12.max(current_month_index - 12)..=(current_month_index + count as i32 + 12) {
        let year = month_index / 12;
        let month = month_index % 12 + 1;
        if year > 9999 {
            break;
        }
        let workday = payday_date(year, month, payday, adjustment, work_calendar)?;
        let instant = date(workday.year as i16, workday.month as i8, workday.day as i8)
            .at(9, 0, 0, 0)
            .to_zoned_datetime(time_zone.clone())
            .ok()
            .filter(|zoned| i32::from(zoned.day()) == workday.day)
            .map(|zoned| Instant::from_timestamp(zoned.timestamp()))
            .ok_or_else(|| ProjectionError::invalid("无法计算发薪日提醒时间"))?;
        if instant > now {
            result.push(instant);
        }
    }
    if result.len() < count {
        return Err(ProjectionError::invalid("发薪日提醒超出支持的年份"));
    }
    result.sort_by(|a, b| a.partial_cmp(b).expect("时刻均为有限数"));
    result.truncate(count);
    Ok(result)
}

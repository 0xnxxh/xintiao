use serde::{Deserialize, Serialize};
use xintiao_core::city_policy::CityPolicy;
use xintiao_core::leave::{CustomLeaveType, DayDivisor, LeaveBatch, LeaveBatchRequest, LeaveDuration, LeaveEntry, LeaveKind, LeaveRules, SickPayMinimum};
use xintiao_core::overtime::{OvertimeEntry, OvertimeKind, OvertimeRules};
use xintiao_core::user_profile::UserProfile;
use xintiao_core::work_calendar::{DayType, HolidayKind, HolidaysByYear};
use xintiao_core::{CivilDate, Money, Rate};

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CalendarAction {
    Workday { works: Option<bool> },
    Trip { enabled: bool },
    Leave {
        kind: LeaveKind,
        custom_type_id: Option<String>,
        duration: LeaveDuration,
        payment_rate: Rate,
        include_rest_days: bool,
        accept_missing_holidays: bool,
        sick_leave_start: Option<CivilDate>,
        expected_sick_preview: Option<SickPreview>,
    },
    Overtime {
        minutes: i32,
        paid_next_month: bool,
        accept_missing_holidays: bool,
        kind: Option<OvertimeKind>,
        #[serde(default)]
        is_compensated: bool,
        base_override: Option<Money>,
        multiplier: Option<Rate>,
    },
    EditLeave { expected: LeaveEntry, updated: LeaveEntry, expected_sick_preview: Option<SickPreview> },
    EditOvertime { expected: OvertimeEntry, updated: OvertimeEntry },
    CreateLeaveType { name: String, payment_rate: Rate },
    EditLeaveType { expected: CustomLeaveType, updated: CustomLeaveType },
    RemoveLeaveType { expected: CustomLeaveType },
    SetLeaveRules { expected: Option<LeaveRules>, updated: LeaveRules, accept_missing_holidays: bool },
    SetOvertimeRules { expected: Option<OvertimeRules>, updated: OvertimeRules },
    RemoveLeave { expected: LeaveEntry },
    RemoveOvertime { expected: OvertimeEntry },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SickPreviewRequest {
    pub start: CivilDate,
    pub end: CivilDate,
    pub duration: LeaveDuration,
    pub payment_rate: Rate,
    pub include_rest_days: bool,
    pub sick_leave_start: Option<CivilDate>,
    pub expected_entry: Option<LeaveEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SickPreviewDay {
    pub date: CivilDate,
    pub payment_rate: Rate,
    pub salary: Money,
    pub estimated_monthly_pay: Money,
    pub floor_above_salary: bool,
    pub guidance: Option<SickPayMinimum>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SickPreview {
    pub days: Vec<SickPreviewDay>,
    pub skipped_dates: Vec<CivilDate>,
    pub missing_holiday_years: Vec<i32>,
}

pub fn sick_preview(
    profile: &UserProfile,
    city: &CityPolicy,
    request: &SickPreviewRequest,
    holidays: &HolidaysByYear,
) -> Result<SickPreview, String> {
    if city.id != profile.city_id {
        return Err("城市已变化，请重新预览。".into());
    }
    let mut preview_profile = profile.clone();
    if let Some(expected) = &request.expected_entry {
        let entries = preview_profile.leave_entries.as_mut().ok_or("请假记录已变化，请重新打开。")?;
        let position = entries.iter().position(|entry| entry == expected).ok_or("请假记录已变化，请重新打开。")?;
        entries.remove(position);
    }
    let batch = LeaveBatch::prepare(&preview_profile, &LeaveBatchRequest {
        start: request.start, end: request.end, kind: LeaveKind::Sick,
        duration: request.duration, payment_rate: request.payment_rate,
        include_rest_days: request.include_rest_days, custom_type: None,
        sick_leave_start: request.sick_leave_start, minimum_sick_pay_city: None,
    }, holidays).map_err(|error| error.to_string())?;
    let days = batch.entries.iter().map(|entry| {
        let salary = profile.salary_on(entry.date);
        let guidance = SickPayMinimum::assess(city, entry.date, salary, entry.payment_rate)
            .map_err(|error| error.to_string())?;
        Ok(SickPreviewDay {
            date: entry.date,
            payment_rate: entry.payment_rate,
            salary,
            estimated_monthly_pay: salary.times(entry.payment_rate.value),
            floor_above_salary: guidance.as_ref().is_some_and(|item| item.monthly_floor > salary),
            guidance,
        })
    }).collect::<Result<Vec<_>, String>>()?;
    Ok(SickPreview { days, skipped_dates: batch.skipped_dates, missing_holiday_years: batch.missing_holiday_years })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDay {
    pub date: CivilDate,
    pub day_type: DayType,
    pub overridden: bool,
    pub trip: bool,
    pub leave: bool,
    pub overtime: bool,
    pub clock: bool,
}

pub fn days(profile: &UserProfile, year: i32, month: i32, holidays: &HolidaysByYear) -> Result<Vec<CalendarDay>, String> {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return Err("日历月份无效。".into());
    }
    let calendar = profile.work_calendar(holidays.get(&year).cloned().unwrap_or_default());
    Ok((1..=CivilDate::days_in_month(year, month)).map(|day| {
        let date = CivilDate::new(year, month, day);
        CalendarDay {
            date,
            day_type: calendar.day_type(date),
            overridden: profile.day_overrides.contains_key(&date),
            trip: profile.business_trip_dates.as_ref().is_some_and(|dates| dates.contains(&date)),
            leave: profile.leave_entries.iter().flatten().any(|entry| entry.date == date),
            overtime: profile.overtime_entries.iter().flatten().any(|entry| entry.date == date),
            clock: profile.clock_entries.iter().flatten().any(|entry| entry.work_date == date),
        }
    }).collect())
}

#[cfg(test)]
pub(crate) fn apply(
    profile: &UserProfile,
    start: CivilDate,
    end: CivilDate,
    action: CalendarAction,
    holidays: &HolidaysByYear,
) -> Result<(UserProfile, String), String> {
    apply_with_city(profile, start, end, action, holidays, None)
}

pub fn apply_with_city(
    profile: &UserProfile,
    start: CivilDate,
    end: CivilDate,
    action: CalendarAction,
    holidays: &HolidaysByYear,
    city: Option<&CityPolicy>,
) -> Result<(UserProfile, String), String> {
    if !(start.is_valid() && end.is_valid() && start <= end) {
        return Err("请选择有效的日期范围。".into());
    }
    let length = end.day_number() - start.day_number() + 1;
    if length > 366 {
        return Err("日期范围不能超过 366 天。".into());
    }
    let mut updated = profile.clone();
    let mut notice = "已保存。".to_string();
    match action {
        CalendarAction::Workday { works } => {
            for offset in 0..length {
                let date = start.adding_days(offset);
                if let Some(works) = works {
                    updated.day_overrides.insert(date, works);
                } else {
                    updated.day_overrides.remove(&date);
                }
            }
        }
        CalendarAction::Trip { enabled } => {
            let trips = updated.business_trip_dates.get_or_insert_default();
            for offset in 0..length {
                let date = start.adding_days(offset);
                if enabled { trips.insert(date); } else { trips.remove(&date); }
            }
            if trips.is_empty() { updated.business_trip_dates = None; }
        }
        CalendarAction::Leave { kind, custom_type_id, duration, payment_rate, include_rest_days, accept_missing_holidays, sick_leave_start, expected_sick_preview } => {
            let minimum_city = if let Some(expected) = expected_sick_preview {
                if kind != LeaveKind::Sick {
                    return Err("病假参考下限仅适用于病假。".into());
                }
                let city = city.ok_or("无法读取当前城市的最低工资政策。")?;
                let request = SickPreviewRequest { start, end, duration, payment_rate, include_rest_days, sick_leave_start, expected_entry: None };
                if sick_preview(profile, city, &request, holidays)? != expected {
                    return Err("病假预览已变化，请重新核对后确认。".into());
                }
                Some(city)
            } else {
                None
            };
            let custom_type = match custom_type_id {
                Some(id) => Some(profile.custom_leave_types.iter().flatten()
                    .find(|leave_type| leave_type.id.to_string() == id)
                    .ok_or("自定义请假类型已变化，请重新选择。")?),
                None => None,
            };
            let batch = LeaveBatch::prepare(profile, &LeaveBatchRequest {
                start, end, kind, duration, payment_rate, include_rest_days,
                custom_type, sick_leave_start, minimum_sick_pay_city: minimum_city,
            }, holidays).map_err(|error| error.to_string())?;
            if !batch.missing_holiday_years.is_empty() && !accept_missing_holidays {
                return Err(format!("{} 年节假日未收录，请核对后确认按工作制估算。",
                    batch.missing_holiday_years.iter().map(i32::to_string).collect::<Vec<_>>().join("、")));
            }
            notice = format!("已记录 {} 天，跳过 {} 天。", batch.entries.len(), batch.skipped_dates.len());
            updated.leave_entries.get_or_insert_default().extend(batch.entries);
        }
        CalendarAction::Overtime { minutes, paid_next_month, accept_missing_holidays, kind, is_compensated, base_override, multiplier } => {
            let missing: Vec<_> = (start.year..=end.year).filter(|year| !holidays.contains_key(year)).collect();
            if kind.is_none() && !missing.is_empty() && !accept_missing_holidays {
                return Err(format!("{} 年节假日未收录，无法自动判断加班类型；请核对后确认按工作制估算。",
                    missing.iter().map(i32::to_string).collect::<Vec<_>>().join("、")));
            }
            if is_compensated && kind != Some(OvertimeKind::RestDay) {
                return Err("调休仅适用于手动选择的休息日加班。".into());
            }
            let entries = updated.overtime_entries.get_or_insert_default();
            let mut skipped = 0;
            for offset in 0..length {
                let date = start.adding_days(offset);
                if entries.iter().any(|entry| entry.date == date) {
                    skipped += 1;
                    continue;
                }
                let year_holidays = holidays.get(&date.year).cloned().unwrap_or_default();
                let calendar = profile.work_calendar(year_holidays.clone());
                let selected_kind = if year_holidays.get(&date) == Some(&HolidayKind::Statutory) {
                    OvertimeKind::StatutoryHoliday
                } else if calendar.is_workday(date) { OvertimeKind::Weekday } else { OvertimeKind::RestDay };
                let mut entry = OvertimeEntry::new(date, minutes, kind.unwrap_or(selected_kind));
                entry.paid_next_month = paid_next_month;
                entry.is_compensated = is_compensated;
                entry.base_override = base_override;
                entry.multiplier = multiplier;
                entries.push(entry);
            }
            if skipped == length { return Err("所选日期均已有加班记录，未修改。".into()); }
            updated.overtime_results().map_err(|error| error.to_string())?;
            notice = format!("已记录 {} 天，跳过 {} 天已有记录。", length - skipped, skipped);
        }
        CalendarAction::EditLeave { expected, updated: mut entry, expected_sick_preview } => {
            if entry.id != expected.id || entry.date != expected.date || start != entry.date || end != entry.date {
                return Err("编辑请假时不能修改日期或记录标识。".into());
            }
            if let Some(preview) = expected_sick_preview {
                if entry.kind != LeaveKind::Sick {
                    return Err("病假参考下限仅适用于病假。".into());
                }
                let city = city.ok_or("无法读取当前城市的最低工资政策。")?;
                let request = SickPreviewRequest {
                    start, end, duration: entry.duration, payment_rate: entry.payment_rate,
                    include_rest_days: true, sick_leave_start: None, expected_entry: Some(expected.clone()),
                };
                if sick_preview(profile, city, &request, holidays)? != preview {
                    return Err("病假预览已变化，请重新核对后确认。".into());
                }
                let day = &preview.days[0];
                let guidance = day.guidance.as_ref().ok_or("缺少适用的最低工资数据，无法应用参考下限。")?;
                if day.floor_above_salary {
                    return Err("参考下限高于月薪，无法仅通过减少请假扣款达到下限。".into());
                }
                entry.minimum_sick_monthly_pay = Some(guidance.monthly_floor);
            } else if entry.minimum_sick_monthly_pay.is_some()
                && entry.minimum_sick_monthly_pay != expected.minimum_sick_monthly_pay {
                return Err("病假参考下限已变化，请重新预览。".into());
            }
            let entries = updated.leave_entries.as_mut().ok_or("请假记录已变化，请重新打开。")?;
            let mut matching = entries.iter_mut().filter(|current| current.id == expected.id);
            let current = matching.next().ok_or("请假记录已变化，请重新打开。")?;
            if *current != expected { return Err("请假记录已变化，请重新打开。".into()); }
            *current = entry;
            if matching.next().is_some() { return Err("请假记录标识重复，未修改。".into()); }
            updated.leave_results(holidays).map_err(|error| error.to_string())?;
        }
        CalendarAction::EditOvertime { expected, updated: entry } => {
            if entry.id != expected.id || entry.date != expected.date || start != entry.date || end != entry.date {
                return Err("编辑加班时不能修改日期或记录标识。".into());
            }
            let entries = updated.overtime_entries.as_mut().ok_or("加班记录已变化，请重新打开。")?;
            let mut matching = entries.iter_mut().filter(|current| current.id == expected.id);
            let current = matching.next().ok_or("加班记录已变化，请重新打开。")?;
            if *current != expected { return Err("加班记录已变化，请重新打开。".into()); }
            *current = entry;
            if matching.next().is_some() { return Err("加班记录标识重复，未修改。".into()); }
            updated.overtime_results().map_err(|error| error.to_string())?;
        }
        CalendarAction::CreateLeaveType { name, payment_rate } => {
            let entries = updated.custom_leave_types.get_or_insert_default();
            entries.push(CustomLeaveType::new(name.trim(), payment_rate));
            CustomLeaveType::validate(entries).map_err(|error| error.to_string())?;
        }
        CalendarAction::EditLeaveType { expected, updated: entry } => {
            if entry.id != expected.id { return Err("不能修改请假类型标识。".into()); }
            let entries = updated.custom_leave_types.as_mut().ok_or("请假类型已变化，请重新打开。")?;
            let current = entries.iter_mut().find(|current| current.id == expected.id)
                .ok_or("请假类型已变化，请重新打开。")?;
            if *current != expected { return Err("请假类型已变化，请重新打开。".into()); }
            *current = CustomLeaveType { name: entry.name.trim().to_string(), ..entry };
            CustomLeaveType::validate(entries).map_err(|error| error.to_string())?;
        }
        CalendarAction::RemoveLeaveType { expected } => {
            let entries = updated.custom_leave_types.as_mut().ok_or("请假类型已变化，请重新打开。")?;
            let position = entries.iter().position(|current| *current == expected)
                .ok_or("请假类型已变化，请重新打开。")?;
            entries.remove(position);
            if entries.is_empty() { updated.custom_leave_types = None; }
        }
        CalendarAction::SetLeaveRules { expected, updated: rules, accept_missing_holidays } => {
            if profile.leave_rules != expected { return Err("请假规则已变化，请重新打开。".into()); }
            rules.validate().map_err(|error| error.to_string())?;
            if profile.follows_holidays && rules.day_divisor == DayDivisor::ScheduledWorkdays && !accept_missing_holidays {
                let missing: std::collections::BTreeSet<_> = profile.leave_entries.iter().flatten()
                    .map(|entry| entry.date.year).filter(|year| !holidays.contains_key(year)).collect();
                if !missing.is_empty() {
                    return Err(format!("{} 年节假日未收录，请核对后确认按工作制估算。",
                        missing.iter().map(i32::to_string).collect::<Vec<_>>().join("、")));
                }
            }
            updated.leave_rules = Some(rules);
            updated.leave_results(holidays).map_err(|error| error.to_string())?;
        }
        CalendarAction::SetOvertimeRules { expected, updated: rules } => {
            if profile.overtime_rules != expected { return Err("加班规则已变化，请重新打开。".into()); }
            rules.validate().map_err(|error| error.to_string())?;
            updated.overtime_rules = Some(rules);
            updated.overtime_results().map_err(|error| error.to_string())?;
        }
        CalendarAction::RemoveLeave { expected } => {
            let entries = updated.leave_entries.as_mut().ok_or("请假记录不存在。")?;
            let index = entries.iter().position(|entry| entry == &expected).ok_or("请假记录已变化，请重新选择。")?;
            entries.remove(index);
            if entries.is_empty() { updated.leave_entries = None; }
        }
        CalendarAction::RemoveOvertime { expected } => {
            let entries = updated.overtime_entries.as_mut().ok_or("加班记录不存在。")?;
            let index = entries.iter().position(|entry| entry == &expected).ok_or("加班记录已变化，请重新选择。")?;
            entries.remove(index);
            if entries.is_empty() { updated.overtime_entries = None; }
        }
    }
    Ok((updated, notice))
}

#[cfg(test)]
mod tests {
    use super::*;
    use xintiao_core::leave::{LeaveDuration, LeaveKind};
    use xintiao_core::work_calendar::HolidaysByYear;
    use xintiao_core::{CivilDate, Money, Rate};

    fn date(day: i32) -> CivilDate {
        CivilDate::new(2026, 11, day)
    }

    fn data_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors()
            .map(|path| path.join("data"))
            .find(|path| path.join("cities.json").is_file())
            .expect("workspace data directory")
    }

    #[test]
    fn sick_minimum_preview_uses_each_date_and_requires_current_confirmation() {
        let data = data_dir();
        let store = xintiao_core::policy_store::PolicyStore::new(data, std::env::temp_dir().join("xintiao-no-policy-updates"));
        let city = store.city("beijing").unwrap();
        let mut profile = UserProfile::new("beijing", Money::from_yuan(4000));
        profile.follows_holidays = false;
        let holidays = HolidaysByYear::new();
        let request = SickPreviewRequest {
            start: date(16), end: date(17), duration: LeaveDuration::FullDay,
            payment_rate: Rate::parse("0.4").unwrap(), include_rest_days: true, sick_leave_start: None, expected_entry: None,
        };
        let preview = sick_preview(&profile, &city, &request, &holidays).unwrap();
        let preview: SickPreview = serde_json::from_slice(&serde_json::to_vec(&preview).unwrap()).unwrap();
        assert_eq!(preview.days.len(), 2);
        assert!(preview.days[0].guidance.as_ref().unwrap().below_floor);
        let action = || CalendarAction::Leave {
            kind: LeaveKind::Sick, custom_type_id: None, duration: request.duration,
            payment_rate: request.payment_rate, include_rest_days: true, accept_missing_holidays: false,
            sick_leave_start: None, expected_sick_preview: Some(preview.clone()),
        };
        let (updated, _) = apply_with_city(&profile, date(16), date(17), action(), &holidays, Some(&city)).unwrap();
        let floor = preview.days[0].guidance.as_ref().unwrap().monthly_floor;
        assert_eq!(updated.leave_entries.as_ref().unwrap()[0].minimum_sick_monthly_pay, Some(floor));
        profile.monthly_salary = Money::from_yuan(5000);
        assert!(apply_with_city(&profile, date(16), date(17), action(), &holidays, Some(&city)).is_err());
        assert!(profile.leave_entries.is_none());
    }

    #[test]
    fn sick_minimum_rejects_missing_policy_and_floor_above_salary() {
        let data = data_dir();
        let store = xintiao_core::policy_store::PolicyStore::new(data, std::env::temp_dir().join("xintiao-no-policy-updates"));
        let mut city = store.city("beijing").unwrap();
        let holidays = HolidaysByYear::new();
        let request = SickPreviewRequest {
            start: date(16), end: date(16), duration: LeaveDuration::FullDay,
            payment_rate: Rate::parse("0.4").unwrap(), include_rest_days: true,
            sick_leave_start: None, expected_entry: None,
        };
        let profile = UserProfile::new("beijing", Money::from_yuan(1000));
        let check = |city: &CityPolicy| {
            let preview = sick_preview(&profile, city, &request, &holidays).unwrap();
            let action = CalendarAction::Leave {
                kind: LeaveKind::Sick, custom_type_id: None, duration: request.duration,
                payment_rate: request.payment_rate, include_rest_days: true, accept_missing_holidays: false,
                sick_leave_start: None, expected_sick_preview: Some(preview),
            };
            apply_with_city(&profile, date(16), date(16), action, &holidays, Some(city))
        };
        assert!(check(&city).unwrap_err().contains("高于月薪"));
        city.minimum_wage.clear();
        assert!(check(&city).unwrap_err().contains("缺少适用的最低工资"));
        assert!(profile.leave_entries.is_none());
    }

    #[test]
    fn editing_sick_minimum_requires_preview_and_can_remove_saved_floor() {
        let data = data_dir();
        let store = xintiao_core::policy_store::PolicyStore::new(data, std::env::temp_dir().join("xintiao-no-policy-updates"));
        let city = store.city("beijing").unwrap();
        let mut profile = UserProfile::new("beijing", Money::from_yuan(4000));
        let original = LeaveEntry::new(date(16), LeaveKind::Sick, LeaveDuration::FullDay, Rate::parse("0.4").unwrap());
        profile.leave_entries = Some(vec![original.clone()]);
        let holidays = HolidaysByYear::new();
        let request = SickPreviewRequest {
            start: date(16), end: date(16), duration: original.duration, payment_rate: original.payment_rate,
            include_rest_days: true, sick_leave_start: None, expected_entry: Some(original.clone()),
        };
        let preview = sick_preview(&profile, &city, &request, &holidays).unwrap();
        let (updated, _) = apply_with_city(&profile, date(16), date(16), CalendarAction::EditLeave {
            expected: original.clone(), updated: original.clone(), expected_sick_preview: Some(preview),
        }, &holidays, Some(&city)).unwrap();
        let saved = updated.leave_entries.as_ref().unwrap()[0].clone();
        assert_eq!(saved.minimum_sick_monthly_pay, Some(Money::from_yuan(2032)));
        let mut cleared = saved.clone();
        cleared.minimum_sick_monthly_pay = None;
        let (updated, _) = apply(&updated, date(16), date(16), CalendarAction::EditLeave {
            expected: saved.clone(), updated: cleared.clone(), expected_sick_preview: None,
        }, &holidays).unwrap();
        assert_eq!(updated.leave_entries.as_ref().unwrap()[0], cleared);
        assert!(apply(&updated, date(16), date(16), CalendarAction::EditLeave {
            expected: cleared, updated: saved, expected_sick_preview: None,
        }, &holidays).is_err());
    }

    #[test]
    fn range_actions_preserve_other_records_and_can_be_reversed() {
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let (updated, _) = apply(&profile, date(16), date(18), CalendarAction::Workday { works: Some(false) }, &HolidaysByYear::new()).unwrap();
        assert_eq!(updated.day_overrides.len(), 3);
        let (updated, _) = apply(&updated, date(17), date(18), CalendarAction::Trip { enabled: true }, &HolidaysByYear::new()).unwrap();
        assert_eq!(updated.business_trip_dates.as_ref().unwrap().len(), 2);
        let (updated, _) = apply(&updated, date(16), date(18), CalendarAction::Workday { works: None }, &HolidaysByYear::new()).unwrap();
        assert!(updated.day_overrides.is_empty());
        assert_eq!(updated.business_trip_dates.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn leave_conflicts_do_not_change_profile() {
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let holidays = HolidaysByYear::from([(2026, Default::default())]);
        let action = || CalendarAction::Leave {
            kind: LeaveKind::Personal,
            custom_type_id: None,
            duration: LeaveDuration::FullDay,
            payment_rate: Rate::parse("0").unwrap(),
            include_rest_days: true,
            accept_missing_holidays: false,
            sick_leave_start: None,
            expected_sick_preview: None,
        };
        let (updated, _) = apply(&profile, date(16), date(17), action(), &holidays).unwrap();
        assert_eq!(updated.leave_entries.as_ref().unwrap().len(), 2);
        assert!(apply(&updated, date(17), date(18), action(), &holidays).is_err());
        assert_eq!(updated.leave_entries.as_ref().unwrap().len(), 2);
        assert!(profile.leave_entries.is_none());
    }

    #[test]
    fn missing_holiday_data_requires_confirmation_when_filtering_leave() {
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let action = |accepted| CalendarAction::Leave {
            kind: LeaveKind::Paid,
            custom_type_id: None,
            duration: LeaveDuration::FullDay,
            payment_rate: Rate::parse("1").unwrap(),
            include_rest_days: false,
            accept_missing_holidays: accepted,
            sick_leave_start: None,
            expected_sick_preview: None,
        };
        assert!(apply(&profile, date(16), date(18), action(false), &HolidaysByYear::new()).is_err());
        assert!(apply(&profile, date(16), date(18), action(true), &HolidaysByYear::new()).is_ok());
    }

    #[test]
    fn overtime_uses_each_days_calendar_and_skips_existing_records() {
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let existing = OvertimeEntry::new(date(17), 120, OvertimeKind::Weekday);
        profile.overtime_entries = Some(vec![existing.clone()]);
        let holidays = HolidaysByYear::from([(2026, [(date(18), HolidayKind::Statutory)].into_iter().collect())]);
        let action = CalendarAction::Overtime { minutes: 60, paid_next_month: false, accept_missing_holidays: false, kind: None, is_compensated: false, base_override: None, multiplier: None };
        let (updated, notice) = apply(&profile, date(17), date(18), action, &holidays).unwrap();
        let entries = updated.overtime_entries.unwrap();
        assert_eq!(entries[0], existing);
        assert_eq!(entries[1].kind, OvertimeKind::StatutoryHoliday);
        assert!(notice.contains("跳过 1 天"));
        assert_eq!(profile.overtime_entries.unwrap().len(), 1);
    }

    #[test]
    fn invalid_overtime_does_not_change_profile() {
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let holidays = HolidaysByYear::from([(2026, Default::default())]);
        let action = CalendarAction::Overtime { minutes: 0, paid_next_month: false, accept_missing_holidays: false, kind: None, is_compensated: false, base_override: None, multiplier: None };
        assert!(apply(&profile, date(16), date(18), action, &holidays).is_err());
        assert!(profile.overtime_entries.is_none());
    }

    #[test]
    fn removing_records_rejects_changes_after_confirmation_started() {
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let leave = LeaveEntry::new(date(16), LeaveKind::Paid, LeaveDuration::FullDay, Rate::parse("1").unwrap());
        let overtime = OvertimeEntry::new(date(17), 120, OvertimeKind::Weekday);
        profile.leave_entries = Some(vec![leave.clone()]);
        profile.overtime_entries = Some(vec![overtime.clone()]);
        let holidays = HolidaysByYear::new();
        let (removed, _) = apply(&profile, date(16), date(16), CalendarAction::RemoveLeave { expected: leave.clone() }, &holidays).unwrap();
        assert!(removed.leave_entries.is_none());
        let (removed, _) = apply(&profile, date(17), date(17), CalendarAction::RemoveOvertime { expected: overtime.clone() }, &holidays).unwrap();
        assert!(removed.overtime_entries.is_none());
        profile.leave_entries.as_mut().unwrap()[0].payment_rate = Rate::parse("0.5").unwrap();
        profile.overtime_entries.as_mut().unwrap()[0].minutes = 180;
        assert!(apply(&profile, date(16), date(16), CalendarAction::RemoveLeave { expected: leave }, &holidays).is_err());
        assert!(apply(&profile, date(17), date(17), CalendarAction::RemoveOvertime { expected: overtime }, &holidays).is_err());
        assert_eq!(profile.overtime_entries.unwrap()[0].minutes, 180);
    }

    #[test]
    fn frontend_calendar_actions_deserialize_with_expected_fields() {
        let action: CalendarAction = serde_json::from_str(
            r#"{"type":"leave","kind":"sick","duration":{"halfDay":{}},"paymentRate":"0.6","includeRestDays":true,"acceptMissingHolidays":false}"#
        ).unwrap();
        assert!(matches!(action, CalendarAction::Leave {
            kind: LeaveKind::Sick, duration: LeaveDuration::HalfDay, include_rest_days: true, ..
        }));
    }

    #[test]
    fn existing_custom_leave_type_is_preserved_in_new_record() {
        use xintiao_core::leave::CustomLeaveType;
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let custom = CustomLeaveType::new("培训假", Rate::parse("0.8").unwrap());
        profile.custom_leave_types = Some(vec![custom.clone()]);
        let (updated, _) = apply(&profile, date(16), date(16), CalendarAction::Leave {
            kind: LeaveKind::Custom,
            custom_type_id: Some(custom.id.to_string()),
            duration: LeaveDuration::FullDay,
            payment_rate: custom.payment_rate,
            include_rest_days: true,
            accept_missing_holidays: false,
            sick_leave_start: None,
            expected_sick_preview: None,
        }, &HolidaysByYear::new()).unwrap();
        let entry = &updated.leave_entries.unwrap()[0];
        assert_eq!(entry.custom_type_id, Some(custom.id));
        assert_eq!(entry.custom_type_name.as_deref(), Some("培训假"));
    }

    #[test]
    fn editing_leave_checks_the_original_and_preserves_other_records() {
        use xintiao_core::leave::LeaveEntry;
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let original = LeaveEntry::new(date(16), LeaveKind::Personal, LeaveDuration::FullDay, Rate::parse("0").unwrap());
        let other = LeaveEntry::new(date(17), LeaveKind::Paid, LeaveDuration::FullDay, Rate::parse("1").unwrap());
        profile.leave_entries = Some(vec![original.clone(), other.clone()]);
        let holidays = HolidaysByYear::from([(2026, Default::default())]);
        let mut edited = original.clone();
        edited.duration = LeaveDuration::HalfDay;
        let (updated, _) = apply(&profile, date(16), date(16), CalendarAction::EditLeave {
            expected: original.clone(), updated: edited.clone(), expected_sick_preview: None,
        }, &holidays).unwrap();
        assert_eq!(updated.leave_entries.as_ref().unwrap(), &vec![edited.clone(), other]);
        assert!(apply(&updated, date(16), date(16), CalendarAction::EditLeave {
            expected: original.clone(), updated: edited.clone(), expected_sick_preview: None,
        }, &holidays).is_err());
        edited.duration = LeaveDuration::Minutes(999);
        assert!(apply(&profile, date(16), date(16), CalendarAction::EditLeave {
            expected: original, updated: edited, expected_sick_preview: None,
        }, &holidays).is_err());
        assert_eq!(profile.leave_entries.as_ref().unwrap()[0].duration, LeaveDuration::FullDay);
    }

    #[test]
    fn editing_overtime_rejects_stale_or_invalid_changes() {
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let original = OvertimeEntry::new(date(16), 60, OvertimeKind::Weekday);
        profile.overtime_entries = Some(vec![original.clone()]);
        let mut edited = original.clone();
        edited.minutes = 120;
        let (updated, _) = apply(&profile, date(16), date(16), CalendarAction::EditOvertime {
            expected: original.clone(), updated: edited.clone(),
        }, &HolidaysByYear::new()).unwrap();
        assert_eq!(updated.overtime_entries.as_ref().unwrap()[0].minutes, 120);
        assert!(apply(&updated, date(16), date(16), CalendarAction::EditOvertime {
            expected: original.clone(), updated: edited.clone(),
        }, &HolidaysByYear::new()).is_err());
        edited.minutes = 0;
        assert!(apply(&profile, date(16), date(16), CalendarAction::EditOvertime {
            expected: original, updated: edited,
        }, &HolidaysByYear::new()).is_err());
    }

    #[test]
    fn custom_type_changes_do_not_rewrite_historical_leave() {
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let (created, _) = apply(&profile, date(16), date(16), CalendarAction::CreateLeaveType {
            name: "培训假".into(), payment_rate: Rate::parse("0.8").unwrap(),
        }, &HolidaysByYear::new()).unwrap();
        let category = created.custom_leave_types.as_ref().unwrap()[0].clone();
        let (recorded, _) = apply(&created, date(16), date(16), CalendarAction::Leave {
            kind: LeaveKind::Custom, custom_type_id: Some(category.id.to_string()),
            duration: LeaveDuration::FullDay, payment_rate: category.payment_rate,
            include_rest_days: true, accept_missing_holidays: false, sick_leave_start: None, expected_sick_preview: None,
        }, &HolidaysByYear::new()).unwrap();
        let mut renamed = category.clone();
        renamed.name = "进修假".into();
        let (changed, _) = apply(&recorded, date(16), date(16), CalendarAction::EditLeaveType {
            expected: category.clone(), updated: renamed.clone(),
        }, &HolidaysByYear::new()).unwrap();
        assert_eq!(changed.leave_entries.as_ref().unwrap()[0].custom_type_name.as_deref(), Some("培训假"));
        assert!(apply(&changed, date(16), date(16), CalendarAction::RemoveLeaveType {
            expected: category,
        }, &HolidaysByYear::new()).is_err());
        let (removed, _) = apply(&changed, date(16), date(16), CalendarAction::RemoveLeaveType {
            expected: renamed,
        }, &HolidaysByYear::new()).unwrap();
        assert!(removed.custom_leave_types.is_none());
        assert_eq!(removed.leave_entries.as_ref().unwrap()[0].custom_type_name.as_deref(), Some("培训假"));
    }

    #[test]
    fn rules_changes_validate_before_updating() {
        use xintiao_core::leave::LeaveRules;
        use xintiao_core::overtime::OvertimeRules;
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let mut leave = LeaveRules::standard();
        leave.sick_payment_rate = Rate::parse("1.1").unwrap();
        assert!(apply(&profile, date(16), date(16), CalendarAction::SetLeaveRules {
            expected: None, updated: leave, accept_missing_holidays: false,
        }, &HolidaysByYear::new()).is_err());
        let mut overtime = OvertimeRules::standard();
        overtime.weekday_threshold_minutes = 60;
        let (updated, _) = apply(&profile, date(16), date(16), CalendarAction::SetOvertimeRules {
            expected: None, updated: overtime.clone(),
        }, &HolidaysByYear::new()).unwrap();
        assert_eq!(updated.overtime_rules, Some(overtime.clone()));
        assert!(apply(&updated, date(16), date(16), CalendarAction::SetOvertimeRules {
            expected: None, updated: overtime,
        }, &HolidaysByYear::new()).is_err());
    }

    #[test]
    fn sick_leave_uses_natural_day_tiers_across_skipped_rest_days() {
        use xintiao_core::leave::{LeaveRules, SickLeaveTier};
        let mut profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let mut rules = LeaveRules::standard();
        rules.sick_tiers = Some(vec![SickLeaveTier { start_day: 3, payment_rate: Rate::parse("0.4").unwrap() }]);
        profile.leave_rules = Some(rules);
        let holidays = HolidaysByYear::from([(2026, Default::default())]);
        let (updated, _) = apply(&profile, date(20), date(23), CalendarAction::Leave {
            kind: LeaveKind::Sick, custom_type_id: None, duration: LeaveDuration::FullDay,
            payment_rate: Rate::parse("0.6").unwrap(), include_rest_days: false,
            accept_missing_holidays: false, sick_leave_start: Some(date(20)), expected_sick_preview: None,
        }, &holidays).unwrap();
        let entries = updated.leave_entries.unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].payment_rate, Rate::parse("0.6").unwrap());
        assert_eq!(entries[1].payment_rate, Rate::parse("0.4").unwrap());
    }

    #[test]
    fn manual_overtime_can_record_compensated_rest_without_holiday_data() {
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        let (updated, _) = apply(&profile, date(16), date(16), CalendarAction::Overtime {
            minutes: 120, paid_next_month: false, accept_missing_holidays: false,
            kind: Some(OvertimeKind::RestDay), is_compensated: true,
            base_override: Some(Money::from_yuan(10_000)), multiplier: Some(Rate::parse("2.5").unwrap()),
        }, &HolidaysByYear::new()).unwrap();
        let entry = &updated.overtime_entries.as_ref().unwrap()[0];
        assert!(entry.is_compensated);
        assert_eq!(entry.base_override, Some(Money::from_yuan(10_000)));
        assert_eq!(updated.overtime_results().unwrap()[0].fee, Money::ZERO);
    }
}

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::civil_date::CivilDate;

/// 节假日数据里的三种日期，加班费倍数不同（规格 3.6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HolidayKind {
    /// 法定休假日（300%）
    Statutory,
    /// 调休形成的休息日（200%）
    AdjustedRest,
    /// 调休补班日
    MakeupWorkday,
}

/// 某一年的节假日：日期 → 种类。
pub type Holidays = HashMap<CivilDate, HolidayKind>;
/// 年份 → 该年节假日。没有键表示该年数据未收录。
pub type HolidaysByYear = HashMap<i32, Holidays>;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "WeekPatternRepr", into = "WeekPatternRepr")]
pub enum WeekPattern {
    /// 周六周日休息
    DoubleRest,
    /// 周日休息
    SingleRest,
    /// 大小周：大周上六天（周六上班），小周双休。给定日期所在的周为大周，之后交替。
    BigSmallWeek { big_week_containing: CivilDate },
    /// 自定义每周工作日，1 = 周一 … 7 = 周日
    Custom { work_weekdays: BTreeSet<i32> },
}

/// 档案文件里的写法，与原 macOS 版一致：`{"doubleRest":{}}`、`{"custom":{"workWeekdays":[1,2]}}`。
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
enum WeekPatternRepr {
    DoubleRest {},
    SingleRest {},
    BigSmallWeek { big_week_containing: CivilDate },
    Custom { work_weekdays: BTreeSet<i32> },
}

impl From<WeekPatternRepr> for WeekPattern {
    fn from(repr: WeekPatternRepr) -> Self {
        match repr {
            WeekPatternRepr::DoubleRest {} => WeekPattern::DoubleRest,
            WeekPatternRepr::SingleRest {} => WeekPattern::SingleRest,
            WeekPatternRepr::BigSmallWeek { big_week_containing } => WeekPattern::BigSmallWeek { big_week_containing },
            WeekPatternRepr::Custom { work_weekdays } => WeekPattern::Custom { work_weekdays },
        }
    }
}

impl From<WeekPattern> for WeekPatternRepr {
    fn from(pattern: WeekPattern) -> Self {
        match pattern {
            WeekPattern::DoubleRest => WeekPatternRepr::DoubleRest {},
            WeekPattern::SingleRest => WeekPatternRepr::SingleRest {},
            WeekPattern::BigSmallWeek { big_week_containing } => WeekPatternRepr::BigSmallWeek { big_week_containing },
            WeekPattern::Custom { work_weekdays } => WeekPatternRepr::Custom { work_weekdays },
        }
    }
}

impl WeekPattern {
    /// 大小周，指定 date 所在的周是大周还是小周，之后自动交替。
    pub fn big_small_week(date: CivilDate, is_big_week: bool) -> WeekPattern {
        WeekPattern::BigSmallWeek { big_week_containing: if is_big_week { date } else { date.adding_days(7) } }
    }

    /// date 所在的周是否为大周；不是大小周工作制时返回 None。
    pub fn is_big_week(&self, date: CivilDate) -> Option<bool> {
        match self {
            WeekPattern::BigSmallWeek { big_week_containing } => {
                Some(WeekPattern::weeks_between(*big_week_containing, date) % 2 == 0)
            }
            _ => None,
        }
    }

    /// 两个日期所在的周（周一起算）相差几周。
    pub(crate) fn weeks_between(a: CivilDate, b: CivilDate) -> i32 {
        let monday = |d: CivilDate| d.day_number() - (d.weekday() - 1);
        (monday(b) - monday(a)) / 7
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DayType {
    Workday,
    MakeupWorkday,
    RestDay,
    AdjustedRest,
    StatutoryHoliday,
}

impl DayType {
    pub fn is_workday(self) -> bool {
        self == DayType::Workday || self == DayType::MakeupWorkday
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkCalendar {
    pub pattern: WeekPattern,
    /// 是否按法定节假日安排放假和补班
    pub follows_holidays: bool,
    pub holidays: Holidays,
    /// 单日调整：true 改为上班，false 改为休息
    pub overrides: BTreeMap<CivilDate, bool>,
}

impl Default for WorkCalendar {
    fn default() -> Self {
        WorkCalendar {
            pattern: WeekPattern::DoubleRest,
            follows_holidays: true,
            holidays: Holidays::new(),
            overrides: BTreeMap::new(),
        }
    }
}

impl WorkCalendar {
    /// 优先级：单日调整 > 节假日安排 > 每周规则。
    pub fn day_type(&self, date: CivilDate) -> DayType {
        let holiday = if self.follows_holidays { self.holidays.get(&date).copied() } else { None };
        if let Some(&forced) = self.overrides.get(&date) {
            if forced {
                return if holiday == Some(HolidayKind::MakeupWorkday) { DayType::MakeupWorkday } else { DayType::Workday };
            }
            return match holiday {
                Some(HolidayKind::Statutory) => DayType::StatutoryHoliday,
                Some(HolidayKind::AdjustedRest) => DayType::AdjustedRest,
                _ => DayType::RestDay,
            };
        }
        match holiday {
            Some(HolidayKind::Statutory) => DayType::StatutoryHoliday,
            Some(HolidayKind::AdjustedRest) => DayType::AdjustedRest,
            Some(HolidayKind::MakeupWorkday) => DayType::MakeupWorkday,
            None => {
                if self.works_by_pattern(date) {
                    DayType::Workday
                } else {
                    DayType::RestDay
                }
            }
        }
    }

    pub fn is_workday(&self, date: CivilDate) -> bool {
        self.day_type(date).is_workday()
    }

    pub fn workdays(&self, year: i32, month: i32) -> Vec<CivilDate> {
        (1..=CivilDate::days_in_month(year, month))
            .map(|d| CivilDate::new(year, month, d))
            .filter(|d| self.is_workday(*d))
            .collect()
    }

    /// date 之后（不含）的下一个工作日；一年内找不到返回 None。
    pub fn next_workday(&self, date: CivilDate) -> Option<CivilDate> {
        (1..=366).map(|n| date.adding_days(n)).find(|d| self.is_workday(*d))
    }

    fn works_by_pattern(&self, date: CivilDate) -> bool {
        let wd = date.weekday();
        match &self.pattern {
            WeekPattern::DoubleRest => wd <= 5,
            WeekPattern::SingleRest => wd <= 6,
            WeekPattern::Custom { work_weekdays } => work_weekdays.contains(&wd),
            WeekPattern::BigSmallWeek { big_week_containing } => {
                if wd <= 5 {
                    true
                } else if wd == 7 {
                    false
                } else {
                    WeekPattern::weeks_between(*big_week_containing, date) % 2 == 0
                }
            }
        }
    }
}

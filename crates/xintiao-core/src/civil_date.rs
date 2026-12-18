use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 不带时区的公历日期。引擎只处理「本地日历上的某一天」，时区换算由调用方完成。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CivilDate {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

impl CivilDate {
    pub const fn new(year: i32, month: i32, day: i32) -> CivilDate {
        CivilDate { year, month, day }
    }

    /// 解析 "2026-10-01"。格式不符或日期不存在返回 None。
    pub fn parse(string: &str) -> Option<CivilDate> {
        let p: Vec<&str> = string.split('-').collect();
        if p.len() != 3 || p[0].chars().count() != 4 || p[1].chars().count() != 2 || p[2].chars().count() != 2 {
            return None;
        }
        let y: i32 = p[0].parse().ok()?;
        let m: i32 = p[1].parse().ok()?;
        let d: i32 = p[2].parse().ok()?;
        if !(1..=12).contains(&m) || d < 1 || d > CivilDate::days_in_month(y, m) {
            return None;
        }
        Some(CivilDate::new(y, m, d))
    }

    pub fn is_valid(&self) -> bool {
        (1..=9999).contains(&self.year)
            && (1..=12).contains(&self.month)
            && (1..=CivilDate::days_in_month(self.year, self.month)).contains(&self.day)
    }

    pub fn days_in_month(year: i32, month: i32) -> i32 {
        match month {
            2 => {
                if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                    29
                } else {
                    28
                }
            }
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// 周一起始的月历格子，月前月后用 None 补齐到整周。
    pub fn month_grid(year: i32, month: i32) -> Vec<Option<CivilDate>> {
        assert!((1..=12).contains(&month));
        let leading = (CivilDate::new(year, month, 1).weekday() - 1) as usize;
        let days = CivilDate::days_in_month(year, month);
        let count = leading + days as usize;
        let trailing = (7 - count % 7) % 7;
        let mut grid = vec![None; leading];
        grid.extend((1..=days).map(|d| Some(CivilDate::new(year, month, d))));
        grid.extend(std::iter::repeat_n(None, trailing));
        grid
    }

    /// 自 1970-01-01 起的天数。
    pub fn day_number(&self) -> i32 {
        let y = if self.month <= 2 { self.year - 1 } else { self.year };
        let era = (if y >= 0 { y } else { y - 399 }) / 400;
        let yoe = y - era * 400;
        let doy = (153 * (self.month + if self.month > 2 { -3 } else { 9 }) + 2) / 5 + self.day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub fn from_day_number(day_number: i32) -> CivilDate {
        let z = day_number + 719_468;
        let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        CivilDate::new(yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, doy - (153 * mp + 2) / 5 + 1)
    }

    /// 1 = 周一 … 7 = 周日
    pub fn weekday(&self) -> i32 {
        (self.day_number() + 3).rem_euclid(7) + 1 // 1970-01-01 是周四
    }

    pub fn adding_days(&self, days: i32) -> CivilDate {
        CivilDate::from_day_number(self.day_number() + days)
    }
}

impl fmt::Display for CivilDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Serialize for CivilDate {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for CivilDate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        CivilDate::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("日期格式不正确：{s}")))
    }
}

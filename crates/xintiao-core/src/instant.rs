use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::civil_date::CivilDate;

/// 2001-01-01T00:00:00Z 相对 Unix 纪元的秒数。
const REFERENCE_UNIX_SECONDS: f64 = 978_307_200.0;

/// 时间轴上的一个时刻：自 2001-01-01T00:00:00Z 起的秒数（可带小数）。
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Instant(pub f64);

impl Instant {
    pub fn from_unix_seconds(seconds: f64) -> Instant {
        Instant(seconds - REFERENCE_UNIX_SECONDS)
    }

    pub fn unix_seconds(self) -> f64 {
        self.0 + REFERENCE_UNIX_SECONDS
    }

    pub fn is_finite(self) -> bool {
        self.0.is_finite()
    }

    /// self − earlier，单位秒。
    pub fn since(self, earlier: Instant) -> f64 {
        self.0 - earlier.0
    }

    pub fn adding(self, seconds: f64) -> Instant {
        Instant(self.0 + seconds)
    }

    pub fn max(self, other: Instant) -> Instant {
        if other > self { other } else { self }
    }

    pub fn min(self, other: Instant) -> Instant {
        if other < self { other } else { self }
    }

    pub fn from_timestamp(timestamp: Timestamp) -> Instant {
        let seconds = timestamp.as_second() as f64 + f64::from(timestamp.subsec_nanosecond()) / 1e9;
        Instant::from_unix_seconds(seconds)
    }

    /// 超出可表示范围（约公元前 9999 年至公元 9999 年）或不是有限数时为 None。
    pub fn timestamp(self) -> Option<Timestamp> {
        if !self.is_finite() {
            return None;
        }
        let unix = self.unix_seconds();
        let whole = unix.floor();
        if whole.abs() > 4e11 {
            return None;
        }
        let nanos = ((unix - whole) * 1e9).floor().clamp(0.0, 999_999_999.0) as i32;
        Timestamp::new(whole as i64, nanos).ok()
    }

    /// 该时刻在给定时区的本地日期和时间。
    pub fn local(self, tz: &TimeZone) -> Option<LocalTime> {
        let dt = self.timestamp()?.to_zoned_datetime(tz.clone()).datetime();
        Some(LocalTime::from_datetime(dt))
    }
}

/// 某时区下的本地日期与时分秒。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub date: CivilDate,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
}

impl LocalTime {
    pub(crate) fn from_datetime(dt: DateTime) -> LocalTime {
        LocalTime {
            date: CivilDate::new(i32::from(dt.year()), i32::from(dt.month()), i32::from(dt.day())),
            hour: i32::from(dt.hour()),
            minute: i32::from(dt.minute()),
            second: i32::from(dt.second()),
        }
    }

    pub fn second_of_day(&self) -> i32 {
        self.hour * 3600 + self.minute * 60 + self.second
    }
}

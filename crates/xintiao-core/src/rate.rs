use std::fmt;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 比例。数据文件里写成十进制字符串（如 "0.08"、"0.005"），不经过浮点数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Rate {
    pub value: Decimal,
}

impl Rate {
    pub const fn new(value: Decimal) -> Rate {
        Rate { value }
    }

    /// 只接受「整数部分[.小数部分]」形式的非负十进制字符串。
    pub fn parse(string: &str) -> Option<Rate> {
        let parts: Vec<&str> = string.split('.').collect();
        if parts.len() != 1 && parts.len() != 2 {
            return None;
        }
        if !parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        Decimal::from_str(string).ok().map(Rate::new)
    }
}

impl fmt::Display for Rate {
    /// 不带多余的末尾零，如 "0.08"。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.value.normalize())
    }
}

impl Serialize for Rate {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Rate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Rate::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("比例格式不正确：{s}")))
    }
}

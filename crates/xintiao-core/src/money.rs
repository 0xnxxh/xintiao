use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 人民币金额，以「分」为单位的整数。所有计算都在整数或 Decimal 上完成，不经过浮点数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Money {
    pub fen: i64,
}

impl Money {
    pub const ZERO: Money = Money { fen: 0 };

    pub const fn from_fen(fen: i64) -> Money {
        Money { fen }
    }

    pub const fn from_yuan(yuan: i64) -> Money {
        Money { fen: yuan * 100 }
    }

    /// 解析「元」为单位的十进制字符串，最多两位小数。格式不符返回 None，不做猜测。
    pub fn parse(string: &str) -> Option<Money> {
        let (negative, s) = match string.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, string),
        };
        let parts: Vec<&str> = s.split('.').collect();
        if parts.len() != 1 && parts.len() != 2 {
            return None;
        }
        let whole = parts[0];
        if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let yuan: i64 = whole.parse().ok()?;
        let mut cents: i64 = 0;
        if parts.len() == 2 {
            let frac = parts[1];
            if !(1..=2).contains(&frac.len()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let f: i64 = frac.parse().ok()?;
            cents = if frac.len() == 1 { f * 10 } else { f };
        }
        let total = yuan.checked_mul(100)?.checked_add(cents)?;
        Some(Money { fen: if negative { -total } else { total } })
    }

    /// 「元」为单位、固定两位小数的字符串，如 "3390.10"。
    pub fn decimal_string(&self) -> String {
        let a = self.fen.unsigned_abs();
        format!("{}{}.{:02}", if self.fen < 0 { "-" } else { "" }, a / 100, a % 100)
    }

    pub fn decimal(&self) -> Decimal {
        Decimal::from(self.fen) / Decimal::ONE_HUNDRED
    }

    /// 乘以比例，结果四舍五入到分。
    pub fn times(self, rate: Decimal) -> Money {
        Money::rounding_to_fen(Decimal::from(self.fen) * rate)
    }

    /// 由「分」为单位的 Decimal 四舍五入（远离零）得到。
    pub fn rounding_to_fen(value: Decimal) -> Money {
        let rounded = value.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
        Money { fen: rounded.to_i64().expect("金额超出 i64 范围") }
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.decimal_string())
    }
}

impl Serialize for Money {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.decimal_string())
    }
}

impl<'de> Deserialize<'de> for Money {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Money::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("金额格式不正确：{s}")))
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, b: Money) -> Money {
        Money { fen: self.fen + b.fen }
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, b: Money) -> Money {
        Money { fen: self.fen - b.fen }
    }
}

impl Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        Money { fen: -self.fen }
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, b: Money) {
        self.fen += b.fen;
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, b: Money) {
        self.fen -= b.fen;
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Money {
        iter.fold(Money::ZERO, |a, b| a + b)
    }
}

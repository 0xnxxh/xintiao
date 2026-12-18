use serde::{Deserialize, Serialize};

use crate::money::Money;
use crate::rate::Rate;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bracket {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_to: Option<Money>,
    pub rate: Rate,
    pub quick_deduction: Money,
}

/// 超额累进税率表。级距上限含本数（「不超过」），最后一级 up_to 为 None。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Vec<Bracket>", into = "Vec<Bracket>")]
pub struct TaxTable {
    brackets: Vec<Bracket>,
}

impl TryFrom<Vec<Bracket>> for TaxTable {
    type Error = String;
    fn try_from(brackets: Vec<Bracket>) -> Result<Self, String> {
        match TaxTable::problem(&brackets) {
            Some(problem) => Err(problem),
            None => Ok(TaxTable { brackets }),
        }
    }
}

impl From<TaxTable> for Vec<Bracket> {
    fn from(table: TaxTable) -> Self {
        table.brackets
    }
}

impl TaxTable {
    /// 级距不合规时 panic；来自外部数据的表请走反序列化或 `TryFrom`。
    pub fn new(brackets: Vec<Bracket>) -> TaxTable {
        match TaxTable::try_from(brackets) {
            Ok(table) => table,
            Err(problem) => panic!("{problem}"),
        }
    }

    pub fn brackets(&self) -> &[Bracket] {
        &self.brackets
    }

    /// 级距必须递增、税率递增、只有最后一级没有上限，且相邻级距在分界点上税额连续。
    pub fn problem(brackets: &[Bracket]) -> Option<String> {
        match brackets.last() {
            Some(last) if last.up_to.is_none() => {}
            _ => return Some("税率表最后一级必须没有上限".into()),
        }
        for (a, b) in brackets.iter().zip(brackets.iter().skip(1)) {
            let Some(edge) = a.up_to else {
                return Some("税率表只有最后一级可以没有上限".into());
            };
            if let Some(next) = b.up_to
                && next <= edge
            {
                return Some("税率表级距上限必须递增".into());
            }
            if b.rate <= a.rate {
                return Some("税率表税率必须递增".into());
            }
            if edge.times(a.rate.value) - a.quick_deduction != edge.times(b.rate.value) - b.quick_deduction {
                return Some(format!("税率表在 {} 处速算扣除数不连续", edge.decimal_string()));
            }
        }
        None
    }

    pub fn bracket(&self, taxable: Money) -> Bracket {
        *self
            .brackets
            .iter()
            .find(|b| b.up_to.is_none_or(|up_to| taxable <= up_to))
            .expect("税率表最后一级没有上限")
    }

    /// 应纳税额 = 应纳税所得额 × 税率 − 速算扣除数，四舍五入到分；所得额不为正时为 0。
    pub fn tax(&self, taxable: Money) -> Money {
        if taxable <= Money::ZERO {
            return Money::ZERO;
        }
        let b = self.bracket(taxable);
        taxable.times(b.rate.value) - b.quick_deduction
    }
}

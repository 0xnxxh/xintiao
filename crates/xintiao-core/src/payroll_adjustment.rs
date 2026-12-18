use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::money::Money;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AdjustmentKind {
    TaxableAddition,
    DeductiblePayment,
    AfterTaxAddition,
    AfterTaxDeduction,
}

impl AdjustmentKind {
    pub const ALL: [AdjustmentKind; 4] = [
        AdjustmentKind::TaxableAddition,
        AdjustmentKind::DeductiblePayment,
        AdjustmentKind::AfterTaxAddition,
        AdjustmentKind::AfterTaxDeduction,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayrollAdjustment {
    pub id: Uuid,
    pub name: String,
    pub kind: AdjustmentKind,
    pub amount: Money,
    pub from_month: i32,
    pub to_month: i32,
}

impl PayrollAdjustment {
    pub fn new(name: impl Into<String>, kind: AdjustmentKind, amount: Money, from_month: i32, to_month: i32) -> Self {
        PayrollAdjustment { id: Uuid::new_v4(), name: name.into(), kind, amount, from_month, to_month }
    }
}

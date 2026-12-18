use serde::{Deserialize, Serialize};

use crate::error::SpecialDeductionError;
use crate::money::Money;
use crate::year_projection::MonthlyDeduction;

/// 专项附加扣除标准。正式数值来自 data/national.json。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialDeductionStandards {
    pub child_education_per_child: Money,
    pub infant_care_per_child: Money,
    pub elderly_support: Money,
    /// 非独生子女本人分摊额的上限
    pub elderly_support_shared_cap: Money,
    pub continuing_education_degree: Money,
    /// 职业资格证书，取得当年一次性扣除
    pub continuing_education_certificate: Money,
    pub housing_loan_interest: Money,
}

/// 本人承担比例
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeductionShare {
    Full,
    Half,
}

impl DeductionShare {
    fn divisor(self) -> i64 {
        if self == DeductionShare::Full { 1 } else { 2 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "SpecialDeductionKindRepr", into = "SpecialDeductionKindRepr")]
pub enum SpecialDeductionKind {
    ChildEducation { children: i32, share: DeductionShare },
    InfantCare { children: i32, share: DeductionShare },
    ElderlySupportOnlyChild,
    /// 非独生子女，填本人分摊额
    ElderlySupportShared { amount: Money },
    ContinuingEducationDegree,
    /// 职业资格证书：在 from_month 一次性扣除，to_month 不使用
    ContinuingEducationCertificate,
    HousingLoanInterest { share: DeductionShare },
    HousingRent,
}

/// 档案文件里的写法，与原 macOS 版一致：无参数的种类写成 `{"housingRent":{}}`。
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SpecialDeductionKindRepr {
    ChildEducation { children: i32, share: DeductionShare },
    InfantCare { children: i32, share: DeductionShare },
    ElderlySupportOnlyChild {},
    ElderlySupportShared { amount: Money },
    ContinuingEducationDegree {},
    ContinuingEducationCertificate {},
    HousingLoanInterest { share: DeductionShare },
    HousingRent {},
}

impl From<SpecialDeductionKindRepr> for SpecialDeductionKind {
    fn from(repr: SpecialDeductionKindRepr) -> Self {
        use SpecialDeductionKindRepr as R;
        match repr {
            R::ChildEducation { children, share } => Self::ChildEducation { children, share },
            R::InfantCare { children, share } => Self::InfantCare { children, share },
            R::ElderlySupportOnlyChild {} => Self::ElderlySupportOnlyChild,
            R::ElderlySupportShared { amount } => Self::ElderlySupportShared { amount },
            R::ContinuingEducationDegree {} => Self::ContinuingEducationDegree,
            R::ContinuingEducationCertificate {} => Self::ContinuingEducationCertificate,
            R::HousingLoanInterest { share } => Self::HousingLoanInterest { share },
            R::HousingRent {} => Self::HousingRent,
        }
    }
}

impl From<SpecialDeductionKind> for SpecialDeductionKindRepr {
    fn from(kind: SpecialDeductionKind) -> Self {
        use SpecialDeductionKind as K;
        match kind {
            K::ChildEducation { children, share } => Self::ChildEducation { children, share },
            K::InfantCare { children, share } => Self::InfantCare { children, share },
            K::ElderlySupportOnlyChild => Self::ElderlySupportOnlyChild {},
            K::ElderlySupportShared { amount } => Self::ElderlySupportShared { amount },
            K::ContinuingEducationDegree => Self::ContinuingEducationDegree {},
            K::ContinuingEducationCertificate => Self::ContinuingEducationCertificate {},
            K::HousingLoanInterest { share } => Self::HousingLoanInterest { share },
            K::HousingRent => Self::HousingRent {},
        }
    }
}

/// 用户填写的一条专项附加扣除。大病医疗只在年度汇算时扣除，不在这里。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialDeductionEntry {
    pub kind: SpecialDeductionKind,
    pub from_month: i32,
    pub to_month: i32,
}

impl SpecialDeductionEntry {
    /// 全年（1 至 12 月）生效。
    pub fn new(kind: SpecialDeductionKind) -> SpecialDeductionEntry {
        SpecialDeductionEntry { kind, from_month: 1, to_month: 12 }
    }

    pub fn months(kind: SpecialDeductionKind, from_month: i32, to_month: i32) -> SpecialDeductionEntry {
        SpecialDeductionEntry { kind, from_month, to_month }
    }
}

impl SpecialDeductionStandards {
    /// 把用户填写的项目换算成每月扣除额。rent_deduction 取工作城市的档位。
    pub fn monthly_deductions(
        &self,
        entries: &[SpecialDeductionEntry],
        rent_deduction: Money,
    ) -> Result<Vec<MonthlyDeduction>, SpecialDeductionError> {
        use SpecialDeductionKind as K;
        for e in entries {
            if !(1..=12).contains(&e.from_month) || !(e.from_month..=12).contains(&e.to_month) {
                return Err(SpecialDeductionError::InvalidMonths);
            }
        }
        for loan in entries.iter().filter(|e| matches!(e.kind, K::HousingLoanInterest { .. })) {
            for rent in entries.iter().filter(|e| e.kind == K::HousingRent) {
                let lo = loan.from_month.max(rent.from_month);
                let hi = loan.to_month.min(rent.to_month);
                if lo <= hi {
                    return Err(SpecialDeductionError::LoanAndRentOverlap { month: lo });
                }
            }
        }
        entries
            .iter()
            .map(|e| {
                let mut from = e.from_month;
                let mut to = e.to_month;
                let (name, amount) = match e.kind {
                    K::ChildEducation { children, share } => (
                        "子女教育",
                        Money::from_fen(self.child_education_per_child.fen * i64::from(children) / share.divisor()),
                    ),
                    K::InfantCare { children, share } => (
                        "3 岁以下婴幼儿照护",
                        Money::from_fen(self.infant_care_per_child.fen * i64::from(children) / share.divisor()),
                    ),
                    K::ElderlySupportOnlyChild => ("赡养老人", self.elderly_support),
                    K::ElderlySupportShared { amount } => {
                        if amount > self.elderly_support_shared_cap {
                            return Err(SpecialDeductionError::SharedElderlyAmountExceedsCap {
                                cap: self.elderly_support_shared_cap,
                            });
                        }
                        ("赡养老人", amount)
                    }
                    K::ContinuingEducationDegree => ("继续教育（学历）", self.continuing_education_degree),
                    K::ContinuingEducationCertificate => {
                        to = from;
                        ("继续教育（职业资格）", self.continuing_education_certificate)
                    }
                    K::HousingLoanInterest { share } => {
                        ("住房贷款利息", Money::from_fen(self.housing_loan_interest.fen / share.divisor()))
                    }
                    K::HousingRent => ("住房租金", rent_deduction),
                };
                from = from.min(to);
                Ok(MonthlyDeduction { name: name.to_string(), amount, from_month: from, to_month: to })
            })
            .collect()
    }
}

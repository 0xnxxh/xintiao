use thiserror::Error;

use crate::civil_date::CivilDate;
use crate::money::Money;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ContributionError {
    /// 某个项目在该日期没有生效的政策版本：不猜测，直接报错
    #[error("缴费项目 {item_id} 在 {date} 没有生效的政策版本")]
    NoVersion { item_id: String, date: CivilDate },
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SpecialDeductionError {
    /// 住房贷款利息和住房租金不能在同一个月同时扣除
    #[error("住房贷款利息和住房租金不能在 {month} 月同时扣除")]
    LoanAndRentOverlap { month: i32 },
    #[error("赡养老人分摊额不能超过 {cap} 元")]
    SharedElderlyAmountExceedsCap { cap: Money },
    #[error("专项附加扣除的起止月份不正确")]
    InvalidMonths,
}

/// 引擎的统一错误类型。所有失败都显式返回，不猜测、不返回部分结果。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProjectionError {
    #[error("{0}")]
    InvalidInput(String),
    /// 该城市在这个月份没有免税基数上限数据
    #[error("该城市在 {0} 没有免税基数上限数据")]
    NoExemptBaseCap(CivilDate),
    #[error(transparent)]
    Contribution(#[from] ContributionError),
    #[error(transparent)]
    SpecialDeduction(#[from] SpecialDeductionError),
}

impl ProjectionError {
    pub fn invalid(message: impl Into<String>) -> ProjectionError {
        ProjectionError::InvalidInput(message.into())
    }
}

pub type Result<T> = std::result::Result<T, ProjectionError>;

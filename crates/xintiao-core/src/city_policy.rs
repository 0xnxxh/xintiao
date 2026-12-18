use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::civil_date::CivilDate;
use crate::money::Money;
use crate::policy_validator;
use crate::rate::Rate;

/// 本版 App 能解析的政策数据格式版本。遇到更高版本时不尝试解析（规格 3.1）。
pub const SUPPORTED_POLICY_FORMAT_VERSION: i32 = 1;

/// 数据出处。城市估算值可以使用参考数据来源。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicySource {
    pub authority: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_number: Option<String>,
    pub url: String,
    pub published_on: CivilDate,
    pub checked_on: CivilDate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InsuranceKind {
    Pension,
    Medical,
    Unemployment,
    Injury,
    Maternity,
    HousingFund,
    SupplementalHousingFund,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoundingUnit {
    Fen,
    Jiao,
    Yuan,
}

impl RoundingUnit {
    pub(crate) fn round(self, fen_value: Decimal) -> Money {
        let unit: i64 = match self {
            RoundingUnit::Fen => 1,
            RoundingUnit::Jiao => 10,
            RoundingUnit::Yuan => 100,
        };
        Money::from_fen(Money::rounding_to_fen(fen_value / Decimal::from(unit)).fen * unit)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RateRange {
    pub min: Rate,
    pub max: Rate,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NamedRate {
    pub name: String,
    pub rate: Rate,
}

/// 某个缴费项目在一段生效期内的参数。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemVersion {
    pub effective_from: CivilDate,
    /// 含当日；None 表示尚无截止日期
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_to: Option<CivilDate>,
    pub base_min: Money,
    #[serde(deserialize_with = "Option::deserialize")]
    pub base_max: Option<Money>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_base_clamp: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employer_base: Option<Money>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employer_base_min: Option<Money>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employer_base_max: Option<Money>,
    /// 默认比例
    pub employee_rate: Rate,
    pub employer_rate: Rate,
    /// 比例之外每月的固定金额（如北京大额医疗互助个人 3 元）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_fixed: Option<Money>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employer_fixed: Option<Money>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annual_fixed_month: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_annual_fixed: Option<Money>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employer_annual_fixed: Option<Money>,
    /// 个人比例的可选范围（如公积金 5%~12%）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_rate_range: Option<RateRange>,
    /// 单位比例与个人比例相同（公积金、补充公积金）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employer_matches_employee: Option<bool>,
    /// 单位比例的多个档位（如工伤保险按行业）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employer_rate_options: Option<Vec<NamedRate>>,
    /// 金额取整单位，缺省为分
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounding: Option<RoundingUnit>,
    /// `CityPolicy.sources` 里的键
    pub source: String,
    /// 对这组数字的补充说明（口径、推算方式、尚未核实的部分），在界面的来源说明里原样显示
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyItem {
    pub id: String,
    pub name: String,
    pub kind: InsuranceKind,
    /// 同一 choice_group 的项目互斥，由用户选择其一（如深圳医保分档）；排在最前的是默认
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choice_group: Option<String>,
    /// 默认不参加、由用户开启的项目（如补充公积金）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub optional: Option<bool>,
    pub versions: Vec<ItemVersion>,
}

impl PolicyItem {
    pub fn version(&self, date: CivilDate) -> Option<&ItemVersion> {
        self.versions
            .iter()
            .find(|v| v.effective_from <= date && v.effective_to.is_none_or(|to| date <= to))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatedAmount {
    pub effective_from: CivilDate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_to: Option<CivilDate>,
    pub amount: Money,
    pub source: String,
}

impl DatedAmount {
    pub(crate) fn covers(&self, date: CivilDate) -> bool {
        self.effective_from <= date && self.effective_to.is_none_or(|to| date <= to)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CityPolicy {
    pub format_version: i32,
    pub id: String,
    pub name: String,
    /// 住房租金专项附加扣除每月标准
    pub rent_deduction: Money,
    pub rent_deduction_source: String,
    pub sources: BTreeMap<String, PolicySource>,
    pub items: Vec<PolicyItem>,
    /// 公积金、企业年金个人缴费免税的基数上限：当地上年度职工月平均工资的 3 倍。
    /// 各地统计口径不一（全口径 / 非私营 / 在岗职工 / 市区），所以直接录入公积金中心公布的金额，不由平均工资推算。
    pub exempt_base_cap: Vec<DatedAmount>,
    pub minimum_wage: Vec<DatedAmount>,
}

impl CityPolicy {
    pub fn exempt_base_cap_on(&self, date: CivilDate) -> Option<Money> {
        self.exempt_base_cap.iter().find(|a| a.covers(date)).map(|a| a.amount)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PolicyDataError {
    /// 数据格式版本高于本版 App 支持的版本：继续使用已有数据并提示升级 App
    #[error("数据格式版本 {found} 高于当前支持的 {supported}")]
    UnsupportedFormat { found: i32, supported: i32 },
    #[error("校验不通过：{}", .0.join("；"))]
    Invalid(Vec<String>),
    /// 不是合法的 JSON，或字段缺失、类型不符
    #[error("解析失败：{0}")]
    Decode(String),
}

pub(crate) fn decode<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T, PolicyDataError> {
    serde_json::from_slice(data).map_err(|e| PolicyDataError::Decode(e.to_string()))
}

pub(crate) fn check_format(data: &[u8]) -> Result<(), PolicyDataError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Header {
        format_version: i32,
    }
    let found = decode::<Header>(data)?.format_version;
    if found > SUPPORTED_POLICY_FORMAT_VERSION {
        return Err(PolicyDataError::UnsupportedFormat { found, supported: SUPPORTED_POLICY_FORMAT_VERSION });
    }
    Ok(())
}

/// 解码并校验。格式版本过新、解码失败、校验不通过都会报错，不返回部分结果。
pub fn load_city(data: &[u8]) -> Result<CityPolicy, PolicyDataError> {
    check_format(data)?;
    let policy: CityPolicy = decode(data)?;
    let issues = policy_validator::validate(&policy);
    if !issues.is_empty() {
        return Err(PolicyDataError::Invalid(issues));
    }
    Ok(policy)
}

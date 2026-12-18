use std::collections::HashSet;

use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::city_policy::CityPolicy;
use crate::civil_date::CivilDate;
use crate::error::{ProjectionError, Result};
use crate::money::Money;
use crate::national_policy::{NationalPolicy, TaxRules};
use crate::rate::Rate;
use crate::text::has_control_characters;
use crate::user_profile::UserProfile;
use crate::year_projection::{self, MonthResult, YearInput};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Market {
    Us,
    Hk,
    Shanghai,
    Shenzhen,
    Manual,
}

impl Market {
    pub const ALL: [Market; 5] = [Market::Us, Market::Hk, Market::Shanghai, Market::Shenzhen, Market::Manual];

    pub fn label(self) -> &'static str {
        match self {
            Market::Us => "美股",
            Market::Hk => "港股",
            Market::Shanghai => "沪市 A 股",
            Market::Shenzhen => "深市 A 股",
            Market::Manual => "手动估值",
        }
    }

    /// 上市标的的计价币种；手动估值由用户选择
    pub fn currency(self) -> Option<Currency> {
        match self {
            Market::Us => Some(Currency::Usd),
            Market::Hk => Some(Currency::Hkd),
            Market::Shanghai | Market::Shenzhen => Some(Currency::Cny),
            Market::Manual => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Currency {
    Cny,
    Usd,
    Hkd,
}

impl Currency {
    pub const ALL: [Currency; 3] = [Currency::Cny, Currency::Usd, Currency::Hkd];

    /// ISO 代码，如 "USD"。
    pub fn code(self) -> &'static str {
        match self {
            Currency::Cny => "CNY",
            Currency::Usd => "USD",
            Currency::Hkd => "HKD",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Currency::Cny => "人民币",
            Currency::Usd => "美元",
            Currency::Hkd => "港元",
        }
    }
}

/// ESPP 折扣收益和股权归属收入的计税方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaxMethod {
    Integrated,
    Separate,
}

impl TaxMethod {
    pub const ALL: [TaxMethod; 2] = [TaxMethod::Integrated, TaxMethod::Separate];

    pub fn label(self) -> &'static str {
        match self {
            TaxMethod::Integrated => "并入购买当月工资",
            TaxMethod::Separate => "按股权激励单独计税",
        }
    }
}

/// 最近一次取得的价格和汇率。价格、汇率用十进制字符串保存，不经过浮点数。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    /// 每股价格（计划币种）
    pub price: Rate,
    pub price_date: CivilDate,
    /// 1 单位计划币种兑人民币；人民币为 1
    pub fx_rate: Rate,
    pub fx_date: CivilDate,
    /// 由用户手动填写
    pub manual: bool,
    /// 行情返回的名称，用于确认选对了标的
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// 用户为某一期补填的实际价格；year、month 是该期的购买月份。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseRecord {
    pub year: i32,
    pub month: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offering_price: Option<Rate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purchase_date_price: Option<Rate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fx_rate: Option<Rate>,
}

/// 员工股票购买计划（ESPP）：每月按月薪比例缴款，期末按折扣价购买。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EsppPlan {
    pub id: Uuid,
    pub name: String,
    pub market: Market,
    /// 股票代码；手动估值时为空
    pub code: String,
    pub currency: Currency,
    /// 每月缴款占月薪的比例
    pub contribution_rate: Rate,
    /// 购买折扣，例如 0.15 表示按 85% 购买
    pub discount_rate: Rate,
    /// 回溯定价：取期初市价与购买日市价中较低者作为折扣前价格
    pub lookback: bool,
    /// 首个申购期开始的年月
    pub start_year: i32,
    pub start_month: i32,
    /// 每期月数；每期最后一个月购买
    pub period_months: i32,
    /// 只买整股，余款在购买月退回
    pub whole_shares: bool,
    pub tax_method: TaxMethod,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote: Option<Quote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purchases: Option<Vec<PurchaseRecord>>,
}

fn positive_price(value: Option<Rate>) -> bool {
    value.is_none_or(|r| r.value > Decimal::ZERO && r.value <= Decimal::from(1_000_000_000))
}

impl EsppPlan {
    /// 行情接口使用的代码；手动估值或代码格式不符时为 None
    pub fn quote_symbol(&self) -> Option<String> {
        let code = &self.code;
        let digits = code.bytes().all(|b| b.is_ascii_digit());
        match self.market {
            Market::Us => {
                let valid = (1..=10).contains(&code.chars().count())
                    && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
                valid.then(|| format!("us{}", code.to_uppercase()))
            }
            Market::Hk => (digits && (1..=5).contains(&code.len())).then(|| format!("hk{code:0>5}")),
            Market::Shanghai => (digits && code.len() == 6).then(|| format!("sh{code}")),
            Market::Shenzhen => (digits && code.len() == 6).then(|| format!("sz{code}")),
            Market::Manual => None,
        }
    }

    fn start_index(&self) -> i32 {
        self.start_year * 12 + self.start_month - 1
    }

    /// 某年月是否为购买月（某一期的最后一个月）
    pub fn is_purchase_month(&self, year: i32, month: i32) -> bool {
        let offset = year * 12 + month - 1 - self.start_index();
        offset >= 0 && (offset + 1) % self.period_months == 0
    }

    /// 包含某年月的申购期的起止年月（各取该月 1 日）；早于计划开始时为 None
    pub fn period(&self, year: i32, month: i32) -> Option<(CivilDate, CivilDate)> {
        let offset = year * 12 + month - 1 - self.start_index();
        if offset < 0 {
            return None;
        }
        let first = self.start_index() + offset / self.period_months * self.period_months;
        let last = first + self.period_months - 1;
        Some((CivilDate::new(first / 12, first % 12 + 1, 1), CivilDate::new(last / 12, last % 12 + 1, 1)))
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let trimmed = self.name.trim();
        let invalid = |message: &str| ProjectionError::invalid(format!("ESPP 计划「{trimmed}」：{message}"));
        if trimmed.is_empty() || trimmed.chars().count() > 30 || has_control_characters(&self.name) {
            return Err(ProjectionError::invalid("ESPP 计划名称须为 1 至 30 个字符"));
        }
        if self.market == Market::Manual {
            if !self.code.is_empty() {
                return Err(invalid("手动估值不填写股票代码"));
            }
        } else {
            if self.quote_symbol().is_none() {
                return Err(invalid("股票代码格式与所选市场不符"));
            }
            if Some(self.currency) != self.market.currency() {
                return Err(invalid("币种与所选市场不符"));
            }
        }
        if !(self.contribution_rate.value > Decimal::ZERO && self.contribution_rate.value <= Decimal::ONE) {
            return Err(invalid("缴款比例须大于 0 且不超过 100%"));
        }
        if !(self.discount_rate.value >= Decimal::ZERO && self.discount_rate.value < Decimal::ONE) {
            return Err(invalid("折扣须不小于 0 且小于 100%"));
        }
        if !((1..=9999).contains(&self.start_year)
            && (1..=12).contains(&self.start_month)
            && (1..=24).contains(&self.period_months))
        {
            return Err(invalid("开始年月或每期月数不正确"));
        }
        let is_cny = self.currency == Currency::Cny;
        if let Some(quote) = &self.quote {
            let ok = positive_price(Some(quote.price))
                && positive_price(Some(quote.fx_rate))
                && quote.price_date.is_valid()
                && quote.fx_date.is_valid()
                && (!is_cny || quote.fx_rate.value == Decimal::ONE);
            if !ok {
                return Err(invalid("价格或汇率不正确"));
            }
        }
        let records = self.purchases.as_deref().unwrap_or(&[]);
        if records.iter().map(|r| (r.year, r.month)).collect::<HashSet<_>>().len() != records.len() {
            return Err(invalid("同一期只能有一条实际价格记录"));
        }
        for record in records {
            let in_range = (1..=9999).contains(&record.year) && (1..=12).contains(&record.month);
            if !(in_range && self.is_purchase_month(record.year, record.month)) {
                return Err(invalid("实际价格记录的月份不是购买月"));
            }
            let ok = positive_price(record.offering_price)
                && positive_price(record.purchase_date_price)
                && positive_price(record.fx_rate)
                && (!is_cny || record.fx_rate.is_none_or(|r| r.value == Decimal::ONE));
            if !ok {
                return Err(invalid("实际价格或汇率须大于 0"));
            }
        }
        Ok(())
    }

    pub(crate) fn estimate_purchase(&self, contributions: Money, year: i32, month: i32) -> Result<Option<Estimate>> {
        let record = self.purchases.iter().flatten().find(|r| r.year == year && r.month == month);
        let is_cny = self.currency == Currency::Cny;
        let market_price =
            record.and_then(|r| r.purchase_date_price).or(self.quote.as_ref().map(|q| q.price)).map(|r| r.value);
        let fx_rate = if is_cny {
            Some(Decimal::ONE)
        } else {
            record.and_then(|r| r.fx_rate).or(self.quote.as_ref().map(|q| q.fx_rate)).map(|r| r.value)
        };
        let (Some(market_price), Some(fx_rate)) = (market_price, fx_rate) else {
            return Ok(None);
        };
        let offering_price =
            if self.lookback { record.and_then(|r| r.offering_price).map(|r| r.value) } else { None };
        let out_of_range =
            || ProjectionError::invalid(format!("ESPP 计划「{}」的估算金额超出可计算范围", self.name));
        let purchase_price = offering_price
            .unwrap_or(market_price)
            .min(market_price)
            .checked_mul(Decimal::ONE - self.discount_rate.value)
            .ok_or_else(out_of_range)?;
        if !(market_price > Decimal::ZERO && fx_rate > Decimal::ZERO && purchase_price > Decimal::ZERO) {
            return Err(ProjectionError::invalid(format!("ESPP 计划「{}」的价格、汇率或折扣不正确", self.name)));
        }
        let budget = contributions.decimal().checked_div(fx_rate).ok_or_else(out_of_range)?;
        let shares = budget
            .checked_div(purchase_price)
            .ok_or_else(out_of_range)?
            .round_dp_with_strategy(if self.whole_shares { 0 } else { 4 }, RoundingStrategy::ToZero);
        let limit = Decimal::from(i64::MAX / 4096);
        let fen = |factors: [Decimal; 3]| -> Result<Money> {
            let value = factors[0]
                .checked_mul(factors[1])
                .and_then(|v| v.checked_mul(factors[2]))
                .and_then(|v| v.checked_mul(Decimal::ONE_HUNDRED))
                .filter(|v| v.abs() <= limit)
                .ok_or_else(out_of_range)?;
            Ok(Money::rounding_to_fen(value))
        };
        let cost = fen([shares, purchase_price, fx_rate])?;
        // 四舍五入可能让成本比缴款多出不足一分，退款不为负
        let refund = (contributions - cost).max(Money::ZERO);
        Ok(Some(Estimate {
            offering_price,
            market_price,
            purchase_price,
            fx_rate,
            shares,
            cost: contributions - refund,
            refund,
            gain: fen([shares, market_price - purchase_price, fx_rate])?,
            market_value: fen([shares, market_price, fx_rate])?,
            uses_latest_quote: record.and_then(|r| r.purchase_date_price).is_none()
                || (!is_cny && record.and_then(|r| r.fx_rate).is_none()),
            offering_price_missing: self.lookback && record.and_then(|r| r.offering_price).is_none(),
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    /// 回溯定价使用的期初市价；未启用回溯或未填写时为 None
    pub offering_price: Option<Decimal>,
    pub market_price: Decimal,
    pub purchase_price: Decimal,
    pub fx_rate: Decimal,
    pub shares: Decimal,
    /// 实际用于购买的金额（人民币）
    pub cost: Money,
    /// 未用完的缴款，购买月退回
    pub refund: Money,
    /// 折扣收益（人民币）：（购买日市价 − 购买价）× 股数 × 汇率，计入应纳税所得
    pub gain: Money,
    pub market_value: Money,
    /// 购买日市价或汇率尚未补填，按最近一次价格和汇率估算
    pub uses_latest_quote: bool,
    /// 启用回溯定价但期初市价未填，只按购买日市价估算
    pub offering_price_missing: bool,
}

/// 某一期在购买月的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EsppPurchaseResult {
    pub period_start: CivilDate,
    pub period_end: CivilDate,
    /// 本期累计缴款（人民币）
    pub contributions: Money,
    /// 缺少价格或汇率时为 None：只扣缴款，不估算购买、退款和折扣收益
    pub estimate: Option<Estimate>,
}

/// 某个计划在某个月的缴款和购买。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EsppMonth {
    pub plan: EsppPlan,
    pub month: i32,
    /// 当月缴款，从到手现金中扣除
    pub contribution: Money,
    pub purchase: Option<EsppPurchaseResult>,
}

impl EsppMonth {
    pub fn id(&self) -> String {
        format!("{}-{}", self.plan.id, self.month)
    }

    pub(crate) fn estimate(&self) -> Option<&Estimate> {
        self.purchase.as_ref().and_then(|p| p.estimate.as_ref())
    }
}

impl UserProfile {
    fn employed(&self, year: i32, month: i32) -> bool {
        match self.start_year {
            Some(start_year) => year > start_year || (year == start_year && month >= self.start_month),
            None => month >= self.start_month,
        }
    }

    fn espp_contribution(&self, plan: &EsppPlan, year: i32, month: i32) -> Money {
        if !self.employed(year, month) || plan.period(year, month).is_none() {
            return Money::ZERO;
        }
        self.salary_on(CivilDate::new(year, month, 1)).times(plan.contribution_rate.value)
    }

    /// 当年各月的 ESPP 缴款和购买。缴款基数是当月月薪，不含奖金、加班费和补贴，也不因请假减少。
    pub fn espp_months(&self, year: i32, first_month: i32, national: &NationalPolicy) -> Result<Vec<EsppMonth>> {
        let plans = self.espp_plans.as_deref().unwrap_or(&[]);
        if plans.iter().map(|p| p.id).collect::<HashSet<_>>().len() != plans.len() {
            return Err(ProjectionError::invalid("ESPP 计划标识不能重复"));
        }
        if !(1..=9999).contains(&year) || !(1..=12).contains(&first_month) {
            return Err(ProjectionError::invalid("ESPP 计算的年份或入职月份不正确"));
        }
        let mut results = Vec::new();
        for plan in plans {
            plan.validate()?;
            for month in first_month..=12 {
                let contribution = self.espp_contribution(plan, year, month);
                let mut purchase = None;
                if plan.is_purchase_month(year, month)
                    && let Some((period_start, period_end)) = plan.period(year, month)
                {
                    let first = period_start.year * 12 + period_start.month - 1;
                    let last = period_end.year * 12 + period_end.month - 1;
                    let total: Money =
                        (first..=last).map(|index| self.espp_contribution(plan, index / 12, index % 12 + 1)).sum();
                    if total > Money::ZERO {
                        let estimate = plan.estimate_purchase(total, year, month)?;
                        if plan.tax_method == TaxMethod::Separate
                            && estimate.as_ref().is_some_and(|e| e.gain > Money::ZERO)
                        {
                            let policy = national.equity_incentive_policy.as_ref().ok_or_else(|| {
                                ProjectionError::invalid("当前全国政策数据未包含股权激励单独计税规则")
                            })?;
                            let date = CivilDate::new(year, month, 1);
                            if !(policy.effective_from <= date && date <= policy.effective_to) {
                                return Err(ProjectionError::invalid(
                                    "ESPP 购买月份不在股权激励单独计税政策的已核实有效期内",
                                ));
                            }
                        }
                        purchase = Some(EsppPurchaseResult { period_start, period_end, contributions: total, estimate });
                    }
                }
                if contribution > Money::ZERO || purchase.is_some() {
                    results.push(EsppMonth { plan: plan.clone(), month, contribution, purchase });
                }
            }
        }
        Ok(results)
    }
}

/// 全年 ESPP 汇总，以及折扣收益带来的预扣个税变化。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EsppSummary {
    pub contributions: Money,
    pub cost: Money,
    pub refund: Money,
    pub gain: Money,
    pub market_value: Money,
    pub shares: Decimal,
    /// 含 ESPP 折扣收益与不含时全年预扣个税之差
    pub tax_impact: Money,
    /// 有购买因缺少价格或汇率而未估算
    pub missing_price: bool,
    pub uses_latest_quote: bool,
}

impl EsppSummary {
    pub fn calculate(
        input: &YearInput,
        months: &[Option<MonthResult>],
        city: &CityPolicy,
        rules: &TaxRules,
    ) -> Result<EsppSummary> {
        let items: Vec<&EsppMonth> = months.iter().flatten().flat_map(|m| m.espp.iter()).collect();
        let estimates: Vec<&Estimate> = items.iter().filter_map(|i| i.estimate()).collect();
        let mut without_gain = input.clone();
        without_gain.espp.clear();
        let baseline = year_projection::project(&without_gain, city, rules)?;
        let tax = |months: &[Option<MonthResult>]| -> Money { months.iter().flatten().map(MonthResult::total_tax).sum() };
        let shares = estimates.iter().try_fold(Decimal::ZERO, |total, estimate| {
            total.checked_add(estimate.shares).ok_or_else(|| ProjectionError::invalid("ESPP 股数合计超出可计算范围"))
        })?;
        Ok(EsppSummary {
            contributions: items.iter().map(|i| i.contribution).sum(),
            cost: estimates.iter().map(|e| e.cost).sum(),
            refund: estimates.iter().map(|e| e.refund).sum(),
            gain: estimates.iter().map(|e| e.gain).sum(),
            market_value: estimates.iter().map(|e| e.market_value).sum(),
            shares,
            tax_impact: tax(months) - tax(&baseline),
            missing_price: items.iter().any(|i| i.purchase.is_some() && i.estimate().is_none()),
            uses_latest_quote: estimates.iter().any(|e| e.uses_latest_quote || e.offering_price_missing),
        })
    }
}

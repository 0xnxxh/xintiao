//! 行情与汇率返回内容的解析。本模块不发请求，只生成地址和解析结果。

use serde::Serialize;
use std::collections::HashMap;

use rust_decimal::Decimal;
use thiserror::Error;

use crate::civil_date::CivilDate;
use crate::espp::Currency;
use crate::rate::Rate;

/// 一次取得的价格或汇率。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketQuote {
    pub symbol: String,
    pub name: Option<String>,
    pub price: Decimal,
    pub date: CivilDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MarketQuoteError {
    /// 返回内容不是预期格式，可能是接口变更
    #[error("{0}")]
    Malformed(String),
}

fn malformed(message: impl Into<String>) -> MarketQuoteError {
    MarketQuoteError::Malformed(message.into())
}

/// 腾讯行情公开接口（qt.gtimg.cn）。不是有服务承诺的官方开放接口，返回格式可能变化；
/// 解析不出时报错，不猜测。请求里只有股票和汇率代码。
pub mod tencent {
    use super::*;

    pub fn fx_symbol(currency: Currency) -> Option<&'static str> {
        match currency {
            Currency::Cny => None,
            Currency::Usd => Some("whUSDCNY"),
            Currency::Hkd => Some("whHKDCNY"),
        }
    }

    pub fn url(symbols: &[String]) -> Option<String> {
        let valid = !symbols.is_empty()
            && symbols.iter().all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'));
        valid.then(|| format!("https://qt.gtimg.cn/q={}", symbols.join(",")))
    }

    /// 返回内容形如 `v_usAAPL="200~苹果~AAPL.OQ~352.45~…~2026-11-18 16:00:01~…";`，GBK 编码。
    /// 查不到的代码不出现在结果里。
    pub fn parse(data: &[u8]) -> Result<HashMap<String, MarketQuote>, MarketQuoteError> {
        // 接口原文是 GBK；GBK 的中文字节几乎不可能同时是合法的 UTF-8，所以先按 UTF-8 严格解码
        let text = match std::str::from_utf8(data) {
            Ok(text) => text.to_string(),
            Err(_) => encoding_rs::GB18030
                .decode_without_bom_handling_and_without_replacement(data)
                .ok_or_else(|| malformed("行情返回内容无法解码"))?
                .into_owned(),
        };
        let mut quotes = HashMap::new();
        for statement in text.split(';') {
            let line = statement.trim();
            if line.is_empty() {
                continue;
            }
            let assignment = line
                .strip_prefix("v_")
                .and_then(|rest| rest.split_once('='))
                .and_then(|(symbol, value)| Some((symbol, value.strip_prefix('"')?.strip_suffix('"')?)));
            let Some((symbol, body)) = assignment else {
                return Err(malformed("行情返回格式不是预期的赋值语句"));
            };
            if symbol == "pv_none_match" {
                continue;
            }
            let fields: Vec<&str> = body.split('~').collect();
            // 汇率：价格在第 4 段、时间在第 6 段；股票：价格在第 4 段、时间在第 31 段
            let time_index = if symbol.starts_with("wh") { 5 } else { 30 };
            if fields.len() <= time_index {
                return Err(malformed(format!("{symbol} 的行情字段数量不足")));
            }
            let price = Rate::parse(fields[3]).map(|r| r.value).filter(|p| *p > Decimal::ZERO);
            let (Some(price), Some(date)) = (price, date(fields[time_index])) else {
                return Err(malformed(format!("{symbol} 的价格或日期无法识别")));
            };
            let name = (!fields[1].is_empty()).then(|| fields[1].to_string());
            quotes.insert(symbol.to_string(), MarketQuote { symbol: symbol.to_string(), name, price, date });
        }
        Ok(quotes)
    }

    /// 接受 "2026-11-18 16:00:01"、"2026/11/19 11:19:27"、"20261119113425"：取前 8 位数字
    fn date(text: &str) -> Option<CivilDate> {
        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
        if digits.len() < 8 {
            return None;
        }
        let date = CivilDate::new(digits[..4].parse().ok()?, digits[4..6].parse().ok()?, digits[6..8].parse().ok()?);
        date.is_valid().then_some(date)
    }
}

/// Frankfurter（欧洲央行每日参考汇率）：腾讯行情取不到汇率时的备用来源。
pub mod frankfurter {
    use super::*;

    pub fn url(currency: Currency) -> Option<String> {
        (currency != Currency::Cny)
            .then(|| format!("https://api.frankfurter.dev/v1/latest?base={}&symbols=CNY", currency.code()))
    }

    /// 返回内容形如 `{"amount":1.0,"base":"USD","date":"2026-11-18","rates":{"CNY":6.6672}}`
    pub fn parse(data: &[u8], currency: Currency) -> Result<MarketQuote, MarketQuoteError> {
        let parsed = || -> Option<MarketQuote> {
            let object: serde_json::Value = serde_json::from_slice(data).ok()?;
            let object = object.as_object()?;
            if object.get("base")?.as_str()? != currency.code() {
                return None;
            }
            let date = CivilDate::parse(object.get("date")?.as_str()?)?;
            let rate = Rate::parse(&object.get("rates")?.get("CNY")?.as_number()?.to_string())?.value;
            (rate > Decimal::ZERO).then(|| MarketQuote {
                symbol: format!("{}CNY", currency.code()),
                name: None,
                price: rate,
                date,
            })
        };
        parsed().ok_or_else(|| malformed("备用汇率返回格式不是预期内容"))
    }

}

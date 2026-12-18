use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::time::Duration;

use rust_decimal::Decimal;
use uuid::Uuid;
use xintiao_core::espp::{Currency, EsppPlan, Quote};
use xintiao_core::market_quote::{frankfurter, tencent};
use xintiao_core::Rate;

#[derive(Default)]
pub struct RefreshResult {
    pub quotes: HashMap<Uuid, Quote>,
    pub failures: Vec<String>,
}

pub fn fetch(plans: &[EsppPlan], mut request: impl FnMut(&str) -> Result<Vec<u8>, String>) -> RefreshResult {
    let mut result = RefreshResult::default();
    let targets: Vec<_> = plans.iter().filter(|plan| plan.quote_symbol().is_some()).collect();
    if targets.is_empty() {
        return result;
    }
    let mut currencies: Vec<_> = targets.iter().map(|plan| plan.currency).filter(|currency| *currency != Currency::Cny).collect();
    currencies.sort_by_key(|currency| currency.code());
    currencies.dedup();
    let mut seen = HashSet::new();
    let symbols: Vec<_> = targets.iter().filter_map(|plan| plan.quote_symbol())
        .chain(currencies.iter().filter_map(|currency| tencent::fx_symbol(*currency).map(str::to_string)))
        .filter(|symbol| seen.insert(symbol.clone())).collect();
    let quotes = match tencent::url(&symbols).ok_or_else(|| "股票代码不能用于行情请求".to_string())
        .and_then(|url| request(&url))
        .and_then(|data| tencent::parse(&data).map_err(|error| error.to_string())) {
        Ok(quotes) => quotes,
        Err(error) => {
            result.failures.push(format!("腾讯行情获取失败：{error}"));
            HashMap::new()
        }
    };
    let mut exchange = HashMap::new();
    for currency in currencies {
        if let Some(quote) = tencent::fx_symbol(currency).and_then(|symbol| quotes.get(symbol)) {
            exchange.insert(currency, quote.clone());
            continue;
        }
        let fallback = frankfurter::url(currency).ok_or_else(|| "无备用汇率地址".to_string())
            .and_then(|url| request(&url))
            .and_then(|data| frankfurter::parse(&data, currency).map_err(|error| error.to_string()));
        match fallback {
            Ok(quote) => { exchange.insert(currency, quote); }
            Err(error) => result.failures.push(format!("{}汇率获取失败，备用来源也不可用：{error}", currency.label())),
        }
    }
    for plan in targets {
        let symbol = plan.quote_symbol().expect("target has a symbol");
        let Some(quote) = quotes.get(&symbol) else {
            if !quotes.is_empty() || result.failures.is_empty() {
                result.failures.push(format!("「{}」未取得 {} 的价格，请检查代码或改为手动估值。", plan.name, plan.code));
            }
            continue;
        };
        let (fx_rate, fx_date) = if plan.currency == Currency::Cny {
            (Rate::new(Decimal::ONE), quote.date)
        } else if let Some(fresh) = exchange.get(&plan.currency) {
            (Rate::new(fresh.price), fresh.date)
        } else if let Some(previous) = &plan.quote {
            (previous.fx_rate, previous.fx_date)
        } else {
            continue;
        };
        result.quotes.insert(plan.id, Quote {
            price: Rate::new(quote.price), price_date: quote.date, fx_rate, fx_date,
            manual: false, name: quote.name.clone(),
        });
    }
    result
}

pub fn merge(requested: &[EsppPlan], current: &mut [EsppPlan], quotes: &HashMap<Uuid, Quote>) -> usize {
    let mut changed = 0;
    for plan in current {
        let Some(original) = requested.iter().find(|original| original.id == plan.id) else { continue };
        let Some(quote) = quotes.get(&plan.id) else { continue };
        if original.quote_symbol() != plan.quote_symbol() || original.currency != plan.currency || original.quote != plan.quote {
            continue;
        }
        if plan.quote.as_ref() != Some(quote) {
            plan.quote = Some(quote.clone());
            changed += 1;
        }
    }
    changed
}

pub fn fetch_network(plans: &[EsppPlan]) -> RefreshResult {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build();
    let Ok(client) = client else {
        return RefreshResult { quotes: HashMap::new(), failures: vec!["无法创建行情网络连接。".into()] };
    };
    fetch(plans, |url| {
        let response = client.get(url).send().map_err(|error| format!("网络请求失败：{error}"))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(format!("服务器返回 {}", response.status()));
        }
        let mut data = Vec::new();
        response.take(1_048_577).read_to_end(&mut data).map_err(|error| format!("读取响应失败：{error}"))?;
        if data.len() > 1_048_576 {
            return Err("返回内容过大".into());
        }
        Ok(data)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use xintiao_core::espp::EsppPlan;

    fn plan(id: &str, market: &str, code: &str, currency: &str) -> EsppPlan {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": "测试", "market": market, "code": code, "currency": currency,
            "contributionRate": "0.1", "discountRate": "0.15", "lookback": false,
            "startYear": 2026, "startMonth": 1, "periodMonths": 6,
            "wholeShares": true, "taxMethod": "integrated"
        })).unwrap()
    }

    #[test]
    fn fetch_uses_only_symbols_and_falls_back_for_missing_exchange_rate() {
        let plans = vec![plan("00000000-0000-0000-0000-000000000001", "us", "AAPL", "USD")];
        let stock = b"v_usAAPL=\"200~Apple~AAPL~100~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~20261120160000\";";
        let mut urls = Vec::new();
        let result = fetch(&plans, |url| {
            urls.push(url.to_string());
            if url.contains("qt.gtimg.cn") { Ok(stock.to_vec()) }
            else { Ok(br#"{"base":"USD","date":"2026-11-20","rates":{"CNY":6.67}}"#.to_vec()) }
        });
        assert_eq!(urls, ["https://qt.gtimg.cn/q=usAAPL,whUSDCNY", "https://api.frankfurter.dev/v1/latest?base=USD&symbols=CNY"]);
        assert!(result.failures.is_empty());
        let quote = result.quotes.get(&plans[0].id).unwrap();
        assert_eq!(quote.price.value.to_string(), "100");
        assert_eq!(quote.fx_rate.value.to_string(), "6.67");
        assert!(!quote.manual);
    }

    #[test]
    fn fetch_preserves_prior_exchange_rate_and_reports_partial_failure() {
        let mut plans = vec![plan("00000000-0000-0000-0000-000000000001", "us", "AAPL", "USD")];
        plans[0].quote = Some(serde_json::from_value(serde_json::json!({
            "price": "90", "priceDate": "2026-11-19", "fxRate": "7", "fxDate": "2026-11-18", "manual": false
        })).unwrap());
        let result = fetch(&plans, |url| if url.contains("qt.gtimg.cn") {
            Ok(b"v_usAAPL=\"200~Apple~AAPL~100~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~20261120160000\";".to_vec())
        } else { Err("网络错误".into()) });
        assert_eq!(result.quotes[&plans[0].id].fx_rate.value.to_string(), "7");
        assert_eq!(result.quotes[&plans[0].id].fx_date.to_string(), "2026-11-18");
        assert!(result.failures.iter().any(|message| message.contains("汇率")));
    }

    #[test]
    fn missing_price_or_first_exchange_rate_never_creates_a_quote() {
        let plans = vec![plan("00000000-0000-0000-0000-000000000001", "us", "AAPL", "USD")];
        let result = fetch(&plans, |url| if url.contains("qt.gtimg.cn") {
            Ok(b"v_usAAPL=\"200~Apple~AAPL~100~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~0~20261120160000\";".to_vec())
        } else { Err("网络错误".into()) });
        assert!(result.quotes.is_empty());
        assert!(result.failures.iter().any(|message| message.contains("汇率")));
        let result = fetch(&plans, |url| if url.contains("qt.gtimg.cn") {
            Ok(b"v_pv_none_match=\"1\";".to_vec())
        } else { Ok(br#"{"base":"USD","date":"2026-11-20","rates":{"CNY":6.67}}"#.to_vec()) });
        assert!(result.quotes.is_empty());
        assert!(result.failures.iter().any(|message| message.contains("未取得")));
    }

    #[test]
    fn merge_skips_changed_symbols_currencies_and_quotes() {
        let original = plan("00000000-0000-0000-0000-000000000001", "us", "AAPL", "USD");
        let quote = serde_json::from_value(serde_json::json!({
            "price": "100", "priceDate": "2026-11-20", "fxRate": "7", "fxDate": "2026-11-20", "manual": false
        })).unwrap();
        let quotes = [(original.id, quote)].into_iter().collect();
        let mut current = vec![original.clone()];
        current[0].name = "新名称".into();
        assert_eq!(merge(&[original.clone()], &mut current, &quotes), 1);
        assert_eq!(current[0].name, "新名称");
        let mut changed_symbol = vec![original.clone()];
        changed_symbol[0].code = "MSFT".into();
        assert_eq!(merge(&[original.clone()], &mut changed_symbol, &quotes), 0);
        let mut changed_currency = vec![original.clone()];
        changed_currency[0].currency = xintiao_core::espp::Currency::Hkd;
        assert_eq!(merge(&[original.clone()], &mut changed_currency, &quotes), 0);
        let mut changed_quote = vec![original.clone()];
        changed_quote[0].quote = current[0].quote.clone();
        assert_eq!(merge(&[original], &mut changed_quote, &quotes), 0);
    }

    #[test]
    #[ignore = "uses public network endpoints"]
    fn public_network_fetches_a_stock_and_exchange_rate() {
        let plans = vec![plan("00000000-0000-0000-0000-000000000001", "us", "AAPL", "USD")];
        let result = fetch_network(&plans);
        assert!(result.failures.is_empty(), "{:?}", result.failures);
        let quote = result.quotes.get(&plans[0].id).expect("missing public stock quote");
        assert!(quote.price.value > Decimal::ZERO && quote.fx_rate.value > Decimal::ZERO);
    }
}

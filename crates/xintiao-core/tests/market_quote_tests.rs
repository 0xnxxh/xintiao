mod common;

use common::*;
use xintiao_core::espp::Currency;
use xintiao_core::market_quote::{MarketQuote, MarketQuoteError, frankfurter, tencent};

// 2026-11-19 实际返回内容的节选（已转成 UTF-8；接口原文是 GBK）
const STOCK: &str = "v_usAAPL=\"200~苹果~AAPL.OQ~352.45~351.91~351.94~34209928~0~0~354.64~80~0~0~0~0~0~0~0~0~355.00~5640~0~0~0~0~0~0~0~0~~2026-11-18 16:00:01~0.54~0.15~356.42~351.47~USD~34209928\";\n";
const HONG_KONG: &str = "v_hk00700=\"100~腾讯控股~00700~349.600~372.800~361.800~37920218.0~0~0~349.600~0~0~0~0~0~0~0~0~0~349.600~0~0~0~0~0~0~0~0~0~37920218.0~2026/11/19 11:19:27~-23.200\";\n";
const MAINLAND: &str = "v_sh600519=\"1~贵州茅台~600519~1450.99~1442.66~1442.00~21435~11518~9917~1450.01~18~1450.00~25~1449.99~1~1449.50~1~1449.00~2~1451.07~3~1451.95~1~1452.00~2~1452.46~1~1453.00~1~~20261119113425~8.33\";\n";
const FX: &str = "v_whUSDCNY=\"310~美元人民币~USDCNY~6.6664~0~20261119113416~6.6678~6.6672~6.6675~6.6660~6.6664~6.6665~-0.0014~-0.02~-0.05~-0.02~-0.12~-0.92~-4.59~7.1181~6.6449~2026-11-19\";\n";

fn symbols(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn parses_stocks_and_exchange_rates() {
    let quotes = tencent::parse(format!("{STOCK}{HONG_KONG}{MAINLAND}{FX}").as_bytes()).unwrap();
    assert_eq!(
        quotes.get("usAAPL"),
        Some(&MarketQuote {
            symbol: "usAAPL".into(),
            name: Some("苹果".into()),
            price: dec("352.45"),
            date: day(2026, 11, 18),
        })
    );
    assert_eq!(quotes.get("hk00700").map(|q| q.price), Some(dec("349.6")));
    assert_eq!(quotes.get("hk00700").map(|q| q.date), Some(day(2026, 11, 19)));
    assert_eq!(quotes.get("sh600519").map(|q| q.date), Some(day(2026, 11, 19)));
    assert_eq!(quotes.get("whUSDCNY").map(|q| q.price), Some(dec("6.6664")));
    assert_eq!(quotes.get("whUSDCNY").map(|q| q.date), Some(day(2026, 11, 19)));
}

#[test]
fn decodes_original_encoding() {
    let (data, _, unmappable) = encoding_rs::GB18030.encode(STOCK);
    assert!(!unmappable);
    assert_ne!(data.as_ref(), STOCK.as_bytes());
    assert_eq!(tencent::parse(&data).unwrap().get("usAAPL").and_then(|q| q.name.as_deref()), Some("苹果"));
}

#[test]
fn unknown_symbols_are_omitted_and_changed_formats_are_rejected() {
    assert!(tencent::parse("v_pv_none_match=\"1\";\n".as_bytes()).unwrap().is_empty());
    assert_eq!(tencent::parse(format!("{STOCK}v_pv_none_match=\"1\";").as_bytes()).unwrap().len(), 1);
    for text in [
        "<html>403</html>".to_string(),
        "v_usAAPL=\"200~苹果~AAPL.OQ~352.45\";".to_string(),
        STOCK.replace("352.45", "N/A"),
        STOCK.replace("352.45", "0"),
        STOCK.replace("2026-11-18 16:00:01", "--"),
        FX.replace("20261119113416", "20261340113416"),
    ] {
        let result: Result<_, MarketQuoteError> = tencent::parse(text.as_bytes());
        assert!(result.is_err(), "应拒绝：{text}");
    }
}

#[test]
fn builds_request_urls_from_codes_only() {
    assert_eq!(
        tencent::url(&symbols(&["usAAPL", "whUSDCNY"])).as_deref(),
        Some("https://qt.gtimg.cn/q=usAAPL,whUSDCNY")
    );
    assert_eq!(tencent::url(&[]), None);
    assert_eq!(tencent::url(&symbols(&["us AAPL"])), None);
    assert_eq!(tencent::url(&symbols(&["usAAPL&x=1"])), None);
    assert_eq!(tencent::fx_symbol(Currency::Hkd), Some("whHKDCNY"));
    assert_eq!(tencent::fx_symbol(Currency::Cny), None);
    assert_eq!(
        frankfurter::url(Currency::Usd).as_deref(),
        Some("https://api.frankfurter.dev/v1/latest?base=USD&symbols=CNY")
    );
    assert_eq!(frankfurter::url(Currency::Cny), None);
}

#[test]
fn parses_fallback_rate_without_floating_point() {
    let body = r#"{"amount":1.0,"base":"HKD","date":"2026-11-18","rates":{"CNY":0.84968}}"#;
    let quote = frankfurter::parse(body.as_bytes(), Currency::Hkd).unwrap();
    assert_eq!(quote.price, dec("0.84968"));
    assert_eq!(quote.date, day(2026, 11, 18));
    for text in [
        r#"{"amount":1.0,"base":"USD","date":"2026-11-18","rates":{"CNY":0.84968}}"#,
        r#"{"amount":1.0,"base":"HKD","date":"2026-11-18","rates":{"JPY":17.2}}"#,
        r#"{"amount":1.0,"base":"HKD","date":"yesterday","rates":{"CNY":0.84968}}"#,
        r#"{"amount":1.0,"base":"HKD","date":"2026-11-18","rates":{"CNY":0}}"#,
        "not json",
    ] {
        let result: Result<_, MarketQuoteError> = frankfurter::parse(text.as_bytes(), Currency::Hkd);
        assert!(result.is_err(), "应拒绝：{text}");
    }
}

#[test]
fn fallback_uses_only_the_cny_number_inside_rates() {
    let data = br#"{"CNY":99,"base":"USD","date":"2026-11-20","rates":{"CNY":6.678901234567890123}}"#;
    let quote = frankfurter::parse(data, Currency::Usd).unwrap();
    assert_eq!(quote.price, dec("6.678901234567890123"));
    let invalid = br#"{"CNY":6.67,"base":"USD","date":"2026-11-20","rates":{"CNY":"wrong"}}"#;
    assert!(frankfurter::parse(invalid, Currency::Usd).is_err());
}

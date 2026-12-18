use std::path::PathBuf;

use serde_json::{Value, json};
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::project;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn store() -> PolicyStore {
    PolicyStore::new(data_dir(), std::env::temp_dir().join("xintiao-wasm-tests-no-downloads"))
}

fn call(request: Value) -> Result<Value, String> {
    let reply: Value = serde_json::from_slice(&xintiao_wasm::call(request.to_string().as_bytes())).unwrap();
    match (reply.get("ok"), reply.get("error")) {
        (Some(value), None) => Ok(value.clone()),
        (None, Some(Value::String(message))) => Err(message.clone()),
        _ => panic!("应答既不是 ok 也不是 error：{reply}"),
    }
}

/// 2026-11-24 是周二；东八区。
fn at(time: &str) -> Value {
    let stamp: jiff::Timestamp = format!("2026-11-24T{time}+08:00").parse().unwrap();
    json!(stamp.as_millisecond())
}

fn beijing_profile() -> Value {
    call(json!({ "op": "newProfile", "args": { "cityId": "beijing", "monthlySalary": "30000.00", "year": 2026 } })).unwrap()
}

#[test]
fn calendar_actions_apply_ranges_and_preserve_conflicts() {
    let profile = beijing_profile();
    let apply = |profile: &Value, start: &str, end: &str, action: Value| {
        call(json!({ "op": "calendarApply", "args": { "profile": profile, "start": start, "end": end, "action": action } }))
    };
    let leave = json!({ "type": "leave", "kind": "personal", "duration": { "fullDay": {} },
        "paymentRate": "0", "includeRestDays": false, "acceptMissingHolidays": false });
    let result = apply(&profile, "2026-11-23", "2026-11-24", leave.clone()).unwrap();
    let updated = &result["profile"];
    assert_eq!(updated["leaveEntries"].as_array().unwrap().len(), 2);
    assert!(apply(updated, "2026-11-24", "2026-11-25", leave).unwrap_err().contains("已有请假"));
    let overtime = json!({ "type": "overtime", "minutes": 120, "paidNextMonth": false,
        "acceptMissingHolidays": false, "kind": null, "isCompensated": false });
    let result = apply(updated, "2026-11-24", "2026-11-25", overtime.clone()).unwrap();
    assert_eq!(result["profile"]["overtimeEntries"].as_array().unwrap().len(), 2);
    assert!(apply(&result["profile"], "2026-11-24", "2026-11-25", overtime).unwrap_err().contains("已有加班"));
    let days = call(json!({ "op": "calendarDays", "args": { "profile": result["profile"], "year": 2026, "month": 11 } })).unwrap();
    assert_eq!(days[23]["leave"], true);
    assert_eq!(days[23]["overtime"], true);
    assert!(apply(&profile, "2028-01-03", "2028-01-03", json!({
        "type": "leave", "kind": "paid", "duration": { "fullDay": {} }, "paymentRate": "1",
        "includeRestDays": false, "acceptMissingHolidays": false
    })).unwrap_err().contains("节假日未收录"));
}

#[test]
fn sick_leave_preview_uses_city_policy() {
    let profile = call(json!({ "op": "newProfile", "args": { "cityId": "beijing", "monthlySalary": "4000", "year": 2026 } })).unwrap();
    let preview = call(json!({ "op": "sickPreview", "args": { "profile": profile, "request": {
        "start": "2026-11-23", "end": "2026-11-23", "duration": { "fullDay": {} },
        "paymentRate": "0.4", "includeRestDays": true
    } } })).unwrap();
    assert_eq!(preview["days"][0]["guidance"]["monthlyFloor"], "2032.00");
    assert_eq!(preview["days"][0]["guidance"]["belowFloor"], true);
}

fn clock(profile: &Value, now_ms: Value) -> Value {
    json!({ "profile": profile, "nowMs": now_ms, "offsetSeconds": 28800, "basis": "netCash" })
}

#[test]
fn cities_come_from_the_embedded_catalog() {
    let cities = call(json!({ "op": "cities" })).unwrap();
    assert_eq!(cities, serde_json::to_value(store().available_cities().unwrap()).unwrap());
    assert!(cities.as_array().unwrap().iter().any(|city| city["id"] == "beijing" && city["name"] == "北京"));
}

#[test]
fn embedded_holidays_cover_every_year_in_the_data_index() {
    let indexed: Vec<i32> = store().index().unwrap().holidays.iter().map(|h| h.year).collect();
    assert_eq!(
        xintiao_wasm::embedded_holiday_years().unwrap(),
        indexed,
        "data/index.json 新增年份后须同步嵌入 crates/xintiao-wasm/src/engine.rs"
    );
}

#[test]
fn new_profile_matches_the_desktop_onboarding_defaults() {
    let profile: UserProfile = serde_json::from_value(beijing_profile()).unwrap();
    let mut expected = UserProfile::new("beijing", xintiao_core::Money::from_yuan(30_000));
    expected.start_year = Some(2026);
    expected.last_annual_review_year = Some(2026);
    assert_eq!(profile, expected);
    let unknown = call(json!({ "op": "newProfile", "args": { "cityId": "nowhere", "monthlySalary": "30000.00", "year": 2026 } }));
    assert!(unknown.unwrap_err().contains("nowhere"));
    let unpaid = call(json!({ "op": "newProfile", "args": { "cityId": "beijing", "monthlySalary": "0.00", "year": 2026 } }));
    assert_eq!(unpaid.unwrap_err(), "请填写大于 0 的税前月薪。");
}

#[test]
fn view_months_equal_the_core_projection() {
    let profile_json = beijing_profile();
    let view = call(json!({ "op": "view", "args": clock(&profile_json, at("15:00:00")) })).unwrap();

    let store = store();
    let (national, city) = (store.national().unwrap(), store.city("beijing").unwrap());
    let profile: UserProfile = serde_json::from_value(profile_json).unwrap();
    let input = profile.year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    let months = project(&input, &city, &national.tax_rules).unwrap();

    assert_eq!(view["months"], serde_json::to_value(&months).unwrap());
    assert_eq!(view["year"], 2026);
    assert_eq!(view["cityName"], "北京");
    assert_eq!(view["holidaysMissing"], false);
    assert_eq!(view["annualBill"]["bill"]["employmentMonths"], 12);
    assert_eq!(view["annualBill"]["bill"]["netCash"], "252091.20");
    assert_eq!(view["annualTrend"].as_array().unwrap().len(), 12);
    assert_eq!(view["annualTrendError"], Value::Null);
}

#[test]
fn tick_follows_the_work_schedule() {
    let profile = beijing_profile();
    let tick = |time: &str| call(json!({ "op": "tick", "args": clock(&profile, at(time)) })).unwrap();

    let working = tick("15:00:00");
    assert_eq!(working["today"], "2026-11-24");
    assert_eq!(working["dashboard"]["snapshot"]["state"]["kind"], "working");
    assert_eq!(working["earning"], true);
    // 09:30 上班，午休 1 小时不计薪：15:00 已过 4.5 个带薪小时，全天 8 小时
    assert_eq!(working["dashboard"]["snapshot"]["paidSecondsToday"], 16200);
    assert_eq!(working["dayProgress"], 0.5625);
    assert_eq!(working["dashboard"], working["dashboards"]["netCash"]);
    let gross: f64 = working["dashboards"]["gross"]["snapshot"]["today"].as_str().unwrap().parse().unwrap();
    let net: f64 = working["dashboards"]["netCash"]["snapshot"]["today"].as_str().unwrap().parse().unwrap();
    assert!(gross > net && net > 0.0);

    let lunch = tick("12:30:00");
    assert_eq!(lunch["dashboard"]["snapshot"]["state"]["kind"], "lunchBreak");
    assert_eq!(lunch["earning"], false);
    assert_eq!(tick("08:00:00")["dashboard"]["snapshot"]["state"]["kind"], "beforeWork");
    assert_eq!(tick("20:00:00")["dashboard"]["snapshot"]["state"]["kind"], "offWork");
}

#[test]
fn tick_uses_the_callers_utc_offset() {
    let profile = beijing_profile();
    // 同一时刻，在 UTC 时区是 07:00（上班前），在东八区是 15:00（工作中）
    let mut args = clock(&profile, at("15:00:00"));
    args["offsetSeconds"] = json!(0);
    let tick = call(json!({ "op": "tick", "args": args })).unwrap();
    assert_eq!(tick["dashboard"]["snapshot"]["state"]["kind"], "beforeWork");
}

#[test]
fn payslip_describes_the_requested_month() {
    let profile = beijing_profile();
    let mut args = clock(&profile, at("15:00:00"));
    args["month"] = json!(11);
    let payslip = call(json!({ "op": "payslip", "args": args })).unwrap();
    assert!(payslip["text"].as_str().unwrap().contains("2026"));
    assert_eq!(payslip["flow"]["netCash"], "19597.60");
    assert_eq!(payslip["canShowComposition"], true);
    args["month"] = json!(13);
    assert_eq!(call(json!({ "op": "payslip", "args": args })).unwrap_err(), "13 月没有可显示的工资估算。");
}

#[test]
fn problems_are_reported_instead_of_amounts() {
    let mut profile = beijing_profile();
    profile["cityID"] = json!("nowhere");
    let error = call(json!({ "op": "view", "args": clock(&profile, at("15:00:00")) })).unwrap_err();
    assert_eq!(error, "政策库不包含城市「nowhere」，请在设置中重新选择工作城市。");

    let mut profile = beijing_profile();
    profile["startMonth"] = json!(13);
    let error = call(json!({ "op": "view", "args": clock(&profile, at("15:00:00")) })).unwrap_err();
    assert_eq!(error, "入职月份必须在 1~12 之间");

    assert!(call(json!({ "op": "noSuchOp" })).unwrap_err().contains("noSuchOp"));
    let reply: Value = serde_json::from_slice(&xintiao_wasm::call(b"not json")).unwrap();
    assert!(reply["error"].as_str().unwrap().starts_with("请求格式不正确"));
}

#[test]
fn bonus_comparison_matches_the_core_and_requires_confirmed_eligibility() {
    let profile_json = beijing_profile();
    let mut args = clock(&profile_json, at("15:00:00"));
    args["amount"] = json!("50000.00");
    args["month"] = json!(12);
    args["eligible"] = json!(false);
    assert_eq!(
        call(json!({ "op": "compareBonus", "args": args })).unwrap_err(),
        "请先确认单独计税资格及本年度使用情况。"
    );
    args["eligible"] = json!(true);
    let comparison = call(json!({ "op": "compareBonus", "args": args })).unwrap();

    let store = store();
    let (national, city) = (store.national().unwrap(), store.city("beijing").unwrap());
    let profile: UserProfile = serde_json::from_value(profile_json).unwrap();
    let input = profile.year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    let expected = xintiao_core::bonus::BonusComparison::calculate(
        xintiao_core::Money::from_yuan(50_000), 12, &input, &city, &national.tax_rules,
        national.bonus_policy.as_ref().unwrap(),
    ).unwrap();
    assert_eq!(comparison, serde_json::to_value(expected).unwrap());
    assert_eq!(comparison["separateTax"], "4790.00");

    args["month"] = json!(0);
    assert_eq!(call(json!({ "op": "compareBonus", "args": args })).unwrap_err(), "奖金发放月份须在入职月份及以后");
}

#[test]
fn bonus_records_update_the_projection_and_preserve_the_profile() {
    let profile = beijing_profile();
    let mut args = clock(&profile, at("15:00:00"));
    args["month"] = json!(12);
    args["name"] = json!(" 年终奖 ");
    args["amount"] = json!("50000.00");
    args["method"] = json!("separate");
    args["eligible"] = json!(false);
    assert!(call(json!({ "op": "saveBonus", "args": args })).unwrap_err().contains("确认"));
    args["eligible"] = json!(true);
    args["month"] = json!(0);
    assert!(call(json!({ "op": "saveBonus", "args": args })).is_err());
    args["month"] = json!(12);
    args["amount"] = json!("100000001.00");
    assert!(call(json!({ "op": "saveBonus", "args": args })).is_err());
    args["amount"] = json!("50000.00");
    let saved = call(json!({ "op": "saveBonus", "args": args })).unwrap();
    let entry = &saved["bonusEntries"][0];
    assert_eq!(entry["name"], "年终奖");
    assert_eq!(saved["monthlySalary"], profile["monthlySalary"]);
    let with_bonus = call(json!({ "op": "view", "args": clock(&saved, at("15:00:00")) })).unwrap();
    let baseline = call(json!({ "op": "view", "args": clock(&profile, at("15:00:00")) })).unwrap();
    assert_ne!(with_bonus["months"][11]["netCash"], baseline["months"][11]["netCash"]);

    args["profile"] = saved.clone();
    assert!(call(json!({ "op": "saveBonus", "args": args })).unwrap_err().contains("同一年"));
    args["id"] = entry["id"].clone();
    args["amount"] = json!("60000.00");
    let edited = call(json!({ "op": "saveBonus", "args": args })).unwrap();
    assert_eq!(edited["bonusEntries"][0]["id"], entry["id"]);
    assert_eq!(edited["bonusEntries"][0]["amount"], "60000.00");
    assert!(call(json!({ "op": "removeBonus", "args": {
        "profile": edited, "id": "missing", "nowMs": at("15:00:00"), "offsetSeconds": 28800
    } })).is_err());
    let removed = call(json!({ "op": "removeBonus", "args": {
        "profile": edited, "id": entry["id"], "nowMs": at("15:00:00"), "offsetSeconds": 28800
    } })).unwrap();
    assert_eq!(removed["bonusEntries"], Value::Null);
    let after = call(json!({ "op": "view", "args": clock(&removed, at("15:00:00")) })).unwrap();
    assert_eq!(after["months"], baseline["months"]);
}

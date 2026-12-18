mod common;

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::PathBuf;

use common::*;
use xintiao_core::city_policy::PolicyDataError;
use xintiao_core::national_policy::{load_holidays, load_national};
use xintiao_core::policy_store::{FetchError, PolicyStore, PolicyStoreError, PolicyUpdateReport};
use xintiao_core::work_calendar::HolidayKind;

#[derive(Debug)]
struct FetchFailure;

impl fmt::Display for FetchFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FetchFailure")
    }
}

impl std::error::Error for FetchFailure {}

/// 每个测试一份独立的临时目录，里面放一套内置数据。
struct Fixture {
    root: PathBuf,
    store: PolicyStore,
}

impl Fixture {
    fn new() -> Fixture {
        let root = std::env::temp_dir().join(format!("xintiao-tests-{}", uuid::Uuid::new_v4()));
        let bundled = root.join("bundled");
        for (path, text) in [
            ("index.json", unified_index(1, 1, 1)),
            ("national.json", national_fixture_json()),
            ("holidays/2026.json", holiday_fixture_json()),
            ("cities.json", city_data()),
        ] {
            let file = bundled.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let store = PolicyStore::new(bundled, root.join("downloaded"));
        Fixture { root, store }
    }
}

fn unified_index(city_revision: i32, national_revision: i32, format: i32) -> String {
    let mut index: serde_json::Value = serde_json::from_slice(&fs::read(data_dir().join("index.json")).unwrap()).unwrap();
    index["formatVersion"] = format.into();
    index["national"]["revision"] = national_revision.into();
    index["cityData"]["revision"] = city_revision.into();
    index["holidays"].as_array_mut().unwrap().truncate(1);
    index.to_string()
}

fn city_data() -> String {
    fs::read_to_string(data_dir().join("cities.json")).unwrap()
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn fetcher(files: &[(&str, String)]) -> impl FnMut(&str) -> Result<Vec<u8>, FetchError> + use<> {
    let files: HashMap<String, String> = files.iter().map(|(path, text)| (path.to_string(), text.clone())).collect();
    move |path| match files.get(path) {
        Some(text) => Ok(text.clone().into_bytes()),
        None => Err(Box::new(FetchFailure)),
    }
}

#[test]
fn loads_bundled_data() {
    let f = Fixture::new();
    let store = &f.store;
    assert_eq!(store.national().unwrap().tax_rules.annual_table, annual_table());
    assert_eq!(store.national().unwrap().special_deductions, test_standards());
    assert_eq!(store.city("estimate-gz").unwrap().name, "广州");
    assert_eq!(
        store.holidays(2026).unwrap().unwrap().by_date().get(&day(2026, 11, 7)),
        Some(&HolidayKind::MakeupWorkday)
    );
    assert_eq!(store.holidays(2027).unwrap(), None);
    assert!(matches!(store.city("nowhere"), Err(PolicyStoreError::UnknownCity(id)) if id == "nowhere"));
}

#[test]
fn national_validation_catches_inconsistent_tables() {
    let discontinuous = national_fixture_json().replace(r#""quickDeduction": "2520""#, r#""quickDeduction": "2500""#);
    assert!(matches!(load_national(discontinuous.as_bytes()), Err(PolicyDataError::Decode(_))));
}

#[test]
fn holiday_validation() {
    let broken = holiday_fixture_json().replace("2026-11-07", "2026-11-06");
    let result: Result<_, PolicyDataError> = load_holidays(broken.as_bytes());
    assert!(result.is_err());
}

#[test]
fn nothing_to_do_when_revisions_match() {
    let f = Fixture::new();
    let report = f.store.update(fetcher(&[("index.json", unified_index(1, 1, 1))])).unwrap();
    assert_eq!(report, PolicyUpdateReport::default());
    assert!(!f.store.downloaded.exists());
}

#[test]
fn downloads_newer_revision_and_new_city() {
    let f = Fixture::new();
    let store = &f.store;
    let mut updated: serde_json::Value = serde_json::from_str(&city_data()).unwrap();
    let cities = updated["cities"].as_array_mut().unwrap();
    let guangzhou = cities.iter_mut().find(|city| city["id"] == "estimate-gz").unwrap();
    guangzhou["rent"] = "1100".into();
    let mut other = guangzhou.clone();
    other["id"] = "other".into();
    other["name"] = "测试市".into();
    cities.push(other);
    let report = store
        .update(fetcher(&[
            ("index.json", unified_index(2, 1, 1)),
            ("cities.json", updated.to_string()),
        ]))
        .unwrap();
    let mut updated = report.updated.clone();
    updated.sort();
    assert_eq!(updated, vec!["cities.json"]);
    assert!(report.failed.is_empty());
    assert_eq!(store.city("estimate-gz").unwrap().rent_deduction, yuan(1100));
    assert_eq!(store.city("other").unwrap().id, "other");
    // 再更新一次不会重复下载
    let again = store.update(fetcher(&[("index.json", unified_index(2, 1, 1))])).unwrap();
    assert!(again.updated.is_empty() && again.failed.is_empty());
}

#[test]
fn invalid_download_keeps_old_data_and_reports() {
    let f = Fixture::new();
    let store = &f.store;
    let bad = r#"{"formatVersion":1,"cities":[],"provinces":[],"inheritedCities":[]}"#;
    let report = store
        .update(fetcher(&[("index.json", unified_index(2, 2, 1)), ("cities.json", bad.into())]))
        .unwrap();
    assert!(report.updated.is_empty());
    assert!(report.failed.get("cities.json").is_some_and(|reason| reason.contains("为空")));
    assert!(report.failed.get("national.json").is_some_and(|reason| reason.contains("下载")));
    assert_eq!(store.city("estimate-gz").unwrap().rent_deduction, yuan(1500));
    assert_eq!(store.index().unwrap().city_data.revision, 1);
    assert_eq!(store.index().unwrap().national.revision, 1);
}

#[test]
fn newer_format_asks_for_app_upgrade() {
    let f = Fixture::new();
    let store = &f.store;
    let report = store.update(fetcher(&[("index.json", unified_index(1, 1, 2))])).unwrap();
    assert!(report.needs_app_upgrade);
    let newer = city_data().replacen(r#""formatVersion": 1"#, r#""formatVersion": 2"#, 1);
    let report2 = store
        .update(fetcher(&[("index.json", unified_index(2, 1, 1)), ("cities.json", newer)]))
        .unwrap();
    assert!(report2.needs_app_upgrade);
    assert!(report2.failed.contains_key("cities.json"));
    assert_eq!(store.city("estimate-gz").unwrap().format_version, 1);
}

#[test]
fn unreachable_index_fails() {
    let f = Fixture::new();
    let result = f.store.update(fetcher(&[]));
    assert!(matches!(result, Err(PolicyStoreError::Fetch(message)) if message == "FetchFailure"));
}

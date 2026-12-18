mod common;

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use common::*;
use xintiao_core::contributions::ContributionLine;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::{DayType, HolidayKind, HolidaysByYear, WorkCalendar};
use xintiao_core::year_projection::{MonthResult, project};
use xintiao_core::Money;

fn store() -> PolicyStore {
    PolicyStore::new(data_dir(), std::env::temp_dir().join(format!("xintiao-no-downloads-{}", uuid::Uuid::new_v4())))
}

/// 用正式数据推演某个城市 2026 年全年。
fn project_city(profile: &UserProfile, city_id: &str) -> Vec<Option<MonthResult>> {
    let store = store();
    let national = store.national().unwrap();
    let city = store.city(city_id).unwrap();
    let input =
        profile.year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    project(&input, &city, &national.tax_rules).unwrap()
}

fn by_id(month: &MonthResult) -> HashMap<&str, &ContributionLine> {
    month.contributions.iter().map(|l| (l.item_id.as_str(), l)).collect()
}

fn json_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            json_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "json") {
            found.push(path);
        }
    }
}

// 仓库 data/ 目录下的正式数据必须全部通过校验（规格 3.1 的自动检查）。

#[test]
fn every_indexed_file_loads_and_matches_index() {
    let store = store();
    let index = store.index().unwrap();
    store.national().unwrap();
    let cities = store.available_cities().unwrap();
    assert!(!cities.is_empty());
    for c in &cities {
        let city = store.city(&c.id).unwrap();
        assert_eq!(city.id, c.id);
        assert_eq!(city.name, c.name);
    }
    for h in &index.holidays {
        assert_eq!(store.holidays(h.year).unwrap().map(|y| y.year), Some(h.year));
    }
}

/// 正式数据文件必须登记在索引中；草稿不进入运行时索引。
#[test]
fn no_unindexed_files() {
    let index = store().index().unwrap();
    let mut indexed: BTreeSet<String> = index.entries().iter().map(|e| e.path.clone()).collect();
    indexed.insert("index.json".into());
    let root = data_dir();
    let mut found = Vec::new();
    json_files(&root, &mut found);
    let files: BTreeSet<String> = found
        .iter()
        .map(|p| p.strip_prefix(&root).unwrap().to_str().unwrap().replace('\\', "/"))
        .filter(|p| !p.starts_with("drafts/"))
        .collect();
    assert_eq!(files, indexed);
}

/// 每个城市都能算出当年全年结果（政策版本覆盖全年、免税上限齐全）。
#[test]
fn every_city_projects_current_data_year() {
    let store = store();
    let national = store.national().unwrap();
    for c in &store.available_cities().unwrap() {
        let city = store.city(&c.id).unwrap();
        for salary in [yuan(3_000), yuan(30_000), yuan(200_000)] {
            let profile = UserProfile::new(c.id.clone(), salary);
            let input = profile
                .year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new())
                .unwrap();
            let months = project(&input, &city, &national.tax_rules).unwrap();
            assert_eq!(months.iter().flatten().count(), 12);
        }
    }
}

/// 苏州，月薪 30,000，2026 年 1 月，按官方数字手算：
/// 社保基数封顶 25,127：养老 2,010.16、医疗 502.54 + 5、失业 125.64（125.635 进位）；
/// 公积金基数 30,000 × 12% = 3,600。个人合计 6,243.34。
/// 应纳税所得额 30,000 − 5,000 − 6,243.34 = 18,756.66，× 3% = 562.70。
#[test]
fn suzhou_hand_calculation() {
    let months = project_city(&UserProfile::new("suzhou", yuan(30_000)), "suzhou");
    let jan = months[0].as_ref().unwrap();
    let lines = by_id(jan);
    assert_eq!(lines["pension"].employee, fen(201_016));
    assert_eq!(lines["medical"].employee, fen(50_754));
    assert_eq!(lines["unemployment"].employee, fen(12_564));
    assert_eq!(lines["housing-fund"].employee, yuan(3_600));
    assert_eq!(jan.employee_insurance, fen(624_334));
    assert_eq!(jan.tax.tax, fen(56_270));
    assert_eq!(jan.net_cash, fen(3_000_000 - 624_334 - 56_270));
}

// BeijingDataTests

/// 北京，月薪 30,000，2026 年 1 月，按官方数字手算（基数 30,000 未超上限 35,811）：
/// 养老 2,400、医疗 600 + 3、失业 150、公积金 3,600，个人合计 6,753。
/// 应纳税所得额 30,000 − 5,000 − 6,753 = 18,247，× 3% = 547.41。
#[test]
fn beijing_hand_calculation() {
    let months = project_city(&UserProfile::new("beijing", yuan(30_000)), "beijing");
    let jan = months[0].as_ref().unwrap();
    assert_eq!(jan.employee_insurance, yuan(6_753));
    assert_eq!(jan.tax.tax, fen(54_741));
    assert_eq!(jan.net_cash, fen(2_269_959));
    // 月薪 50,000：7 月起养老基数上限由 35,811 变为 36,348
    let h = project_city(&UserProfile::new("beijing", yuan(50_000)), "beijing");
    assert_eq!(by_id(h[5].as_ref().unwrap())["pension"].employee, fen(286_488));
    assert_eq!(by_id(h[6].as_ref().unwrap())["pension"].employee, fen(290_784));
}

// ShanghaiDataTests
// 上海，2026 年，按官方数字手算。公积金默认各 7%，单位、个人各自四舍五入到元
// （与沪公积金管委会〔2025〕8号、〔2026〕3号的月缴存额上下限表一致）。

/// 月薪 30,000（未超上限 37,302）：养老 2,400、医疗 600、失业 150、公积金 2,100，个人合计 5,250。
/// 应纳税所得额 30,000 − 5,000 − 5,250 = 19,750，× 3% = 592.50。
#[test]
fn shanghai_hand_calculation() {
    let months = project_city(&UserProfile::new("shanghai", yuan(30_000)), "shanghai");
    let jan = months[0].as_ref().unwrap();
    let lines = by_id(jan);
    assert_eq!(lines["pension"].employee, yuan(2_400));
    assert_eq!(lines["medical"].employee, yuan(600));
    assert_eq!(lines["medical"].employer, yuan(2_700)); // 9%，已含生育
    assert_eq!(lines["unemployment"].employee, yuan(150));
    assert_eq!(lines["housing-fund"].employee, yuan(2_100));
    assert!(!lines.contains_key("supplemental-housing-fund")); // 自愿参加，默认不计
    assert_eq!(jan.employee_insurance, yuan(5_250));
    assert_eq!(jan.tax.tax, fen(59_250));
    assert_eq!(jan.net_cash, fen(2_415_750));
}

/// 月薪 50,000：7 月起上限由 37,302 变为 37,731。
/// 养老 37,302 × 8% = 2,984.16 → 37,731 × 8% = 3,018.48；
/// 公积金 37,302 × 7% = 2,611.14 取 2,611 → 37,731 × 7% = 2,641.17 取 2,641（官方表上限 5,222 / 5,282 的一半）。
#[test]
fn shanghai_caps_change_in_july() {
    let months = project_city(&UserProfile::new("shanghai", yuan(50_000)), "shanghai");
    let line = |m: usize, id: &str| -> &ContributionLine {
        months[m - 1].as_ref().unwrap().contributions.iter().find(|l| l.item_id == id).unwrap()
    };
    assert_eq!(line(6, "pension").employee, fen(298_416));
    assert_eq!(line(7, "pension").employee, fen(301_848));
    assert_eq!(line(6, "housing-fund").employee, yuan(2_611));
    assert_eq!(line(6, "housing-fund").employer, yuan(2_611));
    assert_eq!(line(7, "housing-fund").employee, yuan(2_641));
    assert_eq!(months[6].as_ref().unwrap().housing_fund_taxable, Money::ZERO);
}

/// 开启补充公积金（默认各 5%）：37,731 × 5% = 1,886.55 取 1,887（官方表上限 3,774 的一半）。
/// 公积金 7% + 补充 5% 合计 12%。个人实缴 2,641 + 1,887 = 4,528，免税上限 37,731 × 12% = 4,527.72，
/// 两项各自取整后比上限多出 0.28 元；引擎按规格 3.1 把超出部分计税，不替取整做特殊处理。
#[test]
fn shanghai_supplemental_fund() {
    let mut profile = UserProfile::new("shanghai", yuan(50_000));
    profile.enabled_optional_items = BTreeSet::from(["supplemental-housing-fund".to_string()]);
    let months = project_city(&profile, "shanghai");
    let jul = months[6].as_ref().unwrap();
    let sup = jul.contributions.iter().find(|l| l.item_id == "supplemental-housing-fund").unwrap();
    assert_eq!(sup.employee, yuan(1_887));
    assert_eq!(sup.employer, yuan(1_887));
    assert_eq!(jul.housing_fund_deposit, yuan((2_641 + 1_887) * 2));
    assert_eq!(jul.housing_fund_taxable, fen(28));
}

// RepositoryHolidayTests

/// 工作日天数按国务院办公厅 2026、2027 年放假通知手工数出。
#[test]
fn workday_counts_follow_the_notices() {
    let store = store();
    let h26 = store.holidays(2026).unwrap().expect("应有 2026 年节假日数据");
    let cal = WorkCalendar { holidays: h26.by_date(), ..Default::default() };
    // 2 月：20 个周一至周五，减 16~20、23 日共 6 天，加 14、28 日补班 = 16
    assert_eq!(cal.workdays(2026, 2).len(), 16);
    // 10 月：22 个周一至周五，减 1、2、5、6、7 日，加 10 日补班 = 18
    assert_eq!(cal.workdays(2026, 10).len(), 18);
    // 9 月：22 个，减 25 日，加 20 日补班 = 22
    assert_eq!(cal.workdays(2026, 9).len(), 22);
    assert_eq!(cal.day_type(day(2026, 10, 1)), DayType::StatutoryHoliday);
    assert_eq!(cal.day_type(day(2026, 10, 5)), DayType::AdjustedRest);
    assert_eq!(cal.day_type(day(2026, 10, 10)), DayType::MakeupWorkday);
    assert_eq!(h26.days.iter().filter(|d| d.kind == HolidayKind::Statutory).count(), 13);
    let h27 = store.holidays(2027).unwrap().expect("应有 2027 年节假日数据");
    assert_eq!(h27.days.iter().filter(|d| d.kind == HolidayKind::Statutory).count(), 13);
    assert_eq!(h27.by_date().get(&day(2027, 2, 5)), Some(&HolidayKind::Statutory)); // 除夕
    assert_eq!(h27.by_date().get(&day(2027, 2, 9)), Some(&HolidayKind::AdjustedRest));
}

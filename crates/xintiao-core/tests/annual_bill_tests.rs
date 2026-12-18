mod common;

use common::*;
use xintiao_core::Money;
use xintiao_core::bonus::{BonusEntry, BonusMethod};
use xintiao_core::contributions::InsuranceSettings;
use xintiao_core::payroll_flow::AnnualBill;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{MonthChange, YearInput, project};

#[test]
fn full_year_bill_totals_monthly_results() {
    let input = YearInput::new(
        2026,
        vec![MonthChange::new(1, yuan(20_000))],
        vec![MonthChange::new(1, InsuranceSettings::new(yuan(20_000), yuan(20_000)))],
    );
    let bill = AnnualBill::new(&project(&input, &fixture_city(), &test_rules()).unwrap());
    assert_eq!(bill.employment_months, 12);
    assert_eq!(bill.gross, yuan(240_000));
    assert_eq!(bill.tax, fen(1_019_640));
    assert_eq!(bill.net_cash, fen(17_696_760));
    assert_eq!(bill.housing_fund_deposit, yuan(57_600));
    assert_eq!(bill.pension_employee, yuan(19_200));
    assert_eq!(bill.tax_rate_percent, Some(dec("4.25")));
}

#[test]
fn mid_year_bill_includes_separate_bonus_and_only_employed_months() {
    let city = fixture_city();
    let national = PolicyStore::new(
        data_dir(),
        std::env::temp_dir().join(format!("xintiao-no-downloads-{}", uuid::Uuid::new_v4())),
    )
    .national()
    .unwrap();
    let mut profile = UserProfile::new("fixture", yuan(20_000));
    profile.start_year = Some(2026);
    profile.start_month = 12;
    profile.bonus_entries = Some(vec![BonusEntry::new(2026, 12, "奖金", yuan(36_000), BonusMethod::Separate)]);
    let input =
        profile.year_input(2026, &national, &city, &YearInputOptions::default(), &HolidaysByYear::new()).unwrap();
    let months = project(&input, &city, &test_rules()).unwrap();
    let bill = AnnualBill::new(&months);
    assert_eq!(bill.employment_months, 1);
    assert_eq!(bill.gross, yuan(56_000));
    assert_eq!(bill.tax, fen(139_791));
    assert_eq!(bill.net_cash, fen(5_019_909));
    assert_eq!(bill.housing_fund_deposit, yuan(4_800));
    assert_eq!(bill.pension_employee, yuan(1_600));
    assert_eq!(bill.tax_rate_percent, Some(dec("2.50")));
}

#[test]
fn zero_or_negative_gross_has_no_tax_rate() {
    let mut input = YearInput::new(
        2026,
        vec![MonthChange::new(12, yuan(20_000))],
        vec![MonthChange::new(12, InsuranceSettings::new(yuan(20_000), yuan(20_000)))],
    );
    input.start_month = 12;
    let mut month = project(&input, &fixture_city(), &test_rules()).unwrap().swap_remove(11).expect("12 月应有结果");
    month.gross = Money::ZERO;
    assert_eq!(AnnualBill::new(&[Some(month.clone())]).tax_rate_percent, None);
    month.gross = yuan(-1);
    assert_eq!(AnnualBill::new(&[Some(month)]).tax_rate_percent, None);
    assert_eq!(AnnualBill::new(&[]).employment_months, 0);
    assert_eq!(AnnualBill::new(&[]).tax_rate_percent, None);
}

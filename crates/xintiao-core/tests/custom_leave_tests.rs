mod common;

use common::*;
use uuid::Uuid;
use xintiao_core::leave::{CustomLeaveType, LeaveBatch, LeaveBatchRequest, LeaveDuration, LeaveEntry, LeaveKind};
use xintiao_core::national_policy::NationalPolicy;
use xintiao_core::payslip_text::payslip_text;
use xintiao_core::policy_store::PolicyStore;
use xintiao_core::user_profile::{UserProfile, YearInputOptions};
use xintiao_core::work_calendar::HolidaysByYear;
use xintiao_core::year_projection::{MonthResult, project};
use xintiao_core::{CivilDate, Rate};

/// 仓库正式数据里的全国政策（没有下载目录）。
fn national() -> NationalPolicy {
    let downloaded = std::env::temp_dir().join(format!("xintiao-no-downloads-{}", Uuid::new_v4()));
    PolicyStore::new(data_dir(), downloaded).national().expect("全国政策应能加载")
}

fn no_holidays() -> HolidaysByYear {
    HolidaysByYear::new()
}

fn february(profile: &UserProfile, options: &YearInputOptions) -> MonthResult {
    let city = fixture_city();
    let input = profile.year_input(2026, &national(), &city, options, &no_holidays()).unwrap();
    project(&input, &city, &test_rules()).unwrap()[1].clone().unwrap()
}

fn custom_request<'a>(
    start: CivilDate,
    end: CivilDate,
    duration: LeaveDuration,
    payment_rate: Rate,
    custom_type: &'a CustomLeaveType,
) -> LeaveBatchRequest<'a> {
    LeaveBatchRequest {
        start,
        end,
        kind: LeaveKind::Custom,
        duration,
        payment_rate,
        include_rest_days: true,
        custom_type: Some(custom_type),
        sick_leave_start: None,
        minimum_sick_pay_city: None,
    }
}

#[test]
fn custom_record_survives_rename_deletion_and_profile_round_trip() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    let category = CustomLeaveType::new("陪护假", rate("0.5"));
    profile.custom_leave_types = Some(vec![category.clone()]);
    profile.leave_entries = Some(vec![LeaveEntry {
        custom_type_id: Some(category.id),
        custom_type_name: Some(category.name.clone()),
        ..LeaveEntry::new(day(2026, 2, 2), LeaveKind::Custom, LeaveDuration::FullDay, category.payment_rate)
    }]);
    let results = profile.leave_results(&no_holidays()).unwrap();
    let result = results.first().unwrap();
    assert_eq!(result.entry.display_name(), "陪护假");
    assert_eq!(result.deduction, yuan(400));
    profile.custom_leave_types =
        Some(vec![CustomLeaveType { id: category.id, name: "家庭假".into(), payment_rate: rate("1") }]);
    assert_eq!(profile.leave_results(&no_holidays()).unwrap()[0].entry.display_name(), "陪护假");
    assert_eq!(profile.leave_results(&no_holidays()).unwrap()[0].deduction, yuan(400));
    profile.custom_leave_types = Some(vec![]);
    let restored: UserProfile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    assert_eq!(restored, profile);
    assert_eq!(restored.leave_results(&no_holidays()).unwrap()[0].entry.display_name(), "陪护假");
    let month = february(&restored, &YearInputOptions::default());
    let baseline = february(&restored, &YearInputOptions { include_leave: false, ..Default::default() });
    assert_eq!(month.gross, baseline.gross - yuan(400));
    assert_eq!(month.employee_insurance, baseline.employee_insurance);
    assert!(payslip_text(2026, &month).contains("2026-02-02 陪护假扣款：400.00 元"));
}

#[test]
fn batch_copies_selected_custom_category_and_rejects_removed_category() {
    let mut profile = UserProfile::new("fixture", yuan(17_400));
    let category = CustomLeaveType::new("家庭假", rate("0.75"));
    profile.custom_leave_types = Some(vec![category.clone()]);
    let batch = LeaveBatch::prepare(
        &profile,
        &custom_request(day(2026, 2, 2), day(2026, 2, 3), LeaveDuration::HalfDay, category.payment_rate, &category),
        &no_holidays(),
    )
    .unwrap();
    assert_eq!(batch.entries.iter().map(LeaveEntry::display_name).collect::<Vec<_>>(), ["家庭假", "家庭假"]);
    assert_eq!(
        batch.entries.iter().map(|e| e.custom_type_id).collect::<Vec<_>>(),
        [Some(category.id), Some(category.id)]
    );
    profile.leave_entries = Some(batch.entries);
    assert_eq!(
        profile.leave_results(&no_holidays()).unwrap().iter().map(|r| r.deduction).collect::<Vec<_>>(),
        [yuan(100), yuan(100)]
    );
    profile.custom_leave_types = Some(vec![]);
    assert!(
        LeaveBatch::prepare(
            &profile,
            &custom_request(day(2026, 2, 4), day(2026, 2, 4), LeaveDuration::FullDay, category.payment_rate, &category),
            &no_holidays(),
        )
        .is_err()
    );
}

#[test]
fn validates_category_and_record_without_breaking_old_profiles() {
    let old = UserProfile::new("fixture", yuan(17_400));
    let decoded: UserProfile = serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(decoded.custom_leave_types, None);
    assert!(decoded.leave_results(&no_holidays()).unwrap().is_empty());
    let mut profile = old.clone();
    for invalid in [
        CustomLeaveType::new(" ", rate("0")),
        CustomLeaveType::new("事假", rate("0")),
        CustomLeaveType::new("家庭假", rate("2")),
        CustomLeaveType::new("假".repeat(31), rate("1")),
        CustomLeaveType::new("家庭\n假", rate("1")),
    ] {
        profile.custom_leave_types = Some(vec![invalid]);
        assert!(profile.leave_results(&no_holidays()).is_err());
    }
    let first = CustomLeaveType::new("家庭假", rate("1"));
    profile.custom_leave_types = Some(vec![first.clone(), CustomLeaveType::new(" 家庭假 ", rate("0"))]);
    assert!(profile.leave_results(&no_holidays()).is_err());
    profile.custom_leave_types = Some(vec![
        first.clone(),
        CustomLeaveType { id: first.id, name: "另一种假".into(), payment_rate: rate("1") },
    ]);
    assert!(profile.leave_results(&no_holidays()).is_err());
    profile.custom_leave_types = Some(vec![]);
    profile.leave_entries =
        Some(vec![LeaveEntry::new(day(2026, 2, 2), LeaveKind::Custom, LeaveDuration::FullDay, rate("1"))]);
    assert!(profile.leave_results(&no_holidays()).is_err());
    profile.leave_entries = Some(vec![LeaveEntry {
        custom_type_id: Some(first.id),
        custom_type_name: Some(first.name.clone()),
        ..LeaveEntry::new(day(2026, 2, 2), LeaveKind::Paid, LeaveDuration::FullDay, rate("1"))
    }]);
    assert!(profile.leave_results(&no_holidays()).is_err());
}

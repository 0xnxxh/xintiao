//! 把计算和数据错误翻译成界面上能直接读的话。措辞与桌面端 src-tauri/src/model.rs 保持一致。

use xintiao_core::city_policy::{CityPolicy, PolicyDataError};
use xintiao_core::error::{ContributionError, ProjectionError, SpecialDeductionError};
use xintiao_core::policy_store::PolicyStoreError;

pub fn projection(error: &ProjectionError, city: &CityPolicy) -> String {
    match error {
        ProjectionError::InvalidInput(message) => message.clone(),
        ProjectionError::NoExemptBaseCap(date) => format!(
            "政策数据缺少 {} 年 {} 月的公积金免税基数上限，当地新标准可能尚未公布或收录，暂时无法计算。",
            date.year, date.month
        ),
        ProjectionError::Contribution(ContributionError::NoVersion { item_id, date }) => {
            let name = city.items.iter().find(|item| &item.id == item_id).map_or(item_id, |item| &item.name);
            format!(
                "政策数据缺少 {} 年 {} 月「{name}」的缴费标准，当地新标准可能尚未公布或收录，暂时无法计算。",
                date.year, date.month
            )
        }
        ProjectionError::SpecialDeduction(SpecialDeductionError::LoanAndRentOverlap { month }) => {
            format!("{month} 月同时有住房贷款利息和住房租金扣除，两者只能选一个。")
        }
        ProjectionError::SpecialDeduction(SpecialDeductionError::SharedElderlyAmountExceedsCap { cap }) => {
            format!("赡养老人分摊额超过上限 ¥ {}。", cap.decimal_string())
        }
        ProjectionError::SpecialDeduction(SpecialDeductionError::InvalidMonths) => "专项附加扣除的起止月份无效。".into(),
    }
}

pub fn store(error: &PolicyStoreError) -> String {
    match error {
        PolicyStoreError::UnknownCity(id) => format!("政策库不包含城市「{id}」，请在设置中重新选择工作城市。"),
        PolicyStoreError::Data(error) => data(error),
        other => other.to_string(),
    }
}

pub fn data(error: &PolicyDataError) -> String {
    match error {
        PolicyDataError::UnsupportedFormat { found, supported } => {
            format!("政策数据格式版本 {found} 高于本版支持的 {supported}，请更新薪跳。")
        }
        PolicyDataError::Invalid(issues) => format!("政策数据校验未通过：{}。", issues.join("；")),
        other => other.to_string(),
    }
}

use serde::{Deserialize, Serialize};

/// 打开下拉面板和主窗口前是否需要验证身份（规格 3.11）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UnlockPolicy {
    Off,
    EveryTime,
    After1Minute,
    After5Minutes,
    After15Minutes,
}

impl UnlockPolicy {
    pub const ALL: [UnlockPolicy; 5] = [
        UnlockPolicy::Off,
        UnlockPolicy::EveryTime,
        UnlockPolicy::After1Minute,
        UnlockPolicy::After5Minutes,
        UnlockPolicy::After15Minutes,
    ];

    /// 距上次验证不超过这个秒数时不再验证；None 表示不适用（关闭或每次都验证）
    fn grace_seconds(self) -> Option<f64> {
        match self {
            UnlockPolicy::Off | UnlockPolicy::EveryTime => None,
            UnlockPolicy::After1Minute => Some(60.0),
            UnlockPolicy::After5Minutes => Some(300.0),
            UnlockPolicy::After15Minutes => Some(900.0),
        }
    }

    /// `seconds_since_last`：距上次验证成功的秒数；本次运行还没验证过为 None
    pub fn requires_authentication(self, seconds_since_last: Option<f64>) -> bool {
        match self {
            UnlockPolicy::Off => false,
            UnlockPolicy::EveryTime => true,
            _ => match (seconds_since_last, self.grace_seconds()) {
                // NaN 视为需要验证
                (Some(elapsed), Some(grace)) => !(elapsed >= 0.0 && elapsed <= grace),
                _ => true,
            },
        }
    }
}

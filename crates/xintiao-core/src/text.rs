//! 名称类文本的共用检查。

/// 控制字符（Cc）以及常见的不可见格式字符（Cf）。
pub(crate) fn has_control_characters(text: &str) -> bool {
    text.chars().any(|c| {
        c.is_control()
            || matches!(c,
                '\u{00AD}' | '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}')
    })
}

/// 去掉首尾空白后为 1 至 30 个字符，且不含控制字符。
pub(crate) fn valid_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty() && trimmed.chars().count() <= 30 && !has_control_characters(name)
}

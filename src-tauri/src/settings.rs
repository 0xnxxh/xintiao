//! 显示偏好。不含薪资数据，明文保存在应用数据目录的 settings.json。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use xintiao_core::unlock_policy::UnlockPolicy;
use xintiao_core::user_profile::AmountBasis;
use xintiao_core::CivilDate;
use crate::shortcuts::ShortcutSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MenuBarStyle {
    Amount,
    IconAmount,
    Icon,
    Progress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TotalsDisplay {
    Hidden,
    Collapsed,
    Expanded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    pub theme: String,
    pub amount_motion: AmountMotion,
    pub amount_font: AmountFont,
}

impl<'de> Deserialize<'de> for Appearance {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", default, deny_unknown_fields)]
        struct SavedAppearance {
            theme: String,
            amount_motion: AmountMotion,
            amount_font: AmountFont,
            #[serde(rename = "accent")]
            _accent: Option<serde::de::IgnoredAny>,
            #[serde(rename = "secondary")]
            _secondary: Option<serde::de::IgnoredAny>,
            #[serde(rename = "background")]
            _background: Option<serde::de::IgnoredAny>,
        }
        impl Default for SavedAppearance {
            fn default() -> Self {
                Self { theme: "auto".into(), amount_motion: AmountMotion::default(), amount_font: AmountFont::default(), _accent: None, _secondary: None, _background: None }
            }
        }
        let saved = SavedAppearance::deserialize(deserializer)?;
        Ok(Self { theme: saved.theme, amount_motion: saved.amount_motion, amount_font: saved.amount_font })
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AmountMotion {
    #[default]
    Heartbeat,
    Continuous,
    SplitFlap,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AmountFont {
    #[default]
    System,
    Tall,
    Serif,
    Monospace,
}

impl Default for Appearance {
    fn default() -> Self {
        Self { theme: "auto".into(), amount_motion: AmountMotion::default(), amount_font: AmountFont::default() }
    }
}

impl Appearance {
    pub fn validate(&self) -> Result<(), String> {
        if !["auto", "light", "dark"].contains(&self.theme.as_str()) {
            return Err("不支持此主题。".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub basis: AmountBasis,
    pub basis_tabs: Vec<AmountBasis>,
    pub show_basis_tabs: bool,
    pub keep_in_dock: bool,
    pub menu_bar_style: MenuBarStyle,
    pub totals_display: TotalsDisplay,
    /// 用户手动关掉了面板的「完善信息」提示
    pub completeness_dismissed: bool,
    pub blurred: bool,
    pub unlock_policy: UnlockPolicy,
    pub quote_auto_refresh: bool,
    pub quote_auto_refresh_day: Option<CivilDate>,
    pub payday_reminder_enabled: bool,
    pub auto_blur_on_screen_unlock: bool,
    pub auto_blur_on_external_display: bool,
    pub hide_from_capture: bool,
    pub unblur_requires_auth: bool,
    pub shortcuts: ShortcutSettings,
    pub appearance: Appearance,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            basis: AmountBasis::Gross,
            basis_tabs: vec![AmountBasis::Gross, AmountBasis::NetCash, AmountBasis::NetWithHousingFund],
            show_basis_tabs: false,
            keep_in_dock: false,
            menu_bar_style: MenuBarStyle::Amount,
            totals_display: TotalsDisplay::Hidden,
            completeness_dismissed: false,
            blurred: false,
            unlock_policy: UnlockPolicy::Off,
            quote_auto_refresh: true,
            quote_auto_refresh_day: None,
            payday_reminder_enabled: false,
            auto_blur_on_screen_unlock: false,
            auto_blur_on_external_display: false,
            hide_from_capture: true,
            unblur_requires_auth: false,
            shortcuts: ShortcutSettings::default(),
            appearance: Appearance::default(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if self.basis_tabs.is_empty() || !self.basis_tabs.contains(&self.basis)
            || self.basis_tabs.iter().enumerate().any(|(index, basis)| self.basis_tabs[..index].contains(basis)) {
            return Err("显示的金额口径须包含默认口径，且不能重复。".into());
        }
        self.appearance.validate()
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    pub basis: Option<AmountBasis>,
    pub basis_tabs: Option<Vec<AmountBasis>>,
    pub show_basis_tabs: Option<bool>,
    pub keep_in_dock: Option<bool>,
    pub menu_bar_style: Option<MenuBarStyle>,
    pub totals_display: Option<TotalsDisplay>,
    pub blurred: Option<bool>,
    pub expected_blur_generation: Option<u64>,
    pub unlock_policy: Option<UnlockPolicy>,
    pub unblur_requires_auth: Option<bool>,
    pub quote_auto_refresh: Option<bool>,
    pub auto_blur_on_screen_unlock: Option<bool>,
    pub auto_blur_on_external_display: Option<bool>,
    pub appearance: Option<Appearance>,
}

impl SettingsPatch {
    pub fn apply(self, settings: &mut Settings) {
        if let Some(value) = self.basis { settings.basis = value; }
        if let Some(value) = self.basis_tabs { settings.basis_tabs = value; }
        if let Some(value) = self.show_basis_tabs { settings.show_basis_tabs = value; }
        if let Some(value) = self.keep_in_dock { settings.keep_in_dock = value; }
        if let Some(value) = self.menu_bar_style { settings.menu_bar_style = value; }
        if let Some(value) = self.totals_display { settings.totals_display = value; }
        if let Some(value) = self.blurred { settings.blurred = value; }
        if let Some(value) = self.unlock_policy { settings.unlock_policy = value; }
        if let Some(value) = self.unblur_requires_auth { settings.unblur_requires_auth = value; }
        if let Some(value) = self.quote_auto_refresh { settings.quote_auto_refresh = value; }
        if let Some(value) = self.auto_blur_on_screen_unlock { settings.auto_blur_on_screen_unlock = value; }
        if let Some(value) = self.auto_blur_on_external_display { settings.auto_blur_on_external_display = value; }
        if let Some(value) = self.appearance { settings.appearance = value; }
    }
}

#[derive(Debug, Clone)]
pub struct SettingsFile {
    path: PathBuf,
}

impl SettingsFile {
    pub fn new(path: PathBuf) -> SettingsFile {
        SettingsFile { path }
    }

    /// 文件不存在时用默认值；文件存在但读不出来会报错。
    pub fn load(&self) -> Result<Settings, String> {
        if !self.path.exists() {
            return Ok(Settings::default());
        }
        let data = fs::read(&self.path).map_err(|e| format!("读取显示设置失败：{e}"))?;
        let mut settings: Settings = serde_json::from_slice(&data).map_err(|e| format!("显示设置文件无法解析：{e}"))?;
        if ["mint", "coral", "violet", "ocean", "custom"].contains(&settings.appearance.theme.as_str()) {
            settings.appearance.theme = "auto".into();
        }
        Ok(settings)
    }

    pub fn save(&self, settings: &Settings) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(settings).map_err(|e| format!("保存显示设置失败：{e}"))?;
        if let Some(parent) = self.path.parent().filter(|p| !Path::exists(p)) {
            fs::create_dir_all(parent).map_err(|e| format!("保存显示设置失败：{e}"))?;
        }
        let temporary = self.path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temporary)
            .map_err(|error| format!("保存显示设置失败：{error}"))?;
        let result = (|| -> Result<(), std::io::Error> {
            file.write_all(&json)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, &self.path)
        })();
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary);
            return Err(format!("保存显示设置失败：{error}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_defaults_and_constraints() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.keep_in_dock);
        assert!(!settings.show_basis_tabs);
        assert_eq!(settings.basis_tabs.len(), 3);
        assert_eq!(settings.totals_display, TotalsDisplay::Hidden);
        let saved: Settings = serde_json::from_str(r#"{"totalsDisplay":"expanded","showBasisTabs":true}"#).unwrap();
        assert_eq!(saved.totals_display, TotalsDisplay::Expanded);
        assert!(saved.show_basis_tabs);
        assert!(settings.validate().is_ok());

        let mut invalid = settings.clone();
        invalid.basis_tabs.clear();
        assert!(invalid.validate().is_err());
        invalid = settings.clone();
        invalid.basis_tabs = vec![AmountBasis::NetCash];
        assert!(invalid.validate().is_err());
        invalid = settings.clone();
        invalid.basis_tabs.push(AmountBasis::Gross);
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn retired_themes_load_as_system_and_are_not_saved() {
        let path = std::env::temp_dir().join(format!("xintiao-retired-theme-{}.json", uuid::Uuid::new_v4()));
        let file = SettingsFile::new(path.clone());
        fs::write(&path, r##"{"appearance":{"theme":"custom","accent":"#123456","secondary":"#abcdef","background":"data:image/png;base64,aGVsbG8=","amountMotion":"splitFlap"}}"##).unwrap();
        let settings = file.load().unwrap();
        assert_eq!(settings.appearance.theme, "auto");
        assert_eq!(settings.appearance.amount_motion, AmountMotion::SplitFlap);
        file.save(&settings).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(saved["appearance"].get("background").is_none());
        assert!(saved["appearance"].get("accent").is_none());
        assert!(saved["appearance"].get("secondary").is_none());
        assert!(Appearance { theme: "mint".into(), ..Appearance::default() }.validate().is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn appearance_round_trips_and_rejects_invalid_values() {
        let path = std::env::temp_dir().join(format!("xintiao-appearance-{}.json", uuid::Uuid::new_v4()));
        let file = SettingsFile::new(path.clone());
        let appearance = Appearance {
            theme: "dark".into(),
            amount_motion: AmountMotion::SplitFlap,
            ..Appearance::default()
        };
        appearance.validate().unwrap();
        let mut settings = Settings::default();
        let patch: SettingsPatch = serde_json::from_value(serde_json::json!({ "appearance": appearance })).unwrap();
        patch.apply(&mut settings);
        file.save(&settings).unwrap();
        assert_eq!(file.load().unwrap().appearance, appearance);
        assert!(Appearance { theme: "unknown".into(), ..appearance }.validate().is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn older_settings_gain_system_appearance_by_default() {
        let settings: Settings = serde_json::from_str(r#"{"blurred":true}"#).unwrap();
        assert!(settings.blurred);
        assert_eq!(settings.appearance, Appearance::default());
        assert_eq!(settings.appearance.theme, "auto");
    }

    #[test]
    fn amount_motion_round_trips_and_old_appearance_uses_heartbeat() {
        let old: Appearance = serde_json::from_str(r##"{"theme":"dark","accent":"#303236","background":null}"##).unwrap();
        assert_eq!(old.amount_motion, AmountMotion::Heartbeat);
        for mode in [AmountMotion::Heartbeat, AmountMotion::Continuous, AmountMotion::SplitFlap] {
            let appearance = Appearance { amount_motion: mode, ..old.clone() };
            let json = serde_json::to_string(&appearance).unwrap();
            assert_eq!(serde_json::from_str::<Appearance>(&json).unwrap(), appearance);
        }
        assert!(serde_json::from_str::<Appearance>(r##"{"theme":"dark","accent":"#303236","background":null,"amountMotion":"unknown"}"##).is_err());
    }

    #[test]
    fn amount_font_round_trips_and_old_appearance_uses_system() {
        let old: Appearance = serde_json::from_str(r#"{"theme":"dark","amountMotion":"splitFlap"}"#).unwrap();
        assert_eq!(old.amount_font, AmountFont::System);
        for font in [AmountFont::System, AmountFont::Tall, AmountFont::Serif, AmountFont::Monospace] {
            let appearance = Appearance { amount_font: font, ..old.clone() };
            let json = serde_json::to_string(&appearance).unwrap();
            assert_eq!(serde_json::from_str::<Appearance>(&json).unwrap(), appearance);
        }
        assert!(serde_json::from_str::<Appearance>(r#"{"amountFont":"unknown"}"#).is_err());
    }

    #[test]
    fn unlock_policy_patch_survives_settings_reload() {
        let path = std::env::temp_dir().join(format!("xintiao-settings-{}.json", uuid::Uuid::new_v4()));
        let file = SettingsFile::new(path.clone());
        let mut settings = Settings::default();
        let patch: SettingsPatch = serde_json::from_str(r#"{"unlockPolicy":"after5Minutes"}"#).unwrap();
        patch.apply(&mut settings);
        file.save(&settings).unwrap();
        assert_eq!(file.load().unwrap().unlock_policy, UnlockPolicy::After5Minutes);
        fs::remove_file(path).unwrap();
    }
}

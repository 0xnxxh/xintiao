use std::num::NonZeroU32;
use std::io::{Read, Write};
use std::path::Path;

use aes_gcm::aead::{Aead, Generate, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use serde::{Deserialize, Serialize};
use xintiao_core::user_profile::{AmountBasis, UserProfile};
use xintiao_core::{Money, national_policy::NationalPolicy};
use zeroize::Zeroizing;

use crate::settings::{MenuBarStyle, TotalsDisplay};

const MAGIC: &[u8; 8] = b"XTBKUP!!";
const VERSION: u8 = 1;
const HEADER_BYTES: usize = 9;
const SALT_BYTES: usize = 16;
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;
const MAX_PAYLOAD_BYTES: usize = 8 * 1024 * 1024;
const MAX_FILE_BYTES: usize = MAX_PAYLOAD_BYTES + HEADER_BYTES + SALT_BYTES + NONCE_BYTES + TAG_BYTES;
const ITERATIONS: u32 = 600_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupContents {
    pub profile: UserProfile,
    pub basis: AmountBasis,
    pub menu_bar_style: MenuBarStyle,
    pub totals_display: TotalsDisplay,
}

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("备份密码至少需要 8 个字符。")]
    WeakPassword,
    #[error("请输入备份密码，最多 1024 字节。")]
    InvalidPassword,
    #[error("备份文件无效或超过大小限制。")]
    InvalidFile,
    #[error("备份格式版本不受支持，请更新薪跳后重试。")]
    UnsupportedVersion,
    #[error("密码不正确或备份文件已损坏。")]
    AuthenticationFailed,
    #[error("无法加密备份。")]
    Encrypt,
}

fn password_key(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, BackupError> {
    if password.is_empty() || password.len() > 1024 { return Err(BackupError::InvalidPassword) }
    let mut key = Zeroizing::new([0; 32]);
    ring::pbkdf2::derive(ring::pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(ITERATIONS).unwrap(), salt, password.as_bytes(), key.as_mut());
    Ok(key)
}

pub fn encrypt(contents: &BackupContents, password: &str) -> Result<Vec<u8>, BackupError> {
    if password.is_empty() || password.len() > 1024 { return Err(BackupError::InvalidPassword) }
    if password.chars().count() < 8 { return Err(BackupError::WeakPassword) }
    let plaintext = Zeroizing::new(serde_json::to_vec(contents).map_err(|_| BackupError::InvalidFile)?);
    if plaintext.len() > MAX_PAYLOAD_BYTES { return Err(BackupError::InvalidFile) }
    let random = Key::<Aes256Gcm>::generate();
    let salt = &random[..SALT_BYTES];
    let nonce = Nonce::generate();
    let key = password_key(password, salt)?;
    let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|_| BackupError::Encrypt)?;
    let mut header = MAGIC.to_vec();
    header.push(VERSION);
    let sealed = cipher.encrypt(&nonce, Payload { msg: plaintext.as_slice(), aad: &header }).map_err(|_| BackupError::Encrypt)?;
    header.extend_from_slice(salt);
    header.extend_from_slice(&nonce);
    header.extend_from_slice(&sealed);
    Ok(header)
}

pub fn decrypt(data: &[u8], password: &str) -> Result<BackupContents, BackupError> {
    if data.len() < HEADER_BYTES + SALT_BYTES + NONCE_BYTES + TAG_BYTES || data.len() > MAX_FILE_BYTES
        || &data[..MAGIC.len()] != MAGIC { return Err(BackupError::InvalidFile) }
    if data[8] != VERSION { return Err(BackupError::UnsupportedVersion) }
    let salt_end = HEADER_BYTES + SALT_BYTES;
    let nonce_end = salt_end + NONCE_BYTES;
    let key = password_key(password, &data[HEADER_BYTES..salt_end])?;
    let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|_| BackupError::InvalidFile)?;
    let nonce = Nonce::try_from(&data[salt_end..nonce_end]).map_err(|_| BackupError::InvalidFile)?;
    let plaintext = Zeroizing::new(cipher.decrypt(&nonce, Payload { msg: &data[nonce_end..], aad: &data[..HEADER_BYTES] })
        .map_err(|_| BackupError::AuthenticationFailed)?);
    let mut ignored = Vec::new();
    let mut deserializer = serde_json::Deserializer::from_slice(&plaintext);
    let contents = serde_ignored::deserialize(&mut deserializer, |path| ignored.push(path.to_string()))
        .map_err(|_| BackupError::InvalidFile)?;
    deserializer.end().map_err(|_| BackupError::InvalidFile)?;
    if !ignored.is_empty() { return Err(BackupError::InvalidFile) }
    Ok(contents)
}

pub fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("读取备份失败：{error}"))?;
    let mut data = Vec::new();
    file.take((MAX_FILE_BYTES + 1) as u64).read_to_end(&mut data).map_err(|error| format!("读取备份失败：{error}"))?;
    if data.len() > MAX_FILE_BYTES { return Err(BackupError::InvalidFile.to_string()) }
    Ok(data)
}

pub fn validate_bounds(profile: &UserProfile, national: &NationalPolicy) -> Result<(), String> {
    use rust_decimal::Decimal;
    use xintiao_core::special_deductions::SpecialDeductionKind;
    use xintiao_core::work_calendar::WeekPattern;

    let limit = i128::from(i64::MAX / 4096);
    let invalid = || "备份中的金额、比例或记录超出安全计算范围。".to_string();
    let time_valid = |time| (0..86_400).contains(&time);
    if !(1..=31).contains(&profile.payday) || !(1..=12).contains(&profile.start_month)
        || profile.start_year.is_some_and(|year| !(1..=9999).contains(&year))
        || profile.last_annual_review_year.is_some_and(|year| !(1..=9999).contains(&year))
        || !time_valid(profile.schedule.start) || !time_valid(profile.schedule.end)
        || profile.schedule.lunch_start.is_some_and(|time| !time_valid(time))
        || profile.schedule.lunch_end.is_some_and(|time| !time_valid(time))
        || profile.day_overrides.keys().any(|date| !date.is_valid())
        || profile.business_trip_dates.iter().flatten().any(|date| !date.is_valid())
        || profile.last_unlock_clock_in_date.is_some_and(|date| !date.is_valid()) {
        return Err("备份中的日期、发薪日或工作时间无效。".into());
    }
    if profile.espp_plans.as_ref().is_some_and(|plans| plans.len() > 100) {
        return Err(invalid());
    }
    let pattern_valid = match &profile.week_pattern {
        WeekPattern::BigSmallWeek { big_week_containing } => big_week_containing.is_valid(),
        WeekPattern::Custom { work_weekdays } => work_weekdays.iter().all(|day| (1..=7).contains(day)),
        _ => true,
    };
    let valid_clock = |entry: &xintiao_core::time_clock::ClockEntry| entry.work_date.is_valid()
        && entry.started_at.timestamp().is_some()
        && entry.ended_at.is_none_or(|end| end.timestamp().is_some() && end > entry.started_at);
    let mut dates = std::collections::HashSet::new();
    let mut clocks: Vec<_> = profile.clock_entries.iter().flatten().collect();
    if !pattern_valid || clocks.iter().any(|entry| !valid_clock(entry) || !dates.insert(entry.work_date))
        || profile.clock_undo.as_ref().is_some_and(|undo| !valid_clock(&undo.entry) || undo.recorded_at.timestamp().is_none()) {
        return Err("备份中的工作制或打卡记录无效。".into());
    }
    clocks.sort_by(|first, second| first.started_at.partial_cmp(&second.started_at).expect("validated timestamps"));
    if clocks.windows(2).any(|pair| pair[0].ended_at.is_none_or(|end| end > pair[1].started_at)) {
        return Err("备份中的打卡记录存在重叠。".into());
    }
    let mut total = 0_i128;
    let mut max_amount = 0_i128;
    let mut include = |amount: Money, factor: i128| -> Result<(), String> {
        let value = i128::from(amount.fen).abs();
        max_amount = max_amount.max(value);
        total = total.checked_add(value.checked_mul(factor).ok_or_else(invalid)?).ok_or_else(invalid)?;
        if total > limit { return Err(invalid()) }
        Ok(())
    };
    include(profile.monthly_salary, 1)?;
    for amount in [profile.social_base, profile.housing_base, profile.overtime_rules.as_ref().and_then(|rules| rules.fixed_base)].into_iter().flatten() {
        include(amount, 1)?;
    }
    for change in profile.salary_changes.iter().flatten() { include(change.salary, 1)?; }
    for item in profile.payroll_adjustments.iter().flatten() { include(item.amount, 1)?; }
    for item in profile.bonus_entries.iter().flatten() { include(item.amount, 1)?; }
    for allowance in profile.allowances.iter().flatten() {
        if let Some(amount) = allowance.amount { include(amount, 31)?; }
        for item in allowance.month_amounts.iter().flatten() { include(item.amount, 1)?; }
    }
    for grant in profile.equity_grants.iter().flatten() {
        for tranche in &grant.tranches {
            if let Some(value) = tranche.taxable_value { include(value, 1)?; }
        }
    }
    for item in profile.leave_entries.iter().flatten() {
        if let Some(amount) = item.minimum_sick_monthly_pay { include(amount, 1)?; }
    }
    for item in profile.overtime_entries.iter().flatten() {
        if let Some(amount) = item.base_override { include(amount, 1)?; }
    }
    if let Some(item) = profile.clock_undo.as_ref().and_then(|undo| undo.generated_overtime.as_ref()) {
        if let Some(amount) = item.base_override { include(amount, 1)?; }
    }
    for item in profile.insurance_overrides.values() {
        if let Some(amount) = item.base { include(amount, 1)?; }
        if [item.employee_rate, item.employer_rate].into_iter().flatten()
            .any(|rate| rate.value < Decimal::ZERO || rate.value > Decimal::ONE) {
            return Err(invalid());
        }
    }
    for entry in &profile.special_deductions {
        let amount = match entry.kind {
            SpecialDeductionKind::ChildEducation { children, .. } => {
                if children < 0 { return Err(invalid()) }
                i128::from(national.special_deductions.child_education_per_child.fen) * i128::from(children)
            }
            SpecialDeductionKind::InfantCare { children, .. } => {
                if children < 0 { return Err(invalid()) }
                i128::from(national.special_deductions.infant_care_per_child.fen) * i128::from(children)
            }
            SpecialDeductionKind::ElderlySupportShared { amount } => i128::from(amount.fen).abs(),
            _ => i128::from(national.special_deductions.elderly_support.fen),
        };
        let value = i64::try_from(amount).map_err(|_| invalid())?;
        include(Money::from_fen(value), 1)?;
    }
    for result in profile.overtime_results().map_err(|error| error.to_string())? {
        include(result.fee, 1)?;
    }
    drop(include);
    let rules = profile.overtime_rules.clone().unwrap_or_else(xintiao_core::overtime::OvertimeRules::standard);
    let rates = [rules.weekday_multiplier, rules.rest_day_multiplier, rules.statutory_multiplier]
        .into_iter().chain(profile.overtime_entries.iter().flatten().filter_map(|entry| entry.multiplier))
        .chain(profile.clock_undo.as_ref().and_then(|undo| undo.generated_overtime.as_ref()).and_then(|entry| entry.multiplier));
    for rate in rates {
        Decimal::from(max_amount).checked_mul(rate.value)
            .and_then(|amount| amount.checked_mul(Decimal::from(24)))
            .and_then(|amount| amount.checked_div(Decimal::from(174)))
            .filter(|amount| *amount >= Decimal::ZERO && *amount <= Decimal::from(limit))
            .ok_or_else(invalid)?;
    }
    Ok(())
}

#[derive(Debug)]
pub struct RestoreCommitError {
    pub message: String,
    pub settings_changed: bool,
}

pub fn commit_restore(
    old: &crate::settings::Settings,
    new: &crate::settings::Settings,
    mut write_settings: impl FnMut(&crate::settings::Settings) -> Result<(), String>,
    write_profile: impl FnOnce() -> Result<(), String>,
) -> Result<(), RestoreCommitError> {
    write_settings(new).map_err(|error| RestoreCommitError {
        message: format!("显示设置未能保存，档案未更改：{error}"),
        settings_changed: false,
    })?;
    if let Err(error) = write_profile() {
        return match write_settings(old) {
            Ok(()) => Err(RestoreCommitError { message: format!("恢复档案失败，档案未更改，显示设置已回滚：{error}"), settings_changed: false }),
            Err(rollback) => Err(RestoreCommitError {
                message: format!("恢复档案失败，档案未更改；显示设置回滚失败，请核对设置：{error}；{rollback}"),
                settings_changed: true,
            }),
        };
    }
    Ok(())
}

pub fn write_file(path: &Path, app_data: &Path, data: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("备份保存位置无效。")?;
    let resolved_parent = parent.canonicalize().map_err(|error| format!("无法访问备份目录：{error}"))?;
    let protected = app_data.canonicalize().map_err(|error| format!("无法核对应用数据目录：{error}"))?;
    if resolved_parent.starts_with(&protected)
        || path.canonicalize().ok().is_some_and(|target| target.starts_with(&protected)) {
        return Err("不能将备份保存到薪跳自身的数据目录。".into());
    }
    let random = Key::<Aes256Gcm>::generate();
    let suffix: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let temporary = resolved_parent.join(format!(".xintiao-backup-{suffix}.tmp"));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)
        .map_err(|error| format!("保存备份失败：{error}"))?;
    let result = (|| -> Result<(), std::io::Error> {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("保存备份失败：{error}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use xintiao_core::{Money, user_profile::{AmountBasis, UserProfile}};
    use crate::settings::{MenuBarStyle, TotalsDisplay};

    fn sample() -> BackupContents {
        BackupContents {
            profile: UserProfile::new("beijing", Money::from_yuan(20_000)),
            basis: AmountBasis::NetCash,
            menu_bar_style: MenuBarStyle::Icon,
            totals_display: TotalsDisplay::Collapsed,
        }
    }

    #[test]
    fn password_backup_round_trip_rejects_wrong_password_and_modification() {
        let contents = sample();
        let bytes = encrypt(&contents, "test-password").unwrap();
        assert!(!bytes.windows(b"beijing".len()).any(|window| window == b"beijing"));
        assert_eq!(decrypt(&bytes, "test-password").unwrap(), contents);
        assert!(matches!(decrypt(&bytes, "wrong-password"), Err(BackupError::AuthenticationFailed)));
        let mut tampered = bytes;
        *tampered.last_mut().unwrap() ^= 1;
        assert!(matches!(decrypt(&tampered, "test-password"), Err(BackupError::AuthenticationFailed)));
    }

    #[test]
    fn password_backup_checks_password_header_and_size() {
        assert!(matches!(encrypt(&sample(), "short"), Err(BackupError::WeakPassword)));
        assert!(matches!(encrypt(&sample(), &"a".repeat(1025)), Err(BackupError::InvalidPassword)));
        assert!(matches!(decrypt(b"not a backup", "password"), Err(BackupError::InvalidFile)));
        let mut bytes = encrypt(&sample(), "test-password").unwrap();
        bytes[8] = 2;
        assert!(matches!(decrypt(&bytes, "test-password"), Err(BackupError::UnsupportedVersion)));
        assert!(matches!(decrypt(&vec![0; MAX_FILE_BYTES + 1], "password"), Err(BackupError::InvalidFile)));
    }

    #[test]
    fn backup_uses_fresh_salt_and_nonce() {
        let first = encrypt(&sample(), "test-password").unwrap();
        let second = encrypt(&sample(), "test-password").unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn backup_file_write_is_complete_and_refuses_application_data_directory() {
        let directory = std::env::temp_dir().join(format!("xintiao-backup-test-{}", uuid::Uuid::new_v4()));
        let protected = directory.join("application");
        std::fs::create_dir_all(&protected).unwrap();
        let target = directory.join("test.xintiao");
        std::fs::write(&target, b"old backup").unwrap();
        write_file(&target, &protected, b"new encrypted backup").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new encrypted backup");
        let profile = protected.join("profile.bin");
        std::fs::write(&profile, b"original").unwrap();
        assert!(write_file(&profile, &protected, b"wrong").is_err());
        assert_eq!(std::fs::read(profile).unwrap(), b"original");
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    #[ignore = "requires an explicitly supplied isolated desktop backup fixture"]
    fn decrypts_isolated_desktop_export() {
        let path = std::env::var("XINTIAO_BACKUP_FIXTURE").unwrap();
        let password = std::env::var("XINTIAO_BACKUP_PASSWORD").unwrap();
        let contents = decrypt(&std::fs::read(path).unwrap(), &password).unwrap();
        assert_eq!(contents.profile.city_id, "beijing");
        assert_eq!(contents.profile.monthly_salary, Money::from_yuan(20_000));
    }

    #[test]
    fn restore_rejects_unsafe_amounts_times_and_deduction_counts_before_calculation() {
        use xintiao_core::policy_store::PolicyStore;
        use xintiao_core::special_deductions::{DeductionShare, SpecialDeductionEntry, SpecialDeductionKind};
        let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data");
        let national = PolicyStore::new(data, std::env::temp_dir().join("xintiao-backup-policy-unused")).national().unwrap();
        let valid = sample().profile;
        assert!(validate_bounds(&valid, &national).is_ok());
        let mut oversized = valid.clone();
        oversized.monthly_salary = Money::from_fen(i64::MAX);
        assert!(validate_bounds(&oversized, &national).is_err());
        let mut invalid_schedule = valid.clone();
        invalid_schedule.schedule.start = i32::MAX;
        assert!(validate_bounds(&invalid_schedule, &national).is_err());
        let mut invalid_children = valid;
        invalid_children.special_deductions.push(SpecialDeductionEntry::new(
            SpecialDeductionKind::ChildEducation { children: -1, share: DeductionShare::Full },
        ));
        assert!(validate_bounds(&invalid_children, &national).is_err());
    }

    #[test]
    fn restore_rejects_malformed_clock_history_and_work_pattern() {
        use xintiao_core::policy_store::PolicyStore;
        use xintiao_core::time_clock::ClockEntry;
        use xintiao_core::work_calendar::WeekPattern;
        use xintiao_core::Instant;
        let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data");
        let national = PolicyStore::new(data, std::env::temp_dir().join("xintiao-backup-policy-unused")).national().unwrap();
        let mut invalid = sample().profile;
        invalid.week_pattern = WeekPattern::Custom { work_weekdays: [0].into_iter().collect() };
        assert!(validate_bounds(&invalid, &national).is_err());
        invalid.week_pattern = WeekPattern::DoubleRest;
        invalid.clock_entries = Some(vec![ClockEntry {
            work_date: xintiao_core::CivilDate::new(2026, 11, 20),
            started_at: Instant(1000.0),
            ended_at: Some(Instant(999.0)),
        }]);
        assert!(validate_bounds(&invalid, &national).is_err());
    }

    #[test]
    fn restore_rolls_back_settings_if_profile_write_fails() {
        use std::cell::RefCell;
        let old = crate::settings::Settings::default();
        let mut new = old.clone();
        new.blurred = true;
        let events = RefCell::new(Vec::new());
        let error = commit_restore(&old, &new, |settings| {
            events.borrow_mut().push(if settings.blurred { "new settings" } else { "old settings" });
            Ok(())
        }, || {
            events.borrow_mut().push("profile");
            Err("磁盘失败".into())
        }).unwrap_err();
        assert_eq!(*events.borrow(), ["new settings", "profile", "old settings"]);
        assert!(!error.settings_changed);
        assert!(error.message.contains("档案未更改"));
    }

    #[test]
    fn restore_reports_failed_settings_rollback_without_claiming_success() {
        let old = crate::settings::Settings::default();
        let mut new = old.clone();
        new.blurred = true;
        let error = commit_restore(&old, &new, |settings| {
            if settings.blurred { Ok(()) } else { Err("回滚失败".into()) }
        }, || Err("档案失败".into())).unwrap_err();
        assert!(error.settings_changed);
        assert!(error.message.contains("回滚失败"));
    }
}

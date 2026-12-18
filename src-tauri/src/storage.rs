//! 用户档案加密后存在本机，密钥放在系统钥匙串（macOS 钥匙串 / Windows 凭据管理器）。
//! 文件内容是 AES-256-GCM 的「随机数 ‖ 密文 ‖ 认证标签」。

use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;

use aes_gcm::aead::{Aead, Generate, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use thiserror::Error;
use xintiao_core::user_profile::UserProfile;

const KEYRING_ACCOUNT: &str = "profile-key";
const NONCE_LENGTH: usize = 12;
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("系统钥匙串访问失败：{0}")]
    Keyring(#[from] keyring::Error),
    #[error("档案文件存在，但系统钥匙串里没有对应的密钥，无法解密")]
    MissingKey,
    #[error("系统钥匙串里的密钥格式不正确")]
    CorruptKey,
    #[error("档案文件无法解密：文件已损坏，或密钥与文件不匹配")]
    Decrypt,
    #[error("档案加密失败")]
    Encrypt,
    #[error("档案内容无法解析：{0}")]
    Format(#[from] serde_json::Error),
    #[error("档案包含本版本不支持的字段，未修改：{0}")]
    UnsupportedFields(String),
    #[error("档案文件过大，无法读取")]
    TooLarge,
    #[error("读写档案文件失败：{0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone)]
pub struct ProfileStorage {
    file: PathBuf,
    service: String,
}

fn decode_profile(data: &[u8]) -> Result<UserProfile, StorageError> {
    let mut ignored = Vec::new();
    let mut deserializer = serde_json::Deserializer::from_slice(data);
    let profile = serde_ignored::deserialize(&mut deserializer, |path| ignored.push(path.to_string()))?;
    deserializer.end()?;
    if !ignored.is_empty() {
        return Err(StorageError::UnsupportedFields(ignored.join("、")));
    }
    Ok(profile)
}

fn decrypt_profile(sealed: &[u8], key: &Key<Aes256Gcm>) -> Result<UserProfile, StorageError> {
    if sealed.len() <= NONCE_LENGTH {
        return Err(StorageError::Decrypt);
    }
    let (nonce, ciphertext) = sealed.split_at(NONCE_LENGTH);
    let nonce = Nonce::try_from(nonce).map_err(|_| StorageError::Decrypt)?;
    let plaintext = Aes256Gcm::new(key).decrypt(&nonce, ciphertext).map_err(|_| StorageError::Decrypt)?;
    decode_profile(&plaintext)
}

fn key_for_write(
    file_exists: bool,
    key: Option<Key<Aes256Gcm>>,
    create: impl FnOnce() -> Result<Key<Aes256Gcm>, StorageError>,
) -> Result<Key<Aes256Gcm>, StorageError> {
    match (file_exists, key) {
        (_, Some(key)) => Ok(key),
        (true, None) => Err(StorageError::MissingKey),
        (false, None) => create(),
    }
}

impl ProfileStorage {
    pub fn new(file: PathBuf, service: impl Into<String>) -> ProfileStorage {
        ProfileStorage { file, service: service.into() }
    }

    fn entry(service: &str) -> Result<keyring::Entry, StorageError> {
        Ok(keyring::Entry::new(service, KEYRING_ACCOUNT)?)
    }

    fn read_key(service: &str) -> Result<Option<Key<Aes256Gcm>>, StorageError> {
        match Self::entry(service)?.get_secret() {
            Ok(bytes) => Key::<Aes256Gcm>::try_from(bytes.as_slice()).map(Some).map_err(|_| StorageError::CorruptKey),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn create_key(&self) -> Result<Key<Aes256Gcm>, StorageError> {
        let key = Key::<Aes256Gcm>::generate();
        Self::entry(&self.service)?.set_secret(key.as_slice())?;
        Ok(key)
    }

    /// 没有保存过返回 None；文件存在但解不开会报错，不当作「没有数据」处理。
    pub fn load(&self) -> Result<Option<UserProfile>, StorageError> {
        if !self.file.exists() {
            return Ok(None);
        }
        let key = Self::read_key(&self.service)?.ok_or(StorageError::MissingKey)?;
        let mut sealed = Vec::new();
        fs::File::open(&self.file)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut sealed)?;
        if sealed.len() as u64 > MAX_FILE_BYTES {
            return Err(StorageError::TooLarge);
        }
        Ok(Some(decrypt_profile(&sealed, &key)?))
    }

    pub fn save(&self, profile: &UserProfile) -> Result<(), StorageError> {
        let key = key_for_write(self.file.exists(), Self::read_key(&self.service)?, || self.create_key())?;
        self.write(profile, &key)
    }

    fn write(&self, profile: &UserProfile, key: &Key<Aes256Gcm>) -> Result<(), StorageError> {
        let nonce = Nonce::generate();
        let ciphertext = Aes256Gcm::new(key)
            .encrypt(&nonce, serde_json::to_vec(profile)?.as_slice())
            .map_err(|_| StorageError::Encrypt)?;
        let mut sealed = nonce.to_vec();
        sealed.extend(ciphertext);
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent)?;
        }
        let suffix: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        let temporary = self.file.with_extension(format!("bin.{suffix}.tmp"));
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        if let Err(error) = file.write_all(&sealed).and_then(|_| file.sync_all()) {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
        drop(file);
        if let Err(error) = fs::rename(&temporary, &self.file) {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xintiao_core::Money;

    #[test]
    #[ignore = "requires access to the operating system credential store"]
    fn distinct_application_identifiers_isolate_persisted_profiles() {
        let suffix: String = Key::<Aes256Gcm>::generate().iter().map(|byte| format!("{byte:02x}")).collect();
        let service = format!("app.xintiao.acceptance.{suffix}");
        let other_service = format!("app.xintiao.acceptance.other.{suffix}");
        let credential = ProfileStorage::entry(&service).unwrap();
        assert!(matches!(credential.get_secret(), Err(keyring::Error::NoEntry)));
        assert!(matches!(ProfileStorage::entry(&other_service).unwrap().get_secret(), Err(keyring::Error::NoEntry)));
        struct Cleanup { service: String, directory: PathBuf, armed: bool }
        impl Drop for Cleanup {
            fn drop(&mut self) {
                if self.armed {
                    if let Ok(entry) = ProfileStorage::entry(&self.service) { let _ = entry.delete_credential(); }
                    let _ = fs::remove_dir_all(&self.directory);
                }
            }
        }
        let directory = std::env::temp_dir().join(format!("xintiao-acceptance-{suffix}"));
        let mut cleanup = Cleanup { service: service.clone(), directory: directory.clone(), armed: true };
        let file = directory.join("profile.bin");
        let storage = ProfileStorage::new(file.clone(), &service);
        let other = ProfileStorage::new(file, &other_service);
        let profile = UserProfile::new("beijing", Money::from_yuan(17_400));
        storage.save(&profile).unwrap();
        assert_eq!(storage.load().unwrap(), Some(profile));
        assert!(matches!(other.load(), Err(StorageError::MissingKey)));
        credential.delete_credential().unwrap();
        fs::remove_dir_all(directory).unwrap();
        cleanup.armed = false;
    }

    #[test]
    fn existing_encrypted_file_never_creates_a_replacement_key() {
        let mut created = false;
        let result = key_for_write(true, None, || {
            created = true;
            Ok(Key::<Aes256Gcm>::generate())
        });
        assert!(matches!(result, Err(StorageError::MissingKey)));
        assert!(!created);
    }

    #[test]
    fn rejects_unknown_profile_fields_instead_of_discarding_them() {
        let profile = UserProfile::new("beijing", Money::from_yuan(30_000));
        let mut json = serde_json::to_value(&profile).unwrap();
        json["schedule"]["futureField"] = serde_json::json!(true);
        assert!(matches!(
            decode_profile(&serde_json::to_vec(&json).unwrap()),
            Err(StorageError::UnsupportedFields(_))
        ));
        assert_eq!(decode_profile(&serde_json::to_vec(&profile).unwrap()).unwrap(), profile);
    }

    #[test]
    fn current_profile_encrypted_round_trip_rejects_wrong_keys_and_tampering() {
        let dir = std::env::temp_dir().join(format!(
            "xintiao-storage-test-{}-{}",
            std::process::id(),
            Key::<Aes256Gcm>::generate().iter().map(|byte| format!("{byte:02x}")).collect::<String>()
        ));
        let path = dir.join("profile.bin");
        let storage = ProfileStorage::new(path.clone(), "app.xintiao.test");
        let key = Key::<Aes256Gcm>::generate();
        let profile = UserProfile::new("beijing", Money::from_yuan(30_000));
        storage.write(&profile, &key).unwrap();
        let mut sealed = fs::read(&path).unwrap();
        assert_eq!(decrypt_profile(&sealed, &key).unwrap(), profile);
        assert!(matches!(decrypt_profile(&sealed, &Key::<Aes256Gcm>::generate()), Err(StorageError::Decrypt)));
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(matches!(decrypt_profile(&sealed, &key), Err(StorageError::Decrypt)));
        fs::remove_dir_all(dir).unwrap();
    }

}

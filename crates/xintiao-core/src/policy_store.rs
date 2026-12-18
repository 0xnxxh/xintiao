use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::city_policy::{self, CityPolicy, PolicyDataError};
use crate::civil_date::CivilDate;
use crate::national_policy::{self, HolidayYear, NationalPolicy};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    /// 相对于索引文件所在目录的路径，如 "cities.json"
    pub path: String,
    /// 每次修改数据文件时加 1
    pub revision: i32,
    /// 文件内容最后修改的日期，设置页显示为「更新日期」
    pub updated_on: CivilDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IndexCity {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub province: Option<String>,
    #[serde(rename = "referenceYear", skip_serializing_if = "Option::is_none")]
    pub reference_year: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IndexHolidays {
    pub year: i32,
    pub file: IndexEntry,
}

/// 索引文件（data/index.json）：城市列表及各数据文件的最新修订号。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyIndex {
    pub format_version: i32,
    pub national: IndexEntry,
    pub city_data: IndexEntry,
    pub holidays: Vec<IndexHolidays>,
}

impl PolicyIndex {
    pub fn entries(&self) -> Vec<&IndexEntry> {
        std::iter::once(&self.national)
            .chain(std::iter::once(&self.city_data))
            .chain(self.holidays.iter().map(|h| &h.file))
            .collect()
    }

    pub fn validate(&self) -> Vec<String> {
        let mut issues = Vec::new();
        let entries = self.entries();
        if entries.iter().map(|e| &e.path).collect::<BTreeSet<_>>().len() != entries.len() {
            issues.push("索引里有重复的文件路径".into());
        }
        for entry in &entries {
            let p = &entry.path;
            if p.is_empty() || p.starts_with('/') || p.contains('\\') || p.split('/').any(|s| s == "..") || !p.ends_with(".json") {
                issues.push(format!("索引里的文件路径不合法：{p}"));
            }
        }
        if self.holidays.iter().map(|h| h.year).collect::<BTreeSet<_>>().len() != self.holidays.len() {
            issues.push("索引里有重复的节假日年份".into());
        }
        if entries.iter().any(|e| e.revision < 1) {
            issues.push("修订号必须不小于 1".into());
        }
        issues
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PolicyUpdateReport {
    /// 已下载、通过校验并启用的文件
    pub updated: Vec<String>,
    /// 下载或校验失败的文件及原因；这些文件继续使用原有数据
    pub failed: BTreeMap<String, String>,
    /// 远端数据格式比本版 App 新，需要升级 App
    pub needs_app_upgrade: bool,
}

#[derive(Debug, Error)]
pub enum PolicyStoreError {
    #[error("缺少政策数据文件：{0}")]
    MissingFile(String),
    #[error("没有这个城市的数据：{0}")]
    UnknownCity(String),
    #[error("索引不合法：{}", .0.join("；"))]
    InvalidIndex(Vec<String>),
    #[error(transparent)]
    Data(#[from] PolicyDataError),
    #[error("读写政策数据文件失败：{0}")]
    Io(#[from] std::io::Error),
    /// 远端索引取不到
    #[error("下载索引失败：{0}")]
    Fetch(String),
}

/// 已载入内存的城市参考数据（data/cities.json）。没有文件系统的平台直接从字节建立，
/// `PolicyStore` 读到文件后也交给它查询。
pub struct CityCatalog(crate::city_data::CityData);

impl CityCatalog {
    pub fn load(data: &[u8]) -> Result<CityCatalog, PolicyDataError> {
        Ok(CityCatalog(crate::city_data::load(data)?))
    }

    pub fn available_cities(&self) -> Vec<IndexCity> {
        self.0.cities.iter().map(|city| IndexCity {
            id: city.policy.id.clone(), name: city.policy.name.clone(), province: Some(city.province.clone()),
            reference_year: Some(city.reference_year.clone()),
        }).collect()
    }

    pub fn city(&self, id: &str) -> Result<CityPolicy, PolicyStoreError> {
        if let Some(city) = self.0.cities.iter().find(|city| city.policy.id == id) {
            return Ok(city.policy.clone());
        }
        if let Some(rest) = id.strip_prefix("province:") {
            if let Some((province, name)) = rest.split_once(':') {
                if !name.trim().is_empty() && name.chars().count() <= 30 && !name.chars().any(|character| character.is_control() || character == ':') {
                    if let Some(parent) = self.0.provinces.get(province) {
                        let mut policy = parent.policy.clone();
                        policy.id = id.to_string();
                        policy.name = name.to_string();
                        return Ok(policy);
                    }
                }
            }
        }
        Err(PolicyStoreError::UnknownCity(id.to_string()))
    }
}

/// 取回文件时的错误，由调用方（网络层）给出。
pub type FetchError = Box<dyn std::error::Error + Send + Sync>;

/// 政策数据的读取与更新。安装包内置一份（bundled），下载的新版本放在 downloaded 目录，
/// 两边目录结构相同。下载的文件先校验再启用（规格 3.1）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyStore {
    pub bundled: PathBuf,
    pub downloaded: PathBuf,
}

fn write_atomically(dest: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut temporary = dest.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, data)?;
    fs::rename(&temporary, dest)
}

impl PolicyStore {
    pub fn new(bundled: impl Into<PathBuf>, downloaded: impl Into<PathBuf>) -> PolicyStore {
        PolicyStore { bundled: bundled.into(), downloaded: downloaded.into() }
    }

    fn installed_index_path(&self) -> PathBuf {
        self.downloaded.join("index.json")
    }

    /// 当前生效的索引：下载过则用下载的，否则用内置的。
    pub fn index(&self) -> Result<PolicyIndex, PolicyStoreError> {
        let installed = self.installed_index_path();
        let path = if installed.exists() { installed } else { self.bundled.join("index.json") };
        PolicyStore::decode_index(&fs::read(path)?)
    }

    pub(crate) fn decode_index(data: &[u8]) -> Result<PolicyIndex, PolicyStoreError> {
        city_policy::check_format(data)?;
        let index: PolicyIndex = city_policy::decode(data)?;
        let issues = index.validate();
        if !issues.is_empty() {
            return Err(PolicyStoreError::InvalidIndex(issues));
        }
        Ok(index)
    }

    fn data(&self, path: &str) -> Result<Vec<u8>, PolicyStoreError> {
        for dir in [&self.downloaded, &self.bundled] {
            let file = dir.join(path);
            if file.exists() {
                return Ok(fs::read(file)?);
            }
        }
        Err(PolicyStoreError::MissingFile(path.to_string()))
    }

    pub fn national(&self) -> Result<NationalPolicy, PolicyStoreError> {
        Ok(national_policy::load_national(&self.data(&self.index()?.national.path)?)?)
    }

    fn catalog(&self) -> Result<CityCatalog, PolicyStoreError> {
        let entry = self.index()?.city_data;
        Ok(CityCatalog::load(&self.data(&entry.path)?)?)
    }

    pub fn available_cities(&self) -> Result<Vec<IndexCity>, PolicyStoreError> {
        Ok(self.catalog()?.available_cities())
    }

    pub fn city(&self, id: &str) -> Result<CityPolicy, PolicyStoreError> {
        self.catalog()?.city(id)
    }

    /// 没有该年数据时返回 None（下一年安排未公布，调用方按周末规则推算并提示）。
    pub fn holidays(&self, year: i32) -> Result<Option<HolidayYear>, PolicyStoreError> {
        let index = self.index()?;
        let Some(entry) = index.holidays.iter().find(|h| h.year == year) else {
            return Ok(None);
        };
        Ok(Some(national_policy::load_holidays(&self.data(&entry.file.path)?)?))
    }

    /// 拉取远端索引，下载修订号更高的文件。只下载、不上传。
    ///
    /// `fetch` 按相对路径取回文件内容（如 "index.json"、"cities.json"）。
    /// 索引取不到或不合法时返回错误；单个文件失败记在报告里，不影响其他文件。
    pub fn update(
        &self,
        mut fetch: impl FnMut(&str) -> Result<Vec<u8>, FetchError>,
    ) -> Result<PolicyUpdateReport, PolicyStoreError> {
        let mut report = PolicyUpdateReport::default();
        let remote_data = fetch("index.json").map_err(|e| PolicyStoreError::Fetch(e.to_string()))?;
        let remote = match PolicyStore::decode_index(&remote_data) {
            Ok(index) => index,
            Err(PolicyStoreError::Data(PolicyDataError::UnsupportedFormat { .. })) => {
                report.needs_app_upgrade = true;
                return Ok(report);
            }
            Err(error) => return Err(error),
        };
        let local = self.index()?;
        let mut local_revisions: HashMap<&str, i32> = HashMap::new();
        for entry in local.entries() {
            let revision = local_revisions.entry(entry.path.as_str()).or_insert(entry.revision);
            *revision = (*revision).max(entry.revision);
        }

        let mut install = |entry: &IndexEntry, validate: &dyn Fn(&[u8]) -> Result<(), PolicyDataError>| -> bool {
            if entry.revision <= local_revisions.get(entry.path.as_str()).copied().unwrap_or(0) {
                return true;
            }
            let failure = match fetch(&entry.path) {
                Err(error) => format!("下载或解析失败：{error}"),
                Ok(data) => match validate(&data) {
                    Err(PolicyDataError::UnsupportedFormat { .. }) => {
                        report.needs_app_upgrade = true;
                        "数据格式比当前 App 新，需要升级 App".to_string()
                    }
                    Err(PolicyDataError::Invalid(issues)) => format!("校验不通过：{}", issues.join("；")),
                    Err(error @ PolicyDataError::Decode(_)) => format!("下载或解析失败：{error}"),
                    Ok(()) => match write_atomically(&self.downloaded.join(&entry.path), &data) {
                        Ok(()) => {
                            report.updated.push(entry.path.clone());
                            return true;
                        }
                        Err(error) => format!("下载或解析失败：{error}"),
                    },
                },
            };
            report.failed.insert(entry.path.clone(), failure);
            false
        };

        // 失败的文件在已安装索引里保留本地原有的条目；本地原来没有的（新城市、新年份）则不加入
        let mut installed = remote.clone();
        if !install(&remote.national, &|data| national_policy::load_national(data).map(|_| ())) {
            installed.national = local.national.clone();
        }
        if !install(&remote.city_data, &|data| crate::city_data::load(data).map(|_| ())) {
            installed.city_data = local.city_data.clone();
        }
        installed.holidays.clear();
        for h in &remote.holidays {
            if install(&h.file, &|data| national_policy::load_holidays(data).map(|_| ())) {
                installed.holidays.push(h.clone());
            } else if let Some(old) = local.holidays.iter().find(|old| old.year == h.year) {
                installed.holidays.push(old.clone());
            }
        }
        if installed != local {
            let json = serde_json::to_vec_pretty(&installed).map_err(|e| PolicyDataError::Decode(e.to_string()))?;
            write_atomically(&self.installed_index_path(), &json)?;
        }
        Ok(report)
    }
}

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::city_policy::{CityPolicy, DatedAmount, InsuranceKind, ItemVersion, PolicyDataError, PolicyItem, PolicySource, RateRange};
use crate::{CivilDate, Money, Rate};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EstimateData {
    format_version: i32,
    cities: Vec<EstimateCity>,
    provinces: Vec<EstimateCity>,
    inherited_cities: Vec<InheritedCity>,
}

#[derive(Deserialize)]
struct InheritedCity {
    name: String,
    province: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EstimateCity {
    id: String,
    name: String,
    province: String,
    year: String,
    pension: EstimateInsurance,
    medical: EstimateInsurance,
    unemployment: EstimateInsurance,
    maternity: EstimateInsurance,
    injury: EstimateInsurance,
    housing: EstimateHousing,
    medical_fixed: Money,
    rent: Money,
    #[serde(default)]
    policy: Option<CityPolicy>,
}

#[derive(Deserialize)]
struct EstimateInsurance {
    min: Money,
    #[serde(deserialize_with = "Option::deserialize")]
    max: Option<Money>,
    employee: Rate,
    employer: Rate,
}

#[derive(Deserialize)]
struct EstimateHousing {
    min: Money,
    max: Money,
    rate: Rate,
}

pub(crate) struct CityEstimate {
    pub province: String,
    pub reference_year: String,
    pub policy: CityPolicy,
}

pub(crate) struct CityData {
    pub cities: Vec<CityEstimate>,
    pub provinces: BTreeMap<String, CityEstimate>,
}

pub(crate) fn load(data: &[u8]) -> Result<CityData, PolicyDataError> {
    let data: EstimateData = crate::city_policy::decode(data)?;
    if data.format_version > crate::city_policy::SUPPORTED_POLICY_FORMAT_VERSION {
        return Err(PolicyDataError::UnsupportedFormat {
            found: data.format_version,
            supported: crate::city_policy::SUPPORTED_POLICY_FORMAT_VERSION,
        });
    }
    if data.format_version < 1 {
        return Err(PolicyDataError::Invalid(vec!["参考城市数据格式版本无效".into()]));
    }
    if data.cities.is_empty() {
        return Err(PolicyDataError::Invalid(vec!["参考城市数据为空".into()]));
    }
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut results = Vec::new();
    let city_count = data.cities.len();
    let mut provinces = BTreeMap::new();
    for (index, city) in data.cities.into_iter().chain(data.provinces).enumerate() {
        let is_province = index >= city_count;
        if city.id.is_empty() || city.name.is_empty() || city.province.is_empty() || city.year.is_empty()
            || !ids.insert(city.id.clone()) || !names.insert((city.province.clone(), city.name.clone()))
                && !is_province
            || city.policy.as_ref().is_some_and(|policy| policy.id != city.id || policy.name != city.name)
            || is_province && city.name != city.province
        {
            return Err(PolicyDataError::Invalid(vec![format!("参考城市标识、地区或年份无效：{}", city.name)]));
        }
        let date = CivilDate::new(2026, 1, 1);
        let make_item = |id: &str, name: &str, kind: InsuranceKind, values: &EstimateInsurance, fixed: Option<Money>| {
            PolicyItem {
                id: id.into(), name: name.into(), kind, choice_group: None, optional: None,
                versions: vec![ItemVersion {
                    effective_from: date, effective_to: None, base_min: values.min, base_max: values.max,
                    no_base_clamp: (values.min == Money::ZERO && values.max == Some(Money::ZERO)).then_some(true),
                    employer_base: None, employer_base_min: None, employer_base_max: None,
                    employee_rate: values.employee, employer_rate: values.employer,
                    employee_fixed: fixed, employer_fixed: None,
                    annual_fixed_month: None, employee_annual_fixed: None, employer_annual_fixed: None,
                    employee_rate_range: None, employer_matches_employee: None, employer_rate_options: None,
                    rounding: None, source: "estimate".into(),
                    note: Some(format!("使用{}年城市参考值估算，未区分年度内变化。", city.year)),
                }],
            }
        };
        let housing_values = EstimateInsurance {
            min: city.housing.min, max: Some(city.housing.max),
            employee: city.housing.rate, employer: city.housing.rate,
        };
        let mut housing = make_item("housing-fund", "住房公积金", InsuranceKind::HousingFund, &housing_values, None);
        housing.versions[0].employee_rate_range = Some(RateRange {
            min: Rate::parse("0.05").expect("fixed rate"), max: city.housing.rate,
        });
        housing.versions[0].employer_matches_employee = Some(true);
        let source = PolicySource {
            authority: "薪跳城市参考".into(),
            title: format!("{}年城市参考数据（估算）", city.year),
            doc_number: None,
            url: "https://github.com/weante/city-salary".into(),
            published_on: CivilDate::new(2026, 11, 23),
            checked_on: CivilDate::new(2026, 11, 23),
        };
        let policy = city.policy.unwrap_or_else(|| CityPolicy {
            format_version: 1, id: city.id, name: city.name, rent_deduction: city.rent,
            rent_deduction_source: "estimate".into(), sources: BTreeMap::from([("estimate".into(), source)]),
            items: vec![
                make_item("pension", "养老保险", InsuranceKind::Pension, &city.pension, None),
                make_item("medical", "医疗保险", InsuranceKind::Medical, &city.medical, Some(city.medical_fixed)),
                make_item("unemployment", "失业保险", InsuranceKind::Unemployment, &city.unemployment, None),
                make_item("maternity", "生育保险", InsuranceKind::Maternity, &city.maternity, None),
                make_item("injury", "工伤保险", InsuranceKind::Injury, &city.injury, None),
                housing,
            ],
            exempt_base_cap: vec![DatedAmount {
                effective_from: date, effective_to: None, amount: city.housing.max, source: "estimate".into(),
            }],
            minimum_wage: Vec::new(),
        });
        let issues = crate::policy_validator::validate(&policy);
        if !issues.is_empty() {
            return Err(PolicyDataError::Invalid(issues.into_iter().map(|issue| format!("{}：{issue}", policy.name)).collect()));
        }
        let result = CityEstimate { province: city.province, reference_year: city.year, policy };
        if is_province {
            if provinces.insert(result.province.clone(), result).is_some() {
                return Err(PolicyDataError::Invalid(vec!["省级参考数据重复".into()]));
            }
        } else {
            results.push(result);
        }
    }
    if provinces.is_empty() {
        return Err(PolicyDataError::Invalid(vec!["省级参考数据为空".into()]));
    }
    for city in data.inherited_cities {
        let Some(parent) = provinces.get(&city.province) else {
            return Err(PolicyDataError::Invalid(vec![format!("缺少{}的省级参考数据", city.province)]));
        };
        if city.name.trim().is_empty() || city.name.chars().count() > 30
            || city.name.chars().any(|character| character.is_control() || character == ':')
            || !names.insert((city.province.clone(), city.name.clone())) {
            return Err(PolicyDataError::Invalid(vec![format!("继承地区名称无效：{}", city.name)]));
        }
        let mut policy = parent.policy.clone();
        policy.id = format!("province:{}:{}", city.province, city.name);
        policy.name = city.name;
        if !ids.insert(policy.id.clone()) {
            return Err(PolicyDataError::Invalid(vec!["继承地区标识重复".into()]));
        }
        results.push(CityEstimate {
            province: city.province, reference_year: parent.reference_year.clone(), policy,
        });
    }
    Ok(CityData { cities: results, provinces })
}

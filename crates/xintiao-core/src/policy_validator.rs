//! 政策数据的自动检查（规格 3.1）：仓库测试和 App 下载后启用前用同一份。

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;

use crate::city_policy::{CityPolicy, DatedAmount, PolicyItem, PolicySource};
use crate::civil_date::CivilDate;
use crate::money::Money;
use crate::rate::Rate;

/// 比例的合理范围上限。超过即视为录入错误（例如把 8 写成了 8 而不是 0.08）。
fn max_plausible_rate() -> Rate {
    Rate::new(Decimal::new(3, 1))
}

/// 链接须是带主机名的 http 或 https 地址。
fn has_web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(rest_start) =
        ["http://", "https://"].iter().find(|prefix| lower.starts_with(**prefix)).map(|prefix| prefix.len())
    else {
        return false;
    };
    let rest = &url[rest_start..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("");
    !host.is_empty() && !url.chars().any(char::is_whitespace)
}

pub fn source_issues(sources: &BTreeMap<String, PolicySource>) -> Vec<String> {
    let mut issues = Vec::new();
    for (key, s) in sources {
        if s.authority.is_empty() || s.title.is_empty() {
            issues.push(format!("来源 {key}：缺发布机构或文件标题"));
        }
        if !has_web_url(&s.url) {
            issues.push(format!("来源 {key}：缺原文链接"));
        }
        if s.published_on > s.checked_on {
            issues.push(format!("来源 {key}：核对日期早于发布日期"));
        }
    }
    issues
}

fn check_timeline(issues: &mut Vec<String>, spans: &[(CivilDate, Option<CivilDate>)], context: &str) {
    if spans.is_empty() {
        issues.push(format!("{context}：没有任何版本"));
    }
    for (i, s) in spans.iter().enumerate() {
        if let Some(to) = s.1
            && s.0 > to
        {
            issues.push(format!("{context}：第 {} 个版本的截止日期早于生效日期", i + 1));
        }
        if i == 0 {
            continue;
        }
        let Some(prev_to) = spans[i - 1].1 else {
            issues.push(format!("{context}：第 {i} 个版本没有截止日期，但后面还有版本"));
            continue;
        };
        let next = prev_to.adding_days(1);
        if s.0 < next {
            issues.push(format!("{context}：第 {} 和第 {} 个版本的生效区间重叠", i, i + 1));
        }
        if s.0 > next {
            issues.push(format!("{context}：第 {} 和第 {} 个版本之间断档", i, i + 1));
        }
    }
}

pub fn validate(p: &CityPolicy) -> Vec<String> {
    let mut issues: Vec<String> = Vec::new();
    macro_rules! check {
        ($ok:expr, $($message:tt)+) => {
            if !$ok {
                issues.push(format!($($message)+));
            }
        };
    }

    check!(p.format_version >= 1, "formatVersion 必须不小于 1");
    check!(!p.id.is_empty() && !p.name.is_empty(), "城市 id 和名称不能为空");
    check!([80_000, 110_000, 150_000].contains(&p.rent_deduction.fen), "住房租金扣除标准必须是 800、1100 或 1500");
    check!(!p.items.is_empty(), "没有任何缴费项目");
    check!(
        p.items.iter().map(|i| &i.id).collect::<BTreeSet<_>>().len() == p.items.len(),
        "缴费项目 id 重复"
    );

    issues.extend(source_issues(&p.sources));
    check!(
        p.sources.contains_key(&p.rent_deduction_source),
        "住房租金扣除：来源 {} 不存在",
        p.rent_deduction_source
    );

    for item in &p.items {
        let ctx = format!("{}({})", item.name, item.id);
        let spans: Vec<_> = item.versions.iter().map(|v| (v.effective_from, v.effective_to)).collect();
        check_timeline(&mut issues, &spans, &ctx);
        for v in &item.versions {
            let vctx = format!("{ctx} {}", v.effective_from);
            check!(p.sources.contains_key(&v.source), "{vctx}：来源 {} 不存在", v.source);
            check!(v.base_min >= Money::ZERO, "{vctx}：基数下限为负");
            check!(v.base_max.is_none_or(|max| max >= v.base_min), "{vctx}：基数上限低于下限");
            check!(v.employer_base.is_none_or(|base| base > Money::ZERO), "{vctx}：单位申报基数须为正");
            check!(
                matches!((v.employer_base_min, v.employer_base_max), (None, None))
                    || matches!((v.employer_base_min, v.employer_base_max), (Some(min), Some(max)) if v.no_base_clamp != Some(true) && min >= Money::ZERO && max >= min),
                "{vctx}：单位基数范围不完整或无效"
            );
            check!(
                matches!((v.annual_fixed_month, v.employee_annual_fixed, v.employer_annual_fixed), (None, None, None))
                    || matches!((v.annual_fixed_month, v.employee_annual_fixed, v.employer_annual_fixed), (Some(month), Some(employee), Some(employer)) if (1..=12).contains(&month) && employee >= Money::ZERO && employer >= Money::ZERO),
                "{vctx}：年度费用月份或金额无效"
            );
            let mut rates = vec![v.employee_rate, v.employer_rate];
            rates.extend(v.employer_rate_options.iter().flatten().map(|o| o.rate));
            if let Some(r) = v.employee_rate_range {
                rates.extend([r.min, r.max]);
                check!(r.min <= r.max, "{vctx}：比例范围下限高于上限");
                check!(r.min <= v.employee_rate && v.employee_rate <= r.max, "{vctx}：默认比例不在可选范围内");
            }
            check!(
                rates.iter().all(|r| *r <= max_plausible_rate()),
                "{vctx}：比例超出合理范围（应写成小数，如 0.08）"
            );
            check!(
                v.employee_fixed.unwrap_or(Money::ZERO) >= Money::ZERO
                    && v.employer_fixed.unwrap_or(Money::ZERO) >= Money::ZERO,
                "{vctx}：固定金额为负"
            );
            if v.employer_matches_employee == Some(true) {
                check!(v.employer_rate == v.employee_rate, "{vctx}：标明双边相同，但默认比例不一致");
            }
        }
    }

    let mut groups: BTreeMap<&str, Vec<&PolicyItem>> = BTreeMap::new();
    for item in &p.items {
        if let Some(group) = &item.choice_group {
            groups.entry(group.as_str()).or_default().push(item);
        }
    }
    for (group, members) in groups {
        check!(members.len() >= 2, "可选方案组 {group} 只有一个方案");
        check!(
            members.iter().map(|m| m.kind).collect::<BTreeSet<_>>().len() == 1,
            "可选方案组 {group} 内的险种不一致"
        );
    }

    let lists: [(&str, &Vec<DatedAmount>); 2] = [("免税基数上限", &p.exempt_base_cap), ("最低工资", &p.minimum_wage)];
    for (name, list) in lists {
        let spans: Vec<_> = list.iter().map(|a| (a.effective_from, a.effective_to)).collect();
        if !list.is_empty() || name != "最低工资" {
            check_timeline(&mut issues, &spans, name);
        }
        for a in list {
            check!(p.sources.contains_key(&a.source), "{name} {}：来源 {} 不存在", a.effective_from, a.source);
            check!(a.amount > Money::ZERO, "{name} {}：金额必须为正", a.effective_from);
        }
    }
    issues
}

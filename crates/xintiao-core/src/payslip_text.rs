use crate::allowance::AllowanceMode;
use crate::bonus::BonusMethod;
use crate::money::Money;
use crate::payroll_adjustment::AdjustmentKind;
use crate::year_projection::MonthResult;

fn line(label: &str, amount: Money) -> String {
    format!("{label}：{} 元", amount.decimal_string())
}

fn adjustment_label(kind: AdjustmentKind) -> &'static str {
    match kind {
        AdjustmentKind::TaxableAddition => "税前加项",
        AdjustmentKind::DeductiblePayment => "税前扣除项",
        AdjustmentKind::AfterTaxAddition => "税后加项",
        AdjustmentKind::AfterTaxDeduction => "税后扣项",
    }
}

/// 可复制的纯文本工资明细。
pub fn payslip_text(year: i32, month: &MonthResult) -> String {
    let mut lines = vec![format!("{year} 年 {} 月工资明细（估算）", month.month), line("月薪", month.base_salary)];
    lines.extend(
        month.adjustments.iter().map(|a| line(&format!("{}（{}）", a.name, adjustment_label(a.kind)), a.amount)),
    );
    lines.extend(month.allowances.iter().map(|item| {
        let days = item.days.map(|d| format!("，{d} 天")).unwrap_or_default();
        let taxable = if item.allowance.taxable { "计税补贴" } else { "不计税补贴" };
        line(&format!("{}（{taxable}{days}）", item.allowance.name), item.amount)
    }));
    let allowance_estimated =
        |mode: AllowanceMode| month.allowances.iter().any(|a| a.holidays_missing && a.allowance.mode == mode);
    if allowance_estimated(AllowanceMode::PerAttendedWorkday) {
        lines.push("节假日未收录，按出勤工作日计的补贴按工作制和单日调整估算。".into());
    }
    if allowance_estimated(AllowanceMode::PerTripDay) {
        lines.push("节假日未收录，出差补贴无法排除未知的节假日休息日期，金额可能偏高。".into());
    }
    lines.extend(
        month.bonuses.iter().map(|b| line(&format!("{}（{}）", b.entry.name, b.entry.method.label()), b.entry.amount)),
    );
    lines.extend(
        month.leave.iter().map(|l| line(&format!("{} {}扣款", l.entry.date, l.entry.display_name()), l.deduction)),
    );
    lines.extend(month.leave.iter().filter_map(|result| {
        result.entry.minimum_sick_monthly_pay.map(|floor| {
            format!("{} 病假月参考下限：{} 元；仅减少扣款，不补足月薪。", result.entry.date, floor.decimal_string())
        })
    }));
    let leave_estimated = month.leave.iter().any(|l| l.holidays_missing);
    if leave_estimated {
        lines.push("节假日未收录，请假日工资除数按工作制和单日调整估算。".into());
    }
    if month.leave_holiday_estimate_affects_tax {
        lines.push(
            if leave_estimated {
                "本月累计个税也受请假扣款估算影响。"
            } else {
                "此前月份请假扣款按缺少节假日的工作安排估算，本月累计个税也受影响。"
            }
            .into(),
        );
    }
    lines.extend([line("税前收入", month.gross), String::new(), "个人缴纳".into()]);
    lines.extend(month.contributions.iter().filter(|c| c.employee > Money::ZERO).map(|c| line(&c.name, c.employee)));
    if month.annuity_employee > Money::ZERO {
        lines.push(line("企业年金（个人）", month.annuity_employee));
    }
    lines.extend([
        line("个人五险一金", month.employee_insurance),
        String::new(),
        line("累计应纳税所得额", month.tax.cumulative_taxable),
        line("累计应扣税额", month.tax.cumulative_tax_due),
        line("此前已预扣", month.tax.previously_withheld()),
        line("本月工资及并入奖金个税", month.tax.tax),
    ]);
    lines.push("社保个人缴费暂按可税前扣除估算；个人或单位超标准缴费、特殊费用的计税处理尚未覆盖，请核对实际申报。".into());
    lines.push("公积金免税上限按个人缴费基数近似上年度月平均工资；两者不同时请核对实际申报。".into());
    if month.bonuses.iter().any(|b| b.entry.method == BonusMethod::Separate) {
        lines.push(line("奖金单独计税", month.separate_bonus_tax));
    }
    if month.espp_integrated_gain > Money::ZERO {
        lines.push(line("ESPP 折扣收益（非现金，已并入本月应纳税所得）", month.espp_integrated_gain));
    }
    if month.housing_fund_employer_taxable > Money::ZERO {
        lines.push(line("单位公积金超免税上限（非现金，已计入应纳税所得）", month.housing_fund_employer_taxable));
    }
    if month.espp_separate_gain > Money::ZERO {
        lines.push(line("ESPP 折扣收益（非现金，股权激励单独计税）", month.espp_separate_gain));
    }
    for vest in &month.equity_vests {
        match vest.taxable_value() {
            Some(value) => {
                let basis = if vest.tranche.estimated { "估值" } else { "实际申报值" };
                lines.push(line(&format!("{} {} 归属（非现金，{basis}）", vest.grant.name, vest.tranche.date), value));
            }
            None => lines.push(format!(
                "{} {} 归属尚未填写计税价值，未计入个税。",
                vest.grant.name, vest.tranche.date
            )),
        }
    }
    if month.espp_separate_gain + month.vest_separate_income > Money::ZERO {
        lines.push(line("股权激励单独计税", month.equity_tax));
    }
    lines.push(line("本月个税", month.total_tax()));
    for item in &month.espp {
        let name = &item.plan.name;
        if item.contribution > Money::ZERO {
            lines.push(line(&format!("{name} 缴款（税后扣除）"), item.contribution));
        }
        let Some(purchase) = &item.purchase else { continue };
        match &purchase.estimate {
            Some(estimate) => {
                if estimate.refund > Money::ZERO {
                    lines.push(line(&format!("{name} 余款退回"), estimate.refund));
                }
                if estimate.uses_latest_quote || estimate.offering_price_missing {
                    lines.push(format!("{name} 购买按最近一次价格和汇率估算，实际价格待补填。"));
                }
            }
            None => lines.push(format!("{name} 本月购买缺少价格或汇率，未估算股数、余款和折扣收益个税。")),
        }
    }
    lines.extend([line("到手现金", month.net_cash), String::new(), "公司缴纳".into()]);
    lines.extend(month.contributions.iter().filter(|c| c.employer > Money::ZERO).map(|c| line(&c.name, c.employer)));
    if month.annuity_employer > Money::ZERO {
        lines.push(line("企业年金（公司）", month.annuity_employer));
    }
    lines.extend([
        line("公司缴纳合计", month.employer_insurance),
        line("公司成本", month.employer_cost),
        line("公积金账户入账", month.housing_fund_deposit),
        String::new(),
        "估算结果，以工资条和个人所得税 App 为准。".into(),
    ]);
    lines.join("\n")
}

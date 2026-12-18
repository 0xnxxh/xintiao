import { formatMoney, formatPercent } from "./format.ts";
import type { LeaveKind, MonthResult, PayrollAdjustment } from "./types";

type DetailItem = { label: string; amount: string | null; formula: string; note: string };
type DetailSection = { title: string; items: DetailItem[] };

const leaveLabels: Record<LeaveKind, string> = {
  personal: "事假", unpaid: "无薪假", sick: "病假", paid: "带薪假", custom: "自定义请假",
};
const adjustmentLabels: Record<PayrollAdjustment["kind"], string> = {
  taxableAddition: "税前加项", deductiblePayment: "税前扣除项",
  afterTaxAddition: "税后加项", afterTaxDeduction: "税后扣项",
};
const adjustmentNotes: Record<PayrollAdjustment["kind"], string> = {
  taxableAddition: "计入税前收入和个税，不改变缴费基数。",
  deductiblePayment: "从到手现金和应纳税所得额中扣除；请自行确认可扣除资格和限额。",
  afterTaxAddition: "直接加到到手现金，不参与个税。",
  afterTaxDeduction: "从到手现金扣除，不减少应纳税所得额。",
};

export function payslipBreakdown(month: MonthResult): DetailSection[] {
  const sections: DetailSection[] = [];
  function add(title: string, items: DetailItem[]) {
    if (items.length) sections.push({ title, items });
  }
  add("其他加减项", month.adjustments.map((item) => ({
    label: `${item.name}（${adjustmentLabels[item.kind]}）`, amount: item.amount,
    formula: "按设置的月份计入。", note: adjustmentNotes[item.kind],
  })));
  add("补贴", month.allowances.map((item) => {
    const daily = item.allowance.mode === "perAttendedWorkday" || item.allowance.mode === "perTripDay";
    const formula = daily
      ? item.allowance.amount != null && item.days != null
        ? `每日金额 ¥ ${formatMoney(item.allowance.amount)} × ${item.days} 天`
        : "每日金额或计入天数不可用。"
      : item.allowance.mode === "monthly" ? "按周期计入固定金额。" : "按本月填写的金额计入。";
    const notes = [item.allowance.taxable ? "计入税前收入和个税，不改变缴费基数。" : "不计税，直接加到到手现金。",
      "是否计税以单位工资条为准。"];
    if (item.allowance.mode === "perAttendedWorkday") notes.push("出勤工作日 = 计划工作日 − 全天请假的工作日。");
    if (item.allowance.mode === "perTripDay") notes.push(
      `${item.allowance.excludeWeekends ? "排除周末（含补班）" : "包含周末"}；${item.allowance.excludeHolidays ? "排除法定节假日及调休休息日" : "包含节假日休息日"}。`);
    if (item.holidaysMissing) notes.push("节假日未收录，计入天数可能有偏差。");
    return { label: item.allowance.name, amount: item.amount, formula, note: notes.join(" ") };
  }));
  add("奖金", month.bonuses.map((item) => ({
    label: `${item.entry.name}（${item.entry.method === "separate" ? "单独计税" : "并入综合所得"}）`,
    amount: item.entry.amount, formula: "发放月计入税前收入，不改变缴费基数。",
    note: item.entry.method === "separate" ? `单独计税 ¥ ${formatMoney(item.separateTax)}，不计入工资累计预扣收入。` : "并入工资累计预扣收入。",
  })));
  add("请假扣款", month.leave.map((item) => {
    const floor = item.entry.minimumSickMonthlyPay;
    const name = item.entry.kind === "custom" ? item.entry.customTypeName ?? leaveLabels.custom : leaveLabels[item.entry.kind];
    return {
      label: `${item.entry.date} ${name}`, amount: item.deduction,
      formula: floor
        ? `max(0, 月薪 − max(月薪 × 支付比例, 保存的月参考下限)) ÷ 日工资除数 × 请假天数；月薪 ¥ ${formatMoney(month.baseSalary)}，支付比例 ${formatPercent(item.entry.paymentRate)}，参考下限 ¥ ${formatMoney(floor)}，除数 ${item.divisor}，天数 ${item.days}。`
        : `月薪 ÷ 日工资除数 × 请假天数 ×（1 − 支付比例）；月薪 ¥ ${formatMoney(month.baseSalary)}，除数 ${item.divisor}，天数 ${item.days}，支付比例 ${formatPercent(item.entry.paymentRate)}。`,
      note: `按当前月薪、工作安排及请假规则估算，请核对单位规则。${floor ? "参考下限仅减少扣款，不补足月薪；保存后不随政策自动更新。" : ""}${item.holidaysMissing ? "节假日未收录，日工资除数按工作制估算。" : ""}`,
    };
  }));
  add("股权归属", month.equityVests.map((item) => ({
    label: `${item.grant.name} · ${item.tranche.date}`, amount: item.tranche.taxableValue ?? null,
    formula: item.tranche.taxableValue == null ? "尚未填写人民币计税价值，未计入个税。" : `归属批次填写的人民币计税价值（${item.tranche.estimated ? "估值" : "实际申报值"}）。`,
    note: "股票价值是非现金收入，不计入到手现金；个税按所选方式估算。",
  })));
  const esppItems: DetailItem[] = [];
  for (const item of month.espp) {
    if (BigInt(item.contribution.replace(".", "")) > 0n) {
      esppItems.push({
        label: `${item.plan.name} 缴款`, amount: item.contribution,
        formula: `月薪 ¥ ${formatMoney(month.baseSalary)} × 缴款比例 ${formatPercent(item.plan.contributionRate)}。`,
        note: "从到手现金中扣除，不影响个税和缴费基数。",
      });
    }
    if (!item.purchase) continue;
    const estimate = item.purchase.estimate;
    if (!estimate) {
      esppItems.push({ label: `${item.plan.name} 本期购买`, amount: null, formula: "缺少价格或汇率，未估算股数、余款和折扣收益个税。", note: "请在股票页补填实际价格。" });
      continue;
    }
    const reference = item.plan.lookback ? "min(期初市价, 购买日市价)" : "购买日市价";
    esppItems.push({
      label: `${item.plan.name} 折扣收益`, amount: estimate.gain,
      formula: `（购买日市价 − 购买价）× 股数 × 汇率；购买价 = ${reference} ×（1 − 折扣 ${formatPercent(item.plan.discountRate)}）。购买日市价 ${item.plan.currency} ${estimate.marketPrice}，购买价 ${item.plan.currency} ${estimate.purchasePrice}，股数 ${estimate.shares}，汇率 ${estimate.fxRate}。`,
      note: `非现金收入，不计入税前收入和到手现金；${item.plan.taxMethod === "separate" ? "按股权激励单独计税" : "并入本月累计应纳税所得"}。${estimate.usesLatestQuote || estimate.offeringPriceMissing ? "部分价格按最近数据估算，请补填实际价格。" : ""}`,
    });
    if (BigInt(estimate.refund.replace(".", "")) > 0n) {
      esppItems.push({ label: `${item.plan.name} 余款退回`, amount: estimate.refund,
        formula: `本期累计缴款 ¥ ${formatMoney(item.purchase.contributions)} − 实际购买金额 ¥ ${formatMoney(estimate.cost)}。`,
        note: "未用于购买的缴款按购买月退回估算。" });
    }
  }
  add("ESPP", esppItems);
  return sections;
}

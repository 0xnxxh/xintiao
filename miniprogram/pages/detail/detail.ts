// 明细：年度估算、逐月工资，点开某个月看工资去向和估算工资条。
import { addMoney, errorMessage, payslip, requireProfile, view } from "../../lib/session";
import { formatMoney, formatPercent, HIDDEN } from "../../shared/format";
import { composition, perHundred } from "../../shared/payroll-flow";
import type { PayrollFlow, UserProfile } from "../../shared/types";

interface Segment { key: string; name: string; amount: string; percent: number; perHundred: string }
interface Row {
  month: number; available: boolean; gross: string; insurance: string; tax: string; netCash: string; housing: string;
  rate: string; jumped: boolean;
}

function segments(flow: PayrollFlow, canShow: boolean): Segment[] {
  const parts = canShow ? composition(flow) : null;
  if (!parts) return [];
  return parts.filter((part) => part.fraction > 0).map((part) => ({
    key: part.key,
    name: part.name,
    amount: `¥ ${formatMoney(part.amount)}`,
    percent: Math.round(part.fraction * 1000) / 10,
    perHundred: perHundred(part.amount, flow.employerCost) ?? "",
  }));
}

Page({
  data: {
    ready: false,
    problem: "",
    blurred: false,
    title: "",
    summary: [] as { label: string; value: string }[],
    bill: [] as { label: string; value: string }[],
    annualSegments: [] as Segment[],
    rows: [] as Row[],
    opened: 0,
    openedProblem: "",
    openedText: "",
    openedSegments: [] as Segment[],
    notices: [] as string[],
  },

  profile: null as UserProfile | null,

  async onShow() {
    this.setData({ opened: 0, openedText: "", openedSegments: [], openedProblem: "" });
    try {
      const loaded = requireProfile();
      if (!loaded) return;
      this.profile = loaded.profile;
      const blurred = loaded.settings.blurred;
      const result = await view(loaded.profile, loaded.settings.basis);
      const money = (value: string) => (blurred ? HIDDEN : `¥ ${formatMoney(value)}`);
      const { bill, flow, canShowComposition } = result.annualBill;
      // 表格列窄，金额不带货币符号
      const cell = (value: string) => (blurred ? HIDDEN : formatMoney(value));
      const rows: Row[] = result.months.map((month, index) => month
        ? {
            month: index + 1, available: true, gross: cell(month.gross), insurance: cell(month.employeeInsurance),
            tax: cell(addMoney(month.tax.tax, month.separateBonusTax, month.equityTax)), netCash: cell(month.netCash),
            housing: money(month.housingFundDeposit),
            rate: blurred ? HIDDEN : formatPercent(month.tax.rate), jumped: !blurred && month.bracketJumped,
          }
        : { month: index + 1, available: false, gross: "", insurance: "", tax: "", netCash: "", housing: "", rate: "", jumped: false });
      const notices: string[] = [];
      if (result.holidaysMissing) notices.push(`${result.year} 年节假日安排尚未收录，相关估算按工作制计算。`);
      if (result.annualTrendError) notices.push(`全年趋势不可用：${result.annualTrendError}`);
      this.setData({
        ready: true, problem: "", blurred, rows, notices,
        title: `${result.year} 年 · ${result.cityName} · 本单位 ${bill.employmentMonths} 个月`,
        summary: [
          { label: "全年税前", value: money(bill.gross) },
          { label: "全年到手", value: money(bill.netCash) },
          { label: "预扣个税", value: money(bill.tax) },
        ],
        bill: [
          { label: "预扣个税占税前", value: blurred ? HIDDEN : bill.taxRatePercent === null ? "不可用" : `${bill.taxRatePercent}%` },
          { label: "公积金缴存（个人 + 单位）", value: money(bill.housingFundDeposit) },
          { label: "养老保险个人缴费", value: money(bill.pensionEmployee) },
          { label: "公司估算成本", value: money(flow.employerCost) },
        ],
        annualSegments: blurred ? [] : segments(flow, canShowComposition),
      });
    } catch (error) {
      this.setData({ ready: true, problem: `计算失败：${errorMessage(error)}` });
    }
  },

  async onMonth(event: WechatMiniprogram.TouchEvent) {
    const month = event.currentTarget.dataset.month as number;
    if (!this.profile || this.data.blurred || !this.data.rows[month - 1].available) return;
    if (this.data.opened === month) {
      this.setData({ opened: 0 });
      return;
    }
    try {
      const detail = await payslip(this.profile, month);
      this.setData({
        opened: month, openedProblem: "", openedText: detail.text,
        openedSegments: segments(detail.flow, detail.canShowComposition),
      });
    } catch (error) {
      this.setData({ opened: month, openedProblem: errorMessage(error), openedText: "", openedSegments: [] });
    }
  },

  onCopy() {
    wx.setClipboardData({ data: this.data.openedText });
  },
});

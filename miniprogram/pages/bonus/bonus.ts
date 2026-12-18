// 奖金：比较一笔奖金并入综合所得和单独计税的全年结果。只试算，不保存。
import { addMoney, compareBonus, errorMessage, removeBonus, requireProfile, saveBonus, saveIfUnchanged } from "../../lib/session";
import { formatMoney, parseMoneyInput } from "../../shared/format";
import type { BonusEntry, UserProfile } from "../../shared/types";

const MONTHS = Array.from({ length: 12 }, (_, index) => `${index + 1} 月`);
const negate = (value: string) => (value.startsWith("-") ? value.slice(1) : `-${value}`);

Page({
  data: {
    blurred: false,
    ready: false,
    year: 0,
    records: [] as { id: string; text: string }[],
    editing: false,
    recordId: "",
    recordName: "",
    recordAmount: "",
    recordMonthIndex: new Date().getMonth(),
    recordMethod: "integrated" as BonusEntry["method"],
    recordEligible: false,
    recordBusy: false,
    recordNotice: "",
    months: MONTHS,
    monthIndex: new Date().getMonth(),
    amountText: "",
    eligible: false,
    busy: false,
    problem: "",
    result: null as null | {
      integrated: { net: string; tax: string };
      separate: { net: string; tax: string };
      verdict: string;
      safeAmount: string;
      leaveNote: boolean;
    },
  },

  profile: null as UserProfile | null,

  onShow() {
    try {
      const loaded = requireProfile();
      if (!loaded) return;
      this.profile = loaded.profile;
      this.showRecords(loaded.profile);
      this.setData({ ready: true, blurred: loaded.settings.blurred, editing: false, result: null, problem: "", recordNotice: "" });
    } catch (error) {
      this.setData({ ready: false, problem: errorMessage(error) });
    }
  },

  showRecords(profile: UserProfile) {
    const year = new Date().getFullYear();
    const records = (profile.bonusEntries ?? []).filter((entry) => entry.year === year)
      .sort((first, second) => first.month - second.month)
      .map((entry) => ({
        id: entry.id,
        text: `${entry.month} 月 · ${entry.name} · ¥ ${formatMoney(entry.amount)} · ${entry.method === "separate" ? "单独计税" : "并入综合所得"}`,
      }));
    this.setData({ year, records });
  },

  onBeginRecord(event: WechatMiniprogram.TouchEvent) {
    const entry = this.profile?.bonusEntries?.find((item) => item.id === event.currentTarget.dataset.id);
    this.setData({
      editing: true, recordId: entry?.id ?? "", recordName: entry?.name ?? "",
      recordAmount: entry?.amount ?? "", recordMonthIndex: entry ? entry.month - 1 : new Date().getMonth(),
      recordMethod: entry?.method ?? "integrated", recordEligible: false, problem: "", recordNotice: "",
    });
  },
  onCancelRecord() { if (!this.data.recordBusy) this.setData({ editing: false, problem: "" }); },
  onRecordInput(event: WechatMiniprogram.Input) {
    this.setData({ [event.currentTarget.dataset.field as string]: event.detail.value, problem: "" });
  },
  onRecordMonth(event: WechatMiniprogram.PickerChange) {
    this.setData({ recordMonthIndex: Number(event.detail.value), problem: "" });
  },
  onRecordMethod(event: WechatMiniprogram.TouchEvent) {
    this.setData({ recordMethod: event.currentTarget.dataset.method as BonusEntry["method"], recordEligible: false, problem: "" });
  },
  onRecordEligible(event: WechatMiniprogram.SwitchChange) { this.setData({ recordEligible: event.detail.value, problem: "" }); },

  async onSaveRecord() {
    const profile = this.profile;
    const data = this.data;
    if (!profile || data.blurred || data.recordBusy) return;
    const amount = parseMoneyInput(data.recordAmount);
    if (!data.recordName.trim() || !amount) return this.setData({ problem: "请填写奖金名称和正数金额，金额最多两位小数。" });
    if (data.recordMethod === "separate" && !data.recordEligible) return this.setData({ problem: "请先确认单独计税资格及本年度使用情况。" });
    this.setData({ recordBusy: true, problem: "" });
    try {
      const updated = await saveBonus(profile, {
        id: data.recordId || undefined, name: data.recordName, amount, month: data.recordMonthIndex + 1, method: data.recordMethod,
      }, data.recordEligible);
      saveIfUnchanged(profile, updated);
      this.profile = updated;
      this.showRecords(updated);
      this.setData({ recordBusy: false, editing: false, result: null, recordNotice: "已保存奖金，工资估算已更新。" });
    } catch (error) {
      this.setData({ recordBusy: false, problem: `没有保存：${errorMessage(error)}` });
    }
  },

  onRemoveRecord(event: WechatMiniprogram.TouchEvent) {
    const id = event.currentTarget.dataset.id as string;
    const record = this.data.records.find((item) => item.id === id);
    if (!record || this.data.blurred || this.data.recordBusy) return;
    wx.showModal({
      title: "删除奖金",
      content: `确定删除「${record.text}」？工资估算会重新计算。`,
      confirmText: "删除",
      confirmColor: "#b42328",
      success: (result) => { if (result.confirm) void this.removeRecord(id); },
    });
  },
  async removeRecord(id: string) {
    const profile = this.profile;
    if (!profile || this.data.blurred || this.data.recordBusy) return;
    this.setData({ recordBusy: true, problem: "" });
    try {
      const updated = await removeBonus(profile, id);
      saveIfUnchanged(profile, updated);
      this.profile = updated;
      this.showRecords(updated);
      this.setData({ recordBusy: false, editing: false, result: null, recordNotice: "已删除奖金，工资估算已更新。" });
    } catch (error) {
      this.setData({ recordBusy: false, problem: `没有删除：${errorMessage(error)}` });
    }
  },

  onAmount(event: WechatMiniprogram.Input) { this.setData({ amountText: event.detail.value, result: null, problem: "" }); },
  onMonth(event: WechatMiniprogram.PickerChange) { this.setData({ monthIndex: Number(event.detail.value), result: null, problem: "" }); },
  onEligible(event: WechatMiniprogram.SwitchChange) { this.setData({ eligible: event.detail.value, result: null, problem: "" }); },

  async onCompare() {
    if (!this.profile || this.data.busy) return;
    const amount = parseMoneyInput(this.data.amountText);
    if (!amount) {
      this.setData({ problem: "奖金请填正数，最多两位小数。" });
      return;
    }
    this.setData({ busy: true, problem: "", result: null });
    try {
      const comparison = await compareBonus(this.profile, amount, this.data.monthIndex + 1, this.data.eligible);
      const difference = addMoney(comparison.separate.annualNetCash, negate(comparison.integrated.annualNetCash));
      const verdict = difference === "0.00"
        ? "两种方式全年到手相同"
        : difference.startsWith("-")
          ? `并入综合所得全年多到手 ¥ ${formatMoney(difference.slice(1))}`
          : `单独计税全年多到手 ¥ ${formatMoney(difference)}`;
      this.setData({
        busy: false,
        result: {
          integrated: {
            net: formatMoney(comparison.integrated.annualNetCash), tax: formatMoney(comparison.integrated.annualWithholding),
          },
          separate: {
            net: formatMoney(comparison.separate.annualNetCash), tax: formatMoney(comparison.separate.annualWithholding),
          },
          verdict,
          safeAmount: comparison.nearestSafeAmount ? formatMoney(comparison.nearestSafeAmount) : "",
          leaveNote: comparison.leaveHolidayEstimateAffectsTax,
        },
      });
    } catch (error) {
      this.setData({ busy: false, problem: errorMessage(error) });
    }
  },
});

import { errorMessage, requireProfile, saveChecked } from "../../lib/session";
import { formatMoney, parseMoneyInput } from "../../shared/format";
import type { SalaryChange, UserProfile } from "../../shared/types";

const MONTHS = Array.from({ length: 12 }, (_, index) => `${index + 1} 月`);

Page({
  data: {
    ready: false,
    blurred: false,
    problem: "",
    notice: "",
    busy: false,
    editing: false,
    originalIndex: -1,
    yearText: "",
    monthIndex: 0,
    salaryText: "",
    months: MONTHS,
    records: [] as { index: number; text: string }[],
  },
  profile: null as UserProfile | null,

  onShow() {
    try {
      const loaded = requireProfile();
      if (!loaded) return;
      if (loaded.settings.blurred) {
        this.profile = null;
        this.setData({ ready: true, blurred: true, problem: "" });
        return;
      }
      this.show(loaded.profile);
      this.setData({ ready: true, blurred: false, editing: false, problem: "", notice: "" });
    } catch (error) {
      this.profile = null;
      this.setData({ ready: false, blurred: false, problem: errorMessage(error) });
    }
  },

  show(profile: UserProfile) {
    this.profile = profile;
    const records = (profile.salaryChanges ?? []).map((change, index) => ({ change, index }))
      .sort((first, second) => first.change.year - second.change.year || first.change.month - second.change.month)
      .map(({ change, index }) => ({
        index,
        text: `${change.year} 年 ${change.month} 月起 · ¥ ${formatMoney(change.salary)}`,
      }));
    this.setData({ records });
  },

  onBegin(event: WechatMiniprogram.TouchEvent) {
    if (!this.profile || this.data.blurred || this.data.busy) return;
    const index = event.currentTarget.dataset.index;
    const originalIndex = typeof index === "number" ? index : -1;
    const change = this.profile.salaryChanges?.[originalIndex];
    this.setData({
      editing: true, originalIndex, yearText: String(change?.year ?? new Date().getFullYear()),
      monthIndex: change ? change.month - 1 : new Date().getMonth(),
      salaryText: change?.salary ?? "", problem: "", notice: "",
    });
  },
  onCancel() { if (!this.data.busy) this.setData({ editing: false, problem: "" }); },
  onInput(event: WechatMiniprogram.Input) {
    this.setData({ [event.currentTarget.dataset.field as string]: event.detail.value, problem: "" });
  },
  onMonth(event: WechatMiniprogram.PickerChange) {
    this.setData({ monthIndex: Number(event.detail.value), problem: "" });
  },

  async onSave() {
    const profile = this.profile;
    const { yearText, monthIndex, salaryText, originalIndex, busy, blurred } = this.data;
    if (!profile || busy || blurred) return;
    const year = Number(yearText);
    const salary = parseMoneyInput(salaryText);
    if (!/^\d{1,4}$/.test(yearText) || year < 1 || year > 9999 || !salary) {
      return this.setData({ problem: "请填写有效年份和正数月薪，金额最多两位小数。" });
    }
    const changes = [...(profile.salaryChanges ?? [])];
    const original = originalIndex >= 0 ? changes.splice(originalIndex, 1)[0] : undefined;
    const change: SalaryChange = { ...original, year, month: monthIndex + 1, salary };
    changes.push(change);
    changes.sort((first, second) => first.year - second.year || first.month - second.month);
    await this.save(profile, changes, "已保存调薪记录，工资估算已更新。");
  },

  onRemove(event: WechatMiniprogram.TouchEvent) {
    const index = event.currentTarget.dataset.index as number;
    const record = this.data.records.find((item) => item.index === index);
    if (!record || this.data.busy || this.data.blurred) return;
    wx.showModal({
      title: "删除调薪记录",
      content: `确定删除「${record.text}」？工资估算会重新计算。`,
      confirmText: "删除",
      confirmColor: "#b42328",
      success: (result) => { if (result.confirm) void this.remove(index); },
    });
  },
  async remove(index: number) {
    const profile = this.profile;
    if (!profile || this.data.busy || this.data.blurred || !profile.salaryChanges?.[index]) return;
    const changes = profile.salaryChanges.filter((_, position) => position !== index);
    await this.save(profile, changes, "已删除调薪记录，工资估算已更新。");
  },
  async save(profile: UserProfile, changes: SalaryChange[], notice: string) {
    const updated: UserProfile = { ...profile, salaryChanges: changes.length ? changes : undefined };
    this.setData({ busy: true, problem: "", notice: "" });
    try {
      await saveChecked(updated, profile);
      this.show(updated);
      this.setData({ busy: false, editing: false, notice });
    } catch (error) {
      this.setData({ busy: false, problem: `没有保存：${errorMessage(error)}` });
    }
  },
});

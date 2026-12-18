// 设置：薪资与工作安排，五险一金和专项附加扣除的入口，以及清除本机数据。
import { cityLabel, errorMessage, requireProfile, saveChecked, saveIfUnchanged, view } from "../../lib/session";
import { AMOUNT_BASES, clearAll, loadSettings, saveSettings, type AmountMotion, type LocalSettings } from "../../lib/store";
import { parseMoneyInput, secondsToTime, timeToSeconds } from "../../shared/format";
import { basisLabels } from "../../shared/labels";
import type { AmountBasis, AmountFont, TotalsDisplay, UserProfile, WeekPattern } from "../../shared/types";

const PATTERNS: { key: "doubleRest" | "singleRest"; label: string }[] = [
  { key: "doubleRest", label: "双休" },
  { key: "singleRest", label: "单休" },
];
const MONTHS = Array.from({ length: 12 }, (_, index) => `${index + 1} 月`);
const DAYS = Array.from({ length: 31 }, (_, index) => `${index + 1} 日`);
const TOTALS_MODES: TotalsDisplay[] = ["hidden", "collapsed", "expanded"];
const AMOUNT_FONTS: AmountFont[] = ["system", "tall", "serif", "monospace"];

Page({
  data: {
    ready: false,
    blurred: false,
    problem: "",
    saved: false,
    saving: false,
    dirty: false,
    reviewDue: false,
    reviewing: false,
    reviewNotice: "",
    cityId: "",
    cityLabel: "",
    salaryText: "",
    months: MONTHS,
    startMonthIndex: 0,
    startMonthChanged: false,
    formYear: 0,
    start: "09:30",
    end: "18:30",
    hasBreak: true,
    breakStart: "12:00",
    breakEnd: "13:00",
    patterns: PATTERNS,
    pattern: "doubleRest",
    /** 大小周、自定义工作日在小程序里不能编辑，保存时原样保留 */
    otherPattern: false,
    followsHolidays: true,
    days: DAYS,
    paydayIndex: 9,
    deductionCount: 0,
    salaryChangeCount: 0,
    amountMotion: "continuous" as AmountMotion,
    motions: [{ key: "heartbeat", label: "心跳" }, { key: "continuous", label: "连续" }, { key: "splitFlap", label: "翻页" }],
    showBasisTabs: true,
    basisIndex: 1,
    basisLabels: AMOUNT_BASES.map((basis) => basisLabels[basis]),
    basisChoices: AMOUNT_BASES.map((key) => ({ key, label: basisLabels[key], checked: true, disabled: key === "netCash" })),
    totalsLabels: ["不显示", "默认折叠", "默认展开"],
    totalsIndex: 2,
    fontLabels: ["系统", "修长", "衬线", "等宽"],
    fontIndex: 1,
    displayProblem: "",
  },

  profile: null as UserProfile | null,

  onShow() {
    try {
      const loaded = requireProfile();
      if (!loaded) return;
      this.showDisplaySettings(loaded.settings);
      if (loaded.settings.blurred) {
        this.profile = null;
        this.setData({ ready: true, blurred: true, problem: "" });
        return;
      }
      const profile = loaded.profile;
      this.profile = profile;
      const year = new Date().getFullYear();
      const schedule = profile.schedule;
      const pattern = Object.keys(profile.weekPattern)[0];
      this.setData({
        ready: true, blurred: false, problem: "", saved: false,
        dirty: false, reviewDue: profile.lastAnnualReviewYear === undefined || profile.lastAnnualReviewYear < year,
        reviewing: false, reviewNotice: "",
        cityId: profile.cityID,
        cityLabel: "",
        salaryText: profile.monthlySalary,
        startMonthIndex: profile.startYear !== undefined && profile.startYear < year ? 0 : profile.startMonth - 1,
        startMonthChanged: false,
        formYear: year,
        start: secondsToTime(schedule.start),
        // 跨午夜的下班时间按次日处理
        end: secondsToTime(schedule.end % 86400),
        hasBreak: schedule.lunchStart != null && schedule.lunchEnd != null && !schedule.breakDisabled,
        breakStart: secondsToTime(schedule.lunchStart ?? 12 * 3600),
        breakEnd: secondsToTime(schedule.lunchEnd ?? 13 * 3600),
        pattern,
        otherPattern: !PATTERNS.some((item) => item.key === pattern),
        followsHolidays: profile.followsHolidays,
        paydayIndex: profile.payday - 1,
        deductionCount: profile.specialDeductions.length,
        salaryChangeCount: profile.salaryChanges?.length ?? 0,
      });
      cityLabel(profile.cityID).then(
        (label) => { if (this.data.cityId === profile.cityID) this.setData({ cityLabel: label }); },
        (error) => { this.setData({ problem: errorMessage(error) }); },
      );
    } catch (error) {
      this.profile = null;
      this.setData({ ready: false, blurred: false, problem: errorMessage(error) });
    }
  },

  showDisplaySettings(settings: LocalSettings) {
    this.setData({
      amountMotion: settings.amountMotion, showBasisTabs: settings.showBasisTabs,
      totalsIndex: TOTALS_MODES.indexOf(settings.totalsDisplay),
      fontIndex: AMOUNT_FONTS.indexOf(settings.amountFont),
      basisIndex: AMOUNT_BASES.indexOf(settings.basis),
      basisChoices: AMOUNT_BASES.map((key) => ({
        key, label: basisLabels[key], checked: settings.basisTabs.includes(key), disabled: key === settings.basis,
      })),
      displayProblem: "",
    });
  },
  saveDisplaySettings(update: (settings: LocalSettings) => LocalSettings) {
    try {
      const settings = update(loadSettings());
      saveSettings(settings);
      this.showDisplaySettings(settings);
    } catch (error) {
      try {
        this.showDisplaySettings(loadSettings());
        this.setData({ displayProblem: `显示设置未保存：${errorMessage(error)}` });
      } catch (loadError) {
        this.setData({ displayProblem: `显示设置未保存：${errorMessage(error)}；无法重新读取：${errorMessage(loadError)}` });
      }
    }
  },
  onDisplayMotion(event: WechatMiniprogram.TouchEvent) {
    const motion = event.currentTarget.dataset.key as AmountMotion;
    if (!["continuous", "heartbeat", "splitFlap"].includes(motion)) return;
    this.saveDisplaySettings((settings) => ({ ...settings, amountMotion: motion }));
  },
  onShowBasisTabs(event: WechatMiniprogram.SwitchChange) {
    this.saveDisplaySettings((settings) => ({ ...settings, showBasisTabs: event.detail.value }));
  },
  onTotalsDisplay(event: WechatMiniprogram.PickerChange) {
    const totalsDisplay = TOTALS_MODES[Number(event.detail.value)];
    if (!totalsDisplay) return;
    this.saveDisplaySettings((settings) => ({ ...settings, totalsDisplay }));
  },
  onAmountFont(event: WechatMiniprogram.PickerChange) {
    const amountFont = AMOUNT_FONTS[Number(event.detail.value)];
    if (!amountFont) return;
    this.saveDisplaySettings((settings) => ({ ...settings, amountFont }));
  },
  onDisplayBasis(event: WechatMiniprogram.PickerChange) {
    const basis = AMOUNT_BASES[Number(event.detail.value)];
    if (!basis) return;
    this.saveDisplaySettings((settings) => ({
      ...settings, basis, basisTabs: AMOUNT_BASES.filter((item) => item === basis || settings.basisTabs.includes(item)),
    }));
  },
  onBasisTab(event: WechatMiniprogram.SwitchChange) {
    const basis = event.currentTarget.dataset.key as AmountBasis;
    if (!AMOUNT_BASES.includes(basis)) return;
    this.saveDisplaySettings((settings) => {
      if (!event.detail.value && basis === settings.basis) throw new Error("显示的口径必须包含当前口径。");
      return { ...settings, basisTabs: AMOUNT_BASES.filter((item) => item === basis ? event.detail.value : settings.basisTabs.includes(item)) };
    });
  },

  touched() { this.setData({ saved: false, dirty: true, problem: "", reviewNotice: "" }); },
  onCity(event: WechatMiniprogram.CustomEvent<{ id: string; province: string; name: string }>) {
    const { id, province, name } = event.detail;
    this.setData({ cityId: id, cityLabel: province && province !== name ? `${province} · ${name}` : name });
    this.touched();
  },
  onSalary(event: WechatMiniprogram.Input) { this.setData({ salaryText: event.detail.value }); this.touched(); },
  onPick(event: WechatMiniprogram.PickerChange) {
    const field = event.currentTarget.dataset.field as string;
    const value = event.detail.value as string;
    this.setData({ [field]: field.endsWith("Index") ? Number(value) : value });
    if (field === "startMonthIndex") this.setData({ startMonthChanged: true });
    this.touched();
  },
  onSwitch(event: WechatMiniprogram.SwitchChange) {
    this.setData({ [event.currentTarget.dataset.field as string]: event.detail.value });
    this.touched();
  },
  onPattern(event: WechatMiniprogram.TouchEvent) {
    this.setData({ pattern: event.currentTarget.dataset.key as string, otherPattern: false });
    this.touched();
  },
  onMarkStartMonth() {
    this.setData({ startMonthChanged: true });
    this.touched();
  },

  async onSave() {
    const profile = this.profile;
    if (!profile || this.data.saving || this.data.reviewing) return;
    const data = this.data;
    if (data.startMonthChanged && data.formYear !== new Date().getFullYear()) {
      return this.setData({ problem: "年份已变化，请重新打开设置后修改入职月份。" });
    }
    const salary = parseMoneyInput(data.salaryText);
    const [start, endOfDay, breakStart, breakEnd] = [data.start, data.end, data.breakStart, data.breakEnd].map(timeToSeconds);
    if (!salary) return this.setData({ problem: "月薪请填正数，最多两位小数。" });
    if (start === null || endOfDay === null || breakStart === null || breakEnd === null) {
      return this.setData({ problem: "工作时间格式不正确。" });
    }
    if (start === endOfDay) return this.setData({ problem: "上班和下班时间不能相同。" });
    // 下班早于上班表示次日下班
    const end = endOfDay > start ? endOfDay : endOfDay + 86400;
    if (data.hasBreak && !(start <= breakStart && breakStart < breakEnd && breakEnd <= end)) {
      return this.setData({ problem: "休息时段须在上下班时间之内。" });
    }
    const weekPattern: WeekPattern = data.otherPattern
      ? profile.weekPattern
      : data.pattern === "singleRest" ? { singleRest: {} } : { doubleRest: {} };
    const updated: UserProfile = {
      ...profile,
      cityID: data.cityId,
      monthlySalary: salary,
      ...(data.startMonthChanged ? { startYear: data.formYear, startMonth: data.startMonthIndex + 1 } : {}),
      schedule: data.hasBreak
        ? { ...profile.schedule, start, end, lunchStart: breakStart, lunchEnd: breakEnd, breakDisabled: false }
        : { ...profile.schedule, start, end, breakDisabled: true },
      weekPattern,
      followsHolidays: data.followsHolidays,
      payday: data.paydayIndex + 1,
    };
    this.setData({ saving: true, problem: "" });
    try {
      await saveChecked(updated, profile, data.startMonthChanged ? data.formYear : undefined);
      this.profile = updated;
      this.setData({ saving: false, saved: true, dirty: false, startMonthChanged: false });
    } catch (error) {
      this.setData({ saving: false, problem: `没有保存：${errorMessage(error)}` });
    }
  },

  async onConfirmReview() {
    const profile = this.profile;
    const { reviewDue, reviewing, saving, formYear, dirty, blurred } = this.data;
    if (!profile || !reviewDue || reviewing || saving || blurred) return;
    if (dirty) return this.setData({ problem: "请先保存当前修改，再确认年度设置。" });
    if (formYear !== new Date().getFullYear()) return this.setData({ problem: "年份已变化，请重新打开设置。" });
    this.setData({ reviewing: true, problem: "" });
    try {
      const settings = loadSettings();
      if (settings.blurred) throw new Error("请先恢复显示金额，再核对本年设置。");
      const result = await view(profile, settings.basis);
      if (result.year !== formYear || formYear !== new Date().getFullYear()) throw new Error("年份已变化，请重新打开设置。");
      if (loadSettings().blurred) throw new Error("请先恢复显示金额，再核对本年设置。");
      const updated = { ...profile, lastAnnualReviewYear: formYear };
      saveIfUnchanged(profile, updated);
      this.profile = updated;
      this.setData({ reviewing: false, reviewDue: false, reviewNotice: "已确认本年设置。" });
    } catch (error) {
      this.setData({ reviewing: false, problem: `未确认：${errorMessage(error)}` });
    }
  },

  onOpen(event: WechatMiniprogram.TouchEvent) {
    if (this.data.saving || this.data.reviewing) return;
    const url = event.currentTarget.dataset.url as string;
    if (!this.data.dirty) return wx.navigateTo({ url });
    wx.showModal({
      title: "放弃未保存的修改？",
      content: "离开设置页后，本页未保存的修改将丢失。",
      confirmText: "放弃修改",
      success: (result) => { if (result.confirm) wx.navigateTo({ url }); },
    });
  },

  onClear() {
    wx.showModal({
      title: "清除本机数据",
      content: "将删除这台手机上保存的薪资档案和显示设置，无法恢复。",
      confirmText: "清除",
      confirmColor: "#b42328",
      success: (result) => {
        if (!result.confirm) return;
        try {
          clearAll();
          wx.reLaunch({ url: "/pages/onboarding/onboarding" });
        } catch (error) {
          this.setData({ problem: `清除失败：${errorMessage(error)}` });
        }
      },
    });
  },
});

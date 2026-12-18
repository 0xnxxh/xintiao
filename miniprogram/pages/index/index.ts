// 首页：今日已赚随时间跳动，以及工作状态、今日进度和累计。
import { asTickView, errorMessage, tick, view, type EngineTick } from "../../lib/session";
import { AMOUNT_BASES, loadProfile, loadSettings, saveSettings, type AmountMotion, type LocalSettings } from "../../lib/store";
import { formatMoney, HIDDEN } from "../../shared/format";
import { basisLabels, stateSubtitle, stateTitle } from "../../shared/labels";
import { amountAt, nextHeartbeatDelay } from "../../shared/live-amount";
import type { AmountBasis, AmountFont, TotalsDisplay, UserProfile } from "../../shared/types";

interface Digit { key: string; text: string; previous: string; flipping: boolean; phase: boolean; numeric: boolean }

function amountDigits(amount: string, previous: Digit[], animate: boolean): Digit[] {
  const [whole, fraction = ""] = amount.split(".");
  const parts = [...whole].map((text, index) => ({ key: `w${whole.length - index}`, text }));
  if (amount.includes(".")) parts.push({ key: "dot", text: "." }, ...[...fraction].map((text, index) => ({ key: `f${index}`, text })));
  return parts.map(({ key, text }) => {
    const old = previous.find((item) => item.key === key);
    const numeric = /^\d$/.test(text);
    const flipping = !!(animate && old && old.numeric && numeric && old.text !== text);
    return { key, text, previous: flipping ? old!.text : text, flipping, phase: flipping ? !old!.phase : old?.phase ?? false, numeric };
  });
}

Page({
  data: {
    ready: false,
    problem: "",
    notices: [] as string[],
    reviewDue: false,
    cityName: "",
    blurred: false,
    basis: "netCash" as AmountBasis,
    bases: AMOUNT_BASES.map((key) => ({ key, label: basisLabels[key] })),
    showBasisTabs: true,
    totalsDisplay: "expanded" as TotalsDisplay,
    totalsExpanded: true,
    motion: "continuous" as AmountMotion,
    amountFont: "tall" as AmountFont,
    heartbeatActive: false,
    heartbeatDelay: 0,
    digits: [] as Digit[],
    amount: "",
    stateTitle: "",
    stateSubtitle: "",
    progress: 0,
    progressText: "",
    monthToDate: "",
    yearToDate: "",
    housingFund: "",
    payday: "",
  },

  profile: null as UserProfile | null,
  settings: null as LocalSettings | null,
  latest: null as EngineTick | null,
  tickTimer: 0,
  frameTimer: 0,
  visible: false,
  showId: 0,

  async onShow() {
    this.stopTimers();
    this.visible = true;
    const showId = ++this.showId;
    try {
      this.profile = loadProfile();
      this.settings = loadSettings();
    } catch (error) {
      this.setData({ ready: true, problem: errorMessage(error) });
      return;
    }
    if (!this.profile) {
      wx.reLaunch({ url: "/pages/onboarding/onboarding" });
      return;
    }
    this.latest = null;
    this.setData({
      basis: this.settings.basis, blurred: this.settings.blurred, showBasisTabs: this.settings.showBasisTabs,
      totalsDisplay: this.settings.totalsDisplay, totalsExpanded: this.settings.totalsDisplay === "expanded",
      bases: AMOUNT_BASES.filter((key) => this.settings!.basisTabs.includes(key)).map((key) => ({ key, label: basisLabels[key] })),
      motion: this.settings.amountMotion, amountFont: this.settings.amountFont, amount: "", digits: [], heartbeatDelay: -(Date.now() % 1200),
    });
    try {
      const result = await view(this.profile, this.settings.basis);
      if (!this.visible || this.showId !== showId) return;
      const notices: string[] = [];
      if (result.holidaysMissing) notices.push(`${result.year} 年节假日安排尚未收录，工作日按工作制估算。`);
      if (result.paydayHolidaysMissing) notices.push("部分年份节假日尚未收录，发薪日按工作制估算。");
      this.setData({ ready: true, problem: "", notices, cityName: result.cityName });
      this.render(result.tick);
    } catch (error) {
      if (!this.visible || this.showId !== showId) return;
      this.setData({ ready: true, problem: `计算失败：${errorMessage(error)}` });
      return;
    }
    this.tickTimer = setInterval(() => { void this.refresh(); }, 1000);
    this.scheduleFrame();
  },

  // 页面不可见时停止刷新；再次显示时按当前时间重新计算
  onHide() { this.visible = false; this.showId += 1; this.stopTimers(); },
  onUnload() { this.visible = false; this.showId += 1; this.stopTimers(); },

  stopTimers() {
    clearInterval(this.tickTimer);
    clearTimeout(this.frameTimer);
  },
  scheduleFrame() {
    if (!this.visible) return;
    const delay = this.data.motion === "heartbeat" ? nextHeartbeatDelay(Date.now()) : this.data.motion === "splitFlap" ? 800 : 200;
    this.frameTimer = setTimeout(() => {
      if (!this.visible) return;
      this.renderAmount();
      this.scheduleFrame();
    }, delay);
  },

  async refresh() {
    if (!this.profile || !this.settings) return;
    const profile = this.profile;
    const basis = this.settings.basis;
    const showId = this.showId;
    try {
      const result = await tick(profile, basis);
      if (this.visible && this.showId === showId && this.profile === profile && this.settings?.basis === basis) this.render(result);
    } catch (error) {
      if (!this.visible || this.showId !== showId || this.settings?.basis !== basis) return;
      this.stopTimers();
      this.setData({ problem: `计算失败：${errorMessage(error)}` });
    }
  },

  render(latest: EngineTick, forceAmount = false) {
    this.latest = latest;
    const blurred = this.data.blurred;
    const dashboard = latest.dashboard;
    const money = (value: string, available = true) =>
      !available ? "不可用" : blurred ? HIDDEN : `¥ ${formatMoney(value)}`;
    const percent = Math.round(Math.min(Math.max(latest.dayProgress, 0), 1) * 100);
    const heartbeatActive = latest.earning && !blurred && dashboard.snapshot.amountAvailable && this.data.motion === "heartbeat";
    this.setData({
      reviewDue: !!this.profile && (this.profile.lastAnnualReviewYear === undefined
        || this.profile.lastAnnualReviewYear < Number(latest.today.slice(0, 4))),
      stateTitle: latest.onLeave ? `${stateTitle(dashboard.snapshot.state)} · 有请假记录` : stateTitle(dashboard.snapshot.state),
      stateSubtitle: stateSubtitle(dashboard, blurred),
      progress: percent,
      progressText: `今日进度 ${percent}%`,
      monthToDate: money(dashboard.snapshot.monthToDate, dashboard.snapshot.amountAvailable),
      yearToDate: money(dashboard.yearToDate, dashboard.yearToDateAvailable),
      housingFund: money(dashboard.housingFundYearToDate),
      payday: !dashboard.paydayAvailable ? "不可用" : dashboard.daysToPayday === 0 ? "今天" : `${dashboard.daysToPayday} 天`,
      heartbeatActive,
      heartbeatDelay: heartbeatActive && !this.data.heartbeatActive ? -(Date.now() % 1200) : this.data.heartbeatDelay,
    });
    if (forceAmount || !latest.earning || blurred || !dashboard.snapshot.amountAvailable || !this.data.amount) this.renderAmount();
  },

  renderAmount() {
    const latest = this.latest;
    if (!latest) return;
    let amount: string;
    if (!latest.dashboard.snapshot.amountAvailable) amount = "不可用";
    else if (this.data.blurred) amount = HIDDEN;
    else amount = amountAt(asTickView(latest), Date.now()) ?? "不可用";
    if (amount !== this.data.amount) {
      const showDigits = this.data.motion === "splitFlap" && !this.data.blurred && amount !== "不可用";
      const digits = showDigits ? amountDigits(amount, this.data.digits, latest.earning) : [];
      this.setData({ amount, digits });
    }
  },

  onBasis(event: WechatMiniprogram.TouchEvent) {
    if (!this.settings) return;
    const basis = event.currentTarget.dataset.key as AmountBasis;
    if (!this.settings.showBasisTabs || !this.settings.basisTabs.includes(basis)) return;
    try {
      const settings = loadSettings();
      if (!settings.basisTabs.includes(basis)) throw new Error("显示的口径已变化，请重新打开首页。");
      const updated = { ...settings, basis };
      saveSettings(updated);
      this.settings = updated;
      this.setData({ basis, digits: [], amount: "" });
      if (this.latest) this.render({ ...this.latest, dashboard: this.latest.dashboards[basis] }, true);
      void this.refresh();
    } catch (error) {
      this.setData({ problem: `切换口径失败：${errorMessage(error)}` });
    }
  },

  onToggleBlur() {
    if (!this.settings) return;
    try {
      const updated = { ...loadSettings(), blurred: !this.settings.blurred };
      saveSettings(updated);
      this.settings = updated;
      this.setData({ blurred: this.settings.blurred });
      if (this.latest) this.render(this.latest, true);
    } catch (error) {
      this.setData({ problem: `隐私设置未保存：${errorMessage(error)}` });
    }
  },
  onToggleTotals() {
    if (this.data.totalsDisplay !== "hidden") this.setData({ totalsExpanded: !this.data.totalsExpanded });
  },
  onOpenReview() {
    if (!this.data.blurred) wx.switchTab({ url: "/pages/settings/settings" });
  },
});

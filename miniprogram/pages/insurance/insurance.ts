// 五险一金：申报基数和公积金个人比例，并列出本月按当前设置算出的各项缴费。
import { errorMessage, requireProfile, saveChecked, view, type EngineView } from "../../lib/session";
import { formatMoney, formatPercent, parseMoneyInput, parsePercentRate, rateToPercent } from "../../shared/format";
import type { ContributionLine, UserProfile } from "../../shared/types";

/** 引擎给出的缴费项目还带有险种，界面类型里没有列出 */
type Line = ContributionLine & { kind: string };

Page({
  data: {
    ready: false,
    blurred: false,
    problem: "",
    saved: false,
    saving: false,
    month: 0,
    socialText: "",
    housingText: "",
    rateText: "",
    hasHousingFund: false,
    lines: [] as { id: string; name: string; base: string; clamped: boolean; rates: string; employee: string; employer: string }[],
  },

  profile: null as UserProfile | null,
  housingItemId: "",

  async onShow() {
    try {
      const loaded = requireProfile();
      if (!loaded) return;
      if (loaded.settings.blurred) {
        this.profile = null;
        this.setData({ ready: true, blurred: true, problem: "" });
        return;
      }
      this.profile = loaded.profile;
      this.showLines(await view(loaded.profile, loaded.settings.basis));
      const rate = this.housingItemId ? loaded.profile.insuranceOverrides[this.housingItemId]?.employeeRate : undefined;
      this.setData({
        ready: true, blurred: false, problem: "", saved: false,
        socialText: loaded.profile.socialBase ?? "",
        housingText: loaded.profile.housingBase ?? "",
        rateText: rate ? rateToPercent(rate) : "",
      });
    } catch (error) {
      this.profile = null;
      this.setData({ ready: false, blurred: false, problem: errorMessage(error) });
    }
  },

  showLines(result: EngineView) {
    const index = Number(result.tick.today.slice(5, 7)) - 1;
    const month = result.months[index] ?? result.months.find((item) => item !== null) ?? null;
    const lines = (month?.contributions ?? []) as Line[];
    this.housingItemId = lines.find((line) => line.kind === "housingFund")?.itemId ?? "";
    this.setData({
      month: month?.month ?? 0,
      hasHousingFund: this.housingItemId !== "",
      lines: lines.map((line) => ({
        id: line.itemId,
        name: line.name,
        base: formatMoney(line.base),
        clamped: line.baseClamped,
        rates: `个人 ${formatPercent(line.employeeRate)} · 单位 ${formatPercent(line.employerRate)}`,
        employee: formatMoney(line.employee),
        employer: formatMoney(line.employer),
      })),
    });
  },

  onInput(event: WechatMiniprogram.Input) {
    this.setData({ [event.currentTarget.dataset.field as string]: event.detail.value, saved: false, problem: "" });
  },

  async onSave() {
    const profile = this.profile;
    if (!profile || this.data.saving) return;
    const { socialText, housingText, rateText } = this.data;
    // 留空表示按月薪或当地默认比例
    const base = (text: string) => (text.trim() ? parseMoneyInput(text) : undefined);
    const [social, housing] = [base(socialText), base(housingText)];
    if (social === null || housing === null) return this.setData({ problem: "申报基数请填正数，最多两位小数；留空表示按月薪。" });
    const rate = rateText.trim() ? parsePercentRate(rateText.trim()) : undefined;
    if (rate === null) return this.setData({ problem: "公积金个人比例请填 0 到 100 之间的数字；留空表示按当地默认比例。" });

    const updated: UserProfile = { ...profile, insuranceOverrides: { ...profile.insuranceOverrides } };
    if (social) updated.socialBase = social; else delete updated.socialBase;
    if (housing) updated.housingBase = housing; else delete updated.housingBase;
    if (this.housingItemId) {
      const current = updated.insuranceOverrides[this.housingItemId] ?? { clampBase: true };
      const next = { ...current };
      if (rate) next.employeeRate = rate; else delete next.employeeRate;
      if (next.base === undefined && next.employeeRate === undefined && next.employerRate === undefined) {
        delete updated.insuranceOverrides[this.housingItemId];
      } else {
        updated.insuranceOverrides[this.housingItemId] = next;
      }
    }
    this.setData({ saving: true, problem: "" });
    try {
      this.showLines(await saveChecked(updated));
      this.profile = updated;
      this.setData({ saving: false, saved: true });
    } catch (error) {
      this.setData({ saving: false, problem: `没有保存：${errorMessage(error)}` });
    }
  },
});

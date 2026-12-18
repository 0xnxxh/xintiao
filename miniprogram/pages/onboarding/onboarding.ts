// 首次使用：选工作城市、填税前月薪。工作时间等用默认值，之后在设置里改。
import { errorMessage, newProfile, view } from "../../lib/session";
import { loadSettings, saveProfile } from "../../lib/store";
import { parseMoneyInput } from "../../shared/format";

Page({
  data: {
    cityId: "",
    cityLabel: "",
    salaryText: "",
    blocker: "请先选择工作城市",
    saving: false,
    problem: "",
  },

  onCity(event: WechatMiniprogram.CustomEvent<{ id: string; province: string; name: string }>) {
    const { id, province, name } = event.detail;
    this.setData({ cityId: id, cityLabel: province && province !== name ? `${province} · ${name}` : name });
    this.refreshBlocker();
  },

  onSalary(event: WechatMiniprogram.Input) {
    this.setData({ salaryText: event.detail.value });
    this.refreshBlocker();
  },

  /** 「开始」不可用时说明还差什么。 */
  refreshBlocker() {
    const { cityId, salaryText } = this.data;
    let blocker = "";
    if (!cityId) blocker = "请先选择工作城市";
    else if (!parseMoneyInput(salaryText)) blocker = salaryText.trim() ? "月薪请填正数，最多两位小数" : "请填写税前月薪";
    this.setData({ blocker, problem: "" });
  },

  async onFinish() {
    const salary = parseMoneyInput(this.data.salaryText);
    if (this.data.blocker || !salary || this.data.saving) return;
    this.setData({ saving: true, problem: "" });
    try {
      const profile = await newProfile(this.data.cityId, salary);
      // 先确认这份档案算得出结果，再保存
      await view(profile, loadSettings().basis);
      saveProfile(profile);
      wx.reLaunch({ url: "/pages/index/index" });
    } catch (error) {
      this.setData({ saving: false, problem: errorMessage(error) });
    }
  },
});

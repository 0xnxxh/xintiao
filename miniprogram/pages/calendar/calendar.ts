import { calendarApply, calendarDays, errorMessage, requireProfile, saveChecked, sickPreview } from "../../lib/session";
import { formatMoney, formatPercent, parsePercentRate, rateToPercent } from "../../shared/format";
import { formatHours, overtimeMinutes as calculateOvertimeMinutes, parseHours } from "../../shared/calendar-ux";
import type { CalendarAction, CalendarDay, LeaveDuration, LeaveEntry, LeaveKind, OvertimeEntry, SickPreview, SickPreviewRequest, UserProfile } from "../../shared/types";

const LEAVE_LABELS: Record<LeaveKind, string> = { personal: "事假", unpaid: "无薪假", sick: "病假", paid: "带薪假", custom: "自定义请假" };
const OVERTIME_LABELS: Record<OvertimeEntry["kind"], string> = { weekday: "工作日", restDay: "休息日", statutoryHoliday: "法定节假日" };
const WEEKDAYS = ["一", "二", "三", "四", "五", "六", "日"];
const pad = (value: number) => String(value).padStart(2, "0");
const localDate = () => {
  const date = new Date();
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
};
const durationLabel = (duration: LeaveDuration) => "fullDay" in duration ? "全天" : "halfDay" in duration ? "半天" : `${formatHours(duration.minutes._0)} 小时`;
function parseDuration(index: number, text: string): LeaveDuration | null {
  if (index === 0) return { fullDay: {} };
  if (index === 1) return { halfDay: {} };
  const minutes = parseHours(text, 1440);
  return minutes === null ? null : { minutes: { _0: minutes } };
}
function defaultRate(profile: UserProfile | null, kind: LeaveKind): string {
  const rules = profile?.leaveRules;
  const rates: Record<LeaveKind, string> = {
    personal: rules?.personalPaymentRate ?? "0", unpaid: rules?.unpaidPaymentRate ?? "0",
    sick: rules?.sickPaymentRate ?? "0.6", paid: rules?.paidPaymentRate ?? "1", custom: "0",
  };
  return rateToPercent(rates[kind]);
}

interface Cell extends Partial<CalendarDay> { key: string; label: string; selected: boolean; rest: boolean }
interface RecordItem { id: string; type: "leave" | "overtime"; text: string }
type SupportedAction = Extract<CalendarAction, { type: "workday" | "trip" | "leave" | "editLeave" | "removeLeave" | "overtime" | "editOvertime" | "removeOvertime" }>;

Page({
  data: {
    ready: false, blurred: false, problem: "", notice: "", busy: false,
    year: 0, month: 0, weekdays: WEEKDAYS, cells: [] as Cell[],
    start: "", end: "", selectingEnd: false, records: [] as RecordItem[],
    mode: "leave" as "leave" | "overtime",
    leaveKinds: ["事假", "无薪假", "病假", "带薪假"],
    leaveValues: ["personal", "unpaid", "sick", "paid"] as LeaveKind[],
    leaveKind: "personal" as LeaveKind, leaveIndex: 0,
    durations: ["全天", "半天", "按小时"], durationIndex: 0, leaveHours: "1", paymentPercent: "0",
    includeRestDays: false, acceptMissingHolidays: false,
    overtimeHours: "1", overtimeDurationIndex: 2, overtimeHint: "",
    overtimeKinds: ["自动判断", "工作日", "休息日", "法定节假日"], overtimeKindIndex: 0,
    paidNextMonth: false, isCompensated: false,
    editingType: "" as "" | "leave" | "overtime", editingId: "",
    editingSick: false, sickConfirmed: false, useSickMinimum: false,
    sickDays: [] as { date: string; text: string; belowFloor: boolean; floorAboveSalary: boolean; hasGuidance: boolean }[],
    sickMissing: "",
  },
  profile: null as UserProfile | null,
  requestId: 0,
  sickPreviewValue: null as SickPreview | null,
  sickPreviewKey: "",

  async onShow() {
    try {
      const loaded = requireProfile();
      if (!loaded) return;
      this.profile = loaded.settings.blurred ? null : loaded.profile;
      if (loaded.settings.blurred) {
        this.setData({ ready: true, blurred: true, problem: "" });
        return;
      }
      const today = localDate();
      const year = Number(today.slice(0, 4));
      const month = Number(today.slice(5, 7));
      const rate = loaded.profile.leaveRules?.personalPaymentRate ?? "0";
      this.setData({ ready: true, blurred: false, problem: "", notice: "", year, month, start: today, end: today,
        selectingEnd: false, editingType: "", editingSick: false, sickConfirmed: false, useSickMinimum: false,
        sickDays: [], sickMissing: "", mode: "leave", leaveKind: "personal", leaveIndex: 0, durationIndex: 0,
        leaveHours: "1", includeRestDays: false, acceptMissingHolidays: false, paymentPercent: rateToPercent(rate),
        overtimeHours: "1", overtimeDurationIndex: 2, overtimeHint: "", overtimeKindIndex: 0, paidNextMonth: false, isCompensated: false });
      this.sickPreviewValue = null;
      await this.refresh();
    } catch (error) {
      this.setData({ ready: false, problem: errorMessage(error) });
    }
  },

  async refresh() {
    const profile = this.profile;
    if (!profile) return;
    const requestId = ++this.requestId;
    const { year, month } = this.data;
    try {
      const days = await calendarDays(profile, year, month);
      if (requestId !== this.requestId) return;
      const first = new Date(0);
      first.setFullYear(year, month - 1, 1);
      const firstWeekday = (first.getDay() + 6) % 7;
      const blanks: Cell[] = Array.from({ length: firstWeekday }, (_, index) => ({ key: `blank${index}`, label: "", selected: false, rest: false }));
      const cells: Cell[] = days.map((day) => ({
        ...day, key: day.date, label: String(Number(day.date.slice(8))),
        selected: day.date >= this.data.start && day.date <= this.data.end,
        rest: day.dayType === "restDay" || day.dayType === "adjustedRest" || day.dayType === "statutoryHoliday",
      }));
      this.setData({ cells: [...blanks, ...cells] });
      this.showRecords();
    } catch (error) {
      if (requestId === this.requestId) this.setData({ problem: errorMessage(error) });
    }
  },

  showRecords() {
    const profile = this.profile;
    if (!profile) return;
    const { start, end } = this.data;
    const within = (date: string) => date >= start && date <= end;
    const leaves: RecordItem[] = (profile.leaveEntries ?? []).filter((entry) => within(entry.date)).map((entry) => ({
      id: entry.id, type: "leave",
      text: `${entry.date} · ${entry.customTypeName ?? LEAVE_LABELS[entry.kind]} · ${durationLabel(entry.duration)} · 支付 ${formatPercent(entry.paymentRate)}${entry.minimumSickMonthlyPay ? " · 已应用病假参考下限" : ""}`,
    }));
    const overtime: RecordItem[] = (profile.overtimeEntries ?? []).filter((entry) => within(entry.date)).map((entry) => ({
      id: entry.id, type: "overtime",
      text: `${entry.date} · ${OVERTIME_LABELS[entry.kind]}加班 · ${formatHours(entry.minutes)} 小时${entry.isCompensated ? " · 调休" : ""}${entry.paidNextMonth ? " · 下月发放" : ""}`,
    }));
    this.setData({ records: [...leaves, ...overtime].sort((first, second) => first.text.localeCompare(second.text)) });
  },

  onMonthChange(event: WechatMiniprogram.TouchEvent) {
    if (this.data.busy) return;
    let year = this.data.year;
    let month = this.data.month + Number(event.currentTarget.dataset.delta);
    if (month < 1) { year -= 1; month = 12; }
    if (month > 12) { year += 1; month = 1; }
    if (year < 1 || year > 9999) return;
    this.setData({ year, month, problem: "" });
    void this.refresh();
  },
  onDay(event: WechatMiniprogram.TouchEvent) {
    if (this.data.busy || this.data.editingType) return;
    const date = event.currentTarget.dataset.date as string;
    if (!date) return;
    this.clearSickPreview();
    if (this.data.selectingEnd) {
      this.setData({ start: date < this.data.start ? date : this.data.start, end: date < this.data.start ? this.data.start : date, selectingEnd: false });
    } else {
      this.setData({ start: date, end: date, selectingEnd: true });
    }
    this.setData({ problem: "", notice: "" });
    void this.refresh();
  },
  onDate(event: WechatMiniprogram.PickerChange) {
    if (this.data.busy || this.data.editingType) return;
    const field = event.currentTarget.dataset.field as "start" | "end";
    const date = event.detail.value as string;
    this.clearSickPreview();
    const start = field === "start" ? date : this.data.start;
    const end = field === "end" ? date : this.data.end;
    this.setData({ start, end, selectingEnd: false, year: Number(date.slice(0, 4)), month: Number(date.slice(5, 7)), problem: "", notice: "" });
    void this.refresh();
  },
  onMode(event: WechatMiniprogram.TouchEvent) {
    if (!this.data.editingType) this.setData({ mode: event.currentTarget.dataset.mode, problem: "", notice: "" });
  },
  clearSickPreview() {
    this.sickPreviewValue = null;
    this.setData({ sickDays: [], sickMissing: "", sickConfirmed: false, useSickMinimum: false });
  },
  onInput(event: WechatMiniprogram.Input) {
    const field = event.currentTarget.dataset.field as string;
    if (field === "paymentPercent" || field === "leaveHours") this.clearSickPreview();
    this.setData({ [field]: event.detail.value, problem: "" });
  },
  onSwitch(event: WechatMiniprogram.SwitchChange) {
    const field = event.currentTarget.dataset.field as string;
    if (field === "includeRestDays") this.clearSickPreview();
    this.setData({ [field]: event.detail.value, problem: "" });
  },
  onDuration(event: WechatMiniprogram.PickerChange) {
    this.clearSickPreview();
    this.setData({ durationIndex: Number(event.detail.value), problem: "" });
  },
  onOvertimeDuration(event: WechatMiniprogram.PickerChange) {
    const index = Number(event.detail.value);
    const duration = index === 0 ? "fullDay" : index === 1 ? "halfDay" : "hours";
    const minutes = this.profile ? calculateOvertimeMinutes(this.profile.schedule, duration, this.data.overtimeHours) : null;
    this.setData({ overtimeDurationIndex: index, overtimeHint: index === 2 ? ""
      : minutes === null ? "当前工作安排无法换算为有效的整小时加班时长。"
        : `按每日带薪时长向下取整：${formatHours(minutes)} 小时。`, problem: "" });
  },
  onOvertimeKind(event: WechatMiniprogram.PickerChange) {
    const overtimeKindIndex = Number(event.detail.value);
    this.setData({ overtimeKindIndex, isCompensated: false, problem: "" });
  },
  onLeaveKind(event: WechatMiniprogram.PickerChange) {
    const index = Number(event.detail.value);
    const kind = this.data.leaveValues[index];
    this.clearSickPreview();
    this.setData({ leaveIndex: index, leaveKind: kind, paymentPercent: defaultRate(this.profile, kind), problem: "" });
  },
  onCancelEdit() {
    this.clearSickPreview();
    this.setData({ editingType: "", editingId: "", editingSick: false, paymentPercent: defaultRate(this.profile, this.data.leaveKind), problem: "" });
  },

  sickRequest(duration: LeaveDuration, paymentRate: string): SickPreviewRequest {
    const expected = this.data.editingType === "leave"
      ? this.profile?.leaveEntries?.find((entry) => entry.id === this.data.editingId) : undefined;
    return { start: expected?.date ?? this.data.start, end: expected?.date ?? this.data.end, duration, paymentRate,
      includeRestDays: expected ? true : this.data.includeRestDays, expectedEntry: expected };
  },
  async onPreviewSick() {
    const profile = this.profile;
    if (!profile || this.data.busy) return;
    const duration = parseDuration(this.data.durationIndex, this.data.leaveHours);
    const rate = parsePercentRate(this.data.paymentPercent.trim());
    if (!duration || !rate) return this.setData({ problem: "请填写有效的请假时长和 0 到 100 之间的支付比例。" });
    const request = this.sickRequest(duration, rate);
    const key = JSON.stringify({ profile, request });
    this.sickPreviewValue = null;
    this.setData({ busy: true, problem: "", sickDays: [], sickMissing: "", sickConfirmed: false });
    try {
      const preview = await sickPreview(profile, request);
      const currentDuration = parseDuration(this.data.durationIndex, this.data.leaveHours);
      const currentRate = parsePercentRate(this.data.paymentPercent.trim());
      if (this.profile !== profile || !currentDuration || !currentRate
        || key !== JSON.stringify({ profile, request: this.sickRequest(currentDuration, currentRate) })) {
        return this.setData({ busy: false, problem: "档案或输入已变化，请重新预览。" });
      }
      this.sickPreviewValue = preview;
      this.sickPreviewKey = key;
      const sickDays = preview.days.map((day) => ({
        date: day.date, belowFloor: !!day.guidance?.belowFloor, floorAboveSalary: day.floorAboveSalary,
        hasGuidance: !!day.guidance,
        text: `按比例估算月薪 ¥ ${formatMoney(day.estimatedMonthlyPay)}；${day.guidance ? `参考下限 ¥ ${formatMoney(day.guidance.monthlyFloor)}` : "缺少适用的最低工资数据"}`,
      }));
      this.setData({ busy: false, sickDays, sickMissing: preview.missingHolidayYears.length
        ? `${preview.missingHolidayYears.join("、")} 年节假日未收录。` : "" });
    } catch (error) {
      this.setData({ busy: false, problem: `无法预览：${errorMessage(error)}` });
    }
  },

  async apply(action: SupportedAction, start?: string, end?: string) {
    const profile = this.profile;
    if (!profile || this.data.busy) return;
    this.setData({ busy: true, problem: "", notice: "" });
    try {
      const result = await calendarApply(profile, start ?? this.data.start, end ?? this.data.end, action);
      await saveChecked(result.profile, profile);
      this.profile = result.profile;
      this.sickPreviewValue = null;
      const paymentPercent = this.data.editingType === "leave"
        ? defaultRate(result.profile, this.data.leaveKind) : this.data.paymentPercent;
      this.setData({ busy: false, notice: `${result.notice} 工资估算已更新。`, editingType: "", editingId: "",
        editingSick: false, sickDays: [], sickConfirmed: false, useSickMinimum: false, paymentPercent });
      await this.refresh();
    } catch (error) {
      this.setData({ busy: false, problem: `没有保存：${errorMessage(error)}` });
    }
  },
  async onSaveLeave() {
    const data = this.data;
    const paymentRate = parsePercentRate(data.paymentPercent.trim());
    if (!paymentRate) return this.setData({ problem: "请输入 0 到 100 之间的支付比例。" });
    const duration = parseDuration(data.durationIndex, data.leaveHours);
    if (!duration) {
      return this.setData({ problem: "请假时长请输入 1 至 24 的整小时数。" });
    }
    const isSick = data.editingType === "leave" ? data.editingSick : data.leaveKind === "sick";
    let expectedSickPreview: SickPreview | undefined;
    if (isSick) {
      const request = this.sickRequest(duration, paymentRate);
      if (!this.sickPreviewValue || this.sickPreviewKey !== JSON.stringify({ profile: this.profile, request })) {
        return this.setData({ problem: "请先预览当前病假，输入或日期变化后须重新预览。" });
      }
      if (!data.sickConfirmed) return this.setData({ problem: "请确认病假支付比例适用于本人。" });
      if (data.useSickMinimum) {
        if (this.sickPreviewValue.days.some((day) => !day.guidance || day.floorAboveSalary)) {
          return this.setData({ problem: "缺少最低工资数据或参考下限高于月薪，不能应用参考下限。" });
        }
        expectedSickPreview = this.sickPreviewValue;
      }
    }
    if (data.editingType === "leave") {
      const expected = this.profile?.leaveEntries?.find((entry) => entry.id === data.editingId);
      if (!expected) return this.setData({ problem: "请假记录已变化，请重新打开。" });
      const updated: LeaveEntry = { ...expected, duration, paymentRate };
      return this.apply({ type: "editLeave", expected, updated, expectedSickPreview }, expected.date, expected.date);
    }
    return this.apply({ type: "leave", kind: data.leaveKind, duration, paymentRate, includeRestDays: data.includeRestDays,
      acceptMissingHolidays: data.acceptMissingHolidays, expectedSickPreview });
  },
  async onSaveOvertime() {
    const data = this.data;
    const profile = this.profile;
    if (!profile) return;
    const expected = data.editingType === "overtime" ? profile.overtimeEntries?.find((entry) => entry.id === data.editingId) : undefined;
    const duration = data.overtimeDurationIndex === 0 ? "fullDay" : data.overtimeDurationIndex === 1 ? "halfDay" : "hours";
    const minutes = expected?.clockDerived && duration === "hours" && data.overtimeHours.trim() === formatHours(expected.minutes)
      ? expected.minutes : calculateOvertimeMinutes(profile.schedule, duration, data.overtimeHours);
    if (minutes === null) return this.setData({ problem: "加班时长请输入 1 至 24 的整小时数，或检查工作安排。" });
    if (data.editingType === "overtime") {
      if (!expected) return this.setData({ problem: "加班记录已变化，请重新打开。" });
      return this.apply({ type: "editOvertime", expected, updated: { ...expected, minutes, paidNextMonth: data.paidNextMonth } }, expected.date, expected.date);
    }
    const kinds: (OvertimeEntry["kind"] | undefined)[] = [undefined, "weekday", "restDay", "statutoryHoliday"];
    return this.apply({ type: "overtime", minutes, kind: kinds[data.overtimeKindIndex], paidNextMonth: data.paidNextMonth,
      isCompensated: data.isCompensated, acceptMissingHolidays: data.acceptMissingHolidays });
  },
  onCalendarAction(event: WechatMiniprogram.TouchEvent) {
    const key = event.currentTarget.dataset.action;
    const actions: Record<string, SupportedAction> = {
      work: { type: "workday", works: true }, rest: { type: "workday", works: false }, reset: { type: "workday", works: null },
      trip: { type: "trip", enabled: true }, untrip: { type: "trip", enabled: false },
    };
    if (!this.data.editingType && actions[key]) void this.apply(actions[key]);
  },
  onEdit(event: WechatMiniprogram.TouchEvent) {
    const { type, id } = event.currentTarget.dataset;
    if (this.data.busy) return;
    if (type === "leave") {
      const entry = this.profile?.leaveEntries?.find((item) => item.id === id);
      if (!entry) return;
      if (entry.minimumSickMonthlyPay) {
        return this.setData({ problem: "此病假已应用参考下限，请在桌面版编辑或在此删除后重新添加。" },
          () => wx.pageScrollTo({ selector: "#record-form", duration: 300 }));
      }
      this.sickPreviewValue = null;
      this.setData({ mode: "leave", editingType: "leave", editingId: id, editingSick: entry.kind === "sick",
        sickDays: [], sickConfirmed: false, useSickMinimum: false, start: entry.date, end: entry.date,
        durationIndex: "fullDay" in entry.duration ? 0 : "halfDay" in entry.duration ? 1 : 2,
        leaveHours: "minutes" in entry.duration ? formatHours(entry.duration.minutes._0) : "1",
        paymentPercent: rateToPercent(entry.paymentRate), problem: "", notice: "" }, () => wx.pageScrollTo({ selector: "#record-form", duration: 300 }));
    } else {
      const entry = this.profile?.overtimeEntries?.find((item) => item.id === id);
      if (!entry) return;
      this.setData({ mode: "overtime", editingType: "overtime", editingId: id, start: entry.date, end: entry.date,
        overtimeHours: formatHours(entry.minutes), overtimeDurationIndex: 2, overtimeHint: "",
        paidNextMonth: entry.paidNextMonth, problem: "", notice: "" },
        () => wx.pageScrollTo({ selector: "#record-form", duration: 300 }));
    }
    void this.refresh();
  },
  onRemove(event: WechatMiniprogram.TouchEvent) {
    const { type, id } = event.currentTarget.dataset;
    if (this.data.busy) return;
    const expected = type === "leave"
      ? this.profile?.leaveEntries?.find((entry) => entry.id === id)
      : this.profile?.overtimeEntries?.find((entry) => entry.id === id);
    if (!expected) return;
    const original = this.profile;
    wx.showModal({
      title: "删除记录", content: "确定删除这条记录？删除后会重新计算工资。", confirmText: "删除", confirmColor: "#b42328",
      success: (result) => {
        if (!result.confirm) return;
        if (this.profile !== original) return this.setData({ problem: "档案已变化，请重新选择记录。" });
        if (type === "leave") void this.apply({ type: "removeLeave", expected: expected as LeaveEntry }, expected.date, expected.date);
        else void this.apply({ type: "removeOvertime", expected: expected as OvertimeEntry }, expected.date, expected.date);
      },
    });
  },
});

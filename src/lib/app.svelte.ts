import { adjustmentsChanges, allowancesChanges, applyBonusRecommendation, bonusChanges, calendarAction, clockAction, clockRecord, confirmAnnualReview, deductionsChanges, employmentStart, equityChanges, esppChanges, getView, insuranceChanges, onTick, onView, refreshQuotes, restoreBackup, salaryChanges, saveClockOvertime, saveProfile, setCaptureProtection, setPaydayReminder, setShortcut, updateSettings } from "./api";
import type { Allowance, AppView, BonusEntry, CalendarAction, ClockEntry, ClockOvertimePreview, ClockRecordAction, EquityGrant, EsppPlan, InsuranceSnapshot, OvertimeEntry, PayrollAdjustment, SalaryChange, Settings, ShortcutAction, ShortcutBinding, SpecialDeductionEntry, TickView, UserProfile } from "./types";
import { shouldApplyView } from "./view-order";

/** 主窗口和面板共用的状态：后端推来的完整视图，以及每秒刷新的数字。 */
class AppState {
  view = $state<AppView | null>(null);
  tick = $state<TickView | null>(null);
  /** 取不到状态或保存失败时的说明，直接显示给用户 */
  error = $state<string | null>(null);
  clockNotice = $state<string | null>(null);

  private apply(view: AppView) {
    if (!shouldApplyView(this.view?.revision ?? null, view.revision)) return;
    this.view = view;
    this.tick = view.tick;
    this.error = null;
  }

  /** 订阅后端事件并取一次当前状态；返回取消订阅的函数。 */
  async start(): Promise<() => void> {
    const stops = await Promise.all([
      onView((view) => this.apply(view)),
      onTick((tick) => (this.tick = tick)),
    ]);
    try {
      this.apply(await getView());
    } catch (error) {
      this.error = `读取状态失败：${error}`;
    }
    return () => stops.forEach((stop) => stop());
  }

  private async applyAction(action: () => Promise<AppView>): Promise<boolean> {
    try {
      this.apply(await action());
      return true;
    } catch (error) {
      this.error = String(error);
      return false;
    }
  }

  saveProfile(profile: UserProfile): Promise<boolean> {
    return this.applyAction(() => saveProfile(profile));
  }

  async clock(action: "in" | "out" | "outConfirmed" | "undo", expected?: ClockEntry): Promise<boolean> {
    this.clockNotice = null;
    try {
      const result = await clockAction(action, expected);
      this.apply(result.view);
      this.clockNotice = result.notice;
      return true;
    } catch (error) {
      this.error = String(error);
      return false;
    }
  }

  async calendar(start: string, end: string, action: CalendarAction): Promise<string | null> {
    try {
      const result = await calendarAction(start, end, action);
      this.apply(result.view);
      return result.notice;
    } catch (error) {
      this.error = String(error);
      return null;
    }
  }

  clockRecord(action: ClockRecordAction): Promise<boolean> {
    return this.applyAction(() => clockRecord(action));
  }

  async clockOvertime(expected: ClockOvertimePreview, minutes: number, kind: OvertimeEntry["kind"], paidNextMonth: boolean, isCompensated: boolean, baseOverride: string | null, multiplier: string | null, acceptMissingHolidays: boolean): Promise<string | null> {
    try {
      const result = await saveClockOvertime(expected, minutes, kind, paidNextMonth, isCompensated, baseOverride, multiplier, acceptMissingHolidays);
      this.apply(result.view);
      return result.notice;
    } catch (error) {
      this.error = String(error);
      return null;
    }
  }

  salaryChanges(expected: SalaryChange[] | null, changes: SalaryChange[]): Promise<boolean> {
    return this.applyAction(() => salaryChanges(expected, changes));
  }

  employmentStart(expectedYear: number | null, expectedMonth: number, year: number, month: number): Promise<boolean> {
    return this.applyAction(() => employmentStart(expectedYear, expectedMonth, year, month));
  }

  deductionsChanges(expected: SpecialDeductionEntry[], entries: SpecialDeductionEntry[]): Promise<boolean> {
    return this.applyAction(() => deductionsChanges(expected, entries));
  }

  insuranceChanges(expected: InsuranceSnapshot, updated: InsuranceSnapshot): Promise<boolean> {
    return this.applyAction(() => insuranceChanges(expected, updated));
  }

  adjustmentsChanges(expected: PayrollAdjustment[] | null, entries: PayrollAdjustment[]): Promise<boolean> {
    return this.applyAction(() => adjustmentsChanges(expected, entries));
  }

  allowancesChanges(expected: Allowance[] | null, entries: Allowance[]): Promise<boolean> {
    return this.applyAction(() => allowancesChanges(expected, entries));
  }

  equityChanges(expected: EquityGrant[] | null, grants: EquityGrant[], confirmedSeparate: boolean): Promise<boolean> {
    return this.applyAction(() => equityChanges(expected, grants, confirmedSeparate));
  }

  esppChanges(expected: EsppPlan[] | null, plans: EsppPlan[], confirmedSeparate: boolean): Promise<boolean> {
    return this.applyAction(() => esppChanges(expected, plans, confirmedSeparate));
  }

  async refreshQuotes(): Promise<void> {
    try {
      await refreshQuotes();
    } catch (error) {
      this.error = String(error);
    }
  }

  async restoreBackup(token: string): Promise<boolean> {
    try {
      this.apply(await restoreBackup(token));
      return true;
    } catch (error) {
      let message = String(error);
      try { this.apply(await getView()); }
      catch (readError) { message += `；读取当前状态失败：${readError}`; }
      this.error = message;
      return false;
    }
  }

  async setPaydayReminder(enabled: boolean): Promise<boolean> {
    try {
      await setPaydayReminder(enabled);
      this.apply(await getView());
      return true;
    } catch (error) {
      let message = String(error);
      try { this.apply(await getView()); }
      catch (readError) { message += `；读取当前状态失败：${readError}`; }
      this.error = message;
      return false;
    }
  }

  async setCaptureProtection(enabled: boolean): Promise<boolean> {
    try {
      this.apply(await setCaptureProtection(enabled));
      return true;
    } catch (error) {
      let message = String(error);
      try { this.apply(await getView()); }
      catch (readError) { message += `；读取当前状态失败：${readError}`; }
      this.error = message;
      return false;
    }
  }

  confirmAnnualReview(year: number, expected: UserProfile): Promise<boolean> {
    return this.applyAction(() => confirmAnnualReview(year, expected));
  }

  bonusChanges(expected: BonusEntry[] | null, changes: BonusEntry[]): Promise<boolean> {
    return this.applyAction(() => bonusChanges(expected, changes));
  }

  applyBonusRecommendation(year: number, expected: UserProfile, eligibleIds: string[], confirmed: boolean, best: string | null): Promise<boolean> {
    return this.applyAction(() => applyBonusRecommendation(year, expected, eligibleIds, confirmed, best));
  }

  async updateSettings(patch: Partial<Settings>): Promise<boolean> {
    if (!this.view) return false;
    try {
      const expectedBlurGeneration = patch.blurred === false ? this.view.privacyGeneration : undefined;
      this.apply(await updateSettings({ ...patch, expectedBlurGeneration }));
      return true;
    } catch (error) {
      let message = String(error);
      try { this.apply(await getView()); }
      catch (readError) { message += `；读取当前状态失败：${readError}`; }
      this.error = message;
      return false;
    }
  }

  updateShortcut(action: ShortcutAction, expected: ShortcutBinding, updated: ShortcutBinding): Promise<boolean> {
    return this.applyAction(() => setShortcut(action, expected, updated));
  }
}

export const app = new AppState();

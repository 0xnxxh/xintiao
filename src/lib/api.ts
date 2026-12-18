import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Allowance, AppView, BonusComparison, BonusEntry, BonusRecommendation, CalendarAction, CalendarDay, ClockEntry, ClockOvertimePreview, ClockRecordAction, EquityGrant, EsppPlan, InsurancePolicyView, InsuranceSnapshot, OvertimeEntry, PayrollAdjustment, PayslipDetail, PayslipReconciliation, SalaryChange, Settings, ShortcutAction, ShortcutBinding, ShortcutStatus, SickPreview, SickPreviewRequest, SpecialDeductionEntry, TickView, UserProfile, WhatIfComparison } from "./types";

export const getView = () => invoke<AppView>("get_view");
export const saveProfile = (profile: UserProfile) => invoke<AppView>("save_profile", { profile });
export const clockAction = (action: "in" | "out" | "outConfirmed" | "undo", expected?: ClockEntry) =>
  invoke<{ view: AppView; notice: string | null }>("clock_action", { action, expected });
export const clockRecord = (action: ClockRecordAction) => invoke<AppView>("clock_record", { action });
export const clockOvertimePreview = (date: string) => invoke<ClockOvertimePreview>("clock_overtime_preview", { date });
export const saveClockOvertime = (expected: ClockOvertimePreview, minutes: number, kind: OvertimeEntry["kind"], paidNextMonth: boolean, isCompensated: boolean, baseOverride: string | null, multiplier: string | null, acceptMissingHolidays: boolean) =>
  invoke<{ view: AppView; notice: string | null }>("save_clock_overtime", { expected, minutes, kind, paidNextMonth, isCompensated, baseOverride, multiplier, acceptMissingHolidays });
export const salaryChanges = (expected: SalaryChange[] | null, changes: SalaryChange[]) =>
  invoke<AppView>("salary_changes", { expected, changes });
export const employmentStart = (expectedYear: number | null, expectedMonth: number, year: number, month: number) =>
  invoke<AppView>("employment_start", { expectedYear, expectedMonth, year, month });
export const deductionsChanges = (expected: SpecialDeductionEntry[], entries: SpecialDeductionEntry[]) =>
  invoke<AppView>("deductions_changes", { expected, entries });
export const insurancePolicy = () => invoke<InsurancePolicyView>("insurance_policy");
export const insuranceChanges = (expected: InsuranceSnapshot, updated: InsuranceSnapshot) =>
  invoke<AppView>("insurance_changes", { expected, updated });
export const adjustmentsChanges = (expected: PayrollAdjustment[] | null, entries: PayrollAdjustment[]) =>
  invoke<AppView>("adjustments_changes", { expected, entries });
export const allowancesChanges = (expected: Allowance[] | null, entries: Allowance[]) =>
  invoke<AppView>("allowances_changes", { expected, entries });
export const equityChanges = (expected: EquityGrant[] | null, grants: EquityGrant[], confirmedSeparate: boolean) =>
  invoke<AppView>("equity_changes", { expected, grants, confirmedSeparate });
export const esppChanges = (expected: EsppPlan[] | null, plans: EsppPlan[], confirmedSeparate: boolean) =>
  invoke<AppView>("espp_changes", { expected, plans, confirmedSeparate });
export const refreshQuotes = () => invoke<void>("refresh_quotes");
export const exportBackup = (password: string) => invoke<string | null>("export_backup", { password });
export const previewBackup = (password: string) => invoke<{ token: string; city: string } | null>("preview_backup", { password });
export const cancelBackupRestore = (token: string) => invoke<void>("cancel_backup_restore", { token });
export const restoreBackup = (token: string) => invoke<AppView>("restore_backup", { token, confirmed: true });
export const setPaydayReminder = (enabled: boolean) => invoke<void>("set_payday_reminder", { enabled });
export const refreshPaydayReminder = () => invoke<void>("refresh_payday_reminder");
export const confirmAnnualReview = (year: number, expected: UserProfile) =>
  invoke<AppView>("confirm_annual_review", { year, expected });
export const whatIf = (year: number, expected: UserProfile, cityId: string, salary: string | null, salaryFromMonth: number, housingRate: string | null) =>
  invoke<WhatIfComparison>("what_if", { year, expected, cityId, salary, salaryFromMonth, housingRate });
export const compareBonus = (year: number, expected: UserProfile, amount: string, month: number, eligible: boolean) =>
  invoke<BonusComparison>("compare_bonus", { year, expected, amount, month, eligible });
export const payslipDetail = (year: number, month: number, expected: UserProfile) =>
  invoke<PayslipDetail>("payslip_detail", { year, month, expected });
export const reconcilePayslip = (year: number, month: number, expected: UserProfile, actual: string) =>
  invoke<PayslipReconciliation>("reconcile_payslip", { year, month, expected, actual });
export const recommendBonuses = (year: number, expected: UserProfile, eligibleIds: string[], confirmed: boolean) =>
  invoke<BonusRecommendation>("recommend_bonuses", { year, expected, eligibleIds, confirmed });
export const applyBonusRecommendation = (year: number, expected: UserProfile, eligibleIds: string[], confirmed: boolean, expectedBest: string | null) =>
  invoke<AppView>("apply_bonus_recommendation", { year, expected, eligibleIds, confirmed, expectedBest });
export const bonusChanges = (expected: BonusEntry[] | null, changes: BonusEntry[]) =>
  invoke<AppView>("bonus_changes", { expected, changes });
export const calendarDays = (year: number, month: number) =>
  invoke<{ days: CalendarDay[]; holidaysMissing: boolean }>("calendar_days", { year, month });
export const sickPreview = (request: SickPreviewRequest) => invoke<SickPreview>("sick_preview", { request });
export const calendarAction = (start: string, end: string, action: CalendarAction) =>
  invoke<{ view: AppView; notice: string | null }>("calendar_action", { start, end, action });
export const updateSettings = (settings: Partial<Settings> & { expectedBlurGeneration?: number }) => invoke<AppView>("update_settings", { settings });
export const setCaptureProtection = (enabled: boolean) => invoke<AppView>("set_capture_protection", { enabled });
export type LoginItemStatus = "notRegistered" | "enabled" | "requiresApproval" | "notFound";
export const loginItemStatus = () => invoke<LoginItemStatus>("login_item_status");
export const setLoginItem = (enabled: boolean) => invoke<LoginItemStatus>("set_login_item", { enabled });
export const shortcutStatus = () => invoke<ShortcutStatus>("shortcut_status");
export const setShortcut = (action: ShortcutAction, expected: ShortcutBinding, updated: ShortcutBinding) =>
  invoke<AppView>("set_shortcut", { action, expected, updated });
export const showMain = () => invoke<void>("show_main");
export const showMainSettings = () => invoke<void>("show_main_settings");
export const hidePanel = () => invoke<void>("hide_panel");
export const panelPinned = () => invoke<boolean>("panel_pinned");
export const resizePanel = (height: number) => invoke<void>("resize_panel", { height });
export const togglePanelPin = () => invoke<boolean>("toggle_panel_pin");
export const quit = () => invoke<void>("quit");

export const onView = (handler: (view: AppView) => void): Promise<UnlistenFn> =>
  listen<AppView>("view", (event) => handler(event.payload));
export const onTick = (handler: (tick: TickView) => void): Promise<UnlistenFn> =>
  listen<TickView>("tick", (event) => handler(event.payload));
export const onOpenSettings = (handler: () => void): Promise<UnlistenFn> =>
  listen("open-settings", handler);
export const onPanelPin = (handler: (pinned: boolean) => void): Promise<UnlistenFn> =>
  listen<boolean>("panel-pin", (event) => handler(event.payload));
export const onPanelOpen = (handler: () => void): Promise<UnlistenFn> => listen("panel-open", handler);
export const onShortcutStatus = (handler: () => void): Promise<UnlistenFn> =>
  listen("shortcut-status", handler);

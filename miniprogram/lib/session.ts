// 页面与计算引擎之间的调用。时间和时区由手机提供，档案由调用方传入。
import { engine } from "../engine/index";
import { loadProfile, loadSettings, saveProfile, type LocalSettings } from "./store";
import type {
  AmountBasis, AnnualNetTrend, BonusComparison, BonusEntry, CalendarAction, CalendarDay, CityChoice, Dashboard, MonthResult, PayrollFlow, SickPreview, SickPreviewRequest, TickView, UserProfile,
} from "../shared/types";

export interface EngineTick {
  atMs: number;
  today: string;
  dashboard: Dashboard;
  dashboards: Record<AmountBasis, Dashboard>;
  dayProgress: number;
  onLeave: boolean;
  earning: boolean;
}

export interface EngineView {
  cityName: string;
  year: number;
  holidaysMissing: boolean;
  paydayHolidaysMissing: boolean;
  months: (MonthResult | null)[];
  annualBill: {
    bill: {
      employmentMonths: number; gross: string; tax: string; netCash: string;
      housingFundDeposit: string; pensionEmployee: string; taxRatePercent: string | null;
    };
    flow: PayrollFlow;
    canShowComposition: boolean;
  };
  annualTrend: (AnnualNetTrend | null)[] | null;
  annualTrendError: string | null;
  tick: EngineTick;
}

export interface EnginePayslip { text: string; flow: PayrollFlow; canShowComposition: boolean }

function clock(profile: UserProfile, basis: AmountBasis) {
  return { profile, nowMs: Date.now(), offsetSeconds: -new Date().getTimezoneOffset() * 60, basis };
}

export async function cities(): Promise<CityChoice[]> {
  return (await engine())("cities") as CityChoice[];
}

export async function newProfile(cityId: string, monthlySalary: string): Promise<UserProfile> {
  return (await engine())("newProfile", { cityId, monthlySalary, year: new Date().getFullYear() }) as UserProfile;
}

/** 全年推演和当前看板。档案算不出结果时抛出原因，调用方据此决定是否保存。 */
export async function view(profile: UserProfile, basis: AmountBasis): Promise<EngineView> {
  return (await engine())("view", clock(profile, basis)) as EngineView;
}

export async function tick(profile: UserProfile, basis: AmountBasis): Promise<EngineTick> {
  return (await engine())("tick", clock(profile, basis)) as EngineTick;
}

export async function payslip(profile: UserProfile, month: number): Promise<EnginePayslip> {
  return (await engine())("payslip", { ...clock(profile, "netCash"), month }) as EnginePayslip;
}

export async function compareBonus(
  profile: UserProfile, amount: string, month: number, eligible: boolean,
): Promise<BonusComparison> {
  return (await engine())("compareBonus", { ...clock(profile, "netCash"), amount, month, eligible }) as BonusComparison;
}

export async function saveBonus(
  profile: UserProfile, entry: Omit<BonusEntry, "id" | "year"> & { id?: string }, eligible: boolean,
): Promise<UserProfile> {
  const updated = (await engine())("saveBonus", { ...clock(profile, "netCash"), ...entry, eligible }) as UserProfile;
  return mergeBonusEntries(profile, updated);
}

export async function removeBonus(profile: UserProfile, id: string): Promise<UserProfile> {
  const updated = (await engine())("removeBonus", { ...clock(profile, "netCash"), id }) as UserProfile;
  return mergeBonusEntries(profile, updated);
}

export async function calendarDays(profile: UserProfile, year: number, month: number): Promise<CalendarDay[]> {
  return (await engine())("calendarDays", { profile, year, month }) as CalendarDay[];
}

export async function sickPreview(profile: UserProfile, request: SickPreviewRequest): Promise<SickPreview> {
  return (await engine())("sickPreview", { profile, request }) as SickPreview;
}

export async function calendarApply(
  profile: UserProfile, start: string, end: string,
  action: Extract<CalendarAction, { type: "workday" | "trip" | "leave" | "editLeave" | "removeLeave" | "overtime" | "editOvertime" | "removeOvertime" }>,
): Promise<{ profile: UserProfile; notice: string }> {
  const result = (await engine())("calendarApply", { profile, start, end, action }) as { profile: UserProfile; notice: string };
  const updated = result.profile;
  const merged: UserProfile = { ...profile };
  if (action.type === "workday") merged.dayOverrides = updated.dayOverrides;
  if (action.type === "trip") merged.businessTripDates = updated.businessTripDates;
  if (action.type === "leave" || action.type === "editLeave" || action.type === "removeLeave") {
    merged.leaveEntries = updated.leaveEntries?.map((entry) => ({
      ...profile.leaveEntries?.find((original) => original.id === entry.id), ...entry,
    }));
  }
  if (action.type === "overtime" || action.type === "editOvertime" || action.type === "removeOvertime") {
    merged.overtimeEntries = updated.overtimeEntries?.map((entry) => ({
      ...profile.overtimeEntries?.find((original) => original.id === entry.id), ...entry,
    }));
  }
  return { profile: merged, notice: result.notice };
}

function mergeBonusEntries(profile: UserProfile, updated: UserProfile): UserProfile {
  const entries = updated.bonusEntries?.map((entry) => ({
    ...profile.bonusEntries?.find((original) => original.id === entry.id),
    ...entry,
  }));
  return { ...profile, bonusEntries: entries };
}

export function saveIfUnchanged(original: UserProfile, updated: UserProfile): void {
  if (JSON.stringify(loadProfile()) !== JSON.stringify(original)) {
    throw new Error("档案已变化，请重新打开页面后再试。");
  }
  saveProfile(updated);
}

/** `amountAt` 等桌面端共用函数读的是桌面端的 TickView；小程序没有打卡，补上对应的空值。 */
export function asTickView(tick: EngineTick): TickView {
  return { ...tick, canUndoClock: false, missedClockOut: null };
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** 以分为单位相加，避免浮点误差。 */
export function addMoney(...values: string[]): string {
  const total = values.reduce((sum, value) => sum + BigInt(value.replace(".", "")), 0n);
  const absolute = total < 0n ? -total : total;
  return `${total < 0n ? "-" : ""}${absolute / 100n}.${(absolute % 100n).toString().padStart(2, "0")}`;
}

/** 读取档案和显示设置；还没有档案时转到首次使用页并返回 null。 */
export function requireProfile(): { profile: UserProfile; settings: LocalSettings } | null {
  const profile = loadProfile();
  if (!profile) {
    wx.reLaunch({ url: "/pages/onboarding/onboarding" });
    return null;
  }
  return { profile, settings: loadSettings() };
}

/** 先确认改动后的档案算得出结果，再保存；算不出时抛出原因，原档案不变。 */
export async function saveChecked(profile: UserProfile, original?: UserProfile, expectedYear?: number): Promise<EngineView> {
  const result = await view(profile, loadSettings().basis);
  if (expectedYear !== undefined && (result.year !== expectedYear || new Date().getFullYear() !== expectedYear)) {
    throw new Error("年份已变化，请重新打开设置。");
  }
  if (original) saveIfUnchanged(original, profile);
  else saveProfile(profile);
  return result;
}

/** 城市的显示名，如「上海」「江苏 · 昆山」。 */
export async function cityLabel(id: string): Promise<string> {
  const [, province, name] = /^province:([^:]+):(.+)$/.exec(id) ?? [];
  if (name) return `${province} · ${name}`;
  const city = (await cities()).find((item) => item.id === id);
  if (!city) return id;
  return city.province && city.province !== city.name ? `${city.province} · ${city.name}` : city.name;
}

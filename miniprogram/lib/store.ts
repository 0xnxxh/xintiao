// 档案和显示设置只保存在本机的小程序存储里，不上传。
import type { AmountBasis, AmountFont, TotalsDisplay, UserProfile } from "../shared/types";

const PROFILE_KEY = "profile";
const SETTINGS_KEY = "settings";
export const AMOUNT_BASES: AmountBasis[] = ["gross", "netCash", "netWithHousingFund"];
export type AmountMotion = "continuous" | "heartbeat" | "splitFlap";

export interface LocalSettings {
  /** 首页金额口径 */
  basis: AmountBasis;
  /** 隐藏金额 */
  blurred: boolean;
  amountMotion: AmountMotion;
  amountFont: AmountFont;
  showBasisTabs: boolean;
  basisTabs: AmountBasis[];
  totalsDisplay: TotalsDisplay;
}

const defaults: LocalSettings = {
  basis: "netCash", blurred: false, amountMotion: "continuous", showBasisTabs: true, basisTabs: AMOUNT_BASES,
  totalsDisplay: "expanded", amountFont: "tall",
};

/** 还没有档案时返回 null；存储内容不是档案时报错，不把它当作空白档案。 */
export function loadProfile(): UserProfile | null {
  const value: unknown = wx.getStorageSync(PROFILE_KEY);
  if (value === "") return null;
  if (typeof value !== "object" || value === null || typeof (value as UserProfile).cityID !== "string") {
    throw new Error("本机保存的薪资档案无法识别。");
  }
  return value as UserProfile;
}

export function saveProfile(profile: UserProfile): void {
  wx.setStorageSync(PROFILE_KEY, profile);
}

export function loadSettings(): LocalSettings {
  const value: unknown = wx.getStorageSync(SETTINGS_KEY);
  if (value === "") return { ...defaults, basisTabs: [...AMOUNT_BASES] };
  if (typeof value !== "object" || value === null) throw new Error("本机保存的显示设置无法识别。");
  const settings = { ...defaults, ...(value as Partial<LocalSettings>) };
  if (!AMOUNT_BASES.includes(settings.basis) || typeof settings.blurred !== "boolean"
    || !["continuous", "heartbeat", "splitFlap"].includes(settings.amountMotion)
    || !["system", "tall", "serif", "monospace"].includes(settings.amountFont)
    || typeof settings.showBasisTabs !== "boolean" || !Array.isArray(settings.basisTabs)
    || !["hidden", "collapsed", "expanded"].includes(settings.totalsDisplay)
    || !settings.basisTabs.length || settings.basisTabs.some((basis) => !AMOUNT_BASES.includes(basis))
    || new Set(settings.basisTabs).size !== settings.basisTabs.length || !settings.basisTabs.includes(settings.basis)) {
    throw new Error("本机保存的显示设置不正确，请检查后再试。");
  }
  return { ...settings, basisTabs: [...settings.basisTabs] };
}

export function saveSettings(settings: LocalSettings): void {
  wx.setStorageSync(SETTINGS_KEY, settings);
}

/** 清除本机的档案和显示设置。 */
export function clearAll(): void {
  wx.removeStorageSync(PROFILE_KEY);
  wx.removeStorageSync(SETTINGS_KEY);
}

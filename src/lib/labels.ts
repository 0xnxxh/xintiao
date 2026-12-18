import { formatDuration, formatMoney, HIDDEN } from "./format";
import type { AmountBasis, Dashboard, MenuBarStyle, TotalsDisplay, WorkState } from "./types";

export const basisLabels: Record<AmountBasis, string> = {
  gross: "税前",
  netCash: "到手",
  netWithHousingFund: "含公积金",
};

export const menuBarStyleLabels: Record<MenuBarStyle, string> = {
  amount: "金额",
  iconAmount: "图标 + 金额",
  icon: "仅图标",
  progress: "进度",
};

export const totalsDisplayLabels: Record<TotalsDisplay, string> = {
  hidden: "不显示",
  collapsed: "默认折叠",
  expanded: "默认展开",
};

export const specialDeductionLabels: Record<string, string> = {
  childEducation: "子女教育",
  infantCare: "3 岁以下婴幼儿照护",
  elderlySupportOnlyChild: "赡养老人（独生子女）",
  elderlySupportShared: "赡养老人（分摊）",
  continuingEducationDegree: "继续教育（学历）",
  continuingEducationCertificate: "继续教育（职业资格）",
  housingLoanInterest: "住房贷款利息",
  housingRent: "住房租金",
};

export function stateTitle(state: WorkState): string {
  switch (state.kind) {
    case "working":
      return "工作中";
    case "lunchBreak":
      return "午休中";
    case "beforeWork":
      return "未上班";
    case "offWork":
      return "已下班";
    case "waitingForClockIn":
      return "等待上班打卡";
    case "clockedIn":
      return "打卡工作中";
    case "waitingForClockOut":
      return "等待下班打卡";
    case "clockedOut":
      return "已打卡下班";
    case "clockAmountUnavailable":
      return "金额不可用";
    case "restDay":
      if (state.dayType === "statutoryHoliday") return "法定节假日";
      return state.dayType === "adjustedRest" ? "调休休息" : "休息日";
  }
}

export function stateSubtitle(d: Dashboard, blurred: boolean): string {
  const perSecond = blurred ? HIDDEN : formatMoney(d.snapshot.perSecond, 4);
  const state = d.snapshot.state;
  switch (state.kind) {
    case "working":
      return `每秒 ¥${perSecond} · 距下班 ${formatDuration(state.secondsToEnd)}`;
    case "lunchBreak":
      return `午休中 · ${formatDuration(state.secondsToResume)}后继续`;
    case "beforeWork":
      return `距上班 ${formatDuration(state.secondsToStart)}`;
    case "offWork":
      return "今日估算已完成";
    case "restDay": {
      if (!state.nextWorkday) return "休息日";
      const [, month, day] = state.nextWorkday.split("-").map(Number);
      return `下一个工作日 ${month} 月 ${day} 日`;
    }
    case "waitingForClockIn":
      return "等待上班打卡";
    case "clockedIn":
      return `每秒 ¥${perSecond} · 距计划下班 ${formatDuration(state.secondsToEnd)}`;
    case "waitingForClockOut":
      return "已暂停累计，等待下班打卡";
    case "clockedOut":
      return "已补足当日标准收入估算";
    case "clockAmountUnavailable":
      return "金额不可用：请检查打卡日期、班次和系统时间";
  }
}

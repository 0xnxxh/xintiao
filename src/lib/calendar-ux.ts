import type { CalendarDay, DayType, OvertimeEntry, WorkSchedule } from "./types";

type Duration = "fullDay" | "halfDay" | "hours";

export function formatHours(minutes: number): string {
  return (minutes / 60).toFixed(4).replace(/\.?0+$/, "");
}

export function parseHours(value: string, maximum: number, allowZero = false): number | null {
  if (!/^\d+(\.\d+)?$/.test(value.trim())) return null;
  const hours = Number(value);
  const minutes = Number.isSafeInteger(hours) ? hours * 60 : NaN;
  return Number.isSafeInteger(minutes) && minutes >= (allowZero ? 0 : 1) && minutes <= maximum ? minutes : null;
}

export function businessTripAction(dates: string[], start: string, end: string): { label: string; enabled: boolean } | null {
  const parseDate = (date: string) => {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(date) || date.startsWith("0000")) return NaN;
    const time = Date.parse(`${date}T00:00:00Z`);
    return Number.isFinite(time) && new Date(time).toISOString().slice(0, 10) === date ? time : NaN;
  };
  const first = parseDate(start);
  const last = parseDate(end);
  if (!Number.isFinite(first) || !Number.isFinite(last) || last < first) return null;
  const selected = new Set(dates.filter((date) => date >= start && date <= end)).size;
  if (selected === 0) return { label: "标记出差", enabled: true };
  if (selected === (last - first) / 86_400_000 + 1) return { label: "取消出差", enabled: false };
  return { label: "全部标记出差", enabled: true };
}

export function calendarSelection(days: Pick<CalendarDay, "date" | "dayType">[], start: string, end: string): "work" | "rest" | "mixed" {
  const first = Date.parse(`${start}T00:00:00Z`);
  const last = Date.parse(`${end}T00:00:00Z`);
  const selected = days.filter((day) => day.date >= start && day.date <= end);
  if (!Number.isFinite(first) || !Number.isFinite(last) || last < first || selected.length !== (last - first) / 86_400_000 + 1) return "mixed";
  const working = selected.filter((day) => day.dayType === "workday" || day.dayType === "makeupWorkday").length;
  return working === selected.length ? "rest" : working === 0 ? "work" : "mixed";
}

export function overtimeDefaults(dayType: DayType | undefined, range: boolean): { kind: "auto" | OvertimeEntry["kind"]; duration: Duration } {
  if (range || !dayType) return { kind: "auto", duration: "fullDay" };
  if (dayType === "statutoryHoliday") return { kind: "statutoryHoliday", duration: "fullDay" };
  if (dayType === "restDay" || dayType === "adjustedRest") return { kind: "restDay", duration: "fullDay" };
  return { kind: "weekday", duration: "hours" };
}

export function overtimeMinutes(schedule: WorkSchedule, duration: Duration, hours: string): number | null {
  if (duration === "hours") {
    return parseHours(hours, 1440);
  }
  const end = schedule.end > schedule.start ? schedule.end : schedule.end + 86_400;
  let seconds = end - schedule.start;
  if (!schedule.breakDisabled && !schedule.lunchPaid && schedule.lunchStart != null && schedule.lunchEnd != null) {
    let breakStart = schedule.lunchStart;
    let breakEnd = schedule.lunchEnd <= breakStart ? schedule.lunchEnd + 86_400 : schedule.lunchEnd;
    if (breakEnd <= schedule.start) { breakStart += 86_400; breakEnd += 86_400; }
    seconds -= Math.max(0, Math.min(end, breakEnd) - Math.max(schedule.start, breakStart));
  }
  const minutes = Math.floor(seconds / (duration === "fullDay" ? 3600 : 7200)) * 60;
  return minutes >= 1 && minutes <= 1440 ? minutes : null;
}

/** 日历网格内的键盘移动；`leading` 是 1 号之前的空位数。越出当月或非导航键返回 null。 */
export function dayGridMove(key: string, index: number, count: number, leading: number): number | null {
  const column = (leading + index) % 7;
  const next = key === "ArrowLeft" ? index - 1
    : key === "ArrowRight" ? index + 1
    : key === "ArrowUp" ? index - 7
    : key === "ArrowDown" ? index + 7
    : key === "Home" ? Math.max(0, index - column)
    : key === "End" ? Math.min(count - 1, index + 6 - column)
    : null;
  return next !== null && next >= 0 && next < count ? next : null;
}

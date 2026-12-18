import { strict as assert } from "node:assert";
import { test } from "node:test";
import { businessTripAction, calendarSelection, dayGridMove, formatHours, overtimeDefaults, overtimeMinutes, parseHours } from "./calendar-ux.ts";

const day = (date, dayType) => ({ date, dayType });
const schedule = { start: 34200, end: 66600, lunchStart: 43200, lunchEnd: 46800, lunchPaid: false };

test("所选日期提供相反的工作状态，混合或未加载时保留两个操作", () => {
  const days = [day("2026-11-23", "workday"), day("2026-11-24", "restDay")];
  assert.equal(calendarSelection(days, "2026-11-23", "2026-11-23"), "rest");
  assert.equal(calendarSelection(days, "2026-11-24", "2026-11-24"), "work");
  assert.equal(calendarSelection(days, "2026-11-23", "2026-11-24"), "mixed");
  assert.equal(calendarSelection(days, "2026-11-23", "2026-11-25"), "mixed");
});

test("工作日默认按小时加班，休息日和法定假默认全天", () => {
  assert.deepEqual(overtimeDefaults("workday", false), { kind: "weekday", duration: "hours" });
  assert.deepEqual(overtimeDefaults("statutoryHoliday", false), { kind: "statutoryHoliday", duration: "fullDay" });
  assert.deepEqual(overtimeDefaults("restDay", false), { kind: "restDay", duration: "fullDay" });
  assert.deepEqual(overtimeDefaults("workday", true), { kind: "auto", duration: "fullDay" });
});

test("全天和半天使用带薪工作时间，新加班按整小时输入", () => {
  assert.equal(overtimeMinutes(schedule, "fullDay", ""), 480);
  assert.equal(overtimeMinutes(schedule, "halfDay", ""), 240);
  assert.equal(overtimeMinutes(schedule, "hours", "2"), 120);
  assert.equal(overtimeMinutes(schedule, "hours", "1.5"), null);
  assert.equal(overtimeMinutes(schedule, "hours", "0.5"), null);
  assert.equal(overtimeMinutes(schedule, "hours", "1.001"), null);
  assert.equal(overtimeMinutes({ start: 79200, end: 21600, lunchStart: 3600, lunchEnd: 7200, lunchPaid: false }, "fullDay", ""), 420);
  assert.equal(overtimeMinutes({ start: 32400, end: 59400, breakDisabled: true }, "fullDay", ""), 420);
  assert.equal(overtimeMinutes({ start: 32400, end: 59400, breakDisabled: true }, "halfDay", ""), 180);
});

test("出差操作根据整个日期范围切换，混合时标记全部", () => {
  const trips = ["2026-11-30", "2026-12-01"];
  assert.deepEqual(businessTripAction(trips, "2026-11-29", "2026-11-29"), { label: "标记出差", enabled: true });
  assert.deepEqual(businessTripAction(trips, "2026-11-30", "2026-12-01"), { label: "取消出差", enabled: false });
  assert.deepEqual(businessTripAction(trips, "2026-11-29", "2026-12-01"), { label: "全部标记出差", enabled: true });
  assert.equal(businessTripAction(trips, "2026-12-02", "2026-12-01"), null);
  assert.equal(businessTripAction(trips, "2026-02-30", "2026-03-01"), null);
});

test("小时输入仅接受整小时", () => {
  assert.equal(formatHours(90), "1.5");
  assert.equal(parseHours("2", 1440), 120);
  assert.equal(parseHours("0", 1440, true), 0);
  assert.equal(parseHours("0", 1440), null);
  assert.equal(parseHours("1.5", 1440), null);
  assert.equal(parseHours("1.001", 1440), null);
  assert.equal(parseHours("24.5", 1440), null);
  assert.equal(parseHours("", 1440), null);
  assert.equal(parseHours("Infinity", 1440), null);
});

test("方向键在日历网格内按日和按周移动，不越出当月", () => {
  // 30 天，1 号在周三（前置 2 个空位）
  assert.equal(dayGridMove("ArrowRight", 0, 30, 2), 1);
  assert.equal(dayGridMove("ArrowLeft", 0, 30, 2), null);
  assert.equal(dayGridMove("ArrowDown", 0, 30, 2), 7);
  assert.equal(dayGridMove("ArrowUp", 3, 30, 2), null);
  assert.equal(dayGridMove("ArrowDown", 25, 30, 2), null);
  assert.equal(dayGridMove("ArrowRight", 29, 30, 2), null);
});

test("Home 和 End 跳到本周首尾并限制在当月", () => {
  assert.equal(dayGridMove("Home", 1, 30, 2), 0);
  assert.equal(dayGridMove("End", 1, 30, 2), 4);
  assert.equal(dayGridMove("Home", 8, 30, 2), 5);
  assert.equal(dayGridMove("End", 29, 30, 2), 29);
  assert.equal(dayGridMove("Enter", 3, 30, 2), null);
});

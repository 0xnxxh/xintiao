import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { brotliDecompressSync } from "node:zlib";
import ts from "typescript";

const require = createRequire(import.meta.url);
require.extensions[".ts"] = (module, filename) => {
  module._compile(ts.transpileModule(readFileSync(filename, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2021 },
  }).outputText, filename);
};
const storage = new Map();
globalThis.wx = {
  getStorageSync: (key) => storage.has(key) ? structuredClone(storage.get(key)) : "",
  setStorageSync: (key, value) => storage.set(key, structuredClone(value)),
  reLaunch: () => { throw new Error("unexpected onboarding"); },
  pageScrollTo: () => {},
  showModal: ({ success }) => success({ confirm: true }),
};
globalThis.WXWebAssembly = {
  instantiate: async (_path, imports) => WebAssembly.instantiate(
    brotliDecompressSync(readFileSync(new URL("../../engine/xintiao.wasm.br", import.meta.url))), imports,
  ),
};
let page;
globalThis.Page = (definition) => {
  page = definition;
  page.setData = (values, callback) => { Object.assign(page.data, values); callback?.(); };
};
require("./calendar.ts");
const { newProfile, view } = require("../../lib/session.ts");

test("范围请假和加班保存后影响工资，冲突和过期档案不覆盖数据", async () => {
  const profile = await newProfile("beijing", "30000");
  profile.startYear = 2026;
  profile.futureField = "保留";
  storage.set("profile", profile);
  await page.onShow();
  page.setData({ start: "2026-11-23", end: "2026-11-24", leaveKind: "personal", paymentPercent: "0" });
  const before = await view(profile, "netCash");
  await page.onSaveLeave();
  let saved = storage.get("profile");
  assert.equal(saved.leaveEntries.length, 2);
  assert.equal(saved.futureField, "保留");
  assert.notEqual((await view(saved, "netCash")).months[10].gross, before.months[10].gross);
  await page.onSaveLeave();
  assert.match(page.data.problem, /已有请假/);
  assert.deepEqual(storage.get("profile"), saved);
  page.setData({ overtimeHours: "2", overtimeDurationIndex: 2 });
  await page.onSaveOvertime();
  saved = storage.get("profile");
  assert.equal(saved.overtimeEntries.length, 2);
  saved.overtimeEntries[0].futureField = "保留";
  storage.set("profile", saved);
  await page.onShow();
  page.setData({ start: "2026-11-23", end: "2026-11-23" });
  page.onRemove({ currentTarget: { dataset: { type: "leave", id: saved.leaveEntries[0].id } } });
  while (page.data.busy) await new Promise((resolve) => setTimeout(resolve, 10));
  assert.equal(storage.get("profile").leaveEntries.length, 1);
  assert.equal(storage.get("profile").overtimeEntries[0].futureField, "保留");
  const external = { ...storage.get("profile"), monthlySalary: "31000.00" };
  storage.set("profile", external);
  page.setData({ start: "2026-11-25", end: "2026-11-25" });
  await page.onSaveOvertime();
  assert.match(page.data.problem, /档案已变化/);
  assert.deepEqual(storage.get("profile"), external);
});

test("病假需预览并确认，修改输入后必须重新核对", async () => {
  const profile = await newProfile("beijing", "4000");
  profile.startYear = 2026;
  storage.set("profile", profile);
  await page.onShow();
  page.setData({ start: "2026-11-23", end: "2026-11-23", leaveKind: "sick", paymentPercent: "40", durationIndex: 0 });
  await page.onSaveLeave();
  assert.match(page.data.problem, /预览/);
  assert.equal(storage.get("profile").leaveEntries, undefined);
  await page.onPreviewSick();
  assert.equal(page.data.sickDays[0].belowFloor, true);
  page.setData({ sickConfirmed: true, paymentPercent: "50" });
  await page.onSaveLeave();
  assert.match(page.data.problem, /预览/);
  await page.onPreviewSick();
  page.setData({ sickConfirmed: true, useSickMinimum: true });
  await page.onSaveLeave();
  assert.equal(storage.get("profile").leaveEntries[0].minimumSickMonthlyPay, "2032.00");
});

test("逐条编辑保留其他字段，范围调整可撤销", async () => {
  const profile = await newProfile("beijing", "30000");
  profile.startYear = 2026;
  storage.set("profile", profile);
  await page.onShow();
  page.setData({ start: "2026-11-23", end: "2026-11-24", leaveKind: "personal", paymentPercent: "0", durationIndex: 0 });
  await page.onSaveLeave();
  let saved = storage.get("profile");
  saved.leaveEntries[0].futureField = "保留";
  storage.set("profile", saved);
  await page.onShow();
  page.onEdit({ currentTarget: { dataset: { type: "leave", id: saved.leaveEntries[0].id } } });
  page.setData({ durationIndex: 1 });
  await page.onSaveLeave();
  saved = storage.get("profile");
  assert.deepEqual(saved.leaveEntries[0].duration, { halfDay: {} });
  assert.equal(saved.leaveEntries[0].futureField, "保留");
  assert.deepEqual(saved.leaveEntries[1].duration, { fullDay: {} });
  assert.equal(page.data.paymentPercent, "0");

  page.setData({ start: "2026-11-23", end: "2026-11-24", overtimeHours: "1", overtimeDurationIndex: 2, overtimeKindIndex: 0 });
  await page.onSaveOvertime();
  saved = storage.get("profile");
  page.onEdit({ currentTarget: { dataset: { type: "overtime", id: saved.overtimeEntries[0].id } } });
  page.setData({ overtimeHours: "2", overtimeDurationIndex: 2, paidNextMonth: true });
  await page.onSaveOvertime();
  saved = storage.get("profile");
  assert.equal(saved.overtimeEntries[0].minutes, 120);
  assert.equal(saved.overtimeEntries[0].paidNextMonth, true);
  assert.equal(saved.overtimeEntries[1].minutes, 60);
  await page.apply({ type: "workday", works: false }, "2026-11-23", "2026-11-24");
  assert.deepEqual(storage.get("profile").dayOverrides, ["2026-11-23", false, "2026-11-24", false]);
  await page.apply({ type: "workday", works: null }, "2026-11-23", "2026-11-24");
  assert.equal(storage.get("profile").dayOverrides.length, 0);
  await page.apply({ type: "trip", enabled: true }, "2026-11-23", "2026-11-24");
  assert.equal(storage.get("profile").businessTripDates.length, 2);
  await page.apply({ type: "trip", enabled: false }, "2026-11-23", "2026-11-24");
  assert.equal(storage.get("profile").businessTripDates?.length ?? 0, 0);
});

test("未收录节假日时先确认，隐藏金额时暂停编辑", async () => {
  const profile = await newProfile("beijing", "30000");
  profile.startYear = 2026;
  storage.set("profile", profile);
  await page.onShow();
  page.setData({ start: "2028-01-03", end: "2028-01-03", leaveKind: "paid", paymentPercent: "100",
    durationIndex: 0, includeRestDays: false, acceptMissingHolidays: false });
  await page.onSaveLeave();
  assert.match(page.data.problem, /节假日未收录/);
  assert.deepEqual(storage.get("profile"), profile);
  page.setData({ acceptMissingHolidays: true });
  await page.onSaveLeave();
  assert.equal(storage.get("profile").leaveEntries.length, 1);
  storage.set("settings", { basis: "netCash", blurred: true });
  await page.onShow();
  assert.equal(page.data.blurred, true);
  assert.equal(page.profile, null);
  storage.delete("settings");
});

test("重新进入日历时，请假类型与默认支付比例保持一致", async () => {
  const profile = await newProfile("beijing", "30000");
  storage.set("profile", profile);
  await page.onShow();
  page.onLeaveKind({ detail: { value: "2" } });
  assert.equal(page.data.paymentPercent, "60");
  await page.onShow();
  assert.equal(page.data.leaveKind, "personal");
  assert.equal(page.data.leaveIndex, 0);
  assert.equal(page.data.paymentPercent, "0");
});

test("按小时、半天和全天录入，按工作时间换算且保留旧记录", async () => {
  const profile = await newProfile("beijing", "30000");
  profile.startYear = 2026;
  storage.set("profile", profile);
  await page.onShow();
  page.setData({ start: "2026-11-23", end: "2026-11-23", durationIndex: 2, leaveHours: "2", paymentPercent: "0" });
  await page.onSaveLeave();
  assert.deepEqual(storage.get("profile").leaveEntries[0].duration, { minutes: { _0: 120 } });
  page.setData({ start: "2026-11-24", end: "2026-11-24", overtimeDurationIndex: 1 });
  await page.onSaveOvertime();
  assert.equal(storage.get("profile").overtimeEntries[0].minutes, 240);
  page.setData({ start: "2026-11-25", end: "2026-11-25", overtimeDurationIndex: 0 });
  await page.onSaveOvertime();
  assert.equal(storage.get("profile").overtimeEntries[1].minutes, 480);
  page.setData({ start: "2026-11-26", end: "2026-11-26", overtimeDurationIndex: 2, overtimeHours: "1.5" });
  await page.onSaveOvertime();
  assert.match(page.data.problem, /整小时/);

  const saved = storage.get("profile");
  saved.overtimeEntries[0].minutes = 90;
  saved.overtimeEntries[0].clockDerived = true;
  storage.set("profile", saved);
  await page.onShow();
  page.onEdit({ currentTarget: { dataset: { type: "overtime", id: saved.overtimeEntries[0].id } } });
  assert.equal(page.data.overtimeHours, "1.5");
  assert.match(page.data.records.find((record) => record.id === saved.overtimeEntries[0].id).text, /1\.5 小时/);
  page.setData({ paidNextMonth: true });
  await page.onSaveOvertime();
  assert.equal(storage.get("profile").overtimeEntries[0].minutes, 90);
  assert.equal(storage.get("profile").overtimeEntries[0].paidNextMonth, true);
});

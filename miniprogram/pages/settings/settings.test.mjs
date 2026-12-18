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
  switchTab: ({ url }) => { globalThis.lastTab = url; },
};
globalThis.WXWebAssembly = {
  instantiate: async (_path, imports) => WebAssembly.instantiate(
    brotliDecompressSync(readFileSync(new URL("../../engine/xintiao.wasm.br", import.meta.url))), imports,
  ),
};
let page;
globalThis.Page = (definition) => {
  page = definition;
  definition.setData = (values) => Object.assign(definition.data, values);
};
require("./settings.ts");
const { newProfile, saveChecked, view } = require("../../lib/session.ts");

test("首页显示设置可保存并保留当前口径与其他设置", async () => {
  const profile = await newProfile("beijing", "30000");
  storage.set("profile", profile);
  storage.set("settings", { basis: "netCash", blurred: false, futureSetting: "保留" });
  page.onShow();
  assert.equal(page.data.amountMotion, "continuous");
  page.onDisplayMotion({ currentTarget: { dataset: { key: "splitFlap" } } });
  page.onShowBasisTabs({ detail: { value: false } });
  page.onDisplayBasis({ detail: { value: "0" } });
  page.onBasisTab({ currentTarget: { dataset: { key: "netCash" } }, detail: { value: false } });
  const settings = storage.get("settings");
  assert.equal(settings.amountMotion, "splitFlap");
  assert.equal(settings.showBasisTabs, false);
  assert.equal(settings.basis, "gross");
  assert.deepEqual(settings.basisTabs, ["gross", "netWithHousingFund"]);
  assert.equal(settings.futureSetting, "保留");
  page.onBasisTab({ currentTarget: { dataset: { key: "gross" } }, detail: { value: false } });
  assert.match(page.data.displayProblem, /当前口径/);
  assert.deepEqual(storage.get("settings"), settings);
  storage.set("settings", { ...settings, blurred: true });
  page.onShow();
  assert.equal(page.data.amountMotion, "splitFlap");
  assert.equal(page.data.blurred, true);
  storage.delete("settings");
});

test("显示偏好保存失败时保留原设置和页面状态", async () => {
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: false, amountMotion: "heartbeat" });
  page.onShow();
  const save = wx.setStorageSync;
  try {
    wx.setStorageSync = () => { throw new Error("存储失败"); };
    page.onDisplayMotion({ currentTarget: { dataset: { key: "splitFlap" } } });
    assert.match(page.data.displayProblem, /存储失败/);
    assert.equal(page.data.amountMotion, "heartbeat");
    assert.equal(storage.get("settings").amountMotion, "heartbeat");
  } finally {
    wx.setStorageSync = save;
    storage.delete("settings");
  }
});

test("累计卡显示选项可保存，且不影响其他显示偏好", async (context) => {
  context.after(() => storage.delete("settings"));
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: true, amountMotion: "heartbeat", futureSetting: "保留" });
  page.onShow();
  assert.equal(page.data.totalsIndex, 2);
  for (const [index, value] of ["hidden", "collapsed", "expanded"].entries()) {
    page.onTotalsDisplay({ detail: { value: String(index) } });
    assert.equal(storage.get("settings").totalsDisplay, value);
    assert.equal(page.data.totalsIndex, index);
  }
  assert.equal(storage.get("settings").basis, "netCash");
  assert.equal(storage.get("settings").blurred, true);
  assert.equal(storage.get("settings").amountMotion, "heartbeat");
  assert.equal(storage.get("settings").futureSetting, "保留");
  const save = wx.setStorageSync;
  try {
    wx.setStorageSync = () => { throw new Error("存储失败"); };
    page.onTotalsDisplay({ detail: { value: "1" } });
    assert.match(page.data.displayProblem, /存储失败/);
    assert.equal(page.data.totalsIndex, 2);
    assert.equal(storage.get("settings").totalsDisplay, "expanded");
  } finally {
    wx.setStorageSync = save;
    storage.delete("settings");
  }
});

test("主数字字体可保存并在读取后恢复", async (context) => {
  context.after(() => storage.delete("settings"));
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: true, futureSetting: "保留" });
  page.onShow();
  assert.equal(page.data.fontIndex, 1);
  for (const [index, value] of ["system", "tall", "serif", "monospace"].entries()) {
    page.onAmountFont({ detail: { value: String(index) } });
    assert.equal(storage.get("settings").amountFont, value);
    page.onShow();
    assert.equal(page.data.fontIndex, index);
  }
  assert.equal(storage.get("settings").blurred, true);
  assert.equal(storage.get("settings").futureSetting, "保留");
});

test("跨年时显示本年有效月份，只有明确修改才按本年重新入职", async () => {
  const year = new Date().getFullYear();
  const profile = await newProfile("beijing", "30000");
  profile.startYear = year - 1;
  profile.startMonth = 3;
  storage.set("profile", profile);
  page.onShow();
  assert.equal(page.data.startMonthIndex, 0);
  await page.onSave();
  assert.equal(storage.get("profile").startYear, year - 1);
  assert.equal(storage.get("profile").startMonth, 3);

  page.onPick({ currentTarget: { dataset: { field: "startMonthIndex" } }, detail: { value: "6" } });
  await page.onSave();
  const saved = storage.get("profile");
  assert.equal(saved.startYear, year);
  assert.equal(saved.startMonth, 7);
  const result = await view(saved, "netCash");
  assert.equal(result.annualBill.bill.employmentMonths, 6);
  assert.equal(result.months.slice(0, 6).every((month) => month === null), true);
});

test("设置页遇到已变化的档案时不覆盖", async () => {
  const profile = await newProfile("beijing", "30000");
  storage.set("profile", profile);
  page.onShow();
  storage.set("profile", { ...profile, monthlySalary: "31000.00" });
  await page.onSave();
  assert.match(page.data.problem, /档案已变化/);
  assert.equal(storage.get("profile").monthlySalary, "31000.00");
});

test("年份发生变化时不能把旧年份的入职修改写入档案", async () => {
  const profile = await newProfile("beijing", "30000");
  storage.set("profile", profile);
  const previousYear = new Date().getFullYear() - 1;
  await assert.rejects(saveChecked({ ...profile, startYear: previousYear }, profile, previousYear), /年份已变化/);
  assert.deepEqual(storage.get("profile"), profile);
});

test("所选月份未变化时也能明确设置为本年入职", async () => {
  const year = new Date().getFullYear();
  const profile = await newProfile("beijing", "30000");
  profile.startYear = year - 1;
  profile.startMonth = 3;
  storage.set("profile", profile);
  page.onShow();
  page.onMarkStartMonth();
  await page.onSave();
  assert.equal(storage.get("profile").startYear, year);
  assert.equal(storage.get("profile").startMonth, 1);
});

test("入职月份与已有奖金冲突时不保存", async () => {
  const year = new Date().getFullYear();
  const profile = await newProfile("beijing", "30000");
  profile.bonusEntries = [{
    id: "30000000-0000-4000-8000-000000000001",
    year, month: 4, name: "奖金", amount: "1000.00", method: "integrated",
  }];
  storage.set("profile", profile);
  page.onShow();
  page.onPick({ currentTarget: { dataset: { field: "startMonthIndex" } }, detail: { value: "6" } });
  await page.onSave();
  assert.match(page.data.problem, /入职/);
  assert.deepEqual(storage.get("profile"), profile);
});

test("保存其他设置时保留已停用的休息时段和计薪设置", async () => {
  const profile = await newProfile("beijing", "30000");
  profile.schedule.lunchPaid = true;
  profile.schedule.breakDisabled = true;
  storage.set("profile", profile);
  page.onShow();
  await page.onSave();
  assert.equal(storage.get("profile").schedule.lunchStart, profile.schedule.lunchStart);
  assert.equal(storage.get("profile").schedule.lunchEnd, profile.schedule.lunchEnd);
  assert.equal(storage.get("profile").schedule.lunchPaid, true);
  assert.equal(storage.get("profile").schedule.breakDisabled, true);
});

test("年度确认不覆盖已变化的档案，也不能绕过隐藏金额", async () => {
  const year = new Date().getFullYear();
  const profile = await newProfile("beijing", "30000");
  profile.lastAnnualReviewYear = year - 1;
  storage.set("profile", profile);
  storage.set("settings", { basis: "netCash", blurred: false });
  page.onShow();
  storage.set("profile", { ...profile, monthlySalary: "31000.00" });
  await page.onConfirmReview();
  assert.match(page.data.problem, /档案已变化/);
  assert.equal(storage.get("profile").lastAnnualReviewYear, year - 1);

  storage.set("profile", profile);
  page.onShow();
  storage.set("settings", { basis: "netCash", blurred: true });
  await page.onConfirmReview();
  assert.match(page.data.problem, /恢复显示/);
  assert.equal(storage.get("profile").lastAnnualReviewYear, year - 1);
  storage.set("settings", { basis: "netCash", blurred: false });
});

test("跨年提示核对，修改未保存时不能确认，确认只更新核对年份", async () => {
  const year = new Date().getFullYear();
  const profile = await newProfile("beijing", "30000");
  profile.lastAnnualReviewYear = year - 1;
  storage.set("profile", profile);
  const settingsPage = page;
  require("../index/index.ts");
  await page.onShow();
  assert.equal(page.data.reviewDue, true);
  page.onOpenReview();
  assert.equal(globalThis.lastTab, "/pages/settings/settings");
  page.onHide();
  page = settingsPage;
  page.onShow();
  assert.equal(page.data.reviewDue, true);
  page.onSalary({ detail: { value: "31000" } });
  await page.onConfirmReview();
  assert.match(page.data.problem, /先保存/);
  assert.equal(storage.get("profile").lastAnnualReviewYear, year - 1);
  await page.onSave();
  const beforeReview = storage.get("profile");
  await page.onConfirmReview();
  assert.equal(page.data.reviewDue, false);
  assert.deepEqual(storage.get("profile"), { ...beforeReview, lastAnnualReviewYear: year });
});

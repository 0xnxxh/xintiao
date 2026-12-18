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
};
globalThis.WXWebAssembly = {
  instantiate: async (_path, imports) => WebAssembly.instantiate(
    brotliDecompressSync(readFileSync(new URL("../../engine/xintiao.wasm.br", import.meta.url))), imports,
  ),
};
let page;
globalThis.Page = (definition) => {
  page = definition;
  page.setData = (values) => Object.assign(page.data, values);
};
require("./index.ts");
const { newProfile } = require("../../lib/session.ts");

test("首页遵循显示设置，切换口径后保留其他偏好", async () => {
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: false, showBasisTabs: true,
    basisTabs: ["netCash", "netWithHousingFund"], amountMotion: "heartbeat", futureSetting: "保留" });
  await page.onShow();
  page.stopTimers();
  assert.equal(page.data.motion, "heartbeat");
  assert.equal(page.data.showBasisTabs, true);
  assert.deepEqual(page.data.bases.map((basis) => basis.key), ["netCash", "netWithHousingFund"]);
  page.onBasis({ currentTarget: { dataset: { key: "netWithHousingFund" } } });
  assert.equal(storage.get("settings").basis, "netWithHousingFund");
  assert.equal(storage.get("settings").futureSetting, "保留");
  storage.set("settings", { ...storage.get("settings"), showBasisTabs: false, amountMotion: "splitFlap" });
  await page.onShow();
  page.stopTimers();
  assert.equal(page.data.showBasisTabs, false);
  assert.equal(page.data.motion, "splitFlap");
});

test("累计卡兼容旧设置，并按默认状态展开、折叠或隐藏", async () => {
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: true });
  await page.onShow();
  page.stopTimers();
  assert.equal(page.data.totalsDisplay, "expanded");
  assert.equal(page.data.totalsExpanded, true);
  assert.equal(page.data.monthToDate, "••••");
  page.onToggleTotals();
  assert.equal(page.data.totalsExpanded, false);
  await page.onShow();
  page.stopTimers();
  assert.equal(page.data.totalsExpanded, true);
  storage.set("settings", { ...storage.get("settings"), totalsDisplay: "collapsed" });
  await page.onShow();
  page.stopTimers();
  assert.equal(page.data.totalsDisplay, "collapsed");
  assert.equal(page.data.totalsExpanded, false);
  page.onToggleTotals();
  assert.equal(page.data.totalsExpanded, true);
  assert.equal(page.data.monthToDate, "••••");
  storage.set("settings", { ...storage.get("settings"), totalsDisplay: "hidden" });
  await page.onShow();
  page.stopTimers();
  assert.equal(page.data.totalsDisplay, "hidden");
  assert.equal(page.data.totalsExpanded, false);
  page.onHide();
});

test("首页读取主数字字体，旧设置默认使用修长样式", async () => {
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: false });
  await page.onShow();
  page.stopTimers();
  assert.equal(page.data.amountFont, "tall");
  storage.set("settings", { ...storage.get("settings"), amountFont: "serif" });
  await page.onShow();
  page.stopTimers();
  assert.equal(page.data.amountFont, "serif");
  page.onHide();
});

test("不能识别的主数字字体会报告设置错误", async () => {
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: false, amountFont: "unknown" });
  await page.onShow();
  assert.match(page.data.problem, /显示设置不正确/);
  page.onHide();
});

test("翻页只动画变化的数字，隐藏金额不保留数字", async () => {
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: false, amountMotion: "splitFlap" });
  await page.onShow();
  page.stopTimers();
  page.latest = { ...page.latest, earning: true, atMs: Date.now(), dashboard: {
    ...page.latest.dashboard, snapshot: { ...page.latest.dashboard.snapshot, amountAvailable: true, today: "12.34", perSecond: "0" },
  } };
  page.setData({ amount: "", digits: [] });
  page.renderAmount();
  page.latest.dashboard.snapshot.today = "12.35";
  page.renderAmount();
  assert.equal(page.data.digits.filter((digit) => digit.flipping).length, 1);
  assert.equal(page.data.digits.find((digit) => digit.flipping).previous, "4");
  page.onToggleBlur();
  assert.equal(page.data.digits.length, 0);
  page.stopTimers();
});

test("动效定时按模式运行，停止工作时不再心跳", async () => {
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: false, amountMotion: "heartbeat" });
  await page.onShow();
  page.stopTimers();
  const timer = globalThis.setTimeout;
  const now = Date.now;
  const delays = [];
  try {
    globalThis.setTimeout = (_callback, delay) => { delays.push(delay); return 42; };
    Date.now = () => 552;
    page.setData({ motion: "heartbeat" });
    page.scheduleFrame();
    page.setData({ motion: "splitFlap" });
    page.scheduleFrame();
    page.setData({ motion: "continuous" });
    page.scheduleFrame();
    assert.deepEqual(delays, [1200, 800, 200]);
    page.setData({ motion: "heartbeat", blurred: false });
    page.render({ ...page.latest, earning: true });
    assert.equal(page.data.heartbeatActive, true);
    page.render({ ...page.latest, earning: false });
    assert.equal(page.data.heartbeatActive, false);
  } finally {
    globalThis.setTimeout = timer;
    Date.now = now;
    page.onHide();
  }
});

test("保存失败时不改变当前口径", async () => {
  storage.set("profile", await newProfile("beijing", "30000"));
  storage.set("settings", { basis: "netCash", blurred: false });
  await page.onShow();
  page.stopTimers();
  const save = wx.setStorageSync;
  try {
    wx.setStorageSync = () => { throw new Error("存储失败"); };
    page.onBasis({ currentTarget: { dataset: { key: "gross" } } });
    assert.match(page.data.problem, /存储失败/);
    assert.equal(page.settings.basis, "netCash");
    assert.equal(storage.get("settings").basis, "netCash");
  } finally {
    wx.setStorageSync = save;
    page.onHide();
  }
});

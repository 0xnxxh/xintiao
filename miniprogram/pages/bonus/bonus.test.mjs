import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { brotliDecompressSync } from "node:zlib";
import ts from "typescript";

const require = createRequire(import.meta.url);
require.extensions[".ts"] = (module, filename) => {
  const source = readFileSync(filename, "utf8");
  module._compile(ts.transpileModule(source, {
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
require("./bonus.ts");
const { newProfile, view } = require("../../lib/session.ts");

test("奖金记录保存、编辑和删除后，工资估算同步更新", async () => {
  const profile = await newProfile("beijing", "30000.00");
  profile.futureField = { retained: true };
  storage.set("profile", profile);
  const before = await view(profile, "netCash");
  page.onShow();
  page.onBeginRecord({ currentTarget: { dataset: {} } });
  page.onRecordInput({ currentTarget: { dataset: { field: "recordName" } }, detail: { value: "年终奖" } });
  page.onRecordInput({ currentTarget: { dataset: { field: "recordAmount" } }, detail: { value: "50000" } });
  page.onRecordMonth({ detail: { value: "11" } });
  await page.onSaveRecord();
  assert.equal(page.data.editing, false);
  assert.equal(page.data.records.length, 1);
  const saved = storage.get("profile");
  assert.deepEqual(saved.futureField, { retained: true });
  const withBonus = await view(saved, "netCash");
  assert.notEqual(withBonus.months[11].netCash, before.months[11].netCash);

  const id = page.data.records[0].id;
  const enriched = storage.get("profile");
  enriched.bonusEntries[0].futureField = "retained";
  storage.set("profile", enriched);
  page.onShow();
  page.onBeginRecord({ currentTarget: { dataset: { id } } });
  page.onRecordInput({ currentTarget: { dataset: { field: "recordAmount" } }, detail: { value: "60000" } });
  await page.onSaveRecord();
  assert.equal(storage.get("profile").bonusEntries[0].id, id);
  assert.equal(storage.get("profile").bonusEntries[0].amount, "60000.00");
  assert.equal(storage.get("profile").bonusEntries[0].futureField, "retained");

  await page.removeRecord(id);
  assert.equal(page.data.records.length, 0);
  assert.equal(storage.get("profile").bonusEntries?.length ?? 0, 0);
  assert.deepEqual(storage.get("profile").futureField, { retained: true });
  assert.deepEqual((await view(storage.get("profile"), "netCash")).months, before.months);
});

test("单独计税须确认资格，档案变化时不能覆盖", async () => {
  const profile = await newProfile("beijing", "30000.00");
  storage.set("profile", profile);
  page.onShow();
  page.onBeginRecord({ currentTarget: { dataset: {} } });
  page.onRecordInput({ currentTarget: { dataset: { field: "recordName" } }, detail: { value: "奖金" } });
  page.onRecordInput({ currentTarget: { dataset: { field: "recordAmount" } }, detail: { value: "50000" } });
  page.onRecordMethod({ currentTarget: { dataset: { method: "separate" } } });
  await page.onSaveRecord();
  assert.match(page.data.problem, /确认/);
  assert.deepEqual(storage.get("profile"), profile);

  page.onRecordEligible({ detail: { value: true } });
  storage.set("profile", { ...profile, monthlySalary: "31000.00" });
  await page.onSaveRecord();
  assert.match(page.data.problem, /档案已变化/);
  assert.equal(storage.get("profile").monthlySalary, "31000.00");
  assert.equal(storage.get("profile").bonusEntries?.length ?? 0, 0);
});

test("隐藏金额后，设置及敏感子页面不载入档案进行编辑", async () => {
  const profile = await newProfile("beijing", "30000.00");
  storage.set("profile", profile);
  storage.set("settings", { basis: "netCash", blurred: true });
  for (const filename of ["../settings/settings.ts", "../insurance/insurance.ts", "../deductions/deductions.ts", "../salary/salary.ts"]) {
    require(filename);
    await page.onShow();
    assert.equal(page.data.blurred, true, filename);
    assert.equal(page.profile, null, filename);
    assert.deepEqual(storage.get("profile"), profile);
  }
});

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
require("../salary/salary.ts");
const { newProfile, view } = require("../../lib/session.ts");
const input = (field, value) => page.onInput({ currentTarget: { dataset: { field } }, detail: { value } });

test("调薪保存、编辑和删除影响相应月份，并保留其他字段", async () => {
  const profile = await newProfile("beijing", "30000");
  storage.set("profile", profile);
  const before = await view(profile, "netCash");
  page.onShow();
  page.onBegin({ currentTarget: { dataset: {} } });
  input("salaryText", "35000");
  page.onMonth({ detail: { value: "5" } });
  await page.onSave();
  let saved = storage.get("profile");
  assert.equal(saved.salaryChanges.length, 1);
  assert.equal(saved.monthlySalary, profile.monthlySalary);
  let updated = await view(saved, "netCash");
  assert.equal(updated.months[4].gross, before.months[4].gross);
  assert.equal(updated.months[5].gross, "35000.00");

  saved.salaryChanges[0].futureField = "保留";
  storage.set("profile", saved);
  page.onShow();
  page.onBegin({ currentTarget: { dataset: { index: 0 } } });
  input("salaryText", "36000");
  await page.onSave();
  saved = storage.get("profile");
  assert.equal(saved.salaryChanges[0].futureField, "保留");
  assert.equal((await view(saved, "netCash")).months[5].gross, "36000.00");
  await page.remove(0);
  saved = storage.get("profile");
  assert.equal(saved.salaryChanges?.length ?? 0, 0);
  assert.deepEqual((await view(saved, "netCash")).months, before.months);
});

test("拒绝同月重复记录和过期档案，不覆盖本机数据", async () => {
  const profile = await newProfile("beijing", "30000");
  profile.salaryChanges = [{ year: new Date().getFullYear(), month: 6, salary: "35000.00" }];
  storage.set("profile", profile);
  page.onShow();
  page.onBegin({ currentTarget: { dataset: {} } });
  page.onMonth({ detail: { value: "5" } });
  input("salaryText", "36000");
  await page.onSave();
  assert.match(page.data.problem, /同一个月/);
  assert.deepEqual(storage.get("profile"), profile);

  page.onMonth({ detail: { value: "6" } });
  storage.set("profile", { ...profile, monthlySalary: "31000.00" });
  await page.onSave();
  assert.match(page.data.problem, /档案已变化/);
  assert.equal(storage.get("profile").monthlySalary, "31000.00");
});

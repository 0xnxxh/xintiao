// 运行前先执行 pnpm build:miniprogram 生成引擎文件。
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { brotliDecompressSync } from "node:zlib";
import { createCall, decodeUtf8, encodeUtf8, EngineError, hostImports } from "./bridge.ts";

test("UTF-8 编解码与标准实现一致", () => {
  for (const text of ["", "abc", "北京，¥ 30,000.00", "é ñ ß", "😀 薪跳 🫀", "a".repeat(20000) + "末尾"]) {
    assert.deepEqual([...encodeUtf8(text)], [...new TextEncoder().encode(text)]);
    assert.equal(decodeUtf8(new TextEncoder().encode(text)), text);
  }
  assert.deepEqual([...encodeUtf8("\ud800x")], [...new TextEncoder().encode("\ud800x")]);
});

function loadEngine() {
  const wasm = brotliDecompressSync(readFileSync(new URL("./xintiao.wasm.br", import.meta.url)));
  let instance;
  instance = new WebAssembly.Instance(new WebAssembly.Module(wasm), hostImports(() => instance.exports.memory));
  return createCall(instance.exports);
}

test("引擎算出全年工资和当前看板", () => {
  const call = loadEngine();
  const cities = call("cities");
  assert.ok(cities.some((city) => city.id === "beijing" && city.name === "北京"));
  const profile = call("newProfile", { cityId: "beijing", monthlySalary: "30000.00", year: 2026 });
  assert.equal(profile.cityID, "beijing");
  const clock = { profile, nowMs: Date.parse("2026-11-24T15:00:00+08:00"), offsetSeconds: 28800, basis: "netCash" };
  const view = call("view", clock);
  assert.equal(view.cityName, "北京");
  assert.equal(view.months.length, 12);
  assert.equal(view.months[10].netCash, "19597.60");
  assert.equal(view.annualBill.bill.netCash, "252091.20");
  assert.equal(view.tick.dashboard.snapshot.state.kind, "working");
  // 反复调用不泄漏、不串数据
  for (let index = 0; index < 50; index += 1) {
    assert.equal(call("tick", clock).dashboard.snapshot.paidSecondsToday, 16200);
  }
  assert.equal(call("compareBonus", { ...clock, amount: "50000.00", month: 12, eligible: true }).separateTax, "4790.00");
});

test("引擎报告的失败以 EngineError 抛出", () => {
  const call = loadEngine();
  assert.throws(
    () => call("newProfile", { cityId: "nowhere", monthlySalary: "30000.00", year: 2026 }),
    (error) => error instanceof EngineError && error.message.includes("nowhere"),
  );
});

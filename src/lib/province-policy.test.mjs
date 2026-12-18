import { strict as assert } from "node:assert";
import { test } from "node:test";
import { baseReferencesForCity, referenceCoversPeriod } from "./province-policy.ts";

test("惠州失业保险基数按官方公布的年度时段变化", () => {
  const refs = baseReferencesForCity("广东", "惠州").filter((item) => item.kinds.includes("unemployment"));
  assert.deepEqual(refs.map((item) => [item.effectiveFrom, item.effectiveTo, item.baseMin, item.baseMax]), [
    ["2026-01-01", "2026-06-30", "1850", "26520"],
    ["2026-07-01", "2026-08-31", "1850", "28710"],
    ["2026-09-01", "2026-12-31", "2040", "28710"],
  ]);
  assert.equal(baseReferencesForCity("广东", "广州").filter((item) => item.kinds.includes("unemployment")).length, 0);
});

test("地方数据不覆盖同省其他城市，省级参考仍可使用", () => {
  const refs = baseReferencesForCity("广东", "惠州");
  assert.ok(refs.some((item) => item.kinds.includes("pension") && item.baseMin === "5510" && item.effectiveTo === "2026-06-30"));
  assert.ok(refs.some((item) => item.kinds.includes("pension") && item.baseMin === "5521" && item.effectiveFrom === "2026-07-01"));
  assert.ok(baseReferencesForCity("广东", "广州").some((item) => item.kinds.includes("pension") && item.baseMin === "5521"));
});

test("佛山和东莞医保基数分别来自本地文件，不混用彼此数据", () => {
  const foshan = baseReferencesForCity("广东", "佛山").find((item) => item.kinds.includes("medical"));
  const dongguan = baseReferencesForCity("广东", "东莞").filter((item) => item.kinds.includes("medical"));
  assert.deepEqual([foshan.baseMin, foshan.baseMax], ["4669", "9660"]);
  assert.deepEqual(dongguan.map((item) => [item.effectiveFrom, item.effectiveTo, item.baseMin, item.baseMax]), [
    ["2026-01-01", "2026-06-30", "4775", "27549"],
    ["2026-07-01", "2026-12-31", "4775", "27549"],
  ]);
});

test("省级参考保留险种和适用时段，不能把个人范围扩展到未提及险种", () => {
  const guangxi = baseReferencesForCity("广西", "南宁")[0];
  assert.deepEqual(guangxi.kinds, ["pension", "medical", "unemployment"]);
  assert.deepEqual([guangxi.baseMin, guangxi.baseMax], ["4204.80", "21024"]);
  const fujianMedical = baseReferencesForCity("福建", "厦门").find((item) => item.kinds.includes("medical"));
  assert.equal(fujianMedical.effectiveFrom, "2026-07-01");
});

test("不能将未知适用期或跨政策时段的数据直接填入", () => {
  const guangxi = baseReferencesForCity("广西", "南宁")[0];
  assert.equal(referenceCoversPeriod(guangxi, "2026-01-01", "2026-12-31"), false);
  const huizhou = baseReferencesForCity("广东", "惠州").find((item) => item.title.includes("7–8 月失业"));
  assert.equal(referenceCoversPeriod(huizhou, "2026-07-01", "2026-08-31"), true);
  assert.equal(referenceCoversPeriod(huizhou, "2026-07-01", "2026-12-31"), false);
});

test("省市政策应按险种和有效期分别匹配", () => {
  const tianjin = baseReferencesForCity("天津", "天津");
  assert.ok(tianjin.some((item) => item.effectiveFrom === "2026-09-01" && item.baseMin === "5180" && item.baseMax === "25902"));
  const yunnan = baseReferencesForCity("云南", "昆明");
  assert.ok(yunnan.some((item) => item.kinds.includes("medical") && item.effectiveFrom === "2026-09-01" && item.baseMin === "4403"));
  assert.ok(!yunnan.some((item) => item.kinds.includes("medical") && referenceCoversPeriod(item, "2026-01-01", "2026-08-31")));
  const xiamen = baseReferencesForCity("福建", "厦门");
  assert.ok(xiamen.some((item) => item.kinds.includes("unemployment") && item.effectiveFrom === "2026-07-01" && item.effectiveTo === "2026-09-30" && item.baseMin === "4043"));
  assert.ok(xiamen.some((item) => item.kinds.includes("injury") && item.effectiveFrom === "2026-08-01" && item.baseMax === "22893"));
  assert.ok(!baseReferencesForCity("福建", "福州").some((item) => item.kinds.includes("unemployment") && item.baseMin === "4043"));
  const guangzhou = baseReferencesForCity("广东", "广州");
  assert.ok(guangzhou.some((item) => item.kinds.includes("medical") && item.baseMin === "6234" && item.baseMax === "31170"));
});

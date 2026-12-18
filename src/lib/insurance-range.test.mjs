import { strict as assert } from "node:assert";
import { test } from "node:test";
import { baseRangeWarning, formatBaseRange } from "./insurance-range.ts";

test("缴费范围区分无上限、有上限和完全不截断", () => {
  assert.equal(formatBaseRange("5246", null, false), "基数下限 ¥ 5,246.00，不设上限");
  assert.equal(formatBaseRange("5246", "26231", false), "基数范围 ¥ 5,246.00–¥ 26,231.00");
  assert.equal(formatBaseRange("0", "0", true), "不设基数上下限");
});

test("只有下限时仍提示低于下限，不提示高于不存在的上限", () => {
  assert.equal(baseRangeWarning("3000", "5246", null, false, true), "低于当地最低基数，将按 ¥ 5,246.00 计算。");
  assert.equal(baseRangeWarning("40000", "5246", null, false, true), null);
  assert.equal(baseRangeWarning("3000", "5246", null, false, false), "低于当地最低基数；已选择不截断，请核对。");
  assert.match(baseRangeWarning("40000", "5246", "26231", false, true), /最高基数/);
});

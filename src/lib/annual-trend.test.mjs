import { strict as assert } from "node:assert";
import { test } from "node:test";
import { trendGeometry } from "./annual-trend.ts";

const month = (netCash, bonusIncrement = null, nonBonusCash = null) =>
  ({ month: 1, netCash, bonusIncrement, nonBonusCash, bracketJumped: false });

test("隐藏金额时柱形和零线不透露数值或正负", () => {
  const positive = trendGeometry([month("12345.67", "100.00", "12245.67"), null], true);
  const negative = trendGeometry([month("-999.00", "-1.00", "-998.00"), null], true);
  assert.deepEqual(positive, negative);
  assert.equal(positive.zero, 100);
});

test("负数显示在零线下方，不可分段时不绘制奖金色块", () => {
  const graph = trendGeometry([month("100.00", "150.00", "-50.00"), month("-50.00")], false);
  assert.ok(Math.abs(graph.zero - 100 * 100 / 150) < 0.000001);
  assert.equal(graph.bars[0].bonusHeight, 0);
  assert.equal(graph.bars[1].top, graph.zero);
  assert.ok(graph.bars[1].height > 0);
});

test("正数奖金增量可叠加显示", () => {
  const graph = trendGeometry([month("100.00", "20.00", "80.00")], false);
  assert.equal(graph.bars[0].bonusHeight, 20);
});

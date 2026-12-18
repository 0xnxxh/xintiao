import { strict as assert } from "node:assert";
import { test } from "node:test";
import { formatDuration } from "./format.ts";

test("倒计时按完整分钟向上取整，直到实际到达目标时间", () => {
  assert.equal(formatDuration(61), "2 分钟");
  assert.equal(formatDuration(0), "0 分钟");
  assert.equal(formatDuration(1), "1 分钟");
  assert.equal(formatDuration(60), "1 分钟");
  assert.equal(formatDuration(119), "2 分钟");
  assert.equal(formatDuration(120), "2 分钟");
});

test("倒计时跨小时进位后不会显示 60 分", () => {
  assert.equal(formatDuration(3540), "59 分钟");
  assert.equal(formatDuration(3541), "1 小时 0 分");
  assert.equal(formatDuration(3600), "1 小时 0 分");
  assert.equal(formatDuration(3601), "1 小时 1 分");
  assert.equal(formatDuration(7200), "2 小时 0 分");
});

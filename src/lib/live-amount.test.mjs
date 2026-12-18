import { strict as assert } from "node:assert";
import { test } from "node:test";
import { HEARTBEAT_PERIOD, amountAt, nextHeartbeatDelay } from "./live-amount.ts";
import { synchronizeHeartbeat } from "./heartbeat.ts";

const tick = (today, perSecond, atMs, earning = true, isClockLinked = false) => ({
  atMs, earning,
  dashboard: { snapshot: { today, perSecond, isClockLinked, amountAvailable: true } },
});

test("重新显示或晚启动的心跳动画对齐同一个文档时间轴", () => {
  const amount = { startTime: 430 };
  const heart = { startTime: 830 };
  synchronizeHeartbeat({ getAnimations: () => [amount] });
  synchronizeHeartbeat({ getAnimations: () => [heart] });
  assert.equal(amount.startTime, 0);
  assert.equal(heart.startTime, amount.startTime);
  amount.startTime = 5000;
  synchronizeHeartbeat({ getAnimations: () => [amount] });
  assert.equal(amount.startTime, heart.startTime);
});

test("金额按后端时间插值，暂停时显示实际快照并限制过期插值", () => {
  assert.equal(amountAt(tick("100.00", "1.00", 10_400), 10_500), "100.50");
  assert.equal(amountAt(tick("100.00", "1.00", 10_400, true, true), 10_500), "100.10");
  assert.equal(amountAt(tick("100.00", "1.00", 10_400), 20_000), "102.00");
  assert.equal(amountAt(tick("100.00", "1.00", 10_400, false), 20_000), "100.00");
  assert.equal(amountAt({ dashboard: null }, 20_000), null);
});

test("心跳更新落在每个周期的同一拍点", () => {
  assert.equal(nextHeartbeatDelay(0), 552);
  assert.equal(nextHeartbeatDelay(552), 1200);
  assert.equal(nextHeartbeatDelay(1750), 2);
  for (const now of [0, 100, 552, 1200, 1750]) {
    assert.equal((now + nextHeartbeatDelay(now)) % HEARTBEAT_PERIOD, 552);
  }
});

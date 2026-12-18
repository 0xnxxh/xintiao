import { strict as assert } from "node:assert";
import { test } from "node:test";
import { shouldApplyView } from "./view-order.ts";

test("较晚返回的旧视图不能覆盖新的隐私状态", () => {
  assert.equal(shouldApplyView(null, 10), true);
  assert.equal(shouldApplyView(11, 10), false);
  assert.equal(shouldApplyView(10, 11), true);
});

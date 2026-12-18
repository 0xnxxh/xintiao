import { strict as assert } from "node:assert";
import { test } from "node:test";
import { nextRadioIndex } from "./radio-nav.ts";

test("方向键在单选组内循环移动", () => {
  assert.equal(nextRadioIndex("ArrowRight", 0, 3), 1);
  assert.equal(nextRadioIndex("ArrowDown", 2, 3), 0);
  assert.equal(nextRadioIndex("ArrowLeft", 0, 3), 2);
  assert.equal(nextRadioIndex("ArrowUp", 2, 3), 1);
});

test("Home 和 End 跳到首尾选项", () => {
  assert.equal(nextRadioIndex("Home", 2, 3), 0);
  assert.equal(nextRadioIndex("End", 0, 3), 2);
});

test("其他按键和空选项组不移动", () => {
  assert.equal(nextRadioIndex("Enter", 1, 3), null);
  assert.equal(nextRadioIndex("ArrowRight", 0, 0), null);
});

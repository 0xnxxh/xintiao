import { strict as assert } from "node:assert";
import { test } from "node:test";
import { focusHandoff } from "./focus.ts";

const node = (log, name) => ({ focus: () => log.push(name) });

test("编辑区出现时聚焦首个字段，关闭后把焦点交还入口按钮", () => {
  const log = [];
  const handoff = focusHandoff();
  handoff.enter(node(log, "field"));
  handoff.leave(node(log, "add"));
  assert.deepEqual(log, ["field", "add"]);
});

test("入口按钮首次出现时不抢焦点，交还也只发生一次", () => {
  const log = [];
  const handoff = focusHandoff();
  handoff.leave(node(log, "add"));
  assert.deepEqual(log, []);
  handoff.enter(node(log, "field"));
  handoff.leave(node(log, "add"));
  handoff.leave(node(log, "add"));
  assert.deepEqual(log, ["field", "add"]);
});

test("关闭编辑区后优先回到仍在页面上的触发按钮", () => {
  const log = [];
  const handoff = focusHandoff();
  handoff.enter(node(log, "field"), { ...node(log, "edit-row"), isConnected: true });
  handoff.leave(node(log, "add"));
  handoff.enter(node(log, "field"), { ...node(log, "old-add"), isConnected: false });
  handoff.leave(node(log, "add"));
  assert.deepEqual(log, ["field", "edit-row", "field", "add"]);
});

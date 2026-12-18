import test from "node:test";
import assert from "node:assert/strict";
import { shortcutFromKey, shortcutLabel } from "./shortcut-input.ts";

test("records physical keys with modifiers and rejects unmodified input", () => {
  assert.equal(shortcutFromKey({ code: "KeyH", ctrlKey: true, altKey: true, metaKey: true, shiftKey: false }), "Control+Alt+Super+KeyH");
  assert.equal(shortcutFromKey({ code: "KeyH", ctrlKey: false, altKey: false, metaKey: false, shiftKey: true }), null);
  assert.equal(shortcutFromKey({ code: "MetaLeft", ctrlKey: false, altKey: false, metaKey: true, shiftKey: false }), null);
  assert.equal(shortcutLabel("Control+Alt+Super+KeyH"), "⌃⌥⌘H");
});

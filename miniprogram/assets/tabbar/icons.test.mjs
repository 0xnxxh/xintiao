import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

test("每个菜单在两种主题下都引用有效图标", () => {
  const root = new URL("../../", import.meta.url);
  const app = JSON.parse(readFileSync(new URL("app.json", root), "utf8"));
  const themes = JSON.parse(readFileSync(new URL("theme.json", root), "utf8"));
  for (const item of app.tabBar.list) {
    for (const theme of ["light", "dark"]) {
      for (const attribute of ["iconPath", "selectedIconPath"]) {
        const key = item[attribute];
        assert.ok(key.startsWith("@"));
        const path = themes[theme][key.slice(1)];
        assert.ok(path);
        const png = readFileSync(new URL(path, root));
        assert.equal(png.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
        assert.equal(png.readUInt32BE(16), 81);
        assert.equal(png.readUInt32BE(20), 81);
        assert.ok(png.length < 40 * 1024);
      }
    }
  }
});

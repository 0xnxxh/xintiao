// 生成小程序里不入库的两部分：计算引擎（Rust → WebAssembly → Brotli）和与桌面端共用的界面逻辑。
// 用法：pnpm build:miniprogram
// 需要带 wasm32-unknown-unknown target 的 Rust 工具链；用 CARGO 环境变量指定不在 PATH 上的 cargo。
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { brotliCompressSync, constants } from "node:zlib";

const root = new URL("../", import.meta.url);
const path = (relative) => new URL(relative, root);

execFileSync(
  process.env.CARGO ?? "cargo",
  ["build", "-p", "xintiao-wasm", "--profile", "wasm-release", "--target", "wasm32-unknown-unknown"],
  { cwd: path("."), stdio: "inherit" },
);
const wasm = readFileSync(path("target/wasm32-unknown-unknown/wasm-release/xintiao_wasm.wasm"));
const compressed = brotliCompressSync(wasm, {
  params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: wasm.length },
});
writeFileSync(path("miniprogram/engine/xintiao.wasm.br"), compressed);
console.log(`engine/xintiao.wasm.br  ${wasm.length} → ${compressed.length} 字节`);

// 金额格式、城市搜索等与桌面端用同一份源码，避免两端取整或文案不一致。
// 小程序的 TypeScript 编译不认 ".ts" 结尾的导入路径，复制时去掉。
const shared = ["types", "format", "labels", "live-amount", "calendar-ux", "city-directory", "city-search", "payroll-flow"];
rmSync(path("miniprogram/shared"), { recursive: true, force: true });
mkdirSync(path("miniprogram/shared"));
for (const name of shared) {
  const source = readFileSync(path(`src/lib/${name}.ts`), "utf8");
  const imports = [...source.matchAll(/from "\.\/([\w-]+)(?:\.ts)?"/g)].map((match) => match[1]);
  const missing = imports.filter((imported) => !shared.includes(imported));
  if (missing.length) throw new Error(`src/lib/${name}.ts 引用了未列入共用清单的模块：${missing.join("、")}`);
  writeFileSync(
    path(`miniprogram/shared/${name}.ts`),
    `// 由 scripts/build-miniprogram.mjs 从 src/lib/${name}.ts 复制，请勿直接修改。\n`
      + source.replace(/(from "\.\/[\w-]+)\.ts"/g, '$1"'),
  );
}
console.log(`shared/  ${shared.length} 个文件`);

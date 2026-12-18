# 薪跳

薪跳是本地优先的实时薪资估算工具，使用 Tauri、SvelteKit 和 Rust 构建。项目仍有系统集成与隐私保护待验收，**请妥善保管加密备份，不要仅依赖单份档案**。

选择工作地区并填写税前月薪即可开始。城市参考值用于估算，未收录的地区可使用省内参考值；缴费基数和比例可在设置中调整。

## 开发

需要 Rust、Node.js、pnpm 和对应平台的 Tauri 2 构建依赖。macOS 最低支持 14，并需要 Xcode 或 Command Line Tools。

```sh
pnpm install --frozen-lockfile
cargo test --workspace
node --test src/lib/*.test.mjs
pnpm check
pnpm tauri dev
```

打包使用 `pnpm tauri build`。测试与构建通过不代表系统钥匙串、通知、隐私保护或桌面交互已经实机验收。
上述前端测试直接运行 TypeScript，需 Node.js 22.18 或更新版本。

Windows 构建需要 WebView2、Visual Studio C++ Build Tools、Windows SDK 和目标架构的 MSVC 工具。ARM64 构建还需要 Clang 和 clang-cl，并将它们加入 `PATH`。安装对应 Rust target 后可分别构建：

```powershell
rustup target add aarch64-pc-windows-msvc x86_64-pc-windows-msvc
pnpm tauri build --target aarch64-pc-windows-msvc --bundles nsis
pnpm tauri build --target x86_64-pc-windows-msvc --bundles nsis
```

Windows 适配与实际设备验收仍在进行；通知区域图标可能位于系统隐藏区域。

## 文档

- [产品规范、待完成事项与验收边界](docs/product-spec.md)
- [微信小程序开发与功能边界](docs/miniprogram.md)
- [城市估算数据与维护](docs/policy-data.md)
- [第三方声明](docs/third-party-notices.md)

估算结果以实际工资条、个人所得税 App 和当地现行政策为准。

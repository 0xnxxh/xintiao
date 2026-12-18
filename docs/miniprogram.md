# 微信小程序开发说明

小程序代码位于 `miniprogram/`。它在本机运行 `xintiao-core` 的 WebAssembly 版本，政策与节假日数据随引擎打包；界面使用微信小程序原生组件。

## 当前功能

- 选择工作城市、填写月薪，查看今日估算、年度及逐月工资。
- 设置工作时间、工作制、发薪日、五险一金基数和专项附加扣除；维护按年月生效的调薪记录。
- 跨年提示核对薪资设置；确认只标记核对年份。修改本年入职月份时按本年重新入职计算。
- 比较奖金计税方式；添加、编辑或删除当年奖金后，重新计算工资估算。单独计税需确认资格，每年最多一笔。
- 在日历选择单日或日期范围，调整工作日、休息日和出差；添加、查看、编辑或删除请假和加班记录。病假需预览并确认支付比例，可按当地参考下限减少扣款。
- 首页金额可选择连续、心跳或翻页动效，以及系统、修长、衬线或等宽数字样式；修长样式纵向拉伸系统数字，不需下载字体。也可在设置中选择当前口径、是否显示口径切换及需要显示的口径。累计数据可设为不显示、默认折叠或默认展开；显示时可在首页展开或收起，重新进入首页时恢复所选默认状态。
- 在「今日」隐藏金额后，明细隐藏金额和图形，奖金及敏感设置页暂停显示和编辑。

小程序与桌面版并非功能对等：目前没有打卡、股票或云同步入口。日历暂不提供自定义假种及规则管理、病假分档、调整单条记录的类型或加班基数和倍率；已应用病假参考下限的记录暂不能在小程序中编辑。奖金试算不自动保存，保存奖金应在奖金记录中操作。

## 数据与限制

薪资档案和显示设置保存在微信小程序本地存储，不通过本项目代码上传；小程序尚未实现桌面版的档案加密和加密备份。删除小程序、更换设备或清理存储可能导致数据丢失。隐藏金额只是界面隐私功能，不等于加密或防截屏。

缴费数据和节假日随版本发布，可能过期；缺失节假日时按工作制估算并提示。实际收入、缴费和税务结果以工资条、个人所得税 App 及当地政策为准。

请假和加班支持按小时、半天或全天录入。按小时新增时须填写整小时；半天和全天加班按每日带薪时长换算，并向下取整为整小时。已有的非整小时打卡加班记录会保留原时长。

## 构建和检查

需要 Node.js 22.18 或更新版本、pnpm、Rust 和 `wasm32-unknown-unknown` target，以及支持 TypeScript 的微信开发者工具。

```sh
pnpm install --frozen-lockfile
rustup target add wasm32-unknown-unknown
pnpm build:miniprogram
pnpm check:miniprogram
cargo test -p xintiao-wasm
node --test miniprogram/assets/tabbar/icons.test.mjs miniprogram/engine/bridge.test.mjs miniprogram/pages/index/index.test.mjs miniprogram/pages/bonus/bonus.test.mjs miniprogram/pages/calendar/calendar.test.mjs miniprogram/pages/settings/*.test.mjs
```

若 `PATH` 中的 `cargo` 和 `rustc` 不属于安装了 target 的 rustup 工具链，可在构建时明确指定：

```sh
CARGO="$(rustup which cargo)" RUSTC="$(rustup which rustc)" pnpm build:miniprogram
```

构建会生成被 Git 忽略的 `miniprogram/engine/xintiao.wasm.br` 和 `miniprogram/shared/`；改动计算核心、政策数据或桌面共享逻辑后需重新构建。

共享配置默认使用游客模式。用微信开发者工具打开 `miniprogram/` 时，如需使用自己的小程序账号，在被 Git 忽略的 `miniprogram/project.private.config.json` 中设置 `appid`，保留该文件已有的其他设置。不要把账号专属配置或 AppSecret 提交到仓库。发布和真机验收需要对应小程序账号及微信环境。

菜单图标已随项目保存；需要重新生成时，在 macOS 上运行 `swift scripts/render-miniprogram-icons.swift`。

自动测试覆盖核心计算、WebAssembly 桥和部分页面逻辑，不等同微信模拟器或真机的完整用户路径、数据持久化和隐私验收。

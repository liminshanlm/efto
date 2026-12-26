# 插件平台 API：`efto.platform` / `isWindows()` / `isMacOS()` / `isLinux()` 跟随宿主平台

- **Date**: 2026-12-18
- **Status**: done
- **优先级**: P1
- **相关**: `crates/jsrt/src/prelude.rs`、`crates/jsrt/src/engine.rs`、`crates/app/assets/plugin-sdk.js`、
  `crates/app/src/windows.rs`、`plugin-sdk/efto.d.ts`、`docs/plugin-development.md`

## 背景与问题

插件 API 声明了 `efto.platform`（`win32` / `darwin` / `linux`）与
`isWindows()` / `isMacOS()` / `isLinux()`，但实现是写死的：

- 插件后端预热垫片 `crates/jsrt/src/prelude.rs`：`platform: 'win32'`、`isWindows()` 恒 `true`、
  `isMacOS()` / `isLinux()` 恒 `false`。
- 插件 UI 页面 SDK `crates/app/assets/plugin-sdk.js`：`platform: 'win32'`，且根本没有
  `isWindows/isMacOS/isLinux` 三个方法（与 `efto.d.ts` 契约不一致）。
- 附带发现：`crates/jsrt/src/engine.rs` 先 `eval` 垫片、后注入 `globalThis.__HOST_VERSION__`
  / `__LOCALE__` / `__THEME__`，而垫片在定义 `eftoApi` 时就读取了这三个常量，导致插件里
  `efto.version` 恒为 `0.1.0`、`efto.locale` 恒为 `zh-CN`、`efto.isDarkMode()` 读取不到真实主题。
  实测（2026-12-18 macOS，调试构建）插件打印
  `version=0.1.0 locale=zh-CN platform=win32 win=true mac=false linux=false`。

## 目标与非目标

目标：

1. 插件后端与插件 UI 页面的 `efto.platform` / `isWindows()` / `isMacOS()` / `isLinux()`
   与宿主实际平台一致（`win32` / `darwin` / `linux`，与插件清单 `platform.os` 同一套取值）。
2. 修正环境常量注入顺序，使 `efto.version` / `efto.locale` / `efto.isDarkMode()` 取到宿主真实值。
3. 更新 `plugin-sdk/efto.d.ts` 与 `docs/plugin-development.md`，UI SDK 补齐三个平台判定方法。

非目标：

- 不改插件清单 `platform` 字段解析与筛选逻辑（已按平台实现）。
- 不给 `PluginContext` 加平台字段（平台是宿主编译期属性，不需要逐插件传递）。
- 不新增任何平台专属插件 API。

## 行为约定

1. 平台字符串：Windows → `win32`，macOS → `darwin`，其余 → `linux`（与 `manifest.rs`
   `PlatformSpec::matches_current` 一致）。
2. 插件后端：`efto.platform` 读 `globalThis.__PLATFORM__`（宿主注入）；
   `isWindows()`/`isMacOS()`/`isLinux()` 按 `efto.platform` 判定。
3. 插件 UI 页面：宿主创建窗口时在 `PLUGIN_SDK` 之前注入 `globalThis.__EFTO_PLATFORM__`；
   SDK 读取它，并提供与后端同名的三个判定方法。
4. `engine.rs` 环境常量（`__PLUGIN_ROOT__` / `__PLUGIN_ID__` / `__HOST_VERSION__` /
   `__LOCALE__` / `__THEME__` / `__PLATFORM__`）在 `PRELUDE` 求值之前注入。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 未注入 `__PLATFORM__`（单测/降级） | 回退 `win32`，不抛错 |
| 插件在非 Windows 平台调用 | 得到真实平台值；依赖平台分支的插件行为按 `efto.platform` 分流 |
| `efto.d.ts` 类型 | `platform` 为 `'win32' \| 'darwin' \| 'linux'`，三个判定方法在 UI SDK 同样可用 |

## 涉及文件

- `crates/jsrt/src/prelude.rs`（`platform` / `isWindows` / `isMacOS` / `isLinux` 改读全局常量）
- `crates/jsrt/src/engine.rs`（先注入环境常量再 `eval` 垫片；补 `__PLATFORM__`）
- `crates/app/assets/plugin-sdk.js`（`platform` 读 `__EFTO_PLATFORM__`；补三个判定方法）
- `crates/app/src/windows.rs`（`open_plugin_ui` 注入平台常量；SDK 守卫测试）
- `plugin-sdk/efto.d.ts`（`platform` 联合类型与注释）
- `docs/plugin-development.md`（环境 API 表补平台取值与 UI 可用性）
- `docs/macos-parity-todo.md`（补一行：插件平台 API 修复）
- `docs/verification.md`（macOS 实测记录）

## 验收标准

1. macOS 上插件后端打印 `platform=darwin win=false mac=true linux=false`，`version` 为宿主版本
   （CLI `efto-cli version` 同值）、`locale` 与设置解析一致。
2. `cargo test -p efto-jsrt` 新增用例：插件入口里读取 `efto.platform` / 三个判定 / `efto.version`，
   断言与当前编译平台一致。
3. `crates/app/src/windows.rs` 测试断言 `PLUGIN_SDK` 含 `isMacOS` 且初始化脚本包含
   `__EFTO_PLATFORM__` 与当前平台值。
4. `node --check crates/app/assets/plugin-sdk.js` 通过；`cargo test --workspace` 全绿。
5. `plugin-sdk/efto.d.ts` 与 `docs/plugin-development.md` 已同步。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | macOS 实测（2026-12-18，debug 构建）：`efo-cli plugin-run probe-platform probe-platform x --json` 输出 `PROBE version=0.1.4 locale=zh-CN platform=darwin win=false mac=true linux=false`；`efo-cli version` 为 `efo-cli 0.1.4`，版本一致 | 2026-12-18 macOS 实跑 |
| 2 | `bash scripts/cargo.sh "test -p efto-jsrt"` → 49 passed；新增 `runtime::tests::efto_platform_version_and_locale_match_host`，断言 `platform == engine::platform_os()`、三个判定一致、`version == 9.8.7`、`locale == en-US` | 2026-12-18 macOS 实跑 |
| 3 | `cargo test -p efto-app windows::tests::sdk_contains_expected_surface` 通过（新增断言 `__EFTO_PLATFORM__`、`isWindows/isMacOS/isLinux: function`、平台脚本含当前平台值） | 2026-12-18 macOS 实跑 |
| 4 | `node --check crates/app/assets/plugin-sdk.js` 通过；`bash scripts/cargo.sh "test --workspace"` 全绿（app 180 / core 272 / jsrt 49） | 2026-12-18 macOS 实跑 |
| 5 | `plugin-sdk/efto.d.ts` 的 `platform` 改为 `'win32' | 'darwin' | 'linux'` 并补三个方法注释；`docs/plugin-development.md` 环境 API 行补平台取值与 main/UI 可用性；`docs/macos-parity-todo.md` 新增一行 | 2026-12-18 macOS 实跑 |

## 开放问题

（无）

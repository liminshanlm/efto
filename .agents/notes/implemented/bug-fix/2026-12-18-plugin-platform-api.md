# 插件平台 API 跟随宿主平台 + 环境常量注入顺序修复

- **Date**: 2026-12-18
- **Status**: done
- **相关**: `docs/specs/2026-12-18-plugin-platform-api.md`、`crates/jsrt/src/prelude.rs`、
  `crates/jsrt/src/engine.rs`、`crates/app/assets/plugin-sdk.js`、`crates/app/src/windows.rs`

## 背景

`docs/macos-parity-todo.md` 收尾时顺带发现：插件 API 的 `efto.platform` 与
`isWindows()/isMacOS()/isLinux()` 写死为 Windows（垫片 `prelude.rs` 与 UI SDK
`plugin-sdk.js` 都是），且引擎先 eval 垫片后注入 `__HOST_VERSION__/__LOCALE__/__THEME__`，
导致插件里 `efto.version` 恒 `0.1.0`、`efto.locale` 恒 `zh-CN`。这是既有缺陷，不属于
同步清单原 23 行，单开 spec 处理。

## 改动

- `crates/jsrt/src/engine.rs`：先注入环境常量（新增 `__PLATFORM__`，来自新函数
  `platform_os()`：win32 / darwin / linux），再 eval `PRELUDE`。
- `crates/jsrt/src/prelude.rs`：`platform` 读 `globalThis.__PLATFORM__`（缺省 `win32`），
  `isWindows/isMacOS/isLinux` 按 `efto.platform` 判定。
- `crates/app/assets/plugin-sdk.js`：`platform` 读 `globalThis.__EFTO_PLATFORM__`（缺省 `win32`），
  补齐 `isWindows/isMacOS/isLinux`（原 UI SDK 缺这三个方法）。
- `crates/app/src/windows.rs`：`open_plugin_ui` 在 `PLUGIN_SDK` 之前注入
  `plugin_platform_script()`（`globalThis.__EFTO_PLATFORM__="darwin"`），守卫测试补断言。
- `plugin-sdk/efto.d.ts`：`platform` 联合类型 `'win32' | 'darwin' | 'linux'`；三方法补注释。
- `docs/plugin-development.md`、`docs/macos-parity-todo.md`（新增一行）、`docs/verification.md`。

## 验证

- `cargo test -p efto-jsrt` 49 passed（新增 `efto_platform_version_and_locale_match_host`）；
  `cargo test -p efto-app windows::tests::sdk_contains_expected_surface` 通过。
- `node --check crates/app/assets/plugin-sdk.js` 通过。
- macOS 实测 CLI `plugin-run probe-platform`：
  `PROBE version=0.1.4 locale=zh-CN platform=darwin win=false mac=true linux=false`，
  与 `efto-cli version`（0.1.4）一致。

## 未验证

- 插件 UI 页面（真实窗口）里 `window.efto.platform` 与三个判定的目测。

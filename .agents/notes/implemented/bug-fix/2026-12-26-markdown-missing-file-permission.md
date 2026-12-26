# markdown 插件读取失败：清单漏声明 file 权限

- **Date**: 2026-12-26
- **Status**: done
- **相关**: docs/specs/2026-12-26-plugin-grants.md、docs/official-plugins.md、plugins/markdown/efto-plugin.json、crates/app/src/fileapi.rs

## 现象

打开 Markdown 插件后读取文件（打开 / 拖入文件、自动重载、导出）弹红色提示：

「读取失败：插件未在清单 permissions 里声明权限 file（读写插件目录之外的文件（仅用户挑选或拖入的路径）），请求已拒绝」

## 根因

`plugins/markdown/efto-plugin.json` 的 `permissions` 只写了 `["clipboard"]`（当时按 2026-12-26
plugin-grants 补齐时只看到 `host.copyText`）。但该插件的 UI（`plugins/markdown/ui.js`）还用到了
`host.file.read`（941/944/974/988/992 行）、`host.file.write`（1029/1041 行）、`host.file.saveAs`
（1070/1076/1186/1190 行）和 `host.openExternal`（1571 行）——这些在 `permission_for` 里全部归
`file` 权限。权限边界落地后 `plugin_file_read` 等命令先过 `check_permission`，于是所有文件操作被拒；
错误由 `ui.js` 的 `loadPath` 捕获后 toast「读取失败：…」。

## 做法

- `plugins/markdown/efto-plugin.json`：`permissions` 改为 `["clipboard", "file"]`。
- `docs/official-plugins.md`：同步 markdown 的最小权限与 `plugin-grant` 示例。
- 用户目录 `~/.efto/plugins/markdown` 与仓库 `plugins/markdown` 是同一批文件的硬链接，
  改清单后摘要变化，旧授权失效；已按新摘要执行
  `efto-cli plugin-grant markdown --permissions clipboard,file` 重新批准。

## 验证

- `efto-cli plugin-check plugins/markdown --json` → `{"ok":true,"problems":[]}`。
- `efto-cli plugin-run markdown md hello --json` → `ok:true`，`[ui→page:seed] {"text":"hello"}`。
- `efto-cli plugin-grant --json` → `markdown` 的 `declared` / `granted` 均为 `["file","clipboard"]`，
  `pending_review:false`。
- `node plugins/markdown/tests/run-all.js` → 4/4 个测试文件通过（35+34+31+69 项）。
- `node --check plugins/markdown/ui.js` → 0。
- 未验证：运行中的 efto 是 release 构建（21:04 启动），授权表只在宿主启动时载入，
  需重启 efto 后在真实 GUI 里打开 / 拖入 md 文件确认不再报错。

## 判据

插件的 `permissions` 必须覆盖它实际调用的全部受控能力：`host.file.*` / `host.openExternal`
都要 `file`；只补 `clipboard` 会让文件读写整条链路被拒。改清单或插件内容都会改变内容摘要，
旧授权不继承，必须重新 `plugin-grant` 或到 设置 → 插件 确认。

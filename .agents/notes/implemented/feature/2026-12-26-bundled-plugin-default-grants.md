# 随附插件默认开放其声明的权限

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-bundled-plugin-default-grants.md`、`docs/specs/2026-12-26-plugin-grants.md`、`docs/architecture.md`

## 用户原话

> efto一起附带的插件全部默认都开放权限，不要用户手动设置

## 为什么这么改

权限边界落地后，随 efto 一起分发的插件（`plugins/` 里的 13 个）首次用受控能力前都要在
设置 → 插件 里逐个勾选确认。这些插件与宿主同版本发布、由项目自己维护，用户没有可判断的信息，
确认动作只是摩擦。用户确认的口径（两问都选了推荐项）：

1. 判定 = **按插件 id** 命中随附插件集合（不做根目录判定）；
2. **可撤销**，撤销后保持撤销直到重新确认。

## 实现要点

- `PluginRegistry::bundled_plugin_ids()`（`core/src/plugins/registry.rs`）：扫
  `Settings::bundled_plugin_dir()`，只读清单 `name` 归一成小写集合；内置目录不存在返回空。
  缓存于 `AppData.bundled_ids` 与 `CliHost.bundled`（`Once` 式懒加载）。
- `GrantsFile::verdict_with_default(plugin, digest, declared, perm, default_open)`：
  先看声明（`Undeclared` 永远优先），再看当前摘要记录；**没有记录**时 `default_open`
  且未撤销 → `Allowed`。原 `verdict` 委托成 `default_open=false`，第三方插件口径不变。
- `GrantsFile.revoked: Vec<String>` + `is_revoked`：撤销必须压过默认开放，所以撤销单独记
  一份标记（跨内容摘要保持），`approve` 时清掉。`revoke()` 现在删授权记录 + 写标记，
  返回 `had_record || newly_revoked`（重复撤销仍返回 true，与 verify.ps1 的幂等断言兼容）。
- `GrantsFile::effective_granted(...)`：展示口径（匹配记录 → 随附默认开放 → 空），
  GUI 与 CLI 列表都用它，避免「判定放行但列表显示未授权」。
- 判定调用点全部传 `default_open`：`host.rs::permission_verdict`（新增第 7 个参数）、
  `TauriHost::check_permission`、`CliHost::check_permission`、`actions::recheck`、
  `workflow::check_step_permission`。
- `PluginGrantsView` 新增 `default_granted` / `revoked`；待审顺序改为
  旧插件 → 已撤销 → 随附默认开放（非待审）→ 摘要过期 → 未确认。
  CLI `plugin-grant` 列表同步输出这两个字段，文本模式加「已撤销」「随附默认开放」。
- 设置页 `grantsBlock`：随附插件显示「默认开放」标签与说明，仍给「撤销授权」按钮。
  词典新增 `settings.plugins.grantDefaultOpen` / `grantDefaultOpenTag`（两份一致）。
- `plugins/dev-tools/efto-plugin.json`：`permissions` 由 `[]` 改为
  `["clipboard", "file"]` —— 默认开放救不了 `Undeclared`，而它调了 `copyText` /
  `pasteText` / `openExternal`。

## 踩到的坑

- **自检发现的两个单测直接变红**：`workflow::tests::two_step_workflow_runs_and_survives_a_reload`
  与 `unauthorized_run_stops_at_the_first_checked_step` 原本断言「workflows 插件没授权 →
  第一步就停」。默认开放后 workflows 就在随附目录里，于是跑通了。修法：测试里显式
  `set_bundled_ids_for_test(&["workflows"])` 并清掉内存授权记录来模拟「随附 + 无记录」，
  「撤权路径」测试再 `plugin_grants.lock().revoke("workflows")` —— 顺带证明撤销压过默认开放。
  注意尾巴：`AppData::new` 在单测进程里探不到内置目录（exe 不在安装布局里），
  所以必须显式注入随附集合，不能依赖环境。
- `GrantsFile` 加了 `revoked` 字段：`#[serde(default)]` + `skip_serializing_if = "Vec::is_empty"`，
  旧的 `plugin-grants.json` 读回不受影响，空标记也不写盘。
- 验证脚本的 `EFTO_PLUGIN_DIRS` 顺序：为了命中随附判定，夹具用**随附插件 id**
  （`text-beautify`），但夹具在主目录列表最前面——`plugin-run` 用的是夹具那份（内容摘要不同），
  判定只看 id，所以默认开放生效。夹具放在 `verify.ps1` 的既有夹具目录之外单独建目录，
  并在块末尾恢复 `EFTO_PLUGIN_DIRS`。

## 验证

- `cargo test --workspace`：app 212 passed / core 401 / jsrt 60，0 failed（1 ignored）。
  新增单测：`bundled_default_open_yields_to_revoke_and_stays_off_after_content_change`、
  `bundled_plugin_is_open_by_default_and_stays_revoked`。
- `scripts/verify.ps1`：`bundled plugin default grants` 6 条全 OK；存量 `plugin capability
  grants` 6 条仍全 OK（第三方夹具口径未变）。整份脚本 `ALL CHECKS PASSED` ——
  顺带修掉 `ReadOut` 与另外两处输出读取缺 `-Encoding UTF8` 的既有 bug（Windows PowerShell 5.1
  按 GBK 解码 UTF-8 中文输出，把后面的 ASCII `enum` 吞掉，导致「enum was not rejected with a
  file location」误报）；脚本仍是纯 ASCII（0 个非 ASCII 字节）。
- 手工 CLI：清掉 `markdown` / `translate` 记录后 `plugin-run` 均 `ok:true`；
  `plugin-grant markdown --revoke` 后新进程 `copyText` 收到「权限 clipboard 尚未授权」，
  `--permissions clipboard` 后恢复。用户 `plugin-grants.json` 始终备份/还原（11 条不变）。
- 静态：`check-i18n` 728 keys、`check-frontend` 通过。
- 未验证：GUI 设置页目视（需重启 efto）、macOS 侧（清单登记「待同步」）。

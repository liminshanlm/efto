# 插件脚手架与开发模式（第 13 项）

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `docs/specs/2026-12-26-plugin-devtools.md`、`docs/architecture.md`（插件脚手架与开发模式）、`docs/plugin-development.md`（从零开始一个插件）

## 做了什么

- `crates/core/src/plugins/scaffold.rs`（新建）：`plugin_name_from_dir`（归一化成安全插件名，保留中文）、
  `scaffold_files`（清单 / main.ts / README / efto.d.ts）、`ensure_empty_target`（非空目录拒绝、
  一个字节不改）、`write_scaffold`。4 个单测。
- `crates/app/src/cli.rs`：`plugin-init` / `plugin-check` / `plugin-dev` 三个子命令，
  `logo_png_bytes`（纯 Rust 最小 PNG 编码器：stored deflate + CRC32 + adler32），
  `dir_fingerprint`（路径 + mtime 毫秒 + 长度，跳过隐藏项与 node_modules）。
  `USAGE` / `capabilities` 同步。3 个单测。
- `scripts/verify.ps1`：新增 6 条 plugin-init/check/dev 检查块（含先清理 `dev-plugin` 目录）。
- 文档：architecture 新章节、plugin-development「从零开始一个插件」、help 中英文 CLI 段、
  verification / parity / todo。

## 坑

- 最小 PNG 编码器把 `IHDR` 的宽高写成了 `usize::to_be_bytes()`（8 字节，64 位机器上）→ 测试
  `logo_png_is_a_well_formed_image` 直接抓到 `width=0`。改为 `u32` 后 `System.Drawing` 可正常解码
  （64×64 / Format32bppArgb / 四角 A=0 / 中心 A=255）。
- `descriptor` 既被 `if let Ok(d) = &descriptor` 借用又被 `else if let Err(e) = descriptor` 移动 →
  编译错「use of partially moved value」。改成 `else if let Err(e) = &descriptor`。
- `--wait-ms` 起初被当成「只跑自定的轮数」，节拍依赖轮询次数不好断言。改成**截止时间**
  （`Instant::now() + ms`），循环里到点退出 —— 语义清晰、可预测。
- `cli.rs` 里 `crate::settings_snapshot` 不存在（我臆造的辅助函数），直接用传入的 `settings`。
- `verify.ps1` 的 `target/verify-tmp` 跨运行保留：上一次生成的 `dev-plugin` 让本次 `plugin-init`
  因非空目录失败（`1 CHECK(S) FAILED`）。加了一行先 `Remove-Item -Recurse -Force` 清理。
- `descriptor` 的 `problems` 之外的“没有后端入口”在 `plugin-dev` 里也要判 —— 否则没有 main 的
  目录会被当成“校验通过”去 `start`。

## 验证

- `cargo test -p efto-core scaffold`：4 passed；`cargo test -p efto-app --lib cli`：16 passed。
- `cargo test --workspace`：app 177 / core 343 / jsrt 60，0 failed。
- 实跑 `plugin-init` / `plugin-check` / `plugin-run` / `plugin-dev`（含 enum 报错与修复、
  两次保存只有 1 个实例、退出后进程数 0）。
- `scripts/verify.ps1`：ALL CHECKS PASSED。

## 未验证

- 真实 GUI 下的插件开发体验（终端日志是本轮唯一通道；图形调试面板按 spec 开放问题后置）。
- macOS 未复跑。

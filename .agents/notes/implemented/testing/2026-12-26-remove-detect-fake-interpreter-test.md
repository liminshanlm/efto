# 移除会拉起假解释器的 PATH 探测测试

- **Date**: 2026-12-26
- **Status**: done
- **相关**: `crates/core/src/exec.rs`、`docs/verification.md`（2026-11-22 运行时自动探测）、`docs/macos-parity-todo.md`、`.agents/notes/implemented/feature/2026-11-22-runtime-path-autodetect.md`

## 现象

Windows 上跑 `cargo test` 时弹出系统对话框「不支持的 16 位应用程序」：
`...\Temp\efto-detect-<pid>\node.exe 无法启动或运行`。

## 根因

`exec::tests::detect_skips_dirs_without_a_working_interpreter` 在临时目录写入内容为
`not an interpreter` 的假 `node.exe`，再调 `detect_in_dirs` → `probe_interpreter` →
`Command::new` 真的去启动它。Windows 对无 PE 头的可执行文件直接弹「16 位应用程序」对话框，
测试进程被挂住直到人工点掉。断言本身只用 `Option == None` 验证，代价是每次跑测试都弹窗。

## 改动

- 删除 `crates/core/src/exec.rs` 的 `detect_skips_dirs_without_a_working_interpreter`；
  被测逻辑 `detect_in_dirs` / `probe_interpreter` 保持原样。
- `docs/verification.md` 该条改为「已移除」记录并指向替代覆盖：
  `probe_interpreter_rejects_empty_and_missing`（空串 / 不存在路径仍由 `BadInterpreter` 兜住）。
- `docs/macos-parity-todo.md` 该行验证命令去掉被删测试名。

## 验证

- `scripts/cargo.ps1 -Cmd "test -p efto-core exec"`：25 passed，0 failed，无弹窗。
- 未做：PATH 里真实占位解释器（如 WindowsApps `python.exe`）的端到端跳过行为不再有自动测试，
  只能由 `probe_interpreter` 的退出码判据与手测覆盖。

# macOS CI 的翻译空输入检查对齐专用窗口契约

- **Date**: 2026-12-27
- **Status**: done
- **相关**: `scripts/verify.sh`、`scripts/verify.ps1`、`docs/specs/2026-12-27-translate-workspace.md`、`docs/verification.md`、Release run `52062903960`、CI run `52062864109`

## 根因与改动

- 发布提交 `fc26c36` 的 GitHub CI run `52062864109`：Windows gate 成功，macOS 单测通过（app 258、core 406、jsrt 60），但 `verify` 的 `plugin-run: translate with empty payload` 失败，报 `FAIL: expected the inline 'input text' hint`。日志中实际输出是 `[ui→page:translation]`，含 `busy:false`、`error:""`、`result:""`、九种 `languages`；翻译从未发送模型请求。
- Windows 的 `scripts/verify.ps1` 已随统一翻译窗口更新为检查 `page:translation` 和 `languages`；macOS 的 `scripts/verify.sh` 还 grep 旧的 `hello world`。这是 c9cc61e 旧断言与新规格 `2026-12-27-translate-workspace.md` 不一致，不是本机已通过的翻译插件回归或 Release 构建失败。
- 只把 `scripts/verify.sh` 的该检查、注释和提示文案与 Windows 端对齐：仍检查退出码 0，并 grep `page:translation` 与 `languages`；不把 `find_text || true` 的失败态变成通过，不改翻译实现、不弱化其他检查。

## 验证与边界

- Git for Windows 的 GNU bash 5.2.26：`bash -n scripts/verify.sh` 退出 0。文件保持 LF 与可执行位，diff 仅本段注释、判定与两条提示。
- 新判定中的两个标记能在本机 `verify-final.log` 的真实 `efto-cli plugin-run translate fy` 输出中命中，且该命令在该日志中退出 0。此为谓词和真实输出的交叉核对，不冒充 macOS 实跑。
- `v0.1.5` 标签固定于 `fc26c36`，Release 不重发、不移动 tag。修正以 `a763eab` 单独进 `main`，其 [CI run 52064986859](https://github.com/liminshanlm/efto/actions/runs/52064986859) 最终 `completed/success`：GitHub macOS 与 Windows gate 作业均 `completed/success`，远端 macOS 复验通过；已写入 `docs/verification.md`。旧 CI 红灯保留为历史事实；macOS 人工功能验收不在该自动检查范围内。

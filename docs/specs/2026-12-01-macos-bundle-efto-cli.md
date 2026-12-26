# macOS 打包随带 efto-cli

- **Date**: 2026-12-01
- **Status**: done
- **优先级**: P2
- **相关**: `docs/specs/2026-12-01-gui-subsystem-split-cli-exe.md`（非目标与开放问题 3 明确"本次不动 `.app` 产物形态"）、`docs/macos-parity-todo.md`（拆分行的待办 ②③）、`scripts/release.sh`

## 背景与问题

拆分 spec 把脚本通道拆成了 `efto-cli`，mac 侧只登记未改，待办 ②③ 假设
「`.app` 只收 `efto`，CLI 需要 externalBin 机制才能随包」。实现时对照构建发现
该前提**不成立**：tauri v2 的 macOS bundler 会原生构建并复制 app crate 的全部
`[[bin]]` 目标到 `Contents/MacOS`（bundler `get_binaries()` 本就按 `Cargo.toml`
扫 `[[bin]]`，属设计行为），因此零配置下 `efto.app` 已含 `efto-cli`。
按此结论，原方案的 externalBin / sidecar 暂存 / `tauri.macos.conf.json` /
release.yml 专项步骤全部多余，已回滚；本 spec 记录修正后的事实与验收证据，
钉住该行为，防止后续误改。

## 目标与非目标

目标：

1. `scripts/release.sh` / release CI 产出的 `efto.app` 内含 `Contents/MacOS/efto-cli`，
   可执行、与主程序同一签名身份，dmg 自然带上。
2. Windows 侧产物、CI 与共享 `tauri.conf.json` 不受任何影响。
3. 零配置：干净 clone 不需要任何暂存文件或平台专属配置即可编出含 CLI 的包。

非目标（本次不做）：

- 不做 PATH 安装、symlink 或 shell 集成引导；help 文档只给 `.app` 内绝对路径示例。
- 不改 CLI 的子命令、退出码、输出格式（拆分 spec 行为约定不变）。
- 不做公证（notarization）——与现状一致。
- 不动共享 `crates/app/tauri.conf.json` 的 bundle 段，不引入 `bundle.externalBin`。

## 行为约定

1. CLI 进包走 tauri 原生打包行为：`tauri build` 构建 app crate 的全部 `[[bin]]`
   （`efto`、`efto-cli`）并复制到 `Contents/MacOS/`（无 target-triple 后缀），
   不需要 `externalBin` 或任何配置。
2. release 路径（`scripts/release.sh`、release CI mac job）**不含** CLI 专项步骤：
   `tauri build` 一步产出即含 CLI。曾按 externalBin 方案实现过一版
   （编 CLI → 暂存 triple 后缀 → 生成 `tauri.macos.conf.json` → build → 清理），
   对照构建证明多余后整体回滚。
3. 用户调用形态：`/Applications/efto.app/Contents/MacOS/efto-cli <子命令>`，
   参数直接是子命令、不带 `cli` 前缀（沿用拆分 spec 约定 2/4）。
4. `.app` 内 `efto` 与 `efto-cli` 共存；`efto` 主程序行为不变。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 干净 clone 直接 `cargo build` / `tauri dev` / `tauri build` | 无暂存物、无平台专属配置要求，正常编译打包 |
| 后续给 app crate 新增 `[[bin]]` | 会被一并打进 `.app`（bundler 扫全部 `[[bin]]`），新增 bin 前需知晓 |
| 某 `[[bin]]` 带 `required-features` 且未构建 | bundler 找不到产物会打包失败（tauri 已知行为，tauri-apps/tauri#15325）；`efto-cli` 无 features 约束，不受影响 |
| 用户双击 `.app` 里的 efto-cli | macOS 正常拉起终端执行（平台默认行为），不特判 |
| 旧版 dmg（≤0.1.3）无 CLI | 预期，不做运行时兜底 |
| Intel mac | 本次仍只支持 arm64（与现有 release 一致） |

## 涉及文件

- `scripts/release.sh`（唯一改动是修 bash 3.2 空数组 `SIGN_ARGS[*]` unbound 的既有 bug；
  无 CLI 打包逻辑）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（CLI 获取与调用路径）
- `docs/verification.md`、`docs/macos-parity-todo.md`（拆分行 → 已同步 + 提交 hash）
- 明确零改动：`crates/app/tauri.conf.json`、`.github/workflows/release.yml`、`.gitignore`

## 验收标准

1. 本地 `scripts/release.sh` 产出的 `efto.app` 内 `Contents/MacOS/efto-cli` 存在，
   `efto-cli version` 输出 `efto-cli <ver>`、退出码 0。
2. `codesign --verify --deep --strict efto.app` 通过，且 `codesign -dv` 显示
   `efto-cli` 与主程序同一签名身份（efto-dev 或 adhoc）。
3. dmg 挂载后 `.app` 内含 `efto-cli`。
4. `git diff` 对 `crates/app/tauri.conf.json`、`.github/workflows/release.yml`、
   `.gitignore` 均为空（机制回滚彻底）；Windows 侧发版流程不受影响。
5. 干净工作区（无 `crates/app/binaries/`、无 `tauri.macos.conf.json`）下
   `tauri build` 产物 `.app` 仍含 `efto-cli`（零配置原生行为的直接证据）。
6. `scripts/release.sh` 对 efto-cli 无任何专项逻辑（diff 仅含空数组修复）。
7. `scripts/verify.sh` 仍 `ALL CHECKS PASSED`（其 CLI 来源是 `target/debug`，不受影响）。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | `scripts/release.sh` 产出的 `.app` 内 `Contents/MacOS/efto-cli` 存在，`efto-cli version` 输出 `efto-cli <ver>`、退出码 0 | 2026-12-01 `scripts/release.sh`（efto-dev 身份）产出 `target/release/bundle/macos/efto.app`，`Contents/MacOS/` 含 `efto` + `efto-cli`，实跑 `efto-cli version` → `efto-cli 0.1.3`、exit 0 |
| 2 | `codesign --verify --deep --strict efto.app` 通过，且两二进制同一签名身份 | 2026-12-01 `codesign --verify --deep --strict efto.app` → `valid on disk` / `satisfies its Designated Requirement`（exit 0）；`codesign -dvvv` 两二进制均 `Authority=efto-dev`、`Signed Time=Dec 1, 2026 22:37:48` 同批签名。adhoc 身份下主程序 strict 失败是 tauri patching 既有问题（开放问题 1），efto-dev 身份下不复现 |
| 3 | dmg 挂载后 `.app` 内含 `efto-cli` | 2026-12-01 `hdiutil attach` 挂载 `target/release/bundle/dmg/efto_0.1.3_aarch64.dmg`（dmg 内嵌 license，`yes \|` 接受后挂载）→ `efto.app/Contents/MacOS/` 含两二进制，包内 CLI 实跑 `version` exit 0、`--deep --strict` verify=0，detach 成功 |
| 4 | `git diff` 对 `crates/app/tauri.conf.json`、`.github/workflows/release.yml`、`.gitignore` 均为空 | 2026-12-01 回滚后实测三文件 `git diff` 均为空 |
| 5 | 干净工作区（无 `binaries/`、无 `tauri.macos.conf.json`）`tauri build` 产物仍含 `efto-cli` | 2026-12-01 本机三次对照构建：① externalBin 方案包 ② 移除配置包 ③ 彻底干净包（无配置、无 `binaries/`），三者 `Contents/MacOS/` 均含 `efto-cli` 且与 `target/release/efto-cli` 字节一致（`cmp` 通过）；tauri 自身 cargo 在对照构建中重编了两个 bin（mtime 21:47 证明 tauri build 构建全部 `[[bin]]`） |
| 6 | `scripts/release.sh` 对 efto-cli 无任何专项逻辑 | 2026-12-01 `git diff scripts/release.sh` 仅剩 bash 3.2 空数组条件展开两行 |
| 7 | `scripts/verify.sh` 仍 `ALL CHECKS PASSED` | 2026-12-01 本机实跑 `scripts/verify.sh` → `ALL CHECKS PASSED`（拆分改动的 mac 实跑证据）；全部改动收尾后复跑一次，见最终记录 |

## 开放问题

| # | 问题 | 默认方案 | 理由 |
| --- | --- | --- | --- |
| 1 | 签名是否自动覆盖 `Contents/MacOS/efto-cli`；adhoc 下主程序 `codesign --verify --strict` 报 `code has no resources but signature indicates they must be present`（tauri 把主程序 patch 成 bundle 格式后 adhoc 重签的既有问题，干净对照包同样失败，与本次改动无关） | 用 `scripts/sign-dev.sh` 建 `efto-dev` 身份实测验收 2；不过则按 adhoc 现状记录并修订验收措辞 | 不猜，实测定 |
| 2 | 已发布 v0.1.3 dmg 是否实际含 CLI（按同一 bundler 行为推断含） | 不实物核对历史产物；以本机零配置包为验收证据 | 历史产物不可改，核对无行动价值 |
| 3 | help 文档给哪种调用示例 | 只写 `.app` 内绝对路径 + 提示可自行加 alias，不做安装引导 | 最小改动 |

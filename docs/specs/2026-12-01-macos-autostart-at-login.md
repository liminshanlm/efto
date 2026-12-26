# macOS 开机启动（LaunchAgent）

- **Date**: 2026-12-01
- **Status**: done
- **优先级**: P2
- **相关**: `docs/specs/2026-11-30-autostart-at-login.md`（Windows 实现与语义基准）、`crates/core/src/autostart.rs`、`docs/macos-parity-todo.md`（开机启动行）

## 背景与问题

efto 依赖托盘常驻 + 全局热键唤起，Windows 侧已有「开机启动」开关（HKCU `Run` 值）。
mac 侧 `available()` 恒为假，`platform_info.features.autostart` 为 `false`，设置页整行
不渲染：mac 开机后必须手动启动 efto，热键不可用，容易误判成启动器坏了。
同步清单要求 mac 侧另开 spec 定方案（LaunchAgent vs SMAppService）。

## 目标与非目标

目标：

1. mac 上设置 → 常规 → 启动器出现「开机启动」，语义与 Windows 一致：拨动即写、
   失败回滚 + toast、只动自己的配置、启动时校准路径、未开启不替用户打开。
2. 实现留在 `core/src/autostart.rs` 的非 Windows 分支，不引入新依赖，可单元测试。

非目标（本次不做）：

- 不调 `launchctl`：写完 plist 下次登录生效，与 Windows `Run` 值语义一致（开放问题 3）。
- 不用 SMAppService（对比见开放问题 1）。
- 不做 App Translocation（DMG 内直接运行）特判（开放问题 2）。
- 不动 Windows 实现：前端按 `features.autostart` 显隐的逻辑已通用，无需改动。
  例外：`settings.autostart.desc` 文案写死了「登录 Windows 后自动运行」，mac 上显示错误，
  本次改为平台中立措辞（`frontend/locales/*`、`settings.html` 默认值、`settings.js` 兜底值）——
  实现中发现 spec 原文「前端与 i18n 已通用」与事实不符，先修订本 spec 再改代码。
- 不做卸载钩子（plist 残留问题与 Windows `Run` 值残留同级）。

## 行为约定

1. 能力判定：`available()` 在 mac 为真当且仅当 `~/Library/LaunchAgents` 目录存在；
   可用性与写入失败分开——目录在但不可写时 `set` 明确报错（前端回滚 + toast），
   不把 `available()` 兜底成假。Windows 保持 `cfg!(windows)` 不变。
2. 状态事实唯一：`~/Library/LaunchAgents/app.efto.launcher.plist` 存在 = 已开启；
   `state()` 读该文件 `ProgramArguments[0]` 作为 `command`。不引入第二份事实
   （不写 `settings.json`）。
3. plist 内容：`Label = app.efto.launcher`、`ProgramArguments = [当前 efto 可执行文件
   绝对路径]`、`RunAtLoad = true`；文件名与 Label 同名。
4. `set_command` 写 plist（临时文件 + rename 原子替换）；`clear` 删文件，不存在按成功
   （幂等）。两者都只碰自己的文件。
5. `command_line(exe)` 在 mac 返回不带引号的裸路径（`ProgramArguments` 是数组，
   空格无需引号）；Windows 保持带引号的原行为。
6. `lib.rs` setup 阶段复用现有 `autostart::sync(当前 exe)`：已开启但路径不同 → 改写；
   未开启 → 什么都不做。不加平台分支。
7. plist 解析失败（用户手改坏、非 XML、缺键）按未开启处理：`state()` 返回
   `enabled = false`，不 panic、不报错渲染；下次 `set` 整文件覆盖。
8. 不调用 `launchctl`：登录时 launchd 自动加载 `~/Library/LaunchAgents`。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| plist 不存在 | `enabled = false`，设置页开关为关 |
| 打开开关 | plist 生成，`ProgramArguments[0]` = 当前运行的 efto 可执行文件绝对路径 |
| 关闭开关 | plist 删除；重复关闭幂等成功 |
| 未开启时启动 app | `sync` 不创建 plist（不替用户打开） |
| 开启后 .app 换位置再启动 | `sync` 改写路径，状态保持开 |
| 目录只读 / 沙箱拒绝写 | `set` 返回 Err → 前端回滚 + toast（现有链路） |
| 从 DMG / Translocation 路径开启 | 写入该路径；下次真实启动 `sync` 校准（与 Windows 便携目录同级问题） |
| 用户把 plist 改坏 | 按未开启渲染，不报错；下次开覆盖 |
| 卸载 app 后 plist 残留 | 登录时 launchd 指向不存在路径，静默失败不弹窗 |

## 涉及文件

- `crates/core/src/autostart.rs`（mac 分支：plist 读/写/删，内部按路径参数化便于测试；
  `available_matches_platform` 测试断言需从 `cfg!(windows)` 改为
  `cfg!(any(windows, target_os = "macos"))`）
- `crates/app/src/commands.rs`（`platform_info_is_consistent_with_this_platform` 断言同步改）
- `frontend/locales/zh-CN.json` / `en-US.json`、`frontend/settings.html`、`frontend/settings.js`
  （`settings.autostart.desc` 去掉写死的「Windows」，平台中立措辞）
- `docs/help.zh-CN.md` / `docs/help.en-US.md`（去掉「仅 Windows」，补 mac 落点与生效时点）
- `docs/architecture.md` §开机启动（补 mac 机制）
- `docs/macos-parity-todo.md`（开机启动行 → 已同步 + 提交 hash）
- `docs/verification.md`（补 mac 验证记录）
- `.agents/notes/`（feature note）

## 验收标准

1. mac 上 `platform_info.features.autostart` 为 `true`，设置页出现「开机启动」开关。
2. 打开开关 → `~/Library/LaunchAgents/app.efto.launcher.plist` 出现，
   `ProgramArguments[0]` 等于当前 efto 可执行文件绝对路径、`RunAtLoad = true`，
   页面状态 = 开；关闭 → 文件删除；重复关闭幂等。
3. 未开启时启动 app 不创建 plist（`sync` 不替用户打开）。
4. 开启后把 `.app` 换位置再启动 → plist 路径被改写为新路径，状态保持开。
5. Windows 行为不变：`cargo test --workspace` 全绿（autostart 4 项 + `platform_info` 原样）。
6. mac 分支有单元测试：用临时目录做 写 → 读 → 改 → 删 roundtrip + 幂等删除，
   不碰真实 `~/Library/LaunchAgents`。
7. 手测：勾选/取消与 plist 文件比对一致；只读目录场景开关回滚并 toast。

## 验证

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | `cargo test -p efto-app platform_info` 通过（断言 `features.autostart == cfg!(any(windows, target_os = "macos"))`，mac 为 true）；设置页目视待手测 | 2026-12-18 macOS：`platform_info_is_consistent_with_this_platform ... ok` |
| 2 | `cargo test -p efto-core autostart` 的 `mac_plist_roundtrip_and_idempotent_clear` 覆盖写→读→删→幂等删（临时目录，不碰真实 LaunchAgents）；GUI 勾选/取消仍待手测 | 2026-12-18 macOS：`cargo test -p efto-core autostart` 4 passed |
| 3 | 代码走读：`sync` 在 `!cur.enabled` 时直接返回 false，不写配置；本机 `~/Library/LaunchAgents/app.efto.launcher.plist` 不存在（未开启） | 2026-12-18 macOS：`ls` 确认无 plist；`sync` 逻辑见 `crates/core/src/autostart.rs:82-93` |
| 4 | 路径校准走同一份 `sync(exe)`（改写 `ProgramArguments[0]`），plist 写路径在临时目录单测覆盖；换路径启动的 GUI 手测未做 | 见 `mac_plist_roundtrip_and_idempotent_clear` |
| 5 | `bash scripts/cargo.sh "test --workspace"` 通过：efto-app 180、efto-core 272、efto-jsrt 48，0 failed | 2026-12-18 macOS 实跑；`platform_info` 断言已同步改为 `cfg!(any(windows, target_os = "macos"))` |
| 6 | `mac_plist_roundtrip_and_idempotent_clear`、`mac_state_disabled_for_unknown_or_broken_file`、`command_line_is_bare_path`、`available_matches_platform` 全部通过 | 2026-12-18 macOS：`cargo test -p efto-core autostart` 4 passed |
| 7 | 未执行 GUI 手测（勾选/取消、只读目录回滚与 toast）；前端链路沿用 Windows 已验证的 `settings.js` 回滚逻辑 | 待手测 |

## 开放问题

| # | 问题 | 默认方案 | 理由 |
| --- | --- | --- | --- |
| 1 | LaunchAgent plist vs `SMAppService` | **LaunchAgent**：纯文件 I/O、全 macOS 版本可用、可单测、与 Windows 实现同构；SMAppService 要 macOS 13+、app 须在 `/Applications`（dev 下必失败）、需 objc2 绑定、GUI 进程内注册难测 | 语义对齐 Windows Run 值，复杂度最低 |
| 2 | 是否处理 App Translocation | 不处理：靠启动时 `sync` 校准 + 文档提示装到 `/Applications` | 与 Windows 便携目录场景同级，单独需求再做 |
| 3 | 写完是否 `launchctl bootstrap` 让本次登录立即生效 | 不调：与 Windows Run 语义一致（下次登录生效），且 GUI 进程内 `launchctl` 易踩权限坑 | 要做另开需求 |

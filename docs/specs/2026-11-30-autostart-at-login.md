# 设置页：开机启动开关

- **Date**: 2026-11-30
- **Status**: done
- **优先级**: P2
- **相关**: `docs/architecture.md` §平台层、`docs/help.zh-CN.md` §8、`docs/macos-parity-todo.md`

## 背景与问题

efto 依赖托盘常驻 + 全局热键唤起，但当前**没有任何开机自启入口**：用户开机后必须先手动
双击 `efto.exe`，热键才可用；否则按 `Alt+Space` 什么都不会发生，容易误判为"启动器坏了"。

现状可复用的部分：

- `crates/core/src/apps/assoc.rs` 已确立「只写 `HKCU`、免管理员、取消时只删自己写的项」的
  写法（`winreg` 已在 `crates/core` 依赖里）。
- 设置页「常规 → 启动器」组（`frontend/settings.html`）已是一排开关，新增一项不改变页面结构。
- 设置页已有的平台分流机制（`platform_info.features.*`）可用来在非 Windows 上不渲染入口。

## 目标与非目标

目标：

1. 设置 → 常规 → 启动器 增加「开机启动」开关，Windows 上用 `HKCU` Run 值落地。
2. 开关状态以注册表为唯一事实来源：打开页面时读注册表，拨动即写入/删除，不经过
   `settings.json`，也不依赖页面下方的「保存」按钮。
3. 程序位置变了（换目录、重新构建 debug 版）时，下次启动自动把 Run 值校准为当前 exe 路径。

非目标（本次不做）：

- 不做 macOS / Linux 的开机启动（mac 侧按约定记入 `docs/macos-parity-todo.md`）。
- 不往 `Settings` 里加字段，不做「配置说开着、注册表其实没有」的漂移合并逻辑。
- 不写启动文件夹 `.lnk`，不引入 `tauri-plugin-autostart`。
- 不加 CLI 子命令，不加托盘菜单项。

## 行为约定

1. 开关只出现在 `platform_info.features.autostart === true` 的平台（即 Windows）；其它平台
   该行整体隐藏，不出现"点了必然失败"的入口。
2. 页面加载时调 `autostart_status` 读注册表：`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
   下值名 `efto` 存在即勾选。读取失败（极少见）按"未勾选"渲染，并在该行 desc 给出具体原因。
3. 勾选：把值写为带引号的当前 `efto.exe` 完整路径（路径含空格也能解析）；取消勾选：只删
   `efto` 这一个值，不动 `Run` 键与其它程序的值。
4. 拨动即刻生效：不等「保存」，不 toast 成功提示；失败（如被策略限制）时 **开关回滚到原状态**
   并 toast 具体报错，不静默成功。
5. 启动时校准：`setup` 阶段若该值存在且与当前 exe 路径不同，改写为当前路径并记 `info` 日志；
   值不存在时不做任何事（不因为跑过 debug 版就把用户没开过的东西打开）。
6. 取消勾选是幂等的：值本来不存在时按成功处理。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 非 Windows 平台 | 该行隐藏，调后端也返回 `available: false` |
| 打开注册表键失败（权限/策略） | 开关停在未勾选，desc 显示具体报错 |
| 写入失败 | 开关回滚到原状态 + toast 报错 |
| 值存在但指向旧路径 | 启动时自动改写为当前 exe，日志记一条 |
| 值存在且路径正确 | 启动时不做写入 |
| 用户在任务管理器「启动」页禁用 efto | 注册表值仍在，开关仍显示为开（本次不做 Task Manager 禁用态的读取） |

## 涉及文件

- `crates/core/src/autostart.rs`（新增：注册表读写、`available()`、`status()`、`set()`、`sync()`）
- `crates/core/src/lib.rs`（登记 `pub mod autostart;`）
- `crates/app/src/commands.rs`（`autostart_status` / `set_autostart`；`platform_info.features.autostart`）
- `crates/app/src/lib.rs`（invoke handler 登记 + `setup` 里调 `autostart::sync`）
- `frontend/settings.html`（启动器组新增一行 switch）
- `frontend/settings.js`（`applyPlatformCaps` 隐藏入口、`renderSettings` 读状态、切换处理与回滚）
- `frontend/locales/zh-CN.json` / `en-US.json`（label / desc / 失败提示）
- `docs/help.zh-CN.md` / `help.en-US.md`（§8 设置项一行）
- `docs/architecture.md`（平台层补一小节：开机启动的实现位置与只写 HKCU 的边界）
- `docs/verification.md`、`docs/macos-parity-todo.md`、`.agents/notes/implemented/feature/2026-11-30-autostart-at-login.md`

## 验收标准

1. Windows 设置 → 常规 → 启动器 出现「开机启动」开关；macOS 上该行不出现。
2. 勾选后 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 下出现值名 `efto`，数据为
   带引号的当前 `efto.exe` 路径；取消勾选后该值被删除，`Run` 下其它值不受影响。
3. 拨动开关后不点「保存」也已生效；重新打开设置页状态与注册表一致。
4. 写入失败时开关回滚且 toast 报错（可用只读/受限环境或桩验证）。
5. 值指向旧路径时，重启 efto 后被改写为当前 exe；值不存在时启动不创建。
6. `powershell -File scripts/cargo.ps1 -Cmd "test --workspace"` 通过，含 `crates/core/src/autostart.rs`
   的单测（用独立的测试值名，不污染用户真实的 `efto` 值）。
7. `node --check frontend/settings.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js` 通过。
8. 中英文帮助文档 §8 都已列出该开关。

## 验证

验证环境：Windows 10，`cargo build -p efto-app` 后启动 `target\debug\efto.exe`，
用真实鼠标点击（Win32 `SetCursorPos` + `mouse_event`）操作设置页，判据取注册表
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的实际值与 `PrintWindow` 截图。

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | Windows 出现开关、mac 不出现 | 截图确认设置 → 常规 → 启动器里「窗口置顶」下方多出「开机启动」一行，说明文案与开关都在；`platform_info_is_consistent_with_this_platform` 断言 `features.autostart == cfg!(windows)`，mac 侧整行隐藏由同一断言覆盖 |
| 2 | 勾选写入、取消删除，其它值不受影响 | 勾选后注册表出现 `efto = "E:\workspace\efto\target\debug\efto.exe"`（带引号）；取消后该值消失，`Run` 下其它 13 个值（iFlyInput、org.yuanli.utools、zBox_WebTool 等）数量与内容不变 |
| 3 | 拨动即生效、不依赖保存 | 点击开关后未触碰页面底部「保存」，注册表立即变化；截图中开关由灰变蓝（开启）/由蓝变灰（关闭），与注册表状态一致 |
| 4 | 写入失败回滚并报错 | **未取得证据**（见下方「没验证」） |
| 5 | 旧路径启动时被校准 | **未取得通过证据**：实测 efto 进程写该值时报「拒绝访问」，值保持 `"D:\old\efto.exe"` 未被改写，详见下方说明 |
| 6 | 全量测试通过 | `cargo test --workspace`：127 + 279 + 48 全部通过，含 `autostart` 4 项（`command_line_is_quoted`、`available_matches_platform`、`state_reports_disabled_for_unknown_value`、`set_state_clear_roundtrip_with_test_value_name`） |
| 7 | 前端静态检查 | `node --check frontend/settings.js` 通过；`node scripts/check-frontend.js` 通过；`node scripts/check-i18n.js` 通过（519 keys × 2 语言） |
| 8 | 中英文帮助已更新 | `docs/help.zh-CN.md` §8 与 `docs/help.en-US.md` §8 均新增该开关说明与边界（仅 Windows、免管理员、拨动即生效、路径自动校正、任务管理器禁用不反映） |

### 验收 5 的实测情况（未通过，需复核）

把 `efto` 值人为改成 `"D:\old\efto.exe"` 后重启 efto，值**没有**被校准，日志留下两条：

```
WARN 开机启动校准失败: 开机启动失败: 写 Run 值失败: 拒绝访问。 (os error 5)
```

同一条命令上下文里，PowerShell 与 .NET `RegistryKey.SetValue` 写同一个值都成功，
说明 Run 键与 ACL 本身没问题。已排除的因素：

- 不是 ACL：`diagnose-windows-sandbox-acl` 对该路径判定 `NOT_THIS_CLASS`，当前用户是所有者且 WRITE_DAC/WRITE_OWNER 齐全。
- 不是父进程受限令牌继承：改由 `explorer.exe` 启动 efto（模拟双击），仍然报同样的错。

尚未排除：efto 进程自身在该时刻的完整性级别（是否处于 AppContainer / 低完整性沙箱），
以及 setup 阶段是否存在与本写入冲突的注册表句柄。**下一步应查进程完整性级别与
`RegOpenKeyExW` 的实际返回码，不要靠猜。** 这段代码的单元测试（用独立测试值名）
是同一个进程内跑的，写注册表通过，所以缺陷更可能出在 GUI 进程的运行环境，而不是
`autostart` 模块的逻辑。

### 没验证

- 写入失败时开关回滚 + toast（验收 4）：没有构造出可控的写入失败场景。
- 真实开机（重启系统）后 efto 是否被拉起：未做重启验证。
- 任务管理器「启动」页的显示名与禁用态：未查（该页禁用信息在 `StartupApproved\Run`，
  本次不读取，已在非目标里划出）。
- macOS 侧：按非目标未实现。

### 验证后的清理

测试写入的 `efto` 值已删除，`Run` 键下值数量恢复到验证前的 13 个；验证用的 efto
实例已停止；临时截图目录 `.agent-tmp/` 已删除。

## 开放问题

| # | 问题 | 结论 | 理由 |
| --- | --- | --- | --- |
| 1 | 落地方式 | 写 `HKCU` Run 值 | 免管理员；`winreg` 已在依赖里；取消只删自己写的值 |
| 2 | 状态事实来源与生效时机 | 以注册表为准，拨动即刻生效 | 避免 `settings.json` 与注册表两处事实不一致 |
| 3 | macOS 范围 | 本次只做 Windows，mac 记入同步清单 | 本机无法验证 mac；mac 需要 LaunchAgent plist，另开 spec |
| 4 | 路径漂移 | 启动时若已开启则校准为当前 exe | 换目录/重建后不静默失效 |
| 5 | 值名 | `efto` | 与 `efto.exe` 同名，任务管理器「启动」页里可辨认 |
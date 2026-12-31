# 架构说明

## 分层与依赖方向

```
        ┌──────────────────────────────────────────┐
        │ frontend/  静态 HTML/CSS/JS（无打包器）    │
        └───────────────▲──────────────────────────┘
                        │ __TAURI_INTERNALS__.invoke / 事件
        ┌───────────────┴──────────────────────────┐
        │ crates/app     Tauri 2 宿主              │
        │  hotkey tray windows protocol pump       │
        │  commands ui  state   host(能力实现)      │
        └───────▲───────────────────────▲──────────┘
                │ Arc<dyn Host>          │ 类型/查询
        ┌───────┴──────────┐    ┌────────┴─────────┐
        │ crates/jsrt      │    │ crates/core      │
        │  engine bridge   │    │  apps search     │
        │  prelude ts pool │    │  plugins store   │
        │  runtime ipc     │    │  config usage    │
        └──────────────────┘    └──────────────────┘
```

依赖是单向的：`app → {jsrt, core}`，`jsrt → 无内部依赖`，`core → 无内部依赖`。
jsrt 不依赖 Tauri，也不需要 core —— 它通过 `ipc::Host` trait 反向索取能力。这样做的收益：

- 插件运行时可以脱离 GUI 单独测试（`cargo test -p efto-jsrt` 真的会起 V8）。
- 换一个 UI（CLI、服务、别的路由器）只需要重写 `Host`。
- core 的索引/搜索逻辑是纯函数式的，`.lnk` 解析、打分、去重都能在单元测试里断言。

### 名字边界

产品身份统一用 `efto`，不要"顺手统一"成别的名字，也不要引入第三方启动器的命名：

- **产品身份 = efto**：crate `efto-core/jsrt/app`、产物 `efto.exe`、`productName`/窗口标题/托盘/日志/UA、
  bundle id `app.efto.launcher`、数据目录 `~/.efto`（用户主目录下的 `.efto`，见 `core/src/fsutil.rs`）、
  环境变量 `EFTO_*`。
- **插件协议只认 efto**：插件用 `efto-plugin.json` 描述，运行时只注入 `efto.*` / `window.efto`，
  UI 走 `efto://`，桥是 `__efto_dispatch`，类型声明是 `plugin-sdk/efto.d.ts`。
- **不提供任何第三方兼容层**：不读别的清单文件名当插件清单、不注入兼容全局对象、不注册兼容协议。
  宿主内部命令名（`plugin_*`、`plugin:message`）是 efto 自己的 IPC 契约，不是兼容面。

### 平台层（Windows / macOS）

macOS 支持的总设计见 `docs/macos-support-plan.md`，这里只记施工约定：

- **公共 API 面不动，平台差异收在模块内部**。三种切法按差异大小选：整块不同 → 模块级
  `#[cfg]`（如 `search/win_settings.rs`、`everything.rs` 只在 Windows 编译）；同职责不同
  实现 → `mod imp`（`exec` / `system` / `icons`）；配置模型 → 平台变体 + `Settings::
  normalize_for_platform()`（`CommandShell` 的 zsh/bash/fish、`KNOWN_TOOLS` 平台子集）。
- **编译全开，接线按平台**：发现源模块（lnk/startmenu/registry/appbundle）不按平台排除
  编译——`IgnoreMatcher` 等公共件住在那里，fixture 测试跨平台跑有价值；取舍发生在
  `indexer` 汇总与搜索接线处。例外是 Windows 专有数据表（win_settings/everything）。
- **宁可不出，不可乱出**：平台不支持的搜索源不接线、平台不支持的内置动作不进搜索结果
  （`BuiltinAction::supported_on_platform`）；被砍能力的执行路径返回"当前平台不支持：…"
  （硬性约定 3）。
- **前端不猜平台**：`platform_info` command 是前端展示的单一事实源（Shell 下拉、工具行、
  功能入口都按它显隐）；热键展示文案的平台装饰（`Alt`→`Option` 等）在 i18n 解析出口
  做（Rust `i18n::decorate_keys` 与前端 `decorateKeys` 同规则，改一侧对齐另一侧），
  热键录入/存储始终是 Tauri 语法。
- **插件目录优先级**：`EFTO_PLUGIN_DIRS` → `settings.plugin_dirs` → `~/.efto/plugins`
  → **安装包内置**（`Resources/plugins`，macOS；Windows 为 exe 同级 `plugins/`）。
  `PluginRegistry::discover` 按插件 id 级去重、保留先发现的那份，所以用户装过/改过的
  插件不会被内置副本顶掉，而新机器上开箱就有全部内置插件。
- **搜索源成对**：文件检索 Windows 走 `everything.rs`（es.exe）、macOS 走 `spotlight.rs`
  （mdfind，exec 白名单的 `max_lines` 行数封顶——全量枚举实测十几秒）；系统设置搜索
  `win_settings.rs` / `sys_settings.rs` 各守各的前缀，都带"不该触发"反例。
- **双端 gate**：平台敏感改动要在两端各跑一次 `scripts/verify.sh` / `scripts/verify.ps1`
  （检查清单的唯一事实源是 `docs/verification.md`，改一侧必对齐另一侧）；无双机时由
  `.github/workflows/ci.yml` 的 windows-latest + macos-latest 矩阵兜底。

## 应用发现（crates/core/src/apps）

来源如下，最后按"真实 exe"归并去重：

| 来源 | 取什么 | 排序先验 | 为什么 |
| --- | --- | --- | --- |
| StartMenu | 用户级 + `ProgramData` + Public 的 `Start Menu\Programs` 递归 | 1.00 | 名称最规范（"Google Chrome"而非 `chrome.exe`），且 `.lnk` 自带参数/工作目录/提权标记 |
| Desktop | 用户桌面（`dirs::desktop_dir()`，跟随重定向）+ `%PUBLIC%\Desktop` 的 `.lnk`/`.url` | 0.98 | 用户放在桌面上的快捷方式不在开始菜单里，不索引就永远搜不到 |
| Registry | HKLM 64/32 视图 + HKCU 的 `...\Uninstall` | 0.92 | 正规产品名、版本号、发布方；只收"能真正启动"的项 |
| DirScan | `Program Files`、`Program Files (x86)`、`%LOCALAPPDATA%\Programs` | 0.78 | 抓绿色软件；深度 ≤ 4、体积 ≥ 64KB、辅助程序名黑名单 |
| Custom | 设置里「自定义索引目录」下的 `.exe` / `.lnk` / `.url` | 0.80 | 用户自己收藏的工具目录；快捷方式名字优先于同目标裸 exe |
| 白名单 | 记事本/画图/计算器/设置/任务管理器等 | 0.90（Manual） | 这些没有卸载项、也不一定在开始菜单里，但用户一定会搜 |
| AppBundle（macOS） | `/Applications`、`/System/Applications`、`~/Applications` 的 `*.app`（Info.plist 取名，bundle id 进别名） | 1.00 | 与开始菜单同级的规范来源；`.app` 是叶子，不递归 `Contents/MacOS` |

去重键是 `resolve_key()`：`.lnk` 会解析出真实目标 exe，所以"开始菜单的微信快捷方式"和"`Tencent\WeChat\WeChat.exe`"合成一条，保留开始菜单的名字，把另一条的文件名并入别名。

### 文件关联（`apps/assoc.rs`）

插件清单的 `fileTypes` 决定它能打开哪些扩展名。设置页点「注册到「打开方式」」后，
`assoc::register` 只写 `HKCU\Software\Classes`：`efto.<插件id>` 的默认名 / `DefaultIcon` /
`shell\open\command`（`"<efto.exe>" --open-file "%1" --plugin "<id>"`），以及每个
`.ext\OpenWithProgids` 下的登记项；免管理员、不改默认程序，取消注册只删这些项。
系统随后以 `efto.exe --open-file <路径>` 启动本程序：`main.rs` 交给 `lib.rs::parse_open_file`，
单实例机制把 argv 转给已运行实例；`commands::open_file_with_plugin` 校验扩展名后，
以 `cmd = "open-file"`、`payload = 路径` 唤起对应插件。非 Windows 平台明确报错，
`platform_info` 的 `features.file_assoc` 因此只有 Windows 为 `true`，设置页据此不渲染
「注册到「打开方式」」按钮（插件卡片的「可打开 .md」等说明仍照常展示）。

### 开机启动（`core/src/autostart.rs`）

设置 → 常规 → 启动器的「开机启动」开关，写用户自己的位置，免管理员、不需要计划任务：
Windows 落在 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 下一个名为 `efto` 的值，
内容是带引号的当前 `efto.exe` 完整路径（`command_line()`）；macOS 落在
`~/Library/LaunchAgents/app.efto.launcher.plist`（Label 与文件名同为 `app.efto.launcher`，
`ProgramArguments[0]` 是不带引号的当前可执行文件绝对路径，`RunAtLoad = true`），两者都在下次
登录时自动运行。取消时只删自己写的值 / 自己的 plist，不动 `Run` 键本身，也不动 `LaunchAgents` 目录。

**只有一份事实**：状态直接读注册表 / plist，不存进 `settings.json`（`Settings` 里没有这个字段），所以
不存在"配置说开着、系统其实没有"的漂移。设置页 `autostart_status` 读、`set_autostart` 写，拨动即生效、
不参与页面下方的「保存」；写入失败时前端把开关拨回原状态并 toast 报错，不静默成功。macOS 的 plist
写入走临时文件 + rename 原子替换；文件被用户改坏（非 XML、缺 `ProgramArguments`）时按未开启渲染，
不报错，下次打开覆盖整文件。

`lib.rs` 的 setup 阶段调一次 `autostart::sync(当前 exe)`：配置已存在且指向别的路径时改写为当前路径（换目录、
重建 debug 版之后不至于开机指向旧文件），配置不存在时**不做任何事**——跑过 debug 版不应该替用户打开它。

其余平台 `available()` 为假：`platform_info.features.autostart` 只有 Windows 与 macOS 是 `true`，
设置页据此整行不渲染；命令层也会明确报错。Windows 与 macOS 的实现细节与同步状态另见
`docs/macos-parity-todo.md`。

### 两个可执行文件：`efto.exe` 与 `efto-cli.exe`

`crates/app` 产出两个 bin，区别只在与控制台的绑定方式：

| 产物 | 子系统 | 入口 | 职责 |
| --- | --- | --- | --- |
| `efto.exe` | GUI（`#![windows_subsystem = "windows"]`） | `src/main.rs` | 桌面主程序：托盘、热键、窗口、`--open-file`、hosts 的 UAC 提权助手 |
| `efto-cli.exe` | 控制台 | `src/bin/efto-cli.rs` | 脚本通道：`cli.rs` 的全部子命令，stdout/stderr 与退出码照常 |

**为什么拆**：早先为了一个 exe 兼顾两种身份，桌面主程序保持控制台子系统、再用
`GetConsoleProcessList` 判断"这个控制台是不是我们自己的"然后 `ShowWindow(SW_HIDE)`。
隐藏窗口不等于脱附控制台：控制台子系统进程在它的控制台被关闭时收到 `CTRL_CLOSE_EVENT`，
默认处理就是结束进程——用户看到的就是"手动关掉命令行窗口，主程序也退出"。
拆成 GUI 子系统后进程根本不持有控制台，这条路径不存在。

**分工边界**：

- `efto.exe` 收到 `cli` 子命令时**明确失败**（stderr 一行指路、退出码 2），不转发、不静默起 GUI。
- 两份实现共享同一个 `cli::main` 与 `hosts::apply_main`，不存在两套校验。
- 插件 API、`efto://` 协议、宿主 IPC 命令名都不受影响：它们只在 GUI 进程里。

详见 `docs/specs/2026-12-01-gui-subsystem-split-cli-exe.md`。

### `.lnk` 解析（`apps/lnk.rs`）

自己实现 MS-SHLLINK 二进制解析，不走 COM：不需要 STA/COM 初始化，索引可以并行、也不需要消息泵。

- 头部 76 字节按文档校验（magic 0x4C + CLSID + flags），剩余字段是**固定 52 字节**——这里最初算成 48，导致后面所有偏移错位，测试里用真实快捷方式抓到了。
- `LinkInfo` 块靠"块头特征"识别（BlockSize ∈ 28..4096 且 HeaderSize ∈ {0x1C,0x20,0x24,0x28,0x2C}），而不是靠 flags：真实文件里 flags 的可选块位在 MS-SHLLINK 与 IShellLink 之间编号不一致，靠它猜会错。
- `StringData`（Name/RelativePath/WorkingDir/Arguments/IconLocation）按固定顺序**尽力读**，任一块校验失败就停；参数和工作目录读不到也不影响启动，因为我们把 `.lnk` 本身交给 ShellExecute，Windows 会解析全部字段。
- 结构化解析失败时退回启发式：在原始字节里找 UTF-16LE 的 `X:\` 或 ANSI 绝对路径。UTF-16 的字节序是 `C 0 : 0 \ 0`，最初按 `X : \` 连续匹配所以永远命中不了。

`tests::parses_real_start_menu_links` 会拿本机真实快捷方式断言"≥60% 能还原出存在的路径"，这是防回归的关键测试。

### 忽略规则（噪音目录过滤）

两层，语义不同，别混：

- `scanner.rs` 的**目录名黑名单**（小写整段匹配）：`node_modules`/`temp`/`tmp`/`locales`/
  `resources`/`plugins`/`extensions`/`packages`/`assemblies`/`winsxs`/`serviceprofiles`，
  外加任何以 `$` 或 `.` 开头的名字。只在深度 >0 生效——调用方显式指定的根（depth 0）不被剪枝。
- `IgnoreMatcher` 的 **glob 规则**：`settings.ignore_globs`（用户可编辑）+ 一份固定噪音列表。
  它同时作用于开始菜单遍历和目录扫描，匹配的是**完整路径**。

三个曾经的坑，都写在代码注释里：

1. **glob 必须 `case_insensitive(true)`**。`is_ignored` 先把路径 `to_lowercase()` 再匹配，
   而 globset 默认区分大小写 —— 于是所有含大写字母的规则（`Temp`/`WinSxS`/`WindowsApps`/
   `$Recycle.Bin`，以及用户自然写出的 `**/Steam/**`）过去**全部静默失效**。
2. **固定列表里不该放 `Temp`**。"永远不可能是程序位置"的系统内部目录才配当不可移除的硬规则
   （WinSxS / WindowsApps / GAC `assembly` / `$Recycle.Bin` / 8.3 短名 `~1`）；
   Temp 只是常见噪音，做成硬规则会剥夺用户索引临时目录里绿色软件的能力。
   它现在只出现在可编辑的默认设置里。
3. **死规则要靠测试暴露**。默认列表里曾有一条 `"**/ assemblies/**"`（多一个前导空格），
   只能匹配名字真以空格开头的目录，等于没写；因为当时忽略规则一条测试都没有，它躺了很久。
   现在有 `every_default_ignore_rule_matches_something` 逐条断言每条规则都能命中真实形状的路径。

## 搜索打分（`search/`）

一行线性扫描（千级条目 <1ms，够用且零维护）。派生形式：`lower` / `compact`（去空格标点）/ `pinyin`（全拼）/ `initials`（汉字拼音首字母 + 英文词首字母）。

优先级：完全匹配 1000 > 前缀 900 > 紧凑前缀 860 > 词首 800 > 拼音前缀 780 > 包含 700 > 首字母前缀 700 > 子序列 ≤600。再乘来源先验，加使用频次/最近使用（上限 150）。插件 `cmd` 特殊处理：**输入以触发词开头即命中**（`翻译 hello` 里 "翻译" 是关键字、"hello" 作为 feature），纯关键字 950、带负载 900。

停用插件保留在注册表里（`PluginDescriptor.enabled = false`），但 `PluginRegistry::get` 与 `search` 都过滤 `enabled`，因此"停用"等于从搜索与唤起入口消失，而设置页仍能列出并重新启用。停用名单是 `settings.disabled_plugins`（插件 id，大小写不敏感）；启停后宿主只重建插件注册表（`AppData::reload_plugins`），不动应用索引，并停掉不再启用的 isolate。

内置计算器（`search/calc.rs`）走另一条判定路径：先归一化（全角转半角、千分位、trim），再要求"出现运算符/函数调用"，然后用递归下降**完整消费**整串——任何残留字符都判为"不是算式"。这套严格条件的唯一目的就是**不劫持应用搜索**：`chrome`、`3.10 64-bit`、`1700000000`、`(5)`、`1/0` 都不该冒出计算行。求值器带输入长度上限与递归深度上限，除零/溢出/未定义函数一律返回 None（不显示）而不是报错，因为"计算器没结果"应该是静默回落，而不是打扰用户。结果作为 `HitPayload::CopyText` 返回，`Enter` 复制由 app 层做（core 不依赖剪贴板库）。

时间 → 时间戳（`search/timestamp.rs`）与计算器共用同一套"宁可不出，不可乱出"的纪律，
外加三条只属于它的规则。① **两段式日期要让路**：`11-16`、`2-3` 既是日期写法也是算式，
判给计算器；只有出现过 `月/日/号` 或后面跟了时间（`11-16 15:00`）才当日期。
反过来 `2026-11-16` 判给日期，`calc::evaluate` 入口处有 `looks_like_time_input` 闸门主动让位，
否则输入一个日期会顺手算出 1,999。② **歧义即放弃**：`11/12/2026` 分不清月/日顺序就不出结果，
只有能靠"谁大于 12"消歧的 `16/11/2026`、`11/16/2026` 才接受；`looks_like_date` 明确拒绝
10/13 位纯数字，因为那本身就是时间戳，属于反向换算。③ **时区三层优先级**：
输入自带 `Z`/`+08:00` > 测试注入的兜底时区 > `chrono::Local`。走 `Local` 时
DST 空档（`from_local_datetime` 无解）返回 None，回拨重复取 `earliest()`。
中文写法不走字符串替换的二级解析，而是 `normalize`（全角/标点/小写，**保留**中文单位）
→ `Flags::scan`（记下 月日号=授权、时分秒=授权裸小时、上午下午=12 小时制）
→ `translate_units`（`2026年11月16日15时03分` → `2026-11-16 15:03`）——`日` 必须翻译成
空格而不是删除，否则日期和时间会黏成 `2026-11-1615:03`。
两条时间戳都是 `HitPayload::CopyText`（core 不依赖剪贴板库），`echo` 里带
`components`/`iso`/`zone`，前端 `kind === 'time'` 与 `'calc'` 一样单击即复制。

系统时间多格式（`search/clock.rs`）是它的姊妹路径：输入整串等于 `date`/`now`/`time`/
`today`/`时间`/`日期`/`现在`/`当前`/`今天`/`系统时间` 时，给八种常用格式
（ISO 本地、Windows 斜杠、仅日期、仅时间、RFC3339、RFC1123/HTTP、中文、文件名安全）。
三条约束：**整串相等才触发**（`update`/`dated`/`datetime`/`date 2026-11-16` 一律不碰，
所以归一化只做全角→半角 + 小写 + trim，绝不做包含匹配）；**时刻由调用方传入**
（`service::query` 取一次 `Local::now()`，同时喂给 clock 与 timestamp，否则跨秒会出现
同一屏里 `17:48:59` 和下一秒的 epoch）；**分数 700→693**，低于应用精确匹配（≈1000）、
高于时间戳两行（690/686），所以格式行在最上面而不会把同名应用挤掉。
RFC1123 与中文行的星期/月份名不用 chrono 的 `%a`/`%b`（依赖 locale），
而是自己按固定英文表拼 —— 代价是要靠 Node 的 ICU 表独立复核（探针里就是这么做的）。

系统设置页（`search/win_settings.rs`）同样只认严格入口：**整串以 `ms-settings:` 开头**
才触发。冒号后为空时列出内置的常用设置页（`display`/`bluetooth`/`windowsupdate` 等）；
有内容时按 URI 前缀/包含、中文标题与英文别名过滤；内置表里没有的 URI 仍保留一条
「打开 ms-settings:…」行，交给系统外壳判断。命中行是 `ItemKind::External` +
`HitPayload::Open`，与直接输入 URL 同一条执行路径。冒号后有内容时该源独占结果
（避免收藏夹/应用的子序列混入）；普通输入、以及没有冒号的 `ms-settings`
一律不触发；该前缀同时让 Everything 文件源让路。

### 搜索请求与执行一致性（`frontend/query-consistency.js`）

主搜索（`commands::search`）由前端 `frontend/app.js` 以查询代次闸门
（`frontend/query-consistency.js` 的 `createSearchGate`）驱动：输入变化即递增代次，
成功、失败、忙碌状态与文件追加只接受当前代次；清空、隐藏（宿主 `hide_main` 推 `main:hide`）
与切换面板会让在途请求和挂起执行失效，但已完成且无新输入的结果仍属当前代次。
`Enter` 跳过剩余 40ms 防抖并复用同代在途请求，结果落地后最多执行一次；输入法组合中的
`Enter` 不执行；只有最新主查询成功且无结果时才把输入当路径/URL 兜底（失败过的查询不兜底）。
渲染给每行记下渲染时的代次，鼠标点击与 `Alt+1..9` 对旧代次的行直接拒绝。
文件行追加按当前选中 ID 保持选择，只追加在应用结果之后，重复 id 跳过。
回归由 `scripts/check-query-consistency.js` 守护（纯逻辑 + 最小 DOM/IPC 桩驱动真实 `app.js`），
已接入 `scripts/verify.ps1` / `verify.sh`。

### 启动器性能探针与基线（`crates/app/src/perf.rs`、`crates/core/src/bench.rs`）

**探针默认关闭**：关闭时不建目录、不写样本，`perf_report` 直接回 `probe_disabled`。
开启只有三种方式——设置页「关于 → 性能探针」（`settings.json` 的 `perf_probe_enabled`）、
环境变量 `EFTO_PERF_PROBE=1`、基准命令 `bench --probe on`。

分段与预算（`crates/core/src/bench.rs::BUDGETS`，首版只告警不阻断，超标报 `over_by_ms` 差值）：

| 分段 | 起点 → 终点 | 建议 P95 |
| --- | --- | --- |
| `cache_to_searchable` | 进程入口 → 索引/缓存可搜索（`lib.rs` 建好 `AppData` 后打点；`bench` 里用冷进程子命令计时） | 500ms |
| `wake_to_focus` | 热键回调/显示请求 → 输入框聚焦后一帧（`wake_dispatch` + `wake_focus` 按会话 ID 相加） | 80ms |
| `input_to_frame` | 输入事件 → 列表渲染后的下一帧（`requestAnimationFrame` 后上报） | 50ms |
| `plugin_first` | 空插件后端首次启动 | 150ms |
| `plugin_reuse` | 同插件再次 `enter` | 30ms |

**跨时钟只按会话 ID 关联，不减时间戳**：宿主 `show_main` 给每次唤起分配匿名会话编号
（`s1`、`s2`…），随 `main:show` 事件下发；前端算完 `wake_focus` 与 `input_to_frame` 后调用
`perf_report` 上报。报告里 `wake_to_focus` 由 `bench::combine_pairs` 把同一会话的两段毫秒数
相加得到；任一半缺失按失败计（`SessionTracker::close` 把没结束的分段各记一条 `ok=false`）。

样本一行一条 JSONL 写进 `~/.efto/perf/samples.jsonl`，字段只有 `session` / `name` / `ms` / `ok`，
**没有查询词字段**（`perf_report` 也不接受查询词）。报告含硬件摘要、版本、样本数、
`samples_written`、P50/P95、失败数、`over_budget_groups` 与 `untested`（无 GUI 通道时
`wake_to_focus` 不编数字，标未测）。脚本入口 `scripts/bench-launcher.ps1`。

### 本地查询习惯学习（`crates/core/src/query_learning.rs`）

`~/.efto/query_learning.json`：`{版本, 词 → {last_ts, 目标 id → [成功时间戳…]}}`。**默认关闭**
（`settings.json` 的 `query_learning_enabled`；关闭时启动不读、记录不写，内存里也是空表）。
开关在设置页「常规 → 查询习惯」，旁边有「清空」按钮（`clear_query_learning`）与词数展示
（`query_learning_status`）。

记录边界（`normalize_word`）：去首尾空格、转小写后 **1–16 位字母数字**（Unicode
`is_alphanumeric`，中文词也算）才学；带空格、标点、`>` 命令前缀、路径、插件参数一律
`None`。只记**应用启动成功之后**的一次（`invoke_hit` 的 `Launch` 分支，
`state.record_query_success`），失败不记。最多 500 个词，超出按 `last_ts` 淘汰最久未用；
窗口 30 天（`WINDOW_SECS`），31 天后计数为 0。文件损坏时 `load_from` 记诊断并回空表
（搜索照常按基础排序），存储异常只记日志不影响搜索。

重排边界（`search::service::apply_query_learning`）：只对 **`ItemKind::App`** 且 **`reason`
相同**的行、在它们原本占用的槽位之间交换 —— 非应用行（文件/时间/计算/插件/动作/片段…）
位置一动不动，精确匹配行不会与模糊行混排；同分（次数相同）稳定排序沿用原序。零计数快路径
直接原样返回。GUI（`AppData::search`）与 CLI（`cmd_search`）走同一个函数。

### 应用索引增量更新（`crates/core/src/apps/watch.rs`）

启动仍先载入磁盘缓存（`Indexer::load_cache`），随后宿主在 `lib.rs::spawn_index_watch` 起一个
轮询线程：**每 1 秒**对开始菜单目录、桌面目录、`extra_dirs`（开启目录扫描时）算一次
**目录指纹**（`dir_fingerprint`：目录树里每个文件的 路径 + 修改时间毫秒 + 长度，排序后拼串）。
指纹没变的目录**不重扫**，只有变化的才重新 `scan_dir`；注册表来源按 Uninstall 子键名集合的
指纹判断是否需要重扫（`registry_fingerprint`）。

**500ms 合并**（`COALESCE_MS`）：检测到变化后先睡 500ms 再 poll 一次取最终状态，
解压安装器这类一次写几十个快捷方式的突发事件只触发一次重建。

**按代次原子替换**：`GenerationBoard` 发号（`begin` 只增不减），提交时 `commit` 只接受严格更大的
代次 —— 晚到的旧扫描（例如慢的全量 `rebuild` 与增量同时跑）会被拒绝，内存索引与磁盘缓存都不倒退。
宿主侧 `AppData::commit_index_snapshot` 落盘 + 换内存快照；`rebuild` 也走同一个代次门。

**合并规则**：`merge_with_untouched_sources` 把增量器的目录条目与旧快照里未被监听的来源
（注册表、目录扫描裸 exe、系统工具、手动）合并；注册表有重扫结果时整体替换。被监听三个来源
（`StartMenu`/`Desktop`/`Custom`）只取增量器结果 —— 目录里删掉的不会从旧快照里被补回来，
而注册表/系统工具不会因为一次增量重建被抹掉。合并还是 `AppIndex::from_entries`，
复用 `resolve_key` 去重：同一目标双来源删掉其一，另一来源仍可启动。

**失败态**：目录读不到（权限/占用）→ `scan_dir` 返回 `WatchError`，旧条目保留，
`index_watch` 记 `last_error` 并置 `watching=false`（设置页「索引 → 变更监听」显示"已回退定时策略"）；
扫描成功且确实是空集时允许清空该来源。`refresh_interval_secs == 0` 时监听与定时一起关掉，
只留手动重建。`index_status` 命令新增 `watch` 字段（`watching` / `last_error` /
`last_generation` / `last_count`）。

### 主窗口多显示器定位与焦点恢复（`crates/core/src/placement.rs`）

设置项 `monitor_placement`（`current` 默认 / `pointer` / `foreground` / `fixed` + `fixed_monitor`
编号 0..15）与 `restore_focus_on_cancel`（默认开），只在「常规 → 启动器」页，**只影响主窗口**——
截图覆盖层、钉图、便签与独立插件窗口的位置逻辑不动。

纯几何在 `core::placement`：`Monitor` 带显示器矩形 + **工作区**（去任务栏）+ `scale`；
`physical_size` 把 520×320 逻辑尺寸按目标屏 DPI 换算；`clamp_into_work_area` 在工作区居中并
限制边界（窗口比工作区大时左上对齐；全程 i64 中间运算，负坐标与极大偏移不溢出）。
`pick_monitor`：`current` 不移动窗口；`pointer`/`foreground` 取点所在屏，点不在任何屏上退回主屏；
`fixed` 找不到该编号（拔插）时回退主屏并标 `fell_back`（**不改用户偏好**，屏回来自然恢复）。

应用层 `crates/app/src/mainplacement.rs`：`show_main` 在显示**之前**记下前台窗口
（`foreground_target`：pid + 中心点），随后按模式算位置并 `set_position`。显示器信息来自
`WebviewWindow::available_monitors()`/`primary_monitor()`/`cursor_position()`（物理像素）。

**焦点恢复**：`hide_main_with(app, action)` 按动作来源判定 —— 只有 `FocusAction::Cancelled`
（前端 Esc 调 `cancel_main`、再按唤起热键 `toggle_main`）**且隐藏前 `is_focused()` 为真**、
且唤起前有记录的前台进程，才在隐藏之后把前台还给原窗口（`winproc::info_by_pid` + `activate`）。
失焦隐藏（`FocusAction::Other`）、启动/打开条目（`Launched`）与焦点已不在启动器时都不抢焦点；
原窗口已失效（`info_by_pid` 拿不到）同样什么都不做。判定本身在
`placement::should_restore_focus`，有单测。

### 上下文识别与动作推荐（`crates/core/src/context.rs`）

通用动作原来只按"像链接或已存在路径"给 `open`。现在先把输入分成**五类**
（`ContextKind`：`url` / `json` / `text` / `image` / `file`），再按类型给推荐动作：

- `classify_text`：去空白后 `is_http_url`（整串 http/https + 有主机名 + 无空白）→ URL；
  否则若以 `{` / `[` 开头且 `serde_json` 能**完整解析为对象或数组** → JSON（裸数字/字符串不算）；
  其余 → Text。**残缺 JSON 解析失败自然退回 Text**。空/空白返回 None（不建会话）。
- `classify_file`：按扩展名（与预览模块同一份 `IMAGE_EXTS`）分 Image / File。
  **只有显式选取的文件才走这条路** —— 文本里的路径不自动读盘、也不变成 File 类型。
- `recommended_actions(kind, translate, ai)`：`copy` 始终兜底；URL 给 `open`/`copy`/`web`；
  JSON 给 `copy`/`paste`/`web` + `json.pretty`/`json.compact`（+ `translate`/`ai` 当插件可用）；
  Text 给 `copy`/`web`（+ `translate`/`ai` 当插件可用）；Image 给
  `preview`/`copy_path`/`reveal`/`open`；File 给 `copy_path`/`reveal`/`open`。
- **选中即处理（spec 2026-12-27-selection-json）**：`crates/core/src/json_tool.rs` 做**词法级**保真
  格式化（两空格缩进）/ 压缩（只去字符串外的非空空白），不经过 `serde_json::Value` 往返 ——
  大整数、重复键、键序与转义字符原样保留；无法无损处理（非法 JSON / 非法转义 / 超过 256 层嵌套）
  返回明确原因并拒绝。内置选区动作 `json.pretty` / `json.compact`（`actions.rs`）只在完整对象/数组的
  会话里推荐；`commands::actions_run` 按会话**正文**重新计算（`copy=true` 才写剪贴板），
  `frontend/actions.js` 先出纯文本预览（`textContent`），Enter 复制、Esc 回动作列表、再 Esc 退出。

**会话与引用**：`ContextRefs` 同一时刻只持有一个活动引用（`ContextRef{id, kind, source, body}`），
由两种入口创建 —— 通用动作热键（`universal::capture`，选区文本）与显式选取文件
（命令 `pick_context_files`，真实文件选择框）。`summary()` 是给前端/推荐的投影：
只有 `kind` / `source` / `actions`，**不含正文**（推荐阶段不给插件正文）。
`authorize(id, action)` 在执行前校验引用仍活动、id 匹配、动作适用于该类型；
`hide_actions`（Esc / 关闭）调用 `cancel()` 释放引用，旧 id 立即失效。

**抓取失败不沿用旧剪贴板**：`universal::picked_selection(before, after)` 只有剪贴板在模拟
Ctrl+C 前后**变化**才视为抓到选区；不变（抓取超时/无选区）返回空串 → 不建会话、不留引用。
普通唤起与划词翻译两条路径未改动（划词翻译仍用同一判据，只是不弹菜单）。

### 插件声明式视图（`crates/core/src/plugin_view.rs` + `crates/app/src/plugin_view.rs`）

可选声明式 UI：插件不必自带 HTML 页面也能让用户做「选一个」和「填个表单」。

- **接口**：`efto.ui.showList(options)` / `efto.ui.showForm(options)`，都是**异步能力**（Promise）。
  列表确认返回选中项的 `id`，表单确认返回字段值对象（text→string / boolean→bool / radio→string），
  **取消返回 `null`**（Esc、取消按钮、关窗、被新请求覆盖）。
- **结构校验**（core，`parse_list` / `parse_form`）：列表每项 `id` 唯一非空、`title` 非空；
  表单字段 `type` 限 `text`/`boolean`/`radio`，`radio` 必须有非空 `options`；
  `default` 类型必须匹配、`radio` 默认值必须在选项内；重复 id、未知类型一律**明确报错**。
  提交时 `validate_form_submit` 校验必填缺失/类型错误（必填为空返回「X 为必填项」），
  未知字段丢弃。所有文本按**纯文本**处理。
- **一次一个请求**：`ViewState` 只持有一个待结算请求（`PendingView{request_id, plugin, spec, reply, call_id}`）。
  新请求进来先结算旧请求（旧请求拿 `null`）；`request_id` 由宿主分配并随渲染指令下发，
  前端提交/取消必须回传它 —— 请求号不匹配直接拒绝，**旧窗口的迟到提交不会串到新请求上**（防串线）。
  结算只发生一次（`settle` 取出 `pending`），重复提交/重复取消无效。
- **共享窗口**：`plugin-view.html` + `plugin-view.js` + `plugin-view.css`，复用 `theme.js`
  （主题、界面缩放）与 `i18n.js`（语言）；只按纯文本渲染（`textContent`，绝不用 `innerHTML`，
  由 `scripts/check-frontend.js` 守卫）。窗口由 `windows::open_plugin_view_window` 在**独立线程**
  建窗（与插件 UI 同一条硬约束，主线程 build 会自锁）。
- **排队与关闭**：窗口未建好时渲染指令排队（`QUEUED`），页面握手 `plugin_view_ready` 后补发；
  `plugin-view` 窗口的 `CloseRequested` 走 `plugin_view::cancel_current` 结算为 `null`
  （不结算的话插件的 Promise 会永远挂着）。
- **键盘与输入法**：列表 ↑↓ / Tab 移动、Enter 确认、Esc 取消；表单 Tab 在字段间移动。
  输入法组合期间（`composing` / `isComposing` / `keyCode 229`）Enter 不提交。
  必填缺失的错误显示在窗口内不关闭，让用户改正。

### 默认面板（空查询）

搜索框刚打开（空查询）时后端不再返回空列表，而是 `SearchService::query_with_panel` 拼出的两段：

1. `group = "recent"`：`core/src/recent.rs` 的 `RecentStore` 快照（`~/.efto/recent.json`，上限 20）。
   存整条 `SearchHit` 而不是只存 id —— 插件与内置指令无法凭 id 重建，应用命中也需要快照里的
   `LaunchTarget` 才能直接执行。宿主在 `invoke_hit` 的 `Launch`/`Plugin`/`Action` 分支各记一次；
   `CopyText`/`Open` 不记（复制结果与打开文件不算"最近使用"）。
2. `group = "tools"`：`settings.tools` 里的内置工具 id（默认 `screenshot`/`clipboard`/`lock_screen`/
   `tile_windows`/`shortcut_guide`/`snippets`/`file_buffer`，即 `config::DEFAULT_TOOLS`），
   按 `KNOWN_TOOLS` 规整、未知 id 丢弃。`color_picker`（颜色提取器）、`sticky_note`（便签纸）
   与 `system_status`（系统状态）在 `KNOWN_TOOLS` 内、可在设置页勾选加入，但**默认不进**常用工具。
   设置页的工具开关写的也是同一字段，**数组顺序就是面板顺序与 Alt+1..9 编号**。
   设置页的「面板顺序」列表支持鼠标拖动排序（pointer 事件，非 HTML5 dnd ——
   WKWebView 里 dragover 不稳）；拖动结果直接改写该数组，保存时以它为准，
   但会把"设置页打开期间主面板新加的 app:/plugin: 条目"追加到末尾而不是丢弃。

**面板内可直接拖动排序**：工具卡片带 `hit.pin`（即 `settings.tools` 里的值），
拖动结束后按 DOM 顺序读回 `data-pin` 写回 `settings.tools`。用 pointer 事件而非
HTML5 dnd（WKWebView 里 `dragover` 不稳），6px 阈值区分点击与拖动；拖动结束会
置 `suppressTileClick` 挡掉浏览器补发的 click —— 否则松手就把工具执行了。

分数只用来保证"最近使用"永远排在工具之前（600 递减 vs 500 递减）。`group` 是
`Option<String>` 且 `skip_serializing_if` 省略，普通搜索结果完全不带该字段；
前端把它渲染成两条"展示用"标题行（`.group-head`，`pointer-events:none`、不进键盘序列），
工具行单击即执行（用户明确要求），其他行保持"单击选中、双击执行"。

### 内置工具（`crates/app/src/{screenshot,clipwatch,tile,guide}.rs`）

这些工具都走 `run_action`，命中 id 与 `BuiltinAction::name()` 一致，所以既能从默认面板进、
也能直接搜"截图"进。

- **截图**：`hide_main` → 等 140ms（`hide_main` 是投递到主线程的，不等就会把搜索框截进去）
  → `screenshot.rs::capture_virtual_screen()`（`EnumDisplayMonitors` 求所有显示器的物理外接矩形 +
  `GetDC`/`BitBlt`，`SRCCOPY|CAPTUREBLT` 连分层窗口一起抓，`GetDIBits` 拿 BGRA 后换 RGBA）
  → 存入 `AppData.shot`（**先存再开窗**，覆盖层页面一加载就会来取图）
  → 独立线程 `build()` 一个无边框置顶窗口，**铺满整个虚拟桌面**，`screenshot.html` 用 CSS 像素画遮罩与选区，
  提交时按 `shot.width / innerWidth` 换算回物理像素交给 `screenshot_finish`。
  裁剪、PNG 编码、保存/复制/钉在屏幕都在宿主侧；钉图落盘 `~/.efto/pins/<id>.png`，
  窗口关闭时（`WindowEvent::Destroyed`）删掉临时文件。
- **钉图**：无边框、置顶、`transparent(true)` 窗口；滚轮缩放（0.1 步长，夹在 0.3–4）由
  `pin_zoom(id, scale)` 同步改窗口宽高（原图物理像素 × zoom，最小 16×16，左上角不动，
  超出当前显示器工作区时往左上夹紧），页面不再用 CSS `transform` 裁剪预览；
  `Ctrl+滚轮`（或 `Ctrl+↑/↓`）把根元素透明度在 0.2–1.0 间调淡，透出底下真实界面；
  `+`/`-`/`0` 与滚轮等效。缩放与透明度都是会话态，关窗即忘。
- **覆盖层文案 i18n**：截图覆盖层、取色器与钉图三页静态文案统一走 `frontend/locales/{zh-CN,en-US}.json`
  （`shot.*` / `picker.*` / `pinw.*` / `pin.*`），页面元素用 `data-i18n` / `data-i18n-title` /
  `data-i18n-aria-label` / `data-i18n-placeholder` 声明，动态文案经 `window.eftoI18n.t/tf`（单花括号占位符）；
  `scripts/check-i18n.js` 校验 HTML/JS 字面量 key、两份词典 key 与占位符一致，并禁止 HTML 出现未走词典的
  中文（动态 key 白名单仅 `main.group.` 与 `shot.tool.`），三页在词典就绪前隐藏提示避免中文首帧闪现。
- **截图标注**：选区出现后工具栏提供 Snipaste 风格标注——矩形/椭圆/箭头/画笔/荧光笔/马赛克/文字/橡皮/直线/序号
  （数字键 1-9、0 切换；直线 Shift 吸附 45° 倍角；序号圆+右侧注释，双击可改号/改注释且不重排其余序号）、
  8 色色板、三档粗细、快照式撤销/重做（上限 60 步）。标注全部画在覆盖层 canvas
  上并裁剪到选区内；提交时前端把「选区原始画面 + 标注」合成为物理像素 PNG data URL，经
  `screenshot_finish` 的 `overlay` 参数交回宿主，`screenshot.rs::overlay_png` 解码后直接替代对
  整屏图的裁剪——复制/保存/钉图共用这一个入口，宿主不做第二套绘制。没有标注时 `overlay` 缺省，
  走原来的 `Shot::crop` 路径。长图模式不支持叠加标注（有标注时按钮置灰）。
- **分层与脏矩形重绘**：覆盖层用三层 canvas：`#mask`（压暗+选区挖空+边框+尺寸标签+手柄）、
  `#annot`（已提交标注）、`#live`（最上层，临时形状/识别高亮，统一接收指针事件）；选区变化只重画 `#mask`，
  提交/撤销/重做/文字编辑只重画 `#annot` 并全量重画 `#live`，拖动新形状时只清并重画 `#live` 的脏矩形
  （上一帧包围盒 ∪ 本帧包围盒，外扩 `max(lineWidth*2, 12)` 后与选区求交，矩形内裁剪重画相交的已提交
  标注与识别高亮，几何并集/外扩/交集在 `screenshot-geom.js` 的 `unionRect/inflateRect/intersectRect`）；
  `pointermove` 经 `requestDraw({mask,annot,liveAll,live})` 用 rAF 合并（`flushFrame` 一帧最多画一次）；
  马赛克按 `(x,y,w,h,块大小,bgVersion)` 缓存 1/10 降采样 tile（LRU 32，底图几何变化/删除形状时失效）；
  `localStorage.eftoShotPerf === '1'` 时每 120 帧 `console.log` 统计 `[shot-perf] avg/max/redraw`。
  只重画相交标注与"同区域内先重画已提交标注后画 live"保证分帧结果与全量重绘像素一致。
- **选区移动**：在没有激活标注工具时，指针落在选区内按下并拖动会整体平移选区（尺寸不变，
  边缘夹紧在窗口内），已提交的标注按同一位移量平移，保持相对选区的排版；因此马赛克会重新
  采样移动后的底层画面。移动位置本身不进标注撤销栈（Ctrl+Z 只回退标注），选区内单击/双击
  不会产生多余历史；长图模式选区固定，不参与移动。选区外按下仍然是重新框选。
- **选区改大小**：同样只在没有激活标注工具时生效。选区四角与四边中点共 8 个白色/蓝色手柄
  （命中判定在 `frontend/screenshot-geom.js` 的 `hitHandle`，角优先），鼠标按方向变
  `nwse-resize` / `nes-resize` / `ew-resize` / `ns-resize`；拖动可改任意一条边（对边固定，
  交叉时翻转，全程不小于 3px），原点变化时已提交标注随选框平移；夹紧在窗口内。
  另有方向键（或 WASD）微调选区位置 1px、按 Shift 10px（`geom.nudge`）。
  改大小不平移标注内容（标注按选区裁剪显示，缩小就裁掉），也不进标注撤销栈；长图模式同样不参与。
- **目标识别（窗口/控件）**：没有激活工具、不在拖拽/长图模式时，前端按 80ms 限频（请求串行、只保留最新位置，
  停下后补查）调 `shot_detect(x, y, mode)`，传入图内物理坐标；宿主把坐标换算到虚拟桌面物理坐标后调
  `detect.rs::detect_at`，返回 `{x, y, w, h, kind, degrade?}` 再由命令层减回覆盖层偏移，前端按
  `offX/offY/scale` 换算成 CSS 像素画 1px `#78a2ff` 虚线和「宽 × 高 · 窗口|元素」提示。高亮只画在临时层，
  不参与合成与撤销；位移 <3px 且命中高亮时单击选中该矩形，≥3px 放弃识别进入正常框选。
  Windows 跨屏覆盖层从 `screenshot_begin` 取得各屏工作区，工具栏按与选区重叠面积最大的一屏定位，优先下方、其次上方、最后内侧，限制在可见工作区内。窄屏允许换行。
  后端平台差异全在 `detect.rs`：Windows 用 `GetTopWindow(NULL)` + Z 序往下（`GetWindow(GW_HWNDNEXT)`）
  跳过本进程、最小化、DWM 隐藏、不可见及同时带有 WS_EX_LAYERED 和 WS_EX_TRANSPARENT 的鼠标穿透窗口（仅影响命中，不改变抓屏像素），矩形优先 `DWMWA_EXTENDED_FRAME_BOUNDS`；`smart` 用 UIA
  `IUIAutomation::ElementFromPoint` 并排除同 PID / <4×4 / 整屏结果。macOS 用
  `CGWindowListCopyWindowInfo` Z 序列表跳过本进程，矩形取 `kCGWindowBounds`；`smart` 用
  `AXUIElementCreateSystemWide` + `AXUIElementCopyElementAtPosition`，未授予辅助功能时直接按
  `permission` 降级，不弹授权框。控件查询走持久 `shot-detect` 线程，`recv_timeout(120ms)` 超时或失败
  就把 worker 丢弃并让本次会话降级为 `window`（`DetectSession` 只在首次降级返回 `degrade` 标记）；
  矩形统一夹进虚拟桌面矩形，无外部窗口时退回光标所在显示器工作区。设置项 `shot_detect_mode`
  （`off` / `window` / `smart`，默认 `window`）在设置 → 截图的「目标识别」三选一。
- **截图落盘**：普通截图、长图与可选"复制/钉图同时保存"共用 `save_shot_image`：
  先按设置编码（PNG 或 JPEG + 质量 60–100），再按候选目录逐级回落
  （设置里的目录 → 系统 `Pictures/efto/Screenshots` → `~/.efto/Screenshots`），
  路径按 `shot_name_template` / `shot_long_name_template` 展开 `{date}`、`{time}`、`{datetime}`、`{seq}`，
  非法字符替换为 `_`，重名追加 `_2`、`_3`…；结果文案给出真实落盘路径。
- **长截图**：覆盖层工具栏的「长图」按钮把选区（物理像素）与 `mode`（`auto` 默认 / `manual`）交给
  `screenshot_long_start`。覆盖层**留在屏幕上**（`transparent(true)` 窗口，藏掉整屏图后只画遮罩、
  边框和状态提示），随后 `set_ignore_cursor_events(true)` 让鼠标穿透，并用
  `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` 把自己从屏幕捕获里排除；另开一个 308×44 的
  独立控制窗（`long-controls.html`，`open_long_controls`，置顶、不占任务栏，定位在选区右下角内侧）
  提供「暂停/继续」「切换为手动滚动」两个按钮，通过 `screenshot_long_status` /
  `screenshot_long_pause` / `screenshot_long_manual` 与后台会话交互。
  - **自动滚动**：后台线程 `efto-longshot`（`run_long_capture`）按选区高度的 50%（夹 40–400 物理像素）
    向目标窗口发送滚轮事件（`scroll.rs`：Windows 先 `SetCursorPos` 到选区中心再 `SendInput` 滚轮，
    macOS 用 `CGEvent::new_scroll_wheel_event2` 像素滚动；目标窗口 = 选区中心点所在外部窗口，
    复用 `detect.rs` 同源的平台后端），每步等 260ms 再抓帧；步长随实际拼接位移自适应，
    匹配失败一次且步长 >20px 时减半重试一次。
  - **状态机 `LongPlan`**（平台无关纯结构，`screenshot.rs`，单测覆盖）：有新增行 → `Scrolling`；
    连续 2 步无新增 → `Waiting`（页面刷新/懒加载）；连续 6 步无新增 → `Done`（到底/不可滚动）；
    匹配失败 → `TooFast` → 半步长重试仍失败转 `Manual` 并提示「滚得太快了，往回滚一点」；
    发送滚轮连续失败 3 次转 `Manual`；达到 `MAX_PIXELS`（3000 万像素）→ `MaxLength` 立即收尾；
    90 秒或 300 步硬上限取先到者；暂停（`Paused`，控制条按钮或 `Space` 临时热键）期间不滚轮不抓帧；
    `Manual` 为单向切换，恢复「停止滚动 2.5 秒后收尾」语义。
  - **拼接**：`scroll_delta(prev, next, w, h, band, allow_reverse)` 取顶部横带（跳过顶部 1/5 的吸顶栏；
    自动 48 行、手动 96 行）按 SAD 找位移 `d`；`None` 视为匹配失败并保留 `last_frame` 锚点以便回滚重接；
    正向把新帧底部 `d` 行追加到结果，反向（手动模式）丢弃结果末尾对应行继续拼，回滚量超过
    已拼行数则保持 `TooFast` 提示。覆盖层轮询 `screenshot_long_status` 把边框下边缘按已拼行数
    往下画，并显示 `message` 对应的本地化状态短语。
  - **收尾**：所有退出路径（到底 / 长度上限 / 手动结束 / 匹配失败 / 无滚动 / 取消）都走同一条通知链路：
    取消单独提示「已取消」；无滚动不产出空图；正常收尾与普通截图共用落盘入口（目录/格式/命名由
    设置 → 截图决定，长图默认模板 `LongShot_{datetime}`），通知里写明原因、尺寸、真实落盘路径与
    复制结果，并复制到剪贴板。
  - 限制：吸顶/吸底内容会重复或缺失；不做跨滚动容器识别（只按用户框选区域抓帧）；
    macOS 自动滚动需要「辅助功能」授权，未授权时进入长图直接进手动模式并提示原因。
- **颜色提取器**：`run_action("color_picker")` 复用截图同一套「收起搜索框 → 抓整屏」路径
  （`capture_after_hiding_main`），把冻结画面存进 `AppData.shot`，再开与截图同规格的全屏透明覆盖层
  （`color-picker.html`，Windows 一个虚拟桌面窗口、macOS 每屏一个）。页面按
  `view_w / innerWidth` 把光标位置换回图内物理像素，用离屏 canvas 取该点 RGB，显示 15×15 放大镜、
  十字线与 HEX/RGB；单击或 `Enter` 调 `color_picker_finish` 把 HEX 写进剪贴板并关窗，`Esc` 调
  `color_picker_cancel`。画面在唤起瞬间冻结，动画/视频里的颜色以冻结帧为准。
- **便签纸**：`run_action("sticky_note")` 每次新建一条便签（多条独立窗口共存），数据在
  `crates/app/src/notes.rs`（`~/.efto/notes.json`，字段
  `id/title/text/collapsed/x/y/width/height`）。窗口 `note.html`：无边框、`always_on_top`、
  可缩放、不占任务栏，标题栏拖动走 `note_drag`，标题可直接编辑、正文去抖 300ms 调
  `note_save`（同时回写窗口几何），关闭窗口即删除该条。
  下次启动在 setup 里按存储顺序恢复全部便签（不抢焦点）；宿主退出时 `RunEvent::ExitRequested`
  置 `QUITTING`，`WindowEvent::Destroyed` 见到该标记就不再删除，避免退出时把便签清空。
- **便签折叠**：`note_toggle` 把窗口缩到 `NOTE_COLLAPSED_HEIGHT`（34px，只留标题栏）或还原。
  存储里的 `height` 始终是**展开态**高度：收起前先把当前几何记下来，折叠期间 `note_save`
  只更新位置/宽度、不覆盖高度；`collapsed` 落盘，重启按收起状态恢复。
- **系统状态**：数据层在 `crates/core/src/sysstat.rs`（`SysSnapshot` 等类型、百分比与字节换算、
  差分、健康阈值，纯函数可单测），采集在 `crates/app/src/sysstat/`（`mod.rs` 编排 + `win.rs` /
  `macos.rs` 平台实现）。窗口 label `sysstat`，常驻隐藏，页面 `sysstat.html` 可见时每秒
  `invoke("sysstat_snapshot")`，隐藏即停表——不启动后台线程，没有窗口就没有 CPU 占用。
  - 差分基线（CPU 与进程 CPU 要两次采样）存在 `AppData.sysstat`，窗口反复开关不重置。
  - **读数统一是 `Reading<T>`**：`ok` / `sampling` / `not_applicable` / `unavailable{reason}`。
    任何一层都不许用 0 顶替缺失值；`compose` 在差分停摆时沿用上一轮结果而不是写 0。
  - Windows：`GetSystemTimes`（总体 CPU）、PDH `\Processor Information(*)\% Processor Time`
    （每核，实例名数字序重排后剔除 `_Total`）、`GlobalMemoryStatusEx`、`GetDiskFreeSpaceExW`、
    `GetSystemPowerStatus`、`GetAdaptersAddresses` + `GetIpForwardTable2`、`K32EnumProcesses` +
    `QueryFullProcessImageNameW`（进程名需要 `PROCESS_QUERY_LIMITED_INFORMATION` 就够）、
    显示类注册表键（型号与显存）+ PDH `\GPU Engine(*)\Utilization Percentage`（求和截断到 100）。
  - 温度的取舍：两平台都没有稳定官方接口，**本次不做**，数据模型里也不留字段。
- **剪贴板**：`clipwatch.rs` 用 500ms 轮询（不用 `WM_CLIPBOARDUPDATE`，省一个隐藏消息窗口），
  优先级 **文件列表（CF_HDROP）> 图片 > 文本**，同一份内容只记一次。启动时先读一次当前剪贴板当基线，
  所以不会把启动前的内容当成新记录。
  - 文本直接写 `ClipboardStore`；文件列表按 `CF_HDROP` 读路径（`winclip::read_files`）；
    图片先写成 `~/.efto/clipboard-images/<签名>.png`，条目只存路径与尺寸标签，缩略图由
    `clipboard_thumb` 按需生成（96px，进程内缓存 128 条）。
  - 置顶条目不参与 200 条上限与 30 天清理；其余按最近使用倒序。删除/清空历史时同步删掉图片文件。
  - 复制一条历史（文本/图片/文件列表）走 `clipboard_copy`；`Ctrl+Enter` 走 `clipboard_paste`：
    复制后隐藏主窗口，再用 `SendInput` 向唤起前的前台窗口发 `Ctrl+V`。目标窗口以更高权限运行时
    `SetForegroundWindow` 会失败，此时明确报错并保留剪贴板内容，不假装粘贴成功。
  - 窗口 `clipboard` 是 `tauri.conf.json` 里的常驻隐藏窗口。
- **锁屏**：`hide_main` 后直接 `LockWorkStation()`；返回 0 视为失败并报错（不能静默成功）。
- **窗口操作**：`tile.rs` 的 `grid_layout` / `half_layout` 是纯函数（工作区、窗口数/左右、8px 间距/边距 → 矩形），
  Win32 层用 `EnumWindows` 过滤可见、有标题、非最小化、非 `WS_EX_TOOLWINDOW`、无 owner、
  非 cloaked、非 efto 自身进程、非桌面/任务栏；网格只取搜索框所在显示器，最小化作用于所有显示器；
  最大化窗口先 `SW_RESTORE`，再用 `BeginDeferWindowPos` 批量移动（`SWP_NOZORDER|SWP_NOACTIVATE`），
  批量失败时逐个 `SetWindowPos` 并统计失败数。`Op` 枚举统一承接 grid / left / right /
  min-others / min-all / undo：前两者取「搜索框下方的窗口」（前台是 efto 时回落到 `guide::last`），
  最小化用 `SW_MINIMIZE` + `IsIconic` 复核，undo 把上一次平铺的 hwnd 与原矩形（含最大化状态）
  存在进程内 `Mutex`，只保留最近一次。CLI 的 `tile-windows --mode … --dry-run --json` 复用同一层。
- **快捷键指南**：`core/src/shortcuts/data/*.json` 用 `include_str!` 嵌入每个应用一份 JSON
  （Windows、Office、浏览器、VS Code、Photoshop、Figma、IDEA、Trae），
  `resolve(exe)` 未命中时回退 Windows 通用数据；用户覆盖在 `~/.efto/shortcuts/<exe>.json`，
  同名分组按 `keys` 合并、用户优先。`winproc::foreground` 在热键按下、搜索框显示前记录前台窗口，
  `guide` 模块保存它（跳过 efto 自身），执行工具时复核窗口仍存在，再打开常驻隐藏的 `shortcuts` 窗口。
  `import_set` 供 CLI `import-shortcuts` 使用：先校验（app.name/exe、分组非空、keys/action 非空、
  组内 keys 去重、exe 不能含 `/\:*?"<>|`），再与目标文件合并（同名分组 + keys 忽略大小写，
  导入数据优先），统计 added/updated 后用 `fsutil::write_atomic` 落盘；`--dry-run` 只算不写，
  目标文件解析失败则拒绝覆盖。
- **片段**：数据在 `core/src/snippets.rs`（`~/.efto/snippets.json`），搜索侧只在**关键词与输入整串相等**
  （trim、大小写不敏感）时产出一条 `ItemKind::Snippet` 行（分数 720），不做前缀/子序列匹配，
  以免日常输入被片段劫持。正文支持 `{date}`/`{time}`/`{datetime}`；`Enter` 复制展开结果并在有前台窗口时
  延迟粘贴回去。不做系统级逐字键盘钩子。设置页新增"片段"页负责增删改与保存。
- **文件动作 / 文件缓冲**：搜索结果里的文件行带 `⋯`，`Tab` 打开主窗口内的动作菜单，
  支持打开、打开方式、在资源管理器中定位、复制路径、复制文件、加入缓冲、删除到回收站；
  `Ctrl+Enter` 直接加入缓冲。缓冲由 `Shared.file_buffer` 持有（去重、上限 100），
  `files` 窗口批量复制/移动/删除/清空。删除统一走 `SHFileOperationW` + `FOF_ALLOWUNDO`。
- **通用动作**：第二个全局热键（默认 `Ctrl+Alt+Space`，设置页可关/可改，与唤起热键冲突时自动换一个）
  触发 `universal::capture`：记住前台窗口 → `SendInput` 发 `Ctrl+C` → 读剪贴板文本 →
  打开常驻 `actions` 窗口。动作固定为复制、粘贴回前台、网页搜索；内容像链接或已存在路径时追加"打开"。
  抓不到选中文本时窗口显示空态提示，动作执行返回明确错误。
  当 `Settings::models` 非空且注册表里有 `translate` / `ai-chat` 插件时，另有选中文本时追加
  "翻译"与"AI 追问"：翻译通过 open_plugin 打开 translate 专用窗口并自动翻译选区，
  AI 插件自行打开 UI 并通过 `onPluginEnter` 的 payload 预填选中文本；执行前复核模型与插件，
  菜单过期时返回明确错误而不是静默失败。
- **划词翻译热键**：第三个全局热键（Windows 默认 `Ctrl+Alt+T`、macOS 默认 `CmdOrCtrl+Alt+T`
  即 Command+Option+T；设置 → 启动器 可改，留空即不绑定）
  触发 `universal::translate_selection`，走与通用动作相同的抓取方式（记住前台窗口 → `SendInput`
  发 `Ctrl+C` → 读剪贴板），但**不弹动作菜单**：抓到文本后拼成 `翻译 <文本>`，经
  `windows::show_main_prefill` 显示主窗口并推 `main:prefill` 事件，页面写入输入框、
  发起一次搜索并在唯一命中是插件行时自动执行，结果内联在搜索框下方。
  **先查权限再抓取**：缺辅助功能权限（macOS）时按 `PrefillIssue::NoPermission` 直接失败，
  不进入抓取流程——否则"剪贴板没变"会把"没授权"谎报成"没选中"。
  抓取前后各读一次剪贴板，文本没变就视为"没抓到选区"（`PrefillIssue::NoSelection`，
  `Ctrl+C` 无选区时多数应用不改剪贴板），此时只填触发词并提示，**不**拿旧剪贴板充作选区；
  超过 8192 字符截断并补省略号。
  该热键与唤起热键/通用动作热键冲突时由 `Settings::normalize_selection_translate` 退到默认值、
  再退备用键位，仍冲突则置空；单项热键与它冲突的直接丢弃。
- **单项热键**：`settings.tool_hotkeys` 把工具 id 映射到 Tauri 加速键，默认 `Ctrl+Alt+1..7`
  依次对应 `config::DEFAULT_TOOLS`（颜色提取器/便签纸不默认占用热键）；默认值挂在 `Settings::default()` 上（`#[serde(default)]` 只补缺失字段），
  设置页清空后保存的是显式空表，不会被重新补回，否则"解绑"永远无效。
  `hotkey::rebind` 在注册唤起热键与
  通用动作热键之后逐个注册，回调里 `ShortcutState::Pressed` 时把 `run_action` 投到独立线程
  （锁顺序与线程约束不变，主线程只做窗口消息）。空键、未知工具、与另外两个热键重复的组合在
  `normalize_tool_hotkeys` 阶段丢弃；`Shortcut::from_str` 或系统注册失败的组合只写日志，不影响其它热键。
  设置页的输入框是"按键捕获"：`keydown` 拦截默认行为，把 `e.code` 归一成 Tauri 写法
  （`KeyA`→`A`、`Digit1`→`1`，其余直接用 Code 名），裸字母/数字必须带修饰键，Backspace/Delete/Esc 清空。

### 网页搜索（`core/src/websearch.rs`）

自定义搜索引擎是 `WebSearch { keyword, name, url }`，`url` 必须含 `{q}`（`http`/`https`）。
默认内置 `b`（百度）、`g`（Bing）、`gh`（GitHub）、`wiki`（维基百科），设置页可增删改。

输入 `g rust 生命周期`：用第一段空白切出关键词与正文，关键词大小写不敏感等于某个引擎的
`keyword` 且正文非空才触发。单独输入 `g` 或 `g ` 不执行搜索，只补一条 850 分的
`websearch_hint` 提示行（`HitPayload::Action`，`Enter` 由宿主回一句用法）：它不短路本地结果，
分数也压在前缀匹配的应用（约 900）之下，所以只做提示、不抢位。
命中后在 `service::query` 里**短路**所有本地源，只返回一条 780 分的 `HitPayload::WebSearch`，
`Enter` 由宿主 `shell_open` 打开。本地完全无结果且 `web_search_fallback` 开启时，
追加一条 300 分的兜底结果（`web_search_engine` 指定引擎，找不到就退回列表第一项），
所以兜底永远排在真实结果之后，不会抢位。`search_files` 对网页搜索前缀同样早退，不触发 Everything。

### 系统命令（`core/src/system.rs` + `crates/app/src/system.rs`）

只在整串精确等于关键词时出结果（高分模式会误伤 `sleep timer`、`重启电脑` 这类输入）：
`sleep`/`睡眠`、`restart`/`重启`、`logout`/`logoff`/`注销`、`emptytrash`/`清空回收站`、
`screensaver`/`屏保`。分数 690，低于应用精确匹配，属于"填空位"的来源。

`HitPayload::SystemAction` 只带 action id；宿主 `system::run` 先隐藏主窗口，
破坏性动作（重启/注销/清空回收站）弹原生 `MessageBoxW` 确认，取消返回 `已取消`。
执行分别是 `SetSuspendState`、`ExitWindowsEx(EWX_REBOOT/EWX_LOGOFF | EWX_FORCEIFHUNG)`、
`SHEmptyRecycleBinW`、`WM_SYSCOMMAND + SC_SCREENSAVE` 广播；重启前先启用
`SeShutdownPrivilege`，失败与非 Windows 场景都明确报错，不静默成功。

### 搜索结果图标（`crates/app/src/icons.rs`）

`SearchHit.icon` 一律是文件系统路径（开始菜单存目标 exe、扫描器存 exe、注册表存 `DisplayIcon`、
插件存 `plugin_root + manifest.logo`），前端渲染时按需向宿主要图标：

- 前端只对**当前可见结果**调 `icon_for`，并各自缓存 `path -> data URL`（`null` 表示取不到、不再重试）；
  同一路径的重复行由 `paintIcon` 一次性替换。
- 宿主 `AppData::icon_for` 再包一层进程内缓存（上限 512，超限清空）；取不到返回 `None`，
  前端保留原有的首字母头像，不会出现破图。
- 取图两条路：插件 logo 本身是 `.png` 就直接 base64 透传（否则系统只会给一个通用图片图标）；
  其余走 `SHGetFileInfoW(SHGFI_ICON | SHGFI_LARGEICON)` → `GetIconInfo` → `GetDIBits`(32bpp，自顶向下)
  → BGRA 换 RGBA。老式图标 alpha 全 0 时用 AND mask（1bpp，`bit=1` 为透明）反推 alpha。
- 每次都 `DestroyIcon` / `DeleteObject` / `DeleteDC`，并把像素编码成 PNG data URL —— 前端拿到的
  是自包含字符串，不依赖协议与文件生命周期。

### 内联文件检索（`search/everything.rs` + `core/src/exec.rs`）
Everything 是**一等搜索源**，和 `calc`/`clock` 同一条路：结果直接进下拉框，不弹插件窗口。
**没有魔法前缀**：输入 ≥2 个字符就查（单字符会命中海量文件）。
行是 `ItemKind::File` + `HitPayload::Open`，所以走"单击选中、双击/Enter 打开"，不参与"单击复制"。
分数 160 起按相关度递减，必须低于应用条目的最低分（≈234）：文件只填空位，不抢位次。
GUI 侧走独立异步命令 `search_files`（`spawn_blocking`），晚到的文件行追加在应用结果之后；
es 侧超时 1s（`-timeout 1000`）、进程上限 1.2s，不可用时静默返回空（可用性看设置页）。

设置页的 Everything 区块除自动下载 / 手动安装外，还提供「让 Agent 帮我安装」：宿主不静默装环境，
而是按当前状态生成一段提示词（官方来源、锁定的 sha256、目标路径 `~/.efto/tools/es/es.exe`），
经 `copy_to_clipboard` 复制到剪贴板，由用户粘贴到能执行本机命令的 Agent 对话里完成安装。
安装动作仍由用户确认的 Agent 执行，宿主只负责描述事实与目标。

### macOS 的文件检索范围（`search/spotlight.rs`）

与 Windows 的 es.exe 通道不同，macOS 用系统自带的 `mdfind`，因此**没有"安装/校验"环节**：
`exec` 白名单里它是绝对路径条目（`/usr/bin/mdfind`，免摘要），安全性靠参数白名单。

查询由「若干 `-onlyin <绝对目录>` + `-name <查询词>`」组成（`-onlyin` 必须是绝对路径，
否则会被 mdfind 按当前目录解释，等于让调用方间接扩大范围）。目录来自
`Settings::effective_file_search_dirs()`（唯一事实源）：

1. 默认 `~/Desktop`、`~/Documents`、`~/Downloads` 中**存在**的那些；
2. 用户在设置页追加的 `settings.file_search_dirs`（必须绝对路径且存在，否则丢弃）；
3. 去重后默认目录在前、追加目录在后。

一个目录都没有时 `hits()` 直接返回空，**不退化成全盘检索**。
设置页通过 `file_search_status` / `add_file_search_dir` / `remove_file_search_dir`
三个命令读改这份配置，显示的目录与实际检索的目录必须一致。

多个 `-onlyin` 是 OR 语义且可合并成一条命令（实测比逐目录调用快 3 倍）。
结果仍要过 `is_noise()`：垃圾桶、`node_modules`、`.git`、`~/Library` 下的
Caches / Application Support / Containers 一律丢弃（这些不是"用户文件"）。

设置页在 macOS 上展示「文件检索（Spotlight）」只读状态（`file_search_status`
命令给出通道、可用性与目录列表），Everything 区块只在其它平台显示。

### 浏览器收藏夹（`core/src/bookmarks.rs`）
**默认关闭**，只有设置里打开 `enable_bookmarks` 才会被传入搜索管线。打开后读取
`%LOCALAPPDATA%` 下 Chrome / Edge 每个 Profile 的 `Bookmarks` JSON，按文件 mtime 缓存，
收藏夹变动后下一次搜索自动重建。只收录 `http`/`https` 书签（`javascript:` 等直接跳过），
行是 `ItemKind::Bookmark` + `HitPayload::Open`，回车用默认浏览器打开；同一 URL 只保留一条，
分数乘 0.8，保证同等匹配下应用 / 插件 / 内置动作排在收藏夹之前。

### 受限外部程序执行（`core/src/exec.rs`）

同一个执行器被两处使用：上面的内联源，以及插件能力 `efto.exec`（目前没有一方插件用它，
保留是因为它已被完整测试、也是后续插件的基础能力）。
它是本项目唯一能拉起外部程序的地方。它的安全边界是分层的，缺任何一层都还能被绕过，所以四层都在：
白名单名字（拒绝 `path`/`command`/`shell`/`cwd`/`env` 字段）→ 候选文件逐个 sha256 校验
（不匹配就报错，绝不降级执行）→ 参数数组直接进 CreateProcess（不经 shell）→
参数内容拦截（es 的 `-export-*`/`-set-run-count`/`-save-settings`/`-instance` 全拒，
且先归一化再比，因为 es 允许省略选项内部连字符）。
GUI 与 CLI **共用同一个 `exec_capability` 入口**：两处各写一份校验迟早漂移，
这个项目的 `EFTO_PLUGIN_DIRS` 就踩过一次"CLI 认、GUI 不认"。

### 插件脚本运行时（`core/src/exec.rs` 的 `run_script` / `probe_interpreter`）

`efto.node.run` / `efto.python.run` 与 es 共用进程收尾逻辑 `spawn_and_collect`
（stdin 关闭、stdout/stderr 各截 1MB、超时 kill、按控制台代码页解码），但安全模型不同：
解释器是用户在 **设置 → 运行时** 里配置的本机 Node/Python，不可能有固定 sha256，因此换成三条约束：

1. **路径只来自设置**：`runtime_capability` 从 `Settings::node_path` / `python_path` 取解释器，
   插件参数里出现 `path`/`interpreter`/`program`/`command`/`shell`/`cwd`/`env`/`file`
   直接拒绝 —— 否则这个能力就成了任意程序执行。路径为空时，宿主在启动（以及打开运行时设置页）
   会用 `exec::detect_on_path` 按 PATH 顺序探测 `node.exe` / `python.exe` 等固定文件名，
   首个 `--version` 通过者写回 settings.json；已配置的路径永不覆盖，用户仍可改成别的解释器。
   macOS 上 Finder / Dock 启动的 app 不继承 shell 的 PATH（不执行 rc 文件），因此在进程 PATH
   之后还会追加 `/opt/homebrew/bin`、`/usr/local/bin` 两个兜底目录；进程 PATH 的顺序不变，
   兜底只补在后面。
2. **同一判据**：设置页"检测"、保存后的状态展示、调用时的失败都走 `probe_interpreter`
   （`--version`）与同一条 `resolve_interpreter`，不存在"显示可用但跑不起来"。
3. **可控成本**：默认 10s、上限 60s，`-e`/`-c` 单参数传源码不落盘，cwd 固定为插件根目录。

GUI 与 CLI 共用 `runtime_capability`，CLI 的解释器同样从 settings.json 读。
设置页的 Node.js / Python 卡片在未就绪时同样提供「让 Agent 帮我安装」：按平台（Windows 用
`winget`、macOS 用 Homebrew）生成安装提示词并复制到剪贴板，用户粘贴到 Agent 对话后按返回的
解释器路径回到设置页「检测」。宿主不代装、不改 PATH。

## 插件运行时（crates/jsrt）

### 执行看门狗（`crates/jsrt/src/watchdog.rs`）

独立线程不能自行结束死循环，超时返回也不代表执行已停止，所以每一次 JS 进入都受看门狗约束：

- **连续执行限时**：`eval_guarded` / `dispatch_guarded`（入口求值、`__efto_dispatch`、定时器）
  进入时领一个**代次**（`begin_exec`）并把代次连同 `IsolateHandle`（`TerminateHandle`）交给
  全局调度线程；默认 3 秒（`DEFAULT_EXEC_TIMEOUT_MS`）到点调用 `terminate_execution()`。
  线程在等事件（空闲 UI、等用户输入）**不在执行里**，不计时。
- **旧计时器不得终止下一次调用**：计时器醒来先比对 `current_exec_gen() == token`，不符即什么也不做；
  执行结束 `finish_exec` 清掉当前代次。
- **能力请求限时**：每个异步能力调用 `arm_capability`（默认 2 分钟，`DEFAULT_CAP_TIMEOUT_MS = 120_000`）；
  请求里带 `timeoutMs`/`timeout_ms`/`timeoutSecs` 时沿用它的期限（+2 秒余量，上限 10 分钟）。
  到点由看门狗回一条 `Reply{ok:false}` 让 Promise reject，同时把该 id 记入作废集合；
  **之后到达的宿主结果按 id 丢弃**（`dispatch_guarded`），所以只失败一次、迟到回调无效。
  拒绝原因报告该请求实际采用的等待上限，不套用默认值或连续执行上限；不宣称撤销已产生的外部副作用。
- **终止后废弃实例**：被终止的实例退出事件循环（isolate 随线程释放），挂起的 Promise 回调一起释放；
  下次唤起按新实例重建（`PluginRuntime::start` 幂等，`stop` 之后再 `start` 即可）。
- **可区分的错误**：`JsError::Script` 消息含「执行超时（看门狗…）」/「能力调用等待超时（看门狗…）」；
  GUI 的 `plugin:error` 事件带 `timeout: true` 字段并走专门文案（`main.plugin.timeout`）；
  CLI 的 `plugin-run --json` 给 `exec_timeout` / `capability_timeout` 布尔字段，执行超时退出码为 `4`
  （与普通失败的 `1` 区分）。
- 测试钩子：`PluginRuntime::set_exec_timeout_ms` 可缩短超时；`pending_capabilities` 观察在途请求。

插件进入运行时之前有两道闸门，都只影响"能不能被搜到 / 被唤起"，不影响是否列出：

| 闸门 | 依据 | 不满足时 |
| --- | --- | --- |
| 平台 | 清单 `platform`（插件级与 `cmds[].platform`） | `cli plugins` 标注"不支持当前平台"；`plugin-run` 报 `unsupported_platform` |
| 宿主版本 | 清单 `engines.efto`，只支持单条比较（`>=` `>` `<=` `<` `=`） | `cli plugins` 标注"宿主版本不匹配"并给出原因；`plugin-run` 报 `host_version_mismatch` |

两者都走 `PluginDescriptor::usable()`（启用 + 平台 + 宿主版本），`registry.get()` 与 `search()`
共用这一个判据，因此不存在"搜索不到但能唤起"或反过来的分叉；`registry.plugins()` 仍返回全量，
设置页据此展示停用原因。`engines.efto` 语法不认识时按不兼容处理（明确报错，不静默放行）。

```
spawn(plugin)
  └─ 线程 efto-plugin-<id>
       ├─ v8::Isolate::new()            1 插件 = 1 isolate
       ├─ Context + install_globals     注入 3 个原生函数
       ├─ eval(PRELUDE)                 efto API 垫片（纯 JS）
       ├─ eval(env) + eval(入口 CJS 包装)
       └─ loop { recv_timeout(最近定时器) → dispatch → perform_microtask_checkpoint }
```

三个原生函数就是全部边界：

| 函数 | 语义 |
| --- | --- |
| `__host_call(module, method, argsJson) -> resultJson` | 同步。JSON 文本进出，一次覆盖对象/数组/标量，不为每种类型写 Handle 转换 |
| `__host_call_async(id, module, method, argsJson)` | 立刻返回；流式能力可多次回投 `HostEvent::Stream{id,delta}`，最终以 `HostEvent::Reply{id,ok,result}` 收尾 |
| `__run_module_source(module, path, req) -> bool` | require：宿主读文件+转译，这里在**同一个 isolate** 里编译成 factory 并调用（因此不需要 eval/new Function） |

为什么每插件一个线程：V8 的 isolate 是单线程所有权模型，插件死循环时需要能单独 dispose/terminate；一线程一 isolate 也让"当前插件上下文"可以放 thread_local，原生回调就不需要从 isolate 里捞状态（rusty_v8 152 的 `GetIsolate` 是 `pub(crate)`，外部拿不到）。

回调是普通 `fn`（rusty_v8 用 `MapFnTo` 接受），没有捕获；当前插件从 `thread_local` 取。定时器表放在 `PluginShared`，事件循环用"最近到期时间"当 `recv_timeout`，因此不需要额外调度线程。

### 插件 UI 窗口的三条硬约束

1. **窗口创建必须在独立线程上**，不能在 `run_on_main_thread` 闭包里、也不能在同步 Tauri 命令
   的主线程上直接调 `build()`。Tauri 的 `build()` 会把创建动作投递到主线程并同步等结果；
   而 WebView2 初始化的完成回调又需要主线程跑消息循环 —— 两边互相等，就是白屏 + 整个应用卡死
   （`open_plugin_ui` 固定 spawn `plugin-ui-open` 线程）。
2. **消息有两个方向，别合成一个方法**：`ui.ipcMessage` 是 UI → main（投递给插件的
   `onMainMessage`），`ui.postMessage` 是 main → UI 页面（`plugin:message` 事件）。
   曾经主进程侧误用了前者，消息被投回自己。
3. **窗口没建好时的消息要排队**，并由页面握手触发补发：SDK 注册好 `plugin:event|listen`
   之后调 `plugin_ui_ready`，宿主才把队列发出去。`on_page_load` 太早，实测会丢。

宿主自动打开和插件主动调用 `showUI` 共用 `Opening`。先按窗口标签占位再查现有窗口，创建期间合并同标签请求，失败时释放占位允许重试。

### 插件文本文件读写（`app/src/fileapi.rs`）

插件的 main 没有 `fs`，UI 也拿不到文件字节；需要读写的插件走宿主受限 API：

- 授权集合 `FileGrants` 按插件 id 保存 canonical 路径。只有两个来源：`plugin_pick_files`
  返回的选中项，以及系统拖拽落在 `plugin-ui-*` 窗口上的路径（`lib.rs` 的
  `WindowEvent::DragDrop`）。未授权路径一律拒绝，插件不能自己拼路径读任意文件。
- `plugin_file_read` / `plugin_file_write` 只接受普通文件、UTF-8 文本，上限 8 MiB；
  读取时去 BOM，写入复用 `efto_core::fsutil::write_atomic`（临时文件 + 替换），失败明确报错。
- `plugin_file_save_as` 弹原生保存框，取消返回 `null`；保存成功后把用户选中的路径加入授权，
  因此“另存为”之后可以继续直接保存。
- UI 侧对应 `efto.file.read/write/saveAs`，接口说明见 `docs/plugin-development.md`。

### 插件能力：局域网文件共享（`plugins/file-share`，纯插件 + Node）

宿主**不再**实现文件共享：旧的 `crates/app/src/share.rs` 与 `efto.share` 能力已删除。
共享服务由插件自带的 Node 脚本 `plugins/file-share/service.js` 提供：

- 数据口默认 `0.0.0.0:5421`（0 = 随机端口），另尝试 `[::]`（`ipv6Only`），成功且存在非回环
  IPv6 地址时才返回 `urls6`；控制口固定 `127.0.0.1:5422`，令牌走查询串。
- 只暴露调用方显式给出的路径：相对片段逐段拒绝 `..` / 分隔符 / 盘符，`realpath` 后再校验前缀，
  越界一律 404；支持 `GET`/`HEAD`、单区间 `Range`、目录浏览、RFC 5987 中文文件名。
- main.js（内嵌 V8）只做编排：用 `efto.node.run` bootstrap 拉起 detached 的 `service.js`，
  再通过控制口执行 `start/stop/status`；UI 协议与 kv 结构不变。
- 生命周期：UI 关闭即 `stop`；数据口在跑时 main 每 45s heartbeat，服务超过 120s
  没有控制请求就自动停止共享（应用被强杀时不会留下对外服务）；无数据口 30 分钟后进程自退。
- 因此该插件**依赖本机 Node**：设置 → 运行时 未配置/检测失败时不可用。

### 插件能力：Windows hosts 写入（`core/src/hosts.rs` + `app/src/hosts.rs`）

`efto.hosts.read/save` 分成两层：`core` 只做纯逻辑（解码、逐行校验、按原编码写回），
`app` 负责提权与落盘。这样校验规则可以脱离 Windows/UAC 单测，GUI 与 CLI 共用同一条路径。

- **编码**：hosts 不是 UTF-8 文件。先按 UTF-8 解码，失败回退 `GetACP()`（zh-CN 为 GBK）；
  保存时沿用读取时的编码，`WideCharToMultiByte` 检测到不可表示字符就报错，不写 `?`。
- **校验**：启用行必须是 `IP 主机名...`；`#` 后紧跟合法 IP 的行按禁用条目校验；
  错误带行号、一次最多列 20 条。
- **提权**：非提权侧把内容写进 `~/.efto/uac/request-*.json`，用
  `ShellExecuteExW(verb="runas")` 拉起 `efto.exe hosts-apply <request>` 并
  `WaitForSingleObject`（120s）。提权侧重新校验 → 备份 `hosts.efto.bak` →
  原地写入（truncate + 写 + flush）→ 写 `<request>.resp.json`。
- **为什么不用"临时文件 + 原子替换"**：端点安全软件（如 aTrust）会把
  `MoveFileExW` 替换式写入判定为篡改，先落一份 `hosts.bak_<时间>` 快照再把文件回滚成
  受保护版本，表现为"保存成功、重新加载还是旧内容"。原地写入与记事本等编辑器保存一致，
  不被拦。代价是写入过程中断会留下半截文件，因此备份必须在写入之前完成。
- **写后复验**：写完 `sync_all` 后等待 1s 再读回比对；不一致就回
  "写入 … 后被回滚：写入 N 字节，读回 M 字节"，让插件显示错误而不是"已保存"。
  回滚不是同步发生的，立刻读会永远验通过；1s 也抓不住更晚的回滚，只能覆盖"刚写完就被换回"。
- **边界**：提权侧只接受数据目录 `uac/` 下的请求，响应路径由请求路径推导，目标固定为系统
  hosts —— 请求 JSON 里没有"写哪里"的字段。`save` 在 `is_async_module` 里，走能力线程池，
  不会卡住插件 isolate；UAC 取消（1223）立即返回明确错误，不靠超时判断。
- 兼容性说明：如果 UAC 提权到的是**另一个管理员账户**，`%APPDATA%` 会不同，提权侧会拒绝请求。
  普通个人机器（当前用户即管理员）不受影响。

### 插件脚手架与开发模式（`core/src/plugins/scaffold.rs` + `cli` 三个子命令）

给插件作者的最短路径，**不依赖 Node**（TS 由内嵌 SWC 直接剥离，与运行时同一条规则）。

- `efto-cli plugin-init <目录> [--id 名字]`：生成最小可运行插件 —— `efto-plugin.json`
  （`main` 指向 `main.ts`、`cmds[0].cmd` 是唤起关键字）、`main.ts`（只用类型注解与 `interface`，
  刻意避开 enum/装饰器/JSX）、`README.md`、`efto.d.ts`（SDK 类型引用）、`logo.png`
  （64×64 透明底圆角，由 `logo_png_bytes` 用最小 PNG 编码器写出：stored deflate + CRC32，
  不引入 image crate）。**目标目录非空一律拒绝**（列出已有条目，一个字节都不改）。
- `efto-cli plugin-check <目录>`：复用 `manifest::load_descriptor` 与 `jsrt::transpile_ts`，
  校验清单、入口存在性、TS 转译与清单声明的 `logo` 文件。TS 语法错误带
  `at …:行:列` 与源码片段；`enum`/带值 namespace/装饰器/JSX 按运行时同一规则报错。
  任一问题 → 非零退出并逐条列出 `problems`。
- `efto-cli plugin-dev <目录> [--wait-ms N]`：轮询目录指纹（路径 + 修改时间毫秒 + 长度，
  跳过 `.` 开头的隐藏项与 `node_modules`）做**变更合并**；一轮里校验通过才执行
  `stop(旧实例) + start(新实例)`，并且替换后断言活动实例数为 1；校验失败**保留最后可用版本**
  （runtime 里不动旧实例）。每次输出 `{ ok, stage, files, problems, elapsed_ms }`，
  `stage` 取 `manifest` / `transpile` / `restart` / `start`。退出（Ctrl+C 或 `--wait-ms` 到期）
  立刻 `stop` 并结束进程 —— 监听只活在本进程里，不留下后台线程。
- 开发模式**不绕过权限**：它用的是与 GUI 同一份 `CliHost` 能力实现与 `Host` trait。

### 插件权限与授权边界（`core/src/plugins/grants.rs` + `host.rs::check_permission`）

**不是 OS 沙箱**：这只是一个宿主能力的授权边界 —— 插件没声明、用户没授权、或授权被撤销的能力，
执行端统一拒绝。六类权限（`Permission`）：`network` / `exec` / `file` / `clipboard` / `context` / `ui`。

- **能力归属表只有一份**：`grants::permission_for(module, method)`。`TauriHost::call`、
  `TauriHost::call_async`、`CliHost::call`、`CliHost::call_async` 与 `fileapi` 的
  `plugin_file_{read,write,save_as}` 全部查它 —— 不存在「JS 拦了 UI 没拦」。
  受控映射：`ai.{chat,ocr,models}`→network；`efto.exec` / `runtime.run` / `hosts.save`→exec；
  `hosts.{path,read}`→exec（读系统 hosts 与写同属系统文件能力）；
  `file.{read,write,saveAs}` / `shell.{openPath,showItemInFolder,openExternal}` /
  `redirect.to` / `system.imagePreview`→file（后者按调用方给的路径读任意文件）；
  `system.{copyText,pasteText,pasteImage,sendToFocusWindow}`→clipboard；`ui.{showList,showForm}`→ui。
  **判定只有一处实现**：宿主侧 `AppData::check_permission(plugin, perm)` ——
  `host`（JS 与 UI 通道）、`actions::recheck`（动作复查）、`workflow`（每步复核）都调它。
  插件未知 / 已停用 / 平台不匹配时 **fail-closed**（拒绝，不出现「查不到根目录就放行」）。
  UI 侧的 `plugin_redirect` 也先反查窗口来源插件再过能力表（之前两者都没做）。
  授权类命令（`approve_plugin_grants` / `revoke_plugin_grants` / `plugin_sources_*`）只接受
  宿主自己的窗口：插件 UI 页面能 invoke 任意自定义命令，必须被 `require_host_window` 挡住。
  `db.*` / `notify.*` / `module.resolve` / `output.set` / `search.setItems` / `broadcast` /
  `ui.showUI` 等**不受控**（默认放行），但其中的原生能力已按上表受控。
- **清单声明**：`efto-plugin.json` 的 `permissions`。未知取值在清单解析阶段**明确报错**
  （不静默忽略）。`permissions` 字段**没写** = 旧插件，`permissions_declared=false` → 待审；
  显式写 `[]` = 声明「不需要任何受控能力」，不是待审。
- **授权按 id + 内容摘要**（`GrantsFile`，落盘 `~/.efto/plugin-grants.json`）：摘要由
  `content_digest(root)` 算（清单与源文件的相对路径 + 内容 sha256，跳过隐藏文件与 `node_modules`）。
  普通插件换摘要需重新确认。新授权记录保存用户排除的权限 `denied`，跨可信版本保留。
- **可信自带插件**（[规格](specs/2026-12-28-trusted-bundled-grants.md)）由 `app/src/plugin_trust.rs` 判定。
  构建时对随附目录生成完整 SHA-256 清单，包括依赖、隐藏文件。发布时必须使用相同目录打包。
  运行时核对实际位置和内容。官方更新使用已验签解包目录的完整摘要，启动确认后才生效。
  同名覆盖不获信。显式登记的开发插件绑定本机真实路径和 ID，联接改指不能继承。
  可信版本默认开放新增声明，保留整体撤销与单项禁用。旧记录范围不明时仅保留原授权并提示复核。
  GUI、CLI、设置页及 Agent 终端共用判定，终端另行判定只读范围，其余逐条确认。
- **三种拒绝各不相同**：`Undeclared`（未声明）/ `NotGranted`（未授权）/ `DigestChanged`（内容变了），
  消息分别指向「补清单」「去设置页确认」「重新授权」，插件侧拿到的都是 Err。
- **CLI 非交互不挂起**：`CliHost::check_permission` 同样判定，但无弹窗通道 —— 未授权直接返回
  明确错误；`efto-cli plugin-grant <id> --permissions a,b` / `--revoke` 负责批准与撤销，
  无参数列出 `trust_source`（来源）、`default_granted`（可信身份）、`default_open`（实际默认开放）、
  `revoked` 和 `pending_review`。开发登记方法见[插件开发](plugin-development.md)。
- **设置页**展示实际来源、声明与已授权范围，提供复核和撤销。只能批准声明过的能力。
- **伪造来源无法绕过**：UI 侧的插件 id 从窗口 label 反查（`ui::plugin_of`），不接受前端传入；
  直接调用命令同样会过 `check_permission`，所以绕过前端也没用。

### 统一结果动作（`core/src/actions.rs` + `app/src/actions.rs`）

文件动作、窗口菜单与通用动作原本各自一套。现在收敛成**一份描述 + 一个调度**：

- **描述**（`Action`）：命名空间 ID（`<namespace>.<name>`，如 `file.open` / `window.focus` /
  `selection.copy`）、标题（i18n key + 默认中文）、适用类型（`TargetKind`：app / file / window /
  selection）、来源（内置 / 插件 id）、所需能力（可选 `Permission`）、说明。
  ID 合法性 `is_valid_action_id`（小写字母、数字、`-`、`_`，恰好一段 `.`）。
- **排序**：`ActionRegistry::for_target` —— **内置在前，同组按稳定 ID 字典序**。与插入顺序无关，
  可测可复现。
- **插件动作只来自清单**（`efto-plugin.json` 的 `actions`）：`ActionRegistry::from_manifest`
  是纯数据解析，**不运行插件做枚举**。重复 ID（跨插件或与内置）一律拒绝注册并告警。
- **执行前复查**：`check_execute`（core 纯函数）→ 动作存在 / 目标还在（文件被删、窗口已关）/
  插件启用 / 权限仍够（复用 `plugins::grants` 同一条判定）。四种失败各有 `ExecCheck` 变体与消息。
  `app::actions::recheck` 提供宿主侧的四个查询来源。
- **前端**：
  - 文件行：`Tab` 展开菜单，ID 与 `file_action` 的短名一一对应
    （`file.add_buffer` ↔ `add_buffer`，由测试 `file_buffer_short_names_match_unified_action_ids` 守住）；
    `Ctrl+Enter` 仍快速「加入文件缓冲」；`Enter` 仍是原默认动作（打开）。
  - 窗口行：`Tab` 展开统一动作菜单（内置 `window.focus` 等 + 插件动作）；`Esc` 退一级并恢复
    展开前的选中行（`rowMenuRestore` 快照 hits 与 active）。
  - 已有专用键位优先：预览（Shift）、Alt+N、Ctrl+Enter、文件菜单的既有路径都没变。
- **命令**：`result_actions(target)` 列出动作；`result_action_check` 复查；
  `result_action_run` 执行插件动作（先复查再转 `onPluginEnter(cmd="action:<id>")`）。
  内置动作仍走原通道（`file_action` / `actions_run` / `invoke_hit`），默认操作不变。

### 跨插件显式内容传递（`core/src/plugins/pipeline.rs` + `app/src/pipeline.rs`）

**单步、手动、不自动串联**：插件 A 提交一条带类型的结果，用户从「下一步」里选接收方 B，
B 领取**一次**。不开放任意插件互调、不做自动流水线。

- **模型**（core）：`ContentKind`（`text` / `file` / `image`）、`OfferBoard`（只保留**一条**
  待领取引用 —— 队列只会扩大重放机会）、`Offer{id, from, kind, label, bytes, created_at, content}`。
  `offer` 校验类型与内容一致（文本 ≤ 1 MiB，不受理空文本）、新提交**替换**旧引用并清掉接收方绑定。
- **接收者声明**：清单 `accepts: ["text"]`；`parse_accepts` 未知取值**明确报错**（不静默忽略）。
  空/缺失 = 不接受任何传递（不出现在候选列表里）。
- **两步：绑定 → 领取**。`bind_receiver(id, receiver, accepts, enabled, now)` 绑定「来源 / 目标 / 引用」，
  拒绝：引用不存在/过期、接收方是生产者自己（`SamePlugin`）、类型不接受（`KindNotAccepted`）、
  接收方已停用（`ReceiverDisabled`）。`take(id, receiver, accepts, now)` **只允许被绑定的接收方**，
  跨插件重放报 `NotTheReceiver`（消息写明"重放被拒绝"），**消费后引用立即消失**（再领 = NotFound）。
- **失效**：取消（`cancel`）、过期（`REF_TTL_SECS = 60`，`expire_due` 每秒轮询）、
  生产者停用/卸载（`drop_from`）都让引用与绑定一起失效；挂起的 `take` 拿到明确错误。
- **正文不进日志**：`tracing` 只记 `id / from / kind / bytes`；`state()` 给前端的投影也只含
  `kind / label / bytes / age_secs`，**不含正文**（测试断言这一点）。
- **宿主侧**（app）：`pipeline::offer` 校验参数与路径授权（文件/图片必须是用户挑选/拖入过、
  或插件目录内的路径）、`receivers_for` 按 `accepts` + `usable()` 过滤、`begin_take` 挂起
  （`Shared::pipeline_take` 只留一个挂起请求）、`bind_receiver` 结算挂起的领取、
  `spawn_pipeline_gc` 每秒清理过期。
- **权限**：`pipeline.offer` / `pipeline.take` 归 `context` 权限（与"接收上下文"同一档），
  受控能力表照常生效。
- **文件/图片只传引用**：传的是路径字符串，不复制、不移动、不改写原件（测试断言字节与位置不变）。

#### 下一步菜单（spec 2026-12-27-pipeline-next-menu）

- **前端**：插件输出行（`kind === "output"` 且 `source` 为 `plugin:<id>`）上按 `Tab` 打「下一步」菜单：
  只列兼容 / 已启用 / 有后端入口的接收方 + 来源，↑↓ 选择、Enter 或点击确认、Esc 取消并恢复来源结果，
  无候选时菜单说明原因。没有可用内容时不拦截 Tab —— 普通搜索行、文件行、窗口行、应用行的原 Tab 菜单不变。
- **刷新**：宿主在 offer 创建 / 绑定 / 消费 / 取消 / 过期 / 停用释放时向主窗口发 `pipeline:changed`
  （只带 `offer_id / kind / bytes / label / from / receivers` 等，**不带正文与路径**）；前端据此刷新状态，
  菜单开着时按 `offer_id` 关闭并提示。offer ID 在宿主绑定到**来源插件**（`pipeline_next(plugin)`），
  前端再比对 copy 行 echo.offerId 与响应引用，不用当前全局最新值替代。
- **接收入口（冻结）**：`pipeline_bind` 复核后以 `onPluginEnter({ code: "pipeline:take", payload: "<引用 id>" })`
  只唤起接收方一次（既有 `open_plugin` 生命周期）；接收方自己 `efto.pipeline.take(id)` 领取一次。
  重复选定只唤起一次；已交给别家的引用不能改交。
- **释放**：过期 / 权限不足或撤权 / 未声明 accepts / 停用 / 没有后端入口 / 启动失败都释放引用并提示；
  `pipeline_cancel(offer_id)` **按 ID** 取消（旧面板的旧 ID 不会取消新引用）。

### 关键词绑定与结果管理（`core/src/result_prefs.rs`）

来源别名表达不了"用户对重名应用的选择"。这里加三件事，**只记偏好、不改源清单**：

- **精确别名**（`Alias{word, target, title}`）：`wx` 精确等于绑定词时把目标抬到它所在
  `reason` 组的最前槽位。**只做精确词**（不做前缀扩展）。
- **固定首选**（`Pin{query, target, title}`）：`query` 的首选固定到目标，**优先于习惯学习**。
- **隐藏**（`hidden: Vec<String>`）：按稳定 ID 隐藏结果；隐藏与绑定**互斥**
  （`hide` 会清掉指向该 ID 的别名与固定，避免"绑了却搜不出"）。

判定顺序（与 spec 行为约定 2 一致）：
**现有特殊入口判定 → 隐藏 → 精确别名 → 习惯学习 → 显式固定 → 基础排序**。
特殊入口（命令 `>`、网页搜索、系统设置前缀、计算器、系统时间/时间戳）先跑，
绑定词不能抢它们 —— `is_reserved_word` 与它们**同一口径**（判据直接调那些模块）。

**为什么固定要在学习之后**：实测（`pin_outranks_query_learning_in_search`）学习会把固定到
组首的行换走，所以拆成 `apply_prefs`（隐藏 + 别名，学习之前）与 `apply_pin`（固定，学习之后）。

其他约定：
- 目标按**稳定 ID** 存（`SearchHit.id`）；可绑定的类型限 `app` / `plugin` / `action` / `snippet`
  （`is_bindable_kind`），文件与外部目标不参与。
- 拒绝：空值、重复绑定/固定、隐藏目标、保留词、非绑定类型（`PrefError` 六类，各有消息）。
- 目标不在当前结果集时**什么都不做**（不按同名自动改绑）；失效项只是不生效。
- 落盘 `~/.efto/result-prefs.json`（解析失败退化成空，不阻断启动）。
- 前端：结果行 `Tab` 菜单末尾给"设别名 / 固定首选 / 隐藏"三项（只对可绑定类型的行）；
  设置 → 常规 的「结果偏好」列出并支持解除与恢复。

### 轻量串行工作流（`core/src/workflow.rs` + `app/src/workflow.rs` + `plugins/workflows`）

把可复用的文本变换按顺序组合，**编排由官方插件做、模型与执行在宿主**。

- **模型**（core）：`Transform`（固定可编排目录：`wf.upper` / `wf.lower` / `wf.trim` /
  `wf.json.pretty` / `wf.length`，全部 `text → text`）、`Step{action, input}`、
  `StepInput{Constant{text} | Previous}`、`Workflow{name, trigger, steps}`。
  **首版不做分支、循环、定时或任意脚本** —— 动作只来自这份固定目录。
- **保存时校验**（`validate`）：名字/触发词非空、名字长度、同名冲突、触发词不能是保留词
  （复用 `result_prefs::is_reserved_word`，与命令/计算/时间入口同一口径）、步数 1–10、
  未知动作、不可编排动作、**自引用**（`wf.workflow.<name>`）、第一步用 `previous`、空常量。
  **任一条不过就不写入**（旧配置保持不变）。
- **串行执行**（`run`）：每步先问「这步允许吗」（宿主查权限），再问「取消了吗」，
  然后执行。**失败、撤权或取消立即停**：`steps` 里只有执行过的步骤，后续步骤的
  执行计数为 0；**不重试、不回滚**已产生的副作用（本首版步骤都是纯文本变换，无副作用）。
  `RunOutcome{steps, ok, output, failed_at, cancelled}` 把失败步骤与已完成项都交回界面。
- **权限**：`workflow.*` 归 `context` 权限（与"接收上下文"同档）；GUI 宿主逐步复核
  （`check_step_permission` 走 `plugins::grants` 的同一条判定 —— 撤权后后续步骤不执行）；
  CLI 宿主在入口统一过一次（未授权直接报错，不弹窗、不挂起）。
- **落盘**：`~/.efto/workflows.json`。
- **插件**（`plugins/workflows`）：只做界面编排，校验与执行都调宿主 —— `efto.workflow.{state,save,replace,remove,run,cancel}`。
  唤起时列出已保存的工作流；带触发词或名字的运行那一个，失败时输出"停在第几步 + 已完成项"。
- **设置页编辑器**（spec 2026-12-27-workflow-editor）：设置 → 工作流 页（`#page-workflows`）复用
  `workflow_state` / `workflow_save` / `workflow_replace` / `workflow_remove` / `workflow_run` / `workflow_cancel`。
  `workflow_state` 额外给出 `template`（`core::workflow::template_trim_json()`：`wf.trim` 常量 →
  `wf.json.pretty` 上一步输出）。编辑器支持空白/模板新建、1–10 步增删与上移/下移、首步仅常量、
  复制（自动取唯一名称与触发词后另存）、二次确认删除、改名（`workflow_replace` 传 `previous_name`，
  旧名称原位替换且新名称仍查重）、脏草稿切页提示与试运行前保存提示。试运行只对已保存版本调用
  `workflow_run`，展示每步 成功/失败/未执行 与输出/原因，结果可复制；运行中禁止重复启动，取消走
  `workflow_cancel`（只作用于本次运行）。插件空状态会 `efto.broadcast('settings:page', 'workflows')`，
  设置窗口收到广播后显示并切到工作流页。

### 插件来源、分发与更新（`core/src/plugins/distribution.rs` + `app/src/source.rs`）

**可选**目录源 + **手动**更新。不建公开市场、**不做后台自动安装**（没有任何定时器调它）。

- **默认关闭远程访问**：`SourceConfig` 默认空（`has_enabled() == false`）→ 检查更新直接报
  「没有启用的插件源」，**一个请求都不发**（测试断言）。
- **源必须 HTTPS**：`check_source_url` 只放行 `https://…`（连本地回环 http 也不放行）。
- **签名索引**：源提供 `index.json` + `index.json.sig`（索引原文的 **Ed25519** 签名，base64）。
  用**预置信任公钥**（hex 或 base64 都接受）验签（`ring`）。验签失败 / 格式错 → 拒绝。
- **更新判定**（`evaluate_update`，纯函数）：降级拒绝、**同版本但摘要不同**拒绝（同版本被替换）、
  来源不明（没有安装记录却有已装版本）拒绝、**已有安装时新增权限**拒绝（必须先批准）。
  返回 `PendingUpdate`：ID / 当前版本 / 可用版本 / 来源 URL / 新增权限 / 摘要 / 说明。
- **切换**（`switch_with_backup`）：备份旧版到 `~/.efto/plugin-backup/<id>-previous` → 换上新内容；
  失败**恢复旧版**并报「切换失败，已恢复旧版」。**用户数据不覆盖**（插件数据在
  `~/.efto/plugin-data/<id>.json`，与插件目录分开）。
- **暂存校验**：下载的包会先解压到 `~/.efto/plugin-staging/<id>-<version>/`，复用 `import_path`
  的安全解包（路径越界被拒）与 `load_descriptor`（清单 / 兼容性），版本还要与源声明一致。
  摘要用 sha256 核验（`DigestMismatch`）。
- **来源记录**（`InstallLedger`，落盘 `~/.efto/plugin-installs.json`）：来源类型（本地 / 远程源）、
  原始路径或源 URL、内容摘要、当前版本与**上一版本**、安装时刻。**离线也能查看**已安装来源
  （`plugin_sources` 命令把记录与当前插件对照，`digest_matches` 标出记录是否已失效）。
- **本地导入也记录摘要与来源**：`import_plugin` 成功后写一条 `InstallSource::Local`。
- 前端：设置 → 插件的「来源与更新」分组 —— 「检查更新」按钮（按了才联网）、每项显示来源与
  上一版本、有更新时给出「更新到 x」（逐个确认）。

### 配置迁移（`core/src/portable.rs` + `app/src/portable.rs`）

**手动离线导入导出**，不引入账户、云同步或自动安装。

- **白名单**（`PortableConfig`）：外观（`theme` / `appearance` / `language`）、快捷键
  （主热键 / 通用动作热键 / 划词翻译热键 / `tool_hotkeys`）、`cmd_aliases`、
  `result_prefs`（精确别名 / 固定首选 / 隐藏）、界面偏好（`max_results` / `hide_on_blur` /
  `always_on_top` / `restore_focus_on_cancel` / `monitor_placement` / `fixed_monitor`）、
  插件清单（**只有 ID 与版本**）。
- **明确排除**（导出时根本不写入，不是写空）：密钥（`models[].api_key`）、授权
  （`plugin-grants.json`）、历史 / 剪贴板、索引、插件私有数据、**本机路径**（`extra_dirs` /
  `file_search_dirs` / `plugin_dirs` / `shot_dir` / `scan_roots` / `node_path` / `python_path` /
  `everything_es_path` / `command_shell_path`）。测试用哨兵字符串断言它们不出现在导出里。
- **解析**（`parse_import`）：JSON 损坏 → `Malformed`；**未知高版本** → `UnsupportedVersion`
  （`version > FORMAT_VERSION`）；缺版本号 → `MissingVersion`。
- **预览**（`preview`）：逐项给 `Add` / `Overwrite` / `Same` / `Conflict` / `Unsupported`。
  快捷键在同一组合出现两处 → `Conflict`（跳过）；缺插件 → `Unsupported`（只列清单，不装不下载）。
  非白名单字段（`non_portable_fields`）由宿主在预览里补 `Unsupported` 项 —— 本机路径与敏感数据
  **不会被带入**。
- **应用**（`apply`）：**保留本机冲突项**（同名别名目标不同不覆盖；冲突热键跳过）。
  `app/src/portable.rs::apply_import` 负责「备份 → 写设置 → 写结果偏好 → 重新应用热键」，
  **任一步失败都恢复原配置与注册状态**（写失败 / 热键注册失败都回滚并报错），备份落在
  `~/.efto/settings.pre-import.json`。
- **前端**：设置 → 关于页的「配置迁移」分组 —— 「导出…」走保存对话框、「导入…」走打开对话框，
  预览行显示新增 / 覆盖 / 相同 / 冲突 / 不支持，「应用导入」逐个确认后才写。
  取消 = 不调用 apply，什么都不改。

### 线程与锁约束

- 主线程（WebView2 消息循环）：所有窗口创建/显示/隐藏，非主线程一律 `run_on_main_thread` 投递
- `efto-plugin-<id>`：插件 isolate
- `efto-pump`（60ms）：消费插件事件；每 32 轮落盘一次脏 KV
- `efto-refresher`：按 `refresh_interval_secs` 重建索引，连续 3 次结果为空就自动停手
- `efto-share`：文件共享的 accept 循环（80ms 轮询）；每个下载连接一个短线程
- 能力线程池（2..8）：IO 能力，跑完通过插件自己的 inbound 通道回投 Reply；AI 流式调用先回投若干 Stream

**死锁纪律**：宿主能力绝不同步等待插件线程；插件线程绝不等主线程（UI 类能力在 JS 侧就是 Promise）。锁顺序约定 `settings → registry → index`。

## TS 支持为什么"只做类型剥离"

`deno_ast`（内部是 SWC）的 `typescript::strip_type()` 是纯 AST 访问器：删掉注解、`interface`、`type`、类型导入、泛型实参。它**不生成运行时代码**，所以 `enum`、带值的 `namespace`、装饰器、参数属性无法正确处理。

选择：与其产出一个语义错误的 JS（`enum` 原样输出 → V8 语法错误，或更糟地静默行为不一致），不如在转译阶段扫出这些结构并明确报错，提示改用 `const` 对象或预编译产物。这个拒绝逻辑有单测覆盖（`rejects_enum_with_actionable_message`）。

另一个坑：`deno_ast` 的 `transpiling` feature 与 `swc_common` 对 `swc_visit` 的精确版本要求会冲突，需要删掉 `Cargo.lock` 重新生成一次解析。

## 前端为什么不用 npm

这台机器 `registry.npmjs.org` 不可达。Tauri 2 会**无条件**向每个 webview 注入 `window.__TAURI_INTERNALS__`（`src/manager/webview.rs`），里面就有 `invoke` / `transformCallback`，所以手写 30 行 JS 就能替代 `@tauri-apps/api`。

自己按线协议拼 HTTP 请求是走不通的：`Tauri-Invoke-Key` 是运行时随机值且 JS 侧拿不到，请求会被静默丢弃。数据面（插件静态资源）因此走自定义协议 `efto://`；控制面走注入的 `invoke`。

注意 `windows` 上 scheme 的实际形态：页面必须请求 `http://efto.localhost/<plugin>/index.html`，WebView2 不支持任意 scheme，wry 做映射；Rust handler 收到的是被还原后的 `efto://localhost/...`，`host()==localhost`、`path()=="/<plugin>/index.html"`。

## 多语言（i18n）

- 词典只有一份：`frontend/locales/zh-CN.json` / `en-US.json`，扁平 key（`区域.组件.动作`）。
  前端 `i18n.js` 用 `fetch` 加载；`crates/app/src/i18n.rs` 用 `include_str!` 嵌入同一份文件，
  托盘、窗口标题和页面共用，避免两套翻译漂移。
- 语言解析：`settings.language` 为 `auto` 时先看 `LC_ALL`/`LC_MESSAGES`/`LANG`，
  Windows 上再问 `GetUserDefaultUILanguage`，非中文回退 `en-US`；只在启动与切换设置时解析。
- 页面用 `data-i18n` / `data-i18n-html` / `data-i18n-placeholder|title|aria-label`，
  脚本用 `window.eftoI18n.t/tf`；缺失 key 回退中文并记日志，不回显 key。
- 内置动作的标题在 `crates/core` 里写死中文（`BuiltinAction::title`，动作名是稳定 id），
  宿主在 `commands::search` 出口按 `action.<name>.title` 统一翻成当前语言：
  默认面板的常用工具卡片、最近使用、普通搜索结果因此与界面语言一致。动作 id 与词典 key
  的齐全性由 `i18n.rs` 的 `every_builtin_action_has_title_key` 测试守护，新增动作必须补两份词典。
- 菜单文本无法原地修改，语言变更后重建托盘菜单；设置/剪贴板/帮助窗口的原生标题同步改，
  主窗口收到 `settings:language` 后整页重载。
- `scripts/check-i18n.js` 接入 `verify.ps1`：key/占位符一致、HTML/JS 引用存在、
  HTML 未走词典的中文报行号。

## 第一阶段没做的（有意为之）

安装器/自启动/自动更新、UWP 与 `App Paths` 索引、目录变更监听（现在是定时重建）、`over` 拖拽注入、请求取消、V8 `terminate_execution` 超时看门狗、权限模型（任何插件都能读写自己的 db 并启动进程）。详见 `docs/roadmap.md`。

### AI 对话的单终端 Agent

`plugins/ai-chat/agent.js` 负责模型决策循环，每轮只接受一条 terminal 请求或最终回答。模型可提供滚动摘要，超过 48,000 个 JS 字符时按 16,000 字符分块请求摘要，保留当前请求和最近一组完整调用与结果。模型报告上下文溢出时最多强制压缩重试一次。摘要和终端记录仅在当前页面的会话内存中使用，聊天正文仍按原规则存储。

AI 对话每次新开窗口、重新打开或恢复旧会话时从 **Agent** 开始，首屏即显示按下状态且不自动发请求。手动切换在当前窗口内有效，不写入历史或新增模式偏好。默认开启只是选用 Agent 处理链路，内置只读查询以外的终端命令仍需宿主确认；切回普通聊天仍可读图、OCR 和流式回答。

`host.rs` 仅为 GUI 的 ai-chat 主脚本开放终端。同步 begin/stop 维护任务令牌，异步 run 需要确认时由能力线程建独立宿主窗口。确认页只用文本展示不可变执行计划。Tauri 从调用方取得窗口标签，批准或拒绝后消费一次性通道。插件无法通过传参指定批准窗口。用户关闭窗口、停止、拒绝或等待超过 120 秒均不执行待批命令。任务结束后迟到回复失效。

`core/src/exec.rs::AgentTerminal` 用固定解释器和用户主目录执行获批的命令，沿用进程收集逻辑。Unix 停止时终止进程组，Windows 尝试终止进程树。独立脱离的进程可能继续运行，停止无法回滚已有操作。授权覆盖整条命令及子进程，不提供文件或网络隔离。普通 `efto.exec` 和 CLI 白名单不变。

命中内置查询或审批通过后，宿主按需创建监控线程和执行线程，独立排空两路管道。Windows 使用关闭即终止的 Job Object。每条命令有独立编号。prelude 前 5 秒每 250 ms、之后每秒查询一次，间隔由 JS 定时器调度，不占用能力线程。进度只到 UI，终态只消费一次。每 30 分钟复用独立宿主窗口请求续时。拒绝、关闭确认窗或 120 秒无响应会停止命令。命令自然结束时关闭未决的续时窗口。

### 搜索框提交 AI 问题

`frontend/app.js::searchInvocation` 仅在当前输入匹配 `ai 问题` 且与命中参数一致时，给这次唤起传递 `ai-search`。最近记录再次点击会清除直发标记与旧问题。通用动作仍使用 `ai` 预填。插件 main 临时保存问题，UI 在历史与模型都加载后用 `takeSearch` 取走，重复通知不会再拿到同一条。忙碌、有草稿或附件时保留待发问题供用户处理。

### Agent 本地附件

ai-chat 的 UI 用 local 标记在文件选择、拖放和粘贴时分流，保存和恢复历史时保留标记。只有本次用户消息的本地路径进入 ask.localFiles，buildApiMessages 排除本地文件数据。切换模式不能重用另一种模式的附件重新生成。插件 main 仅将编号、类型和扩展名放入模型上下文。图片粘贴由宿主写入独立临时 PNG，避免后续粘贴覆盖历史引用。

宿主在 AgentTerminal 执行计划中绑定最多七条绝对文件路径，检查存在性，需确认时在宿主确认页展示映射。仅在批准的子进程中设置 EFTO_ATTACHMENT_1 至 EFTO_ATTACHMENT_7，清除未绑定项。命令文本不插值。插件将输出中完全匹配的本地路径替换为变量名后回传。命令可以访问网络，输出可能包含文件数据，批准前需检查。旧宿主未声明 localAttachments 时明确拒绝本地附件请求。

工作流在设置与插件入口间互斥。设置页先生成 runId，宿主在派发阻塞工作前取得运行令牌，取消请求按来源和令牌匹配，结束时释放。

### 统一翻译窗口

宿主按 translate 清单 index 加载插件页面。普通命令、划词和下一步共用页面，只有前两者的非空输入会自动发送。每次进入建立会话，编辑和提交递增版本，旧响应不得覆盖当前编辑。复制只经插件主入口处理。

## Windows 官方更新事务

`official_update::check` 通过系统 TLS 获取稳定 Release，校验原始清单和分离签名。按安装收据过滤应用形态，按生效路径、来源收据和各自版本筛选插件。每次检查只复用元数据相同且文件摘要匹配的暂存。准备计划和切换时再次校验签名与文件。

`update_apply::prepare_plan` 冻结已确认项。立即更新先排空运行时，下次启动计划由 `claim_deferred` 在加载插件前一次性领取。协调器等待旧进程退出，记录原文件摘要和原先不存在的路径，先切换插件，最后替换便携程序或调用当前用户 NSIS 安装器。新进程以计划目标版本确认。确认前退出时协调器尝试恢复，仍在运行的进程不被强杀。缺失或篡改的备份禁止还原。

发布作业设置 `EFTO_UPDATE_PUBLIC_KEYS` 后，在构建 GUI 前注入公钥。收集安装器后生成清单，创建草稿 Release。维护者在 CI 外用 `efto-official-update sign` 对该草稿的原始 `efto-update.json` 签名，使用 `verify` 复核后上传 `efto-update.json.sig`，再手动发布。

`efto-official-update verify --trusted-keys` 接受文件路径（内含 JSON 数组或 `id:base64[,id2:base64]`），或直接内联 `id:base64[,id2:base64]`；路径不存在时按原错误返回，不把盘符路径或 `.json` 后缀误当作内联公钥。

### Windows AI 对话只读查询

插件权限检查仍在终端入口执行。已授权的 ai-chat 主脚本通过 begin 交给宿主本轮请求和附件快照。该输入来自插件，宿主无法独立验证用户原文。agent.rs 核对任务和附件，exec/readonly.rs 对实际命令做完整匹配。系统查询只运行宿主固定的系统 PowerShell 脚本，原命令不进入解释器。读取文件和目录时检查固定盘、逐级打开并保留句柄、拒绝重解析点，文件直接从句柄读取。未命中仍走一次性确认。两条路径共用停止、监控、续期与结果回传。详见 [只读范围](specs/2026-12-30-ai-chat-readonly-approval.md)。

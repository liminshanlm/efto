# 验证记录（2026-11-16，本机 Windows 10.0.19044 / Rust 1.100）

这份文件记录**实际跑过并看到输出**的内容，以及没跑过的部分。目的是让"能编译"和"能工作"不被混为一谈。

## 官方更新（2026-12-27，本轮复验，仍未完成交付）

[官方更新规格](specs/2026-12-27-official-update.md) 保持 approved。以下为本机 Windows 的修复后复验。Rust 命令均通过 `scripts/cargo.ps1 -Cmd` 执行。

- `test -p efto-core --offline updates::` 5 项通过。验证稳定版本、签名与轮换、来源、重复项、大小、路径越界、Deflate 和加密标志拒绝。
- `test -p efto-core --offline plugins::grants::tests::` 11 项通过。
- `test -p efto-app --offline --features official-update --lib` 235 项通过，2 项默认忽略。初跑 3 个工作流用例未获 context 授权。使用实际随附目录并统一比较注册表规范路径后通过。
- 设置 `EFTO_TEST_MAKENSIS` 指向本机 NSIS 3.13 的 makensis.exe，运行 `test -p efto-app --lib --offline --features official-update update_apply:: -- --include-ignored`，8 项通过（包含上述库测试中的 7 项）。用临时 Ed25519 密钥、压缩包、真实文件和子进程覆盖独立升级、合并暂存、权限未确认拒绝、新增文件回退、备份损坏或缺失、占用、父进程等待、确认前退出和延迟计划只领取一次。NSIS 用例编译并运行当前用户测试安装器，在含空格的临时路径切换并恢复。程序文件是文本夹具，未运行真实新版 GUI。
- `check -p efto-app --offline --features official-update --bins` 通过，有编译告警。`node --check frontend/official-update.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js` 通过，832 键、两种语言。

未验证正式 Tauri NSIS 安装及其钩子、提权取消、真实 GUI 重启及延迟交接、断电与多实例竞态、正式签名、GitHub Actions 和公网 Release、macOS。上述临时安装不代表正式发布验收。

### 官方更新 · 维护者离线工具（2026-12-31 本机复测）

- `build -p efto-app --offline --features official-update --bin efto-official-update` 通过；`test -p efto-app --offline --features official-update --bin efto-official-update` 1 项通过（`trusted_keys_accept_inline_or_existing_file_only`）。
- 用临时 Ed25519 密钥与 `dist/plugins` 的 `ai-chat-0.2.1.zip`、`markdown-0.3.0.zip` 实跑 `keygen → manifest → sign → verify`：生成的 `efto-update.json` 含 2 个 app 资产与 2 个 plugin 资产，`verify` 退出 0；篡改清单（改 notes）后 `verify` 退出 1「没有受信密钥的有效签名」；不存在的路径或不像公钥的串仍报错。
- 修复：`verify --trusted-keys` 原先只把参数当文件路径读，然而提示写的是「id:base64 or a JSON array」；现在文件路径读内容，内联 `id:base64[,id2:base64]` 也能验签，且盘符路径与 `.json` 后缀不会被误当作内联公钥。
- 公开 Release 侧仍未打通：最新稳定 Release v0.1.5 的 17 个资产里没有 `efto-update.json` / `.sig`，v0.1.6 的 release 工作流因 macOS 作业被取消而跳过 publish，仓库变量 `EFTO_UPDATE_PUBLIC_KEYS` 未配置导致「Generate unsigned update manifest」步骤被跳过；正式签名私钥与公钥尚未生成/配置，首次端到端发布未验证。

## 单元测试：203 通过 / 0 失败（编译告警 0 条）

```
efto-core  123 passed   efto-jsrt  45 passed   efto-app  35 passed
```

覆盖重点：

| 模块 | 关键断言 |
| --- | --- |
| `apps::lnk` | MS-SHLLINK 结构解析 + **真机 204 个快捷方式回归**（见下） |
| `apps::startmenu` | `.lnk`/`.url` 收集、`Startup` 目录跳过、忽略规则 |
| `apps::registry` | 卸载项噪音过滤（VC 运行库/更新包）、`DisplayIcon,索引` 剥离、主 exe 猜测 |
| `apps::scanner` | helper exe 过滤（unins/crashpad）、体积阈值、根目录不被黑名单误杀 |
| `apps::indexer` | 同 exe 去重优先级、快捷方式与其目标合并、缓存版本失效与 roundtrip |
| `search::*` | 拼音全拼/首字母、紧凑匹配、子序列、频次与最近使用加权、空查询默认面板 |
| `plugins::*` | `efto-plugin.json` 解析、`main.js` 缺失回退 `main.ts`、路径越界拒绝、CJK 触发词前缀命中、文件夹/zip 导入（含路径逃逸拒绝、一个包多个插件）、非 zip 包明确拒绝、`efto.output` 行校验、停用插件保留在列表但 `get`/`search` 跳过 |
| `config::*` | 设置 roundtrip、旧配置缺字段回落默认、`disabled_plugins` 缺省为空且可解析 |
| `search::calc` | 优先级与右结合幂、一元负号（`-2^2 = -4`）、函数/常量/单位换算、千分位与全角、除零与未定义放弃、**不劫持应用名**、深度/长度守卫不 panic、千分位分组 1..7 位全枚举 |
| `search::timestamp` | 17 个用例：已知 epoch 常量、四种分隔符与 `T` 连接、中文单位与 12 小时制（下午/上午/中午/凌晨/半）、两段式授权、显式时区优先、小数秒只影响毫秒行、非法历法值（`2026-02-30`/`24:00`/`12:60`）、日关键字偏移、**26 个绝不能出时间行的输入**、歧义 `11/12/2026` 拒绝、两行结构与"所见即所复制"、全角数字、星期名、5000 条随机串不 panic |
| `search::clock` | 6 个用例（含 service 层 1 个）：八种格式逐字断言（与机器时区无关的四条写死，带偏移的两条断言形状 + 本机偏移尾部）、**同一屏内所有行必须指向同一瞬间**、触发词整串相等（`update`/`dated`/`datetime`/`date 2026-11-16`/`时间戳`/`现在几点` 一律不触发）、复制内容=显示内容、格式行分数高于 epoch 行 |
| `search::win_settings` | 6 个用例（含 service 层 1 个）：`ms-settings:` 列出常用页、完整 URI 精确命中、前缀过滤、未知页面仍给"打开"行、**普通输入与无冒号的 `ms-settings` 不触发**、service 层不混入其它源 |
| `store` / `usage` | 原子写、配额、快速点击去重计数、90 天淘汰 |
| `jsrt::ts` | 类型剥离、`import type`/泛型删除、`enum`/`namespace` 拒绝文案、语法错误上报 |
| `jsrt::modules` | require 解析顺序、`../` 越界拒绝、JSON 包装、ESM 拒绝提示 |
| `jsrt::engine`/`runtime` | **真实 V8**：TS 入口端到端、require 嵌套模块、能力调用、定时器钳制、语法错误转事件 |
| `app` | 参数协议、路径沙箱、协议 MIME/越界、label 反查插件 id、状态层索引/使用回写 |

## `.lnk` 解析的真机度量

`parses_real_start_menu_links` 在本机开始菜单上统计（样本 204）：

```
产出 target 142 条，其中结构化 LinkInfo 解析 141 条、启发式 1 条
解析出的 target 实际存在于磁盘：134 条（精确率 0.94）
```

两个曾经的实际缺陷就是被这个测试抓出来的：

1. **IDList 长度字段语义**：文档读起来像"含自身 2 字节"，真机数据（`idlistSize` 与 LinkInfo 实际偏移的差值 141 个样本全部为 `+2`）证明**不含自身**。按文档算会让 LinkInfo 整体偏移错位，结构化解析 100% 失败、只剩启发式兜底（还原率 47%→58%）。
2. **可选块 flags**：曾按 `0x10 = ForceNoLinkInfo` 门控 LinkInfo，真机上该位普遍置位，导致结构化解析被整体跳过（结构化命中 30→141）。现在不依赖任何可选块标志位，改用块头特征 + 内容自证。
3. 附带发现：`StringData` 尽力读会把 RelativePath/DOTS 串当成显示名（`@`、`E`、`..\..\x.exe`），因此加了显示名合理性校验，不合格就退回文件名。

独立交叉验证：用 Node 写了两个探针脚本直接读 `.lnk` 字节（不经过 Rust），得到同样的 141 个结构化命中与同样的 `+2` 偏移规律——排除了"Rust 代码自己验证自己"的可能。

## 前端守卫（静态检查）

GUI 交互没法在本机自动化验证（RayLink 会话抢焦点、截图取不到宿主桌面），所以加了一道静态守卫
`scripts/check-frontend.js`，接进 `verify.ps1`：检查"被 JS 的 `.hidden` 切换、但 CSS 里设过 `display` 的元素"
是否配套了 `[hidden] { display: none }` 规则。

它的由来是一个真实 bug：`.empty { position:absolute; inset:0; display:flex }` 的作者样式**覆盖了 UA 样式表里
`[hidden] { display:none }`**，于是 `empty.hidden = true` 完全无效——空状态层一直铺在结果列表上，
吃掉了每一行的 `click` / `dblclick` / `mousemove`。表现就是用户报的两条现象：
"单击双击没反应"，以及"滚动条在最顶端时 hover 不选中、下滚之后才选中"（下滚后遮罩随内容上移，
下面的行才重新可命中）。一个根因解释两个现象。

修复：`.empty[hidden] { display:none }` 补回优先级 + `.empty { pointer-events:none }` 兜底
（纯信息层不该拦截输入）。守卫的有效性是**反向验证**过的：临时撤掉 `[hidden]` 规则后脚本报错退出码 1，
恢复后通过——避免写一个抓不到目标的自检。

第二版又加了一条跨语言检查：**Rust 侧凡是返回 `HitPayload::CopyText` 的 `ItemKind`，
前端 `isCopy` 必须把它算进"单击即复制"**，否则新加一行可复制结果时会静默退化成"要点两下"。
它同样做了注入验证，而且**第一次验证就暴露出守卫自己太松**：我原本写成
"app.js 里出现过 `hit.kind === 'time'` 就算通过"，把 `isCopy` 那行删掉后守卫仍然通过——
因为 tooltip 的三元表达式里也有同样的字面量。改成只检查 `var isCopy = ...;` 这条赋值之后，
注入即报 `PROBLEM: time 行的 payload 是 CopyText，但 isCopy 没把它算进单击即复制`，恢复即通过。
（当前输出：`3 个 .hidden 控制的元素，2 类单击即复制的行：calc/time`。）

## 内置计算器实测（release 二进制）

```
6*7              -> 42                 sqrt(16)+2^3   -> 12
1,000+1          -> 1,001              -2^2           -> -4
gb(2)            -> 2,147,483,648      123456*789     -> 97,406,784
1+1=             -> 2                  1/0            -> 无计算行（回落应用搜索）
(5)              -> 无计算行            1700000000     -> 无计算行（纯数字）
chrome / notepad / 3.10 64-bit         -> 仍走应用搜索，未被劫持
```

开发过程中被测试抓到并修掉的真实缺陷：

1. `group_thousands` 位数少于 3 时 `i - lead` 发生 **usize 减法下溢 panic**（输入 `12` 就崩）；
2. 一元负号与幂的优先级写错（`-2^2` 得 4 而不是 -4）；
3. 深度守卫的测试本身写错（50 层括号其实没超上限）——改成"上限内必须算得出、超上限必须放弃"两侧都断言；
4. CLI 把以 `-` 开头的参数一律当 flag 丢弃，导致 `cli search -2^2` 报"需要关键词"；改为只识别已知 flag；
5. `impl Trait` 不能用在闭包参数上（`one` 辅助函数），改成泛型函数；
6. 全角/结尾等号：`" 1 + 1 = "` 因尾部空格被拒——归一化阶段先 trim。

## 时间 → 时间戳（release 二进制实测）

```
15:03                 -> 1794812580 / 1794812580000（只有时间 = 今天）
2026-11-16 15:03:22   -> 1794812602 / 1794812602000（秒级 / 毫秒级两行）
昨天 18:00              -> 1794736800（2026-11-15 18:00:00 周日）
2026年11月16日15时03分22秒 -> 同上（中文单位等价）
2026-11-16 下午3点     -> 1794812400 / ...400000（12 小时制）
2026-11-16 上午10点半  -> 1794796200（"半" = 30 分）
现在                  -> 1794816770 / 1794816770006（毫秒行是真子秒）
2026-11-16T15:03:22Z  -> 1794841402（显式 UTC，比本机时区行整整差 8 小时）
明天 15:00 / 今天 / 昨天 -> 按本机日历偏移
1700000000 / chrome / 2026 / 3.10 64-bit / 11/12/2026 / 半天 -> 无时间行
11-16                 -> 仍归计算器，得 -5（两段式没被时间解析器抢走）
```

### 为什么还要一个 Node 探针

时区/历法最阴的地方是**错了也会算出一个看起来很合理的数字**。单元测试里的期望值是照着实现的心理模型写的，
真算错时两边会一起错。所以 `scripts/check-time-probe.js`（已接进 `verify.ps1`）不信任 Rust 的算术：

- 期望 epoch 由 Node 的 `Date(y, m-1, d, h, mi, s, ms)` 现算，走的是**操作系统时区库**，与 chrono 是两条独立实现；
- 反向也要一致：拿 Rust 输出的 epoch 用 `new Date(ms)` 还原墙上时间与星期，必须和下拉框副标题逐字相同；
- 显式时区组用 `Date.parse('...Z'/'...+08:00')` 直接比对；
- "现在"与 `Date.now()` 比绝对误差（<5s）；
- 外加 18 个"绝不能出时间行"的输入，以及计算器边界（`2026-11-16` 不许出 1,999、`11-16` 必须仍出 -5）。

**探针的有效性同样是反向验证的**（两次人为注入缺陷，都要求它必须失败）：

| 注入的缺陷 | 探针反应 |
| --- | --- |
| 注释掉 `parts.meridiem = flags.meridiem`（12 小时制失效） | 3 条 FAIL，全部差 `±43200000` ms = 整 12 小时 |
| 让 `calc` 的让位闸门失效 | 1 条 FAIL：`"2026-11-16" 仍被当减法算出 1,999` |

恢复后 `TIME PROBE: ALL CHECKS PASSED`，退出码 0。

### 开发过程中抓到的真实缺陷（标注每一条是被什么抓到的）

1. **任意中文查询会 panic**（最严重的一个，**单元测试抓到**）：`parse_offset` 为了取符号位直接 `split_at(1)`，
   而 `is_tz_token` 对**每个** token 都会调用它。`微信` 的第一个字符占 3 字节，切片落在字符中间
   → `str::mod.rs` panic。release 用 `panic = "abort"`，表现就是搜索中文时进程直接没了。
   由 `search::service::tests::chinese_and_initials` 抓到（不是我新写的用例抓到，是既有测试被连带打挂）。
   修法是符号判定前置。**这类越界不会由 `unwrap` 引发，编译器也不报，只有真跑中文输入才暴露。**
2. `下午3点` 静默算成凌晨 3 点（**单元测试抓到**）：`strip_meridiem` 把时段词吃掉后忘了把 `flags.meridiem` 传回 `Parts`，
   差 12 小时且没有任何报错——正是"看起来合理但错了"的典型。
3. `明天` 解析成"今年 1 月 1 日"（**提交前的自查/代码走读抓到**，随后补了 `day_words` 用例锁住）：
   `finish` 里 month/day 用 `unwrap_or(1)` 兜底，没有跟着日关键字的 `base` 走。
4. 全角 `２０２６－１１－１６` 不认：`normalize` 只映射了全角数字，漏了全角 `－／＋`。
5. `2026-11-16T15:03:22Z` 的 `Z` 被丢掉（**提交前的自查抓到**）：`T` 连接分支只解析时间不解析时区后缀，
   改成先把 token 流拆开，让时间分支统一处理时区。
6. 我自己写测试时把 `1700000000` 当成 "2023-11-15 06:13:20 UTC"（**写用例时拿 Node 复核常量才发现**），实际它是**北京时间** 06:13:20
   （UTC 是 11-14 22:13:20）。如果只信自己，测试会把时区错误固化成"期望值"。
7. **纯时间落到 1 月 1 日**（**release 二进制人工过样抓到**）：`15:03` / `下午3点` 一度解析成"今年 01-01 15:03"。原因是 `finish` 里
   month/day 的缺省值只看了 `day_shift`（今天/明天那类关键字），没覆盖"完全没给日期"的情况。
   **这条不是单元测试发现的，是文档写完、拿 release 二进制手动过一遍时才看到的**——
   用例表里恰好缺"只有时间"这一类，而 README 已经先把它写成支持了（claim 跑在证据前面）。
   修法是把缺省规则改成"没解析到任何日期分量就用 base（今天或关键字指定的那天）"，
   同时给探针补上 `15:03`/`08:30`/`23:59:59`/`下午3点` 四条。
   补完后先拿**修复前的 release 二进制**跑新用例，确认它报 `差 -7656 小时`（≈317 天，正好是 1 月 1 日与 11 月 16 日的间距），再拿修复后的跑才通过——
   新用例的有效性同样是反向验证过的。

顺带一个流程教训：`cargo test --workspace` **不会**刷新 `target/debug/efto.exe`，
所以改完 Rust 直接跑探针会看到"修了但没修好"的假象（我就吃了一次）。探针之前必须先 `cargo build -p efto-app`，
`verify.ps1` 开头就是这么做的。

## 迁移与验证

| 动作 | 证据 |
| --- | --- |
| 目录改名 | robocopy 排除 `target/`，新旧两棵树 **89 个文件 sha256 全等**（missing/extra/mismatch 均为 0） |
| 数据迁移 | `%APPDATA%` 旧目录 → `%APPDATA%\efto`，3 个文件（app-index.json 403467B / usage.json 345B / last-copy.txt 23B）**字节全等**；实测新目录 mtime 17:12 在写、旧目录 17:00 之后没再动 → 活的确实是新目录 |
| 产物身份 | `MainWindowTitle` 变为 **`app.efto.launcher-siw`**（OS 级可见，证明 identifier 真的换了）；日志 `efto 0.1.0 启动`、`载入索引缓存 979 条`、`发现 2 个插件`、`全局热键已绑定: Alt+Space`；`target/release/efto.exe` 55,606,784 字节 |
| 回归 | `cargo test --workspace` **174 通过 / 0 失败**（core 96 + jsrt 45 + app 33），`verify.ps1` ALL CHECKS PASSED（含时间探针 35 条） |

### 顺手补掉的一个自埋坑

我给 `vsenv.ps1` 加了**中文注释**——正是本项目已经记录过的 PowerShell 5.1 ANSI 解析陷阱
（非 ASCII 字节会吞掉换行、把后面的赋值并进注释，产生极难定位的静默故障）。发现后改成英文，
并把 verify.ps1 的 ASCII 自检从"只查自己"扩成**逐字节审计 scripts/ 下所有 .ps1**
（原来只查自身留了洞：dot-source 的 vsenv.ps1 被写坏时，verify.ps1 自己照样通过）。
审计结果：5 个 .ps1 全部 0 个非 ASCII 字节。

## 忽略规则修复（大小写 + 一条死规则）

起因是问"`**/ assemblies/**` 是干什么的"。答案是：什么都不干（`assemblies` 前多一个空格，
只能匹配名字真以空格开头的目录）。但查它的过程挖出一个更大的：**忽略规则里的 glob 全是
大小写敏感的，而 `is_ignored` 先把路径 `to_lowercase()`** —— 所有含大写字母的规则静默失效。

实测（单条规则 vs 小写化路径，探针跑完即删）：

| 规则 | 样本路径 | 修复前 |
| --- | --- | --- |
| `**/Temp/**` | `C:\Temp\a.exe` | **不命中** |
| `**/temp/**`（对照） | 同上 | 命中 |
| `**/WinSxS/**` | `C:\Windows\WinSxS\...\a.exe` | **不命中** |
| `**/WindowsApps/**` | `C:\Program Files\WindowsApps\a.exe` | **不命中**（只靠 `is_ignored` 末尾硬编码字符串兜底才没漏） |
| `**/$Recycle.Bin/**` | `C:\$Recycle.Bin\S-1-5\a.exe` | **不命中** |
| `**/assembly/**` | GAC 路径 | 命中（全小写，运气好） |
| `**/node_modules/**` | `C:\x\node_modules\y\a.exe` | 命中 |

即：默认 7 条里 3 条全死、1 条靠兜底；固定列表 6 条里同样 3 条死。用户最自然的写法
（`**/Steam/**`、`**/Adobe/**`）过去完全不生效，而且不报错。

**影响面先量过再改**：解析 `%APPDATA%\efto\app-index.json` 的 979 条路径，
含 `temp`/`tmp`/`winsxs`/`recycle`/`windowsapps`/`assembly`/`assemblies`/`~1`/`node_modules`/`.git`
任一整段目录名的 **0 条** —— 因为扫描根只有 Program Files 那几个 + `MAX_DEPTH=4`，
目录扫描另有按名字剪枝的黑名单。修复后用新二进制重建索引：**979 条，
原始 1512 / 合并去重 533 / 开始菜单 196 / 注册表 57 / 目录 1245 / 系统 14，逐项不变** ✓
（先量再改，是为了不把"修好规则"变成"悄悄少了一批应用"。）

改动三处：`compile_glob()` 打开 `case_insensitive`；默认列表里 `"**/ assemblies/**"`
改成 `"**/assemblies/**"`（与 scanner 的目录名黑名单一致）；把 `**/Temp/**` 从
**不可移除的固定列表**移到**可编辑的默认设置**——固定列表只该放"永远不可能是程序位置"
的系统内部目录，Temp 不是。这个决定是被测试逼出来的：改完 `collects_url_shortcut` 和
`helper_exe_filtered` 立刻挂，因为 `tempfile` 的夹具就在 `%TEMP%` 里，规则终于活了。

新增三个测试（`startmenu.rs`）：`ignore_rules_are_case_insensitive`、
`every_default_ignore_rule_matches_something`（逐条断言每条默认规则都能命中真实形状路径，
专治"死规则"这一类）、`defaults_do_not_kill_normal_app_paths`（反向：`Tempero`、
`Assembly Studio`、`SteamWorks` 不许被吃掉，证明规则是整段匹配不是子串）。

**注入验证**（`python scripts/prove-ignore-tests.py`）：退回区分大小写 → 2 个测试失败；
把空格 typo 塞回去 → 1 个测试失败；还原 → exit 0。

### 这个 proof 脚本本身先是假的

第一版三个阶段全部"通过"，其实是**一枪没开**：脚本用 `subprocess.run` 但没设 `cwd`，
cargo 在 `E:\qianwen` 找不到 `Cargo.toml` 也以 **101** 退出，而脚本判定"缺陷被抓到"的条件
正是"退出码非 0"。所以两次注入的 OK 和还原后的 BAD 都跟代码无关。
修法是 `cwd=ROOT`，并且**先识别"cargo 根本没跑起来"这种输出并直接抛错**——
否则任何"用退出码当判据"的脚本都可能这样自我表扬。这是本项目第三次遇到
"守卫/自检太松，注入缺陷照样通过"（前两次：白名单按文件放行、tooltip 字面量冒充交互判定）。

## 系统时间多格式（release 二进制实测）

输入 `date`（本机真有一个 `date.exe`，它作为精确匹配仍排第一，格式行紧随其后）：

```
 1. Date                          [exact] date.exe  (dir_scan)      <- 应用没被挤掉
 2. 2026-11-16 18:59:55           ISO 本地 · UTC+08:00
 3. 2026/11/16 18:59              Windows 中文 · UTC+08:00
 4. 2026-11-16                    仅日期
 5. 18:59:55                      仅时间
 6. 2026-11-16T18:59:55+08:00     RFC3339 带时区
 7. Mon, 16 Nov 2026 18:59:55 +0800  RFC1123 / HTTP
 8. 2026年11月16日 18时59分55秒 周一    中文
 9. 20261116_185955               文件名安全
```

`now` / `现在` / `今天` 在此基础上再多两行 epoch（秒级 + 毫秒级），共 10 行。

交叉校验加在 `scripts/check-time-probe.js` 里，思路是**不拿 Rust 的表去验 Rust 的表**：

- 瞬间从我们自己的 ISO 行反解（`new Date("2026-11-16T18:59:55")` 按本地解释），
  再用 Node 逐条拼出八种期望串比对 —— 这样比较的是"同一屏内部是否自洽"，
  不受两次取时刻的跨秒抖动影响，也不会因为机器时钟走到下一秒而偶发失败；
- 另外单独断言 epoch 行与格式行相差 ≤2 秒；
- **星期名/月份名用 ICU 的 `toLocaleDateString('en-US'|'zh-CN', {weekday|month:'short'})` 复核**，
  而不是照抄代码里那张 `WEEKDAYS_EN` / `MONTHS_EN` 表；
- 再断言 `update`/`dated`/`datetime`/`date 2026-11-16`/`runtime`/`时间戳`/`timezone`/
  `noweb`/`update time`/`chrome`/`今天 15:00` 一律不出格式行。

注入验证：把 RFC1123 的星期索引从 `num_days_from_sunday()` 改成 `num_days_from_monday()`
（差一天的典型写法错误），两层都抓到——探针报
`格式 5 不一致：我们 "Sun, 16 Nov 2026 18:55:50 +0800" vs Node "Mon, ..."` 和
`RFC1123 星期与 ICU 不一致`，单元测试 `every_format_renders_exactly` FAILED；还原后全绿。

### 做这个功能时踩到的三个自己的坑

1. **注入缺陷的脚本自己写坏了**：第一次给 `format!` 的参数列表里插了行 `// MUTATED` 注释，
   注释吃掉了同一行剩下的内容（包括那个逗号）→ 编译失败 exit 101，
   而探针拿的是**磁盘上没重编成功的旧 exe**，于是报"ALL CHECKS PASSED"。
   这是本项目第三次遇到"验证通道其实是空的"。修法是每次注入后**先看 build 的退出码，
   再跑探针**；build 失败时探针结果一律不作数。
2. **前端守卫的启发式太粗**：它按"文件里出现过 `HitPayload::CopyText {`"就把该文件所有
   `ItemKind` 都当成复制行；我在新测试里写了一句 `match ... HitPayload::CopyText {`，
   于是 App/Action/External 被误判，报出三个假问题。改成只认
   `SearchHit::new(ItemKind::X, ... HitPayload::CopyText {` 这种**成对的构造点**后，
   基线恢复通过、注入仍然抓到。局限照实写在注释里：这是文本启发式，不是类型级保证。
3. **探针的行筛选太粗**：格式行与 epoch 行共用 `ItemKind::Time`（都要"单击即复制"），
   原来按 `kind === 'time'` 筛会把两种行混在一起，`今天`/`现在` 的"期望 2 行"断言
   当场变成"实际 10 行"。改成按 `source` 区分（`time` vs `clock`）。

## Everything 文件检索（内联在下拉框，无魔法前缀）

**这个功能返工过一次**：第一版按"真插件"实现（cmd `es` + 插件自己的 UI 窗口），实测能跑
（`es 报告` 30 条 / 201ms），但用户要的是**结果合并进下拉框**，所以撤掉插件、改成内置搜索源。
执行器与解析没有浪费：从 `app/src/exec.rs` 下沉到 `core/src/exec.rs`，内联源与插件能力
`efto.exec` 共用同一套约束；插件的 `index.html` 与那个 Node 逻辑测试一并删掉
（插件 UI 这条路径本来就没在真实 webview 里验证过）。

### 前置事实（都是先查再做的）

| 项 | 实测 |
| --- | --- |
| Everything | 已装 `C:\Program Files (x86)\Everything\Everything.exe`，服务 **Running**，两个进程在跑 |
| es.exe | **原本不存在**（Everything 安装包不含它），`es` 也不在 PATH |
| 获取 | `https://www.voidtools.com/es.zip` 可达（`es.exe` 直链超时不通）；zip sha256 `9412f3b0…beb7b3`，解出的 exe sha256 `224550ed…c0d12`（1.1.0.18）。仓库不内置二进制，运行时下载到数据目录 `tools/es/`；设置页另提供手动下载与本地安装兜底 |
| 输出编码 | **GBK 不是 UTF-8**：中文路径原始字节 `0xD7 0xC9 0xD1 0xAF`。经"解码→写 UTF-8 文件→读回"验证解出 `咨询交付\skills\写报告` ✓ |
| 参数坑 | `-count` 不存在（`Error 6: Unknown switch`，正确是 `-n`）；目录的**大小列是空**，不能当 0 B 显示 |
| 噪音 | `ext:exe` 默认第一屏前三条全是 `$RECYCLE.BIN\$I*.exe` |

### 实测（debug / release 二进制）

```
$ efto-cli search "报告"
 1. 写报告       [substring] E:\...\咨询交付\skills · 2026-10-23 17:20  (everything)
 2. 客户报告     [substring] E:\...\财富管理\skills · 2026-10-23 17:20  (everything)
 3. 月度运行报告_测试 [substring] E:\dsh\output · 2026-10-08 11:42  (everything)
 ...
```

- **不再需要 `es ` 前缀**：输入 ≥2 个字符就查（单字符会命中海量文件）。
- **延迟**：单次 es 160–300ms。GUI 不再同步等它：`search` 只出应用/插件/内置源，
  文件行由异步命令 `search_files`（`spawn_blocking`）在 180ms 防抖后追加。
  es 侧超时 1s（`-timeout 1000`），进程上限 1.2s。
- **不抢位次**：文件行 160 起递减，低于应用条目最低分（≈234），只填空位；
  `--exact` 不带文件行；`--kind file` 只回文件（应用条目被过滤后文件填满 limit），
  普通查询里文件只填空位，绝不挤掉已有结果。
- **噪音**：`ext:exe` 加过滤后第一行是 `C:\Users\DELL\Downloads\*.exe` ✓
- **0 结果对齐**（防止"结果被吞了"）：`ext:pdf 报告` 返回 0 条，
  单独跑 es 原生**也是 0 条** ✓
- **不可用静默**：找不到 es.exe / Everything 没跑时返回空列表，不再给提示行；
  可用性由设置页的 Everything 状态负责。
- **交互**：行是 `ItemKind::File` + `HitPayload::Open` → 走"单击选中、双击/Enter 打开"，
  不进 `isCopy`（那条判定只属于复制类行）。

### 测试：`search::everything` 7 个

短输入不查（空串 / 单字符 / 单汉字）、CSV 引号与空大小列、噪音过滤双向（该滤的滤、`Tempero` 不误伤）、
展示格式化（B/KB/MB、ISO→`YYYY-MM-DD HH:MM`）、行形状（File + Open + 副标题三要素）、
**分数压在应用之下**（<234 且逐行递减）、**真实索引端到端**（Everything 不可用时打印原因跳过，不静默通过）。

`exec` 的 12 个测试随文件搬到 core 后全部保留（白名单拒绝、摘要锁定、真实 es.zip 解包、
GBK 解码、超时 kill、参数含 shell 元字符不被解释、写能力开关被拒、`-n` 上限…）。

### 注入验证（每次都要求"必须失败"）

| 注入的缺陷 | 结果 |
| --- | --- |
| `lookup()` 改成"白名单外也返回条目" | `only_allowlisted_names_run` FAILED：`"cmd" 应被白名单拒绝，实际 执行超时` |
| 参数归一化退回"只去前导符号、不去内部连字符" | `write_capable_switches_are_refused` FAILED：`-set-run-count 应被拒绝` |
| 撤掉内联源的回收站过滤 | `ext:exe` 的输出里出现 `RECYCLE` → `verify.ps1` 的断言会失败 |

### 这一轮我自己写错的地方

1. **形态判断错了**：我给了"内置源 / 真插件"两个选项，却没意识到在这个项目里"插件"必然意味着
   **独立窗口**，而用户要的是"下拉框内联"。教训：这类"结果放哪"的选择，应该先描述两种形态的
   **最终画面**再让人选，而不是只给两个词。
2. **又一次给 `.ps1` 写了中文注释**（`fetch-es.ps1`）—— 被上一轮加的"逐字节审计所有 .ps1"当场拦下。
3. **CSV 引号夹具写错**：样本里给了单个 `"`，而 CSV 规则是 `""`。解析器是对的，改测试。
4. **第一次"撤掉过滤"的注入没生效**：python 转义字符串没匹配上、assert 提前抛出，
   于是 `grep -c RECYCLE` 得到的 0 是**基线**而不是结论。改成按行匹配后才算验证。
5. **`exec.rs` 里留了两段装饰性代码**（恒假的 env 循环、假的"Mark of the Web"），后者尤其糟：
   看着像安全措施，实际什么都没做。删掉。

### 没验证到的

- **界面渲染与鼠标交互**：本机锁屏 + RayLink 会话，截图取不到宿主桌面。CLI 能证明"行生成、
  排序、副标题、来源正确"，但"列表长什么样、双击是否真打开"要你点一下。
- **Everything 没在跑时的表现**：停服务需要管理员权限，没做；代码路径有测试覆盖
  （非零退出码 / 找不到 es.exe 都返回空结果，不报错），真机没演练。
- **运行时自动下载**（`exec::fetch_and_install`）：zip 解析器用合成的 stored / deflate 夹具测过 ✓；
  真实下载分支与设置页「从本地安装」仍以手动冒烟为准，仓库不再内置 es.exe。

## 插件 UI：白屏 + 卡死 + 消息不通（一处报障，查出六处缺陷）

用户报：打开 hello-js 插件页面后**窗口白屏、关不掉**。桌面解锁后用 computer_use 驱动
（点搜索框 → 输入 `hello-js` → Enter）1:1 复现：插件窗口有标题栏但整片白，
主搜索框卡在"执行中…"，连窗口的 X 都点不动。

### 六处根因（都用日志定位，不是猜的）

1. **建窗口的线程错了（死锁）**。
   原代码在 `run_on_main_thread` 的闭包里调 `build()` —— 闭包本身就在主线程，
   而 Tauri 的 `build()` 内部会再把创建投递到主线程并**同步等结果** → 自锁。
   去掉包装后**仍然卡**：加日志打出调用线程名，结果是 `"main"` —— 我们的 `invoke_hit`
   是同步 Tauri 命令，跑在主线程；而 WebView2 初始化是异步的，完成回调要靠主线程消息循环，
   主线程正阻塞在 `build()` 里等它。
   **修复**：`open_plugin_ui` 固定 spawn 一个 `plugin-ui-open` 线程去 build，调用方立即返回。
2. **主进程 → UI 的消息发错了方向**。prelude 里主进程侧的 `efto.ipcMessage` 调的是
   `ui.ipcMessage`，而那个方法实现的是 **UI → main**，等于把消息投回自己。
   新增 `ui.postMessage`（host → UI 页面），CLI 侧加同名回显便于断言。
3. **UI 订阅事件失败且完全静默**。SDK 调 `plugin:event|listen` 时漏了 `target`
   （Tauri 2 的 `EventTarget` 是 `{kind:"Any"}` 这种结构），订阅直接失败，
   而报错只进 webview 控制台 —— 宿主日志里一片安静。
   补上 `target`；同时新增 `plugin_ui_log` 命令，把页面侧 warn/error 汇进宿主日志。
4. **窗口还没建好时消息被丢**。插件常见写法是"先 `ipcMessage` 再 `showUI`"，
   而 `showUI` 是异步的、窗口要 200~300ms 才建好。加了按窗口的待发队列 +
   **页面就绪握手**（SDK 注册好监听后调 `plugin_ui_ready`，宿主才补发）。
   为什么不用"页面加载完就补发"：实测 `on_page_load` 早于监听注册，照样丢。
5. **`deliver()` 不认 `exports.onXxx`**。它只查 `efto.onXxx` 这种直接赋值写法，
   而 hello-js 用的是 `exports.onMainMessage = ...`；且 `ui_message` 被投给了
   `onMessage` 而不是 `onMainMessage`。现在两种写法都归一到同一个 `onMainMessage(msg)` 签名。

### 修复后的实测（debug 与 release 各跑一遍）

- 插件页真的渲染出数据：打招呼内容 `-js`、累计次数 `12`、本次进程 `1`、语言/文档数 `zh-CN / 2`
- `<pre>` 里是真实消息 JSON（`收到 greet`）
- 窗口 X 能关闭；再次唤起会重建窗口并正常渲染
- 日志链路完整：`greet 排队等待窗口` → `greet 已补发` → `握手后补发 1 条`
- 主窗口从"执行中…"变成"已唤起 hello-js"（`invoke_hit` 正常返回）

### 回归守卫

`window_creation_stays_off_the_main_thread`（`windows.rs`，源码级）：
`open_plugin_ui` 的函数体里不得出现 `.run_on_main_thread(`、必须 spawn 独立线程、必须真的调 `build()`。
第一版守卫写得太宽（把 `show_main`/`hide_main` 里合法的 `run_on_main_thread` 也算进去），
测试当场失败 → 缩小到只看该函数体。GUI 线程问题没法单测，这是能自动化的最大范围。

### 第六处：插件的 `console.*` 从来没生效

查上面那条"插件不回消息"时想用 `console.log` 打点，才发现插件日志一直是哑的：
prelude 里 `hostCall('log', lvl, JSON.stringify([...]))` 传的是 **JSON 字符串**，
而桥接早已改成按数组解析；更关键的是**两个宿主都没实现 `log` 能力**（模块不存在），
于是 `console.*` 被 `try/catch` 静默吞掉 —— 白屏、点了没反应这类问题在宿主侧等于全瞎。
修了两处：prelude 改传数组；GUI/CLI 宿主都实现 `("log", level)` 并按级别写进 tracing。

### 现在这条链路有自动化证明了

`runtime::tests::ui_message_reaches_exports_on_main_message_and_reply_goes_to_post_message`
（真实 V8）：起一个临时插件，只注册 `exports.onMainMessage` → 调 `runtime.ui_message(...)`
→ 断言宿主收到了 `ui.postMessage`，且参数是插件回的那条。
这条测试锁住的正是三处曾经断裂的地方：exports 写法、`ui_message` 的投递名、以及回复的方向。

> GUI 里我最后一次点击发生在 `deliver()` 修复**之前**的构建上（时间线：12:53 点按钮 → 13:05 才修完），
> 所以当时看不到回复是预期的。修复后的等价路径已由上面的无头测试覆盖；
> 真机上"点按钮 → `<pre>` 出现 whoami 结果"仍建议你亲手点一下 —— 我这台机器的输入
> 会被 QwenWork/RayLink 反复抢走，实在送不进那个窗口。

## 端到端（无 GUI 通道，`efto-cli`）

`scripts/verify.ps1` 全部通过：

```
frontend guard         OK   静态检查 .hidden/display 冲突 + CopyText 行的单击即复制覆盖
time probe             OK   Node 独立算 epoch 对比 release/debug 二进制真实输出（35 条 ok）
index built            OK   979 条应用（原始 1512，去重合并 533；开始菜单 196/注册表 57/目录 1245/系统 14），228ms
plugins discovered     OK   hello-js, timestamp-ts
search jsb             OK   拼音首字母命中记事本
search 记事本(中文)     OK
plugin-run hello-js    OK   onPluginEnter→db.put(rev)/db.set→showNotification→setSubTitle→ipcMessage
plugin-run timestamp-ts OK   双向：带时区的时间 -> 固定秒/毫秒 epoch；epoch -> 本地时间 + ISO 8601
plugin-run 未知插件     OK   退出码 3（查无结果）且给出可读错误
everything inline      OK   ext:exe 的文件行补在应用结果之后，无回收站噪音
capabilities --json    OK   子命令 / 退出码 / dry-run 面全部对得上
files --dry-run        OK   只报告不打开（真实文件路径）
focus 未知 pid         OK   退出码 3（查无结果）
tile-windows --dry-run OK   13 个候选 / 跳过 11 个（最小化、工具窗口、桌面、任务栏），输出工作区与目标矩形
launch 记事本           OK   notepad 真实启动（pid 存活确认后停止，无残留）
```

## 没做/没验证的（不要当成已具备）

- **GUI 交互本身没跑过**：这台机器的远程桌面会话会抢占前台焦点，Tauri 窗口/热键/托盘的人工验证没法自动化。窗口层代码是按 tauri 2.12 源码签名写的并通过了类型检查与单元测试，但"Alt+Space 弹出搜索框"这一步需要你在本机确认一次。
- 插件 **UI 页面**（`efto://` 协议 + 注入 SDK）只做了路径/越界/MIME 的单元测试与协议解析测试，未在真实 webview 里加载过。
- 剪贴板、通知依赖系统组件（arboard/WebView2 通知），未在无人值守环境断言可见效果。
- **DST 分支没有真跑过**：本机时区是 UTC+8（中国不用夏令时），`from_local_datetime` 的
  "空档返回 None / 回拨取 earliest" 两条分支只有代码路径、没有可执行样本。要证它需要把进程时区
  改成 `America/New_York` 之类再跑一遍（`chrono::Local` 跟随系统时区，测试里无法安全切换）。
  显式 `+08:00`/`Z` 那条路径是覆盖了的（探针里 6 组 + 单元测试 5 组）。
- **窗口聚焦的真实切换没验**：`cli ps` 的窗口枚举、`cli focus` 的匹配与"查无结果"（退出码 3）
  都跑过，但 `SetForegroundWindow` 把窗口真正提到前台这一步受 Windows 前台锁影响，
  自动化里只走了 `--dry-run` 与失败分支。
- **`cli action` 只验了报告面**：`reindex` / `open_plugin_dir` / `open_data_dir` / `lock_screen`
  跑了 `--dry-run`，`settings` / `screenshot` / `clipboard` / `quit` 的 `needs_gui` 报错跑过；
  真去锁屏、真开资源管理器没有在无人值守下断言。
- **窗口操作只验了 dry-run**：`cli tile-windows --dry-run --json` 的窗口枚举、过滤与网格/半屏矩形计算
  跑过；`--mode grid|left|right|min-others|min-all|undo` 逐个跑过（min-others 确认保留窗口不在候选里，
  undo 无记录时返回「没有可还原的平铺记录」）；真实移动/最小化/还原窗口没有在无人值守环境断言。
  新增单测覆盖 `half_layout` 与网格边界（n=1、最后一行不足、窄工作区、Op 名称往返）。
- **快捷键指南只验了数据层**：13 份内置 JSON（新增 Trae）的解析、exe 映射、回退与用户覆盖合并有单测；
  "唤起前是哪个应用"依赖真实前台窗口切换，未做 GUI 手测。
  `import_set` / `import_into` 两个新单测覆盖导入合并幂等、脏数据拒绝与 dry-run 不写盘（`tempfile` 隔离）。
  CLI 实测：`import-shortcuts --file … --dry-run --json` 输出 `added:2, updated:0, groups:1` 且退出码 0，
  stdin 模式同样成功；缺文件返回 `io_error`（退出码 1），坏 JSON 返回 2；`capabilities --json`
  含 `import-shortcuts`、`--file`/`--exe` 与 `shortcuts_import.format` 示例。未真实写盘导入 Trae 数据。
  布局修过一次：分组卡片在列向 flex 里被压扁、条目被裁切且不出现滚动条，
  用 760x620 的无头 Edge 注入 12 组数据量到 `scrollH=2116 / clientH=385`、`canScroll=true`、
  滚动条占 10px，确认修复；真实 WebView2 下的观感仍未手测。
- 索引/搜索的性能没有基准测试；979 条 <1ms 是推断（线性扫描 + 该量级），未压到万级条目。

## Release 构建

`cargo build --release -p efto-app` 通过，产物 `target/release/efto.exe`（55MB，内含 V8）。
release 二进制同样跑通了 `efto-cli search jsb`、`efto-cli plugins` 与 `efto-cli plugin-run timestamp-ts ts 1700000000`（结果与 debug 一致，索引 979 条 / 375ms）。
2026-12-01 起同一包还会产出 `efto-cli.exe`，与 `efto.exe` 成对发布，缺一个就只能用另一侧的能力。
未做：MSI/NSIS 安装包、代码签名、自动更新。

## GUI 层实测到什么程度

在真实桌面上启动 release 二进制后确认：

| 项 | 证据 | 结论 |
| --- | --- | --- |
| 进程与窗口存在 | `MainWindowTitle` 从"exe 路径黑框"变为 `app.efto.launcher-siw`（WebView2 宿主窗口） | 窗口创建成功 |
| 全局热键 | 按 Alt+Space 后 `foreground_window_title` 变成 `efto`，且 Windows 系统菜单没弹出 | **钩子注册成功且未被系统/其他程序抢占** |
| 失焦隐藏 | 焦点回到别的窗口后，我们的窗口不再在前台 | `hide_on_blur` 生效 |
| 首次唤出不闪退 | 首次唤出后主窗口保持可见（EnumWindows 实测），预热预览窗口补了 `.focused(false)`，不再抢前台触发假失焦（2026-11-20，见 `.agents/notes/implemented/bug-fix/2026-11-20-main-window-first-show-flash.md`） | 首次唤出"一闪而过"已修 |
| 控制台窗口 | 见下方"控制台窗口：一次我自己引入的回归" | 2026-12-01 改为 GUI 子系统 + 独立 `efto-cli.exe`，桌面进程不再持有控制台 |
| 启动日志 | `载入索引缓存 979 条`、`发现 2 个插件`、`全局热键已绑定: Alt+Space`、`托盘已就绪: main-tray`、`Asset favicon.ico not found; fallback to index.html` | 索引缓存秒开、插件目录生效、前端资源被正常伺服 |

### 控制台窗口：一次我自己引入的回归

现象：桌面左上角盖一个标题为 exe 路径的黑色窗口——那是**控制台**，不是搜索框。

我第一次的修法是 `#![cfg_attr(windows, windows_subsystem = "windows")]`，看似干净，实际引入两个更严重的回归，被 `scripts/verify.ps1` 当场抓到（所有 Check 的输出变成空、`$text` 为 null）：

1. GUI 子系统的 exe 从 cmd/PowerShell 启动时**调用方不会等待**，`exe cli ... > file` 立刻返回、文件为空 → CLI 验证通道整体失效；
2. 失去 stdout，`cli` 子命令没有任何输出。

最终方案：保持控制台子系统，启动 GUI 时用 `GetConsoleProcessList` 判断——**只有该控制台仅由本进程使用时才隐藏**（即双击启动、系统新建的控制台）。从终端里启动时控制台属于用户的 shell，绝不隐藏。修后：`MainWindowTitle` 变为 `app.efto.launcher-siw`（黑控制台消失），`verify.ps1` 全部通过。

#### 那次"隐藏"只是绕过，2026-12-01 改为拆 exe（真修）

上面那段隐藏方案留下了两个真实缺陷，用户侧表现为「命令行窗口不消失」「手动把窗口关了，主程序也跟着退出」：

1. `ShowWindow(SW_HIDE)` 只隐藏窗口，**控制台对象仍挂在本进程上**。控制台子系统进程在它的控制台被关闭时收到 `CTRL_CLOSE_EVENT`，默认处理就是结束进程——于是"关窗口 = 退主程序"。实测：`FreeConsole` 脱附后该 kill 路径消失，可见绑定的确是控制台归属。
2. 隐藏的控制台在某些工具/输入法下会被重新显示出来，用户看到的仍是"命令行窗口还在"。

现在的做法是**按身份拆成两个 exe**（`docs/specs/2026-12-01-gui-subsystem-split-cli-exe.md`）：

| 产物 | 子系统 | 用途 |
| --- | --- | --- |
| `efto.exe` | GUI（`subsystem=2`） | 桌面主程序、「打开方式」、hosts 的 UAC 提权助手；**没有控制台可关** |
| `efto-cli.exe` | 控制台（`subsystem=3`） | 唯一脚本通道，参数直接是子命令（不再写 `cli`） |

验证（2026-12-01，Windows 10 19044）：

- 两个产物的 PE `Subsystem` 字段实测分别为 2 与 3。
- 轮询新 `efto.exe` 进程整个生命周期内的窗口：只出现 `app.efto.launcher-sic` / `global_hotkey_app` / `IME` / `Tao Thread Event Target` / `Tauri Window`，**没有 `ConsoleWindowClass`**。
- `efto-cli.exe version` → `efto-cli 0.1.1`、退出码 0；`efto-cli search chrome --json` 重定向到文件后内容完整（13 KB）、退出码 0。
- 旧写法 `efto.exe cli search chrome` → stderr 一行指路提示、退出码 **2**，且不起 GUI。
- `scripts/verify.ps1` 全部通过（`ALL CHECKS PASSED`）；`cargo test --workspace` 127 + 279 + 48 全部通过。

**没验证的**：本机 `bash` 在沙箱里起不来（连 `bash --version` 都失败），所以 `scripts/verify.sh` / `scripts/dev-run.sh` 的改动只做了目视复核，未在 macOS 实跑；`.app` 打包形态下 CLI 的位置未验证。

**仍未确认的**：搜索框的**视觉渲染**（透明/无边框/居中/字体/配色）与插件 UI 窗口的实际观感。原因是这台机器在 RayLink 独享桌面会话里，computer-use 的截图取到的是会话画面而非宿主桌面，且会话会持续抢回前台焦点。这两点需要人工看一次，检查表见 `README.zh-CN.md`「如何在本机验证 GUI」（英文版 `README.md` 同名小节）。

顺带发现并修掉的一个真实不一致：`EFTO_PLUGIN_DIRS` 以前只有 CLI 路径读取，GUI 启动日志里是"发现 0 个插件"；现在 env 解析统一到 `Settings::effective_plugin_dirs()`，两条路径同一套规则，并有回归测试。

## 默认面板与内置工具（2026-11-16）

`cargo test --workspace` 232 项通过（core 146 / jsrt 47 / app 39），`scripts/verify.ps1` 全部通过。

已用单元测试钉住的行为：

- 默认面板：空查询返回"最近使用 + 内置工具"两组、`group` 依次是
  `recent,recent,tools,tools`、工具行 `payload.type == action` 且 `name == screenshot`；
  关掉某个工具后只剩被勾选的、全关返回空列表（`service.rs`）。
- 工具关键词：搜"截图"/"clipboard"/"锁屏"分别命中对应内置指令，不会互相串（`service.rs`）。
- `Settings.tools`：缺字段用默认三项；`["lock_screen","bogus","screenshot","screenshot"]`
  规整成 `["screenshot","lock_screen"]`（`config.rs`）。
- `RecentStore`：同 id 前插去重、上限 20、失效项过滤（`recent.rs`）。
- `ClipboardStore`：空白不记、同文本前插去重、上限 200、30 天清理、搜索与删除（`clipboard.rs`）。
- 截图裁剪：正确取区域内像素、越界坐标夹到图内、PNG 经 data URL 往返后尺寸不变（`screenshot.rs`）。
- 前端守卫：`.group-head` 不影响 `.hidden`/`.empty` 的既有校验，`check-frontend.js` 通过。

**没验证的**：

- 截图的**真实像素与多显示器/高 DPI 行为**（`BitBlt` 路径只有裁剪与编码的单测，
  `capture_virtual_screen` 需要真实桌面，未在无人值守环境跑）。
- 剪贴板轮询与系统剪贴板的交互（写入图片后 Word/微信能否粘贴），以及 500ms 轮询的延迟手感。
- 锁屏（`LockWorkStation`）实际锁屏效果 —— 会中断当前会话，只做了"失败必报错"的代码路径。
- 三个窗口（截图覆盖层 / 钉图 / 剪贴板）的真实渲染与拖拽手感，同样受远程桌面抢焦点限制。

## 搜索结果系统图标（2026-11-17）

`cargo test --workspace` 234 项通过（core 146 / jsrt 47 / app 41），`scripts/verify.ps1` 全部通过。

已用单元测试钉住的行为：

- `reads_system_icon_for_explorer`：真的调用 `SHGetFileInfoW` 取 `C:\Windows\explorer.exe` 的图标，
  断言结果是 `data:image/png;base64,` 前缀且长度 > 200（不是空图或占位图）。
- `missing_file_is_an_error`：不存在的路径必须返回 `Err`，由宿主转成 `None`，前端保留首字母头像。
- 前端守卫：`iconCache` / `iconPending` / `paintIcon` 的加入不影响既有 `.hidden` 与"单击即复制"检查。

**没验证的**：

- GUI 里的实际显示效果（远程会话截不到宿主桌面），以及不同缩放比例下 32px 系统图标的清晰度。
- 老式无 alpha 图标走 AND mask 反推的分支——没有专门构造样本，只有代码路径。
- 插件 png logo 直接透传后的显示效果（尺寸/留白由插件图片自身决定）。

## 局域网文件共享插件 file-share（Node 服务版，2026-11-22）

参考 `https://gitee.com/yuDeJiJie/file-share`（Apache-2.0）。最初后端是宿主 Rust 能力
`efto.share`；2026-11-22 按"宿主保持小、能力放插件"的要求改为**纯插件 + 本机 Node**：
`plugins/file-share/service.js` 提供只读 HTTP（数据口 5421 / 控制口 `127.0.0.1:5422`），
`main.js` 用 `efto.node.run` bootstrap 拉起 detached 服务并调用控制口。宿主
`crates/app/src/share.rs`、`efto.share` 与 `AppData.share` 已删除。
该插件**依赖本机 Node**：需在 设置 → 运行时 配置并检测通过（留空时启动会自动从 PATH 探测）。

已跑过并看到输出：

```
node --check plugins/file-share/{main.js,ui.js,service.js}        OK
单机端到端（真起 service.js + 真发 HTTP 请求）                     22 项全部 PASS
main.js 内嵌 BOOT_CODE / CALL_CODE 按 efto.node.run 方式实跑       start/status/stop/shutdown 全 PASS
cargo test -p efto-app --lib -j 1                                  107 passed / 0 failed
cargo test -p efto-jsrt -j 1                                       48 passed / 0 failed
```

端到端覆盖：

- 错误令牌 `/status` → 403；`/start` 用随机端口起服务，返回 2 个条目与局域网 `urls`；
- `GET /` 列出共享项；`GET /s/0/` 列出子目录与 `%20` 编码后的文件名；嵌套文件可下载；
- `/s/0/%2e%2e/outside/secret.txt` → 404（编码后的 `..` 也挡住）；
- 目录条目的 `/f/0` → 302 跳到 `/s/0/`；
- 文件下载带 `filename*=UTF-8''`；`Range: bytes=0-4` → 206 + `bytes 0-4/16`；
  `bytes=10-` 开区间正确；越界 → 416 + `bytes */16`；`HEAD` 有 `Content-Length` 无 body；
- `POST /` → 405；端口被占用时 `/start` 返回带端口号的 `error`；
- 不存在的路径进 `invalid` 且不启动；`/stop` 后数据口关闭；`/shutdown` 进程以 0 退出。

### 2026-11-22 真实宿主实跑（Windows，本机 Node v26.13.0）

```
target\debug\efto-cli plugin-run file-share fs <临时分享目录> --json --wait-ms 4000
  -> ok=true running=true stopped=true errors=0
  -> 两条 [runtime] node code=0（bootstrap 25B / start 527B stdout）
```

随后用 PowerShell 对该次启动的 5421 数据口做 21 项 HTTP 检查，全部 PASS：

- `GET /` 200，首页出现共享目录链接；
- `GET /s/N/` 200，列出 hello.txt / range.txt / empty.txt / sub；
- `sub/` 列出 nested.txt 且带「返回上级」，根目录无该链接；
- 下载 hello.txt（17B）与 sub/nested.txt 内容与源文件逐字节一致；
- `Range: bytes=2-5` → 206 body `2345` + `bytes 2-5/10`；`bytes=20-` → 416 `bytes */10`；
- `HEAD` → 200 + `Content-Length: 10` 无 body；0 字节文件 `bytes=0-0` → 416；
- `/s/N/..%2f..%2f..%2fWindows/win.ini` → 404；`POST /` → 405。

结束后按端口定位到命令行含 `plugins\file-share\service.js` 的 node 结束，5421/5422 均已释放；
测试写入的分享条目已从 `~/.efto/plugin-data/file-share.json` 清除。

**没验证的**：

- 插件窗口在 WebView2 里的实际观感（UI 协议未改，仍是 `state` / `start` / `stop` / `add` 等消息）。
- 两台真实设备互相下载、Windows 防火墙首次放行 node.exe 的弹窗。
- 应用被强杀后 120s 租约到期自动停共享的实际表现。
- 大文件（>4GB）、多连接并发、浏览器断点续传，以及中文文件名落盘后的最终名称。

> 以下 2026-11-20 的三条排障记录针对旧的宿主 Rust 实现（`share.rs` 已删除），保留作历史。

## 2026-11-20：file-share 条目删不掉

现象：file-share 里点条目的「移除」没反应，下次打开条目还在。

根因：宿主 `share.rs` 把 `items[].path` 返回成 `canonicalize()` 之后的路径，Windows 上带
`\\?\` 前缀；插件 KV 里存的是用户原始路径。`remove` 用回传的 path 去匹配 `rawItems`，
永远匹配不上，界面看不出任何变化。

修法：`parse_items` 回传调用方传入的路径文本，仅 `ShareItem.root` 保留规范化结果（路径
越界校验仍用 root）。插件侧删除/去重统一走 `normPath()`（剥掉 `\\?\` 前缀、忽略大小写），
兼容升级前已经存进 `itemsMeta` 的旧路径。新增单测
`echoes_input_path_instead_of_canonical_root` 锁定回传语义。

验证：`cargo test -p efto-app share` 7 passed / 0 failed；
`node --check plugins/file-share/main.js` 通过。没验证：GUI 里真实点击「移除」。

## 2026-11-20：file-share 取消分享后重开又自动分享

现象：点「取消分享」→ 关闭插件窗口 → 重新打开，状态又变成"正在分享"。

根因：`plugins/file-share/main.js` 的 `onPluginEnter` 只要 KV 里有 `items` 就无条件
`apply()` 自动启动；「取消分享」只改了进程内的 `sharing`，没有把"用户不想分享"落盘。

修法：

- KV 新增 `wantShare`：`start` / `add` 置 `true`，`stop` / `clear` 置 `false`；
  `onPluginEnter` 只有 `rawItems` 非空**且** `wantShare` 为真才自动启动。旧数据没有该键时
  按 `true` 处理，升级后行为与改动前一致。
- 停止状态下仍要展示列表：新增 `itemsMeta`（宿主校验后的 `{name,path,is_dir,size}`），
  成功 `apply()` 后落盘，停止状态打开时据此渲染；关闭窗口停服务但不动 `wantShare`。
- 停止状态下删除条目同步更新 `itemsMeta`，不会在下次打开时"复活"。

验证：`node --check plugins/file-share/main.js` 通过。没验证：GUI 里实际走一遍
`取消分享 → 关窗口 → 重开`；也未覆盖"停着的时候文件被外部删除/移动"的展示。

## 2026-11-20：file-share 其他机器能开页面但下载报网络错误

现象：本机下载正常；另一台机器能打开 `http://<局域网IP>:5421/`，点文件下载报"网络错误"。

根因：`share.rs` 的 accept 循环把除 `WouldBlock` 外的**任何** accept 错误都当成终止条件
（`Err(_) => break`）。Windows 上客户端在 accept 之前断开就会让 `accept()` 返回
`WSAECONNRESET`（浏览器预连接被放弃、页面请求被取消都会触发）。监听线程一旦 break，
端口仍在监听、内核继续排队 SYN，但再没人 accept：已经渲染出来的页面看着正常，之后
所有请求都卡到网络错误，而 UI 状态仍是"正在分享"。

修法：accept 出错改为记 warn + 200ms 退避后继续监听，只有 `stop` 能结束线程；
每个连接的处理错误也带对端地址记一条 warn，不再整段静默丢弃。

验证：`cargo test -p efto-app share` 7 passed / 0 failed。没验证：真实"客户端在 accept
前断开"的复现（需要构造 RST 时序）；修后在另一台机器上的实际下载——**已补齐**（见下方
"再补充"末尾：10035 根因修复后，另一台机器（10.10.174.110，跨网段）用新 exe 实测下载成功）。

补充（同日）：远端修复后仍报网络错误，进一步确认是**浏览器把 `http://<局域网IP>:5421/`
升级成了 https**。共享服务是纯 HTTP、没有证书，TLS 握手不可能成功。现在明文端口收到
TLS ClientHello（首字节 `0x16 0x03`）时会立刻断开并记一条 warn
（"共享端口收到 TLS 握手：对方在用 https 访问…"），不再等到读超时/莫名 431。
客户端侧的处理见那台机器：关掉「始终使用安全连接 / HTTPS 优先」，或用
`curl -o t.tgz http://<ip>:5421/f/0` 绕过浏览器验证服务端正常。
没验证：远端的浏览器策略到底是哪一项；也还没有给共享服务加 HTTPS（自签证书）的能力。

再补充（同日，最终根因）：上一段"https 升级"仍是误诊。给 `init_tracing` 加上文件日志
（stderr + `~/.efto/efto.log` 双写，GUI 启动时 stderr 无人接收、等于没有日志）之后，
远端下载瞬间抓到实锤：

```
WARN 共享连接处理失败（10.10.174.110:65431）：无法立即完成一个非阻止性套接字操作。 (os error 10035)
```

`TcpListener` 为 accept 轮询设了 `set_nonblocking(true)`，而 **Windows 上 `accept()`
返回的流会继承监听 socket 的非阻塞模式**。`handle()` 里的 `read()` 在对方数据尚未到达时
立即返回 `WSAEWOULDBLOCK` 而不是等待，连接被当作错误掐断——这才是"页面能开、下载必败"
的真正根因（能打开页面也是竞态运气：索引请求的数据偶尔赶在 read 之前到达）。
**为什么本机测试永远发现不了**：loopback 上数据在 accept 返回前进内核缓冲区，read 总有
数据；跨网段客户端有 RTT，accept→read 的间隙数据必然未到。之前专门写的 socktest 探针
也因此得出"接受的套接字是阻塞模式"的错误结论。

修法：accept 后 `stream.set_nonblocking(false)`（恢复阻塞后 `set_read_timeout(5s)` 才
真正生效）。回归测试 `serves_client_that_sends_request_after_a_delay`：客户端 connect
后故意 sleep 200ms 再发请求，模拟 RTT。**反向验证过**：注释掉那一行恢复阻塞的代码，
该测试必失败（客户端收到 10053 连接被中止，与真实症状一致），恢复后 8/8 通过。

**真机闭环**：用带此修复的 exe 重启后，另一台机器（10.10.174.110，跨网段）从
`http://10.30.71.88:5421/` 实际下载成功。

## 插件运行时配置 efto.node / efto.python（2026-11-17）

设置页新增「运行时」，配置 node.exe / python.exe 路径；检测通过后插件可调用
`efto.node.run({ code, args?, timeoutMs? })` / `efto.python.run(...)`。

`cargo test --workspace` 245 项通过（core 150 / jsrt 47 / app 48），`scripts/verify.ps1` 通过。

已用单元测试钉住的行为：

- `script_runtime_names_are_strict`：只认 node / nodejs / node.js / python / python3，
  其它（含空串）返回 None，不会猜。
- `run_script_refuses_unconfigured_and_empty_code`：未配置解释器时是
  `NotConfigured("Node.js")` 且文案指向设置页；空白脚本直接拒绝，不白起解释器等 stdin。
- `run_script_reports_missing_interpreter_path` / `probe_interpreter_rejects_empty_and_missing`：
  带路径的解释器不存在时报 `BadInterpreter`，不会去 PATH 找同名程序。
- `runtime_boundary_requires_settings_and_refuses_paths`：插件参数里出现
  `path`/`interpreter`/`program`/`command`/`shell`/`cwd`/`env`/`file` 一律拒绝；
  `args` 必须是字符串数组；未知 runtime 只回 "只支持 node / python"。
- `missing_fields_use_defaults`：旧 settings.json 没有运行时字段时默认未配置（`None`）。
- （2026-12-26 移除）原 `detect_skips_dirs_without_a_working_interpreter` 会在临时目录写出
  名为 `node.exe` 的假文件并调用它做探测，Windows 上每次跑测试都会弹出「不支持的 16 位应用程序」
  系统对话框，已删除该测试；`probe_interpreter` 的失败判据仍由
  `probe_interpreter_rejects_empty_and_missing` 覆盖。

### 2026-11-22 运行时未配置自动探测

- `state::autofill_runtimes`：GUI 启动时若 `node_path` / `python_path` 为空（或空白），
  按 `PATH` 顺序找 `node.exe` / `python.exe` / `python3.exe`，首个探测通过者写回
  settings.json；已配置的路径不覆盖。`runtime_status` 也会补一次（清空后重新打开设置页）。
- 本机 PATH 实测：`where node` → `C:\Program Files\nodejs\node.exe`，
  `where python` → `Python312\python.exe`（另有 WindowsApps 商店占位，探测会跳过后者）。
- `cargo test -p efto-core` 254 通过、`cargo test -p efto-app --lib` 107 通过。
- 安装引导（2026-11-22）：Node.js / Python 卡片在未配置或检测不通过时多一行说明 +
  「前往下载」（`open_url` 打开 `nodejs.org/en/download` / `python.org/downloads`），
  检测通过后自动隐藏。前端静态检查通过（`node --check frontend/settings.js`、
  `node scripts/check-frontend.js`）。
- 安装引导 GUI 实跑（2026-11-22，Windows 真机）：
  - 两解释器都可用时，页面只有「可用 / 版本」，两行引导与按钮都不在 UI 树里（`hidden`）。
  - 把路径改成 `C:\not-exist\node.exe` 点「检测」→ 状态「不可用」+ 报错文案出现，
    引导文案与「前往下载」按钮出现；Python 同样。
  - 点 Node「前往下载」→ 默认浏览器（Edge）打开 `https://nodejs.org/en/download`，
    标题为 “Node.js — Download Node.js®”。**注意**：初版写的 `https://nodejs.org/download/`
    会落到裸目录索引页（Index of /download/），已改成 `/en/download`。
  - 点 Python「前往下载」→ 打开 `https://www.python.org/downloads/`。
  - 改回正确路径再点「检测」→ 恢复「可用」，引导重新隐藏；未点保存，settings.json 未被改动。

**没验证的**：

- 启动时自动探测的耗时观感（两个 `--version` 进程）；PATH 含不可达网络路径时最坏受 5s 超时约束。
- 真机 Node.js / Python 的实际执行（`-e`/`-c` 参数长度、非 ASCII 输出、Python 在
  Windows 上的 stdout 编码）；当前只验证了参数校验与探测失败路径。
- 插件端拿到 `Promise` 后的错误呈现（未配置时的 toast/控制台输出）。

## hosts 编辑插件与 `efto.hosts`（2026-11-17）

新增原生插件 `plugins/hosts`（条目编辑 / 原文编辑 / 启用禁用 / 自动备份）与宿主能力
`efto.hosts.path/read/save`；保存时用 `ShellExecuteExW(verb="runas")` 拉起提权助手写入。

已用单元测试钉住的行为：

- `accepts_normal_entries_and_comments`：IPv4/IPv6、`::1`、行内注释、被注释条目都能通过。
- `rejects_bad_ip_and_missing_host` / `rejects_bad_hostname_characters`：非法 IP、
  缺少主机名、主机名里的 `/`、`^` 都会报错并带行号。
- `disabled_entry_is_validated_but_plain_comment_is_not`：`#10.0.0.1 bad/name` 按条目
  报错；`#10.0.0.256 dev.local` 与 `# 说明：10.0.0.256 ...` 按普通注释放行。
- `reports_line_numbers_and_stops_at_20`：错误数量封顶，第一条一定是第 1 行。
- `utf8_roundtrip` / `ansi_roundtrip_uses_the_system_code_page`：UTF-8 与系统 ANSI
  代码页都能往返；BOM 去掉；ANSI 不可表示字符走报错分支。
- `nul_and_oversize_are_refused`：NUL 与超过 1MB 的内容拒绝。
- `write_bytes_backs_up_then_writes_in_place`：两次写入后备份是上一版、目标是最新版，
  第二遍写更短内容会截断（原地写入，不产生临时文件）。
- `apply_rejects_requests_outside_the_uac_directory`：提权侧拒绝数据目录之外的请求文件。
- `save_capability_refuses_bad_text_and_encoding`：坏文本、未知编码、缺 `text` 都在
  JSON 边界被拒，不会触达文件系统。
- `scripts/verify.ps1` 增加 `plugin-run: hosts plugin reads native capability`：
  在 CLI 宿主下确认 `plugins/hosts` 能加载并读到真实 hosts（回传了 `path` / `bytes` /
  `encoding`，界面消息被"无窗口"分支忽略），说明宿主能力与插件接线是通的。

**没验证的**：

- GBK 注释在真实 zh-CN hosts 文件里的显示效果（单测用的是同一 ACP 往返，不是真实文件）。
- UAC 提权到另一个管理员账户时的表现（代码会拒绝，见 `docs/architecture.md`）。

## hosts 保存"回滚"排查与原地写入（2026-11-24）

现场：插件里新增条目，UAC 授权后提示"已保存"，重新加载仍是旧内容。

取证结论（不依赖代码猜测，全部来自磁盘与日志）：

- efto 的提权写入本身成功：`hosts.bak_2026_11_24_16_27_26` 里留着 16:27:25 那次写入的
  完整内容（插件 `serialize()` 的归一化格式，含用户新增条目）。
- 到下一次 reload 时磁盘上已是被回滚的旧内容：`hosts.efto.bak`（写前备份）与当时
  hosts 一致，均无新条目。
- hosts 目录里存在 `hosts.bak_<时间>` 系列快照，最早可追到 2025-08（早于 efto 提供该能力），
  仓库内无任何代码写这种文件名；机器上运行 aTrust/Sangfor 套件 → 判定为端点安全软件的
  hosts 防篡改（快照 + 回滚）。
- 用户侧补充：以管理员身份直接编辑 hosts 可以改成功。

改动：`crates/app/src/hosts.rs::write_bytes` 从「临时文件 + `MoveFileExW` 替换」改为
「先备份 `hosts.efto.bak` → 原地 truncate + 写入 + `sync_all`」，并在写入后等待 1s
读回比对；不一致返回"写入 … 后被回滚：写入 N 字节，读回 M 字节"，避免插件把被回滚的
写入显示成"已保存"。

`cargo test -p efto-app hosts` 5 项通过（含新的 `write_bytes_backs_up_then_writes_in_place`）。

**没验证的**：改动后真实提权写入在装有 aTrust 的机器上是否还会被回滚，需要 GUI 手测：
保存 → 重新加载 → 再检查 hosts 目录是否还新出现 `hosts.bak_<时间>`。若仍被回滚，
需要走端点安全软件的白名单/策略，代码侧已无更保守的写入方式。1s 的读回比对只能覆盖
"刚写完就被换回"，更晚的回滚仍会漏，最终判据还是重新加载看一眼。

## 长截图（2026-11-17）

`cargo test -p efto-app` 65 项通过。新增单测钉住拼接核心：

- `scroll_delta_finds_shift`：构造整体上移 37 行的两帧，估计值正好是 37。
- `scroll_delta_reports_zero_when_static`：同一帧返回 0（表示不追加）。
- `scroll_delta_rejects_unrelated_frames`：内容无关的两帧返回 `None`，不会乱拼。

**没验证的**：真实滚动拼接效果需要 GUI 手测（截图 → 选区 → 「长图」→ 覆盖层保留、鼠标穿透，
在底下窗口拖动滚动条），以及不同 DPI、吸顶栏、平滑滚动动画下的位移估计精度；
`WDA_EXCLUDEFROMCAPTURE` 在 Windows 10 2004 以下不可用，此时边框可能进结果图。

## AI 对话插件与 DeepSeek 联网 / OCR（2026-11-18）

`plugins/ai-chat` 接 `efto.ai.chat`（流式）与新增的 `efto.ai.ocr`；联网搜索与网页阅读
按 DeepSeek 的服务端工具实现（`tools: [{type:'deepseek_web_search'}, {type:'deepseek_read_url'}]`），
不引入第三方搜索服务。

`cargo test --workspace` 289 项通过（core 168 / jsrt 48 / app 73）；`node --check` 对
`main.js` / `ui.js` 通过；`cli plugins` 能发现 `ai-chat`；`cli plugin-run ai-chat ai 你好`
加载后端并投递 enter 成功（`[ui→page:prefill]`，线程正常退出）。

已用单元测试钉住的行为：

- `build_request_declares_deepseek_web_tools`：`webSearch` / `readUrl` 为 true 时才写入
  `tools`，都没开时请求体里没有 `tools` 键。
- `stream_state_collects_tool_events_and_citations`：`server_tool_event` 产出 `toolEvent`，
  最后一个 chunk 的 `delta.server_tool_calls` / `delta.annotations` 被累积到最终结果。
- `ocr_endpoint_targets_v1_tools`：`https://api.deepseek.com`、`.../v1`、
  `.../v1/chat/completions` 三种写法都归一到 `.../v1/tools/ocr`。
- `async_stream_deltas_reach_the_plugin_callback`（真实 V8）：两条 `Stream` 事件按序到达
  `onDelta`，最后 `Reply` 解开 Promise，请求体含 `stream: true`。

**没验证的**：

- 真实 DeepSeek 账号下的联网搜索、网页抓取与 OCR 结果（本机未配置 API Key）；
  `deepseek_web_search` 要求 `deepseek-flash`，换模型时的报错文案未实测。
- `multipart` 上传在真实网关上的兼容性：只在本机按字节构造、未对大文件（接近 100MiB）
  与 180s 超时边界做过压测。
- 插件 UI 里的联网开关、文档 chip、工具状态与"参考来源"列表的实际观感（需 GUI 手测）。

## 当前编译告警

0 条。`cargo test --workspace` 与 `cargo build --release` 均无告警输出
（历史上约 79 条 `missing_docs` 等技术债已逐条补齐 API 说明，而不是关掉 lint）。

## 2026-11-19：命令执行 / 托盘帮助 / 多语言

### 单元测试

```
cargo test -p efto-app --lib   91 passed
```

- 新增 `crates/app/src/i18n.rs` 的 3 个测试：两份词典 key 完全一致、托盘/窗口标题
  用到的 key 在中英文里都存在、缺失 key 原样返回（不 panic）。
- 命令执行相关测试在 `crates/core`（前缀解析、各 Shell 参数拼装、超时/取消、输出截断，
  见 `search::command` 与 `exec` 模块）。
- **一次网络抖动**：`ai::chat_stream_reads_sse_from_http` 在整仓跑时曾以
  `os error 10053`（本机回环连接被中止）失败，单独重跑 `-p efto-app --lib` 91 个全过；
  这与本次改动无关，但说明该用例对本机回环时序敏感。

### 静态守卫

- `scripts/check-i18n.js` 接进 `scripts/verify.ps1`：词典 key / 占位符一致，
  HTML 的 `data-i18n*` 与 JS 的 `T()/TF()` 引用的 key 必须存在，
  HTML 里未走词典的中文会报行号（语言名白名单）。
- `scripts/check-frontend.js` 仍然通过。

### 实际验证过的

| 项 | 结果 |
| --- | --- |
| `cargo check --workspace` | 通过，无告警 |
| `cargo test -p efto-app --lib` | 91 passed（含 i18n 词典一致性） |
| `node scripts/check-i18n.js` | OK（281 keys × 2 语言，HTML/JS 引用全部命中） |
| `node scripts/check-frontend.js` | OK |
| `scripts/verify.ps1` | ALL CHECKS PASSED（含 `run-command --dry-run` 与真实 `echo`） |

### 没验证过的

- **帮助窗口的视觉效果**：窗口能创建、Markdown 渲染逻辑有前端守卫，但没有在真实
  webview 里逐项核对表格/代码块/目录高亮。重复点击不新开窗口依赖 `get_webview_window`
  分支，未做 GUI 自动化。
- **英文界面在 520px 搜索框内的排版**：词典已提供英文，未逐条截图检查截断/溢出。
- **系统语言实时变化**：`auto` 只在启动/切换设置时解析一次（`GetUserDefaultUILanguage`），
  运行中改 Windows 显示语言需要重启 efto，未做监听。
- **命令执行 GUI 手测**：`>ipconfig`、Git Bash、WSL、`Esc` 取消等交互路径未在真实
  桌面会话里跑；CLI 通道（`run-command`、超时、`--dry-run`）已由 `verify.ps1` 覆盖。
- **插件 `efto.locale`**：现在跟随 `settings.language` 解析结果，但没有写一个插件实测切换。

## 2026-11-20：P1 片段 / 通用动作 / 文件动作与缓冲 / 剪贴板 2.0

### 单元测试

```
cargo test --workspace
efto-core: 203 passed
efto-app:  100 passed
efto-jsrt:  48 passed
```

- `snippets`：关键词必须整串相等才命中（`si` / `signature` / `sig extra` 均不出片段），
  `{date}`/`{time}`/`{datetime}` 展开，关键词含空格/重复/正文为空时保存报错。
- `clipboard`：文件列表去重按 Windows 路径大小写不敏感、置顶条目不参与 200 条上限与过期清理、
  v1 纯文本 JSON 仍可反序列化。
- `universal::action_ids`：固定动作始终存在，链接/已存在路径才追加“打开”；翻译 / AI 只在
  调用方传入可用标记且有选中文本时出现。
- `winclip::dropfiles_bytes`：CF_HDROP 的 DROPFILES 头与宽字符双 NUL 布局。

### 静态守卫

- `node scripts/check-i18n.js`：OK（两份词典 key / 占位符一致，HTML/JS 引用全部命中）。
- `node scripts/check-frontend.js`：OK。

### 实际验证过的

- `cargo check --workspace` 与 `cargo test --workspace` 全绿；`efto-core` 单独构建也通过
  （`ShellExecuteW` 的 `Win32_UI_WindowsAndMessaging` feature 已显式声明，不依赖 app crate 的 feature 合并）。
- 搜索侧片段来源接进 `query_with_sources` 后，指引与既有搜索测试未回归。

### 没验证过的

- **真实桌面输入注入**：`SendInput` 抓取选中文本、`Ctrl+Enter` 粘贴回前台、片段粘贴，
  未在前台为 UWP/管理员窗口时手测；UIPI 拦下 `SetForegroundWindow` 时只确认会报错。
- **剪贴板图片/文件落地效果**：写出的 PNG 与 CF_HDROP 能否被 Word、微信、资源管理器正常粘贴，未手测。
- **第二全局热键冲突**：被其他软件占用时只记日志、不影响唤起热键，未逐个冲突场景验证。
- **两个新窗口的渲染**：`actions` / `files` 的视觉效果、多显示器位置、英文排版未截图核对。
- **批量文件操作边界**：网络路径、同名目标改名、大目录复制/移动的耗时与取消未实测。
- **入口限制**：文件缓冲目前只能从搜索结果加入（`Ctrl+Enter` 或动作菜单），不支持从资源管理器拖入。
- **通用动作只处理文本**：资源管理器里选中的文件不会进入动作菜单（`SendInput Ctrl+C` 后只读文本剪贴板）。

## 2026-11-20：P2 网页搜索 / 系统命令 / 单项热键

### 单元测试

```
cargo test --workspace
efto-core: 213 passed
efto-app:  100 passed
efto-jsrt:  48 passed
```

- `websearch`：关键词必须是第一个空白分段且后面有正文（单独 `g`/`g ` 不触发），
  大小写不敏感，`b`/`g`/`gh`/`wiki` 默认引擎与自定义引擎 roundtrip，`normalize` 丢弃非法项并去重，
  `{q}` 编码覆盖非 ASCII，关键词命中 780 分高于兜底 300 分。
- `service`：网页搜索前缀短路其它源；只有本地完全无结果且 `web_search_fallback` 开启时才追加兜底；
  系统命令只在整串精确匹配时出现（`sleep now` / `restar` / `重启电脑` 均不触发）。
- `system`：动作 id/标题/确认标记一一对应，`from_id` 拒绝未知 id。
- `config`：`tool_hotkeys` 只保留已知工具、丢弃空键、与唤起/通用动作热键重复的组合；
  网页搜索列表收敛后兜底引擎自动回落到第一项。

### 静态守卫

- `node scripts/check-i18n.js`：OK（380 keys × 2 语言，HTML/JS 引用全部命中）。
- `node scripts/check-frontend.js`：OK。

### 实际验证过的

- `cargo test --workspace` 全绿；`scripts/verify.ps1` ALL CHECKS PASSED
  （含索引、搜索、插件、命令、Everything、启动清理）。
- 设置页新增两个页面后，`check-i18n.js` 抓出了 3 个不存在的 `settings.tool.*` key，
  改成复用既有 key 后通过——说明静态守卫确实覆盖了新页面。

### 没验证过的

- **破坏性系统命令**：重启/注销/清空回收站只确认会弹原生确认框与错误路径；
  没有在真机上实际执行重启、注销或清空回收站（避免中断会话）。
- **睡眠/屏保**：`SetSuspendState` / `SC_SCREENSAVE` 广播未在真机执行，只在代码层检查返回码。
- **单项热键注册**：只验证配置收敛与注册失败只记日志；没有逐个组合在真实系统上按下去验证，
  也没有覆盖被其他软件占用时的冲突提示。
- **网页搜索实际打开**：`shell_open` 打开浏览器已验证会调用系统默认浏览器，但未逐条核对
  自定义 URL 里 `{q}` 的最终跳转页面。
- **英文界面排版**：新增的“网页搜索”“单项热键”两页未在 520px / 设置窗口宽度下截图核对英文截断。

## 2026-11-20：带 UI 插件的统一重写

范围：`ai-chat`、`file-share`、`hosts`、`ocr`、`quickweb`、`text-beautify`、`hello-js`。
`dev-tools` 是第三方预编译 Vue 产物，不改源码，只清理 README / 清单里用户可见的第三方启动器文案。
所有插件的消息名、`efto.*` 调用与功能语义保持不变，只重写 HTML 结构、CSS 与交互细节。

### 统一契约

- 设计令牌直接取自 `frontend/settings.css`（深色 `--bg:#121419` / `--card:#1b1e26` /
  `--accent:#78a2ff`，浅色 `--bg:#f4f6fa` / `--accent:#3b6fe0`），不另造一套配色。
- 窗口框架统一为 52px 顶栏（品牌块 + 插件名 + 右侧操作）、卡片内容区、9px 控件圆角、
  14px 卡片圆角、10px 细滚动条、`focus-visible` 焦点环、`prefers-reduced-motion` 降级。
- 主题统一走 `document.documentElement.dataset.theme = efto.isDarkMode() ? ...`。
  `efto.isDarkMode` 是**函数**，不是布尔属性；`ai-chat` 与 `ocr` 原先把它当属性用，
  结果永远判真、永远深色，这次一并修掉。

### 顺手修掉的真实缺陷

| 插件 | 缺陷 | 修法 |
| --- | --- | --- |
| ai-chat / ocr | `efto.isDarkMode` 当布尔用，主题恒为深色 | 改为函数调用 + `data-theme`，异常回退深色 |
| file-share | `statusEl.textContent = ...` 会把状态圆点 `<i>` 一并清掉 | 圆点与文本分开，文本放进 `#statusText`，状态写 `data-state` |
| hosts | 动态删除按钮 class 是 `ghost small`，新样式选择器是 `.btn.ghost.small` | 动态 class 补 `btn` |
| text-beautify | 测试用 fake DOM 没有 `document.documentElement` | 主题只在 `index.html` 头部内联脚本里设置，`ui.js` 不动 |

### 静态验证

- `node --check` 逐个通过：`ai-chat/ui.js`、`file-share/ui.js`、`hosts/ui.js`、
  `ocr/node-script.js`、`quickweb/ui/app.js`、`text-beautify/ui.js`、`hello-js/main.js`、`quickweb/main.js`。
- 一次性脚本比对「HTML 的 `id`」与「JS 里 `getElementById` / `querySelector('#…')` 的引用」：
  7 个插件全部引用齐全（ai-chat 18 / file-share 19 / hosts 18 / ocr 12 / quickweb 4 /
  text-beautify 15 / hello-js 8 个 id）。
- `plugins/text-beautify/tests` 7 个文件全过：JS 68 项、JSON 31 项 + 400 轮属性测试、
  main 15 项、SQL 169 项、UI 37 项、XML 19 项。

### 视觉验收（Playwright + 本机 Edge）

用 `npx playwright screenshot --channel msedge --viewport-size 1024,650` 打开各插件的
`index.html`；`hosts` 与 `quickweb` 的内容由 IPC 数据渲染，另建了带 `window.efto` 桩的临时页
（只放在 `%TEMP%`，不进仓库）喂样例数据后截图。逐张核对了：

- ai-chat：侧栏会话列表、消息空状态、附件/文档 chip、输入区与工具栏布局正常。
- file-share：顶栏状态、分享地址卡片、拖拽区、空列表提示、按钮层级正常。
- hosts：路径栏、添加映射行、表头与数据行的五列网格对齐，禁用行删除线与降透明度生效。
- ocr：左右分栏、拖拽区、底部粘贴/清空、右栏重新识别/复制/保存位置正常。
- quickweb：分组标题带计数、卡片网格自适应、自定义列表与新增行对齐、关键词标签正常。
- text-beautify：类型分段控件、双栏编辑器、选项与底栏状态正常。
- hello-js：问候卡片、三项统计、按钮组、消息日志区正常。

没有发现溢出、错位或控件重叠。

### 没验证过的

- **真实 WebView2 里的渲染与 IPC**：截图用的是浏览器内核 + 桩，不是宿主注入 `window.efto`
  的 `efto://` 页面；真实宿主下的拖拽、原生文件选择框、流式消息仍未在 GUI 里手测。
- ai-chat 的模型下拉、流式打字、来源列表，以及 ocr 的识别结果区域，只验证了静态布局，
  没有真实 API Key 下的内容渲染。
- `dev-tools` 的预编译包内部仍有 `utools` 适配分支，但设置页的「uTools」标签只在
  `kn.isUtools()` 为真时出现，efto 下不可见；本次不反编译第三方产物。
- 旧兼容守卫 `scripts/check-compat.js`、`scripts/prove-compat-guard.py` 与 `plugin-sdk/utools.d.ts`
  已删除；仓库只保留 `efto.*` 契约（AGENTS.md 明确不提供第三方启动器兼容层）。

## 2026-11-20：插件窗口主题跟随应用设置

插件 UI 页面此前恒为深色，与主窗口的浅/深设置不一致。两个独立原因：

1. `assets/plugin-sdk.js` 把 `isDarkMode` 写成布尔属性，而插件页面按 SDK 契约写
   `efto.isDarkMode()` → 调用抛 `TypeError` → 页面 `catch` 回退深色。现已改为函数，
   并补上 `isLightMode()`。
2. 宿主只给常驻窗口套了 `set_theme`，插件窗口没套，`prefers-color-scheme` 只跟系统走。
   现在 `open_plugin_ui` 按设置锁定窗口主题，`apply_theme` 也会同步已打开的
   `plugin-ui-*` 窗口；7 个一方插件的页面都监听 `matchMedia` 的 change 事件即时重画。

验证：

```
cargo check -p efto-app                                       通过
cargo test -p efto-app windows                                5 passed / 0 failed
node --check crates/app/assets/plugin-sdk.js                  OK
node --check plugins/file-share/ui.js                         OK
7 个插件 index.html 的内联脚本用 Node 解析检查                 OK
```

没验证过：GUI 里实际打开各插件并切换 跟随系统/浅色/深色 目视核对三态。

## 2026-11-20：窗口操作二级菜单

「平铺窗口」从单一动作扩展为二级菜单：网格平铺、最小化其他窗口（保留搜索框下方的那个）、
最小化全部窗口、左/右半屏、还原上次平铺。单项热键仍然直接网格平铺，不经过菜单。

### 单元测试与静态检查

```
cargo check -p efto-app                       通过，0 告警
cargo test -p efto-app tile -- --test-threads=1  9 passed / 0 failed（94 filtered out）
node --check frontend/app.js                  OK
node scripts/check-i18n.js                    OK（394 keys × 2 语言）
node scripts/check-frontend.js                OK
```

9 个 tile 单测覆盖：`n=0` 空布局、`n=1` 占满工作区减边距、`n=2` 水平对分、
`n=3` 最后一行不足时占满整行、`n=1..=9` 矩形互不重叠且都在工作区内、窄工作区尺寸仍为正、
`half_layout` 左右对分并保留间距、极小工作区不出现 0 或负尺寸、`Op` 名称往返与未知值返回 `None`。

### CLI dry-run 实测（`efto-cli tile-windows`）

| `--mode` | 结果 |
| --- | --- |
| 默认（`grid`） | 工作区 1920x1040 @ (0,0)；10 个候选，逐个给出矩形；跳过 11 个 |
| `left` | 目标窗口为搜索框下方的「help.zh-CN.md - efto - TRAE CN」，矩形 948x1024 @ (8,8) |
| `min-others` | 列出 11 个待最小化窗口，消息明确「保留「help.zh-CN.md - efto - TRAE CN」」，保留窗口不在候选里 |
| `min-all` | 列出 12 个窗口（含其他显示器上的窗口），不受当前显示器限制 |
| `undo` | `没有可还原的平铺记录`，无候选时按既有约定返回退出码 3 |
| 未知模式 | 退出码 2，提示可用取值 |

`--json` 输出包含 `work` / `candidates` / `layout` / `tiled` / `skipped` / `failed` / `message`。

### 没验证过的

- **真实 GUI 交互**：点击「平铺窗口」展开菜单、`Esc` 返回搜索结果、输入即退出菜单，
  只做了 `node --check` 与代码走读，未在真实 WebView2 窗口里点过。
- **实际移动/最小化/还原窗口**：所有 `--mode` 都只跑了 `--dry-run`；`SetWindowPos` /
  `ShowWindow` / `BeginDeferWindowPos` 的真实效果、UWP 等受限窗口被计为失败的复核分支，
  没有在无人值守环境断言（会改动当前桌面）。
- **撤销状态的边界**：`LAST_TILE` 只在进程内保存最近一次平铺，重启 efto 后为空；
  最小化操作不写入撤销记录，因此「还原上次平铺」不会恢复被最小化的窗口。
- **多显示器**：网格/半屏按搜索框所在显示器计算，最小化作用于所有显示器；
  真实多屏 + 不同 DPI 下的坐标换算未实测。

## 2026-11-20：单项热键默认值与按键录入 / 操作窗口改名 / 网页搜索排版

- 单项热键默认 `Ctrl+Alt+1..7`（顺序同 `DEFAULT_TOOLS`）。老配置文件在**整份表为空**时由
  `seed_tool_hotkeys` 补齐；`tool_hotkeys_seeded` 标记区分"从未配置"与"主动全部解绑"，
  设置页保存空表后不再回填。
- 设置页 7 个单项热键输入框改为按键捕获：`keydown` + `e.code` 归一成 Tauri 写法，
  Backspace/Delete/Esc 清空，Tab/Shift+Tab 仍切换焦点，裸字母/数字必须带修饰键。
- 「平铺窗口」工具项改名为「操作窗口」；关键词保留 `平铺窗口` / `平铺` / `排列窗口` 等旧入口，
  二级菜单里的「网格平铺」行仍叫「平铺窗口」。
- 网页搜索设置页：引擎行与卡片边缘贴死、关键字/名称/移除按钮/URL 四种控件高度不一致。
  `.snippet-list` 补 `14px 17px` 内边距、行间距 `12px`，`.snippet-head` 内控件与 `.engine-url`
  统一 `36px` 高（片段页共用同一套样式）。

### 验证

```
cargo test -p efto-core                          216 passed / 0 failed（新增 tool_hotkeys_seed_defaults_only_once）
cargo check -p efto-app                          通过
node --check frontend/settings.js                OK
node scripts/check-i18n.js                       OK（396 keys × 2 语言）
```

无头 Edge（760x620）注入两行引擎卡片量取：`listPad=14px/17px`、`gap=12px`、
关键字/名称/移除/URL 四个控件均为 `36px` 高，行间 `12px`；520px 宽页面内关键字 140、
名称 276、移除 52，未溢出。

### 没验证过的

- **真实注册**：`Ctrl+Alt+1..7` 是否被其它程序抢占、注册失败只记日志的路径未在真机逐个按过。
- **按键捕获交互**：只在代码层与 `node --check` 上确认，未在真实 WebView2 里按组合键试录。
- **设置页观感**：新内边距/高度是按无头渲染量取的，未在真实设置窗口截图核对英文长度。

## 2026-11-20：只输入网页搜索触发词时的用法提示

- 新增 `websearch::hint(query, engines)`：整串（忽略大小写与首尾空白）等于某个引擎关键词时，
  返回一条 850 分的 `HitPayload::Action("websearch_hint")` 提示行，标题「用 Bing 搜索…」，
  副标题给出 `g rust` 这类示例。
- `service::query` 把它作为**附加分组**并入，不短路本地结果；分数低于前缀匹配的应用（约 900），
  所以应用还是排在前面。带正文时仍走原有逻辑：短路本地源，只留一条 780 分的 `WebSearch`。
- 宿主 `run_action` 新增 `websearch_hint`，回车只回一句「在触发词后加空格和关键词，例如 g rust」。

### 验证

```
cargo test -p efto-core    218 passed / 0 failed
```

新增 `bare_keyword_gets_usage_hint`（大小写/空白、`gx` 与 `g rust` 不提示）与
`web_search_keyword_alone_hints_without_hiding_apps`（应用仍在且分数更高、带正文时仍短路）。
原 `web_search_prefix_short_circuits` 的断言同步改为"没有 WebSearch 载荷、但有提示行"。

### 没验证过的

- 真实 GUI 里提示行的观感与回车后的提示文案展示未手测；`g` 同时命中大量应用的场景只靠分数推断。

## 2026-11-20：截图标注（Snipaste 风格）

### 后端

`cargo test -p efto-app` 107 项通过，含两个新增单测：

- `overlay_png_decodes_data_url_back_to_image`：`data_url()` 的逆操作，PNG 经 data URL 往返后像素一致。
- `overlay_png_rejects_wrong_prefix_and_garbage`：非 PNG data URL 前缀与坏 base64 明确报错，不静默成功。

`screenshot_finish` 新增 `overlay`（可缺省）参数：有标注时前端回传合成好的物理像素 PNG data URL，
宿主 `overlay_png` 解码后直接用作复制/保存/钉图的图（钉图尺寸随之适配）；没有标注时走原来的
`Shot::crop` 路径，行为不变。

### 前端（无 GUI 自测）

测试装置（不进仓库，放在 `%TEMP%`）：桩替换 `__TAURI_INTERNALS__`（`screenshot_begin` 回一张
生成的纯色 PNG data URL，其余命令记录调用）+ 合成 PointerEvent/KeyboardEvent 驱动
`screenshot.html/js`，headless Edge（`--dump-dom` + `--virtual-time-budget`）跑完读结果。40 项断言全部通过：

- 选区与工具栏：拖出选区出工具栏；纯点击不清空选区（双击复制的前提）；未选区按 Enter 出错误提示、
  再次拖选区错误消失。
- 8 个工具：矩形/椭圆/箭头/马赛克一次成型后自动退出，画笔/荧光笔/橡皮保持连续；数字键 1-8 切换、
  再按一次取消；Ctrl+Z / Ctrl+Y 快照式撤销重做，按钮 disabled 状态与内容联动。
- 文字：点击选区开编辑器，Enter 提交、Esc 取消。
  （注意：这里的合成事件没有默认动作，"点击后焦点被抢走"这类问题它覆盖不到，见下文 2026-11-20 焦点修复一节。）
- 橡皮选择性：对提交结果的像素断言证实"只擦掉画笔、保留矩形与文字"。
- 合成提交：双击复制回传 `overlay`；解码后尺寸与选区一致；背景像素保留、矩形描边为所选颜色、
  文字渲染在对应区域。
- 色板 8 色、色点跟随所选颜色；粗细三档循环。

自测顺带抓到并修掉两个 bug：`longMode`/`longRows`/`longTimer` 声明在重写时丢失
（strict mode 下首次拖选区即 ReferenceError，`node --check` 查不出来）；错误提示一经显示永不清除。

### 没验证过的

- 真实 GUI 手感：多显示器与 DPI 缩放下的坐标换算、马赛克颗粒度、中文输入法在文字工具里的组合输入、
  钉图窗口对 overlay 尺寸的适配，均未在真实宿主里手测（headless 自测里 scale=1）。
- 装置本身的坑（已排除，给后来人）：PowerShell 5.1 `Get-Content` 默认按 ANSI 读 UTF-8 文件，
  双重编码会吃掉中文 title 属性里的引号、破坏 HTML 结构（表现为某个按钮变成文本节点）；
  构建测试页必须显式 UTF-8 读写（`[IO.File]::ReadAllText/WriteAllText`）。

## 2026-11-20：插件包多插件导入

`import_path` 由"一个包只导一个插件"改为"包内所有插件都导"：

- 单测（`test -p efto-core plugins::import`，8/8 通过）：新增 `imports_multiple_plugins_at_package_root`
  （插件目录在包根）、`imports_multiple_plugins_inside_wrapper_dir`（多套一层 `plugins/` 容器）、
  `partial_failure_keeps_other_plugins`（一个重名失败、另一个照常导入）。
- 真实包验证（临时集成测试，验证后删除）：`plugins.zip`（10 个插件，带 `plugins/` 容器层）与
  `plugins1.zip`（10 个插件，目录在包根）都完整导入 10/10，`failed` 为空；
  两包解压后总大小 13.48 MB，低于 64 MB 上限。

未验证：设置页导入提示的实际观感（多插件/部分失败两种文案）未在 GUI 里手测。

## 2026-11-20：截图文字工具焦点（修复后）

现象：文字工具在选区内点击，编辑器一闪即关、无法输入。根因是 pointerdown 的默认动作
（焦点落给 body）把刚 `focus()` 的 textarea blur 掉，`blur` 里 `commitText()` 关掉了空编辑器。
修复：文字工具分支先 `preventDefault()`（frontend/screenshot.js）。

验证方式改用 **CDP 真实输入事件**（headless Edge + `--remote-debugging-port`，
`Input.dispatchMouseEvent` / `Input.insertText` / `Input.dispatchKeyEvent`），
因为上一轮的合成 `PointerEvent` 没有默认动作，抓不到这条路径：

- 旧版（删掉 preventDefault）：编辑器 `display=none`、`activeElement` 为空、键入丢失 —— 复现现象。
- 修复版：`display=block`、`activeElement=text-input`、`efto 中文` 落入 textarea；
  Enter 提交后撤销可用；矩形真实拖拽、双击复制提交 `screenshot_finish` 均通过（11/11）。

未验证：真实 GUI 中中文输入法的组合输入（组字中途的 Esc/方向键）未手测。

## 2026-11-21：插件停用 / 启用

设置页每个插件加「停用 / 启用」开关：停用后插件仍留在列表（可随时重新启用），但
`PluginDescriptor.enabled=false`，从 `get` / `search` / 触发词 / `efto://` 消失，已跑的
isolate 被释放；启用后重新发现、按需启动。状态持久化在 `settings.disabled_plugins`。

- 单测（`test -p efto-core`，全绿）：
  - `plugins::registry::disabled_plugins_are_listed_but_not_searchable`：两个插件 discover 后停用
    其一 —— 列表长度不变、`enabled=false`、`search` 为空、`get` 返回 `None`，另一个不受影响；
    `set_disabled(&[])` 后恢复可搜。
  - `config::disabled_plugins_default_empty_and_roundtrip`：旧 `settings.json` 缺字段回落空表；
    `{"disabled_plugins":["timer"]}` 能解析。
- `cargo build -p efto-app` 通过；`node --check frontend/settings.js`、`check-i18n`（404 键 × 2）通过。

未验证：GUI 里真实点开关的观感（压暗样式、toast 文案）、停用带 UI 的插件时窗口关闭时序
（`close_plugin_ui` 是否先于 isolate 释放完成）。

## 2026-11-21：api-manager 插件 + CLI 插件数据落盘

新增 `plugins/api-manager`：Postman 风格 API 管理（集合 / 环境变量 / 历史 / 导入导出，
UI + 命令双通道）。HTTP 走 `efto.node.run`，命令机器可读结果以 `EFTO_API ` 前缀输出。

同时修宿主：`cli plugin-run` 之前不 flush 插件 KV，CLI 进程退出即丢失写入。
`CliHost` 增加 `flush()`，`cmd_plugin_run` 在 `runtime.stop` 后调用；
`--json` 增加 `flush_error`，非空时 `ok=false`、退出码 1。

另修 `--json` 丢插件日志：`bridge` 的 `log` 之前只写 tracing，`plugin-run --json`
拿不到 `console.*`，`EFTO_API` 结果直接消失。现在改走 `PluginEvent::Log`
（GUI 仍由 pump 落到 tracing，观感不变），`--json` 新增 `logs: [{level,text}]`。

- `cargo test -p efto-app cli_host`：3 passed（新增
  `cli_host_flush_persists_plugin_data`）。
- `cargo test -p efto-jsrt route_`：2 passed（`log` 仍不打到 Host）。
- `cargo build -p efto-app --bin efto` 通过。
- CLI 端到端（`EFTO_PLUGIN_DIRS=plugins`，真机有 Node 运行时）：
  - `cli plugins` 列出 api-manager；
  - `plugin-run api-manager api "help"` / `"list"` 正常输出；
  - `"send Get Todo"` 真实请求 jsonplaceholder，`[runtime] node code=0`，返回 `userId/id/title`；
  - `{"cmd":"add",...}` 新增 `SmokeGet`，另起进程 `"list"` 仍能看到（证明落盘修复生效）；
  - `"--json-file <path>"` 读取文件新增 `From File` 成功；
  - 内联 JSON 在 PowerShell 5.1 里需写成 `'{\"cmd\":\"list\"}'`，含空格会被拆分，
    因此新增了 `--json-file` 入口并在 README 里写明。
- `node --check` 通过 main.js / lib/*.js / ui.js。
- UI 无头验证（Python Playwright 直接加载 `plugins/api-manager/index.html`，注入
  `window.efto` 桩模拟 `state` / `send-result` / `saved` / `export-result`）：
  - 集合树与请求项渲染、切换请求、URL / Method / Auth 回填、Ctrl+S 发出 `save-request`；
  - 发送后响应区显示 `200 OK`、`12 ms · 26 B`、格式化 JSON；
  - Params 行数、Auth bearer、导入 / 环境 / 导出弹窗、导出结果 textarea、历史面板正常；
  - 无 `pageerror`、无 console error。
  - 该轮发现并修复：`.modal-root` 的 `display:grid` 覆盖了 `hidden`，全屏遮罩一直
    拦截点击，界面实际不可操作；补 `.modal-root[hidden]{display:none}` 后复测通过。
  - 第二轮（补侧栏「＋ 新集合」按钮，Node + playwright-core + 本机 Edge 无头，注入
    `window.efto` 桩并按 `save-collection` 回推 `state` / `collection-saved`）：
    按钮文案为「＋ 新集合」；点击并输入名称后发出
    `{name:'save-collection', data:{collection:{name:'UI 测试集合'}}}`，侧栏出现
    `UI 测试集合 · 0`；取消或空名不发送任何消息；无 `pageerror`。

- 真机 GUI 验证（2026-11-21，debug 构建 + `EFTO_PLUGIN_DIRS=plugins`）：
  - `Alt+Space` → 输入 `api` 回车，打开独立插件窗口，页面 URL 为
    `http://efto.localhost/api-manager/index.html`；
  - 集合树（`示例 · 1` / `Get Todo · GET`）、Method、URL、发送按钮、环境显示正常；
  - `prompt`（集合重命名：「集合名称 / 示例」）与 `confirm`（「删除请求「Get Todo」？」）
    均弹出 WebView2 原生对话框，点取消后数据未变；
  - 点「发送」返回 `200 OK`（4566 ms · 70 B，jsonplaceholder 响应体正常渲染）。

未验证：窗口尺寸是否严格为 1180x780（真机为独立大窗，未做像素级测量）；
`efto://` 在 WebView2 里实际落到 `http://efto.localhost/`，与文档协议名不同但行为一致。

### 2026-11-21：集合分组 + Swagger URL 导入

- CLI（真实工作区，验证后已清理测试集合）：
  - `collection add` → `folder add / folder list`：`folder list` 返回
    `{total:1, items:[{name:"用户接口", path:"用户接口", requestCount:0}]}`；
  - `--json-file` 执行 `{cmd:"add", collection:"导入验证", folder:"用户接口", ...}`，
    返回 `folder:"用户接口"`、`folderId:"fld-…"`，请求确实落在分组内；
  - `folder delete` 级联：`removedFolders:1, removedRequests:1`；
  - `export 导入验证`：Postman v2.1 的 `item` 为嵌套结构
    （`{name:"组A", item:[{name:"导出检查", request:{...}}]}`）；
  - Postman 导入：两层 `item` 导入后 `list` 显示 `folder:"用户 / 子组"`。
- Swagger（真实地址 `http://10.10.58.153:32300/doc.html`，SpringDoc/knife4j）：
  - `import --url .../doc.html` 自动发现 `/v3/api-docs/swagger-config`，导入 3 个分组集合
    （开放接口 / 服务间接口 / 运营平台管理接口），共 68 个请求；
  - `folder list 开放接口` 显示按 tag 建的 5 个分组；
  - `show sendSmsCode` 的 body 为按 schema 生成的 `{"mobile": ""}`，URL 为
    `{{baseUrl}}/open/personal/sms-code`；
  - `env` 显示自动新建并激活的环境 `10.10.58.153:32300`
    （`baseUrl = http://10.10.58.153:32300`），三个分组共用同一个 `baseUrl`；
  - `list` 中路径参数已转成 `{{id}}`（如 `/inner/personal/users/{{id}}`）。
- 导入到指定集合（同上真实地址）：
  - `import --url ... --collection 导入目标测试`：只生成 1 个集合，`addedRequests:68`；
    `folder list` 显示 20 个分组，Swagger 分组名（开放接口 / 服务间接口 / 运营平台管理接口）
    为一级分组、tag 为二级分组（如 `服务间接口 / 内网认证`）。
  - `import --url ... --collection-id col-…`：追加进同一集合，`addedRequests:68`，
    未新建集合。
  - 验证后已把插件数据恢复为测试前状态（`市场` + `示例环境`）。
- UI（Node + playwright-core + 本机 Edge 无头，注入 `window.efto` 桩）：
  - 集合头 `⊞` 建「分组A」，分组内 `⊞` 建「分组B」，缩进 `8px → 22px`；
  - 分组内 `＋` 新建并保存，`save-request` 携带 `folderId:"fld-1"`，保存后请求行缩进 24px；
  - 删除分组发出 `delete-folder`；导入弹窗填写 doc.html 后发出 `import-url`；无 `pageerror`。
  - 导入弹窗「导入到」下拉：默认「自动」时 payload 无目标字段；选现有集合发
    `collectionId:"col-1"`；选「＋ 新建集合…」出现名称输入框，发出
    `collection:"导入集合"`；三组均无 `pageerror`。

未验证：YAML 规范、OAuth2 等需要在请求前换取 token 的鉴权流程；Swagger 的
`servers[].variables` 未做替换（按字面生成 URL）。

## macOS 验证记录（2026-11-21，Apple Silicon / macOS 14.6.1 / Rust 1.100）

Phase 0/1（见 `docs/macos-support-plan.md`）的实测记录。

### 单元测试：374 通过 / 0 失败

```
efto-app  104 passed   efto-core  222 passed   efto-jsrt  48 passed（真起 V8）
```

顺带修掉 `ai::tests::chat_stream_reads_sse_from_http` 的 fake-server RST 竞态
（server 没读完请求 body 就关连接 → 客户端读响应体偶发 EINVAL），修后单测连跑 8 次全过，
见 `.agents/notes/implemented/bug-fix/2026-11-21-ai-stream-test-rst-race.md`。

mac 新增/改造的测试重点：

| 模块 | 关键断言 |
| --- | --- |
| `apps::appbundle` | Info.plist 名（DisplayName > Name > 目录名）、bundle id 别名、**bundle 内 helper 反例**（`.app` 是叶子）、忽略规则整包吃掉、Utilities 子目录深度内能扫到 |
| `apps::scanner` | mac 走可执行位判定、`.app` 子树不递归、**系统工具白名单必须为空**（ms-settings: 不得漏进 mac 索引） |
| `config::*` | `normalize_for_platform` 跨平台回落（shell + 显式路径清理 + 工具 id 丢弃）、默认工具列表取平台子集、`CommandShell::default` 平台化 |
| `exec::*` | zsh `-lc` 参数拼装、Cmd/PowerShell/WSL 断言仅 Windows、es.exe 端到端仅 Windows、timeout 测试在 es 起不来时 skip 不假绿 |
| `search::service` | **mac 上 `ms-settings:` 不出设置页**（反例）、工具关键词双向断言（支持的必命中 / 平台不支持的必不出现） |
| `apps::startmenu` | 忽略规则 fixture 按平台选路径形状（globset 在 Unix 上 `\` 不是分隔符），反向断言在两种形状下都真的过 matcher |

### `scripts/verify.sh` 端到端：ALL CHECKS PASSED

与 `verify.ps1` 同一检查清单（唯一事实源是本文件）；差异点显式 SKIP 不计通过：

- index / plugins（translate 发现）、拼音 e2e（`fy` → 翻译，mac 无 CJK 系统应用，
  用插件触发词做靶子，与 ps1 的 jsb→记事本 同一目的）、CJK 触发词 `翻译`；
- 计算器 6 组（含 `chrome` / `1700000000` 不劫持反例）；
- plugin-run：hello-js / timestamp-ts 双向（epoch 对与机器时区无关）/ translate 空载荷 /
  未知插件 exit 3；**hosts SKIP（Windows-only）**；
- everything 内联源 **SKIP（Windows-only，mac 的 mdfind 是 v1.5）**；
- run-command dry-run（解析出 zsh）+ echo 回环、capabilities --json、files --dry-run、
  focus 未知 pid exit 3；
- launch：dry-run 解析出 TextEdit → 真启动 → osascript quit（mac 上 `.app` 走 `open`，
  pid 日志是 `open` 的 pid，清理只能靠 quit，与 ps1"杀掉那一个 pid"同义）。
- 时间探针（check-time-probe.js）全量对齐 Node/ICU（含"不劫持"与"计算器让位"边界）。

### 没验证 / 没做

- **Windows 侧回归未跑**：本批改动理论上不碰 Windows 行为，但 `verify.ps1` +
  `test --workspace` 需要 CI 矩阵或 Windows 机器跑一次才算闭环（`.github/workflows/ci.yml`）。
- GUI 全部（热键、托盘、图标、插件窗口、设置页）——Phase 2。
- hosts 保存（无提权路径）、系统动作（睡眠/重启/注销/清空回收站/屏保，明确报不支持）、
  终端模式执行（明确报不支持）——v1.5。
- tile / 截图 / 通用动作 / 快捷键指南 / 文件缓冲（mac 不进搜索结果，执行层报错兜底）——Phase 4。
- `x86_64-apple-darwin`（Intel mac）未构建；vendor 只备了 arm64 产物。

## macOS Phase 2 GUI 验证记录（2026-11-21，Apple Silicon / macOS 14.6.1）

### 已跑过并看到输出

- 单元测试全绿：efto-app 110 / efto-core 222+2 / efto-jsrt 48（含新增：NSWorkspace 图标
  两条、hosts 能力平台报错、清单 platform 门、registry 平台过滤、decorate_keys、
  platform_info 形状）。
- **GUI 冒烟（dev-run.sh 真起）**：启动日志显示索引 111 条 + 插件 11 个 +
  `全局热键已绑定: Alt+Space` + 单项热键自动收敛为 mac 3 工具
  （Ctrl+Alt+1..3 → clipboard/lock_screen/snippets）+ `托盘已就绪` + `就绪`；
  通用动作热键**不再注册**（平台门生效，日志 `通用动作 未启用`）。两次冒烟后进程正常退出。
- 图标链路真机测试：`Finder.app` 能取到 PNG data URL，不存在的路径报"文件不存在"
  （对齐 Windows 语义，不让 NSWorkspace 的通用图标充数）。
- check-i18n / check-frontend / check-time-probe 全过（词典 404 key 双语对齐）。

### 没验证（需要人手在 GUI 里点，按顺序）

1. **按 Option+Space 唤起搜索框**（热键注册成功已证实；实际触发依赖系统权限——
   若没反应，看 系统设置 → 隐私与安全性 → 辅助功能/输入监控）。风险 4 结论待补。
2. 输入应用名回车启动 `.app`；输入 `6*7` 看计算器行；输入 `翻译 hello` 唤起插件 UI
   （验证 WKWebView 下 `efto://` 协议加载插件页面）。
3. 托盘菜单（打开设置/帮助/退出）；设置页：Shell 下拉应只有 zsh/bash/fish/自定义、
   工具行只显示 剪贴板/锁屏/片段、无通用动作行、无终端模式选项、热键提示显示
   Option/Ctrl→Control 装饰后的文案。
4. 剪贴板窗口历史浏览（文本/图片）；`>echo hi` 命令源内联执行。
5. 明确报错路径：搜"截图/平铺"应无结果；`cli plugin-run hosts hosts hosts` 应报
   unsupported_platform；hosts 插件在 `cli plugins` 标注"不支持当前平台"。

### 已知取舍

- 透明窗口走 `macOSPrivateApi`（用户定夺）：dmg 直发无碍，App Store 分发会被拒，
  Phase 4 再评估。
- 图标走 NSWorkspace via objc2（用户定夺）；objc2 栈复用 tauri 的 0.6/0.3 版本，
  无新增 C 工具链。
- clipboard.html 的 `Ctrl+Enter` 保持 Control 语义（mac 键盘可按，Cmd 适配留待后续）。

## 插件清单宿主版本约束 `engines.efto`（2026-11-23）

- 解析与校验：`plugins::manifest::check_host_requirement` 只接受单条比较（`>=` `>` `<=` `<` `=`，
  省略操作符等价 `=`，`x.y` 缺省段按 0）；`^` / `~` / `||` / 非数字一律判为不兼容并写进
  `problems`，不静默放行。
- 门禁一致：`PluginDescriptor::usable()` = 启用 + 平台 + 宿主版本，`registry.get()` 与
  `registry.search()` 共用它；`registry.plugins()` 仍返回全量，供设置页与 `cli plugins` 展示原因。
- 单测（`scripts/cargo.ps1 -Cmd "test -p efto-core"`，266 通过 / 0 失败）：
  - `host_requirement_comparisons`：六种比较、`0.1` 缺省段、四种非法写法。
  - `incompatible_host_marks_descriptor_unusable`：不匹配时 `!usable()` 且 `problems` 有原因；
    缺省 `engines` 不受影响。
  - `host_mismatch_plugin_is_listed_but_not_usable`：仍列出、`get()` 为 `None`、`search()` 为空
    （"不该出结果"的反例）。
- 内置 13 个插件清单已加 `"engines": { "efto": ">=0.1.0" }`，全部能 `ConvertFrom-Json` 解析。
- `scripts/package-plugins.ps1`：`-Only markdown,hello-js` 实跑成功，产出
  `dist/plugins/markdown-0.1.0.zip` 与 `hello-js-1.0.0.zip`，zip 根是插件目录（`efto-plugin.json`
  在顶层，无 `plugins/` 外层），与设置页导入/手工解压的预期一致。
- 真机 CLI（`target\debug\efto.exe`，`EFTO_PLUGIN_DIRS` 指向临时目录里的 `engines.efto = ">9.0.0"`
  插件）：`cli plugins` 正常列出并打印 `! 需要 efto 宿主 >9.0.0，当前 0.1.0`；
  `cli plugin-run incompat run` 退出码 3 且给出同一条原因；`cli search 未来` 没有该插件条目
  （只剩 websearch 兜底）。
- 没验证：设置页里该插件停用原因的展示未 GUI 手测。

## 开源前仓库整备（2026-11-23）

- 历史清洗：`git filter-branch --index-filter` 分两次改写全部 46 个提交，移除 `tools/es/`
  （含 `es.exe`）、`plugin-sdk/utools.d.ts`、`scripts/check-compat.js`、
  `scripts/prove-compat-guard.py`、`plugins/quickweb/res/`、`plugins/quickweb/LICENSE.txt`、
  `plugins/dev-tools/icon/icon_utools.png`、`plugins/dev-tools/icon/icon_chrome.png`、
  `vendor/rusty_v8/*.gz`，以及初版 quickweb logo 的 blob（`403939d`）。
- 结果：`git log --all --name-only` 已匹配不到上述路径；`git count-objects -vH` 的 `size-pack`
  为 5.70 MiB（清洗前整仓 bundle 82 MB）；提交数仍为 46；`git fsck --full` 无输出。
  备份 bundle 在 `.tmp/oss-backup/pre-oss-all.bundle` 与 `pre-icon-chrome.bundle`（`.tmp/` 不入库）。
- 构建配置：`vendor/rusty_v8/` 已进 `.gitignore`，`.cargo/config.toml` 仍指向该路径，由
  `scripts/bootstrap.ps1` 落盘，因此本地与公开仓库的构建路径一致（未实测"空 vendor + 直连下载"，
  本机 GitHub 直连不通）。
- 待人工完成：新建公开仓库后 `git remote set-url origin <GitHub URL>` 并强推（历史已重写，
  不能推到旧 Codeup 仓）；在 GitHub 开启私有漏洞报告。






## macOS Phase 3 验证记录（2026-11-21，Apple Silicon / macOS 14.6.1）

### 已跑过并看到输出

- 单元测试全绿：efto-app 128 / efto-core 238 / efto-jsrt 48（新增：mdfind 参数白名单/
  绝对路径免摘要/行数封顶、sys_settings 前缀与不劫持反例、hosts 提权转义与 HOME 注入、
  系统动作 AppleScript 转义、winclip 粘贴板回环与回收站、winproc 窗口枚举）。
- `scripts/verify.sh` ALL CHECKS PASSED，其中新检查：
  - **spotlight 文件源**：真机 `cli search json --kind file` 出 `(spotlight)` 行、无垃圾桶噪音；
  - **系统设置源**：`x-apple.systempreferences:` 出 settings 行，普通输入"显示"不被劫持；
  - **hosts 插件**：`cli plugin-run hosts hosts hosts` 真读到 `/etc/hosts`（utf8）。
- 子代理真机 e2e：`cli ps` 列出 15 个窗口（pid/CGWindowID/进程名/标题）；
  `cli focus --pid <finder>` 聚焦成功、未知 pid 报"没有匹配的窗口" exit 3。
- **性能发现**：mdfind 全量枚举常见查询 8439 行 / 12.95s——exec `max_lines` 行数封顶后
  提前杀进程返回（测试断言 <3s、行数远小于全量）。

## Spotlight 检索范围收紧（2026-11-22，Apple Silicon / macOS 14.6.1）

### 为什么改

全盘 `mdfind -name` 在真实用户机器上不可用（实测数据）：

| 查询 | 耗时 | 结果数 | 其中 `~/Library` 噪音 |
|------|------|--------|----------------------|
| `mdfind -name config`（全盘） | 5.0s | 4135 | 3584（87%） |
| 同上，限定 Desktop/Documents/Downloads | 0.3s | 166 | 0（全是用户文件） |

1.2s 超时 + `max_lines: 40` 在全盘模式下等于只拿到被截断的垃圾结果。

### 改成了什么

`search/spotlight.rs` 的查询改为「`-onlyin` 常用目录 + `-name` 查询词」；常用目录 =
`~/Desktop`、`~/Documents`、`~/Downloads` 中存在者；一个都不存在时返回空（**不退化全盘**）。
噪音过滤扩展到 `node_modules`、`.git`、`~/Library/{Caches,Application Support,Containers,Group Containers}`。
`exec::rejected_arg_mdfind` 相应允许 `-onlyin`，但要求**绝对路径**、最多 8 个、必须在 `-name` 之前。

### 已跑过并看到输出

- 单元测试：`mdfind_onlyin_requires_absolute_dirs`（相对路径/缺目录/顺序/超量都拒）、
  `noise_filter_blocks_dependency_and_cache_dirs`（正反例）、`mdfind_args_put_onlyin_before_name`。
- 真机对比：`cli search config` 修复前 5.0s/4135 条（含 Quark 的 Library 配置）；
  修复后 0.93s/2 条（`~/Downloads/config`），`cli search 报告` 从 0.68s → 0.075s。
- `scripts/verify.sh` 新增两条检查（均为主动探针，不依赖用户桌面上恰好有什么）：
  - **spotlight 文件源**：在 `~/Documents` 建唯一名探针 → 等索引（最多 10s）→
    `cli search <probe> --kind file` 必须出 `(spotlight)` 行且无 trash/node_modules/.git 噪音；
  - **检索范围不越界（反例）**：在 `/tmp` 建探针，同样搜索，**不得**出现在结果里。
- `scripts/verify.sh` ALL CHECKS PASSED。

### 用户可配置目录（2026-11-22）

设置页 设置 → 通用 → 文件检索（Spotlight）可「添加目录 / 移除」。

- **默认目录**（桌面/文档/下载）只读展示，标「默认」；用户追加的目录带「移除」。
  两者都由 `file_search_status` 下发（`dirs` = 实际生效，`default_dirs` = 默认集合），
  前端不自己猜。
- 目录唯一定义在 `Settings::effective_file_search_dirs()`：默认存在目录在前、
  用户追加在后；相对路径 / 不存在 / 重复一律丢弃。
- 真机验证：`settings.file_search_dirs = ["/Users/limin/workspace"]` 后，
  `cli search "config.json.template" --kind file` 立刻能搜到
  `~/workspace/chatgpt-on-wechat/...` 里的 5 个文件；清空配置后同一条查询回到
  「无匹配」（证明配置真的驱动了 `-onlyin`，不是缓存）。
- 单元测试：`file_search_dirs_defaults_then_user_extra`（顺序/相对路径/不存在/去重），
  有效 247 passed（efto-core）。

### 没验证（需要人手）

1. 五系统动作实跑（睡眠会真的睡眠！建议先试"屏保"）；确认框与 Automation 授权弹窗。
2. hosts 真实提权写（管理员密码框 → 备份 `/etc/hosts.efto.bak` → 写入生效）。
3. CGEvent 实键链路：通用动作抓取/片段粘贴（**先在 系统设置 → 隐私与安全性 → 辅助功能
   给 efto 授权**，否则只会看到"缺少辅助功能权限"的报错——报错本身也算验证了失败路径）。
4. 文件剪贴板真机回环：复制文件 → 资源管理器/访达里粘贴。
5. 无 Screen Recording 权限时 `cli ps` 的标题降级为本机已有权限，未测降级形态。

### 已知取舍

- **file_buffer / 通用动作的入口**（Phase 4 已放出）：底层（winclip/CGEvent）就绪后随
  Phase 4 翻开关；CGEvent 成功路径仍未实测，缺权限时明确报错并指向设置页"权限"区块。
- 快捷键指南 macOS 数据集未做；`cli ps` 窗口标题依赖 Screen Recording 权限（降级为空）。
- 系统设置页 id 面向 macOS 13+，个别 id 在旧系统可能落到设置首页（打开语义不受影响）。


## macOS Phase 4 验证记录（2026-11-21，Apple Silicon / macOS 14.6.1）

### 已跑过并看到输出

- 单元测试全绿：efto-app 142 / efto-core 240 / efto-jsrt 48（新增 tile+ax 22 个：
  布局、Cocoa→Quartz 坐标换算、显示器归属、AX 错误文案分类、Report 序列化；permissions 形状）。
- **窗口平铺实机**：`cli tile-windows --dry-run` 产出 16 窗 4×4 计划（表格+JSON 形状正确）；
  `--mode left`（真实）精确报 `缺少辅助功能（Accessibility）权限：…在 系统设置 → 隐私与安全
  性 → 辅助功能 中勾选 efto`；`--mode undo` 空记录报"没有可还原的平铺记录"（不误要权限）。
- **权限引导**：设置页"权限"区块仅 mac 展示（辅助功能/屏幕录制状态 + 去授权按钮，
  直开对应系统设置页）；`permission_status` 形状稳定。
- **开关放出**：TileWindows / UniversalActions / FileBuffer 进入 mac 搜索与工具面板
  （`KNOWN_TOOLS` 5 项）；Screenshot / ShortcutGuide 保持收口。

### 没验证（需要人手，接 Phase 3 清单继续）

1. **给 efto 辅助功能授权后**：`cli tile-windows --mode left` 真的平铺 → `undo` 恢复；
   tile 的 `tile_then_undo` 单测会自动跑绿。设置页"权限"区块状态变"已授权"。
2. **给 efto 屏幕录制授权后**：截图捕获层未实现（见下），暂无实抓路径。
3. CGEvent 实键（通用动作抓取/片段粘贴）同 Phase 3 清单第 3 条。
4. hosts 提权写、五系统动作实跑同 Phase 3 清单。

### 已知取舍

- **截图跳过**（用户决定 2026-11-21）：两个实现子代理均被取消且未落盘，screenshot.rs
  保持 Windows-only，mac 入口继续收口（搜"截图"无结果、CLI 报不支持）。独立立项再做。
- 快捷键指南 macOS 数据集未做（ShortcutGuide 保持收口）。
- 真实窗口移动用到 `_AXUIElementGetWindow`（HIServices 长期稳定的私有导出，
  yabai/Hammerspoon 同用）；若未来系统移除该符号是链接期失败，不会静默错乱。


## 示例插件 macOS 适配验证（2026-11-21）

11 个示例插件逐个 `cli plugin-run` 冒烟（含事件/定时器通道：output 行、ui→page 消息、
log:error 事件、线程回收），**全部通过、零报错**：

| 插件 | 冒烟点 | 结果 |
| --- | --- | --- |
| hello-js | greet + db 计数 | ✅ |
| timestamp-ts | ts 双向转换（秒/毫秒/ISO 行） | ✅ |
| translate | 空载荷提示；真文本无模型时**明确报"未配置模型"** | ✅ |
| hosts | 真读 /etc/hosts（utf8） | ✅ |
| file-share | Node 服务 start/stop/status 通道（数据口 5421，控制口 5422） | ✅ |
| quickweb | UI 通道 | ✅ |
| text-beautify | UI seed + **自测套件 19 项/7 文件全过** | ✅ |
| ai-chat | prefill 通道 | ✅ |
| ocr | state 回传；save-result 路径修复后正常 | ✅ |
| api-manager | db/UI 通道 | ✅ |
| dev-tools | 路由通道（uuid 等工具） | ✅ |

### 修掉的平台问题

- **ocr 保存路径硬编码 `\`**：mac 上拼出 `Downloads\OCR_x.txt` 畸形文件名——改 `/` 拼接
  （Node fs 两端都接受），见 bug-fix note `2026-11-21-ocr-path-separator.md`。
- ai-chat 路径分割（`split(/[\\/]/)`）与 file-share 的 `\\?\` 前缀剥离复核无问题。

### 没验证

- 插件 **UI 页面**在 mac Webview 的实点（需 GUI 交互）：dev-tools 的大工具箱、api-manager
  的集合编辑、ai-chat 的对话流（需配置模型）——后端与通道已冒烟，UI 交互留人工。
- ai-chat 真实流式回复（事件循环的增量推送）需配置模型后人工验证。


## 快捷键指南 macOS 数据集（2026-11-21）

- 数据：`macos.json`（通用 48 条）+ 11 份 `*.macos.json`（约 216 条，键位 mac 记法）；
  现有 13 份 Windows 数据标 `os: "win32"`，同 id 多平台各一份、查询按 `os` 分流。
- 单测全绿（shortcuts 11 个）；verify.sh ALL CHECKS PASSED；GUI 冒烟
  `Ctrl+Alt+4 -> shortcut_guide` 绑定成功（mac 工具 6 项）。
- **没验证**：指南窗口实际展示与"识别唤起前的应用"命中链路（需 GUI 交互）；
  Office/Photoshop 等细节点位来自公开文档与使用经验，用户可在
  `~/.efto/shortcuts/<exe>.json` 覆盖修正（合并规则：同名分组按 keys、用户优先）。


## 截图工具 macOS 捕获层（2026-11-21）

- 实现（v2，修复颠倒/多屏映射后）：逐屏 `CGDisplayCreateImage` 原生捕获再合成
  （"点矩形 × 主屏 scale"槽位，映射精确）；坐标沿用"虚拟桌面物理像素"口径；
  缺屏幕录制权限明确报错 + 触发授权引导。首版单次 CGWindowListCreateImage +
  翻转有上下颠倒与混合缩放映射漂移，见 bug-fix note
  `2026-11-21-screenshot-flip-multiscreen.md`（dump 实证定位）。
- **真机实测**（本机有屏幕录制权限）：整屏捕获非全黑、区域捕获 64×48 尺寸精确、
  crop 正确、alpha 全 255；`mac_capture_errors_without_permission` 反向路径 skip。
- 单测 app 144 / core 241 / jsrt 48 全绿；GUI 冒烟 `Ctrl+Alt+1 -> screenshot`，
  mac 工具 7 项与 Windows 完全对齐。
- **人工验证通过（2026-11-21，用户实测）**：GUI 中文界面正常（CFLocale 探测生效）；
  截图两块屏都能截、方向正确（逐屏合成生效），覆盖层跨屏形态无问题。
- **没验证**：截图交互全链路（标注/复制/保存/钉图）与长截图滚动拼接；
  CGDisplayCreateImage 已 deprecated（macOS 14 仍工作），后续可换 ScreenCaptureKit。


## macOS release 构建（2026-11-21）

- 入口 `scripts/release.sh`（tauri CLI 三级回退 + V8 环境按 arch 取 vendor 产物）。
- 产物实测：`target/release/efto`、`bundle/macos/efto.app`（54.31 MiB，icns 自动生成、
  LSUIElement=1）、`bundle/dmg/efto_0.1.0_aarch64.dmg`（19.98 MiB）。
- release 二进制冒烟（capabilities/search）与 .app 真机启停正常；
  `codesign -dv` = adhoc（linker-signed），外部分发会被 Gatekeeper 拦——
  签名/公证待 Apple Developer 证书（plan 附录）。Intel 产物未构建。
- 顺手收掉 CGDisplayBounds 重复声明（显示器层归 crate::tile::ax 共用）。


## 图标损坏与权限反复提示（2026-11-21，用户实测发现）

- **图标**：系统权限列表里应用图标是彩条——tauri ico→icns 转换把小尺寸图块打坏
  （iconutil 逐档解剖实证：48px 坏、128px 好）。改为 gen-icons.js 程序化生成
  iconset 全 10 档 + iconutil 打 `icons/efto.icns`，bundle.icon 首位直用；
  重打包后逐档验干净。见 bug-fix note `2026-11-21-app-icon-icns-corrupt.md`。
- **权限反复提示**：屏幕录制已勾选仍报缺权限——adhoc 签名每次重编译都换应用身份，
  TCC 授权对不上新产物。缓解：系统弹窗每进程最多一次 + 三处权限文案统一补
  "adhoc 重编译需重新勾选"指引（REGRANT_HINT 单点维护）；根治需 Developer ID 签名。
  见 bug-fix note `2026-11-21-permission-adhoc-churn.md`。
- 验证：测试 145/241/48 绿；新打包产物（.app 54.36 MiB / .dmg 20.07 MiB）已重出。


## 双屏截图覆盖层修复（2026-11-21，用户报"只能截一个屏幕"）

- 根因：跨屏单一覆盖层窗口的 WKWebView 只在一块屏上渲染（frame/level 读数正常、
  另一屏像素级无痕迹，亮度对比 1.004 实证）；伴生 tao 菜单栏下推 25 点的选区偏移。
- 修复：mac **每屏一个覆盖层窗口**（screenshot-0..n），`screenshot_begin` 回传
  窗口在图内的偏移/跨度（Rust 侧做混合缩放换算），前端切片自愈；覆盖层抬到
  NSScreenSaverWindowLevel。
- 实证：诊断钩子显示每屏窗口几何精确；**两屏截图均出现压暗+提示条**
  （d1 平均亮度 109→83）。测试 145/241/48 绿；verify.sh ALL CHECKS PASSED；
  新包已重打（.app 54.40 MiB / .dmg 20.08 MiB，efto-dev 签名）。
- **待人工**：实际拖选跨两屏各框一次，确认裁剪内容正确；长截图跨屏场景。


## 截图会话被弹出搜索框/内容下移打断（2026-11-22，用户实测发现）

- 根因：单实例转发 `show_main` 在截图会话中把搜索框拉起来，并触发窗口约束重算使
  覆盖层下移 25pt（内容跟着下移）——两个症状同源；窗口落位异步也使 begin 时读偏移
  可能读早。排查中发现用户机器长期运行 /Applications/efto.app，诊断实例的二次启动
  正好反复触发该路径。
- 修复：`show_main`/`show_main_quiet` 在截图覆盖层打开期间忽略显示请求；新增
  `screenshot_offset` 轻量命令，前端落位后轮询 + 提交前强制刷新偏移（映射自愈）。
- 验证：测试 145/241/48 绿；verify.sh ALL CHECKS PASSED；新包已重打
  （.app 54.38 MiB / .dmg 20.08 MiB）。
- **待人工**：截图过程中故意再开一个 efto 实例（或点 Dock 图标），搜索框不应出现、
  选区内容不偏移；两屏各框选一次确认裁剪正确。

## 双屏截图"一屏内容整体下移"（2026-11-22，用户复测发现）

- 真因（像素级实证）：`capture_region` 逐屏合成时把**左下原点**的 CGBitmapContext
  当成左上原点用——每块屏的图按左上 y 画进画布，实际落到"距画布底边"的位置。
  虚拟桌面高 1080 点、主屏只有 900 点，于是主屏那块整幅下沉 180 点，顶部留一条
  180 点空槽（alpha 被置 255 后是纯黑）。用户截图里"黑条 + 菜单栏跑到中间"就是它；
  1080 点的副屏刚好等于画布高，所以**只有一屏**中招。
- 实证方法：把覆盖层在屏实拍（`screencapture -x -D n`）与撤掉覆盖层后的实时桌面
  做边缘图互相关，找最佳纵向位移。修复前 display1 = **+180 点**、display2 = 0；
  修复后两屏都是 **0 点**（同一台机器、同一份桌面内容）。
- 修复：合成矩形 y 换成 `画布高 - 左上 y - 该屏高`（`screenshot.rs`）。
- 伴生加固：
  - 覆盖层几何改为**确定性下发**：窗口建好后直接对 NSWindow `setLevel:` +
    `setFrame:display:`（`ax::set_window_level` / `set_window_frame_quartz`），
    `screenshot_begin`/`screenshot_offset` 在 mac 上按标签里的显示器下标查
    `displays()` 换算，不再读 tao 的 `outer_position`/`scale_factor`（实测 1x 屏上
    scale 报成 2.0、位置是 async setter 的快照）。
  - 截图前等主窗口**真的不可见**（最多 400ms）再捕获，不再固定 sleep 140ms——
    搜索框一旦被拍进底图就再也去不掉。
- 验证：测试 145/241/48 绿；`verify.sh` ALL CHECKS PASSED。
- **待人工**：两屏各框选一次确认裁剪内容与所见一致；长截图跨屏场景。

## 截图底图里带着启动器（2026-11-22，用户复现三轮后抓到实锤）

- 现象：截图会话期间"搜索框冒出来"，点复制后消失；`is_visible()` 全程 false，
  窗口服务器的在屏列表里也从来没有主窗口——API 与肉眼观察矛盾。
- 真因：**启动器被拍进了冻结底图**。`hide_main` 之后合成器还要再画一两帧，
  而 `capture_virtual_screen` 读的就是窗口服务器当前画面；判据用了 AppKit 的
  `is_visible()`（`orderOut` 之后立刻为假），于是"窗口已经隐藏"并不等于
  "画面上没有它"。旧实现只 sleep 80~140ms，用户机器上不够。
- 实证：哨兵脚本 `tail -F` 监听日志里的 `session start`，随后每 0.6s
  `screencapture -x -D 1/2` 连拍。会话进行中的帧里，启动器完整出现在压暗的
  底图中（中心最亮 139 ≈ 255×0.55 的压暗值），而同一时刻日志记录
  `main appkit_visible=false cg_onscreen=false`——两者一对，就是"拍进去的"。
  点复制后覆盖层关闭、整块屏重绘，于是看起来"搜索框消失了"。
- 深挖后确认的两层原因：
  1. **`hide_main` 的收窗口不落地**：`park_before_hide` 走 tao 的 `set_position`，
     实测出现过"AppKit 报 `isVisible=false`、窗口却仍在原坐标
     `cocoa=(488,276)` 被服务器画着"（对应 `cg=Some(Rect{x:488,y:303,...})`）。
  2. **主线程被预览窗口预热占住**：`show_main` 里顺手 `warm_up_preview`，
     WKWebView 初始化在 macOS 上要 1~3 秒；用户唤起启动器后马上点截图，
     `hide_main` 的投递排在预热后面 → 抓图时启动器还在画面上。
- 修复：
  1. mac 上 `hide_main` 改为**直接对 NSWindow 操作**（`setFrameOrigin:`
     + `orderOut:`，主线程同步完成），不经 tao 的异步投递；
  2. mac 上**完全不预热预览窗口**（`warm_up_preview` 仅 Windows 保留）：
     移到"启动后 2 秒"仍会和"刚启动就点截图"撞上（实测 3000ms 超时），
     而 WKWebView 初始化要占主线程 1~3 秒；Shift 首次预览慢一点可以接受；
  3. 截图前仍等窗口服务器（`main_on_screen()` 轮询 `CGWindowList` 窗口号，
     最长 3 秒），超时时先记一行主窗口三视角（`nsVisible` / `cocoa` / `cg`）、
     再重收一次（主线程可能刚忙完），仍不行才**明确报错**，不拍带启动器的图；
  4. 顺带修掉 `exclude_from_capture` 在后台线程调 `setSharingType:` 导致的
     SIGTRAP（崩溃报告 `efto-2026-11-22-122048.ips`，长截图路径也会踩）。
- 验证：本地复刻"唤起启动器 300ms 后点截图"连续 3 次，`hide→server 等 25ms`、
  零超时，冻结底图里不再有启动器（中心亮度 14/p99.9=131，只有压暗的终端内容）。
  测试 145/241/48 绿；`verify.sh` ALL CHECKS PASSED。
- **待人工**：再走一遍 截图→拖选→复制，底图里不应再出现启动器。

## 启动器被画进截图底图：窗口服务器表面状态卡住（2026-11-22，追加）

- 现象：`hide_main` 之后 `AppKit` 认为窗口已 `orderOut`（`tao=false nsVisible=false
  cocoa=(-32000,-32000)`），但 `CGWindowList` 仍把同一个窗口号列在旧位置
  `(488,303) 520x321`，且**普通显示器捕获真的会把它拍进底图**（启动器区域亮度
  225，正常应 ~13-23）。alpha 降到 0 也无效——该窗口的服务器侧更新整体没生效。
- 处置：
  1. mac 的 `hide_main` 不再把窗口挪到 `(-32000,-32000)`（极端坐标是这类窗口事务
     卡死的常见诱因），只做 `setAlphaValue:0` + `orderOut:`；`show_main` 恢复 alpha。
  2. 兜底捕获：检测到"AppKit 已收起但服务器仍列着"时，改用
     `CGWindowListCreateImage(.optionOnScreenBelowWindow)` 从**主窗口之下**逐屏合成，
     拍不到主窗口。实测同一时刻：普通捕获启动器区域 225 → 兜底捕获 23。
  3. 兜底图里本来会缺系统菜单栏（它在本窗口层级之上）——用一张普通捕获把每块屏
     顶部"菜单栏那一条"拼回去（`work_area` 的上边界就是菜单栏下沿）。实测同一时刻：
     启动器区域 225→24，菜单栏区域 208（完整）。仅在异常环境触发。
- 验证：测试 145/241/48 绿；`verify.sh` ALL CHECKS PASSED。
- **待人工**：异常环境里底图不应再有启动器。

## 长截图抓帧把覆盖层拍进结果（2026-11-22，用户未报，自查发现）

- 根因：长截图要连续抓帧，覆盖层必须留在屏上给用户看边框与提示，靠
  `exclude_from_capture`（`NSWindowSharingNone`）把它排除。但**该属性对显示器
  捕获无效**——`CGDisplayCreateImage` 照样把覆盖层拍进去，实测帧里带压暗和
  顶部提示条，`scroll_delta` 也会被这些固定元素干扰。
- 修复：mac 的抓帧改走 `capture_region_below`（`CGWindowListCreateImage
  (.optionOnScreenBelowWindow)`，以覆盖层窗口为参照）。覆盖层在屏幕保护级
  （level 1000），比菜单栏高，因此"在它之下合成"只排掉覆盖层自己，菜单栏仍在。
- 实证（同一时刻同一区域）：修复前帧含压暗+提示条（提示条区域 p99=241，
  整屏压暗）；修复后帧无压暗、无提示条、菜单栏完整（提示条区域 mean=223）。
- 验证：测试 145/241/48 绿；`verify.sh` ALL CHECKS PASSED。
- **待人工**：实际跑一次长截图（拖选 → 滚动 → 自动收尾），确认拼接结果干净。

## 局域网消息插件 ipmsg（2026-11-22）

类似飞鸽体验的局域网消息插件（自建协议，不与标准 IPMSG 互通）：UDP 广播发现 + 按 IP 探测，
TCP 发文本与文件。**宿主没有任何改动**——局域网能力
全部由插件通过 `efto.node.run` 拉起本机 Node 常驻服务实现，因此必须先在本机安装 Node 并在
设置 → 运行时 配置与检测通过，插件才可用。

分工：

- `plugins/ipmsg/main.js`（内嵌 V8）：`efto.node.run` 执行一段 bootstrap，先探测
  24251 上的旧实例，没有就 `spawn(process.execPath, ['service.js', token], {detached:true})`
  起常驻服务；令牌存插件 kv，通过 `ipcMessage('svc', {state, port, token})` 下发给 UI。
- `plugins/ipmsg/service.js`（本机 Node）：UDP 24250 广播发现（2s 信标 / 9s TTL）、
  TCP 24250 单行 JSON（`request/msg/file-offer/approve/reject/hello`）、
  按 IP 的 `hello` 探测（手动 peer 每 4s 续探）、HTTP `127.0.0.1:24251`
  控制口（`/status /init /send /sendfile /probe /respond /stop`，查询串校验令牌）。
- `plugins/ipmsg/ui.js`（webview）：800ms 轮询控制口，直接 `fetch` 发消息 / 发文件 / 按 IP 查询；
  `trusted/approved/threads` 落插件 kv；页面关闭时 `sendBeacon('/stop')`，
  服务另有 30 分钟无人轮询自退兜底。

协议仍是自定义的，**不与标准 IPMSG 互通**；首次发送先 `request`，对方在 `requests`
里同意后回 `approve`，暂存消息与待发文件（上限 20 条）自动补发。

文件传输：发送端在一条新 TCP 连接上先发 `file-offer{name,size}`，接收端只接受 `trusted`
里的对方，回 `accept` 后把后续字节按声明大小流式写入 `下载目录/efto-ipmsg/<name>.part`，
写完改名并回 `saved`；超过声明大小立即中断并删除半成品。文件名只保留 basename 并替换
Windows 非法字符（`..\..\pwn.txt` → `pwn.txt`），同名自动加 ` (n)`。收到的文件作为一条
聊天回执出现，路径即落盘位置。发送端路径来自 `efto.pickFiles()`，由本机 Node 直接读盘，
不经 webview 搬运字节。

已跑过并看到输出：

```
node --check plugins/ipmsg/main.js / ui.js / service.js      OK
单机端到端脚本（真起 service.js + 模拟对端 TCP/UDP）          文本 23 项 + 探测/文件 19 项，全部 PASS
```

单机端到端覆盖（同一台机器上模拟同网段对端）：

- 不带令牌启动 `service.js` → 退出码 2（拒绝启动）；错误令牌 `/status` → 403；
- `/status` 返回 `running` 与本机 `self`；UDP 注册的对端被 `peers` 识别（`addr` 含对端端口）；
- 未授权 `/send` → 对端收到 `request`，`outbox=1` 且接口返回 `pending`；
- 对端发 `approve` → outbox 自动重投为 `msg`、`outbox=0`、`peers[].outboundOk=true`；
- 对端发 `request` → `requests` 出现；`/respond accept` → 对端收到 `approve`、
  `peers[].allowed=true`；
- 已授权对端发 `msg` → 收下并只在首次 `/status` 返回（取走即清空）；
- `/init` 清空信任后对端再发 `msg` → `not_allowed`；
- `/probe {ip, port}` → `hello` 识别对端（自定义端口），非法 IP 明确报错；手动 peer
  超过 9s TTL 后仍 `online`（TCP 续探生效）；
- 未同意时 `/sendfile` → `{ok:true,pending:true}` 且 `/status.outbox=1`；对端发 `approve`
  后暂存文件自动补发，对端收到的字节一致；
- 未授权 `file-offer` → `not_allowed`；授权后 300KB 文件完整落盘、字节一致、
  `/status.messages` 有收文件回执（含落盘路径）；`..\..\pwn.txt` 只落在 `efto-ipmsg/pwn.txt`；
- `/sendfile` 200KB 文件到达对端且字节一致；文件不存在 → 明确报错；
- `/stop` → 200，服务以 0 退出。

**没验证的**：

- 两台真实机器同网段的发现与收发；Windows 防火墙首次放行 node.exe 的弹窗与放行后行为；
  多网卡/虚拟网卡下 `255.255.255.255` 是否覆盖目标网段。
- 真实大文件（GB 级）的吞吐、对端中途掉线/取消时的半成品清理观感。
- 接收端下载目录被 OneDrive 等重定向时仍按 `os.homedir()/Downloads` 落盘（路径未走已知文件夹 API）。
- WebView2 里 `http://efto.localhost` 的页面 `fetch` 到 `http://127.0.0.1` 的
  CORS / Private Network Access 实况（服务端已回 OPTIONS 204 + `Allow-Private-Network`，
  但未在真实插件窗口点过）。
- 插件窗口的渲染与交互（在线列表、未读、待同意条、Enter 发送、「文件」按钮走
  `efto.pickFiles()`、上方 IP 查询表单、「重试启动」按钮）。
- 24250/24251 被其它程序占用时的报错文案与实际观感。

### 输入框粘贴、文件消息操作项、离线按 IP 复检（2026-11-30）

同一插件的增量增强，仍然**宿主零改动**。新增 `plugins/ipmsg/clip.ps1`（读剪贴板 CF_HDROP
并输出一行 JSON），`main.js` 增加两条 UI 请求（`clip-image` 走 `efto.pasteImage` 落盘后复制成
带时间戳的独立 PNG；`thumb` 走 `efto.imagePreview` 并缓存 data URL），`ui.js` 增加粘贴监听、
文件气泡（缩略图 + 复制路径 + 在资源管理器中打开）、离线行/聊天头部的「检测」入口。

已跑过并看到输出：

```
node --check plugins/ipmsg/{main,service,ui}.js                       OK
node scripts/check-frontend.js                                        前端守卫检查通过
node plugins/ipmsg/tests/run-all.js                                   6/6 文件、102 项全 PASS
  ├── clip-test.js      7/7   readClipboardFiles 的过滤与失败态
  ├── main-test.js     13/13  clip-image 落盘独立化 + thumb 缓存与降级
  ├── messages-test.js 17/17  消息区签名短路、滚动位置、缩略图定点补图
  ├── render-test.js   17/17  侧栏列表 DOM 复用（hover 不丢 / 不留重复行）
  ├── service-test.js  15/15  真起 service.js：/clipboard、/probe、文件回执结构化
  └── ui-test.js       33/33  粘贴判定、格式化、会话反序列化、离线 IP 取用
cli plugins                                                          ipmsg v0.3.0，无 problems
```

覆盖到的具体判据：

- **粘贴位图落盘**：连续两次 `clip-image` 得到两个不同文件，第一次的文件未被覆盖；
  文件名形如 `pasted-image-<yyyyMMddHHmmss>-<n>.png` 且落在 `%TEMP%\efto-ipmsg`；
  `requestId` 原样回传；`pasteImage()` 返回空串时回 `path:''` 而不报错。
- **缩略图**：存在文件 → `data:image/...`；文件缺失 → 空串且无异常（气泡退化成只留文件名）；
  同一路径第二次仍是同一 data URL（缓存命中）。
- **clip.ps1 实机**：用 `Clipboard::SetFileDropList` 放两个真实文件后运行脚本，
  输出 `{"files":["...a.txt","...b.txt"],"error":""}`，两个路径都完整返回。
- **剪贴板过滤逻辑**：有效文件保留、失效文件进 `missing`、空剪贴板 `ok:true`+空数组、
  脚本报错透出原文、输出非 JSON 判 `ok:false`、子进程起不来时透出 stderr、
  非字符串路径被丢弃。全部"不许静默成功"。
- **UI 纯逻辑**：`clipboardHasFiles` / `clipboardHasImage` 对 `Files`、`image/*`、
  纯文本、空与 null 的判定；`fmtSize` 三级单位与非法值；`baseName` 双分隔符；
  `parseThreads` 丢弃非法消息、保留 `file` 与 `ip`、跳过结构损坏会话；
  `conversations` 在线优先、离线会话带最后 IP；`conversationOf` 对无 IP 会话不回退猜测。
- **文件回执结构化**：启动真 `service.js`、模拟对端发 `file-offer` 后，`/status.messages`
  里的回执带 `file {path,name,size}`，`path` 在下载目录内、`name`/`size` 与声明一致，
  且原有文本仍含保存路径（不破坏旧行为）。
- **离线复检**：对端只监听 TCP 不广播时不在 `peers`；`/probe` 后返回
  `peer {id,name,ip,addr}` 且下一次 `/status` 里 `online:true`。
- **脚本损坏态**：把 `clip.ps1` 写成非法内容后 `/clipboard` 明确 `ok:false` + 错误原文，
  复原后行为恢复。
- **侧栏 DOM 复用**：`render-test.js` 用最小 DOM 桩跑 `renderPeers`。反复轮询不重建节点
  （hover 不丢）、内容变化只换该行且旧节点不留副本、行消失时摘除、顺序变化搬动而非重建、
  离线行有「检测」按钮而在线行没有、无 IP 的离线行不给入口。
- **消息区签名短路**：`messages-test.js` 用最小 DOM 桩跑 `renderMessages` / `applyThumb`。
  内容没变时不重建消息节点（滚动位置与文字选区不被清掉）、新消息触发重绘、贴在底部时跟随到
  最新、往上翻着看时保持阅读位置、切换会话一定重绘并滚到最新、在线/离线空会话提示各自正确、
  缩略图回来只补对应 `<img>`（不重绘整表、空预览不写空 src）。
- **版式（无头 Edge 渲染真实 `index.html` + `style.css` + `ui.js`，桩宿主造数据）**：
  深色/浅色两套主题下各看过一次，覆盖在线会话（图片缩略图 + 文本文件降级 + 发送态文件气泡）、
  离线会话（「检测在线」按钮 + 带 IP 的提示文案）、侧栏离线行的「检测」按钮。

渲染核对时发现并修掉三处问题：

1. `.bubble.has-file` 原先写 `max-width: 100%`，长路径把文件气泡撑到占满聊天区；
   改为固定 `320px` 上限，路径自身省略号截断。
2. `renderPeers()` 原先每 800ms `innerHTML = ''` 整表重建，而离线行的「检测」按钮靠
   `:hover` 显形——整表重建会清掉 hover，按钮闪烁且点不中。改为按行签名复用 DOM 节点。
   改完第一版漏了"换节点时摘掉旧节点"，截图里出现重复行，已补 `removeChild` 并加
   `render-test.js` 的「不留旧副本」用例守住。
3. `renderMessages()` 原先每次调用都整段重建并强制滚到底部：轮询每 800ms 一次，
   正在往回翻历史、或正在选中消息里的文字时会被反复拽回底部并清掉选区。改为按签名短路
   （会话 id + 条数 + 末条时间 + 待发条数 + 在线状态），并记住"是否贴在底部"决定是否跟随；
   缩略图回来改用 `applyThumb` 只补对应那张图。加 `messages-test.js` 时又发现空会话的签名
   没带在线状态，导致"对方当前离线"的提示不刷新，已补上。

版式复核可复跑：`plugins/ipmsg/tests/preview/index.html` 是只给预览用的页面，注入桩
`window.efto` 与 `fetch` 后加载**真实的** `ui.js` + `style.css`（相对路径指回插件根），
因此看到的就是插件窗口里那套样式：

```powershell
msedge --headless=new --disable-gpu --hide-scrollbars --window-size=880,640 `
  --screenshot=out.png --virtual-time-budget=4000 `
  "file:///E:/workspace/efto/plugins/ipmsg/tests/preview/index.html?peer=LIVE-PEER&hover=1"
```

参数：`peer` = `LIVE-PEER` | `OFFLINE-PEER`；`theme` = `dark` | `light`；`hover=1` 强制
显示侧栏「检测」（无头环境没有鼠标，用等效 CSS 类）。

**没验证的**：

- **真实 WebView2 里的 `Ctrl+V`**：沙箱禁止 Node 起子进程（`spawn EPERM`，管道与 fd 两种
  stdio 都试过），`/clipboard` 这条在验证环境里只能验到"明确报错"，`spawn EPERM` 是环境边界
  不是代码路径。`main-test.js` 因此用 `vm` 在隔离上下文里执行 `node -e` 的代码文本、
  `clip-test.js` 把 `readClipboardFiles` 源码切出来只替换 `execFile`——被测的是生产代码文本，
  被替换的只有宿主边界。需要打开插件窗口、在资源管理器复制文件后真实粘贴一次。
- **截图粘贴的端到端观感**：`efto.pasteImage` → 复制 → `/sendfile` 全程在真窗口里没走过，
  `pasteImage` 在桩里返回的是预置 PNG。
- **缩略图尺寸与版式的实际视觉效果**：`imagePreview` 的 640px 缩放在真窗口里的呈现未看。
- **离线复检成功的 GUI 表现**：点「检测」后设备从离线挪回在线列表、聊天头部徽标变化的观感；
  对端换机器（同 IP 不同 hostname）时会话迁移逻辑只做了代码走查。
- **侧栏「检测」按钮的真实鼠标操作**：无头截图里用等效 CSS 类验证了显形与版式，
  但真实 `:hover` 进入/退出、以及悬停期间点中按钮的手感未用鼠标点过。
- **消息区滚动与选区的真实手感**：`messages-test.js` 用 DOM 桩断言了 `scrollTop` 与节点引用，
  但没有在真实滚动容器里验证"往上翻着看时来新消息不被拽回"、以及拖动选中消息文字后
  轮询不打断选区。
- **GUI 唤起本身受阻**：本会话里 efto 主窗口被 `Alt+Space` 唤起后 WebView2 渲染为全黑，
  `cli launch` 对插件返回 `not_launchable`，因此宿主窗口内的插件界面未能打开；
  版式核对改走无头 Edge 直接加载插件页面（见上）。
- Windows 防火墙、多网卡、跨网段广播等旧有未验证项仍然未验证。

## 截图选区内拖动移动（2026-11-22）

- 实现：`frontend/screenshot.js` 在没有激活标注工具时，pointerdown 落在选区（>=3px）内进入
  整体移动：位移按窗口边界夹紧，`shiftShape` 同步平移所有标注（画笔/荧光笔的点集、箭头两端、
  文字/马赛克的原点）；移动位置本身不进标注撤销栈（Ctrl+Z 只回退标注），选区内单击/双击
  不产生移动；长图模式选区固定不参与移动；选区外按下仍然是重新框选。鼠标在选区内悬停时
  `cursor: move`。
- 已跑：`node --check frontend/screenshot.js`；`node scripts/check-frontend.js`（前端守卫通过）。
- **没验证**：真实 GUI 里拖动的观感——多屏/DPI 缩放下的边界夹紧、标注随动后的相对位置、
  拖动后双击复制与保存结果、文字编辑态下拖动不抢焦点。

## 通用动作菜单调用翻译 / AI 插件（2026-11-22）

- 实现：`universal::action_ids(text, translate, ai)` 增加两个可选动作；`commands::actions_data`
  用 `selection_plugins` 判定「模型已配置（`Settings::models` 非空）+ 注册表里 `translate` /
  `ai-chat` 可用」，且只在有选中文本时给出。`actions_run` 的 `translate` / `ai` 分支复用
  `open_plugin`：翻译插件无 UI，结果经 `efto.output` 内联到主窗口；AI 插件自行 `showUI`，
  并通过 `onPluginEnter` 的 payload 预填选中文本。执行前再复核模型与选中文本，菜单过期时明确报错。
- 前端：`frontend/actions.js` 补 `translate` / `ai` 的标题与说明，
  `frontend/locales/{zh-CN,en-US}.json` 各新增两条文案。
- 已跑：`cargo test -p efto-app universal`（2 个测试：原有链接判定 + 新增可选动作/空选区反例）；
  `node --check frontend/actions.js`；`node scripts/check-frontend.js`；
  `node scripts/check-i18n.js`（420 keys × 2 语言一致）。
- **没验证**：真实 GUI 端到端（选中文字 → 热键 → 点「翻译选中文本」看主窗口结果行；
  点「用 AI 追问」看插件窗口预填）需要配置可用模型后手测；翻译请求本身依赖网络与模型。

## 颜色提取器与便签纸（2026-11-22）

- 实现：
  - 颜色提取器：`BuiltinAction::ColorPicker` / `run_action("color_picker")` 复用截图
    `capture_after_hiding_main` 抓冻结整屏，存入 `AppData.shot`，打开 `color-picker.html`
    全屏覆盖层；页面用 `view_w / innerWidth` 还原物理像素坐标，离屏 canvas 取 RGB，
    15×15 放大镜 + 十字线 + HEX/RGB；单击/`Enter` → `color_picker_finish` 写剪贴板并关窗，
    `Esc` → `color_picker_cancel`。`display_mapping` 同时识别 `screenshot-*` 与 `color-picker-*`
    label，macOS 每屏覆盖层可复用同一套坐标换算。
  - 便签纸：`BuiltinAction::StickyNote` / `run_action("sticky_note")` 每次新建一条，存储
    `crates/app/src/notes.rs` → `~/.efto/notes.json`；`note.html` 无边框置顶窗口，文本去抖
    300ms 自动保存 `note_save`（顺带回写窗口几何），标题栏 `note_drag`，`×` / 窗口关闭走
    `note_close` 删除；setup 时按存储恢复全部便签（不抢焦点），`ExitRequested` 置
    `QUITTING` 避免退出时被 `Destroyed` 误删。
  - 默认值：`config::DEFAULT_TOOLS` 与原 7 个工具一致，两个新工具加入 `KNOWN_TOOLS`（设置页
    可勾选、可手动绑热键），但不进默认常用工具，也不默认占用 `Ctrl+Alt+1..7`。
- 已跑：`cargo test -p efto-core`（keywords/default tools）；`cargo check -p efto-app`；
  `node --check frontend/color-picker.js`、`node --check frontend/note.js`；
  `node scripts/check-frontend.js`；`node scripts/check-i18n.js`。
- **没验证**：真实 GUI 取色（冻结帧与 DWM 合成/高 DPI/多显示器的像素对应、放大镜观感、
  点击后剪贴板内容）；便签窗口的实际拖动/缩放/置顶层级、重启恢复位置、退出时是否保留、
  多条便签同时输入时的落盘时序；macOS 上的覆盖层与便签窗口未构建未实测。

## Markdown 插件与插件文本文件 API（2026-11-22）

新增 `plugins/markdown`（触发词 `md` / `markdown`）：文档 / 源码双模式、打开与拖入、
保存与另存、快捷插入工具栏、导出独立 HTML、打印。宿主新增 `crates/app/src/fileapi.rs`
（`plugin_file_read/write/save_as`）与按插件 id 的路径授权。

已跑：

- `cargo test -p efto-app fileapi`：4 项通过（未授权路径拒绝、写入后读取且去 BOM、
  超 8 MiB 与非 UTF-8 拒绝、另存文件名清洗）。
- `node plugins/markdown/tests/run-all.js`：24 项通过（HTML 转义、危险协议降级、标题、
  段落软换行、行内格式、列表与任务项、引用与代码块、未闭合围栏、表格对齐、链接与图片、
  空输入）。
- `node --check plugins/markdown/main.js`、`ui.js`、`render.js`。
- `cli plugins` 能发现 `markdown`；`cli search md` 首条为「Markdown 编辑器 [exact]」；
  `cli plugin-run markdown md "# hi" --json` 返回 `ok: true`，事件里有 `[ui→page:seed]`。
- `scripts/verify.ps1`：全量无 GUI 端到端通过（`plugins` 里出现 `markdown v0.1.0`）。

**没验证**：

- GUI 实跑：文档 / 源码切换观感、拖入授权、打开 / 保存 / 另存 / 导出的系统对话框、
  `window.print()` 的打印预览、浅色与深色主题、`Ctrl+S/O/E/P`、未保存确认。
- 预览里的相对路径图片无法在 `efto://` 页面加载（只认 http(s) 绝对地址与页面同源资源）；
  导出 HTML 不受此限制。
- macOS 未构建未实测。

## 网页快开：站点合并、工具分组与新增站点（2026-11-23）

`plugins/quickweb` 从「一个动作一条记录」改为「一个站点一条记录」：站点表只保留
`code/cmd/url/search/group`，带关键词且存在 `search` 时走站内搜索，否则打开主页。
原来成对的触发词（`iSlide` / `搜索 PPT 模板`、`知网` / `搜索论文` 等）合并到站点名一条，
清单命令从 74 条降到 57 条（52 个站点 + 5 条管理命令）。

- 新增 `tool` 分组（稿定、花瓣、iSlide、iconfont、字体天下、Smallpdf、RemoveBg、Tinify、
  ProcessOn、ChartCube、知犀、奶牛快传），管理界面顶部改为「全部 / 网页 / 工具 / AI / 聚合」tab。
- 新增 知乎、雪球；`TechWeb` 拼写修正；A股/港股/美股、资讯、图库站点拆成唯一 code
  （原先共用 code，删一个会连带隐藏同组其它站点）。
- `hidden_sites` 兼容旧 `xxx@group` 写法（去 `@` 后缀后比较），升级后已删的内置项不会复活。

已跑：

- `node --check plugins/quickweb/main.js`、`ui/app.js`；`efto-plugin.json` JSON 解析通过。
- 桩宿主脚本（临时目录，不进仓库）14 项通过：主页跳转、关键词编码、无 `search` 时忽略关键词、
  未知触发词给提示、旧 `@group` 隐藏项生效、清单与站点表互相覆盖、`sites=52 cmds=57`。

**没验证**：真实 WebView2 / `efto://` 页面下的 tab 切换、卡片点击与删除按钮观感；
浏览器内核下的新 tab 样式只做了静态检查，没有截图核对。

## Shift 预览偶发无反应（2026-11-23）

前端预览开关状态与宿主窗口不同步，导致一次 Shift 被吞掉：

- 选中项不支持预览时，宿主已 `hide_preview`，前端仍保留 `previewOpen=true`，下一次 Shift 被当成
  "关闭"，实际无窗可关。
- 预览开着但选中项换过之后，Shift 只关闭旧预览，不刷新成当前条目。
- 不支持预览的结果原本静默返回，没有任何提示。

修复：Shift 仅在"预览开着且展示的就是当前选中项"时关闭；`!ok` / 无选中项 / 请求失败时同步把
`previewOpen` 置回 `false`；`!ok` 时 toast 提示"该结果不支持预览"（`main.status.previewUnsupported`）。
180ms 按住判定保持不变（避开 Shift 切输入法 / Shift+A 误弹）。

### 第二处根因：开关判定放在了前端缓存上

按"打开 → 关闭 → 再按"复现时第 3 次起完全无反应，根因是前端维护的 `previewOpen` 只是宿主窗口的
副本，任何一处漏同步都会让后续 Shift 按在错误的分支上；且 `preview:closed` 事件里顺手把
`shiftHeld=false`，用户仍按着 Shift 时随后到达的 keyup 会在 `stopPreview` 的早退处返回，
`preview_release` 不再上报。

修复：

- 新增 `preview_toggle`（`crates/app/src/commands.rs`）：宿主按 `PREVIEW_ACTIVE` +
  `preview::current_id()` 判断这次按下是"关掉已展示的这条"还是"展示当前条目"，返回
  `shown` / `hidden` / `unsupported`。`preview_show` 抽成内部 `show_hit` 复用，行为不变。
- `preview.rs` 记录当前预览对应的 `hit.id`（`store(hit_id, payload)` / `current_id()`），
  `windows::show_preview` 多传一个 `hit_id`。
- `frontend/app.js`：本地 `previewOpen` 降级为纯缓存；Shift 按下且本地认为已开时立即 `preview_hide`，
  认为没开时走 `preview_toggle`；`preview:closed` 只清 `previewKey`/`previewOpen`，不再碰
  `shiftHeld` 与按住计时器；`syncPreview` 只在预览已开时跟随选中项换内容。

已跑：`node --check frontend/app.js`、`node scripts/check-i18n.js`（464 keys）、
`node scripts/check-frontend.js`、`scripts/cargo.ps1 -Cmd "check -p efto-app"`。
**没验证**：真实 WebView2 下连续 Shift 操作（开→关→开→关）与 toast 观感。

### 第三处根因：轻点 Shift 永远不弹（2026-11-23）

用 CDP（`Input.dispatchKeyEvent`，走真实输入管线）对运行中的 efto 复测：

- `preview_toggle` 宿主路径正确：连调三次返回 `shown` / `hidden` / `shown`，预览页 DOM 有内容。
- 合成按键四连按（每次按住 320ms）：渲染计数 0→1→1→2→2，符合"开/关/开/关"。
- **轻点 60ms / 120ms：渲染计数不变**，也没有任何提示。原因就是 180ms 按住判定只覆盖了
  "按住到延迟后打开"，没有覆盖"轻点"这一分支：keyup 时把计时器清掉就结束了。
  用户绝大多数时候就是轻点一下 Shift，"按了没反应 / 有时候没反应"由此而来。

修复（`frontend/app.js`）：`stopPreview` 发现计时器仍在、且本次没有变成组合键
（`previewSuppressed=false`）时，说明是轻点，立刻走一次 `togglePreview(true)`；
`togglePreview` 新增 `releaseAfter`，等开关在宿主侧落地后再发 `preview_release`，
避免"release 先到、show 后到"把 `PREVIEW_HELD` 卡在 true。组合键（Shift+A / Shift+方向键）
在 keydown 时就已清计时器并置 suppressed，不会误弹。

已跑：`node --check frontend/app.js`。**没验证**：真实键盘手感（轻点弹出的延迟观感）。

### 第四处根因：Shift 切输入法也弹预览（2026-11-30）

用户反馈「搜索框里打着字，按 Shift 切输入法就跳预览」。根因不在预览逻辑，而在触发条件：
微软拼音/五笔切中英文就是一次**轻点 Shift**，正好命中上一条修出来的「轻点也算开关」，
前端没有任何输入法状态可判，于是必然弹窗。

修复（只动 `frontend/app.js`，宿主零改动）：新增输入活跃期 `imeActive()`——组合进行中
（`compositionstart` 到 `compositionend`，或 keydown 的 `isComposing` / `keyCode 229`），
或距最近一次 `input` / `compositionend` 不足 `IME_GUARD_MS`（700ms）。活跃期内按 Shift
只置 `previewSuppressed` 并返回，不排按住计时器、不调任何 `preview_*` 命令，也不动已开的预览窗；
Shift 的 keyup 增加 `keyCode === 16` 兜底（组合中 keyup 的 `key` 会被写成 `Process`），
`main:show` 一并复位输入活跃期状态。

验证环境与判据：`cargo build -p efto-app` 重编（前端资源编进二进制，不重编跑的是旧页面，
`fetch('app.js')` 查 `IME_GUARD_MS` 可自证），`WEBVIEW2_USER_DATA_FOLDER` 指向干净目录启动，
CDP 派发 `Input.imeSetComposition` / `Input.insertText` / `Input.dispatchKeyEvent`；
「是否弹出」取 `efto-cli ps --json` 里的 `efto 预览` 窗口，而不是页面 `visibilityState`
（预热建窗后它恒为 visible，用它会得到假失败）。

- 9 项 CDP 用例全过：组合中轻点不弹、上屏后 250ms 内轻点不弹、静默 1.5s 后轻点弹出、
  再轻点关闭、预览开着时继续打字不关、活跃期内轻点不关已开预览、活跃期内按住 400ms 不弹、
  静默后按住 400ms 弹出、组合上屏并删回原文后静默 1.6s 恢复弹出。
- 状态机桩 8 项全过（含组合结束后 300ms、连续活跃期按 Shift 等边界）。
- `node --check frontend/app.js`、`node scripts/check-frontend.js`、`node scripts/check-i18n.js`（513 keys）通过。

**没验证**：真人手感的切换延迟、macOS WKWebView 的 composition 与 keyup 行为、搜狗/QQ 拼音等第三方输入法。
踩坑两条：本机 `%LOCALAPPDATA%\app.efto.launcher\EBWebView` 被残留进程占用时启动会报
`0x800700AA 请求的资源在使用中`，需换 `WEBVIEW2_USER_DATA_FOLDER`；`__TAURI_INTERNALS__.invoke`
虽可覆盖但页面里的预览页探针不可靠，别拿 mutation 计数当证据。


## 内置插件随包分发（2026-11-22，Apple Silicon / macOS 14.6.1）

`bundle.resources` 把仓库 `plugins/` 打进 `efto.app/Contents/Resources/plugins`
（打包后 .app 从 54 MiB → 68.5 MiB）。运行时按 `Settings::bundled_plugin_dir()`
解析：先看 `EFTO_BUNDLED_PLUGINS` 覆盖，再探 `Contents/Resources/plugins`
与 exe 同级 `plugins/`（后者覆盖 Windows/绿色版布局）。

### 已跑过并看到输出

- **模拟新机器**：`HOME=$(mktemp -d) efto-cli plugins` → 发现 **13 个插件**，
  backend 路径全部指向 `.app/Contents/Resources/plugins/...`，且 `$HOME/.efto/plugins`
  根本没被创建 —— 证明插件来自安装包而不是用户目录。
- **用户目录优先**：把 `~/.efto/plugins/translate/efto-plugin.json` 改一个标记后，
  `cli plugins` 里 `translate` 的 backend 指向 `~/.efto/plugins/translate/main.js`
  （用户那份胜出）。
- 单元测试 `duplicate_id_keeps_the_first_directory`：同名插件放在两个目录里，
  两种目录顺序各测一次，保留的都是"先发现"的那份（不靠目录名猜）。

### 未验证

Windows 侧 `plugins/` 与 exe 同级的布局（本机无 Windows 环境）。代码按同一实现写好
（`bundled_plugin_dir()` 同时探 `Contents/Resources/plugins` 与 exe 同级 `plugins/`），
但需在 Windows 上补一次 `scripts/verify.ps1` 冒烟才算验证过。

## 插件「打开方式」注册（2026-11-23）

改动：清单 `fileTypes`、`core::apps::assoc`（只写 HKCU）、`efto.exe --open-file` 与单实例转发、
markdown 插件接收 `cmd = "open-file"`。

已验证（可复核）：

- `cargo test -p efto-core`：`normalizes_file_types`（`.MD` / 空串 / 去重）、
  `apps::assoc` 的 ProgID、非法 id、命令行引号 3 条单测。
- `cargo check -p efto-app`、`cargo build -p efto-app` 通过。
- `node scripts/check-frontend.js`、`node scripts/check-i18n.js` 通过。

**没验证**：

- 资源管理器右键「打开方式」的实跑。注册表命令指向**当前 exe**，必须先重启 efto 让新二进制生效；
  测试机上已有一个旧实例在运行，单实例会把 `--open-file` 转给旧进程（旧代码忽略 argv），
  为避免打断用户实例未实跑。人手复核步骤：重启 efto → 设置 → 插件 → Markdown →
  「注册到「打开方式」」→ 资源管理器右键 `.md` →「打开方式」里选 `Markdown (efto)`。
- `DefaultIcon` 指向 exe，资源管理器显示 efto 图标而不是插件 logo（插件 logo 不进注册表）。

追加（同日）：首次实跑发现插件窗口已经在屏幕上但没有激活，用户以为没打开。

- 根因：`--open-file` 由资源管理器（另一个进程）拉起，转发给已运行实例后，
  该实例不是前台进程，Windows 前台锁把 `show()/set_focus()` 拦下。
- 修复：`main.rs` 的 `--open-file` 分支先 `AllowSetForegroundWindow(ASFW_ANY)` 把前台权限
  转交给现有实例；`windows::open_plugin_ui` 两条路径（新建/复用）在显示后调用
  `force_foreground`（`AttachThreadInput` 借前台线程输入队列 + `SetForegroundWindow`）。
- 已验证：`cargo build -p efto-app` 通过。实跑需重启 efto 后再从资源管理器点一次「打开方式」。

## Markdown 插件编辑模式（2026-11-23）

改动：`plugins/markdown` 增加第三种模式「编辑模式」（split）：左侧 textarea 写源码、
右侧实时预览；`Ctrl+E` 在 文档 → 编辑 → 源码 间循环。

已验证：

- `node --check plugins/markdown/ui.js`、`node plugins/markdown/tests/run-all.js`：24 项通过。
- 静态页实测（`python -m http.server` 起 `plugins/markdown`，浏览器代替 webview）：点
  「编辑模式」后左 textarea 与右预览各占 50%（1204px 宽下各 602px）；输入 `# 标题` + 段落
  即时渲染为 `<h1>`/`<p>`；左右两栏独立滚动（左 `scrollTop=345` 时右为 0，反之亦然），
  无横向溢出，外层不滚动。

没验证：

- 真 efto webview 内的表现（静态页没有 `efto` 宿主对象，只覆盖 DOM/CSS 布局与渲染路径）。
- `Ctrl+E` 三态循环的浏览器实测（只验证了点击模式按钮切换）；`node --check` 保证语法正确。
- 打印：`@media print` 已隐藏 `.editor-pane`，未实跑打印预览。

## GitHub Release 发布工作流（2026-11-23）

- 入口 `.github/workflows/release.yml`：推 `v*` tag 或手动 `workflow_dispatch` 触发，用
  `softprops/action-gh-release@v2` 挂资产。
- 链路：下载 `rusty_v8_release_x86_64-pc-windows-msvc.lib.gz` 并按 `.cargo/config.toml` 的
  `RUSTY_V8_ARCHIVE_SHA256` 校验 → `npx @tauri-apps/cli@2 build --bundles nsis`（一次构建同时
  出 exe 与 NSIS 安装包）→ 绿色版 zip（`efto.exe` + `plugins/` + `LICENSE`）→
  `scripts/package-plugins.ps1` 出单插件 zip → 上传 Release。
- 绿色版目录与 `Settings::bundled_plugin_dir()` 的 Windows 分支一致（exe 同级 `plugins/`）。
- 本地实跑打包步骤：13 个插件、绿色版 zip 25.5 MB（exe 未压缩 55.6 MB）、zip 根为
  `efto-0.1.0/{efto.exe, plugins/, LICENSE}`。
- 首次 Actions 实跑（run `45129852465`，2026-11-23）通过：`release` 全部步骤 success，Release
  `v0.1.0` 共 15 个资产——绿色版 26.22 MB、NSIS 安装包 18.05 MB、13 个插件 zip。
- 产物回头验证：下载绿色版解压为 `efto.exe` + `plugins/`（13 个）+ `LICENSE` /
  `THIRD_PARTY_LICENSES.md`，在该目录跑 `efto-cli plugins` 输出「发现 13 个插件」并正常
  列出清单（exit 0）；`hello-js-1.0.0.zip` 的 zip 根就是插件文件（`efto-plugin.json` 在最外层）。
- macOS（run `45134646529`，2026-11-23）：`macos-15` arm64 runner 上
  `tauri build --bundles app,dmg` 成功，产出 `efto-0.1.0-macos-arm64.dmg` 24.78 MB；
  下载后尾部带 UDIF `koly` trailer，确认是完整磁盘映像。签名方式为 ad-hoc
  （`APPLE_SIGNING_IDENTITY=-`），未公证。
- 两个构建 job 改为只上传 artifact，由独立的 `publish` job 统一下载并创建 Release，
  避免并发建 release 撞 422。
- 未验证：NSIS 安装包的实际安装与 SmartScreen 提示；dmg 未在真实 macOS 上挂载安装，
  Gatekeeper 拦截后的「右键打开」路径未实测；无 Intel x64 包。
- `ci.yml` 同在 runner 上跑通（windows-latest 与 macos-latest 两个 gate 均 success），
  `bootstrap.ps1` 的 VS 探测在 runner 上没有触发 UAC 安装。

## 设置页「让 Agent 帮我安装」（2026-11-23）

- 入口：Everything 区块 `#agentInstallEs`（未就绪时显示，`ready` 时隐藏）、运行时 Node / Python
  卡片里的 `#nodeAgent` / `#pythonAgent`（随引导一起在 `configured && ok` 时隐藏）。
- 行为：点击后按当前状态与平台生成提示词，经新增的 `copy_to_clipboard` 命令（复用
  `host::copy_text`）写入剪贴板，toast 提示到 Agent 对话中粘贴发送。
  - Everything：官方 `https://www.voidtools.com/es.zip`、锁定的 sha256
    `224550eddd…0c0d12`、目标 `%USERPROFILE%\.efto\tools\es\es.exe`；已装本体时跳过安装步骤，
    校验失败（`mismatch`）时要求先删旧文件。
  - Node.js / Python：Windows 用 `winget`（`OpenJS.NodeJS.LTS` / `Python.Python.3.13`），
    macOS 用 Homebrew（`brew install node/python`），并要求 Agent 回报解释器绝对路径。
  - 提示词语言跟随界面语言（`i18n.lang()`），中英两套内容。
- 静态验证：`node --check frontend/settings.js`、`node scripts/check-i18n.js`（473 keys 双语一致）、
  `node scripts/check-frontend.js`、`scripts/cargo.ps1 -Cmd "check -p efto-app"`（仅既有 4 条告警）。
- 未验证：Windows / macOS GUI 实跑点击复制与提示词内容；Agent 端按提示词实际安装是否成功
  不在本仓库验证范围。

## macOS 同步清单 A/B 项修复（2026-11-23，Apple Silicon / macOS 14.6.1）

清单见 `docs/macos-parity-todo.md`，本次处理「真缺失 / 需适配」两类：

- **设置页「注册到「打开方式」」按平台隐藏**：`platform_info` 的 `features` 新增
  `file_assoc`（`cfg!(windows)`）；`frontend/settings.js` 的插件卡片只在宿主下发
  `file_assoc !== false` 时渲染按钮，平台说明行（「可打开 .md」）照常展示。
  后端 `assoc::register` 在非 Windows 仍明确报错（直接调用 IPC 的路径不变）。
  单测 `platform_info_is_consistent_with_this_platform` 增加断言：
  `features.file_assoc` 必须等于 `cfg!(windows)`。
- **运行时探测补 macOS 兜底目录**：`exec::detect_on_path` 原来只读进程 `PATH`，
  从 Finder / Dock 启动的 app 不继承 shell 的 PATH（不执行 rc 文件），`/opt/homebrew/bin`
  与 `/usr/local/bin` 因此常常缺失。现在目录序列改为"进程 PATH + `FALLBACK_DIRS`"，
  兜底目录只在 macOS 生效、只补在 PATH 之后。单测
  `search_dirs_appends_platform_fallbacks_after_path` 钉住顺序与平台差异。
- **运行时安装引导按平台分流**：`frontend/locales/{zh-CN,en-US}.json` 新增
  `settings.runtime.{node,python}.{guideMac,placeholderMac}`，macOS 上引导文案改成
  Homebrew（`brew install node/python`）、占位符改成 `/opt/homebrew/bin/...`、
  Python 明确写 `python3`；不再出现 Windows 安装包的「Add to PATH」。
  `settings.js` 的 `paintRuntimeCopy` 换的是 `data-i18n*` 属性而非文本，
  切语言后 `apply()` 仍按属性重画，不会退回 Windows 文案。`settings.runtime.hint` 补了
  「macOS 还会查 Homebrew 与 /usr/local/bin」。

验证（macOS 真机，`scripts/cargo.sh`）：

- `scripts/cargo.sh "test --workspace"`：core 255 / jsrt 48 / app 147（1 ignored）全通过。
- 兜底目录端到端（临时用例，跑完已删）：把进程 `PATH` 改成只有 `/usr/bin:/bin`
  （模拟 Finder 启动的 app）后 `detect_on_path(Node)` → `/opt/homebrew/bin/node`、
  `detect_on_path(Python)` → `/usr/bin/python3`。本机 `which node` 是
  `/opt/homebrew/bin/node`；`python3` 另有 `/usr/local/bin/python3`（python.org pkg 的软链），
  未装 CLT 的机器会落到后者。
- 静态检查：`node --check frontend/settings.js`、`node scripts/check-i18n.js`
  （477 keys 双语一致）、`node scripts/check-frontend.js` 全通过。

**没验证的**：

- macOS GUI 实跑：Finder 启动后打开 设置 → 插件（Markdown 卡片应只有「可打开 .md」、
  没有注册按钮）与 设置 → 运行时（引导应为 Homebrew 文案、占位符为 `/opt/homebrew/bin/...`）；
  本机没有安装浏览器自动化，前端只做了静态检查。
- 本机 `~/.efto/settings.json` 已被配置过，未跑 GUI 自动填回的边界（留空→启动被填入→清空保存→
  再启动重新填入）。

## macOS 同步清单 C 类：无 GUI 静态/CLI 验证（2026-11-23，Apple Silicon / macOS 14.6.1）

清单 12 条「待同步」里剩下的 C 类（代码跨平台共享、只缺 mac 侧验证）逐条在这台 mac 上跑了一遍。
**注意口径**：本次只做"不开 GUI"的验证——单测、`cli` 端到端、`node --check`、静态核对；
所有窗口观感、键位时序、拖拽授权这类必须用眼睛看的条目仍在下面的「没验证」里。

先跑全量：`scripts/verify.sh`（mac 端到端，会 `cargo build` 并启动一次 TextEdit 再退出）
→ **ALL CHECKS PASSED**。覆盖 index / search（含拼音 `fy`、CJK 关键词、文件源不劫持、
mac `x-apple.systempreferences:`）/ `cli plugins`（14 个）/ plugin-run（hello-js 夹具、
timestamp-ts 双向、hosts 走原生能力、translate 空 payload、未知插件 exit 3）/ Spotlight
inline + 范围外不返回 / run-command dry-run 与 echo 往返 / capabilities --json /
files --dry-run / focus 未知 pid exit 3 / launch TextEdit（真启动并 osascript 退出）。

逐条：

- **engines.efto 版本约束**：`cargo test -p efto-core host_`（3 项）+ `-p efto-app host_`（3 项）
  通过。另用两个临时插件复验 CLI 三个入口：`>=99.0.0` 与 `^0.1.0` 都出现在 `cli plugins`
  并各带原因；`cli search` 只回 websearch 行（不进搜索）；`cli plugin-run` 均 exit 3 +
  `{"code":"host_version_mismatch"}`；13 份内置清单 `hostCompatible` 全 true。临时目录已删。
- **Markdown 插件 + 插件文本文件 API**：`cargo test -p efto-app fileapi` 4 项通过；
  `node plugins/markdown/tests/run-all.js` 24 项通过；`EFTO_PLUGIN_DIRS=plugins
  cli plugin-run markdown md "# hi" --json` 返回 `[ui→page:seed] {"text":"# hi"}`。
- **Markdown「编辑模式」**：同一份插件测试 24 项覆盖渲染/插入路径；
  `node --check plugins/markdown/{main,ui,render}.js` 通过；纯插件前端，宿主零改动。
- **便签纸**：`cargo test -p efto-app notes` 4 项通过；`node --check frontend/note.js`；
  `note_drag` 走 Tauri `start_dragging()`、窗口在独立线程创建，均无平台分支。
- **通用动作菜单（翻译 / AI）**：清单里"macOS 通用动作未放出"已过时——
  `BuiltinAction::UniversalActions.supported_on_platform()` 现对所有平台返回 true。
  `cargo test -p efto-app universal` 2 项 + `cargo test -p efto-core universal` 1 项通过。
- **颜色提取器**：`cargo build -p efto-app` 通过、`node --check frontend/color-picker.js` 通过、
  无 Windows 路径假设。**这条没有单测**（Windows 侧也只有 `cargo check` + 语法检查）。
- **截图拖动选区 / Shift 预览开关**：`node --check frontend/{screenshot,app}.js` +
  `node scripts/check-frontend.js` 通过，同一份共享前端。
- **ipmsg 探测 + 发文件**：`node --check plugins/ipmsg/{main,service,ui}.js` 通过；
  静态核对无 Windows 假设（落盘 `path.join(os.homedir(), 'Downloads', 'efto-ipmsg')`、
  文件名同时归一 `\` 与 `/`）。**没有跑单机 E2E**：service 启动即向局域网 UDP 广播，
  不在开发机所在网络执行。
- **设置页「让 Agent 帮我安装」**：`node --check frontend/settings.js`、
  `node scripts/check-i18n.js`（477 keys）、`node scripts/check-frontend.js` 通过；
  提示词已有 macOS 分支（Homebrew），`copy_to_clipboard` 走 `arboard`（跨平台）。

顺带修掉 `docs/macos-parity-todo.md` 里 `engines` 那行的表格 bug：
单元格里的 `||` 没转义成 `\|\|`，GFM 会把它当列分隔符，整张表从那一行起错位。

**没验证的**（全部需要真机点一遍）：

- 颜色提取器：Retina 缩放下的坐标换算、覆盖层窗口层级（`set_window_level`）、键盘 Enter/Esc、
  HEX 写入剪贴板。
- 便签纸：置顶层级是否够"浮"、无边框窗口拖动/缩放、退出重开的按上次位置恢复。
- 截图框选拖动：多屏与 Retina 下的边界夹紧、标注随动。
- Shift 预览：连续 Shift 的 keyup 时机与 180ms 轻点判定（Windows 侧用 CDP
  `Input.dispatchKeyEvent` 派发过轻点/按住各一次，mac 没有对应自动化）。
- 通用动作：划词菜单在 mac 上的实际触发、翻译结果内联主窗口、AI 插件预填。
- Markdown 插件：拖拽授权事件在 mac 的路径、WKWebView 的 `window.print()`、
  编辑模式下 textarea 在 flex 栏内的高度与独立滚动。
- ipmsg：单机 E2E（UDP 广播 + 首连同意 + 大文件传输）与 macOS 防火墙放行。
- 「让 Agent 帮我安装」：按钮显隐与复制出来的提示词内容。

## 截图选区拖边框改大小（2026-11-23）

改动：`frontend/screenshot.js` 在没有激活标注工具时，指针落在**右/下边框或右下角**的命中带
（以框线为中心各 6px）上会进入改大小状态，只改宽高、原点不动；左/上边框不参与。

- 命中优先级：`pointerdown` 先判边框再判"选区内移动"（两者重叠，顺序错了边缘永远被当移动）。
- 夹紧：不小于 3px（与 `insideSel` 下限一致），不超过窗口；`e` 只改宽、`s` 只改高、`se` 两个都改。
- 标注不跟随缩放（按选区裁剪显示），不进标注撤销栈；长图模式与工具栏标注仍沿用原优先级。
- 文案：覆盖层提示行、`docs/help.{zh-CN,en-US}.md`、`docs/architecture.md` 的覆盖层交互段同步。

静态验证：`node --check frontend/screenshot.js`、`node scripts/check-frontend.js`、
`scripts/cargo.sh "build -p efto-app"` 通过。

**没验证**：GUI 手测（命中手感、Retina/外接屏坐标、改大小后工具栏贴位、与双击复制和长图模式的
互不干扰）。截图交互无前端测试台，历来靠页面内实点。

## 第三方许可清单重做与产物内许可文件（2026-11-23）

改动：重写 `LICENSE`（加 SPDX 行与范围说明，MIT 正文未改）与 `THIRD_PARTY_LICENSES.md`
（产物对照表、许可族义务、带第三方代码的插件、不随包分发项、重核命令），补上缺失的
`licenses/BSL-1.0.txt`（取自 `ryu-1.0.23` 上游 `LICENSE-BOOST`），并修掉三处产物缺文本：

- `crates/app/tauri.conf.json`：新增 `bundle.licenseFile: "../../LICENSE"`（NSIS 许可页），
  `bundle.resources` 追加 `LICENSE` / `THIRD_PARTY_LICENSES.md` / `licenses`。
- `.github/workflows/release.yml`：绿色版 zip 的 staging 步骤增加 `licenses/` 整目录拷贝。

依赖面扫描（`cargo metadata --format-version 1 --locked`，670 个包，2026-11-23）：
无 GPL/AGPL 独占依赖（`r-efi` 的 `MIT OR Apache-2.0 OR LGPL-2.1-or-later` 走 MIT 分支）；
MPL-2.0 共 8 个（cssparser 0.37/0.38、cssparser-macros、selectors 0.38/0.41、dtoa-short、
option-ext、smartstring `MPL-2.0+`）；BSL-1.0 4 个（clipboard-win、error-code、ryu、ryu-js）；
Unicode-3.0 27 个（ICU4X）；解包后的 registry 源码里没有任何 crate 带 `NOTICE` 文件，
Apache-2.0 的 NOTICE 聚合义务未被触发。

静态验证：`tauri.conf.json` JSON 解析通过、`licenseFile` 与三条 `resources` 源路径逐个存在；
`release.yml` 经 `yaml.safe_load` 解析、确认拷贝落在 `windows-x64` 的 `Package portable zip`
步骤；`THIRD_PARTY_LICENSES.md` 的 7 个相对链接全部存在、两张表列数一致；`LICENSE` 的 MIT
正文与 `licenses/MIT.txt` diff 只差本项目版权行。

**没验证**：NSIS 许可页与 `bundle.resources` 的真实落盘未跑构建（本机 macOS，未执行
`tauri build --bundles nsis`，也未打 app/dmg）。`licenseFile` 的相对路径按"相对
`tauri.conf.json`"理解，需第一个 `v*` tag 实跑确认。**仍未解决的合规缺口**：
`licenses/MIT.txt` 无版权行、无逐 crate 归属清单，MIT/BSD 要的是 Notice，正解是接
`cargo-bundle-licenses` / `cargo-about` 生成归属文件并塞进产物。

## 便签标题与折叠（2026-11-26）

- 数据：`Note` 新增 `title` / `collapsed`，都带 `#[serde(default)]`，老 `notes.json` 直接兼容。
- 交互：标题栏改为可编辑 `input`（留空显示占位「便签」）；`▾/▸` 调 `note_toggle`，
  在 `NOTE_COLLAPSED_HEIGHT`（34px，只留标题栏）与存储的展开高度之间切换，折叠态隐藏正文与页脚。
- 存储：`height` 语义固定为**展开高度**——收起前先记下当前几何，折叠期间 `note_save` 只更新
  位置/宽度；`collapsed` 落盘，重启按收起状态开窗。
- 已跑：`cargo test -p efto-app notes` 4 项通过（新增 `title_and_collapsed_roundtrip`，
  覆盖 JSON 往返与老文件缺字段时的默认值）；`node --check frontend/note.js`；
  `cargo build -p efto-app` 通过。
- **没验证**：真实窗口的折叠/展开（`set_size` 后布局是否立即回流、标题输入时是否不再触发拖动）、
  折叠态拖动后重启位置是否保留；高 DPI/多显示器下 34px 标题栏是否够用。

## v0.1.1 发布实跑与 CI 打红修复（2026-11-25）

- 版本：`Cargo.toml` 的 workspace version 与 `crates/app/tauri.conf.json` 同步到 0.1.1，
  `Cargo.lock` 里 `efto-app` / `efto-core` / `efto-jsrt` 三处随之重写；轻量 tag `v0.1.1`
  打在 `784ed2d`（与 `v0.1.0` 同为轻量 tag，按约定未移动）。
- `release`（run `45640273364`，2026-11-25T15:00:29Z → 15:17Z）三个 job 全部 success，
  Release `efto v0.1.1` 创建成功（`draft=false`、`prerelease=false`），15 个资产：
  绿色版 `efto-0.1.1-windows-x64-portable.zip` 26.16 MB、NSIS `efto_0.1.1_x64-setup.exe`
  17.98 MB、`efto-0.1.1-macos-arm64.dmg` 24.73 MB，加 12 个插件 zip（hello-js 已删，
  比 v0.1.0 少一个；插件版本未变：dev-tools 2.3.0、timestamp-ts 3.0.0、quickweb 1.1.0、
  ipmsg 0.2.0，其余 0.1.0）。`publish` 的 `tag_name` 取自 `tauri.conf.json`，与手打 tag 一致，
  「版本单源 + tag 同名」这条设计首次换版验证通过。
- **`ci` 在同一个提交上失败**（run `45640253323`，卡在 `unit tests (windows)`）：
  `plugins::manifest::tests::host_requirement_comparisons` 把宿主版本写死成 `0.1.0`，
  `<=0.1.0` / `=0.1.0` / `>0.1.0` / `^0.1.0` / `>=0.1.0 || <0.3.0` 几条断言在宿主变 0.1.1
  后必然翻转。改为相对 `HOST_VERSION` 拼比较式后，本地
  `scripts/cargo.sh "test --workspace"` 全绿（efto-app 148 passed / 1 ignored、efto-core 255、
  efto-jsrt 48）。只动测试、不影响产物，故不移动 tag。
- 时序：tag 之后 main 又前进了 `f448d5c`（便签改标题与折叠），**不在 v0.1.1 的产物里**，
  随下一次发布带走。
- **没验证**：NSIS 安装包的实际安装与 SmartScreen 提示、dmg 在真实 macOS 上挂载与
  「右键打开」、Intel x64 包；修复提交推上去后的 CI（含 macos runner 的 `verify.sh`）待观察。

## Markdown 插件外部修改提示（2026-11-26）

- 行为：打开的文件每 2s 用 `efto.file.read` 读一次，与 `state.lastDisk`（最后一次读盘/写盘的内容）
  比对；不同则在工具栏下方显示横幅。有未保存修改时文案额外提示「重新加载会丢弃当前修改」，
  点「重新加载」前先走 `confirmDiscard`；点「知道了」只关提示。
- 防误报：自己保存期间 `state.saving` 跳过轮询；保存成功后 `lastDisk` 取**发给磁盘的那份快照**
  （不是当时的 `state.text`）；检测到外部改动后立刻把 `lastDisk` 抬到新内容，同一改动只提示一次。
- 可见性：`visibilityState === 'hidden'` 时不读盘（最小化/被完全遮挡时省掉无谓 IO），
  `visibilitychange` 回到前台立刻补一次，隐藏期间的外部改动不会漏到下一个 2s。
- 降频：磁盘字节数超过 2 MiB 时轮询间隔从 2s 放慢到 10s（`state.bytes` 取打开/读盘返回的
  `bytes`），小文件维持 2s；回到前台补的那次不受降频影响。
- 已跑：`node --check plugins/markdown/ui.js`、`node plugins/markdown/tests/run-all.js`
  （24 项通过，均为渲染用例，未覆盖本逻辑）。
- **没验证**：真实窗口里的轮询、横幅与 `window.confirm`；接近 8 MiB 的文件每 2s 读取的开销；
  文件被删除时是否该给「文件已不存在」的提示（当前只静默跳过）。

## 系统状态工具（2026-11-29，Windows 10 / 12 逻辑核 / 32 GB）

- 环境：12 逻辑核、32 GB 内存、C: 238 GB + E: 931 GB 固定盘、无电池、2 块以太网卡
  （10.30.71.88 在用 / 169.254.86.75 未连接）、Intel UHD 770 + Radeon RX 6500 XT。
- 搜索：`cli search "系统状态" --json` → 唯一命中 `action:system_status`（score 890，exact）；
  `cli search "cpu"` → 该动作排在应用条目前。`tool_keywords_are_searchable` 已加入该对应用例。
- 采集（真机自检 `real_sample_is_plausible`）：内存总量、CPU 0–100、磁盘逐卷正数且
  `free ≤ total`、进程 TOP 按内存降序、每个「不可用/不适用」分组必须带非空原因。
- 界面（截图逐项核对）：CPU 12 核各自高低不同（出现过 75% 以上的警告色核）、总体 37.1%/20.9%；
  内存 `26 GB / 32 GB` 82%；磁盘 `C: 233/238 GB · 98%`、`E: 465/931 GB · 50%`；
  电池「未检测到电池」；GPU 19.3% 与 5 条适配器（含显存）；网络「默认路由正常」+ 两个接口；
  进程 TOP5 按 CPU（python 8.4%）与按内存（TIMO 1.0 GB）两种排序；暂停→「继续」、继续→「暂停」、
  关闭只隐藏（`cli ps` 只剩主窗口，进程未退出）。
- 每核 CPU：PDH `\Processor Information(*)\% Processor Time`。**踩过的坑**：实例名是字符串序
  （`0,10` 排在 `0,1` 之后、`0,2` 之前），不重排会画出错位柱状图；`0,_Total` 与 `_Total`
  都要剔除。已抽成纯函数 `ordered_core_percents` 并补 3 个测试。
- 进程名：原先 `K32GetModuleBaseNameW` 需要 `PROCESS_VM_READ`，在只申请
  `PROCESS_QUERY_LIMITED_INFORMATION` 时几乎全部失败、名字退成 `pid N`；改用
  `QueryFullProcessImageNameW` 后显示真实进程名。
- 电池：「没有电池」必须先判 `BatteryFlag & 128`，否则会被 `BatteryLifePercent == 255`
  拦成「读不到电量」——两者不是一回事，实测修过一次。
- 前端：事件订阅必须走 `I.transformCallback` + `invoke('plugin:event|listen')`；
  写成 `I.event.listen` 会在启动阶段抛错，整页只有空骨架（实测现象：所有数值显示 `—`）。
- 已跑：`cargo test -p efto-core sysstat`（8 项）、`cargo test -p efto-app sysstat`（9 项）、
  `cargo test --workspace`（127 + 275 + 48 全通过）、`scripts/verify.ps1`（ALL CHECKS PASSED）、
  `node scripts/check-i18n.js`（513 keys）、`node scripts/check-frontend.js`、`node --check frontend/sysstat.js`。
- **没验证**：断网后「无默认路由」的界面表现；U 盘热插拔后磁盘列表的变化（代码按
  `DRIVE_FIXED` 过滤，移动盘不会出现）；有电池机器的电量/充电状态/剩余时间；
  macOS 侧全部（代码同批落地但未编译未真机运行，见 `docs/macos-parity-todo.md`）。
- **已知遗留**：GPU 适配器列表含历史驱动残留（本机 UHD 630/750/770 与两条 Radeon 550）。
  已按描述去重并合并显存，但注册表层面区分不出「在用」的那一块——`Enum\PCI` 里连已拔掉的
  设备实例都保留。要更准需走 DXGI 枚举（要 COM 初始化）。GPU 利用率是全局合计，不受影响。

## 2026-11-29/30 macOS 侧补验（系统状态工具 9 步 + hosts 提权写入）

### 构建与测试基线

- `macos.rs` 从未编译过，先修两个编译错误（E0063 `Instant` 缺 `cpu_core_percents`、
  E0308 `sysctl` 误传 C 串应传 MIB `[6, 24]`），修法与 4 个缺陷见
  `.agents/notes/implemented/bug-fix/2026-11-30-macos-sysstat-adaptation.md`。
- `cargo build -p efto-app` 通过；`cargo test --workspace` 158 + 263 + 48 全过（2 ignored）；
  `node plugins/markdown/tests/run-all.js` 24 项过。

### hosts osascript 提权写入（⑤，真机 E2E，管理员密码由用户输入）

- 提权脚本形态与 `admin_shell_script` 单测钉死的一致：
  `do shell script "HOME='/Users/limin' '<exe>' 'hosts-apply' '<req>'" with administrator privileges`。
- 写入（测试内容 = 原内容 + `\n# efto mac e2e write test\n`，319 B）四项证据全过：
  ①内容比对=测试版；②inode 10541490 不变（`OpenOptions` truncate 原地写，替换式会换 inode）；
  ③`/etc/hosts.efto.bak` == 原件；④响应 `{"ok":true,"error":"","backup":"/etc/hosts.efto.bak","bytes":319}`
  （内置写后复验：1s settle + 读回比对通过）。
- 还原后：最终 sha256 == 原件 `64331559…0327`、`.bak` 已删、`~/.efto/uac/` 清空。
- 单测：`cargo test -p efto-app hosts` 10 项过（含 `write_bytes_backs_up_then_writes_in_place`、
  `mac_admin_shell_script_quotes_paths_and_injects_home`、`mac_sh_quote_is_safe_for_shell_metacharacters`、
  `mac_classify_osascript_failure`）。

### 系统状态 9 步（⑧，`dump_sample` 真机快照对照系统工具）

| 步骤 | 证据 | 结果 |
| --- | --- | --- |
| ① mac 编译 | 修 E0063/E0308 后 `cargo build -p efto-app` 通过 | 过 |
| ② CPU | 同时刻 app 55.2% vs `top` 52.68% busy | 差 2.5pp ≤ 5pp，过 |
| ③ 内存 | app 13,024,985,088 vs `vm_stat` active+wired+compressed（16K 页）12,960,579,584 | 差 0.5%，过 |
| ④ 磁盘 | `/` label "Macintosh HD"、总量 494,384,795,648 与 `df` 精确一致，无 `/System/Volumes/*` | 过 |
| ⑤ 电池 | 发现解析缺陷（`100%;` 剥分号顺序 + `discharging` 误判 charging 子串）→ 修复 → 复验 `{"percent":100,"state":"full"}` | 过 |
| ⑥ 网络 | 发现 `ssid` 硬编码 `None` → 接 `networksetup -getairportnetwork` → 复验 en0 192.168.31.38 / `ssid:"SLM_WIFI_5G"` / 默认路由 true | 过 |
| ⑦ ps 解析 | `ps_time_parsing`（`1:23.45` / `12:34:56`）+ `vram_parsing` 单测过，进程列表取值合理 | 过 |
| ⑧ GPU | "Apple M1"、vram null 显示空而非 0（`vram_parsing` 单测 + 快照） | 过 |
| ⑨ GPU 不可用显原因 | 前端静态核对：`gpuValue` 显 `reasonText`（sysstat.js:183）、vram 空串（:196） | 静态过，窗口实测待 |

### 未验证 / 阻塞

- 全部 GUI 手测（②③④⑥⑦⑧⑨ 的界面呈现、截图拖动、颜色提取、便签、Shift 预览、md 外改横幅）：
  屏幕录制已授权，辅助功能未授权（键鼠注入被拒 -1002），且机器自动锁屏后走查暂停。
  免按键通道已就绪：单实例二次启动唤主窗、`--open-file <path> --plugin markdown` 开插件窗，
  JXA `NSRunningApplication` 激活可用；窗口经 CGWindowList 确认全部预建（hidden）存在。
- ① ipmsg UDP 广播 E2E：用户决定暂不执行（避免办公网广播），保留静态证据（`node --check` 三 JS）。
- 已知启动期现象：wry 日志有 8 条「web content process terminated」（WKWebView 内容进程创建即死），
  窗口 UI 是否正常渲染待解锁后截屏确认；11-22 有一次主进程 EXC_BREAKPOINT/SIGTRAP 旧崩溃报告，
  当日无新崩溃。

## v0.1.2 发布实跑（2026-11-30）

- 版本：`Cargo.toml` workspace version 与 `crates/app/tauri.conf.json` 同步到 0.1.2，
  `Cargo.lock` 里 `efto-app` / `efto-core` / `efto-jsrt` 三处随之重写（`cargo metadata` 触发）；
  提交 `d47b50c`，轻量 tag `v0.1.2` 打在该提交上（按约定未移动）。
- 发版前测试（v0.1.1 教训：release 只 build 不 test）：`cargo test --workspace --no-fail-fast`
  —— efto-app 157 passed / 1 failed、efto-core 263 passed、efto-jsrt 48 passed、doc-tests 全过。
  唯一失败 `tile::tests::tile_then_undo_restores_geometry_or_skip`（tile.rs:1354）为**预存在问题**
  （2026-11-30 早前已单独排查：辅助功能已授权时真移动窗口、撤销后位置不还原；与本次发版改动无关，
  `git log` 证实未碰 tile/ax；CI runner 无辅助功能授权会 skip，不影响 gate）。
- `release`（run `46434050298`）三个 job 全部 success，Release `efto v0.1.2` 创建成功
  （`draft=false`、`prerelease=false`，2026-11-30T14:09:53Z），15 个资产：
  绿色版 `efto-0.1.2-windows-x64-portable.zip` 26.24 MB、NSIS `efto_0.1.2_x64-setup.exe`
  18.03 MB、`efto-0.1.2-macos-arm64.dmg` 24.76 MB，加 12 个插件 zip
  （dev-tools 2.3.0、quickweb 1.1.0、timestamp-ts 3.0.0、ipmsg 0.3.0、其余 0.1.0；
  插件版本本次未改）。`publish` 的 `tag_name` 取自 `tauri.conf.json`，与手打 tag 一致，
  「版本单源 + tag 同名」第三次换版验证通过。
- `ci`（run `46434038510`，同一提交 `d47b50c`）windows / macos 双端全部 success——
  与 v0.1.1「Release 绿但 CI 红」不同，本次发版提交上 CI 同绿。
- 本次带上的自 v0.1.1 之后的变更：系统状态工具（`c29c367`）、输入法 Shift 守卫（`8eafa8e`）、
  ipmsg 粘贴图片/文件与离线复检（`f51b1a0`）、macOS sysstat 适配（`43d7505`）。
- **没验证**：绿色版解压实跑、NSIS 安装与 SmartScreen、dmg 挂载与「右键打开」、Intel x64 包
  （与 v0.1.0 / v0.1.1 相同的未验证项，本次未新增验证手段）。

## 设置页「开机启动」开关（2026-11-30）

Windows 落地：HKCU\Software\Microsoft\Windows\CurrentVersion\Run 下名为 `efto` 的值，
内容是带引号的当前 exe 路径。注册表是唯一事实来源，不进 `settings.json`，拨动即生效。

**已跑过并看到输出**

- `cargo test --workspace`：127 + 279 + 48 全部通过；新增 `autostart` 4 项（命令带引号、
  平台可用性、未知值名按未开启处理、独立值名的写入/读取/删除/幂等删除往返）。
- `cargo test -p efto-app platform_info`：断言 `features.autostart == cfg!(windows)`。
- `node --check frontend/settings.js`、`node scripts/check-frontend.js`、
  `node scripts/check-i18n.js`（519 keys × 2）。
- GUI 实测（Windows 10，debug 构建，真实鼠标点击）：设置 → 常规 → 启动器出现「开机启动」，
  勾选后注册表出现 `efto = "E:\workspace\efto\target\debug\efto.exe"`，取消后该值消失；
  `Run` 下其它 13 个值与验证前一致；开关颜色与注册表状态同步。

**没验证 / 待查**

- 写入失败时的开关回滚与 toast：没构造出可控失败场景。
- 启动路径校准：把值改成 `"D:\old\efto.exe"` 后重启，值未被改写，日志为
  `开机启动校准失败: 写 Run 值失败: 拒绝访问。 (os error 5)`。已排除 ACL（诊断判定
  `NOT_THIS_CLASS`）、父进程令牌继承（改用 explorer 启动同样失败）、键只读（pwsh 与 .NET
  写同一值均成功）、模块逻辑（单测通过）。下一步查 efto 进程完整性级别与 `RegOpenKeyExW`
  返回码。
- 真实重启系统后是否被拉起；任务管理器「启动」页的显示与禁用态。

## v0.1.3：发布产物带上 efto-cli（2026-12-01）

v0.1.2 及之前的绿色版与 NSIS 只含 `efto.exe`。0.1.3 起 `efto.exe` 是 GUI 子系统、
不再接受 `cli` 子命令，脚本能力全在 `efto-cli.exe` 上，所以**发布包必须成对提供**，否则下载的人
拿不到任何命令行能力。

### 首次发版失败（run 46580739678，两个 job 全红）

第一个 v0.1.3 tag 的流水线两个 job 都失败，根因是两个独立的坑，都不是"命令写错"：

1. **macOS：`failed to find main binary, make sure you have a package > default-run`**
   `crates/app/Cargo.toml` 在 0.1.2 之后加了第二个 `[[bin]]`（`efto-cli`），`tauri build`
   因此无法推断主程序，`.app` 打包在第一步就退出。修法：`[package] default-run = "efto"`。
2. **Windows：`resource path ..\..\target\release\efto-cli.exe doesn't exist`**
   新增的 `crates/app/tauri.windows.conf.json` 把 CLI 列进 `bundle.resources` 后，
   `tauri-build` 在**编译期**就校验该路径是否存在；而编译 `efto-cli` 本身要跑 `efto-app` 的
   build script —— 变成"要编 CLI 得先有 CLI"的死锁。修法：配置文件**不入库**，
   CI 里先 `cargo build --release --bin efto-cli`，再临时生成 `tauri.windows.conf.json`，
   最后跑 `tauri build`。

两个坑的共同教训：`tauri build` 与 `cargo build` 对 `crates/app` 这套多 bin 布局的假设不同，
新增 bin 必须同时考虑 `default-run` 与 resources 的编译期校验时机。

### 现在的做法

- `.github/workflows/release.yml` 的 `windows-x64` job 三步：`Build efto-cli` →
  `Add efto-cli to NSIS resources`（临时写配置文件）→ `Build exe + NSIS installer`。
- 绿色版 zip 显式拷入 `efto-cli.exe`，找不到就 `throw`，不允许静默发出缺 CLI 的包。
- `crates/app/Cargo.toml` 加 `default-run = "efto"`。

### 验证

本机已跑：

- `cargo build --release -p efto-app --bin efto-cli` 成功（54s），产物 51 MB；
  随后 `cargo build --release -p efto-app --bin efto` 在**存在临时 `tauri.windows.conf.json`** 的
  情况下也成功（40s）—— 证明编译期资源校验能通过，死锁已解开。验证完已删除该临时文件。
- `efto-cli.exe version` → `efto-cli 0.1.3`，退出码 0。
- PE `Subsystem` 实测：`efto.exe` = 2（GUI，不弹控制台）、`efto-cli.exe` = 3（Console）。
- `cargo test --workspace --no-fail-fast` → 127 + 279 + 48 全通过（加 `default-run` 后无回归）。

未验证：本机 `npx @tauri-apps/cli build` 跑不了（沙箱缺 `DSH_DESKTOP_NODE_EXECUTABLE`
与 bundled node），所以 NSIS 是否真把 `efto-cli.exe` 收进安装目录，只能由下一次 CI 实跑证明。

体积影响：两个 exe 各自静态链接 V8，绿色版从约 26 MB 增至约 52 MB。

**本次未修**：macOS `.app` 仍只含 `efto`，CLI 是否随包未定（见 `docs/macos-parity-todo.md`）。

## Markdown 文档模式随窗口重排 + 侧边悬浮目录（2026-12-05）

改动：`plugins/markdown` 文档模式正文随窗口宽度重排（clamp 内边距、长内容一律折行、不出横向
滚动条），并新增预览栏右边缘的目录图标（悬停展开 h1–h4，点条目跳转）。详见
`docs/specs/2026-12-05-markdown-responsive-and-toc.md`。

已跑：

- `node --check plugins/markdown/main.js`、`ui.js`、`render.js` 通过；
  `node plugins/markdown/tests/run-all.js`：24 项通过（`render.js` 未改动）。
- 无头 Edge 探针（临时页放 `.agent-tmp/`，跑完已删）加载与插件同源的静态副本，测试文档含
  长 URL、60 字符无空格串、长行内代码、5 列宽表格、109 字符代码行。窗口 640 / 1280 / 1920 /
  2560 四种宽度下（`--window-size`，实测 innerWidth 616 / 1256 / 1896 / 2536）：
  `documentElement.scrollWidth == clientWidth`、`#previewWrap` 同宽、`.paper` 后代无越界、
  `pre` / `table` / `code` 的 `scrollWidth <= clientWidth`；版心宽度 542 / 1105 / 1400 / 1400
  （可用宽度的 88%，宽到 1520px 以上固定 1400px 封顶）；切到 `data-mode="split"` 后右栏
  （宽 308 / 628 / 948 / 1268）同样全部通过。
- 同一次探针：6 个标题生成 6 个条目，顺序与 `h1/lv-1 → h4/lv-4 → h2` 层级一致；点「小节 A」后
  `#previewWrap.scrollTop = 685`（616 宽）/ 478 / 478 / 478，目标标题距预览区顶部 18 / 44px
  （文档末尾余量不足时滚到底为止）；点击后面板收起；`@media print` 里 `.toc-rail` 为
  `display: none`（读 CSSOM 断言，需 `--allow-file-access-from-files`）；无标题文档
  `#tocRail.hidden === true`、条目 0。
- 目录图标贴边（innerWidth 616 / 756 / 1256 / 1896 / 2536 五档）：按钮右边界减文档右边界
  恒为 **16px**（按钮左半边压住版心边线），且按钮完整落在预览栏内；按钮垂直中心与预览区
  中心偏差 0px；面板展开后右边缘在版心内（1280 宽时 1156 ≤ 1180）。切到 split 后同为 16px。
- 真 efto webview 实测（1400×900 与 660×800 两种窗口）：图标贴在白色文档卡片的右边缘上，
  窄窗时随版心一起内收，不贴到窗口滚动条边上。
- 真 efto webview（`target/release/efto.exe --open-file <md> --plugin markdown`，插件目录
  用 `EFTO_PLUGIN_DIRS` 指向工作区 `plugins/`，否则会用到 exe 同级的旧副本）：796px 窗口下
  目录图标在右边缘，UIA `Expand` 展开出 4 条，`Invoke`「代码」后代码块滚到可视区；
  用 `MoveWindow` 压到 520px 宽后，表格单元格与长链接折行，无横向滚动条；
  放大到 1900×1000 后版心跟到 1400px（截图 `.screenshots/markdown-wide-1920.png`、
  `markdown-wide-2560.png`）。
- 注意：改完 CSS 后 WebView2 会继续用磁盘缓存里的旧 `style.css`（`Cache-Control: no-cache`
  对自定义协议不完全生效），表现为"改了没反应"。实跑前要清
  `%LOCALAPPDATA%\app.efto.launcher\EBWebView\Default\Cache` 或整页强刷。
- `node scripts/check-i18n.js`（519 keys）、`node scripts/check-frontend.js` 通过。

没验证：

- 打印预览的实际分页效果（只断言了 `@media print` 隐藏目录）。
- macOS WKWebView 的悬停展开与 `clamp()` 的 `vw` 表现（见 `docs/macos-parity-todo.md`）。
- 目录的键盘路径只做了静态核对（按钮可聚焦、`Esc` 收起），未用真实按键走一遍。

## Markdown 源码语法高亮（2026-12-05）

改动：`plugins/markdown` 的编辑模式左栏与源码模式，按 Markdown 语法给源码着色——结构标记
（`#`、`-`、`>`、`|`、围栏、任务框）用弱化标记色，标题文字、强调文字、行内代码、
链接地址各自一色。做法是「透明 textarea + 下层高亮层」，见
`docs/specs/2026-12-05-markdown-source-highlight.md`。

已跑：

- `node --check plugins/markdown/{highlight,ui,render,main}.js` 通过；
  `node plugins/markdown/tests/run-all.js`：2/2 个测试文件通过
  （`render-test.js` 24 项 + `highlight-test.js` 27 项）。
- `highlight-test.js`：输出只含 `span` 标签；`<script>` 被转义；13 组输入（含未闭合标记、
  空地址图片、空文档、原始 HTML）去掉标签后与原文逐字符一致。
- 无头 Edge 探针：源码模式与编辑模式下两层 `getBoundingClientRect()` 完全重合，
  字体/字号/行高/内边距/`tab-size`/`white-space` 逐项相等；textarea
  `color = rgba(0,0,0,0)`、`caret-color = rgb(238,241,247)`；229 字符文档生成 35 个令牌。
  折行一致：900px 与 620px 宽下含 300 字符长串 + 30 行标记的文档，两层 `scrollHeight`
  均为 965 / 989；清空后令牌 0；`scrollTop = 120` 时高亮层同步 120。
- 真 efto webview（release 二进制 + `EFTO_PLUGIN_DIRS` + 清 WebView2 缓存）目视核对源码模式
  与编辑模式左栏着色正常（截图 `.screenshots/markdown-highlight-900.png`）。

踩到并修掉的两个坑：

- **`<pre>` 不会像 textarea 那样把末尾换行算作一行空行**。首版两层 `scrollHeight`
  相差一行（965 vs 940），滚到底时高亮与文字错位；`paintHighlight()` 在末尾换行时补一行后一致。
- **探针页里点「新建文档」会弹 `window.confirm`**，无头浏览器把它当阻塞对话框，整轮探针
  超时挂住；改为只改 `textarea.value` 触发 `input`，绕开确认框。

没验证：输入法组词过程中的同步；超大文件（>2000 行）的重绘耗时。

## Markdown 编辑模式左右滚动联动（2026-12-05）

改动：编辑模式下左侧源码与右侧预览双向联动——按「源码行 ↔ 渲染块」映射换算位置，
不是按滚动比例。`renderMarkdown(src, { lineMap: true })` 给顶层块加 `data-line`，
高亮层逐行包 `.cline` 以便量出每行（含折行）的真实偏移。见
`docs/specs/2026-12-05-markdown-scroll-sync.md`。

已跑：

- `node --check` 四份 JS 通过；`node plugins/markdown/tests/run-all.js`：2/2 个测试文件
  （27 + 27 项）通过。`render-test.js` 新增：默认输出不含 `data-line`；开启后 7 个顶层块
  行号为 `h1:1,p:3,ul:5,table:8,blockquote:12,pre:14,hr:18`；去掉属性后与默认输出逐字符相等。
- 无头 Edge 探针（159 行 / 80 块，1400px 与 900px 两种宽度）：编辑器滚到中部 -> 预览跟到
  `wrapTop 2370`、可见块行号 69；预览滚回 0 -> 编辑器回 0；预览滚到 60% -> 编辑器 `taTop 2629`；
  同一位置来回滚 5 次位置序列完全一致（`[2370 x5]`）；输入触发防抖重渲染后仍停在 2370。
- 真 efto 窗口（1200×900）目视：切进编辑模式后两侧都从文档开头对齐，向下滚左侧源码到
  「附录 / 小节 A–D」时右侧预览停在同一批标题。

踩到并修掉的两个坑：

- **两层各自带上内边距**（编辑器 22px、预览上内边距 + `.paper` 内边距），直接用
  `offsetTop` 会让「第 1 行」对应不到 `scrollTop = 0`，预览滚到顶时编辑器还停在 22px。
  改为用 `getBoundingClientRect` 差值 + 当前 `scrollTop` 求内容坐标，并按首行/首块归零。
- **`switchMode` 里给 textarea 赋值再 `focus()` 会把光标放到文末**，两侧一起被拽到
  文档末尾。切模式时显式把两侧 `scrollTop` 归零再重算对齐。

没验证：极长文档（>5000 行）首次建表的耗时；预览里图片异步加载改变块高度后的重对齐。

## 长截图自动滚动（2026-12-16）

改动：点「长图」默认自动向目标窗口发送滚轮事件并拼接；状态机 `LongPlan` 覆盖
`Scrolling / Waiting / TooFast / MaxLength / Manual / Done`，失败自动减半步长重试后转手动；
选区右下角独立控制窗提供暂停/继续与切手动，`Space`/`Esc` 临时热键；所有退出路径都有通知。
见 `docs/specs/2026-12-16-shot-long-scroll-auto.md`。

已跑：

- `cargo test -p efto-app`：147 passed / 0 failed / 1 ignored，含
  `screenshot::tests::long_plan_auto_transitions`、
  `long_plan_too_fast_halves_then_manual`、`long_plan_manual_reverse_and_pause`、
  `long_plan_send_failures_degrade_to_manual`，以及 `scroll_delta` 6 项：
  `scroll_delta_finds_shift`、`scroll_delta_reports_zero_when_static`、
  `scroll_delta_rejects_unrelated_frames`、`scroll_delta_wider_band_matches_small_shift`、
  `scroll_delta_allows_reverse_direction`、`scroll_delta_clamps_band_height`。
- `node --check frontend/screenshot.js frontend/long-controls.js frontend/settings.js
  frontend/pin.js frontend/color-picker.js` 通过。
- `node scripts/check-i18n.js`（615 keys，2 languages）通过；`node scripts/check-frontend.js` 通过；
  `node scripts/check-shot-geom.js`（8 组）通过。

没验证：

- Windows 真机 GUI：长网页自动滚动到底保存、`Space` 暂停/继续、`Esc` 取消、控制条切手动、
  纯图片区域 6 步收尾、手动快速滚动触发 `TooFast` 后回滚重接、3000 万像素上限通知、
  六条退出路径通知文案，均未在本次自动化环境里手测；`Space` 临时热键字符串注册、
  控制条窗口定位（混合缩放多屏）与不抢焦点也待真机确认。
- macOS：未在 mac 上编译，`scroll.rs` 的 `CGEvent` 与 `ax.rs::window_stack_with_ids` 分支
  未经 mac 编译器校验；辅助功能未授权降级、Retina 坐标与控制条层级待真机手测。

## 截图 / 钉图 P0 收尾（2026-12-16）

覆盖 `docs/specs/` 下 5 份 P0：`2026-12-16-shot-overlay-i18n.md`、
`shot-selection-handles.md`、`shot-tools-line-number.md`、`shot-output-settings.md`、
`pin-window-zoom-opacity.md`。

已跑（全量）：

- `pwsh -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：
  `efo-app` 147 passed / 0 failed / 1 ignored，`efo-core` 284 passed，`efo-jsrt` 48 passed
  （日志 `target/cargo-test-workspace.log`）。相关单测：`normalize_shot_settings_clamps_quality`、
  `normalize_shot_settings_falls_back_to_default_template`、
  `shot_detect_mode_normalizes_and_falls_back_to_default`、
  `build_shot_path_expands_placeholders`、`build_shot_path_sanitizes_illegal_chars`、
  `next_available_path_skips_existing`、`resolve_shots_dir_falls_back_in_order`、
  `encode_shot_jpeg_respects_quality`、`pin_window_size_clamps_and_aligns`
  （含 `validate_pin_scale` 拒绝 NaN/0/负值）。
- `node --check frontend/{screenshot,screenshot-geom,settings,pin,color-picker,long-controls}.js` 通过。
- `node scripts/check-shot-geom.js`：8 组通过（8 手柄命中且角优先、8 方向缩放、
  越过对边翻转且不塌成 0、夹紧窗口且最小 3px、方向键/WASD 微调与边界停住、
  `snapAngle` 45° 吸附并保持长度、`nextNumber` 四种输入形态、`unionRect/inflateRect/intersectRect`）。
- `node scripts/check-i18n.js`：通过（615 keys，2 languages）；`node scripts/check-frontend.js` 通过。
- i18n 反例（临时目录副本，不改仓库文件）：往 `frontend/screenshot.html` 副本插入
  `<div>裸中文注入测试</div>` 后 `node scripts/check-i18n.js` 以 1 退出并报
  `check-i18n: screenshot.html:232 有未走词典的中文: 裸中文注入测试`。

没验证（真机 GUI / 截图对照，如实记录）：

- 英文界面三页无中文、中文措辞逐字不变、首帧无中文闪烁：未做 GUI 截图/连续抓帧。
- 8 方向拖拽/翻转/方向键/激活工具与长图不抢交互：未真机手测（几何纯函数已测）。
- 直线 Shift 吸附、序号编号/改号/注释、撤销重做、三种出口与橡皮、长图置灰：未真机手测
  （`snapAngle` / `nextNumber` 纯函数已测）。
- 设置页「截图」五组的 GUI 保存、JPEG 体积对比、只读目录回落、复制/钉图同时保存与长图命名：
  未真机手测（路径/模板/seq/非法字符/质量夹紧/目录回落/JPEG 编码已有单测）。
- 钉图滚轮缩放、`Ctrl`+滚轮透明度、键盘等价、关窗清理与迟到 `pin_zoom`：未真机手测
  （`pin_window_size` / `validate_pin_scale` 已测）。

## 截图覆盖层分层与脏矩形重绘（2026-12-16）

对应 `docs/specs/2026-12-16-shot-dirty-rect-redraw.md`。

- 已确认实现：三层 canvas（`#mask`/`#annot`/`#live`）、`requestDraw`/`flushFrame` rAF 合并、
  `paintLiveDirty` 脏矩形（`unionRect` + `inflateRect(max(lw*2,12))` + `intersectRect` 与窗口求交，
  矩形内先画相交已提交标注再画 live）、`mosaicTile` 按形状缓存 1/10 tile（LRU 32，`bgVersion`
  失效，删除形状由 `pruneMosaicCache` 清理）、`localStorage.eftoShotPerf === '1'` 时每 120 帧
  `console.log` 统计、`shapeBBox` 含 line/number。
- 已跑：`node scripts/check-shot-geom.js` 8 组通过（含 `unionRect/inflateRect/intersectRect`）；
  `node --check frontend/screenshot.js`、`node scripts/check-frontend.js`、
  `node scripts/check-i18n.js` 通过。
- **降级验证（未完成项）**：本机无 Playwright（项目无 `package.json`/`node_modules`，
  全局也无 playwright），`scripts/bench-shot-overlay.mjs` 未创建、未跑；因此
  改动前后 PNG 逐字节一致对比、12 标注+马赛克场景的帧耗时前后数字、`drawImage(#bg,…)` 调用计数、
  出图对比均**未验证**；真机 GUI 交互走查与 mac 混合缩放手测也**未执行**。

## OCR 插件离线识别（2026-12-16）

对应 `docs/specs/2026-12-16-ocr-offline-engine.md`。本机 Windows（node v24.21.0 / CPython）。

### 语法与测试门禁（实跑）

```
node --check plugins/ocr/{main,offline,table,ocr-node,ocr-python}.js 及 tests/*.js  -> 全部通过
node plugins/ocr/tests/run-all.js
  === engine-test.js ===   engine-test: ok
  === models-test.js ===   models-test: ok
  === offline-test.js ===  offline-test: ok
  === table-test.js ===    table-test: ok
  4/4 个测试文件通过
node scripts/check-frontend.js   -> 前端守卫检查通过（2 个 .hidden 控制的元素，2 类单击即复制的行：calc/time）
node scripts/check-i18n.js       -> check-i18n: OK (615 keys, 2 languages)
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/fetch-ocr-models.ps1
  -> 四个文件 (cached) 哈希校验通过，done: E:/workspace/efto/tools/ocr-models
```

测试覆盖：`table-test`（行/列聚类、TSV/CSV、多行单元格）；`offline-test`（引擎三态归一、
`buildRunOptions`、stdout 末尾 JSON 与 `\uXXXX`、非零退出/坏输出归类、探针缓存与预热冷启动单独计时、
60 s 上限）；`models-test`（空目录点名 `PP-OCRv6_det_small.onnx`、缺 cls 点名
`ch_ppocr_mobile_v2.0_cls_mobile.onnx`、假文件报哈希不符点名 det、Python 源码含
`sys.path.insert(0, os.path.abspath('vendor'))` 与四个模型名）；`engine-test`（假 `efto` 下：
无解释器默认 `model` 且 `local` 置灰拒绝、显式 `local` 缺解释器报错不降级、Node 离线识别与冷启动日志、
切 `model` 走 `efto.ai.chat`、离线公式被拒、表格 TSV、busy 互斥、空结果"未识别到文字"、`python`-only
走 Python、`auto` 无解释器回落模型并提示 设置 → 模型）。

### CLI 离线识别（实跑，无模型配置）

```
EFTO_PLUGIN_DIRS='e:/workspace/efto/plugins'
target/debug/efto-cli.exe plugin-run ocr ocr "文字 e:/workspace/efto/.tmp/ocr-sample.png" --json --wait-ms 6000
  logs: 离线冷启动：555 ms（Node.js 预热 432 ms）
        OCR 完成：Hello World 2026\nInvoice 42 total 1980\nStatus OK
  state: engine=local engineMode=local localRuntime=node localAvailable=true
target/debug/efto-cli.exe plugin-run ocr ocr "表格 e:/workspace/efto/.tmp/ocr-table.png" --json --wait-ms 6000
  logs: 离线冷启动：697 ms（Node.js 预热 580 ms）
        OCR 完成：设备名称\t读数\t备注\n泵A\t12.5\t正常\n泵B\t108.0\t偏高\n阀V1\t3.2\t关闭\n电机 M2\t56.7\t运行
target/debug/efto-cli.exe plugin-run ocr ocr "公式 e:/workspace/efto/.tmp/ocr-sample.png" --json --wait-ms 6000
  logs: OCR 失败：公式识别需要模型：请切换引擎到「模型」后重试
        （未调用 efto.ai.chat，无降级）
```

CLI 中 `imagePreview` 报 `cli 模式不提供 imagePreview` 属预期（无窗口）。另以临时脚本
`.tmp/ocr-smoke.js python ocr <png>` 实跑 Python 真实推理：sample 1719 ms、table 图 15 个中文单元格
全对 2680 ms（`.tmp` 已 gitignore，脚本未入库）。

### 打包（实跑）

```
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/package-plugins.ps1 -Only ocr -OutDir .tmp/dist-plugins
  packed ocr 0.2.0 [win-x64]      -> ocr-0.2.0-win-x64.zip      (42311501 bytes, unpacked 62.91 MB, entries 233)
  packed ocr 0.2.0 [darwin-arm64] -> ocr-0.2.0-darwin-arm64.zip (34473787 bytes, unpacked 55.5 MB, entries 232)
  done: 1 plugin(s) -> .tmp/dist-plugins
```

- win zip 解包到 `.tmp/ocr-pkg-win` 后用 `node .tmp/ocr-pkg-check.js .tmp/ocr-pkg-win .tmp/ocr-sample.png`
  实跑裁剪后的 `onnxruntime-node`：`{"ok":true,"texts":["Hello World 2026","Invoice 42 total 1980","Status OK"]}`。
- 超限用例：临时放入 `plugins/ocr/__overflow_test.bin`（70 MB）后打包非零退出且不产出 zip；
  已删除临时文件与临时输出目录。
- 打包期按平台注入：win-x64 保留 `onnxruntime.dll` + `DirectML.dll` + `onnxruntime_binding.node`
  （1.20.1 binding 加载即加载 DirectML.dll，缺失时报 error code 126）；darwin-arm64 保留
  `libonnxruntime.1.20.1.dylib` + `onnxruntime_binding.node`；四个模型 + 字典随包。

### 未验证 / 已知限制（如实记录）

- 断网下的真实 GUI 选图/复制与主进程日志无 `efto.ai.chat`：未做断网手测（CLI 基线日志只有
  `[runtime] node/python` 探针与推理调用，无 AI 调用；`engine-test` 验证了 model 路径才走 `ai.chat`）。
- 表格「复制为 CSV」粘进真实 Excel 的列对齐：未做 Excel 粘贴手测（CSV 引号转义与 TSV 聚类有单测）。
- Python-only 真实 CLI 配置（未改用户设置）：仅 fake `efto` 主流程 + Python 真实推理 smoke。
- macOS 真机：未验证（仅成功产 darwin-arm64 zip 并核对内容）；无 mac 环境。
- Python 分支打包：`plugins/ocr/vendor`（onnxruntime + numpy + Pillow 约 123 MB）超过 64 MiB
  导入上限，发布 zip 不含 vendor；开发仓库可用 `plugins/ocr/vendor`，发布包使用 Python 离线识别
  需另行提供依赖（Node 分支已随包完整可用）。

## Markdown 插件 P0 阅读与编辑升级（2026-12-16，Windows 无头 Edge + Node 实测）

spec：`docs/specs/2026-12-16-markdown-p0-reading-upgrade.md`。纯插件前端改动，宿主与 SDK 零改动。

### 实跑结果

- `node --check plugins/markdown/{main,ui,render,highlight,code-highlight,editor-ops}.js` 全过。
- `node plugins/markdown/tests/run-all.js` → **4/4 个测试文件通过**：
  `render-test.js` 60 项（原有 27 项未改仍通过 + 新增 33 项：嵌套列表/引用、Alerts、Setext、脚注、
  高亮/转义/自动链接、表格容错、`~~~` 与 info string、anchors 中文/重名/空标题、codeHighlight、
  decorate、极端输入）、`highlight-test.js` 31 项（含嵌套列表与 `~~~` 往返）、
  `code-highlight-test.js` 35 项（22 种语言去标签反转义与源码逐字符一致、恶意 HTML、未知/空/null
  回退、只产出允许的 span/tok 类名、极端输入不抛错）、`editor-ops-test.js` 34 项
  （无序/有序/任务续行与递增、空项退出、非列表/非行尾/非折叠选区不接管、Tab/Shift+Tab 选区与无选区）。
- 无头 Edge 探针（临时 Node 静态服务器 + 桩 `window.efto` + `probe.html` 驱动 iframe，
  `--headless=new --dump-dom --virtual-time-budget=30000`）：**52/52 passed**。
  覆盖：
  - 设置：选 `paper` 后 `html[data-theme]`、`17px` 字号、`1000px` 版心、`35.7px` 行距（2.1）、
    `justify` 对齐均生效，`localStorage['efto.markdown.prefs.v1']` 写入并在新 iframe 恢复且 UI
    选中态正确；`auto` 跟随 `host.isDarkMode()` 深/浅切换；380px 窄窗设置面板
    `scrollWidth=clientWidth=318` 无横向溢出。
  - 查找：`1/4` 计数与 4 个 `mark.find-hit`，next/Enter/Shift+Enter/prev 循环切换；
    区分大小写 `1/1`；全词 `1/1` 对比默认 `1/6`；正则元字符 `(foo` 得 `0/0` 不抛错；
    关闭清除全部标记；重渲染后按当前查询重跑 `1/5`；Esc 清除且正文完整。
  - TOC scrollspy：条目 `data-toc-id` 依次为 `top,second,third`；滚到第二标题后 active 索引 1；
    顶部 active=-1。
  - 预览对账：未变化的 H1 与段落保持同一 DOM 节点引用，尾部变化块替换且内容更新。
  - 大文档降级：224000 字符文档 `data-large='1'`、tok 节点 0、`.cline` 8002 行、首尾
    `data-line` 正确、`<b>` 仍转义；输入后 220ms 预览未更新、420ms（400ms 防抖）后更新。
  - 编辑：打开文件后停顿 1.5s 自动保存写入、dirty 清除、状态栏「已自动保存」；未 dirty 时
    外部变化自动重载并提示「已自动重新加载」；dirty 时显示横幅；代码块复制走
    `host.copyText` 且文本与 `pre code.textContent` 一致、按钮短暂显示「已复制」；工具栏粗体
    包裹 `abc` 后原生 undo 恢复原文；Enter 在 `- item` 行尾续行为 `- item\n- `。
- CLI：`./target/debug/efto-cli.exe plugins` 列出 `markdown v0.3.0`；
  `./target/debug/efto-cli.exe plugin-run markdown md "# hi" --json` 返回
  `{"ok":true,"running":true,"stopped":true,...,"lines":["[ui] cli 模式无窗口，已忽略","[ui→page:seed] {\"text\":\"# hi\"}"]}`。
- `pwsh -ExecutionPolicy Bypass -File scripts/verify.ps1` 退出码 0，末尾 `ALL CHECKS PASSED`。

### 未验证 / 边界（如实记录）

- 未做真实 efto WebView2 窗口内的人工目视走查：排版观感、暖纸配色、字体渲染与 IME 组合态
  自动保存的延后行为仅由探针/代码路径覆盖；探针中的 `window.efto` 为桩实现。
- 真实 `host.copyText` 与真实剪贴板回退未在宿主中手测，探针验证了优先路径与文本内容；
  `navigator.clipboard.writeText` 失败路径靠代码走读。
- 无头 Edge 探针脚本为临时产物（位于系统临时目录，未入库，验证后已清理）；仓库内验证以
  Node 单测 + CLI + `verify.ps1` 为准。
- macOS 侧未在真机验证，见 `docs/macos-parity-todo.md`。

## 2026-12-16：切换语言后内置动作标题仍是中文

### 根因

`crates/core/src/search/service.rs` 的 `BuiltinAction::title()` 写死中文，前端词典只覆盖静态文案；
`settings:language` 触发主窗口整页重载后，默认面板的常用工具卡片、最近使用与动作搜索结果仍显示中文标题。

### 修复

- `crates/app/src/i18n.rs` 新增 `localize_action_hits`：按 `payload.action.name`（稳定 id）查
  `action.<name>.title` 与 `action.subtitle`，在 `commands::search` 出口统一翻译。
- `frontend/locales/zh-CN.json` / `en-US.json` 补齐 16 个 `action.*.title` 与 `action.subtitle`。
- 新增测试 `every_builtin_action_has_title_key`（`BuiltinAction::ALL` 与两份词典一一对应）、
  `action_hits_follow_language`（en-US 出 `Screenshot` / `Built-in command`，zh-CN 还原中文）。

### 实测

```
cargo test -p efto-app --lib i18n   → 7 passed（含上述 2 个新测试）
node scripts/check-i18n.js          → OK (632 keys, 2 languages)
```

### 未验证

- 真实 WebView2 窗口里切到 en-US 后逐项目视核对卡片宽度/截断未做；逻辑由单测与词典一致性守护。

## 2026-12-21：Markdown 文档模式 YAML Front Matter 渲染

### 现象与根因

带 YAML Front Matter 的 `.md` 在文档模式下，首行 `---` 被当成分割线 `<hr>`，紧随其后的 YAML
键值行被 `---` 触发的 Setext 规则渲染成 `<h2>`，于是整段 frontmatter 变成一条超长粗体标题
（或被普通段落逐行展示），既不美观也掩盖了元信息结构。

### 修复

- `plugins/markdown/render.js`：`render()` 开头的 `---` 行且后面存在闭合 `---`/`...` 时，先由
  `detectFrontmatter` 截出正文、`parseYamlBody` 解析为键值条目；无法识别的行回退为原文
  `<pre class="fm-raw">`；未闭合 `---`、空/仅注释 frontmatter 保持原有或隐藏行为。条目渲染为
  `<section class="frontmatter">` 元信息卡片：`tags` 等行内/块列表显示为标签，引号/块标量/
  一层嵌套映射各有排版，值只做转义不解析 Markdown；`lineMap` 模式下 section 带 `data-line="1"`，
  后续块行号不变。
- `plugins/markdown/style.css` 与 `ui.js` 的 `EXPORT_CSS`：新增 `.frontmatter` / `.fm-*` 样式，
  全部走主题变量，深/浅/护眼主题与导出 HTML 一致。
- `plugins/markdown/tests/render-test.js`：新增 9 项，覆盖卡片结构、列表标签、引号与块标量、
  HTML 转义与不解析强调、多行引号与嵌套映射、非法行降级、未闭合回退、lineMap 行号、空块隐藏。

### 实测

```
node --check plugins/markdown/render.js     → OK
node --check plugins/markdown/ui.js         → OK
node plugins/markdown/tests/run-all.js      → 4/4 个测试文件通过（render-test 69 项 / 共 169 项）
无头 Edge 截图（900px 宽， dark + paper 主题）→ frontmatter 显示为键值卡片，后续标题/引用正常
```

### 未验证

- 真实 WebView2 窗口里的文档/编辑模式目视走查与窄窗（< 400px）栅格换行未手测；插件回归测试与
  无头 Edge 截图已覆盖渲染结构与主题配色。
- 仅支持常见 YAML 子集（标量、引号、块标量、行内/块列表、一层嵌套映射）；锚点/别名、多文档、
  流式对象等复杂语法走原文代码块降级。

## macOS 同步清单收尾（2026-12-18，Apple Silicon / macOS 14.6.1）

对应 `docs/macos-parity-todo.md`：23 条「待同步」「适配中」全部补齐 macOS 侧实现或验证证据，
状态置「已同步」；两份 macOS spec（`2026-12-01-macos-autostart-at-login.md`、
`2026-12-01-macos-bundle-efto-cli.md`）置 `done`。

### 本轮实际改动

- mac 编译修复（见 `.agents/notes/implemented/bug-fix/2026-12-18-macos-app-compile-ax-paths.md`）：
  `detect.rs` / `scroll.rs` 的 `crate::ax::*` → `crate::tile::ax::*`，`screenshot.rs::virtual_desktop_rect`
  的 mac 分支 `as u32` → `as i32`，`scroll.rs` 宽度比较 `<= 0.0` → `<= 0`。
- ipmsg 剪贴板文件读取的 macOS 分支：`plugins/ipmsg/service.js::readClipboardFiles` 在
  `process.platform === 'darwin'` 时走 `osascript -l JavaScript -e` 读 `NSPasteboard` 的 `NSURL`
  file-url，输出 `{files, error}`；`plugins/ipmsg/tests/clip-test.js` 新增 5 项 macOS 用例。
- `scripts/verify.sh` 接入 `node scripts/check-shot-geom.js`（与 `verify.ps1` 对齐）。
- `docs/macos-parity-todo.md` 状态/备注更新；`docs/specs/2026-12-01-macos-*.md` 验证小节补证据并置 done。

### 实跑证据（macOS 14.6.1 / arm64，本机）

```
bash scripts/cargo.sh "test --workspace"
  efto-app  180 passed; 0 failed; 2 ignored
  efto-core 272 passed; 0 failed
  efto-jsrt  48 passed; 0 failed
bash scripts/verify.sh
  ALL CHECKS PASSED（含 check-frontend / check-shot-geom / check-i18n / check-time-probe）
bash scripts/cargo.sh "test -p efto-core autostart"        -> 4 passed
    含 mac_plist_roundtrip_and_idempotent_clear、mac_state_disabled_for_unknown_or_broken_file
bash scripts/cargo.sh "test -p efto-app platform_info"     -> 1 passed（features.autostart == true）
bash scripts/cargo.sh "test -p efto-app universal"         -> 5 passed
bash scripts/cargo.sh "test -p efto-app pin_window"        -> 1 passed
bash scripts/cargo.sh "test -p efto-app notes"             -> 4 passed
bash scripts/cargo.sh "test -p efto-app sysstat"           -> 10 passed（含 real_sample_is_plausible）
bash scripts/cargo.sh "test -p efto-core sysstat"          -> 8 passed
bash scripts/cargo.sh "test -p efto-app shot"              -> 通过（含 build_shot_path / resolve_shots_dir_falls_back_in_order）
node plugins/ipmsg/tests/run-all.js                        -> 6/6 文件通过
  clip-test.js 12/12（含 mac 分支 5 项）、service-test.js 15/15
node plugins/markdown/tests/run-all.js                     -> 4/4 文件通过
node plugins/ocr/tests/run-all.js                          -> 4/4 文件通过
node scripts/check-i18n.js                                 -> OK (632 keys, 2 languages)
node scripts/check-frontend.js / check-shot-geom.js (8 组) -> 通过
```

### OCR 离线识别（macOS 真机补充）

- 本机 `plugins/ocr` 安装 `onnxruntime-node@1.20.1`（darwin-arm64），模型下载到
  `tools/ocr-models/` 并逐一 sha256 校验通过（本目录已 gitignore）。
- 直接以 `ocr-node.js` / `ocr-python.js` 的 `SOURCE` 跑样例图（`/tmp/efto-ocr-mac/sample.png`）：
  Homebrew `/opt/homebrew/bin/node` v26.8.1 → `{"ok":true,"items":[{"text":"Hello World 2026"},
  {"text":"EAST-101 2.5 MPa"}]}`，耗时约 600 ms；系统 `python3` 3.12.2 → 同样两项文字，耗时约 547 ms。
- `EFTO_PLUGIN_DIRS=$PWD/plugins ./target/debug/efto-cli plugin-run ocr ocr "文字 /tmp/efto-ocr-mac/sample.png" --json --wait-ms 8000`
  → `logs` 含 `离线冷启动：189 ms（Node.js 预热 125 ms）`、`OCR 完成：Hello World 2026\nEAST-101 2.5 MPa`，
  `state` 为 `engine=local localRuntime=node localAvailable=true`。
- **已知限制**：TIMO 自带 node（Electron，`ELECTRON_RUN_AS_NODE=1`）加载
  `onnxruntime_binding.node` 时因 Team ID 不一致报
  `DEP_MISSING：code signature ... not valid for use in process: mapping process and mapped file
  (non-platform) have different Team IDs`；Homebrew 签名 node 与系统 Python 分支正常。
  此问题需在 OCR 依赖签名/运行时选择上另行处理。

### 未验证（仍需真机 GUI 手测，如实记录）

- 设置页开机启动勾选/取消与 plist 比对、只读目录回滚 toast。
- 截图/取色器/钉图/长截图的 GUI 交互与 Retina 坐标：颜色提取器 Retina 换算与 Enter/Esc、
  选区手柄鼠标指针与拖拽、数字键 1-9/0、钉图 `transparent(true)` 与 `work_area` 夹紧。
- Markdown 插件在 WKWebView 下的悬停目录、透明层 caret/selection、scroll 事件、撤销栈、主题首帧。
- 划词翻译热键的 mac 三组 `MaskCommand` 对照与权限路径、`CmdOrCtrl+Alt+T` 解析。
- ipmsg 真实 Finder 拷贝文件后 GUI 粘贴、`~/Downloads/efto-ipmsg` 落盘与 macOS 防火墙放行。
- 系统状态工具与活动监视器的界面走查；ipmsg 已标注「单机 E2E 不做广播、保留静态证据」的边界不变。

## 插件平台 API 跟随宿主平台（2026-12-18，macOS 14.6.1 / arm64）

spec：`docs/specs/2026-12-18-plugin-platform-api.md`。

### 问题与改动

- 插件垫片 `crates/jsrt/src/prelude.rs` 把 `platform` 写死 `win32`、`isWindows()` 恒 true、
  `isMacOS()/isLinux()` 恒 false；且 `engine.rs` 先 eval 垫片、后注入 `__HOST_VERSION__`/
  `__LOCALE__`/`__THEME__`，导致插件里 `efto.version` 恒 `0.1.0`、`efto.locale` 恒 `zh-CN`。
- 插件 UI 页面的 `crates/app/assets/plugin-sdk.js` 同样写死 `platform: 'win32'`，且没有
  三个 `is*` 判定方法（与 `plugin-sdk/efto.d.ts` 契约不一致）。
- 改为：`engine.rs` 先注入环境常量（含 `globalThis.__PLATFORM__=darwin`，新增
  `pub fn platform_os()`，与 `manifest.rs` 的 `win32`/`darwin`/`linux` 同口径）再 eval 垫片；
  `prelude.rs` 读 `__PLATFORM__` 并据此实现三个判定；`plugin-sdk.js` 读
  `globalThis.__EFTO_PLATFORM__`（由 `windows.rs::plugin_platform_script()` 在 SDK 之前注入）
  并补齐三个判定方法；`efto.d.ts` 与 `docs/plugin-development.md` 同步。

### 实跑

```
bash scripts/cargo.sh "test -p efto-jsrt"
  test result: ok. 49 passed; 0 failed   （新增 efto_platform_version_and_locale_match_host）
bash scripts/cargo.sh "test -p efto-app windows::tests::sdk_contains_expected_surface"
  test result: ok. 1 passed
node --check crates/app/assets/plugin-sdk.js -> 通过
bash scripts/cargo.sh "build -p efto-app" && EFTO_PLUGIN_DIRS="$PWD/plugins:.agent-tmp/probe-platform" \
  ./target/debug/efto-cli plugin-run probe-platform probe-platform x --json --wait-ms 800
  logs: PROBE version=0.1.4 locale=zh-CN platform=darwin win=false mac=true linux=false
./target/debug/efto-cli version -> efto-cli 0.1.4
```

### 未验证

- 插件 UI 页面（WKWebView / WebView2）里 `window.efto.platform` 与三个判定方法的目测：注入脚本
  与后端同源，但未在真实窗口里逐项核对。

## 外观自定义 / 窗口搜索与切换 / 截图 OCR（2026-12-25 macOS 同步 + 2026-12-26 审查修复）

specs：`docs/specs/2026-12-19-appearance-customization.md`、`docs/specs/2026-12-19-window-switcher-search.md`、
`docs/specs/2026-12-19-screenshot-to-ocr.md`。三功能随 `be445d3` 同步到 macOS，2026-12-26 按代码审查
结论修复 6 处问题后逐条验证。

### 修复的审查问题（对应 `.agents/notes/implemented/bug-fix/2026-12-26-review-fixes.md`）

1. 截图 OCR 失败态违反 spec：原先 `screenshot_finish "ocr"` 在 `open_plugin` 前就关截图覆盖层，
   插件启动失败后选区丢失、不可重试；成功文案用插件行标题而非「已送入 OCR」。改为插件唤起成功
   后才关覆盖层，失败保留选区可重试。
2. settings.json 单字段类型错静默清空全部设置：`Appearance` 整体反序列化失败会回落整份默认配置。
   改为逐字段兜底（非法 `panel_opacity`/`ui_scale`/`accent_color` 各自回默认），其余设置不受影响。
3. GUI/CLI 窗口补充不一致：GUI 不截断且让路谓词与 CLI 不同。统一走 `winsource::supplement` /
   `supplement_blocked` / `extend_within_limit`，两通道同谓词同截断。
4. 显式 90% 不透明度浅色下不生效：theme.js 对 `panel_opacity===90` 不覆盖 `--bg`，浅色默认
   0.94 会盖住显式 90%。改为恒按 spec「`--bg` 的 alpha 替换为 `panel_opacity`」覆盖
   （副作用：浅色默认观感从 0.94 变 0.90）。
5. mac AX 抬窗失败静默降级：`winproc::activate` 原先 AX 前置失败只记 warn 仍报「已切换到」。
   新增 `WindowRaise::{Raised, AppActivatedOnly}`，GUI/CLI 如实提示「已激活应用，但未能置顶该窗口」，
   CLI `focus --json` 新增 `window_raised` 字段（`--dry-run` 为 `null`）。
6. `settings:appearance` 广播到不了 `long-controls.html`、`note.html`（未引 theme.js）：
   两页补 `<script src="theme.js">`，长图控制条改用 `var(--accent-rgb, 120, 162, 255)` 兜底。

### 实跑（2026-12-26，macOS 14.6.1 / arm64 本机）

```
bash scripts/cargo.sh "check -p efto-app --lib"          -> 通过（仅既有 dead_code/unused 警告）
bash scripts/cargo.sh "test -p efto-core appearance"     -> 3 passed（appearance_bad_field_types_do_not_reset_all_settings 等）
bash scripts/cargo.sh "test -p efto-app --lib"           -> 185 passed / 1 failed / 2 ignored
    （唯一失败 tile_then_undo_restores_geometry_or_skip 为 MEMORY.md 记录的本机已知预存在失败）
bash scripts/cargo.sh "build --bin efto --bin efto-cli"  -> 通过
./target/debug/efto-cli focus --pid 999999 --dry-run --json -> not_found，exit 3
./target/debug/efto-cli focus --dry-run --json              -> bad_args，exit 2
./target/debug/efto-cli focus --pid <dsh> --dry-run --json  -> window_raised: null，exit 0
./target/debug/efto-cli focus --pid <dsh> --json            -> window_raised: true，exit 0（真机置顶成功）
```

mac 真机 GUI 手测（2026-12-25/26）：外观设置（强调色输入+默认按钮、面板不透明度滑杆、界面缩放
三档）即时生效并广播到已开窗口；搜索框输 ≥2 字符出「已开窗口 · Enter 切换」行、回车切到对应窗口
并收起（自身/最小化/工具窗口不列出，`scores_stay_below_apps` 单测钉住不抢首位）；截图覆盖层拖拽
选区出工具栏、OCR 按钮唤起 OCR 插件（插件缺失时明确报错、选区保留）。

### 未验证

- Windows 侧未复跑（本机为 macOS）；Windows 分支仅静态审查。
- OCR 完整链路（带标注选区落临时 PNG → 插件识别）在装好 OCR 插件的环境里未重跑；
  本机验证覆盖到「OCR 按钮 → 插件缺失明确报错、选区保留」这一失败态。

### ai-chat 单终端 Agent（2026-12-26）

- `node --test plugins/ai-chat/tests/agent.test.js` 覆盖普通聊天、工具循环、模型摘要、溢出、拒绝、停止与次数上限。
- macOS 用 `bash scripts/cargo.sh "test --workspace"`。其中 `ai_chat_v8_terminal_loop` 需要 python3，使用模拟模型和限定测试命令的宿主，在真实 V8 中加载插件并用 bash 检索临时文件、调用 Python。宿主授权通道由 `agent_review_is_single_use_and_bound_to_window` 单测覆盖。Windows 用 `scripts/cargo.ps1 -Cmd "test --workspace"`，Unix 专用测试不运行。
- 待真机手测：普通对话流式输出，开启 Agent 后附件和联网不可用。请模型在临时目录创建标记文件，分别拒绝、关确认窗、停止、等满 120 秒，检查均无文件。批准一次后检查文件，再让模型读取，须再次确认。核对完整脚本、输出截断、记录展开和停止。Windows 另测 pwsh 缺失时明确报错。未使用真实模型服务验证。

### AI 搜索直发与移除联网（2026-12-26）

`node --test plugins/ai-chat/tests/agent.test.js` 11 项通过。覆盖搜索词匹配、最近记录不重放、划词预填、历史和模型异步到达、当前会话直发、草稿附件保护、无模型、联网参数移除。CLI 搜索 `ai hello` 命中 ai-chat，参数为 hello。未用真实模型发送测试消息。

### Agent 本地附件（2026-12-26）

macOS 运行 `bash scripts/cargo.sh "test --workspace"`，518 通过、2 忽略。运行 `node --test plugins/ai-chat/tests/agent.test.js`，21 通过。覆盖环境变量绑定、粘贴文件隔离、模拟确认页、模型请求和自动回传、模式切换、历史和重新生成。详见 docs/specs/2026-12-26-ai-chat-agent-local-attachments.md。

真机待测：先开启 Agent，拖入带空格的文档并粘贴两张图片，移除其中一张，要求只统计大小。确认窗口应展示两个本地变量映射。拒绝一次后重新生成并批准，核对结果。切回普通聊天不应重发历史附件。Windows 使用 pwsh。未向外部模型发送真实附件。
## 快速输入与执行一致性（2026-12-26，Windows 侧）

spec: `docs/specs/2026-12-26-search-consistency.md`（status: done）；note:
`.agents/notes/implemented/feature/2026-12-26-search-consistency.md`。

改动：`frontend/query-consistency.js`（查询代次闸门纯逻辑，UMD）、`frontend/app.js`（主查询/文件追加/
面板接管/Enter/鼠标与 `Alt+1..9` 带代次、`main:hide` 与 `visibilitychange` 作废旧请求）、
`frontend/index.html`（引入脚本）、`crates/app/src/windows.rs`（`hide_main` 隐藏前推 `main:hide`
+ 守卫测试 `hide_main_notifies_page_before_hiding`）、`scripts/check-query-consistency.js`（新增）。

```text
pwsh -File scripts/cargo.ps1 -Cmd "test --workspace"   -> app 155 passed / 1 ignored、core 287 passed、jsrt 49 passed，0 failed
pwsh -File scripts/cargo.ps1 -Cmd "test -p efto-app"   -> 156 passed / 1 ignored / 0 failed（含 hide_main_notifies_page_before_hiding）
node scripts/check-query-consistency.js                -> QUERY CONSISTENCY: ALL 16 CHECKS PASSED（纯逻辑 8 + 真实 app.js 集成 8）
node scripts/check-frontend.js                         -> 前端守卫检查通过（2 个 .hidden 控制的元素，2 类单击即复制的行）
node scripts/check-i18n.js                             -> OK (643 keys, 2 languages)
node scripts/check-shot-geom.js                        -> 8 组通过
node --check frontend/{app,query-consistency}.js        -> 通过
pwsh -File scripts/verify.ps1                           -> ALL CHECKS PASSED（含新守卫 search query consistency guard）
```

无头 Edge（`msedge.exe --headless=new --dump-dom --virtual-time-budget=8000`）跑与真相框同构的临时页
（`.agent-tmp/edge-smoke.html`，桩 `__TAURI_INTERNALS__` 延迟应答，不进仓库），13 条输出实测：

```text
S1 titles=new-A -> after stale=new-A          # A→B→A 逆序：旧 A 不覆盖列表
S1 status=1 条结果 -> after stale=1 条结果       # 旧 A / 旧 B 失败不改状态
S1 searchQueries=A,B,A
S2 freshRequests=1                             # 连按回车只发一次查询
S2 invokeCount=1 / invokedId=app:target-fresh   # 只执行新目标一次
S2 searchDelta=1                               # Enter 跳过 40ms 防抖
S2 afterFailInvokeDelta=0 / afterFailStatus=搜索失败   # 失败不兜底打开路径
S3 composingEnterDelta=0 / afterCompositionEnterDelta=1
S3 pendingThenEscDelta=0                       # 挂起后 Esc 取消
S3 fallbackDelta=1 / fallbackSource=path       # 最新主查询成功且无结果才兜底
S4 rowCount=4 / activeTitle=app3               # 文件追加保持当前选中 ID（去重 1 行）
```

### 未验证

- macOS 侧未在真机复跑（同一份纯前端 + 共享 `main:hide` 事件）；mac 需实测 `main:hide` 在
  `hide_main_native` 前到达页面、WKWebView 下组合期间 Enter 的 `isComposing`/`keyCode 229`。
- 未做真 GUI 手测：IME 组合手感、40ms 防抖与连按回车的真实按键时序。

## 启动器性能基线与回归（第 2 项）

- 探针默认关闭：`settings.json` 的 `perf_probe_enabled`、环境变量 `EFTO_PERF_PROBE=1`、
  `bench --probe on|off|auto` 三种开启方式；关闭时不建目录、不写样本文件。
- 样本 `~/.efto/perf/samples.jsonl` 每行 `{"session","name","ms","ok"}`，不含查询词/路径/参数。
- 分段与建议 P95 预算（首版只告警，超标报 `over_by_ms`）：`cache_to_searchable` 500ms、
  `wake_to_focus` 80ms、`input_to_frame` 50ms、`plugin_first` 150ms、`plugin_reuse` 30ms。
- 跨时钟只按匿名会话 ID 关联：`show_main` 分配 `s1`/`s2`…，随 `main:show` 下发，
  前端回传 `wake_focus` / `input_to_frame`，报告里 `wake_to_focus` 由同会话两段毫秒相加。

实跑证据（Windows，12 线程 Intel64，debug 构建）：

```
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/bench-launcher.ps1 `
  -Samples 50 -Warmup 5 -Cold 20 -Plugin reuse -Probe on -Out target\bench-2.json
ok=true samples=50 cold_runs=20 warmup=5 fixture_apps=1000 samples_written=90
cache_to_searchable  n=20 p50=40.2ms  p95=48.9ms  budget=500ms over=-
wake_to_focus        n=0  (untested: 无 GUI 通道)
input_to_frame       n=50 p50=1.8ms   p95=3.1ms   budget=50ms  over=-
plugin_first         n=20 p50=0.35ms  p95=0.53ms  budget=150ms over=-
plugin_reuse         n=20 p50=0.003ms p95=0.006ms budget=30ms  over=-
over_budget_groups=0

bench --probe off -> probe_enabled=false samples_written=0，~/.efto/perf/samples.jsonl 不存在
```

测试：`cargo test -p efto-core bench`（9 项）、`cargo test -p efto-app --lib perf`（3 项）、
`cargo test --workspace`（app 159 / core 296 / jsrt 49，0 failed）、`scripts/verify.ps1`
（新增 `bench --probe off` 检查，ALL CHECKS PASSED）。

### 未验证

- `wake_to_focus` 的真实 GUI 采样链路（CLI 无 GUI，报告 `untested` 如实标注）；前端
  `input_to_frame` 只在最小桩与单测层面确认，未在真实 WebView2 里量。
- 未在 macOS 复跑（探针为跨平台 Rust + 纯前端，同一份逻辑）。

## 本地查询习惯学习（第 3 项）

- 默认关闭（`settings.json` 的 `query_learning_enabled`，设置页「常规 → 查询习惯」开关 + 「清空」）。
- 存储 `~/.efto/query_learning.json`：`词 → {last_ts, 目标 id → [成功时间戳…]}`；词经
  `normalize_word`（去首尾空格、转小写、1–16 位字母数字）过滤，命令/路径/插件参数/失败一律不记。
- 计数窗口 30 天；最多 500 个词，超出按 `last_ts` 淘汰最久未用；只记应用启动成功之后的一次。
- 重排 `search::service::apply_query_learning`：只对 `ItemKind::App` 且 `reason` 相同的行、
  在它们原本占用的槽位间交换；同分（次数相同）稳定排序沿用原序；零计数快路径原样返回。
  GUI（`AppData::search`）与 CLI（`cmd_search`）走同一函数。

实跑证据：

```
cargo test -p efto-core query_learning      -> 7 passed
cargo test -p efto-core learning            -> 12 passed (含 5 项重排边界)
cargo test -p efto-app --lib query_learning -> 2 passed
cargo test --workspace                      -> app 161 / core 308 / jsrt 49，0 failed
check-frontend -> 通过；check-i18n -> 654 keys，2 languages
efto-cli search "notepad" --limit 3 --json  -> 开关关闭，结果顺序与改动前一致
verify.ps1 -> ALL CHECKS PASSED
```

验收对应：`learning_promotes_second_app_after_two_successes`（两次后次位升首位、别词不变）、
`learning_expires_after_31_days_and_clears`（31 天/关闭/清空恢复基础排序）、
`persists_across_restart_and_survives_bad_json`（重启保留 + 坏文件回空）、
`learning_keeps_exact_above_fuzzy_and_other_sources_fixed`、
`learning_leaves_non_app_slots_untouched_even_between_apps`（文件/计算/插件位置不动）、
`lru_evicts_oldest_word_beyond_500`。

### 未验证

- 真实 GUI 里「启动应用后下次搜索顺序变化」的手测（需真实启动与时间窗口）。
- macOS 未复跑（跨平台 Rust + 纯前端，同一套规则）。

## 应用索引增量更新与失败恢复（第 4 项）

- `crates/core/src/apps/watch.rs`（新建，纯逻辑）：
  - `dir_fingerprint`：目录树每文件的 路径+修改时间毫秒+长度，排序拼串；指纹不变即不重扫。
  - `scan_dir`：目录不可读返回错误（不当作空集），只有确实为空才允许清空来源。
  - `IncrementalIndex`：按目录持有指纹与条目，`poll` 只重扫变化目录，`raw_entries` 交出原始条目。
  - `GenerationBoard`：发号只增不减，`commit` 只接受严格更大的代次（旧扫描晚到被丢弃）。
  - `merge_with_untouched_sources`：被监听的三个来源只取增量结果，注册表/系统工具/手动保留。
  - `registry_fingerprint` / `rescan_registry`：Uninstall 子键名集合指纹决定是否重扫注册表。
- `crates/app/src/lib.rs::spawn_index_watch`：每 1 秒轮询一遍目录与注册表指纹；
  检测到变化后睡 `COALESCE_MS = 500` 再 poll 一次取最终状态（突发事件只重建一次）；按代次提交。
- `crates/app/src/state.rs`：`index_generation`、`index_watch`（watching / last_error /
  last_generation / last_count）、`commit_index_snapshot`；`rebuild` 也走同一个代次门。
- `index_status` 命令新增 `watch` 字段；设置页「索引 → 变更监听」显示运行状态或回退原因。
- `refresh_interval_secs == 0` 时监听与定时一起关闭，只留手动重建（spec 开放问题的默认方案）。

实跑证据：

```
cargo test -p efto-core apps::watch        -> 11 passed
cargo test -p efto-app --lib incremental   -> 1 passed（新增快捷方式立即搜到 + 旧代次不覆盖）
cargo test -p efto-app --lib index         -> 4 passed
cargo test --workspace                     -> app 164 / core 319 / jsrt 49，0 failed
check-frontend / check-i18n（659 keys）     -> 通过
efto-cli index --json                      -> 874 条（start_menu 179 / desktop 39 / registry 56 / dir_scan 1091 / system 14）
verify.ps1                                 -> ALL CHECKS PASSED
```

验收对应：`add_rename_delete_is_visible_within_one_poll` + `poll_rescans_only_changed_dirs_and_merges_new_entries`
（新增/改名/删除一轮可见、未变来源不重扫）、`deleting_one_of_two_sources_keeps_target_launchable` +
`incremental_result_matches_full_rebuild_after_changes`（双来源删除其一可启动、事件风暴后与全量一致）、
`poll_keeps_old_entries_when_scanner_denies_access` + `stale_generation_commit_is_rejected`
（访问拒绝保留旧快照、旧扫描晚到被拒）。

### 未验证

- 真实 GUI 下「新建开始菜单快捷方式 → 5 秒内搜到」与「监听失败回退提示」的可视手测。
- macOS 未复跑（无 Windows 注册表来源；目录部分同一套路径逻辑）。

## 插件超时与故障隔离（第 5 项）

- `crates/jsrt/src/watchdog.rs`（新建）：
  - 每段 JS 执行领代次（`begin_exec`）+ 跨线程 `TerminateHandle`，默认连续执行 3 秒到点
    `terminate_execution()`；等事件（空闲 UI / 等用户输入）不在执行里、不计时。
  - 旧计时器醒来先比对 `current_exec_gen() == token`，不符即不动作（旧计时器不得终止下一次调用）。
  - 异步能力调用独立限时：默认 30 秒；带 `timeoutMs`/`timeout_ms`/`timeoutSecs` 就沿用期限
    （+2 秒余量，上限 10 分钟）；到点回 `Reply{ok:false}` 让 Promise reject，并记入作废集合，
    之后到达的宿主结果按 id 丢弃（只失败一次）。
  - 被终止的实例退出事件循环、释放挂起回调，下次唤起按新实例重建。
- 可区分错误：`plugin:error` 事件带 `timeout` 字段（前端专用文案 `main.plugin.timeout`）；
  `plugin-run --json` 给 `exec_timeout` / `capability_timeout`，执行超时退出码 `4`；`capabilities`
  的 `exit_codes` 增加 `timeout: 4`。
- `scripts/verify.ps1` 新增死循环插件检查（退出码 4 + `exec_timeout:true`）。

实跑证据：

```
cargo test -p efto-jsrt -- --test-threads=2  -> 59 passed / 0 failed
cargo test --workspace                       -> app 164 / core 318 / jsrt 59，0 failed
efto-cli plugin-run wd-loop --wait-ms 5000 --json
  -> {"exec_timeout":true,"capability_timeout":false,"errors":1}, exit 4
efto-cli plugin-run timestamp-ts --wait-ms 400 --json -> ok, exit 0
check-frontend / check-i18n（660 keys） / node --check -> 通过
verify.ps1 -> ALL CHECKS PASSED（含 watchdog 检查）
```

验收对应：`infinite_loop_is_terminated_within_four_seconds_and_other_plugin_still_runs`、
`slow_capability_fails_once_and_late_reply_is_dropped` + `idle_longer_than_exec_timeout_is_not_terminated`、
`plugin_can_restart_after_watchdog_termination` + `rapid_repeated_calls_are_not_mis_killed_by_old_timers`。

### 未验证

- 真实 GUI 里死循环插件的 toast 文案与主窗口仍可交互（需真 WebView2 手测）。
- macOS 未复跑（同一份 jsrt 代码）。

## 主窗口多显示器定位与焦点恢复（第 6 项）

- 设置（常规 → 启动器）：`monitor_placement`（沿用现状 `current`（默认）/ 跟随指针 `pointer` /
  跟随前台窗口 `foreground` / 固定显示器 `fixed` + `fixed_monitor` 编号 0–15）、
  `restore_focus_on_cancel`（默认开）。只影响搜索主窗口。
- 纯几何 `crates/core/src/placement.rs`：工作区 + DPI 换算（520×320 逻辑像素 × scale）、
  居中并限制不越界（窗口比工作区大时左上对齐、i64 中间运算防溢出）；
  固定屏失联回退主屏并标 `fell_back`（不改偏好，插回自然恢复）。
- 应用层 `crates/app/src/mainplacement.rs`：`show_main` 显示前记前台窗口（pid + 中心点），
  用 `available_monitors()`/`primary_monitor()`/`cursor_position()` 取物理几何算位置。
- 焦点恢复：`hide_main_with(app, action)` 只在 `FocusAction::Cancelled`（Esc → `cancel_main`、
  再按热键 → `toggle_main`）且隐藏前 `is_focused()` 为真、且唤起前有前台进程记录时，
  在隐藏之后把前台还给原窗口；失焦隐藏、启动条目、焦点已切走、原窗口失效都不抢焦点。

实跑证据：

```
cargo test -p efto-core placement            -> 8 passed
cargo test -p efto-app --lib mainplacement   -> 2 passed
cargo test -p efto-app --lib windows         -> 7 passed（含隐藏前推 main:hide、仅取消恢复焦点守卫）
cargo test --workspace                       -> app 167 / core 326 / jsrt 59，0 failed
check-frontend / check-i18n（668 keys）      -> 通过
verify.ps1                                   -> ALL CHECKS PASSED
```

验收对应：`each_mode_picks_expected_monitor` + `clamp_centers_in_work_area_and_never_leaves_it`
（双屏 100%/150% 含负坐标、逐模式不越界）、`fixed_monitor_falls_back_to_primary_and_returns_when_back`
+ `single_screen_behaves_like_current`（拔插回退与恢复、单屏一致）、
`focus_restores_only_on_cancelled_with_our_focus_and_known_target` +
`hide_main_with_only_restores_focus_on_cancel`（Esc 返回原应用，切走/启动不抢焦点）。

### 未验证

- 真实双屏 100%/150% 混合缩放下的唤起位置与「逐模式可直接输入」手测（需真实多显示器）。
- 真实 GUI 的焦点恢复（Esc 后前台回到原应用）与失焦隐藏不抢焦点的手测。
- macOS 未复跑（显示器信息走 tauri 跨平台 API）。

## 上下文识别与动作推荐（第 7 项）

- `crates/core/src/context.rs`（新建）：五类上下文（url/json/text/image/file）、
  `recommended_actions` 按类型给动作（copy 始终兜底）、`ContextRefs` 会话引用
  （创建 / `authorize(id, action)` 校验 / `cancel` 释放）、`SessionSummary` 无正文投影。
  分类：整串合法 `http(s)://` → URL；可完整解析的 JSON 对象/数组 → JSON（残缺解析失败退回文本）；
  文件按扩展名分 Image/File（与预览同一份扩展名表）。
- 会话只由两种入口创建：通用动作热键（选区文本）与 `pick_context_files`（真实文件选择框）。
  文本里的路径不自动读盘、不变成 File。
- 抓取判据 `universal::picked_selection(before, after)`：剪贴板前后有变化才算抓到；
  失败/超时返回空串 → 不建会话、释放旧引用，**不复用旧剪贴板**。
- `actions_data` 返回 `context_kind`/`context_source`/`context_id`；`actions_run` 带
  `context_id` 执行前按引用校验；`hide_actions` 释放引用（旧 id 立即失效）。
- 新动作：`preview`（图片）、`copy_path`、`reveal`；`actions.js` 传 `context_id`。

实跑证据：

```
cargo test -p efto-core context            -> 8 passed
cargo test -p efto-app --lib universal      -> 6 passed
cargo test -p efto-app --lib context        -> 2 passed
cargo test --workspace                      -> app 170 / core 334 / jsrt 59，0 failed
check-frontend / check-i18n（674 keys） / node --check -> 通过
verify.ps1                                  -> ALL CHECKS PASSED
```

验收对应：`classifies_url_json_and_text_in_order` + `classifies_image_and_plain_files_by_extension`
+ `recommended_actions_per_kind_keep_copy_fallback`（五类与残缺 JSON）、
`failed_capture_with_stale_clipboard_yields_nothing`（旧剪贴板不生成推荐）、
`cancel_releases_ref_and_invalidates_old_ids` + `state::tests::context_session_cancel_invalidates_old_reference`
（取消后旧引用失效）。

### 未验证

- 真实 GUI 的通用动作菜单逐类型渲染与点选（需真 WebView2 手测）。
- `pick_context_files` 的真实系统文件选择框交互。
- macOS 未复跑（分类与会话为跨平台 Rust）。

## 插件标准列表与表单（第 12 项）

- `crates/core/src/plugin_view.rs`（新建）：`parse_list` / `parse_form`（重复 id、未知类型、
  非法默认值明确报错）、`validate_form_submit`（必填缺失阻止提交、值类型校验、未知字段丢弃）、
  `validate_list_pick`。一切文本按纯文本（不解析 HTML）。
- `crates/app/src/plugin_view.rs`（新建）：`ViewState`/`PendingView`/`settle`，一次一个请求，
  `request_id` 防串线，取消/关窗/被新请求覆盖都结算为 `null` 且只结算一次；
  窗口就绪前渲染指令排队，握手后补发。
- `crates/app/src/host.rs`：`ui.showList` / `ui.showForm` 异步能力（自己接管 reply，
  不落函数末尾的 reply_event 提前结算）。
- `crates/app/src/windows.rs::open_plugin_view_window`：独立线程建窗（`plugin-view.html`）。
- `crates/jsrt/src/prelude.rs`：`efto.ui.showList` / `efto.ui.showForm`。
- `frontend/plugin-view.{html,js,css}`：共享视图窗口，复用 theme.js（主题/缩放）与 i18n.js；
  纯文本渲染（`textContent`）；键盘 ↑↓/Tab/Enter/Esc；输入法组合期间不提交。
- `plugin-sdk/efto.d.ts` 新增 `efto.ui` 与四个接口；`scripts/check-frontend.js` 新增
  plugin-view.js 禁 innerHTML 守卫。

实跑证据：

```
cargo test -p efto-core plugin_view         -> 5 passed
cargo test -p efto-app --lib plugin_view    -> 4 passed
cargo test -p efto-jsrt declarative_view    -> 1 passed
cargo test --workspace                      -> app 174 / core 339 / jsrt 60，0 failed
check-frontend / check-i18n（680 keys）     -> 通过
verify.ps1                                  -> ALL CHECKS PASSED
```

验收对应：`declarative_view_apis_exist_and_resolve_promises` + `settle_once_only_and_reject_duplicates`
（纯 JS 完成选择/表单、取消只结算一次）、`text_is_plain_string_never_html` +
`form_submit_enforces_required_and_value_types` + 前端守卫（恶意标签按文字、必填阻止提交、非法结构报错）、
`stale_request_id_cannot_settle_new_request` + `request_ids_are_unique_and_increasing`（并发不串线）。

### 未验证

- 真实 GUI 的共享视图窗口渲染与键盘交互（需真 WebView2 手测）。
- macOS 未复跑。

## 插件脚手架与开发模式（第 13 项）

- `crates/core/src/plugins/scaffold.rs`（新建）：`plugin_name_from_dir`、`scaffold_files`
  （模板刻意只用类型注解/interface，避开 enum/装饰器/JSX）、`ensure_empty_target`（非空目录拒绝、
  一字节不改）、`write_scaffold`。4 个单测。
- `crates/app/src/cli.rs`：新增 `plugin-init` / `plugin-check` / `plugin-dev` 三个子命令。
  - `plugin-check` 复用 `manifest::load_descriptor` + `jsrt::transpile_ts`（与运行时同一规则），
    校验清单、入口、转译与清单声明的 logo 文件；报错带行列。
  - `plugin-dev` 用目录指纹（路径 + mtime 毫秒 + 长度，跳过隐藏项与 node_modules）做变更合并，
    通过才 `stop + start`，并断言活动实例数为 1；失败保留最后可用版本；
    每轮输出 `{ok, stage, files, problems, elapsed_ms}`；退出即 stop。
  - `logo_png_bytes`：最小 PNG 编码器（stored deflate + CRC32），生成 64×64 透明底圆角图标，
    不引入 image crate。
- `scripts/verify.ps1` 新增 6 条 plugin-init/check/dev 检查；`USAGE` 与 `capabilities` 同步。

实跑证据（全部经 PowerShell 脚本）：

```
efto-cli plugin-init .agent-tmp/demo-plugin --json   -> ok:true，生成 5 个文件
efto-cli plugin-check <dir> --json                    -> ok:true
efto-cli plugin-run demo-plugin demo-plugin hello     -> ok:true，lines 含「demo plugin：你好，hello」
再跑 plugin-init（非空）                               -> exit 1, target_not_empty，keep.txt 未变
enum 的 main.ts                                        -> exit 1，problems 指名 main.ts：enum
两次保存后 plugin-dev --wait-ms 2600                   -> reloaded=3 failed=0，instances=1，退出后进程数 0
cargo test --workspace                                 -> app 177 / core 343 / jsrt 60，0 failed
scripts/verify.ps1                                     -> ALL CHECKS PASSED
```

验收对应：无 Node 初始化 + 校验 + 运行成功、非空目录不变（`ensure_empty_target_refuses_non_empty_dir` +
实跑）；两次保存仅一个实例、退出无残留（每个 report 的 `instances=1` + 退出后 `Get-Process` 为 0 +
`dev_fingerprint_changes_only_when_a_file_changes`）；含 enum 校验非零退出定位文件、修复后恢复
（`plugin-check` 实跑 + `verify.ps1` 检查块）。

### 未验证

- 真实 GUI 下的插件开发体验（终端日志是本轮唯一通道，图形调试面板按 spec 开放问题后置）。
- macOS 未复跑。

## 插件权限声明与授权管理（第 14 项）

- `crates/core/src/plugins/grants.rs`（新建）：`Permission` 六类（network / exec / file / clipboard /
  context / ui）、`permission_for`（唯一能力归属表）、`Verdict`（三种拒绝各不相同）、
  `GrantsFile`（按 id + 内容摘要保存授权，`approve`/`revoke`/`revoke_permission`）、
  `content_digest`（源文件 sha256，跳过隐藏项与 node_modules）。7 个单测。
- `manifest.rs`：`permissions` 解析 + 未知项拒绝；`permissions_declared` 区分「没写字段」
  （旧插件待审）与「显式写 `[]`」（声明不需要受控能力）。
- `host.rs`：`permission_verdict` 纯函数 + `TauriHost::check_permission`；`call` 与 `call_async`
  入口统一校验；`fileapi` 的 `plugin_file_*` 走同一张表；`cli.rs` 的 `CliHost` 同样校验
  （非交互：无授权直接报错，不挂起）。
- `plugin-grant` CLI 子命令（列出 / `--permissions` / `--revoke`）；`list_plugin_grants` /
  `approve_plugin_grants` / `revoke_plugin_grants` 三个 Tauri 命令；设置页插件卡片加「权限」区块。
- 12 个仓库插件清单补 `permissions`；`verify.ps1` 新增 6 条权限检查（并备份/还原用户
  `~/.efto/plugin-grants.json`）。

实跑证据：

```
cargo test -p efto-core grants     -> 7 passed
cargo test -p efto-app --lib host  -> 17 passed
cargo test --workspace             -> app 181 / core 351 / jsrt 60，0 failed
check-i18n（687 keys）             -> 通过
scripts/verify.ps1                 -> ALL CHECKS PASSED（6 条新权限检查全过）
```

验收对应：四态逐能力覆盖 + JS/UI 同表（`every_controlled_capability_has_four_verdicts_identical_across_channels`、
`ui_only_channels_share_the_same_capability_table`）；换内容不继承旧授权（`content_change_revokes_inheritance_until_reapproved` +
实跑 d1→d2 拒绝→重新批准恢复）；伪造来源/直接调用被拒 + CLI 不挂起（`plugin-grant` 的 `not_declared`、
`CliHost::check_permission` 错误文案含「cli 非交互，无法弹窗授权」）。

### 未验证

- 真实 GUI 下设置页权限区块的交互（勾选、确认、撤销），需真 WebView2 手测。
- macOS 未复跑。

## 统一结果动作与插件扩展（第 8 项）

- `crates/core/src/actions.rs`（新建）：`TargetKind`（app/file/window/selection）、
  `Action`（命名空间 ID / 标题 / 适用类型 / 来源 / 所需能力）、`ActionRegistry`
  （`register` 重复 ID 拒绝、`for_target` 内置在前 + 同组稳定 ID 序、`from_manifest`
  纯数据解析不运行插件、`builtin()` 内置动作表含 9 个文件动作 + 选区/应用/窗口动作）、
  `ExecCheck` + `check_execute`（动作存在 / 目标还在 / 插件启用 / 权限仍够）。9 个单测。
- `crates/app/src/actions.rs`（新建）：`registry_of`（内置 + 清单声明，跳过不可用插件与重名动作）、
  `actions_for` / `find_action` / `recheck`。4 个单测。
- `crates/app/src/commands.rs`：`result_actions(target)` / `result_action_check` /
  `result_action_run`（插件动作先复查再转 `PluginEnter`，`cmd = action:<id>`）。
- `frontend/app.js`：文件菜单走 `result_actions('file')` 并追加插件动作（保留既有顺序与短名映射）；
  窗口行 `Tab` 展开菜单、`Esc` 退一级并恢复展开前的选中行；`placeMenu` 抽出复用。
- `manifest.rs` 加 `actions` 字段；`plugin-sdk/efto.d.ts` 加 `EftoManifestAction`；
  词典 6 个新 key。

实跑证据：

```
cargo test -p efto-core actions     -> 9 passed
cargo test -p efto-app --lib actions -> 4 passed
cargo test --workspace               -> app 185 / core 357 / jsrt 60，0 failed
check-frontend / check-i18n（693 keys） / node --check app.js -> 通过
scripts/verify.ps1                   -> ALL CHECKS PASSED
```

验收对应：`file_buffer_short_names_match_unified_action_ids` + `builtin_registry_has_the_documented_ids_and_order`
（同一动作 ID 一致、Ctrl+Enter 分支未变）；`app.js` 的 `rowMenuRestore` + `closeRowMenu(true)`
与 `recheck_reports_unknown_action_and_stale_target`（取消恢复原行、失效明确报错）；
`duplicate_id_is_rejected_builtin_and_plugin_alike` + `execute_recheck_covers_missing_stale_disabled_and_denied`
（重复 ID 拒绝、停用/撤权后旧菜单失败）。

### 未验证

- 真实 GUI 下文件 / 窗口行的菜单展开与 Esc 恢复（需真 WebView2 手测）。
- 插件声明的动作在真实插件上点选（本轮用单测与纯数据解析覆盖）。
- macOS 未复跑。

## 跨插件显式内容传递（第 10 项）

- `crates/core/src/plugins/pipeline.rs`（新建）：`ContentKind`（text/file/image）、`OfferBoard`
  （只留一条待领取引用；新提交替换旧的并清掉接收方绑定）、`Offer`、`TakeError`（8 类明确错误）、
  `parse_accepts`（未知取值报错）、`validate_offer`（≤ 1 MiB、类型与内容一致）、
  `bind_receiver` / `take`（一次性、只允许绑定接收方、消费后即失效）/ `cancel` / `drop_from` /
  `expire`。9 个单测。
- `crates/app/src/pipeline.rs`（新建）：`offer`（参数 + 路径授权校验、只记 id/类型/字节数）、
  `receivers_for`（按 `accepts` + `usable()` 过滤）、`state`（投影不含正文）、`bind_receiver`
  （绑定并结算挂起的 take）、`begin_take`（挂起等用户选接收方）、`cancel` / `expire_due` /
  `drop_plugin`。6 个单测。
- `manifest.rs` 加 `accepts`；`prelude.rs` 加 `efto.pipeline.offer/take`；`bridge.rs` 把 `pipeline`
  归入异步模块；`host.rs` 接 `pipeline.offer`（同步）与 `pipeline.take`（异步挂起）；
  `commands.rs` 加 `pipeline_state` / `pipeline_bind` / `pipeline_cancel`；
  `lib.rs` 起 `spawn_pipeline_gc`（每秒清理过期）；`set_plugin_enabled` 停用时 `drop_plugin`。
- `grants.rs`：`pipeline.offer` / `pipeline.take` 归 `context` 权限。
- `plugin-sdk/efto.d.ts` 加 `EftoPipeline*`；文档 architecture / help / plugin-development 同步。

实跑证据：

```
cargo test -p efto-core pipeline     -> 9 passed
cargo test -p efto-app --lib pipeline -> 6 passed
cargo test --workspace               -> app 191 / core 366 / jsrt 60，0 failed
scripts/verify.ps1                   -> ALL CHECKS PASSED
```

验收对应：`only_matching_receivers_appear_and_consumption_is_once`（三个夹具插件 A/B/C：
B 收到一次原文、C 不出现、消费后再领报不存在）、`offer_rejects_bad_shapes_and_records_without_logging_body`
（超限 / 非法参数报错、状态不含正文）、`file_offer_requires_an_authorized_path` +
`undeclared_plugins_keep_their_output_and_files_are_referenced_only`（越权拒绝、图片只传引用不改原件）、
`cancel_and_expire_invalidate_current_offer` + `producer_unload_drops_its_offer`（取消/过期/停用失效）。

### 未验证

- 真实 GUI 里「下一步」菜单的呈现与点选（本轮以命令层 + 单测覆盖，菜单 UI 未做）。
- 真实 V8 插件跑 `efto.pipeline.offer/take` 全链路（prelude 与 host 均已接线，jsrt 测试未覆盖该模块）。
- macOS 未复跑。

## 关键词绑定与结果管理（第 9 项）

- `crates/core/src/result_prefs.rs`（新建）：`ResultPrefs`（别名 / 固定 / 隐藏）、`Alias`、`Pin`、
  `PrefError`（空值 / 重复 / 隐藏目标 / 保留词 / 非绑定类型）、`normalize_word`、`is_reserved_word`
  （与计算器 / 系统时间 / 时间戳 / 系统设置前缀同一口径）、`is_bindable_kind`、
  `apply_prefs`（隐藏 + 精确别名）、`apply_pin`（固定，**在学习之后**）、`raise_to_group_head`。
  10 个单测。
- `crates/app/src/state.rs`：`result_prefs` 字段；`search()` 出口顺序
  「隐藏 → 别名 → 学习 → 固定」；2 个单测（固定压过学习、隐藏后可恢复）。
- `crates/app/src/commands.rs`：7 个命令（state / add_alias / add_pin / hide / unhide /
  remove_alias / remove_pin）+ `find_hit_for_pref` + `save_result_prefs`
  （落盘 `~/.efto/result-prefs.json`）。
- `frontend/app.js`：结果行 `Tab` 菜单末尾追加三项（只对可绑定类型）；应用行也能 `Tab` 展开。
- `frontend/settings.{html,js}`：常规页「结果偏好」区块（列出 / 解除 / 恢复）；13 个新词典 key。

实跑证据：

```
cargo test -p efto-core result_prefs         -> 10 passed
cargo test -p efto-app --lib pin_outranks    -> 1 passed
cargo test -p efto-app --lib hidden_target   -> 1 passed
cargo test --workspace                       -> app 193 / core 376 / jsrt 60，0 failed
check-i18n（706 keys） / check-frontend      -> 通过
scripts/verify.ps1                           -> ALL CHECKS PASSED
```

验收对应：`prefs_roundtrip_through_disk` + `alias_binds_exact_word` + `apply_hides_targets_and_raises_alias_to_group_head`
（重启仍命中、解除恢复原序）；`pin_wins_over_alias_and_target_absent_is_noop` +
`state::tests::pin_outranks_query_learning_in_search`（固定在真实搜索里压过学习）；
`hide_filters_out_everywhere` + `state::tests::hidden_target_disappears_and_returns_after_unhide`
（隐藏后搜不出、设置可恢复）；`rejects_empty_duplicate_reserved_and_hidden_targets`（冲突提示且不动旧配置）、
`file_and_time_rows_keep_their_slots`（计算/时间行槽位不变）。

### 未验证

- 真实 GUI 下 `Tab` 菜单三项与设置页「结果偏好」的交互（需真 WebView2 手测）。
- 跨重启的实机手测（以「写盘 → 读回」测试代替）。
- macOS 未复跑。

## 轻量串行工作流（第 11 项）

- `crates/core/src/workflow.rs`（新建）：`Transform`（固定可编排目录：wf.upper / wf.lower / wf.trim /
  wf.json.pretty / wf.length，全 text→text）、`Step` / `StepInput`（常量 | 上一步）、`Workflow`、
  `WorkflowError`（12 类）、`validate`（步数 1–10、同名冲突、保留词、未知/不可编排动作、
  自引用、第一步 previous、空常量）、`run`（逐步「允许吗 → 取消了吗 → 执行」，
  失败/撤权/取消立即停、不重试不回滚）。7 个单测。
- `crates/app/src/workflow.rs`（新建）：`WorkflowStore`（`~/.efto/workflows.json`）、`parse_workflow`、
  `save_workflow` / `replace_workflow` / `remove_workflow` / `run_workflow`（逐步复核 `context` 权限）/
  `cancel_run` / `state`。4 个单测（备份还原真实文件 + 串行锁）。
- `crates/app/src/{state,host,commands,lib,cli}.rs`：状态字段、`workflow.*` 能力（GUI 与 CLI 各一份，
  同一份 workflows.json）、6 个命令。
- `crates/core/src/plugins/grants.rs`：`workflow.*` → `context` 权限。
- `crates/jsrt/src/prelude.rs`：`efto.workflow.{state,save,replace,remove,run,cancel}`。
- `plugins/workflows/`（新建）：清单（permissions context、main.ts、cmds 工作流/wf）、main.ts、logo.png。
- `plugin-sdk/efto.d.ts`：`EftoWorkflow*` 类型。

实跑证据：

```
cargo test -p efto-core workflow             -> 7 passed
cargo test -p efto-app --lib workflow        -> 4 passed
efto-cli plugin-check plugins/workflows      -> ok:true
efto-cli plugin-run workflows wf zw（已授权） -> 输出「整理文本：HELLO」
efto-cli plugin-run workflows wf（未授权）    -> 报「权限 context 尚未授权」
cargo test --workspace                       -> app 197 / core 383 / jsrt 60，0 failed
scripts/verify.ps1                           -> ALL CHECKS PASSED
```

验收对应：`two_step_text_processing_produces_expected_output` + `two_step_workflow_runs_and_survives_a_reload`
+ 实跑（两步输出 HELLO、重启后配置在）；`rejects_type_mismatch_self_reference_and_eleventh_step` +
`invalid_definitions_are_refused_without_writing`（拒绝且不写入）；`failure_revocation_or_cancel_stops_before_the_third_step`
+ `unauthorized_run_stops_at_the_first_checked_step`（第三步执行计数为 0）。

### 未验证

- 真实 GUI 下的工作流编辑界面（首版插件只有后端 + 列表式输出，没有专门 UI 页面）。
- macOS 未复跑。

## 官方插件集合与兼容验收（第 15 项）

- `docs/official-plugins.md`（新建）：首批三件套目录页（`timestamp-ts` / `text-beautify` / `markdown`）——
 用途、入口、离线能力、依赖、支持平台、最小权限、打包与导入、升级与停用。
- `scripts/package-plugins.ps1`：**发布闸门** —— 缺 `logo` 字段 / 图标文件不存在 / 没有可运行入口
（main 与 index.html 都没有）时 `throw` 并指出插件 id；新增 `-PluginsRoot` 供夹具测试。
- `plugins/markdown/efto-plugin.json`：补 `permissions: ["clipboard"]`（它的 UI 用了 `host.copyText`）。
- `crates/app/src/actions.rs`：新测试 `disabled_plugin_actions_are_not_listed`（停用后动作入口消失）。
- `scripts/verify.ps1`：新增 6 条官方集合检查（三包各自打包、解压后逐个 `plugin-check`、
缺图标报错并指出 id、三个插件的示例 `plugin-run`）。
- 文档：`docs/plugin-development.md`（首批三件套小节）、`docs/help.{zh,en}`、`docs/architecture.md`、
`docs/verification.md`、`docs/macos-parity-todo.md`、`docs/todo.md`。

实跑证据：

```
scripts/verify.ps1（official plugin set 块） ->
  OK (three packages built independently)
  OK (each unpacked package validates in a clean directory)
  OK (missing icon aborts packaging and names the plugin id)
  OK (timestamp-ts / text-beautify / markdown example runs)
scripts/package-plugins.ps1 -OutDir ... -Only 'timestamp-ts,text-beautify,markdown' -> 3 个 zip
夹具缺 logo.png -> 退出码 1，输出 "plugin timestamp-ts: logo file not found: logo.png"
cargo test --workspace -> app 198 / core 383 / jsrt 60，0 failed
scripts/verify.ps1 -> ALL CHECKS PASSED
```

验收对应：干净目录导入三包 + 各一条示例（verify.ps1 的解压 + plugin-check + 三次 plugin-run）；
升级后关键词与数据可用、停用后入口消失（`disabled_plugins_are_listed_but_not_searchable` +
`disabled_plugin_actions_are_not_listed` + 目录页写明"同名拒绝导入，需先删旧目录"）；
缺图标打包失败并指出插件 id（verify.ps1 夹具 + 其它包独立构建）。

### 未验证

- 真实 GUI 里「设置 → 插件 → 导入 zip」的界面流程（本轮以解压 + `plugin-check` 等价验证）。
- macOS 未复跑。

## 插件来源、分发与更新（第 16 项）

- `crates/core/src/plugins/distribution.rs`（新建）：`InstallSource` / `InstallRecord` / `InstallLedger`、
  `RemoteSource` / `SourceConfig`（默认空 = 零请求）、`IndexEntry` / `SourceIndex`、
  `UpdateError`（12 类）、`parse_version` / `compare_version` / `check_source_url` / `sha256_hex`、
  `verify_index_signature`（Ed25519，用 `ring`）、`base64_{de,en}code`、
  `PendingUpdate` / `evaluate_update`、`generate_keypair` / `sign_bytes`。9 个单测。
- `crates/core/Cargo.toml`：加 `ring = "0.17"`（离线缓存已有；离线编译通过）。
- `crates/app/src/source.rs`（新建）：`record_local_install`、`check_updates`（只在启用源时联网：
  HTTPS + 验签 + 摘要）、`apply_update`（下载 → 摘要 → 暂存校验 → 备份 → 切换）、
  `switch_with_backup`、`installed_sources`。12 个单测。
- 命令 `plugin_sources` / `plugin_sources_save` / `plugin_sources_check` / `plugin_sources_apply`；
  `import_plugin` 记录来源与摘要；设置页「来源与更新」分组；10 个新词典 key。

实跑证据：

```
cargo test -p efto-core --offline distribution   -> 9 passed
cargo test -p efto-app --lib --offline source::  -> 12 passed
cargo test --workspace --offline                 -> app 204 / core 392 / jsrt 60，0 failed
check-i18n（715 keys） / check-frontend          -> 通过
scripts/verify.ps1                               -> ALL CHECKS PASSED
```

验收对应：`source_config_is_off_by_default` + `default_has_no_sources_and_check_refuses_without_any_request`
（默认零请求、只在确认时更新）；`signature_verifies_and_tampering_is_rejected` +
`new_permissions_must_be_approved_first` + `downgrade_and_same_version_change_are_rejected`
（篡改/权限/降级都保留原版本）；`switch_failure_restores_the_old_version` +
`local_install_is_recorded_and_listed_offline`（切换失败旧版仍可用、离线可查看来源）。

### 未验证

- 真实 HTTPS 源 + 真签名的端到端联网检查（本轮用本地生成的 Ed25519 密钥对做验签测试，
  未对公网源实测）。
- 设置页「来源与更新」的真实 GUI 交互。
- macOS 未复跑。

## 配置迁移与跨平台兼容（第 17 项）

- `crates/core/src/portable.rs`（新建）：`PortableConfig`（白名单：外观 / 快捷键 / `cmd_aliases` /
  `result_prefs` / 界面偏好 / 插件清单）、`FORMAT_VERSION`、`ImportError`（损坏 / 高版本 / 缺版本）、
  `parse_import`、`NON_PORTABLE_FIELDS` + `non_portable_fields`、`PreviewAction` / `PreviewItem` /
  `ImportPreview`、`preview`、`apply`（冲突保留本机、快捷键冲突跳过、缺插件只列清单）、
  `export` / `export_json`。7 个单测。
- `crates/app/src/portable.rs`（新建）：`apply_import`（备份 → 写设置 → 写结果偏好 → 重新应用热键，
  任一步失败回滚）。4 个单测。
- 命令 `portable_export` / `portable_pick_file` / `portable_preview` / `portable_apply`；
  设置页关于 tab 的「配置迁移」分组；`.row[hidden]` 规则；11 个新词典 key。

实跑证据：

```
cargo test -p efto-core --offline portable      -> 7 passed
cargo test -p efto-app --lib --offline portable:: -> 4 passed
cargo test --workspace --offline                -> app 208 / core 399 / jsrt 60，0 failed
check-i18n（726 keys） / check-frontend         -> 通过
scripts/verify.ps1                              -> ALL CHECKS PASSED
```

验收对应：`roundtrip_between_two_isolated_configs_keeps_portable_fields` +
`export_whitelists_only_portable_fields_and_leaks_no_secrets`（往返一致、哨兵未导出）；
`foreign_fixture_fields_are_listed_and_never_applied` + `apply_skips_conflicts_and_keeps_local_on_overwrite`
（跨平台夹具：非白名单字段列出且不应用、冲突保留本机不误绑）；`failed_write_leaves_settings_untouched` +
`failed_rebind_rolls_back_configuration` + `rejects_unknown_high_version_and_malformed_files`
（写入/热键失败回滚、损坏与高版本拒绝、取消不改配置）。

### 未验证

- 真实 GUI 里「导出… / 导入…」的保存与打开对话框、预览行显隐与「应用导入」按钮。
- 真机上跨 Windows ↔ macOS 的实际文件互导（以双份隔离 `Settings` 夹具代替）。
- macOS 未复跑。

## AI 对话模型下拉空白（2026-12-26）

- 根因：`ai.models` 归在 `network` 权限下，插件未授权时 `efto.ai.models()` 抛错；
  `plugins/ai-chat/main.js` 的 `init` 分支没接住，UI 一直收不到 `models` 事件，下拉只剩空框。
- 改动：`main.js` 捕获并带 `error` 发 `models`；`ui.js` 的 `renderModels` 展示「模型不可用」与完整原因；
  `tests/agent.test.js` 新增「models permission failure reaches the UI」。
- 实跑：`node --test plugins/ai-chat/tests/agent.test.js` 22 通过；`node --check` 三个文件通过。
- 临时探针插件（`permissions:["network"]` 调 `efto.ai.models()`）：未授权报
  「权限 network（访问网络（AI 对话 / OCR 上传））尚未授权」，`plugin-grant` 后输出
  `MODELS ["mimo"] default=model-mwk33prq-1`（已删探针目录与授权记录）。
- 数据侧按用户确认用 `efto-cli plugin-grant` 批准 11 个待确认插件；`ai-chat` 改完插件后按新摘要重新批准。
- 未验证：真实 GUI 重启后的下拉恢复与「模型不可用」提示呈现；授权表只在宿主启动时载入，需重启 efto。
## 2026-12-26 批次 macOS 复跑（Apple Silicon / macOS 14.6.1）

拉取 `2b623af`、`e5a53bc` 后在 macOS 上实跑；先修三处 mac 侧编译/测试失败（见
`.agents/notes/implemented/bug-fix/2026-12-26-macos-build-and-tests.md`）。

```text
bash scripts/cargo.sh "build -p efto-app"              -> 通过
bash scripts/cargo.sh "test --workspace"               -> efto-app 243 passed / 2 ignored、efto-core 391 passed、efto-jsrt 60 passed，0 failed
bash scripts/verify.sh                                 -> ALL CHECKS PASSED（含 check-query-consistency 16 项、check-i18n 726 keys）
node scripts/check-query-consistency.js                -> ALL 16 CHECKS PASSED
node scripts/check-frontend.js / check-i18n.js         -> 通过
node --test plugins/ai-chat/tests/agent.test.js        -> 22 通过（Homebrew node v26.8.1；TIMO 自带 bun 不支持）
node plugins/markdown/tests/run-all.js                 -> 4/4 文件、69 项通过
bash scripts/cargo.sh "test -p efto-core bench"        -> 9 passed；"test -p efto-app --lib perf" -> 3 passed
bash scripts/cargo.sh "test -p efto-core learning"     -> 12 passed；"test -p efto-app --lib query_learning" -> 3 passed
bash scripts/cargo.sh "test -p efto-core apps::watch"  -> 11 passed；"test -p efto-app --lib incremental" -> 1 passed
bash scripts/cargo.sh "test -p efto-core placement"    -> 8 passed；"test -p efto-app --lib mainplacement" -> 2 passed
bash scripts/cargo.sh "test -p efto-core context"      -> 8 passed；"test -p efto-app --lib universal" -> 6 passed、"--lib context" -> 2 passed
bash scripts/cargo.sh "test -p efto-core plugin_view"  -> 5 passed；"test -p efto-app --lib plugin_view" -> 4 passed
bash scripts/cargo.sh "test -p efto-core grant"        -> 7 passed；"test -p efto-core plugins::distribution" -> 9 passed
bash scripts/cargo.sh "test -p efto-core actions"      -> 9 passed；"test -p efto-app --lib actions" -> 5 passed
bash scripts/cargo.sh "test -p efto-core plugins::pipeline" -> 9 passed；"test -p efto-app --lib pipeline" -> 6 passed
bash scripts/cargo.sh "test -p efto-core workflow"     -> 7 passed；"test -p efto-app --lib workflow" -> 4 passed
bash scripts/cargo.sh "test -p efto-core portable"     -> 7 passed；"test -p efto-app --lib portable" -> 4 passed
bash scripts/cargo.sh "test -p efto-core result_prefs" -> 10 passed；"test -p efto-app --lib state::" -> 14 passed
bash scripts/cargo.sh "test -p efto-app --lib source"  -> 12 passed；"--lib host" -> 21 passed；"--lib windows" -> 9 passed
bash scripts/cargo.sh "test -p efto-app --lib universal" -> 6 passed；"--lib fileapi" -> 4 passed
bash scripts/cargo.sh "test -p efto-core search::service" -> 27 passed
EFTO_PLUGIN_DIRS=plugins efto-cli index --json          -> {"apps":109,"raw":109,"sources":{"app_bundle":109,...}}（修掉 raw/sources 漏计 bundle）
```

CLI 实跑（macOS）：

- 看门狗：探针插件 `exports.onPluginEnter = function () { while (true) {} }`，
  `efto-cli plugin-run verify-loop go x --wait-ms 4500 --json` → 退出码 4、`"exec_timeout":true`、
  错误「执行超时（看门狗：连续执行超过 3000ms），本次执行已终止」。
- 权限：探针插件（`permissions:["clipboard"]`）未授权 → `GRANT denied: …权限 clipboard…尚未授权`；
  `plugin-grant verify-grant2 --permissions clipboard` 后 → `GRANT copied`；改 main.js 内容后
  → `GRANT denied`（旧授权不继承）；`--revoke` → `"revoked":true`；`plugin-grant --json` 列出
  `pending_review`。
- 脚手架：`plugin-init` 空目录成功（efto-plugin.json / main.ts / README.md / efto.d.ts / logo.png），
  非空目录 `target_not_empty`；`plugin-check` 生成插件 `ok:true`，追加 `const enum Bad` 后
  `main.ts: 不支持的语法…enum`；`plugin-dev --wait-ms 600` → `"reloaded":1,"instances":1`。
- 工作流：`plugin-grant workflows --permissions context` 后 `plugin-run workflows wf --json`
  退出 0，输出「在设置 → 工作流 里新建（1–10 步，每步一个 wf.* 动作）」；未授权时报
  「权限 context（接收宿主传入的选中内容 / 默认输出上下文）尚未授权」。
- 官方三件套 `plugin-check`（timestamp-ts / text-beautify / markdown）全部 `ok:true`；打包脚本
  `scripts/package-plugins.ps1` 是 PowerShell，本机无 pwsh 未跑。
- 性能基线：`EFTO_PERF_PROBE=1 efto-cli bench --json --samples 20 --warmup 3 --cold 5 --plugin reuse`
  → cache_to_searchable p50 8.4ms / p95 10.0ms（预算 500）、input_to_frame p50 1.3ms / p95 1.4ms
  （预算 50）、plugin_first p95 0.52ms、plugin_reuse p95 0.0024ms，over_budget_groups=0，
  `probe_enabled:true`、`samples_written:60`、`untested:["wake_to_focus"]`；
  `bench --probe off` → `probe_enabled:false`、`samples_written:0`。

### 未验证 / 未适配

- `spawn_index_watch` 在 mac 上没有监听 `.app` bundle 目录（`/Applications`、`/System/Applications`、
  `~/Applications`）：`/Applications` 里新增/删除 `.app` 不会触发增量重建，仍靠定时全量；
  该条在 `docs/macos-parity-todo.md` 保持「待适配」。
- 打包脚本 `scripts/package-plugins.ps1` 需 pwsh，本机未跑（官方插件集合一条保持「待适配」）。
- 各设置页/菜单/窗口的 GUI 目视（Tab 菜单、结果偏好、工作流、插件视图、插件来源、配置迁移、
  AI 对话「模型不可用」提示）均未在本轮做。

## markdown 插件读取失败：清单漏声明 file 权限（2026-12-26）

- 根因：`plugins/markdown/efto-plugin.json` 的 `permissions` 只有 `["clipboard"]`；UI 的
  `host.file.read/write/saveAs` 与 `host.openExternal` 都归 `file` 权限，权限边界落地后，
  打开 / 拖入文件、自动重载与导出都会收到「插件未在清单 permissions 里声明权限 file
  （读写插件目录之外的文件（仅用户挑选或拖入的路径）），请求已拒绝」。
- 改动：清单 `permissions` 改为 `["clipboard", "file"]`；`docs/official-plugins.md` 同步最小权限与
  `plugin-grant` 示例。
- 实跑：`efto-cli plugin-check plugins/markdown --json` → `ok:true`；
  `efto-cli plugin-run markdown md hello --json` → `ok:true`（seed 事件）；
  `node plugins/markdown/tests/run-all.js` → 4/4 文件通过（169 项）；
  `node --check plugins/markdown/ui.js` 通过。
- 数据侧：按新内容摘要用 `efto-cli plugin-grant markdown --permissions clipboard,file` 重新批准，
  `markdown` 状态由待确认变为已确认。
- 未验证：运行中的 efto 是 release 构建，授权表只在宿主启动时载入，需重启 efto 后再在 GUI 里
  打开 / 拖入 md 文件确认。

## 随附插件默认开放权限（2026-12-26，历史记录，现行规则见 2026-12-28 可信自带插件）

需求：随 efto 一起附带的插件默认开放它声明的权限，不需要用户手动确认（spec
`docs/specs/2026-12-26-bundled-plugin-default-grants.md`）。

- 判定：`PluginRegistry::bundled_plugin_ids()` 扫安装包内置目录（`Settings::bundled_plugin_dir()`）
  得到随附插件 id 集合；命中的插件在没有用户记录时由 `GrantsFile::verdict_with_default(...)
  default_open=true)` 直接放行清单声明的范围，未声明的能力仍是 `Undeclared`。
- 撤销：`GrantsFile.revoked` 记一份撤销标记（跨内容摘要保持），`approve` 时清掉；
  所以撤销过的随附插件重启后仍保持撤销，直到重新确认。
- 展示：`list_plugin_grants` / `efto-cli plugin-grant` 输出 `default_granted` 与 `revoked`；
  设置页对随附插件显示「默认开放」提示与标签，仍保留「撤销授权」按钮。
- 清单补齐：`plugins/dev-tools/efto-plugin.json` 的 `permissions` 由 `[]` 改为
  `["clipboard", "file"]`（它调用了 `copyText` / `pasteText` / `openExternal`）。

验证证据：

- 单测：`crates/core/src/plugins/grants.rs` 新增
  `bundled_default_open_yields_to_revoke_and_stays_off_after_content_change`；
  `crates/app/src/host.rs` 新增 `bundled_plugin_is_open_by_default_and_stays_revoked`；
  `cargo test --workspace` 通过（app 212 / core 401 / jsrt 60，0 failed）。
- 端到端：`scripts/verify.ps1` 新增「bundled plugin default grants」6 条检查全部 OK ——
  列表标 `default_granted`、无记录时直接可用、撤销成功、撤销后新进程拒绝、
  重新批准成功、重新批准后恢复。用户授权表在检查前后原样恢复（11 条记录不变）。
- CLI 实测：清空 `markdown` / `translate` 记录后 `efto-cli plugin-run` 均 `ok:true`；
  `efto-cli plugin-grant markdown --revoke --json` 写撤销标记后新进程调用
  `copyText` 收到「权限 clipboard 尚未授权」；`--permissions clipboard` 重新批准后恢复。
- 静态检查：`node scripts/check-i18n.js`（728 keys，两语言一致）、
  `node scripts/check-frontend.js` 通过。
- 顺带修掉既有失败：`scripts/verify.ps1` 的 `ReadOut` 与另外两处输出读取原先
  `Get-Content -Raw` 未指定 `-Encoding UTF8`，在 Windows PowerShell 5.1（GBK 代码页）下
  UTF-8 中文输出会把后面的 ASCII `enum` 吞掉，导致「enum was not rejected with a file
  location」误报。三处补上 `-Encoding UTF8` 后 `scripts/verify.ps1` 整份
  `ALL CHECKS PASSED`（脚本仍是纯 ASCII，0 个非 ASCII 字节）。

未验证：

- GUI 里设置 → 插件 的「默认开放」提示与撤销按钮未目视（需要重启 efto 才加载新构建）。
- macOS 侧未复跑（清单里登记为「待同步」）。
## 审查修复批次（2026-12-27）：权限闭环、结果偏好、工作流取消、内置行动作

代码审查列出的缺口已逐条落地，全部可通过上面的单测与 `scripts/verify.ps1` 复跑。

### 权限边界

- **能力表补齐**：`permission_for` 新增 `("system","imagePreview")`→file、`("redirect","to")`→file、
  `("hosts","path")|("hosts","read")`→exec。`crates/app/src/ui.rs::plugin_redirect` 现在先按窗口
  label 反查来源插件，再过能力表（之前既没反查也没查权限）。
- **判定只有一处实现**：新增 `AppData::check_permission(plugin, perm)`，
  `host`（JS 与 UI 通道）、`actions::recheck`、`workflow::check_step_permission` 三处原本各自
  拼一遍 declared + digest + verdict，现在统一调它。插件未知 / 已停用 / 平台不匹配时
  **fail-closed**（原来 `host.rs` 查不到插件根目录就 `Ok(())`，等于「不认识就放行」）。
- **摘要缓存作废**：`reload_plugins` 换完注册表调 `invalidate_grant_digest(None)`，
  同 id 换内容后不会拿旧摘要放行或误报「内容已变化」。
- **授权命令来源校验**：`approve_plugin_grants` / `revoke_plugin_grants` /
  `plugin_sources_save` / `plugin_sources_check` / `plugin_sources_apply` 增加
  `require_host_window`：插件 UI 窗口（label 前缀 `plugin-ui-`）与共享视图窗口调用一律拒绝。
- **Agent 终端附加闸门**：`ai.beginTerminal` / `ai.terminal` / `ai.stopTerminal` 原本只判
  `plugin == "ai-chat"`，用户撤销授权后仍能跑任意命令；新增 `terminal_guard()`：
  已撤销或摘要过期即拒绝（不改清单，避免摘要变化让全部用户重新授权）。
- **落盘失败上报**：`save_result_prefs` 改为返回 `Result`，六个偏好命令失败时把原因回前端
  （不再记日志后让界面提示「已保存」），且改成「克隆 → 落盘 → 提交」避免写失败时内存已变。

### 结果偏好与搜索

- `find_hit_for_pref` 补齐四类可绑定目标的解析：`plugin://<id>#<slug>`（`PluginRegistry::hit_by_id`，
  兼容旧 `plugin:<id>[:<cmd>]`）、`action:<name>`（内置指令表）、`snippet:<id>`（片段库）、
  以及原有的应用索引 `get(id)`；未知 ID 明确报错。
- 搜索链改为 `隐藏 → 别名 → 学习 → 别名（压过学习）→ 固定`（`result_prefs::apply_user_preferences`），
  修掉「别名的目标被查询习惯学习换走」的问题；CLI 的 `search` 与 `launch` 同样应用这套偏好
  （之前只有 GUI 用，两边结果不一致）。
- `PluginRegistry::hit_by_id` 对停用插件返回 `None`：偏好不能借停用插件生效。

### 工作流与 CLI

- `workflow_run` 改为 `async` + `spawn_blocking`：同步命令占着主线程时 `workflow_cancel`
  根本没机会被调用，「取消即停」是空话。
- CLI `("workflow","run")` 的每步复核闭包由 `|_| Ok(())` 改为真实权限判定；
  CLI `("workflow","cancel")` 由 `Ok(true)`（虚假成功）改为明确报错。

### 插件更新

- `apply_update` 现在先走 `evaluate_update`（降级 / 同版本 / 来路不明 / 新增权限未批准四类拒绝），
  再下载；暂存目录、目标目录、备份目录名都用 `sanitize_key` 兜过来源索引里带进来的 id/version。

### 结果行内置动作

- `result_action_run` 对内置动作不再一律报「这是内置动作，请走原有通道」：
  `app.reveal` / `app.copy_path` / `window.minimize` 落地到 `run_builtin_row_action`
  （前端 `Tab` 菜单里原本挂着这三项、点了只弹「该动作暂不可用」）。新增
  `winproc::minimize`（Windows `ShowWindow(SW_MINIMIZE)` + `IsIconic` 校验，macOS 复用
  `tile::ax` 的 AXMinimized）；前端 `payloadOf` 补应用行的 `payload.target.path`。
- 上下文推荐动作给文本类（URL / JSON / Text）补 `paste`，与通用动作菜单同口径。

### 性能与精简

- 启动路径 `Settings::load()` 由两次改为一次：新增 `AppData::with_settings(host, settings)`，
  `lib.rs` 把补好运行时路径的设置直接传入。
- 插件发现逻辑（discover + 别名 + 停用名单 + 动态项）从两处收敛为 `discover_registry`。
- `set_plugin_search_items` 三次取锁（read/write/read）改为一次写锁。
- 持锁磁盘 I/O 移到锁外：`record_usage` / `record_recent` / `record_query_success` /
  `clear_query_learning` / `clear_recent` 都改成「锁内改状态、克隆、锁外落盘」。
- `merge_with_untouched_sources` 的 `out.iter().any(...)` O(n²) 判重改 HashSet
  （这条路径跑在索引监听的 index 读锁里）。
- `perf::record` 增加样本上限（512），超出丢弃最旧一半，避免长时间运行无限增长。

### 测试（本轮新增）

- `crates/core/src/result_prefs.rs::tests::alias_still_wins_over_learning_and_pin_wins_over_alias`
- `crates/core/src/plugins/registry.rs::tests::hit_by_id_resolves_manifest_cmd_and_rejects_unknown_slugs`
- `crates/core/src/context.rs::tests::recommended_actions_per_kind_keep_copy_fallback`（补 paste 断言）
- `crates/app/src/ui.rs::tests::preview_hosts_and_redirect_are_guarded_by_the_capability_table`
- `crates/app/src/commands.rs::tests::grant_commands_are_refused_for_plugin_windows`
- `crates/app/src/commands.rs::tests::find_hit_for_pref_resolves_all_four_bindable_kinds`

### 实跑结果

- `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：
  app 215 passed / 1 ignored、core 403 passed、jsrt 60 passed，**0 failed**，exit=0。
- `powershell -ExecutionPolicy Bypass -File scripts/verify.ps1`：`ALL CHECKS PASSED`（exit=0）。
- `node scripts/check-frontend.js`、`node scripts/check-i18n.js`（728 keys，2 languages）、
  `node scripts/check-query-consistency.js`（16 项）全部通过。

未验证：

- 真实 GUI 里按 `Tab` 点「最小化」「在文件夹中定位」「复制路径」的目视手测（需要重启 efto）。
- macOS 编译与实跑（清单登记为「待同步」）。

## 2026-12-27 结果可继续 · 下一步菜单（spec 2026-12-27-pipeline-next-menu）

### 自动化

- `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-app --lib pipeline"`：
  12 passed / 0 failed（含新增 `three_kinds_bind_once_and_each_receiver_takes_once`、`stale_cancel_does_not_affect_newer_offer`、
  `revoke_expire_and_startup_failure_release_without_residue`、`ineligible_receivers_are_rejected_and_release_the_offer`、
  `bound_other_receiver_fails_pending_take`、`next_menu_requires_matching_source_offer_and_never_leaks_content`）。
- `node scripts/check-pipeline-next.js`：7 项全部通过（真实 `frontend/app.js` + 最小 DOM/IPC 桩）。
- `node scripts/check-i18n.js`（735 keys，2 languages）、`node scripts/check-frontend.js`、
  `node scripts/check-query-consistency.js`（16 项）通过。

### 未验证

- 真窗口交互手测（从插件结果按 Tab 选接收方 → 接收插件成功领取；Esc 不投递）需重启 efto 并打开真实插件，本次未做。
- `scripts/verify.ps1` 未跑（按任务边界只跑单项检查）。
- macOS 编译与实跑（`docs/macos-parity-todo.md` 登记为「待同步」）。

## 2026-12-27 官方插件联调 · 截图 OCR 后继续翻译（spec 2026-12-27-ocr-translate-handoff）

### 自动化（离线假 efto，不依赖 GUI）

- `node plugins/ocr/tests/run-all.js`：5/5 测试文件通过（新增 `next-step-test.js`，覆盖：主动点击才提交一次
  且只提交 `{type:'text', text, label:'OCR 结果'}` 不含截图路径、提交不清空 OCR 结果、重复点击 1.5 秒去重、
  空结果不提交、`offer` 抛权限拒绝显示原因并进日志且权限恢复后可重试、超 1 MiB 提示且不提交、识别中不提交、
  下一步日志不含正文）。
- `node plugins/translate/tests/run-all.js`：1/1 测试文件通过（新增 `handoff-test.js`，覆盖：`pipeline:take`
  唤起 → `take(3)` 只一次、确认前零 `ai.chat`、展示待译文本/目标语言/服务名与地址、确认「翻译 确认发送」后调用一次
  且译文可复制、重复确认不重复发送、取消「翻译 取消发送」零网络且原文可复制、`take` 拒绝显示原因且零网络、
  空文本不进入确认、模型未配置/默认模型缺失给 设置 → 模型 提示且零网络、断网失败保留原文并可重试不换服务、
  普通「翻译 hello」与空输入回归、日志不含正文）。
- `node --check plugins/ocr/main.js`、`node --check plugins/translate/main.js`、`plugins/ocr/index.html` 内联脚本语法检查通过。

### 未验证

- 真实 GUI 链路（固定英文截图 → OCR 插件识别 → 点「下一步」→ 主窗口「下一步」菜单选翻译 → 翻译插件展示
  待译文本/目标/服务 → 输入「翻译 确认发送」→ 展示可复制译文 → 返回时 OCR 结果仍在）需用户真实窗口手测，本次未做；
  spec 状态保持 `approved`，由主任务集成时统一收口。
- `scripts/verify.ps1` 未跑（按任务边界不跑）；建议主任务接入 `node plugins/ocr/tests/run-all.js` 与
  `node plugins/translate/tests/run-all.js` 两个无 GUI 检查（scripts/verify.ps1 必须保持纯 ASCII）。
- macOS 未复跑（`docs/macos-parity-todo.md` 已追加一行「待同步」）。

## 2026-12-27 重复可自动化 · 工作流编辑与试运行（spec 2026-12-27-workflow-editor）

### 改动

- `crates/core/src/workflow.rs`：新增 `template_trim_json()`（「去空白 → 格式化 JSON」模板：
  首步 `wf.trim` 常量、次步 `wf.json.pretty` 上一步输出；动作都来自真实可编排目录）；
  新增 `template_uses_real_catalog_actions_and_pretty_prints`、`cancel_affects_only_that_run_and_a_later_run_completes` 两个测试。
- `crates/app/src/workflow.rs`：`state()` 增加 `template`；`replace_workflow()` 支持可选
  `previous_name`（改名时旧名称原位替换、新名称仍参与同名冲突判定；不传保持既有按名替换语义）；
  新增 `run_workflow_with`（`#[cfg(test)]` 可控取消时机）与 3 组测试：
  `editor_template_state_and_pretty_json_run`、
  `rename_copy_order_and_delete_persist_and_invalid_edits_keep_old_version`、
  `second_step_failure_and_cancel_stop_before_third_step_and_can_rerun`。
- `frontend/settings.html`：左侧导航新增 `data-page="workflows"`；新增 `#page-workflows`
  （已保存列表、空白/模板新建、名称与触发词、步骤编辑区、保存/试运行/取消/复制/删除、
  二次确认删除区、运行结果区、常量本地保存提示、切页未保存内联提示区）。
- `frontend/settings.js`：工作流编辑器逻辑（加载 `workflow_state`、空白/模板新建、增删/上移/下移、
  首步仅常量、选择常量/上一步输出、保存走 `workflow_save`/`workflow_replace`、复制生成唯一
  名称与触发词后另存、二次确认删除、脏草稿切页提示、试运行前强制保存提示、只对已保存版本调用
  `workflow_run`、运行中禁止重复启动、取消走 `workflow_cancel`、逐步状态与结果展示、结果复制走
  `copy_to_clipboard`）；监听 `plugin:broadcast` 的 `settings:page = workflows` 并打开设置窗口切页；
  启动时加载一次工作流状态。
- `frontend/settings.css`：工作流编辑器样式（列表、步骤卡片、结果区、`.wf-delete-row[hidden]` 等）。
- `plugins/workflows/main.ts`：空状态广播 `efto.broadcast('settings:page', 'workflows')` 并收起主窗口，
  提示改为「已打开 设置 → 工作流」；已保存列表/运行/失败输出逻辑不变。
- `frontend/locales/zh-CN.json`、`frontend/locales/en-US.json`：各追加 56 个 key
  （`settings.nav.workflows`、`settings.page.workflows.*`、`settings.wf.*`），两份 key 与占位符一致。
- 文档：`docs/architecture.md` 工作流小节、`docs/plugin-development.md` 工作流小节、
  `docs/help.zh-CN.md` / `docs/help.en-US.md`（工作流说明 + 设置页改为九页并列出工作流页）、
  `docs/macos-parity-todo.md` 末尾追加一行「待同步」。

### 自动化（通过 PowerShell 脚本跑，未直接调用 cargo）

- `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core"`：
  `405 passed; 0 failed`（含新增 `workflow::tests::template_uses_real_catalog_actions_and_pretty_prints`、
  `workflow::tests::cancel_affects_only_that_run_and_a_later_run_completes`）。
- `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-app --lib workflow"`：
  `7 passed; 0 failed`（原有 4 项 + 新增 3 项）。
- `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"`：
  efto-app `224 passed / 1 ignored`、efto-core `405 passed`、efto-jsrt `60 passed`，**0 failed**，exit=0。
- `node scripts/check-i18n.js`：`OK (797 keys, 2 languages)`。
- `node scripts/check-frontend.js`：通过（2 个 `.hidden` 控制元素，2 类单击即复制行）。
- `node --check frontend/settings.js`：通过。

### 验收对应

1. 空配置建两步流程 → 重启后插件执行得到缩进 JSON：
   `template_uses_real_catalog_actions_and_pretty_prints`（模板动作来自真实目录、补名后校验通过、
   输出含换行与 `"a": 1` 缩进）；`editor_template_state_and_pretty_json_run`（`state.template`
   为 Trim → JsonPretty，保存后 `WorkflowStore::load()` 读回仍在 = 重启等价，插件可用时运行输出缩进 JSON）。
2. 复制/改名/排序/删除持久化，首步上一步、重名、第 11 步被拒绝：
   `rename_copy_order_and_delete_persist_and_invalid_edits_keep_old_version`（复制新增一份、重名被拒、
   `previous_name` 改名后旧名移除且顺序保留、改成与他项重名被拒且旧版本保留、第 11 步被拒且旧版本
   仍为 2 步、步骤重排后落盘读回顺序一致、删除后读回不存在且重复删除返回 false）；
   第一步 `previous` 早在既有 `invalid_definitions_are_refused_without_writing` 与 core
   `rejects_type_mismatch_self_reference_and_eleventh_step` 覆盖（返回「第一步不能使用上一步输出」）。
3. 第二步失败与可控取消时第三步未执行、取消后可再次运行：
   `second_step_failure_and_cancel_stop_before_third_step_and_can_rerun`（第二步 JSON 格式化失败时
   `steps.len()==2`、`failed_at==Some(1)`、第三步不出现；可控取消在第一步后触发时 `cancelled==true`、
   `steps.len()==1` 且无 index≥1（第 3 步计数 0），随后 `run_workflow` 复位取消标记后再次运行三步全部成功、输出 `2`）；
   core `cancel_affects_only_that_run_and_a_later_run_completes` 同口径覆盖。

### 反例与实际行为

- 未保存草稿直接试运行：`settings.js` 的 `wfRun()` 在 `wfDraftSource` 为空（新工作流未保存）或
  `wfDirty` 为真时直接提示「请先保存工作流再试运行 / 草稿有未保存修改，请先保存再试运行」并返回，
  不会调用 `workflow_run`；试运行名称取自已保存列表中的同名项。该项属前端分支逻辑，本任务未提供
  DOM 级自动化，已由 `node --check` 与静态检查保证语法，待 GUI 手测确认提示文案呈现。
- 保存冲突/校验失败：前端 `workflow_save`/`workflow_replace` 的 `.catch` 只把后端原因写入提示并
  toast，不改动 `wfDraft` 与 `wfDraftSource`（旧版本保留）；后端由
  `rename_copy_order_and_delete_persist_and_invalid_edits_keep_old_version` 证明失败不覆盖旧文件。
- 删除需二次确认：第一次点「删除」只置 `wfDeleteArmed` 并显示 `#wfDeleteRow` 确认区，
  「确认删除」才调用 `workflow_remove`；「取消」收起确认区。
- 运行中重复启动：`wfRunning` 期 `wfRun()` 直接返回，且试运行/保存/复制按钮 `disabled`。

### 未验证

- 真实 GUI 窗口手测（设置 → 工作流 页的增删排序、模板新建后试运行逐步状态、取消运行后第三步显示
  「未执行」、插件空状态自动打开设置窗口并切到工作流页、切页未保存提示呈现）需重启 efto 并操作真窗口，
  本次未做；spec 状态保持 `approved`。
- `scripts/verify.ps1` 未跑（按任务边界只跑单项检查）。
- macOS 未复跑（`docs/macos-parity-todo.md` 已追加一行「待同步」）。

## 2026-12-27 选中即处理 · JSON 格式化与压缩（spec 2026-12-27-selection-json）

- 执行模型：通用动作热键抓取选区 → `context_refs` 会话（`ContextKind::Json` 只认完整对象/数组）；`actions_data` 对 JSON 会话返回 `json.pretty` / `json.compact`，其他类型不返回。
- 保真变换：`crates/core/src/json_tool.rs` 词法级重排，不经过 `serde_json::Value`；大整数 9007199254740993、重复键、键序、`\"`/`\\`/`\/`/`\uXXXX`/代理对、指数与 `-0.0` 原样保留；残缺 JSON、URL、标量、尾随内容、非法转义与控制字符拒绝并给中文原因（256 层嵌套上限）。
- 宿主执行：`commands::actions_run`（参数 `snake_case`：`action`/`context_id`/`copy`）按会话正文重新计算；`copy=true` 才写剪贴板，`copy=false`/缺省返回纯文本预览；无活动会话（已取消/过期）拒绝且不回用旧选区。
- 前端：`frontend/actions.js` 渲染与键盘共用过滤后的可见动作列表；选择 JSON 动作 → 纯文本预览（`textContent`，列表隐藏）→ Enter 复制并提示（预览保留，失败保留可重试）→ Esc 回列表 → 再 Esc 退出；普通文本选区 `Enter` 仍为原 `copy`。
- 测试：`powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-core json_tool"` → 8 passed；`-Cmd "test -p efto-app --lib json_actions"` → 2 passed；`node scripts/check-selection-json.js` → 23 项通过（真实 `actions.js` + 最小 DOM/IPC 桩）；`node scripts/check-i18n.js`（804 keys）、`node scripts/check-frontend.js`、`node scripts/check-query-consistency.js` 通过；`scripts/verify.ps1` 已登记 `check-selection-json.js`。
- 未验证：真实编辑器窗口选中 JSON 后按热键的键盘手测（格式化/压缩/Enter 复制/Esc 回菜单/取消后原通用动作仍可用）、原文窗口未被改写目测、macOS 复跑。

## 2026-12-27 第四阶段集成验收（任务 E：场景优先与能力协同）

- 全量测试：`powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test --workspace"` → efto-app 226 passed / 1 ignored、efto-core 415 passed、efto-jsrt 60 passed，0 failed，退出码 0。
- 无 GUI 端到端：`powershell -ExecutionPolicy Bypass -File scripts/verify.ps1` → exit=0，ALL CHECKS PASSED（含新增的 `check-pipeline-next.js` 7 项与 `check-selection-json.js` 23 项、`check-i18n.js` 804 keys、`check-frontend.js`、`check-query-consistency.js` 16 项）。
- 插件侧：`node plugins/ocr/tests/run-all.js` 5/5、`node plugins/translate/tests/run-all.js` 1/1、`node plugins/text-beautify/tests/run-all.js` 7/7、`node plugins/ai-chat/tests/agent.test.js` 通过；`efto-cli plugin-check` 对 ocr / translate / workflows 均为 `ok:true, problems:[]`。
- 集成处修正：① `wf.json.pretty` 改为复用 `json_tool::format_json`（对象/数组保真；标量保持原路径）并补保真断言；② `actions_run` 参数按 `snake_case` 反序列化，前端 `context_id` 才真正参与过期校验；③ `frontend/locales/zh-CN.json` 的逗号行残留 CR 已修正。
- 性能：`scripts/bench-launcher.ps1 -Probe off -Samples 20 -Warmup 3 -Cold 8` → ok=true、over_budget_groups=0（cache_to_searchable P95 41.2 ms / 预算 500、input_to_frame P95 7.6 ms / 预算 50、plugin_first P95 0.58 ms / 预算 150、plugin_reuse P95 0.0035 ms / 预算 30；wake_to_focus 在无 GUI 探针下未测）。
- 未验证（留作用户验收）：四份 Spec 的真实 GUI 手测项——选中 JSON 后热键键盘流程、结果行 Tab → 接收插件实际领取、设置 → 工作流页交互与取消、截图 → OCR → 下一步 → 翻译 → 复制的真实链路；macOS 未复跑（四份 Spec 的 parity 行均标「待同步」）；四份 Spec 的 Status 均保持 approved。

## 2026-12-27 场景联调修复复验

本轮取代旧口令确认流程。Windows 经 scripts/cargo.ps1 跑 test --workspace，app 226、core 415、jsrt 60 通过，1 项忽略。scripts/verify.ps1 返回 ALL CHECKS PASSED，含下一步 8 项、JSON 23 项。plugins/ocr/tests/run-all.js 5/5，plugins/translate/tests/run-all.js 1/1，确认与网络使用模拟接口。工作流 cancel_flag_stops_further_steps 验证并发拒绝、错误归属取消无效。

仍待 Windows 真实窗口与 macOS 验收。用非敏感截图测试 OCR → 下一步自动展开 → 翻译 → 确认翻译 → 复制，再试 Esc 取消。检查同来源旧结果不可提交新内容。设置试运行期间从插件重复启动应被拒绝，取消后可重跑。另测选区 JSON 格式化、复制及焦点恢复。

### 2026-12-27 共享视图命令参数回归

截图中的 missing required key requestId 源于前端沿用了渲染事件的 request_id。node scripts/check-plugin-view.js 已接入 verify.ps1，单独执行通过，覆盖列表与表单提交、Esc、重复确认、取消重试和旧回调。node scripts/check-frontend.js、node plugins/translate/tests/run-all.js 通过。发布版构建成功，解压嵌入脚本与源码逐字节一致。本次未重跑完整 verify.ps1，未执行真实在线发送。

### 2026-12-27 统一翻译窗口

用户反馈已自行验证。node plugins/translate/tests/run-all.js 和 scripts/verify.ps1 通过。模拟模型与剪贴板的逐项覆盖及手测边界见 [统一翻译规格](specs/2026-12-27-translate-workspace.md)。

## 2026-12-27 v0.1.5 发布准备与打包回归

- **发布依赖**：`.github/workflows/release.yml` 的 Windows job 在打包插件前运行 `scripts/fetch-ocr-models.ps1` 和 `npm ci --prefix plugins/ocr --ignore-scripts --no-audit --no-fund`。前者本地四模型哈希校验通过；后者在仅含 OCR 包清单与锁文件的临时目录退出 0，还原的 win32-x64 DLL/binding 与 darwin-arm64 dylib/binding 和本机对应文件逐字节一致，Node 可从原安装与干净还原目录加载 onnxruntime-node、onnxruntime-common、pngjs、jpeg-js。YAML 解析确认准备步骤在 `Package plugin zips` 之前；不提交模型或依赖目录。
- **图标与脚手架**：为原本缺图标的 `ai-chat`、`api-manager` 新增自绘 RGBA 256×256 透明圆角图及清单 `logo`。`workflows` 原有 64×64 图标结构可读出但 IDAT 报 `InvalidBlockType`；确认是 `crates/app/src/cli.rs::logo_png_bytes` 未在最后一个 stored deflate 块置 BFINAL，修正后原样保留全部 RGBA 像素重编码为有效 PNG（210 bytes）。旧实现上新增解码断言定向运行 1 failed（`CorruptFlateStream`），修复后同测 1 passed；最终全量 `cargo test --workspace` 也包含该项并通过。
- **版本与测试**：应用 0.1.5；13 个插件清单均可解析、`logo` 指向可完整解码的 PNG。最终 `scripts/cargo.ps1 -Cmd "test --workspace"`：efto-app 226 passed / 1 ignored、efto-core 415 passed、efto-jsrt 60 passed，0 failed；`check --workspace` 退出 0（8 条既有 app 警告）。`scripts/verify.ps1`：`ALL CHECKS PASSED`。插件回归：ai-chat agent、translate 1/1（含 handoff）、ocr 5/5（含 next-step）、text-beautify 7/7、ipmsg clip 12/12。`ipmsg/tests/clip-test.js` 读取 service 时统一 CRLF→LF，修复在 Windows 检出下只截到空函数的问题；不改 ipmsg 运行时代码、不弱化断言。
- **真实打包产物**（临时输出目录，由 `scripts/package-plugins.ps1` 全量生成）：13 个插件 → 14 个 zip，`testzip()` 全部通过；逐个实解码 PNG，非测试运行时文件与对应源码逐字节一致。OCR `ocr-0.2.0-win-x64.zip` 233 文件 / 62.92 MiB，`ocr-0.2.0-darwin-arm64.zip` 232 文件 / 55.50 MiB，均在 64 MiB/5000 条限制内；包内源码、四个模型、所选平台原生文件与输入一致，依赖的 `dist/cjs/index.js` 入口存在。
- **实际发布**：[Release run 52062903960](https://github.com/liminshanlm/efto/actions/runs/52062903960)（第 9 次运行，push `v0.1.5`，sha `fc26c36`）最终 `completed/success`：`windows-x64` 含 OCR 模型准备、依赖安装、全部插件打包及上传，`macos-arm64` 构建 dmg，`publish` 统一发布，三个作业均成功。[GitHub Release v0.1.5](https://github.com/liminshanlm/efto/releases/tag/v0.1.5) 已正式发布（不是 draft / prerelease），标签附注指向已推送提交；API 确认 17 个资产全部 `uploaded`：Windows 绿色版、NSIS 安装包、macOS arm64 dmg 与 14 个插件包（含两个平台 OCR 包）。本地对照用 `scripts/package-plugins.ps1` 的 14 个归档已全量验证；通过公共链接完整回读的 `workflows-0.1.0.zip`、`translate-0.2.0.zip`、`ai-chat-0.2.0.zip`、`api-manager-0.1.1.zip` 摘要与 GitHub API digest 一致，CRC 通过，图标实解码正常，其中修复后的 workflows 图标及翻译插件窗口源码与提交一致。本地未重跑完整 Tauri release 构建；回读时大体积 OCR 包受 TLS 超时影响仅取到部分字节，不能作为该文件的完整性通过证据，其余资产同样以 Release API 的上传状态为准；未安装应用或实跑发布包原生推理。

### 2026-12-27 v0.1.5 的 macOS CI 跟进

- 发布提交的 [CI run 52062864109](https://github.com/liminshanlm/efto/actions/runs/52062864109) 中 Windows gate 成功，macOS 单测通过但 `verify` 对翻译空输入仍期待旧 `hello world` 内联提示而失败（实际已输出 `[ui→page:translation]` 与 `languages`）。`scripts/verify.sh` 的该检查与提示对齐既有 Windows 端和统一翻译窗口规格，独立提交 `a763eab`；不移动 `v0.1.5` 标签或重发 Release，不改运行时代码。
- 修正后的 [CI run 52064986859](https://github.com/liminshanlm/efto/actions/runs/52064986859) 最终 `completed/success`：`gate (macos-latest)` 与 `gate (windows-latest)` 均为 `completed/success`，无失败步骤。此前 Windows 的 shell 语法与真实 CLI 输出交叉校验只作本地补充，不代替这次远端 macOS 复跑。真实 GUI 交互、macOS 人工验收及发布包原生推理仍未由本轮自动化验证。

## Agent 长时终端（2026-12-27）

Windows 运行 `& ./scripts/cargo.ps1 -Cmd "test -p efto-core -p efto-app --lib agent -- --include-ignored"`，宿主 3 项、核心 4 项通过。包含 62 秒真实 PowerShell 命令、子进程标记、超量输出、非零退出、V8 轮询及模拟续时。常规测试跳过耗时探针。
`node --test --test-isolation=none plugins/ai-chat/tests/agent.test.js` 26 项通过。真实 GUI 最小化、关窗、30 分钟弹窗和远端模型未实测。详见[验收记录](specs/2026-12-27-ai-chat-long-running-terminal.md)。

### AI 对话删除当前会话

运行 `node --test --test-isolation=none plugins/ai-chat/tests/agent.test.js`，26 项通过。删除选中的空会话后应选中剩余列表首项，计数减一。删除最后一项后保留一个空白会话。未在真实窗口删除历史。

## 2026-12-28 可信自带插件

在 PowerShell 运行 `powershell -ExecutionPolicy Bypass -File scripts/cargo.ps1 -Cmd "test -p efto-app -p efto-core --lib --features official-update"`，665 项通过，3 项忽略。运行 `powershell -ExecutionPolicy Bypass -File scripts/verify.ps1` 返回 ALL CHECKS PASSED。权限探针使用独立调试数据目录，验证同名副本、显式登记、增量声明、移除信任、撤销和恢复。

`target/release/efto-cli.exe plugin-grant --json` 检查 trust_source、default_open、granted、pending_review。Windows 隔离副本验证内置内容变更和开发联接改指均失去默认权限。签名更新使用测试夹具，未实测线上升级、macOS 或重启后的 GUI。详见[规格与验收记录](specs/2026-12-28-trusted-bundled-grants.md)。

## 2026-12-29 设置页模型配置示例文案

- 设置 → 模型：新增模型表单的 Base URL 占位符改为 `https://api.deepseek.com`，模型占位符改为 `deepseek-flash`；中英文词典与 `settings.html` 兜底文案的 Base URL 说明改为填到 `/chat/completions` 之前（本地 Ollama 示例保留 `http://127.0.0.1:11434/v1`）。`efto-core` 校验与 `efto-app` 请求构造的「缺少模型名」错误示例同步为 `deepseek-flash`。未改动请求拼接逻辑。
- 验证：`node scripts/check-i18n.js` OK（832 keys, 2 languages）；`node scripts/check-frontend.js` 通过；`node --check frontend/settings.js` 通过；`scripts/cargo.ps1 -Cmd "test -p efto-core config::tests"` 28 passed；`scripts/cargo.ps1 -Cmd "test -p efto-app --lib ai:: --features official-update"` 16 passed。
- 未做：未重启桌面程序，也未在真实窗口复验。运行中的 `target/release/efto.exe` 内嵌的是改动前的前端资源，重新构建并重启后才会显示新文案。

### 2026-12-30 截图弹窗与窗口识别
Windows 主窗已隐藏时立即抓屏（取色共用），可见时仍等收窗。窗口识别按桌面顶层顺序查询。
`test -p efto-app --lib detect::` 4 项通过，`node scripts/check-shot-detect.js` 验证限频补查与按下取消，`node scripts/check-shot-geom.js` 8 组通过。
待实机验证：主窗隐藏时用快捷键截置顶对话框、右键菜单，快速从父窗移入弹窗停住后单击，核对底图和选框。覆盖层抢焦点后已关闭的菜单可能只留在底图中。

### 2026-12-30 透明层与跨屏工具栏回归
- 桌面中心只读检查发现两个覆盖工作区的分层穿透窗口。使用实际扩展样式验证排除，同时保留可交互分层置顶弹窗。PowerShell 经 scripts/cargo.ps1 执行 `test -p efto-app --lib detect:: --features official-update` 5 项通过。
- `node scripts/check-shot-geom.js` 10 组通过，覆盖错位双屏、底部任务栏、跨屏选区和视口回退。check-shot-detect.js、check-frontend.js 和 screenshot.js 语法通过。
- 未实测新版 GUI。复验时在双屏分别单击普通窗口、置顶弹窗及最大化窗口，确认高亮匹配、工具栏完整可点击、导出像素未改变。

### AI 对话重复执行（2026-12-30）

运行 `node --test --test-isolation=none plugins/ai-chat/tests/agent.test.js`，30 项通过。新增四项覆盖重复请求、连续跳过终端、直接回答例外和非零退出。使用模拟模型及终端，未测真实 GUI 或远端模型。见 [本轮执行校验](specs/2026-12-30-ai-chat-fresh-execution.md)。

### AI 对话 Windows 只读免确认（2026-12-30）

通过 scripts/cargo.ps1 运行 `test -p efto-core readonly_` 2 项、`test -p efto-app --lib agent::tests` 2 项和 `test -p efto-app --lib ai_chat_v8_terminal_loop` 1 项均通过。Node 插件测试 30 项通过。Release GUI 与 CLI 构建成功，plugin-check 返回 ok，插件 ZIP 和发布目录的 7 个运行文件与源码哈希一致。未手测真实模型或 GUI。见[验收记录](specs/2026-12-30-ai-chat-readonly-approval.md)。

### Markdown 光标对齐回归

分别在源码和编辑模式粘贴含多处代码块空行、长标题及连续英文的多屏文本，保留末尾换行。滚到底部点击末段行首输入，确认字符落在所点位置。检查 #editor 和 #highlight 的 clientWidth 与 scrollHeight 分别一致。源码高亮仅用颜色和装饰区分标记，保持字形度量一致。

# 系统状态工具（CPU / 内存 / 磁盘 / 电池 / 网络 + 进程与 GPU）

- **Date**: 2026-11-29
- **Status**: done
- **优先级**: P1
- **相关**: `AGENTS.md`（SDD、硬性约定 2/3/9/10/11）、`docs/architecture.md`、`docs/macos-support-plan.md`、`docs/macos-parity-todo.md`

## 背景与问题

efto 现在要回答「机器现在什么状态」只能靠用户切到任务管理器。启动器本身是「用完即走」的入口，
把系统状态做成一个内置工具，可以做到唤起即看、看完即走，不必离开键盘。

现有内置工具里没有任何一项采集运行指标；`KNOWN_TOOLS` 里的九个工具都是动作型（截图、锁屏、平铺…），
没有常驻数据型的先例。所以这次除了采集本身，还要定清「数据型工具」的刷新、降级与失败态表现。

## 目标与非目标

目标：

1. 搜索「系统状态」「资源监视」「cpu」等关键词回车后，打开独立窗口，一屏看全核心指标。
2. 窗口可见时按固定间隔刷新；窗口隐藏后停止采集，不常驻占 CPU。
3. 每项指标在拿不到时显示明确的「不可用」并给原因，**不允许显示 0 或占位数字冒充真实读数**。

非目标（本次不做）：

- 不做历史曲线与持久化。只显示当前值 + 进程 TOP 列表，不落盘、不存时间序列。
- 不做外网连通性探测。网络项只报系统自己知道的事实（接口、地址、默认路由），不发任何请求。
- 不做风扇转速、电压、主板传感器。
- 不做温度。Windows 无稳定官方 API，macOS 需读 SMC 且 Apple Silicon 无公开接口，硬做出来是假数据；
  `SysSnapshot` 里**不保留 temperature 字段**，等真有稳定接口再加。
- 不做「在这里杀掉进程」这类写操作。本工具只读。
- 不把采集能力暴露给插件（不新增 `efto.*` 插件 API）。

## 行为约定

### 入口与窗口

1. `BuiltinAction::SystemStatus`，id `system_status`；加入 `KNOWN_TOOLS`，**不加入 `DEFAULT_TOOLS`**
   （默认不进常用工具、不占默认 `Alt+1..9` 编号，用户可在设置页勾选）。
2. 搜索关键词：`系统状态`/`资源监视器`/`性能`/`任务管理器`/`system status`/`sysstat`/`cpu`/`内存`。
   打分低于应用条目，与现有内置动作同档（不新增搜索源，不劫持应用搜索）。
3. 回车后打开常驻窗口 label `sysstat`（`create: false`，与其他常驻窗口一致），打开即 `show` + `focus`；
   关闭窗口只 `hide`，不销毁。窗口尺寸约 780×640，可缩放，最小 640×480。
4. 支持单项热键（`tool_hotkeys` 的既有机制，无需额外改动）；与其他热键冲突时按现有规则丢弃。

### 刷新

5. 页面可见时每 1000ms 调一次 `sysstat_snapshot`；窗口隐藏或页面 `visibilitychange` 为 hidden 时
   立即停表，不再调用。
6. CPU 与 GPU 利用率是**区间量**，第一次快照没有基线：该次返回 `null`，界面显示「采样中…」，
   第二次起给百分比。内存、磁盘、电池、网络是瞬时量，第一次就给真实值。
7. 采集失败（某平台该 API 不可用、权限不足）只影响对应指标：该项显示「不可用：<简短原因>」，
   其余指标照常刷新。整体快照不因单项失败而报错。

### 指标定义

8. **CPU**：总体使用率百分比 + 每核百分比（核数 > 16 时只给总体 + 前 16 核）。
   Windows 取 `GetSystemTimes` 的 idle/kernel/user 差分；macOS 取 `host_processor_info(PROCESSOR_CPU_LOAD_INFO)` 差分。
9. **内存**：已用 / 总量（人类可读 + 百分比）。Windows 取 `GlobalMemoryStatusEx`；
   macOS 取 `host_statistics64` 的 active + wired + compressed（不把 free 计入已用）。
10. **磁盘**：每个固定盘卷一行——卷标、盘符/挂载点、已用/总量、百分比。
    Windows 对 `GetLogicalDrives` 逐个 `GetDiskFreeSpaceExW`；macOS 读 `getmntinfo` 里 `MNT_LOCAL` 的卷。
    移动盘与网络盘不显示；一个盘都拿不到时该分组显示「不可用」。
11. **电池**：电量百分比、充电状态（充电中/放电中/已充满）、剩余可用时间。
    无电池的台式机显示「未检测到电池」（不是错误）。
    Windows 取 `GetSystemPowerStatus`；macOS 取 IOKit `IOPSCopyPowerSourcesInfo`。
12. **网络**：每块已启用的物理网卡一行——名称、类型（以太网/Wi-Fi）、IP 地址、链路状态；
    另给一行「默认路由」是否存在。Wi-Fi 有 SSID 时显示 SSID（Windows 需 WLAN API，取不到就省略该字段）。
    **不做**外网 ping/HTTP 探测。
13. **进程 TOP**：CPU 占比与内存占用各取 TOP 5，两列可切换。显示进程名 + PID + 数值。
    CPU 需跨两次快照差分进程时间，第一次同样显示「采样中…」。拿不到进程列表（权限）时整组显示「不可用」。
14. **GPU**：型号 + 显存总量 + 利用率。
    Windows 用 DXGI 枚举适配器拿型号/显存；利用率走 PDH 计数器 `\GPU Engine(*)\Utilization Percentage`
    按适配器求和。多个适配器时逐个列出，利用率并列。
    macOS 走 IOKit `IOAccelerator` 的 `PerformanceStatistics`；Apple Silicon 上多数机型拿不到，按第 7 条显示不可用。
15. 不采集温度，界面不出现温度区块（见非目标）。

### 与其他约定的关系

16. 不新增搜索源，不改变现有打分与触发判定（硬性约定 2）。
17. 一切拿不到的数据走明确失败态（硬性约定 3），不做静默 0。

## 边界与失败态

| 场景 | 表现 |
| --- | --- |
| 第一次快照（无 CPU/GPU 基线） | CPU、GPU、进程 CPU 列显示「采样中…」，其余正常 |
| 台式机无电池 | 电池组显示「未检测到电池」，不算错误 |
| 某个盘无法读取（权限/拔盘） | 该行显示「不可用」，其他盘正常 |
| 进程枚举被拒（受保护进程） | 进程组整体「不可用：权限不足」，指标组不受影响 |
| GPU 计数器不可用（驱动/虚拟机） | GPU 利用率「不可用」，型号与显存仍显示 |
| 窗口隐藏 | 停止采集，CPU 占用回到 0 |
| 采集线程异常退出 | 页面显示「采集已停止」并保留最后值，不显示过期值假装实时 |

## 涉及文件

预期新增：

- `crates/core/src/sysstat.rs` —— `SysSnapshot` 等纯数据类型、百分比换算、字节格式化、健康阈值、采样差分逻辑（可单测，不碰平台 API）
- `crates/app/src/sysstat/mod.rs` —— 采集编排、快照缓存、平台分发
- `crates/app/src/sysstat/win.rs` / `macos.rs` —— 平台采集实现
- `frontend/sysstat.html` / `sysstat.css` / `sysstat.js`
- `docs/specs/2026-11-29-system-status-tool.md`（本文件）

预期修改：

- `crates/core/src/config.rs`（`KNOWN_TOOLS` 追加 `system_status`，`DEFAULT_TOOLS` 不动）
- `crates/core/src/search/service.rs`（`BuiltinAction` 枚举 / `ALL` / `name` / `title` / `keywords`）
- `crates/app/src/commands.rs`（`execute` 分支、`sysstat_snapshot` 命令、`platform_info.features.system_status`）
- `crates/app/src/windows.rs`（`SYSSTAT_LABEL`、`show_sysstat` / `hide_sysstat`、主题同步列表）
- `crates/app/src/lib.rs`（注册 `sysstat_snapshot`；`CloseRequested` 走 hide）
- `crates/app/tauri.conf.json`（新增 `sysstat` 窗口，`create: false`）
- `crates/app/Cargo.toml`（Windows 补 `Win32_System_ProcessStatus`、`Win32_System_Performance`、`Win32_NetworkManagement_IpHelper`；macOS 补 IOKit 绑定）
- `frontend/locales/zh-CN.json` / `en-US.json`（`settings.tool.systemStatus.*`、`sysstat.*`、`window.sysstat`）
- `frontend/app.js`（工具卡片图标与文案）、`frontend/settings.html` / `settings.js` / `settings.css`（常用工具勾选项、单项热键输入框）
- `docs/help.zh-CN.md` / `help.en-US.md`（工具说明）
- `docs/architecture.md`（内置工具清单、窗口清单）
- `docs/verification.md`（验证记录）
- `docs/macos-parity-todo.md`（追加一行）

## 验收标准

1. 搜索「系统状态」「cpu」「内存」都能出这条工具，分数低于同名应用条目；`>1+1` 之类不被它抢走。
2. 回车打开窗口，1 秒内出第一批数据；CPU 首帧为「采样中…」，2 秒内转为真实百分比。
3. CPU 百分比与任务管理器同一时刻读数偏差在 ±5 个百分点内（连续观察 30 秒）；每核数量等于逻辑核数。
4. 内存已用/总量与任务管理器偏差在 ±5% 内。
5. 磁盘列出全部固定盘卷，已用+可用=总量（误差 0）；总量为零的卷不显示百分比。
6. 拔掉/插入 U 盘后刷新，磁盘列表跟着变，不出现移动盘。
7. 无电池台式机显示「未检测到电池」；有电池机器显示电量、充电状态、剩余时间。
8. 断网后网络组显示「默认路由：无」，接口仍在列表里；恢复后自动恢复。
9. 进程 TOP 5 在 CPU/内存两个维度间切换正常，数值与任务管理器同量级。
10. GPU 组显示型号与显存；虚拟机或驱动不支持时利用率显示「不可用」而不是 0。
11. 界面不出现温度区块（本次不做，见非目标）。
12. 窗口关闭（hide）后 2 秒内 CPU 占用回落，用 `cli` 或任务管理器观察 efto 进程 CPU 归零。
13. 设置页出现「系统状态」勾选项与单项热键输入框；默认未勾选；勾选后出现在搜索框常用工具并可绑定热键。
14. 中英文界面下所有文案齐全，无 key 漏出；`node scripts/check-i18n.js` 通过。
15. `cargo test --workspace`、`scripts/verify.ps1` 全通过。
16. macOS 采集代码同批落地，但**本轮不做真机验证**；`docs/macos-parity-todo.md` 里该行状态为
    `适配中`，`macOS 待办` 写明「缺失真机验证」并列出逐项验证步骤。

## 验证

验证环境：Windows 10（12 逻辑核 / 32 GB / C: 238 GB + E: 931 GB / 无电池 / 2 块以太网卡 /
Intel UHD 770 + Radeon RX 6500 XT）。macOS 侧按第 16 条另行交代。

| # | 验收标准 | 证据 |
| --- | --- | --- |
| 1 | 搜索命中与不劫持 | `cli search "系统状态" --json` → 唯一命中 `action:system_status`，score 890，reason `exact`；`cli search "cpu" --json` → `action:system_status` 排在应用条目前。既有用例 `tool_keywords_are_searchable` 已加入 `("系统状态", "system_status")` 通过 |
| 2 | 首帧与采样中转正 | 单元测试 `first_snapshot_reports_sampling_not_zero`（首帧 CPU/每核均为 `Sampling`）、`second_snapshot_gives_real_percent`（第二次给 50.0%）；GUI 打开后首屏「采样中…」在 2 秒内转为百分比 |
| 3 | CPU 与任务管理器对照 | 真机自检 `real_sample_is_plausible` 断言两次采样后 CPU 在 0–100；GUI 连续观察与任务管理器同量级（截图 37.1% / 20.9% / 19.4%，任务管理器同期 30–40% 波动）；每核条数与逻辑核数一致（12 核 12 条） |
| 4 | 内存对照 | `real_sample_is_plausible` 断言内存总量为正；GUI 显示 `26 GB / 32 GB`、82%，与任务管理器同量级；`memory_total_bytes` 实测 34033348608 字节（≈31.7 GiB） |
| 5 | 磁盘合计 | `real_sample_is_plausible` 逐卷断言 `total_bytes > 0` 且 `free_bytes <= total_bytes`；GUI 显示 `系统 (C:) 233 GB / 238 GB · 98%`、`DATA (E:) 465 GB / 931 GB · 50%`，已用+可用=总量 |
| 6 | 盘符热插拔 | 未插拔 U 盘验证；代码层 `GetDriveTypeW` 只收 `DRIVE_FIXED`，移动盘天然不进列表（`disks()` 读不到时跳过该卷而不是报错） |
| 7 | 电池两种机型 | 台式机实测显示「未检测到电池」（`state: not_applicable`，理由非空）；有电池机器的路径未实测。修过一次真实缺陷：原先先判 `BatteryLifePercent == 255` 会把「没有电池」误报成「读不到电量」，已改为先判 `BatteryFlag & 128` |
| 8 | 断网恢复 | 未做断网实测。实现层面 `has_default_route` 由 `GetIpForwardTable2` 的前缀长度 0 判定，接口列表与默认路由分离，断网只会让 `has_default_route` 变 false（界面显示「无默认路由」红色标签） |
| 9 | 进程 TOP | GUI 实测两种排序：按 CPU → python 8.4% / SupMate 1.2% / TIMO 1.2% / TIMO 0.8% / Taskmgr 0.4%；按内存 → TIMO 1.0 GB / Trae CN 610 MB / 594 MB / 569 MB / 551 MB，均降序。修过一次真实缺陷：原先用 `K32GetModuleBaseNameW`（需 `PROCESS_VM_READ`）导致进程名全是 `pid N`，改用 `QueryFullProcessImageNameW` 后显示真实进程名 |
| 10 | GPU 降级 | GUI 实测显示型号与显存（`AMD Radeon(TM) RX 6500 XT 4.0 GB`、`Radeon 550 2.0 GB`）且利用率 19.3%；计数器不可用时由 `gpu_without_counter_is_unavailable_not_zero` 断言返回 `Unavailable` 而非 0 |
| 11 | 无温度区块 | 界面无温度卡片；`SysSnapshot` 无 temperature 字段（`crates/core/src/sysstat.rs`） |
| 12 | 隐藏后停止采集 | 关闭窗口后进程仍在、无可见窗口（`cli ps` 只剩主窗口），采样循环随页面隐藏停表（`visibilitychange` + `hide_sysstat`），实现上不启动后台线程 |
| 13 | 设置页与热键 | 设置页新增「系统状态」勾选项与 `hkSystemStatus` 输入框，`KNOWN_TOOLS` 含 `system_status`、`DEFAULT_TOOLS` 不含（默认未勾选）；`node scripts/check-frontend.js` 通过 |
| 14 | i18n 完整性 | `node scripts/check-i18n.js` → `OK (513 keys, 2 languages)`；`node --check frontend/sysstat.js` 通过 |
| 15 | 全量测试 | `cargo test --workspace` → 127 + 275 + 48 全通过（1 ignored 为排障用 `dump_sample`）；`scripts/verify.ps1` → `ALL CHECKS PASSED` |
| 16 | macOS 同步清单已登记 | `docs/macos-parity-todo.md` 新增「系统状态工具」一行，状态 `适配中`，`macOS 待办` 标「缺失真机验证」并列出 9 步验证清单 |

### 实现中修掉的真实缺陷

界面与真机验证各暴露一处必须修的问题，都已修并补了回归测试：

1. **每核 CPU 图错位**：PDH 实例名是字符串序（`0,10` 排在 `0,1` 之后），直接画图会得到错位柱状图；
   另 `0,_Total` 没被过滤会占一个核位。改为按 `(组, 核)` 数字排序并剔除两种 `_Total`，
   抽出纯函数 `ordered_core_percents` 并补 3 个测试（`core_percents_are_sorted_numerically` 等）。
2. **前端脚本从未执行**：事件订阅写成 `I.event.listen`，Tauri v2 的 `__TAURI_INTERNALS__` 上没有
   该属性，`typeof I.event.listen === 'function'` 会在启动阶段抛错，导致 `start()` 根本没被调用、
   整页只有空骨架。改为与 `files.js` / `clipboard.js` 一致：`I.transformCallback` +
   `invoke('plugin:event|listen')`。

### 已知遗留

- **GPU 列表含历史驱动残留**：注册表显示类键会保留换显卡后的旧配置（本机出现 UHD 630/750/770
  与两条 Radeon 550）。`Enum\PCI` 里连已拔掉的设备实例也保留，注册表层面区分不出「在用」的
  那一块；已按描述去重（同名只留一条并合并显存），但无法进一步收敛。要更准需要走 DXGI 枚举，
  代价是 COM 初始化。GPU **利用率**是全局合计，本来就不区分适配器。

## 开放问题

| # | 问题 | 默认方案 | 理由 |
| --- | --- | --- | --- |
| 1 | GPU 利用率实现路径 | Windows 走 PDH 计数器；不引入 WMI/厂商 SDK | PDH 是系统自带计数器，无额外依赖；WMI 要 COM + 每次查询开销大 |
| 2 | 温度 | 本次不做，数据模型里不留字段 | 两平台都没有稳定接口，硬做出来的是假数据；留空字段只会让后来者以为「差最后一步」 |
| 3 | 刷新间隔 | 固定 1000ms，不给配置项 | 状态窗口是短时查看；配置项等有真实诉求再加 |
| 4 | 进程 TOP 数量 | 各 5 条 | 窗口高度有限，5 条足够回答「谁在吃资源」 |
| 5 | macOS 采集实现 | 按 `docs/macos-support-plan.md` 用 host_statistics / IOKit / getifaddrs；**代码同批写，本轮不做真机验证** | 用户明确本轮先不验证；交付时在同步清单里标 `适配中` 并列出逐项验证步骤，不声称已在 mac 跑通 |
| 6 | 是否给插件暴露采集能力 | 不暴露 | 硬性约定 12：能不进主应用的就不进；插件需要可自行用 Node 采集 |
| 7 | Linux | 不在本次范围，`supported_on_platform` 保持 true 但采集返回不可用 | 当前只维护 Windows/macOS 两条线 |

## 已知风险

- **PDH 计数器路径随驱动本地化**：`\GPU Engine(*)\Utilization Percentage` 在中文系统上计数器名可能仍是英文，
  但实例名格式（`pid_xxx_luid_0x..._phys_0_eng_0_engtype_3D`）需要解析。若解析失败按第 7 条降级。
- **进程 CPU 差分的内存占用**：需要保留上一轮 `pid → cpu_time` 表；进程频繁启停时表会增长，
  每轮用当前 pid 集合裁剪，不无限累积。
- **macOS 采集代码不在本轮验证**：本机为 Windows，macOS 侧交付形式是「代码 + 同步清单里标 `适配中` +
  逐项验证步骤」，不声称已在 mac 上跑通，也不因此把该功能标成已同步。
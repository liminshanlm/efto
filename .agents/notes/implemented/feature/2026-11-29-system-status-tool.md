# 系统状态工具（CPU / 内存 / 磁盘 / 电池 / 网络 / GPU / 进程）

- **Date**: 2026-11-29
- **Status**: done
- **相关**: `specs/2026-11-29-system-status-tool.md`、`docs/architecture.md`（系统状态一节）、`docs/macos-parity-todo.md`

## 背景

启动器缺一个「机器现在什么状态」的入口，用户要看得切到任务管理器。做成内置工具可以
唤起即看、看完即走。spec 里已定：独立窗口 + 每秒刷新、五项核心指标 + 进程 + GPU、
默认不进常用工具、macOS 同批实现代码但不做真机验证。

## 决策

**读不到就说原因，绝不用 0 顶替。** 所有读数统一成 `Reading<T>`：
`ok` / `sampling` / `not_applicable{reason}` / `unavailable{reason}`。三层都守这条：
采集层读不到返回 `None`，编排层在没有基线时报 `Sampling`，前端只显示原因不显示 0。
「没有电池」和「读不到电量」是两件事，界面必须分得开。

**不启动后台线程。** 采样由前端在窗口可见时每秒调用一次；`visibilitychange` 与
`hide_sysstat` 都会停表。没有窗口就没有调用，CPU 占用自然归零——比常驻线程加
条件判断更简单，也不会出现「关掉窗口还在偷偷采样」。

**差分基线放在 `AppData.sysstat` 而不是页面里。** CPU 与进程 CPU 是区间量，需要跨两次
采样。基线挂在宿主上，窗口反复开关不会重置采样；差分停摆（采样间隔太短、计数器回绕）
时沿用上一轮结果，不用 0 冒充。

**Windows 每核走 PDH 而不是 `NtQuerySystemInformation`。** 后者能拿每核时间，但属未文档化
接口、结构随版本变；PDH 的 `\Processor Information(*)\% Processor Time` 直接按核心实例
给百分比。GPU 利用率同样走 PDH（`\GPU Engine(*)\Utilization Percentage` 求和截断到 100，
与任务管理器「GPU 总利用率」同口径），不引入 WMI 与厂商 SDK。

**温度不做。** 两平台都没有稳定官方接口：Windows 的 `MSAcpi_ThermalZoneTemperature` 在
多数机器要么无权限要么返回主板伪值，macOS 要读 SMC 且 Apple Silicon 无公开接口。
硬做出来的是假数据。数据模型里也不留字段——留个永远为空的字段，后来者会以为「就差
最后一步」。

**GPU 利用率是全局合计，不按适配器拆分。** 按 LUID 拆需要驱动配合，拿不准就不假装分得清。
适配器列表用显示类注册表键取型号与显存（DXGI 要 COM 初始化，在每个采样周期都跑代价偏高）。

## 备选方案

**`EnumDisplayDevices` 判断适配器在用状态**：只列出有显示器挂载的适配器，无头/远程环境会
漏掉真实 GPU，比现状更错。放弃。

**注册表反查 `Enum\PCI` 的 `Driver` 值过滤历史驱动残留**：实现过一版，实测无效——
`Enum\PCI` 里连已拔掉的设备实例都保留，换过显卡后旧配置仍被引用。删掉了这段无效代码，
改为按描述去重（同名只留一条并合并显存）。要更准只能走 DXGI。

**`cat /proc` 风格的常驻采集线程**：见上，不启动线程。

## 后果

- 拿不到的数据会显示成原因文本而不是数字，界面信息密度略低，但不会误导。
- GPU 列表可能包含历史驱动残留（本机有 UHD 630/750/770 与两条 Radeon 550），已去重但
  无法进一步收敛；`docs` 与 spec 都记了这一遗留。
- macOS 侧代码同批落地但未编译未真机运行，`docs/macos-parity-todo.md` 标 `适配中` 并列出
  9 步验证清单。不声称已在 mac 跑通。
- 新增 `crates/app` 的 windows-sys 特性（进程状态、系统信息、时间、IP Helper、Ndis、WinSock）。

## 验证

| 验证对象 | 方法与证据 | 结果 | 覆盖缺口 |
| --- | --- | --- | --- |
| 纯数据层换算 | `cargo test -p efto-core sysstat`（8 项：百分比零分母、差分基线、多核停摆跳过、进程 CPU 新进程跳过、字节格式化、分钟格式化、健康阈值、磁盘已用） | 已验证 | — |
| 采集编排 | `cargo test -p efto-app sysstat`（9 项：首帧采样中、第二帧真实值、差分停摆沿用上轮、平台不可用带原因、GPU 无计数器不给 0、真机自检、每核数字序与 `_Total` 剔除 3 项） | 已验证 | — |
| 真机采集 | `real_sample_is_plausible`：内存总量、CPU 0–100、磁盘逐卷、进程 TOP 降序、不可用项必须带原因 | 已验证（Windows） | macOS 未跑 |
| 每核排序 | `core_percents_are_sorted_numerically`：`0,10` 必须排在 `0,1` 之后，`0,_Total`/`_Total` 剔除 | 已验证 | — |
| 界面 | GUI 实看（截图核对）：CPU 12 核各自不同、内存 26/32 GB、磁盘 C:98% / E:50%、电池「未检测到电池」、GPU 19.3% 与型号列表、网络默认路由正常、进程 TOP5 两种排序、暂停/继续/关闭 | 已验证 | 未测断网、未测热插拔 U 盘 |
| 全量回归 | `cargo test --workspace`（127 + 275 + 48）、`scripts/verify.ps1` → `ALL CHECKS PASSED`、`node scripts/check-i18n.js`（513 keys）、`node scripts/check-frontend.js` | 已验证 | — |

## 实现中修掉的两个真实缺陷

1. **每核 CPU 图错位**：PDH 实例名按字符串序返回，`0,10` 排在 `0,1` 之后、`0,2` 之前，
   界面画出来像「每核都一样」；`0,_Total` 也没被过滤，白占一个核位。改为数字序排序 +
   剔除两种 `_Total`，抽出纯函数并补回归测试。
2. **前端脚本一行没执行**：事件订阅写成 `I.event.listen`，Tauri v2 的 `__TAURI_INTERNALS__`
   上没有该属性，`typeof I.event.listen === 'function'` 里属性链访问会抛错，`start()`
   因此从未被调用，整页只有空骨架。改为与 `files.js` / `clipboard.js` 一致的
   `I.transformCallback` + `invoke('plugin:event|listen')`。

## 相关

- `specs/2026-11-29-system-status-tool.md`（需求事实与逐条验收证据）
- `docs/architecture.md`「系统状态」小节（机制与平台接口清单）
- `docs/macos-parity-todo.md`「系统状态工具」一行（mac 待办与 9 步验证清单）
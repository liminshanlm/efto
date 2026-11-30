# macOS 适配：sysstat 编译错误 + 电池 / SSID 采集缺陷

- **Date**: 2026-11-30
- **Status**: done
- **相关**: docs/macos-parity-todo.md（系统状态工具行）、docs/verification.md、crates/app/src/sysstat/macos.rs

## 背景

2026-11-29 同批落地的系统状态工具在 macOS 侧从未编译过（`macos-parity-todo.md` 第①步）。
本次在 mac 真机补验，先修编译，再用 `dump_sample`（`--ignored` 真机快照）对照系统工具，
共修 4 个缺陷。

## 缺陷与修法

1. **E0063** `sample()` 的 `Instant` 初始化缺 `cpu_core_percents` 字段（`sysstat/mod.rs` 的
   `pub struct Instant` 有 `cpu_core_percents: Option<Vec<f64>>`，win.rs 填 `Some(core_percents)`）。
   mac 补 `cpu_core_percents: None,`——mac 走 `cpu_cores` 差分语义，与 win 的 PDH 每核快照不同源。
2. **E0308** `total_physical_memory()` 把 `b"hw.memsize\0"`（u8 C 串）传给
   `extern "C" fn sysctl(name: *const i32, namelen: u32, ...)`（macos.rs:131）。
   改传 MIB 数组：`let name: [i32; 2] = [CTL_HW, HW_MEMSIZE];`，新增
   `const CTL_HW: i32 = 6; const HW_MEMSIZE: i32 = 24;`（值取自 SDK `sys/sysctl.h`）。
3. **电池读不到**（本机是 MacBook，`pmset -g batt` 实报
   `-InternalBattery-0 (id=20381795)\t100%; charged; 0:00 remaining present: true`，
   app 却显示「系统未报告电池电量」）：`battery()` 的 token 解析顺序反了——
   `w.strip_suffix('%').and_then(|p| p.trim_end_matches(';')...)` 先剥 `%` 但 token 是 `100%;`，
   先要剥 `;`；且 `contains("charging")` 会命中 `discharging` 子串。抽出纯函数
   `fn parse_pmset_batt(text: &str) -> Option<BatteryStatus>`：percent 取
   `w.trim_end_matches(';').strip_suffix('%')`；state 改 `text.split(';').nth(1)` 整段匹配
   （`charging`/`finishing charge`→Charging、`charged`→Full、`discharging`→Discharging、
   其余→AcUnknown）；`minutes_left` 仅 Discharging 时保留。`BatteryState` derive
   `PartialEq + Debug`（crates/core/src/sysstat.rs:71-80）。
4. **SSID 恒空**：`push_interface` 对 `kind=="wifi"` 硬编码 `ssid: None`，而
   `networksetup -getairportnetwork <dev>` 可返回 `Current Wi-Fi Network: <SSID>`。抽出
   `fn parse_airport_network(text: &str) -> Option<String>`，`kind=="wifi"` 时调
   `run("networksetup", &["-getairportnetwork", device])` 填充（空/`not associated`→None）。

## 验证

- `cargo build -p efto-app` 通过；`cargo test --workspace` 158 + 263 + 48 全过（2 ignored）
  + `node plugins/markdown/tests/run-all.js` 24 项过。
- 新增测试 `pmset_battery_parsing`（真机原文断言 100/full/None、80/Discharging/Some(125)、
  42/Charging、无电池 None）、`airport_network_parsing`（SLM_WIFI_5G→Some、not associated→None）。
- 真机 `dump_sample` 复验：battery `{"percent":100,"state":"full"}`、en0 `ssid:"SLM_WIFI_5G"`。
- 对照系统工具（同时刻）：CPU app 55.2% vs `top` 52.68% busy（差 2.5pp ≤ 5pp）；
  内存 app 13,024,985,088 vs `vm_stat` active+wired+compressed（16K 页）12,960,579,584（差 0.5%）；
  磁盘 `/` label "Macintosh HD"、总量 494,384,795,648 与 `df` 精确一致、无 `/System/Volumes/*`；
  GPU "Apple M1"、vram null 显示空而非 0；gpu_utilization unavailable 带原因。

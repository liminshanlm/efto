# 设置页「开机启动」开关（Windows HKCU Run）

- **Date**: 2026-11-30
- **Status**: done
- **相关**: `docs/specs/2026-11-30-autostart-at-login.md`、`docs/architecture.md` §开机启动、`docs/macos-parity-todo.md`、`docs/verification.md`

## 为什么是 HKCU Run，而不是启动文件夹或插件

三个候选都验证过形态，最后选注册表：

- **启动文件夹 `.lnk`**：要在本机生成快捷方式，等于再写一份 COM/IShellLink 或复用 `lnk.rs` 的反向逻辑；
  收益只是"任务管理器里能看到"。而 `HKCU\...\Run` 在任务管理器「启动」页里同样列得出来。
- **`tauri-plugin-autostart`**：跨平台一套接口，但它自带一份内部存储来记住"是否启用"，与本项目
  「注册表即事实」的口径冲突，两处状态一旦不同步就要写合并逻辑。多一个依赖换不来这个。
- **`HKCU\...\Run`**：`winreg` 已在 `crates/core` 依赖里（`assoc.rs` 在用），免管理员，取消时只删
  自己写的值，边界跟「打开方式」完全一致，不需要新的依赖与新的权限模型。

## 只有一份事实

`Settings` 里**没有**加 `autostart` 字段。设置页打开时读注册表（`autostart_status`），拨动开关就
写/删（`set_autostart`），不经过 `settings.json`，也就不参与页面底部的「保存」按钮。

这样做的代价是：用户手改 `settings.json` 不会影响开机启动。这是**有意**的——如果两处都有记录，
就必须回答"配置说开着、注册表没有"该信谁，而这个问题没有好答案。

## 失败必须回滚，不能静默成功

`toggleAutostart()` 在 `.catch` 里把 `box.checked = !want` 拨回去再 toast 报错。勾选框是受控的
用户意图表达，写失败还显示"已勾选"就是在骗人。读取失败（`loadAutostart` 的 catch）同样不给
假状态：停在未勾选，把原因写进说明行。

## 路径漂移：启动时校准，但不替用户打开

`setup` 里调 `autostart::sync(当前 exe)`：

- 值是 `None`（没开过）→ 直接返回 `Ok(false)`，什么都不写。跑 debug 版不应该替用户打开开机启动。
- 值存在但指向别的路径 → 改写为当前路径，`info` 日志留痕。
- 值存在且路径正确 → 不写。

这条规则让"用户搬家了 efto 目录"和"同一个人编译了 debug 版又跑了一次"都不至于让开机启动静默失效。

## 测试用独立值名，不碰用户真实配置

`set_state_clear_roundtrip_with_test_value_name` 用的是 `efto-__autostart_test__`，不是 `efto`。
测试会真的写注册表（这是这个模块唯一的验证方式），所以值名必须隔离——否则跑一次 `cargo test`
就会改掉用户机器上的真实开机启动。

## 踩到的坑：构建被拦

第一次跑 `cargo test` 时报 `failed to open: target\debug\.cargo-build-lock`（os error 5）。
按 `diagnose-windows-sandbox-acl` 诊断，结论是 `NOT_THIS_CLASS`：`target\debug` 上当前用户有
完全控制权、WRITE_DAC/WRITE_OWNER 都在，没有需要修的权限项——是 DSH 沙箱在拦写入，不是文件权限坏了。
于是没有去改任何 ACL，而是用更宽的沙箱模式重跑同一条构建命令，一次就过。**结论：这类报错先跑诊断，
判定 `NOT_THIS_CLASS` 就不要动权限。**

## 已知边界（写进文档了，不是遗漏）

任务管理器「启动」页里被禁用的程序，注册表值仍然存在（禁用信息在 `StartupApproved\Run` 的二进制
值里）。所以用户在那边禁用 efto 后，设置页仍显示「已开启」。读取该状态需要解析
`StartupApproved\Run`，本次不做，已写进 spec 的非目标与帮助文档。

## 遗留缺陷：setup 校准写 Run 值被拒（验收 5 未通过）

真机验证时把 `efto` 值改成 `"D:\old\efto.exe"` 再重启，值没被校准，日志是
`开机启动失败: 写 Run 值失败: 拒绝访问。 (os error 5)`。

已排除：

- ACL 没问题：`diagnose-windows-sandbox-acl` 判定 `NOT_THIS_CLASS`，当前用户是该路径所有者，
  WRITE_DAC / WRITE_OWNER 都在。
- 不是父进程令牌继承：改用 `explorer.exe` 启动 efto（模拟双击），仍然同样报错。
- 不是键不存在或只读：同一次会话里 PowerShell 与 .NET `RegistryKey.SetValue` 写同一个值都成功。
- 不是模块逻辑：`autostart` 的注册表读写单测在测试进程内跑通（独立值名往返 + 幂等删除）。
- 不是设置页的写入路径：GUI 里勾选/取消都成功写入了注册表，失败只出现在 setup 校准这一条路径上。

没排除的：efto 进程在该时刻的完整性级别（是否落在 AppContainer / 低完整性环境里），
以及 setup 阶段是否有冲突句柄。下一步查进程完整性级别与 `RegOpenKeyExW` 的实际返回码，
不要靠猜。两条路径的差异（时序、调用线程、进程当时的注册表视图）是排查入口。
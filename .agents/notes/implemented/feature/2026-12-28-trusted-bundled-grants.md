# 可信自带插件与本机开发目录授权

- **Date**: 2026-12-28
- **Status**: done
- **相关**: docs/specs/2026-12-28-trusted-bundled-grants.md、docs/verification.md

旧设置、CLI 按 ID 认随附，GUI 另查安装路径，Agent 又单独拒绝旧摘要。改为以实际加载副本为准。开发联接绑定目标而非联接名。新授权保存排除项，避免把过去禁用的能力当作新增声明。官方更新完整目录摘要来自核验后的解包目录，启动确认前不可使用。

本机 13 个插件经用户指定逐个登记，记录不入库。权限探针改用调试隔离目录。带 official-update 的库测试 665 项通过、3 项忽略，verify.ps1 和 Release 构建通过。保留正在运行的旧 GUI，未目视复测。

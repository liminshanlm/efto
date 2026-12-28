# 可信自带插件默认开放声明权限

- **Date**: 2026-12-28
- **Status**: done
- **优先级**: P1
- **相关**: [随附默认授权](2026-12-26-bundled-plugin-default-grants.md)、[官方更新](2026-12-27-official-update.md)

## 背景与问题
现有随附身份只比对 ID，同名覆盖副本可能享受默认授权。另一方面，旧摘要的显式授权会阻止可信新版使用权限。开发机通过目录联接加载的 ai-chat 与发布副本内容不同，需要单独界定信任范围。

## 目标与非目标
可信自带插件初装及升级时默认开放清单声明的权限，包括新增权限。保留用户限制、更新确认、命令逐次确认及系统权限检查。不扩大插件 API 或第三方授权。

## 行为约定
1. 对实际加载目录验证来源。正式版要求自带插件 ID、安装位置和完整内容与可信发布依据一致（构建时内嵌的随附清单或已确认的签名官方更新记录）。单凭名称、可写目录或自报来源不能获信。
2. 可信版本无需逐项批准新增权限，更新页仍展示差异。安装确认前不提前放行，回滚按恢复版本判定。旧版全量授权不阻断新版默认授权。
3. 整体撤销持续有效。明确禁用的单项跨版本保留，新增项默认开放。旧记录缺少当时声明范围且无法区分部分授权时保留已授范围并提示复核。未声明能力一律拒绝。
4. 设置页、CLI、宿主实际调用与官方更新共用判定，展示默认授权来源、限制及待确认原因。插件重载和更新后刷新判定，避免复用其他路径或旧内容的信任结果。
5. 已确认开发策略（A）：用户明确登记本机可信开发目录后，仅该目录下指定的自带插件可随源码修改自动开放新增权限。按解析后的真实路径绑定，拒绝越界及联接改指，允许撤销信任。其他机器不继承。

## 边界与失败态
签名、内容或路径不符、来源缺失、读取失败、同名替换均不得自动授权，仍按普通插件规则处理并说明原因。待确认更新维持禁止提前使用的规则。离线可验证，不在启动或搜索时联网或全量扫描文件。

## 涉及文件
- Cargo.lock、crates/app/{Cargo.toml,build.rs}、crates/core/src/plugins/{grants,registry}.rs
- crates/app/src/{lib,plugin_tree,plugin_trust,state,commands,cli,host,workflow,official_update,update_apply,update_tests}.rs
- frontend/{settings,official-update}.js、frontend/locales/{zh-CN,en-US}.json、scripts/verify.ps1
- docs/{architecture,plugin-development,verification,macos-parity-todo}.md、plugin-sdk/efto.d.ts

## 验收标准
1. 可信初装、旧全量授权后更新均可使用新增声明权限，未声明仍拒绝。
2. 撤销、单项禁用、旧记录不明分别按约定处理，重启后保持。
3. 同名覆盖、内容篡改、路径改指、缺失依据不自动放行。按所选开发策略验证本机联接与修改源码场景。
4. 待确认、成功升级及回滚各阶段的生效权限正确，设置、CLI 与实际调用一致。

## 验证
1. 内置目录隔离副本的 ai-chat 初装返回 default_open=true；verify.ps1 对 text-beautify 先确认 clipboard，再新增 file，重新运行 CLI 可用。trusted_grants_keep_exclusions_and_add_new_permissions 验证未声明的 Exec 被拒。
2. trusted_grants_keep_exclusions_and_add_new_permissions 验证序列化往返、单项限制和撤销，legacy_scope_requires_evidence_for_new_permissions 验证旧授权。verify.ps1 验证跨进程撤销及恢复。
3. verify.ps1 同名替换拒绝，登记后可用，取消登记后拒绝。Windows 隔离副本实测，修改内置 ui.js 后 default_open 从 true 变 false，登记开发联接后为 true，联接改指另一同名副本后为 false。本机按用户确认登记仓库当前 13 项，Release CLI 全部报告可信开发目录。
4. plugin_only_switch_and_rollback 在签名夹具中验证免逐项确认、待确认阻断、启动确认后的实际权限和回滚版本。grants_view_trusted_upgrade_and_revocation、terminal_follows_trusted_grant_review 和 verify.ps1 验证设置数据、终端与 CLI。启用 official-update 后 app 240 项、core 425 项通过，分别忽略 2、1 项。Release GUI 与 CLI 构建通过，未重启当前 GUI，未实测线上发布。

## 开放问题
用户确认采用 A，使用 plugin-trust <id> <插件实际目录> 登记，plugin-trust <id> --revoke 取消。仅信任正式发布可减少对本地可写目录的依赖，但每次修改源码后仍需手动授权。

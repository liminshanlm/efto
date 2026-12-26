//! 统一结果动作的宿主侧落地（spec 2026-12-26-unified-actions）。
//!
//! 描述与排序在 `efto_core::actions`（纯逻辑、可单测）；这里负责：
//! - 从插件清单收集插件声明的动作（**只读清单，绝不运行插件做枚举**）；
//! - 按目标类型列出动作（内置在前、同组稳定 ID 序）；
//! - 执行前的复查（目标还在、插件启用、权限还在）。
//!
//! 四条路径（搜索结果 / 文件缓冲 / 窗口菜单 / 通用动作）共用这一份。

use efto_core::actions::{
    check_execute, Action, ActionRegistry, ActionSource, ExecCheck, TargetKind,
};

use crate::state::Shared;

/// 从当前注册表构建动作表（内置 + 各插件清单声明的 `actions`）。
///
/// 插件未声明 `actions` 就跳过；声明非法（重复 ID、ID 格式错误、没有 targets）也跳过并
/// 打日志，不阻断启动、也不覆盖已有动作。
pub fn registry_of(data: &Shared) -> ActionRegistry {
    let mut actions = ActionRegistry::builtin();
    let reg = data.registry.read();
    let mut existing: Vec<String> = actions_ids(&actions);
    for d in reg.plugins().iter() {
        let plugin_id = d.id();
        // 停用 / 平台不匹配 / 宿主版本不兼容的插件：不把它的动作挂出来
        if !d.usable() {
            // 停用 / 平台不匹配 / 版本不兼容的插件：不把它的动作挂出来
            continue;
        }
        if d.manifest.actions.is_null() {
            continue;
        }
        let parsed = match ActionRegistry::from_manifest(&plugin_id, &d.manifest.actions) {
            Ok(list) => list,
            Err(e) => {
                tracing::warn!("插件 {plugin_id} 的 actions 声明无效: {}", e.message());
                continue;
            }
        };
        for action in parsed {
            // 跨插件重名（或与内置重名）一律拒绝：先到先得不可靠，直接跳过并告警
            if existing.iter().any(|id| id == &action.id) {
                tracing::warn!(
                    "插件 {plugin_id} 的动作 {} 与已有动作重复，已忽略",
                    action.id
                );
                continue;
            }
            match actions.register(action.clone()) {
                Ok(()) => existing.push(action.id),
                Err(e) => tracing::warn!("插件 {plugin_id} 的动作被拒绝: {}", e.message()),
            }
        }
    }
    actions
}

fn actions_ids(registry: &ActionRegistry) -> Vec<String> {
    // 没有直接暴露全部 ID 的接口：用四类目标的并集即可（每条动作至少有一个 target）
    let mut ids: Vec<String> = Vec::new();
    for k in TargetKind::all() {
        for a in registry.for_target(*k) {
            if !ids.contains(&a.id) {
                ids.push(a.id.clone());
            }
        }
    }
    ids
}

/// 列出适用于某目标的动作（给前端菜单用）。
pub fn actions_for(data: &Shared, target: TargetKind) -> Vec<Action> {
    registry_of(data)
        .for_target(target)
        .into_iter()
        .cloned()
        .collect()
}

/// 按 ID 取一条动作（含插件动作）。
pub fn find_action(data: &Shared, id: &str) -> Option<Action> {
    registry_of(data).get(id).cloned()
}

/// 执行前复查：动作存在、目标有效、插件启用、权限仍够。
///
/// 判定条件本身在 `efto_core::actions::check_execute`；这里只提供宿主侧的四个查询来源。
pub fn recheck(data: &Shared, action_id: &str, target_ok: bool) -> ExecCheck {
    let registry = registry_of(data);
    check_execute(
        &registry,
        action_id,
        target_ok,
        |plugin| {
            let reg = data.registry.read();
            reg.get(plugin).is_some()
        },
        |action| {
            let Some(perm) = action.permission else {
                return Ok(());
            };
            let Some(plugin) = action.source.plugin() else {
                return Ok(());
            };
            let Some(root) = data.plugin_root(plugin) else {
                return Err(format!("插件 {plugin} 未加载"));
            };
            let declared: Vec<efto_core::plugins::Permission> = {
                let reg = data.registry.read();
                reg.plugins()
                    .iter()
                    .find(|d| d.id() == plugin)
                    .map(|d| d.manifest.permissions.clone())
                    .unwrap_or_default()
            };
            let digest = data.grant_digest(plugin, &root);
            let grants = data.plugin_grants.lock();
            // 动作声明的权限必须真的在清单 permissions 里，且已批准 —— 复用同一条判定
            let default_open = data.is_bundled_plugin(plugin);
            let v = grants.verdict_with_default(plugin, &digest, &declared, perm, default_open);
            if v.is_allowed() {
                Ok(())
            } else {
                Err(v.message(perm))
            }
        },
    )
}

/// 动作是内置还是插件（日志 / CLI 输出用）。
pub fn source_label(action: &Action) -> String {
    match &action.source {
        ActionSource::Builtin => "builtin".to_string(),
        ActionSource::Plugin { plugin } => format!("plugin:{plugin}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// 最小 Host 实现（只需要 `registry_of` 读注册表，不发起任何能力调用）。
    struct NullHost;
    impl efto_jsrt::Host for NullHost {
        fn call(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &[serde_json::Value],
        ) -> Result<serde_json::Value, String> {
            Ok(serde_json::Value::Null)
        }
        fn call_async(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &[serde_json::Value],
            _: efto_jsrt::ReplyTo,
            _: u64,
        ) {
        }
        fn send_to_ui(&self, _: &str, _: &str, _: &serde_json::Value) {}
    }

    fn shared() -> crate::state::Shared {
        Arc::new(crate::state::AppData::new(Arc::new(NullHost)))
    }

    #[test]
    fn builtin_registry_is_available_without_plugins() {
        let data = shared();
        let files = actions_for(&data, TargetKind::File);
        let ids: Vec<&str> = files.iter().map(|a| a.id.as_str()).collect();
        assert!(ids.contains(&"file.open"), "{ids:?}");
        assert!(ids.contains(&"file.add_buffer"), "{ids:?}");
        // 稳定排序：字典序
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted);
        // 窗口与选区也都有内置动作
        assert!(!actions_for(&data, TargetKind::Window).is_empty());
        assert!(!actions_for(&data, TargetKind::Selection).is_empty());
        // 内置动作不经插件启用状态：即使没有插件也能找到
        assert!(find_action(&data, "window.focus").is_some());
    }

    #[test]
    fn recheck_reports_unknown_action_and_stale_target() {
        let data = shared();
        let c = recheck(&data, "nope.action", true);
        assert!(matches!(c, ExecCheck::UnknownAction(_)), "{c:?}");
        // 目标已失效：文件被删 / 窗口已关时由调用方传 target_ok=false
        let c = recheck(&data, "file.open", false);
        assert!(matches!(c, ExecCheck::StaleTarget(_)), "{c:?}");
        assert!(c.message().contains("已失效"), "{}", c.message());
        assert!(recheck(&data, "file.open", true).is_ok());
    }

    /// 验收 1：同一文件从搜索与文件缓冲打开时，动作 ID 必须一致。
    ///
    /// 文件缓冲调用 `file_action(path, "<short>")`，短名就是统一 ID 去掉 `file.` 前缀；
    /// 这里逐个对账，避免两边各写一份名字列表（曾各自硬编码过）。
    #[test]
    fn file_buffer_short_names_match_unified_action_ids() {
        let data = shared();
        let ids: Vec<String> = actions_for(&data, TargetKind::File)
            .iter()
            .map(|a| a.id.clone())
            .collect();
        // file_action 接受的全部短名（与 commands::file_action 的 match 分支一致）
        let short_names = [
            "open",
            "open_with",
            "reveal",
            "copy_path",
            "copy_file",
            "add_buffer",
            "delete",
            "remove_buffer",
        ];
        for short in short_names {
            let unified = format!("file.{short}");
            assert!(
                ids.iter().any(|id| *id == unified),
                "file_action 的短名 {short} 在统一动作表里没有对应 ID {unified}"
            );
        }
        // Ctrl+Enter 的快速加入文件缓冲在表里也必须存在，且 ID 是 file.add_buffer
        assert!(ids.iter().any(|id| id == "file.add_buffer"));
    }

    /// 插件动作在宿主侧也能被查到（只来自清单，不运行插件）。
    #[test]
    fn manifest_declared_plugin_actions_are_visible_after_registration() {
        use efto_core::actions::ActionRegistry;
        let raw = serde_json::json!([
            { "id": "file.shred", "title": "彻底删除", "targets": ["file"], "permission": "exec" }
        ]);
        let mut reg = ActionRegistry::builtin();
        for a in ActionRegistry::from_manifest("demo", &raw).unwrap() {
            reg.register(a).unwrap();
        }
        let list = reg.for_target(TargetKind::File);
        // 内置在前、插件在后（同组内按 ID 稳定序）
        assert!(list.first().unwrap().source.is_builtin());
        let last = list.last().unwrap();
        assert_eq!(last.id, "file.shred");
        assert_eq!(last.source, ActionSource::Plugin { plugin: "demo".into() });
        assert_eq!(last.permission, Some(efto_core::plugins::Permission::Exec));
    }

    /// 验收 2（官方集合）：停用插件后，它声明的动作入口从注册表里消失。
    ///
    /// `registry_of` 只收 `usable()` 的插件（`enabled && 平台匹配 && 版本兼容`），
    /// 所以停用的插件不会把动作挂出来。
    #[test]
    fn disabled_plugin_actions_are_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("demo")).unwrap();
        std::fs::write(
            root.join("demo").join("efto-plugin.json"),
            r#"{"name":"demo","version":"0.0.1","main":"main.js",
                "actions":[{"id":"file.shred","title":"彻底删除","targets":["file"]}]}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("demo").join("main.js"),
            b"exports.onPluginEnter = function () {};",
        )
        .unwrap();
        let data = shared();
        {
            let mut reg = data.registry.write();
            *reg = efto_core::plugins::PluginRegistry::discover(&[root.to_path_buf()]);
            reg.set_disabled(&[]);
        }
        // 启用时动作可见
        let ids: Vec<String> = actions_for(&data, TargetKind::File)
            .iter()
            .map(|a| a.id.clone())
            .collect();
        assert!(ids.contains(&"file.shred".to_string()), "{ids:?}");
        // 停用后动作消失
        {
            let mut reg = data.registry.write();
            reg.set_disabled(&["demo".to_string()]);
        }
        let ids2: Vec<String> = actions_for(&data, TargetKind::File)
            .iter()
            .map(|a| a.id.clone())
            .collect();
        assert!(
            !ids2.contains(&"file.shred".to_string()),
            "停用后插件动作不应挂出: {ids2:?}"
        );
        // 内置动作仍在
        assert!(ids2.contains(&"file.open".to_string()));
    }
}

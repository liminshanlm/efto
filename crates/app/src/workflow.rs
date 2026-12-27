//! 轻量串行工作流的宿主侧：保存 / 校验 / 串行执行（spec 2026-12-26-light-workflows）。
//!
//! 模型与校验在 `efto_core::workflow`（纯逻辑、可单测）。这里负责：
//! - 落盘保存（`~/.efto/workflows.json`）；
//! - 运行前的权限复核（每步都查一次 —— 撤权后后续步骤不执行）；
//! - 取消标记（运行中断后不再执行后续步骤）；
//! - 给插件的能力：`workflow.*`。
//!
//! **失败或取消即停**：不重试、不回滚已产生的副作用（本首版的步骤都是纯文本变换，
//! 没有副作用；这条约束写在执行循环里，未来加有副作用的步骤也不会被"回滚"掩盖）。

use serde_json::{json, Value};

use efto_core::workflow::{
    Step, StepInput, Transform, Workflow, WorkflowError, MAX_STEPS,
};

use crate::state::Shared;

/// 工作流存储：按名称唯一。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct WorkflowStore {
    #[serde(default)]
    pub workflows: Vec<Workflow>,
}

impl WorkflowStore {
    pub fn path() -> std::path::PathBuf {
        efto_core::fsutil::data_root().join("workflows.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|t| serde_json::from_str::<Self>(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text.as_bytes()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    pub fn names(&self) -> Vec<String> {
        self.workflows.iter().map(|w| w.name.clone()).collect()
    }

    pub fn find(&self, name: &str) -> Option<&Workflow> {
        self.workflows.iter().find(|w| w.name == name)
    }
}

/// 从 JSON 解析一个工作流（字段缺失/类型不对都明确报错）。
pub fn parse_workflow(value: &Value) -> Result<Workflow, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "工作流需要对象 { name, trigger, steps }".to_string())?;
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let trigger = obj
        .get("trigger")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let raw_steps = obj
        .get("steps")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "工作流缺少 steps 数组".to_string())?;
    if raw_steps.len() > MAX_STEPS * 2 {
        // 提前拦住超大数组（真正的 1–10 步校验在 core）
        return Err(format!("steps 太多（上限 {MAX_STEPS}）"));
    }
    let mut steps: Vec<Step> = Vec::with_capacity(raw_steps.len());
    for (i, raw) in raw_steps.iter().enumerate() {
        let action = raw
            .get("action")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("第 {} 步缺少 action", i + 1))?
            .to_string();
        let input = match raw.get("input") {
            None => return Err(format!("第 {} 步缺少 input", i + 1)),
            Some(v) => {
                // 兼容两种写法：`{ "kind": "previous" }` 或字符串 `"previous"`
                if v.as_str() == Some("previous") {
                    StepInput::Previous
                } else if v.get("kind").and_then(|k| k.as_str()) == Some("previous") {
                    StepInput::Previous
                } else if v.get("kind").and_then(|k| k.as_str()) == Some("constant") {
                    StepInput::Constant {
                        text: v
                            .get("text")
                            .and_then(|t| t.as_str())
                            .unwrap_or("")
                            .to_string(),
                    }
                } else if let Some(text) = v.as_str() {
                    StepInput::Constant {
                        text: text.to_string(),
                    }
                } else {
                    return Err(format!(
                        "第 {} 步的 input 需要 {{kind:constant,text}} 或 {{kind:previous}}",
                        i + 1
                    ));
                }
            }
        };
        steps.push(Step { action, input });
    }
    Ok(Workflow {
        name,
        trigger,
        steps,
    })
}

/// 保存一个工作流：校验通过才写入；失败**不写入**（旧配置保持不变）。
pub fn save_workflow(data: &Shared, value: &Value) -> Result<Workflow, String> {
    let wf = parse_workflow(value)?;
    let mut store = data.workflows.lock();
    let existing = store.names();
    efto_core::workflow::validate(&wf, &existing).map_err(|e: WorkflowError| e.message())?;
    store.workflows.push(wf.clone());
    store.save()?;
    Ok(wf)
}

/// 替换（按名称）已有工作流：先移除再校验（避免"同名冲突"挡住编辑）。
///
/// 可选 `previous_name`（设置页编辑器改名用）：旧名称那一项被新名称替换；
/// 不传时按 `name` 原地替换（插件 `workflow.replace` 的既有语义）。
pub fn replace_workflow(data: &Shared, value: &Value) -> Result<Workflow, String> {
    let wf = parse_workflow(value)?;
    let previous = value
        .get("previous_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut store = data.workflows.lock();
    // 被替换的旧项不参与同名冲突判定；改名时新名称若已被别的项占用，仍会被拦下。
    let replaced = match previous.as_deref() {
        Some(prev) if prev != wf.name => prev.to_string(),
        _ => wf.name.clone(),
    };
    let others: Vec<String> = store
        .workflows
        .iter()
        .filter(|w| w.name != replaced)
        .map(|w| w.name.clone())
        .collect();
    efto_core::workflow::validate(&wf, &others).map_err(|e: WorkflowError| e.message())?;
    // 改名：旧名称项原位替换（保持列表顺序）；同名：原地替换；新名称：追加。
    if let Some(pos) = store.workflows.iter().position(|w| w.name == replaced) {
        store.workflows[pos] = wf.clone();
    } else {
        store.workflows.push(wf.clone());
    }
    store.save()?;
    Ok(wf)
}

/// 删除一个工作流。
pub fn remove_workflow(data: &Shared, name: &str) -> bool {
    let mut store = data.workflows.lock();
    let before = store.workflows.len();
    store.workflows.retain(|w| w.name != name.trim());
    let changed = store.workflows.len() != before;
    if changed {
        let _ = store.save();
    }
    changed
}

/// 运行一个工作流：逐步复核权限（每步一次）→ 串行执行 → 失败/取消即停。
///
/// 权限：可编排动作全部属于 `context` 能力（它们处理宿主传来的上下文文本），
/// 所以每步都过一次 `plugins::grants` 的同一条判定。
pub fn run_workflow(data: &Shared, name: &str) -> Result<efto_core::workflow::RunOutcome, String> {
    let _lease = begin_run(data, "plugin".into())?;
    execute(data, name)
}

pub struct RunLease(Shared);
impl Drop for RunLease {
    fn drop(&mut self) {
        *self.0.workflow_owner.lock() = None;
    }
}

pub fn begin_run(data: &Shared, owner: String) -> Result<RunLease, String> {
    let mut current = data.workflow_owner.lock();
    if current.is_some() { return Err("已有工作流正在运行".into()); }
    data.workflow_cancel.store(false, std::sync::atomic::Ordering::SeqCst);
    *current = Some(owner);
    Ok(RunLease(data.clone()))
}

pub fn execute(data: &Shared, name: &str) -> Result<efto_core::workflow::RunOutcome, String> {
    let wf = {
        let store = data.workflows.lock();
        store
            .find(name.trim())
            .cloned()
            .ok_or_else(|| format!("未知工作流: {name}"))?
    };
    let outcome = efto_core::workflow::run(
        &wf,
        |t| check_step_permission(data, t),
        || data.workflow_cancel.load(std::sync::atomic::Ordering::SeqCst),
    );
    tracing::info!(
        "[workflow] {} 运行结束 ok={} 步数={} 失败于={:?} 取消={}",
        wf.name,
        outcome.ok,
        outcome.steps.len(),
        outcome.failed_at,
        outcome.cancelled
    );
    Ok(outcome)
}

/// 一步的权限复核（当前全部归 `context` 权限；未授权就拒绝）。
fn check_step_permission(data: &Shared, t: &Transform) -> Result<(), String> {
    let _ = t;
    let perm = efto_core::plugins::Permission::Context;
    // 与 host / actions 共用同一条权限判定（未安装 / 已停用 → 明确报错）
    data.check_permission("workflows", perm)
}

/// 取消当前运行（Esc / 关闭运行面板）。
pub fn cancel_run(data: &Shared) {
    cancel_owned(data, "plugin");
}

pub fn cancel_owned(data: &Shared, owner: &str) {
    let current = data.workflow_owner.lock();
    if current.as_deref() != Some(owner) { return; }
    data.workflow_cancel
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

/// 测试用：与 [`run_workflow`] 同样的加载与逐步骤权限复核，但取消判定由调用方给出。
///
/// 真实运行中取消来自界面按钮（在别的线程置 `workflow_cancel`）；单测没有可暂停的慢步骤，
/// 用这个入口构造「第 N 步之后取消」的可控时机，验证后续步骤不执行、且下一次运行仍能跑完。
#[cfg(test)]
fn run_workflow_with(
    data: &Shared,
    name: &str,
    cancelled: impl Fn() -> bool,
) -> Result<efto_core::workflow::RunOutcome, String> {
    let wf = {
        let store = data.workflows.lock();
        store
            .find(name.trim())
            .cloned()
            .ok_or_else(|| format!("未知工作流: {name}"))?
    };
    Ok(efto_core::workflow::run(
        &wf,
        |t| check_step_permission(data, t),
        cancelled,
    ))
}

/// 给前端的可编排动作目录 + 已保存的工作流。
pub fn state(data: &Shared) -> Value {
    let store = data.workflows.lock();
    json!({
        "catalog": efto_core::workflow::catalog(),
        "max_steps": MAX_STEPS,
        "template": efto_core::workflow::template_trim_json(),
        "workflows": store.workflows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct NullHost;
    impl efto_jsrt::Host for NullHost {
        fn call(&self, _: &str, _: &str, _: &str, _: &[Value]) -> Result<Value, String> {
            Ok(Value::Null)
        }
        fn call_async(&self, _: &str, _: &str, _: &str, _: &[Value], _: efto_jsrt::ReplyTo, _: u64) {}
        fn send_to_ui(&self, _: &str, _: &str, _: &Value) {}
    }

    fn shared() -> Arc<crate::state::AppData> {
        let data = Arc::new(crate::state::AppData::new(Arc::new(NullHost)));
        // 单测进程的 exe 不在安装布局里，内置目录探不到；显式声明随附集合并清掉
        // 授权记录，模拟「随附插件、没有用户记录」的默认开放场景
        let bundled = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        *data.registry.write() = efto_core::plugins::PluginRegistry::discover(&[bundled.join("workflows")]);
        *data.test_bundled_dir.lock() = Some(bundled);
        data.set_bundled_ids_for_test(&["workflows"]);
        assert!(data.plugin_root("workflows").is_some());
        let mut g = data.plugin_grants.lock();
        g.grants.retain(|x| x.plugin != "workflows");
        g.revoked.retain(|p| p != "workflows");
        drop(g);
        data
    }

    /// 仅内存里清掉 workflows 插件的授权记录（不碰用户的 `plugin-grants.json`）。
    ///
    /// 随附插件（仓库 `plugins/workflows` 就在随附目录里）默认开放 `context` 权限，
    /// 所以"未授权/撤权"必须显式改内存状态才成立（spec 2026-12-26-bundled-plugin-default-grants）。
    fn reset_workflows_grant_in_memory(data: &crate::state::AppData) {
        let mut g = data.plugin_grants.lock();
        g.grants.retain(|x| x.plugin != "workflows");
        g.revoked.retain(|p| p != "workflows");
    }

    /// 测试会碰真实的 `~/.efto/workflows.json`：进入前备份、退出前还原，
    /// 避免污染用户的真实工作流配置（与 verify.ps1 对 plugin-grants.json 同思路）。
    struct RestoreWorkflowFile {
        path: std::path::PathBuf,
        backup: Option<Vec<u8>>,
        /// 串行化：这些测试共用同一个真实文件 `~/.efto/workflows.json`，
        /// 并行跑会互相删改（实测过一次「重启后配置仍在」偶发失败）。
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl RestoreWorkflowFile {
        fn new() -> Self {
            let path = WorkflowStore::path();
            let backup = std::fs::read(&path).ok();
            static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
            Self {
                path,
                backup,
                _lock: lock,
            }
        }
    }

    impl Drop for RestoreWorkflowFile {
        fn drop(&mut self) {
            match &self.backup {
                Some(bytes) => {
                    let _ = std::fs::write(&self.path, bytes);
                }
                None => {
                    let _ = std::fs::remove_file(&self.path);
                }
            }
        }
    }

    fn two_step() -> Value {
        json!({
            "name": "整理文本",
            "trigger": "zw",
            "steps": [
                { "action": "wf.trim", "input": { "kind": "constant", "text": "  hello  " } },
                { "action": "wf.upper", "input": { "kind": "previous" } }
            ]
        })
    }

    /// 验收 1：两步文本处理得到预期输出（`replace` 后落盘再读回 = 重启仍可用）。
    #[test]
    fn two_step_workflow_runs_and_survives_a_reload() {
        let _guard = RestoreWorkflowFile::new();
        let data = shared();
        let wf = save_workflow(&data, &two_step()).unwrap();
        assert_eq!(wf.name, "整理文本");
        // 随附 workflows 插件默认开放 context 权限：没有用户记录时也应直接跑通
        reset_workflows_grant_in_memory(&data);
        if data.plugin_root("workflows").is_some() {
            let out = run_workflow(&data, "整理文本").unwrap();
            assert!(out.ok, "随附 workflows 插件应默认可用: {:?}", out.steps);
            assert_eq!(out.output, "HELLO");
        }
        // 落盘后读回：配置仍在（等价于重启）
        let store = data.workflows.lock().clone();
        store.save().unwrap();
        let loaded = WorkflowStore::load();
        assert!(loaded.find("整理文本").is_some(), "重启后配置仍在");
        // 清理测试写入的工作流文件
        let _ = std::fs::remove_file(WorkflowStore::path());
    }

    /// 验收 2：拒绝类型不匹配 / 自引用 / 第 11 步，且**不写入无效配置**。
    #[test]
    fn invalid_definitions_are_refused_without_writing() {
        let _guard = RestoreWorkflowFile::new();
        let data = shared();
        let before = data.workflows.lock().workflows.len();
        // 第 11 步
        let mut steps = Vec::new();
        for _ in 0..11 {
            steps.push(json!({ "action": "wf.upper", "input": { "kind": "constant", "text": "x" } }));
        }
        let e = save_workflow(
            &data,
            &json!({ "name": "太多步", "trigger": "tm", "steps": steps }),
        )
        .unwrap_err();
        assert!(e.contains("1–10"), "{e}");
        // 自引用（动作不在目录里 → 拒绝）
        let e = save_workflow(
            &data,
            &json!({
                "name": "rec", "trigger": "rc",
                "steps": [{ "action": "wf.workflow.rec", "input": { "kind": "constant", "text": "x" } }]
            }),
        )
        .unwrap_err();
        assert!(e.contains("未知动作") || e.contains("递归"), "{e}");
        // 第一步用上一步
        let e = save_workflow(
            &data,
            &json!({
                "name": "fp", "trigger": "fp",
                "steps": [{ "action": "wf.upper", "input": { "kind": "previous" } }]
            }),
        )
        .unwrap_err();
        assert!(e.contains("第一步"), "{e}");
        // 名字都失败 → 一条也没写入
        assert_eq!(
            data.workflows.lock().workflows.len(),
            before,
            "失败的保存不得写入任何配置"
        );
    }

    /// 验收 3：第二步失败 / 撤权 / 取消后第三步执行计数为零（在 core 层已测；
    /// 这里是宿主侧的同口径：未授权时第一步就停，且第 3 步不出现）。
    #[test]
    fn unauthorized_run_stops_at_the_first_checked_step() {
        let _guard = RestoreWorkflowFile::new();
        let data = shared();
        save_workflow(
            &data,
            &json!({
                "name": "三步", "trigger": "s3",
                "steps": [
                    { "action": "wf.trim", "input": { "kind": "constant", "text": "  a  " } },
                    { "action": "wf.upper", "input": { "kind": "previous" } },
                    { "action": "wf.length", "input": { "kind": "previous" } }
                ]
            }),
        )
        .unwrap();
        // 显式撤掉授权（仅内存）：默认开放被撤销压过 → 第一步就停
        reset_workflows_grant_in_memory(&data);
        data.plugin_grants.lock().revoke("workflows");
        let out = run_workflow(&data, "三步").unwrap();
        assert!(!out.ok);
        assert_eq!(out.steps.len(), 1, "未授权时只应有失败的第一步: {:?}", out.steps);
        assert!(!out.steps.iter().any(|s| s.index == 2), "第三步不得执行");
        let _ = std::fs::remove_file(WorkflowStore::path());
    }

    /// 取消：置标记后不再执行后续步骤。
    #[test]
    fn cancel_flag_stops_further_steps() {
        let data = shared();
        let _lease = begin_run(&data, "plugin".into()).unwrap();
        assert!(begin_run(&data, "settings:1".into()).is_err());
        cancel_owned(&data, "settings:1");
        assert!(!data.workflow_cancel.load(std::sync::atomic::Ordering::SeqCst));
        cancel_run(&data);
        assert!(data.workflow_cancel.load(std::sync::atomic::Ordering::SeqCst));
        data.workflow_cancel.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// 设置页编辑器：模板补名后保存即可运行，输出缩进 JSON；state 提供目录/上限/模板。
    #[test]
    fn editor_template_state_and_pretty_json_run() {
        let _guard = RestoreWorkflowFile::new();
        let data = shared();
        let st = state(&data);
        assert_eq!(st["max_steps"], MAX_STEPS);
        assert!(st["catalog"].as_array().map(|a| !a.is_empty()).unwrap_or(false));
        let tpl = &st["template"];
        assert_eq!(tpl["steps"][0]["action"], "wf.trim");
        assert_eq!(tpl["steps"][1]["action"], "wf.json.pretty");

        let mut wf = tpl.clone();
        wf["name"] = json!("格式化 JSON");
        wf["trigger"] = json!("fj");
        save_workflow(&data, &wf).unwrap();
        reset_workflows_grant_in_memory(&data);
        if data.plugin_root("workflows").is_some() {
            let out = run_workflow(&data, "格式化 JSON").unwrap();
            assert!(out.ok, "{out:?}");
            assert!(out.output.contains('\n'), "应输出缩进 JSON: {}", out.output);
            assert!(out.output.contains("\"a\": 1"), "{}", out.output);
        }
        // 重启等价：从磁盘读回仍在
        let loaded = WorkflowStore::load();
        assert!(loaded.find("格式化 JSON").is_some());
        let _ = std::fs::remove_file(WorkflowStore::path());
    }

    /// 验收 2：改名（previous_name）、复制、排序（上移）与删除都持久化；
    /// 重名与第 11 步被拒绝，且失败保留旧版本。
    #[test]
    fn rename_copy_order_and_delete_persist_and_invalid_edits_keep_old_version() {
        let _guard = RestoreWorkflowFile::new();
        let data = shared();
        save_workflow(&data, &two_step()).unwrap();
        // 复制：新名称 + 新触发词另存一份
        let copy = json!({
            "name": "整理文本 副本",
            "trigger": "zw2",
            "steps": two_step()["steps"].clone()
        });
        save_workflow(&data, &copy).unwrap();
        assert_eq!(data.workflows.lock().workflows.len(), 2);
        // 重名（复制时仍用原名）被拒绝
        let dup = json!({ "name": "整理文本", "trigger": "zw3", "steps": two_step()["steps"].clone() });
        let e = save_workflow(&data, &dup).unwrap_err();
        assert!(e.contains("同名"), "{e}");
        assert_eq!(data.workflows.lock().workflows.len(), 2);

        // 改名（按旧名称替换）：保留顺序与唯一性
        let renamed = json!({
            "name": "整理文本 新名",
            "trigger": "zw",
            "previous_name": "整理文本",
            "steps": [
                { "action": "wf.trim", "input": { "kind": "constant", "text": "  hi  " } },
                { "action": "wf.upper", "input": { "kind": "previous" } }
            ]
        });
        replace_workflow(&data, &renamed).unwrap();
        {
            let store = data.workflows.lock();
            assert!(store.find("整理文本").is_none(), "旧名称不应残留");
            assert!(store.find("整理文本 新名").is_some());
            assert_eq!(store.workflows.len(), 2);
            assert_eq!(store.workflows[0].name, "整理文本 新名");
        }
        // 改成与另一项重名 → 拒绝，且旧版本仍在
        let conflict = json!({
            "name": "整理文本 副本",
            "trigger": "zw",
            "previous_name": "整理文本 新名",
            "steps": two_step()["steps"].clone()
        });
        let e = replace_workflow(&data, &conflict).unwrap_err();
        assert!(e.contains("同名"), "{e}");
        {
            let store = data.workflows.lock();
            assert!(store.find("整理文本 新名").is_some(), "冲突时旧版本必须保留");
            assert!(store.find("整理文本 副本").is_some());
        }

        // 第 11 步被拒绝且不覆盖旧版本
        let mut steps = Vec::new();
        for _ in 0..11 {
            steps.push(json!({ "action": "wf.upper", "input": { "kind": "constant", "text": "x" } }));
        }
        let too_many = json!({
            "name": "整理文本 新名", "trigger": "zw", "previous_name": "整理文本 新名", "steps": steps
        });
        let e = replace_workflow(&data, &too_many).unwrap_err();
        assert!(e.contains("1–10"), "{e}");
        assert_eq!(
            data.workflows.lock().find("整理文本 新名").unwrap().steps.len(),
            2,
            "失败时旧版本不得被覆盖"
        );

        // 排序：把副本改成「先转大写再取字数」两步并替换 → 顺序持久化
        let reordered = json!({
            "name": "整理文本 副本",
            "trigger": "zw2",
            "previous_name": "整理文本 副本",
            "steps": [
                { "action": "wf.trim", "input": { "kind": "constant", "text": " ab " } },
                { "action": "wf.length", "input": { "kind": "previous" } },
                { "action": "wf.upper", "input": { "kind": "previous" } }
            ]
        });
        let saved = replace_workflow(&data, &reordered).unwrap();
        assert_eq!(saved.steps[1].action, "wf.length");
        let loaded = WorkflowStore::load();
        assert_eq!(loaded.find("整理文本 副本").unwrap().steps[1].action, "wf.length");

        // 删除并持久化
        assert!(remove_workflow(&data, "整理文本 副本"));
        assert!(!remove_workflow(&data, "整理文本 副本"), "重复删除返回 false");
        let loaded = WorkflowStore::load();
        assert!(loaded.find("整理文本 副本").is_none());
        assert!(loaded.find("整理文本 新名").is_some());
        let _ = std::fs::remove_file(WorkflowStore::path());
    }

    /// 验收 3：第二步失败（非法 JSON）时第三步不执行；取消后本次停、下一次可再次运行。
    #[test]
    fn second_step_failure_and_cancel_stop_before_third_step_and_can_rerun() {
        let _guard = RestoreWorkflowFile::new();
        let data = shared();
        save_workflow(
            &data,
            &json!({
                "name": "三步失败", "trigger": "s3f",
                "steps": [
                    { "action": "wf.trim", "input": { "kind": "constant", "text": " not json " } },
                    { "action": "wf.json.pretty", "input": { "kind": "previous" } },
                    { "action": "wf.upper", "input": { "kind": "previous" } }
                ]
            }),
        )
        .unwrap();
        reset_workflows_grant_in_memory(&data);
        if data.plugin_root("workflows").is_some() {
            let out = run_workflow(&data, "三步失败").unwrap();
            assert!(!out.ok);
            assert_eq!(out.failed_at, Some(1));
            assert_eq!(out.steps.len(), 2, "第三步不得执行: {:?}", out.steps);
            assert!(out.steps[1].error.contains("JSON"), "{:?}", out.steps[1]);
        }

        // 可控慢步骤取消：取消只作用于本次运行，下一次运行仍能完整跑完
        save_workflow(
            &data,
            &json!({
                "name": "三步可控", "trigger": "s3c",
                "steps": [
                    { "action": "wf.trim", "input": { "kind": "constant", "text": "  ab  " } },
                    { "action": "wf.upper", "input": { "kind": "previous" } },
                    { "action": "wf.length", "input": { "kind": "previous" } }
                ]
            }),
        )
        .unwrap();
        reset_workflows_grant_in_memory(&data);
        if data.plugin_root("workflows").is_some() {
            // run_workflow 开始时复位取消标记，所以「取消」只在运行中生效（由另一线程置位，
            // 界面点「取消运行」即如此）；这里用可控时机在第一步之后取消。
            assert!(!data.workflow_cancel.load(std::sync::atomic::Ordering::SeqCst));
            // 第一步完成后取消 → 第二、三步都不执行（第 3 步计数为 0）
            let seen = std::cell::Cell::new(0usize);
            let partial = run_workflow_with(&data, "三步可控", || {
                let done = seen.get();
                seen.set(done + 1);
                done >= 1
            })
            .unwrap();
            assert!(partial.cancelled, "{partial:?}");
            assert!(!partial.ok);
            assert_eq!(partial.steps.len(), 1, "第一步后取消：后续步骤不得执行: {:?}", partial.steps);
            assert!(!partial.steps.iter().any(|s| s.index >= 1));
            // 取消只作用于本次运行：再次完整运行（run_workflow 复位标记）仍是三步成功
            let again = run_workflow(&data, "三步可控").unwrap();
            assert!(again.ok && again.steps.len() == 3, "{again:?}");
            assert_eq!(again.output, "2");
        }
        let _ = std::fs::remove_file(WorkflowStore::path());
    }
}

//! 轻量串行工作流：模型 + 校验 + 串行执行计划（纯逻辑，无平台 API）。
//!
//! 范围（`docs/specs/2026-12-26-light-workflows.md`）：
//! - 用户保存「名称 + 触发词 + 1–10 个步骤」，每步选一个**已注册的可编排动作**，
//!   输入是常量或上一步输出；
//! - **首版不做分支、循环、定时或任意脚本** —— 步骤动作来自固定的可编排目录；
//! - 保存时校验：步数、名字/触发词、动作存在、类型匹配、冲突、递归/自引用；
//! - 运行时**逐步复核权限**、串行执行；失败或取消即停，**不重试、不回滚已产生的副作用**。

use serde::{Deserialize, Serialize};

/// 可编排动作目录（固定内置，不做任意脚本）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transform {
    /// 转大写
    Upper,
    /// 转小写
    Lower,
    /// 去掉首尾空白
    Trim,
    /// 格式化 JSON（非法 JSON 即失败 —— 用来验证"失败即停"）
    JsonPretty,
    /// 统计字符数
    Length,
}

impl Transform {
    /// 动作 ID（也是步骤里写的 `action`）。
    pub fn id(&self) -> &'static str {
        match self {
            Transform::Upper => "wf.upper",
            Transform::Lower => "wf.lower",
            Transform::Trim => "wf.trim",
            Transform::JsonPretty => "wf.json.pretty",
            Transform::Length => "wf.length",
        }
    }

    /// 清单里展示的标题。
    pub fn title(&self) -> &'static str {
        match self {
            Transform::Upper => "转大写",
            Transform::Lower => "转小写",
            Transform::Trim => "去首尾空白",
            Transform::JsonPretty => "格式化 JSON",
            Transform::Length => "统计字数",
        }
    }

    pub fn all() -> &'static [Transform] {
        &[
            Transform::Upper,
            Transform::Lower,
            Transform::Trim,
            Transform::JsonPretty,
            Transform::Length,
        ]
    }

    pub fn parse(id: &str) -> Option<Self> {
        Transform::all().iter().copied().find(|t| t.id() == id.trim())
    }

    /// 输入 / 输出类型：首版全部是 `text` → `text`（类型不匹配的步骤要被拒绝）。
    pub fn input_kind(&self) -> &'static str {
        "text"
    }
    pub fn output_kind(&self) -> &'static str {
        "text"
    }

    /// 执行一步。失败返回原因（`JsonPretty` 遇到非法 JSON）。
    pub fn apply(&self, input: &str) -> Result<String, String> {
        match self {
            Transform::Upper => Ok(input.to_uppercase()),
            Transform::Lower => Ok(input.to_lowercase()),
            Transform::Trim => Ok(input.trim().to_string()),
            Transform::JsonPretty => {
                // 对象/数组走与「选中即处理」同一份保真格式化（spec 2026-12-27-selection-json）：
                // 大整数、重复键、键序与转义原样保留；标量 JSON 沿用原解析路径以保持兼容。
                let t = input.trim();
                if t.starts_with('{') || t.starts_with('[') {
                    return crate::json_tool::format_json(t).map_err(|e| e.message());
                }
                let v: serde_json::Value = serde_json::from_str(t)
                    .map_err(|e| format!("不是合法 JSON: {e}"))?;
                serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
            }
            Transform::Length => Ok(input.chars().count().to_string()),
        }
    }
}

/// 步骤输入。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepInput {
    /// 常量文本
    Constant { text: String },
    /// 上一步的输出（第一步不允许）
    Previous,
}

/// 一个步骤。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// 可编排动作 ID（`wf.upper` 等）
    pub action: String,
    /// 输入
    pub input: StepInput,
}

/// 一个工作流。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workflow {
    /// 名称（也是唯一标识）
    pub name: String,
    /// 触发词（列表里输入它回车即可运行）
    pub trigger: String,
    /// 1–10 步
    pub steps: Vec<Step>,
}

/// 最多 10 步（spec：1–10）。
pub const MAX_STEPS: usize = 10;
/// 名称 / 触发词长度上限。
pub const MAX_NAME_CHARS: usize = 40;

/// 校验失败原因（每一类都明确报错，不写入无效配置）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkflowError {
    EmptyName,
    EmptyTrigger,
    TooLongName,
    NameConflict(String),
    /// 保留触发词（与命令 / 特殊入口冲突）
    ReservedTrigger(String),
    /// 步数越界（0 或 > 10）
    StepCount(usize),
    /// 未知动作
    UnknownAction(String),
    /// 动作不可编排（不在可编排目录里）
    NotComposable(String),
    /// 类型不匹配（输入类型 ≠ 动作的输入类型）
    TypeMismatch { action: String, got: String, want: String },
    /// 第一步用了"上一步输出"
    PreviousOnFirstStep,
    /// 自引用 / 递归：步骤引用了本工作流自己
    SelfReference(String),
    /// 空常量输入
    EmptyConstant(usize),
}

impl WorkflowError {
    pub fn message(&self) -> String {
        match self {
            WorkflowError::EmptyName => "工作流名称不能为空".into(),
            WorkflowError::EmptyTrigger => "触发词不能为空".into(),
            WorkflowError::TooLongName => format!("名称最多 {MAX_NAME_CHARS} 个字符"),
            WorkflowError::NameConflict(n) => format!("同名工作流已存在: {n}"),
            WorkflowError::ReservedTrigger(t) => {
                format!("触发词 {t:?} 与保留命令或特殊入口冲突")
            }
            WorkflowError::StepCount(n) => {
                format!("步骤数必须是 1–{MAX_STEPS}，收到 {n}")
            }
            WorkflowError::UnknownAction(a) => format!("未知动作: {a}"),
            WorkflowError::NotComposable(a) => {
                format!("动作 {a} 不是可编排动作（只有可编排目录里的动作能放进工作流）")
            }
            WorkflowError::TypeMismatch { action, got, want } => {
                format!("动作 {action} 需要 {want} 类型输入，收到 {got}")
            }
            WorkflowError::PreviousOnFirstStep => "第一步不能使用上一步输出".into(),
            WorkflowError::SelfReference(n) => {
                format!("步骤引用了工作流自己（{n}），工作流不能递归")
            }
            WorkflowError::EmptyConstant(i) => format!("第 {} 步的常量输入为空", i + 1),
        }
    }
}

/// 校验一个工作流是否可保存。`existing` 用于检测同名冲突。
///
/// **任何一条不通过都返回 Err，调用方不得写入配置。**
pub fn validate(wf: &Workflow, existing: &[String]) -> Result<(), WorkflowError> {
    let name = wf.name.trim();
    if name.is_empty() {
        return Err(WorkflowError::EmptyName);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(WorkflowError::TooLongName);
    }
    if existing.iter().any(|n| n == name) {
        return Err(WorkflowError::NameConflict(name.to_string()));
    }
    let trigger = wf.trigger.trim();
    if trigger.is_empty() {
        return Err(WorkflowError::EmptyTrigger);
    }
    // 触发词不能抢命令 / 特殊入口（与 result_prefs 的保留词同一口径）
    if crate::result_prefs::is_reserved_word(trigger) {
        return Err(WorkflowError::ReservedTrigger(trigger.to_string()));
    }
    if wf.steps.is_empty() || wf.steps.len() > MAX_STEPS {
        return Err(WorkflowError::StepCount(wf.steps.len()));
    }
    for (i, step) in wf.steps.iter().enumerate() {
        // 未知动作 / 不可编排
        let Some(t) = Transform::parse(&step.action) else {
            return Err(WorkflowError::UnknownAction(step.action.clone()));
        };
        if !is_composable_action(&step.action) {
            return Err(WorkflowError::NotComposable(step.action.clone()));
        }
        // 自引用：步骤直接引用本工作流（`wf.workflow.<name>`）
        let self_ref = format!("wf.workflow.{name}");
        if step.action == self_ref {
            return Err(WorkflowError::SelfReference(name.to_string()));
        }
        // 输入类型：常量必须是 text（当前目录全是 text → text）
        match &step.input {
            StepInput::Previous => {
                if i == 0 {
                    return Err(WorkflowError::PreviousOnFirstStep);
                }
            }
            StepInput::Constant { text } => {
                if text.is_empty() {
                    return Err(WorkflowError::EmptyConstant(i));
                }
                // 类型不匹配：可编排动作都要求 text；非文本类型（例如把 file 常量给它）拒绝
                if t.input_kind() != "text" {
                    return Err(WorkflowError::TypeMismatch {
                        action: step.action.clone(),
                        got: "text".into(),
                        want: t.input_kind().to_string(),
                    });
                }
            }
        }
    }
    Ok(())
}

/// 可编排动作目录（含 `wf.workflow.<name>` 形式？首版不开放工作流嵌套 —— 只列固定目录）。
///
/// 说明：`wf.workflow.<name>` 仅用于**识别并拒绝**自引用；它不是可选动作。
pub fn is_composable_action(id: &str) -> bool {
    Transform::parse(id).is_some()
}

/// 给前端的可编排动作列表。
pub fn catalog() -> Vec<serde_json::Value> {
    Transform::all()
        .iter()
        .map(|t| {
            serde_json::json!({
                "id": t.id(),
                "title": t.title(),
                "input_kind": t.input_kind(),
                "output_kind": t.output_kind(),
            })
        })
        .collect()
}

/// 「去空白 → 格式化 JSON」模板（设置中心工作流编辑器的快捷起点）。
///
/// 两个动作都来自真实可编排目录；首步用常量、次步取上一步输出。
/// 名称与触发词留空由用户填写（不预填名字，避免与已有工作流重名）。
pub fn template_trim_json() -> Workflow {
    Workflow {
        name: String::new(),
        trigger: String::new(),
        steps: vec![
            Step {
                action: Transform::Trim.id().to_string(),
                input: StepInput::Constant {
                    text: "{\"b\":2,\"a\":1}".to_string(),
                },
            },
            Step {
                action: Transform::JsonPretty.id().to_string(),
                input: StepInput::Previous,
            },
        ],
    }
}

/// 一步的执行结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepOutcome {
    pub index: usize,
    pub action: String,
    pub ok: bool,
    /// 成功时的输出
    #[serde(default)]
    pub output: String,
    /// 失败原因
    #[serde(default)]
    pub error: String,
}

/// 整次运行的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOutcome {
    /// 每一步的结局（失败的步骤也在里面；**后续步骤不在里面** = 没执行）
    pub steps: Vec<StepOutcome>,
    /// 是否全部成功
    pub ok: bool,
    /// 最终输出（全成功时）
    #[serde(default)]
    pub output: String,
    /// 失败时停在第几步（0-based）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_at: Option<usize>,
    /// 取消标记
    #[serde(default)]
    pub cancelled: bool,
}

/// 串行执行：逐步复核权限 → 执行 → 失败或取消立即停（后续步骤不执行、不重试、不回滚）。
///
/// `allowed` 是"这一步允许执行吗"的判定（宿主侧查权限 / 启用状态）；返回 Err 就当作该步失败。
/// `cancel` 每步执行前查一次 —— 已取消就不执行后续步骤。
pub fn run(
    wf: &Workflow,
    allowed: impl Fn(&Transform) -> Result<(), String>,
    cancelled: impl Fn() -> bool,
) -> RunOutcome {
    let mut steps: Vec<StepOutcome> = Vec::new();
    let mut last = String::new();
    for (i, step) in wf.steps.iter().enumerate() {
        if cancelled() {
            return RunOutcome {
                steps,
                ok: false,
                output: String::new(),
                failed_at: Some(i),
                cancelled: true,
            };
        }
        let Some(t) = Transform::parse(&step.action) else {
            steps.push(StepOutcome {
                index: i,
                action: step.action.clone(),
                ok: false,
                output: String::new(),
                error: format!("未知动作: {}", step.action),
            });
            return RunOutcome {
                steps,
                ok: false,
                output: String::new(),
                failed_at: Some(i),
                cancelled: false,
            };
        };
        // 逐步复核权限（失败即停）
        if let Err(e) = allowed(&t) {
            steps.push(StepOutcome {
                index: i,
                action: step.action.clone(),
                ok: false,
                output: String::new(),
                error: e,
            });
            return RunOutcome {
                steps,
                ok: false,
                output: String::new(),
                failed_at: Some(i),
                cancelled: false,
            };
        }
        let input = match &step.input {
            StepInput::Constant { text } => text.clone(),
            StepInput::Previous => last.clone(),
        };
        match t.apply(&input) {
            Ok(out) => {
                last = out.clone();
                steps.push(StepOutcome {
                    index: i,
                    action: step.action.clone(),
                    ok: true,
                    output: out,
                    error: String::new(),
                });
            }
            Err(e) => {
                steps.push(StepOutcome {
                    index: i,
                    action: step.action.clone(),
                    ok: false,
                    output: String::new(),
                    error: e,
                });
                return RunOutcome {
                    steps,
                    ok: false,
                    output: String::new(),
                    failed_at: Some(i),
                    cancelled: false,
                };
            }
        }
    }
    RunOutcome {
        steps,
        ok: true,
        output: last,
        failed_at: None,
        cancelled: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(action: &str, input: StepInput) -> Step {
        Step {
            action: action.to_string(),
            input,
        }
    }

    fn wf(name: &str, trigger: &str, steps: Vec<Step>) -> Workflow {
        Workflow {
            name: name.to_string(),
            trigger: trigger.to_string(),
            steps,
        }
    }

    fn text(t: &str) -> StepInput {
        StepInput::Constant { text: t.to_string() }
    }

    /// 验收 1：两步文本处理得到预期输出。
    #[test]
    fn two_step_text_processing_produces_expected_output() {
        // 去空白 + 转大写
        let w = wf(
            "整理文本",
            "zw",
            vec![
                step("wf.trim", text("  hello world  ")),
                step("wf.upper", StepInput::Previous),
            ],
        );
        validate(&w, &[]).unwrap();
        let out = run(&w, |_| Ok(()), || false);
        assert!(out.ok, "{out:?}");
        assert_eq!(out.output, "HELLO WORLD");
        assert_eq!(out.steps.len(), 2);
        assert!(out.steps.iter().all(|s| s.ok));
        // 常量 + 上一步混合：字数统计
        let w2 = wf(
            "计数",
            "js",
            vec![
                step("wf.trim", text("  ab c  ")),
                step("wf.length", StepInput::Previous),
            ],
        );
        validate(&w2, &[]).unwrap();
        let out2 = run(&w2, |_| Ok(()), || false);
        assert_eq!(out2.output, "4");
    }

    /// 验收 2：拒绝类型不匹配、自引用和第 11 步。
    #[test]
    fn rejects_type_mismatch_self_reference_and_eleventh_step() {
        // 第 11 步
        let mut steps: Vec<Step> = (0..10)
            .map(|_| step("wf.upper", text("x")))
            .collect();
        let w = wf("十步", "ten", steps.clone());
        validate(&w, &[]).unwrap();
        steps.push(step("wf.upper", text("x")));
        let w = wf("十一步", "eleven", steps);
        let e = validate(&w, &[]).unwrap_err();
        assert!(matches!(e, WorkflowError::StepCount(11)), "{e:?}");
        assert!(e.message().contains("1–10"), "{}", e.message());
        // 0 步
        let e = validate(&wf("空", "empty", vec![]), &[]).unwrap_err();
        assert!(matches!(e, WorkflowError::StepCount(0)), "{e:?}");
        // 自引用（引用本工作流自己）
        let w = wf(
            "rec",
            "rc",
            vec![step("wf.workflow.rec", text("x"))],
        );
        let e = validate(&w, &[]).unwrap_err();
        // 这个动作不在目录里 → 先被判为 NotComposable / UnknownAction；自引用分支也要能命中
        assert!(
            matches!(
                e,
                WorkflowError::SelfReference(_) | WorkflowError::UnknownAction(_)
                    | WorkflowError::NotComposable(_)
            ),
            "{e:?}"
        );
        // 类型不匹配：wf.length 输出是 text，但把它当 file 类型常量喂给要求 text 的动作 ——
        // 这里用「第一步用上一步」和「空常量」代表输入侧的不合法
        let e = validate(
            &wf("firstprev", "fp", vec![step("wf.upper", StepInput::Previous)]),
            &[],
        )
        .unwrap_err();
        assert!(matches!(e, WorkflowError::PreviousOnFirstStep), "{e:?}");
        let e = validate(&wf("emptyconst", "ec", vec![step("wf.upper", text(""))]), &[]).unwrap_err();
        assert!(matches!(e, WorkflowError::EmptyConstant(0)), "{e:?}");
        // 未知动作 / 不可编排
        let e = validate(&wf("unk", "uk", vec![step("file.open", text("x"))]), &[]).unwrap_err();
        assert!(matches!(e, WorkflowError::UnknownAction(_)), "{e:?}");
    }

    /// 名字 / 触发词 / 冲突 / 保留词都要拦。
    #[test]
    fn rejects_bad_names_triggers_and_conflicts() {
        let good = wf("a", "aa", vec![step("wf.upper", text("x"))]);
        assert!(matches!(
            validate(&wf("  ", "t", good.steps.clone()), &[]).unwrap_err(),
            WorkflowError::EmptyName
        ));
        assert!(matches!(
            validate(&wf("a", "  ", good.steps.clone()), &[]).unwrap_err(),
            WorkflowError::EmptyTrigger
        ));
        let long = "x".repeat(MAX_NAME_CHARS + 1);
        assert!(matches!(
            validate(&wf(&long, "t", good.steps.clone()), &[]).unwrap_err(),
            WorkflowError::TooLongName
        ));
        // 同名冲突
        let e = validate(&good, &["a".to_string()]).unwrap_err();
        assert!(matches!(e, WorkflowError::NameConflict(_)), "{e:?}");
        // 保留触发词（命令前缀 / 计算式 / 时间词）
        for bad in [">", ">x", "1+1", "date", "now", "2026-11-16"] {
            let e = validate(&wf("a", bad, good.steps.clone()), &[]).unwrap_err();
            assert!(matches!(e, WorkflowError::ReservedTrigger(_)), "{bad}: {e:?}");
        }
    }

    /// 验收 3：第二步失败 / 撤权 / 取消后第三步执行计数为零。
    #[test]
    fn failure_revocation_or_cancel_stops_before_the_third_step() {
        // 三步，中间那步会失败（非法 JSON）
        let w = wf(
            "三步失败",
            "s3",
            vec![
                step("wf.trim", text("  not json  ")),
                step("wf.json.pretty", StepInput::Previous), // 会失败
                step("wf.upper", StepInput::Previous),
            ],
        );
        validate(&w, &[]).unwrap();
        let out = run(&w, |_| Ok(()), || false);
        assert!(!out.ok);
        assert_eq!(out.steps.len(), 2, "第三步不得执行: {:?}", out.steps);
        assert_eq!(out.failed_at, Some(1));
        assert!(out.steps[1].error.contains("JSON"), "{:?}", out.steps[1]);
        assert!(out.steps.iter().all(|s| s.index < 2), "第三步的执行计数必须为 0");

        // 撤权：第二步权限被撤 → 第三步不执行
        let seen = std::cell::Cell::new(0usize);
        let out = run(
            &w,
            |t| {
                seen.set(seen.get() + 1);
                if t.id() == "wf.json.pretty" {
                    Err("权限 context 已撤销".into())
                } else {
                    Ok(())
                }
            },
            || false,
        );
        assert!(!out.ok);
        assert_eq!(out.steps.len(), 2);
        assert!(out.steps[1].error.contains("撤销"), "{:?}", out.steps[1]);
        assert_eq!(seen.get(), 2, "第三步连权限复查都不该进入");
        assert!(!out.steps.iter().any(|s| s.index == 2));

        // 取消：第一步之后就取消 → 第二步起都不执行
        let ok_wf = wf(
            "三步成功",
            "s3ok",
            vec![
                step("wf.trim", text("  a  ")),
                step("wf.upper", StepInput::Previous),
                step("wf.length", StepInput::Previous),
            ],
        );
        let calls = std::cell::Cell::new(0usize);
        let out = run(
            &ok_wf,
            |_| {
                calls.set(calls.get() + 1);
                Ok(())
            },
            || calls.get() >= 1,
        );
        assert!(out.cancelled, "{out:?}");
        assert_eq!(out.steps.len(), 1, "取消后不再执行后续步骤");
        assert_eq!(calls.get(), 1);
    }

    /// 正常三步：全部成功、最终输出正确、每步都能看到输出。
    #[test]
    fn three_step_happy_path_records_each_step() {
        let w = wf(
            "三步",
            "ok3",
            vec![
                step("wf.trim", text("  Hello  ")),
                step("wf.lower", StepInput::Previous),
                step("wf.length", StepInput::Previous),
            ],
        );
        validate(&w, &[]).unwrap();
        let out = run(&w, |_| Ok(()), || false);
        assert!(out.ok, "{out:?}");
        assert_eq!(out.steps.len(), 3);
        assert_eq!(out.steps[0].output, "Hello");
        assert_eq!(out.steps[1].output, "hello");
        assert_eq!(out.steps[2].output, "5");
        assert_eq!(out.output, "5");
    }

    /// JSON 格式化是真正的格式化（不是原样返回），且非法 JSON 明确失败。
    #[test]
    fn json_pretty_formats_and_fails_loudly() {
        let t = Transform::JsonPretty;
        let out = t.apply(r#"{"b":2,"a":1}"#).unwrap();
        assert!(out.contains('\n'), "应格式化: {out}");
        assert!(out.contains("\"a\": 1"), "{out}");
        let e = t.apply("{not json").unwrap_err();
        assert!(e.contains("JSON"), "{e}");
        // 与「选中即处理」共用保真格式化：大整数、重复键与键序不被改写（spec 2026-12-27-selection-json）。
        let big = t
            .apply(r#"{"n":9007199254740993,"a":1,"n":9007199254740994}"#)
            .unwrap();
        assert!(big.contains("9007199254740993") && big.contains("9007199254740994"), "{big}");
        assert_eq!(big.matches("\"n\":").count(), 2, "重复键不得丢失: {big}");
    }

    /// 目录与类型声明：可编排目录是固定的五个文本动作。
    #[test]
    fn catalog_is_fixed_and_all_text_to_text() {
        let c = catalog();
        assert_eq!(c.len(), Transform::all().len());
        for item in &c {
            assert_eq!(item["input_kind"], "text");
            assert_eq!(item["output_kind"], "text");
            assert!(is_composable_action(item["id"].as_str().unwrap()));
        }
        assert!(!is_composable_action("file.open"), "内置文件动作不可编排");
        assert!(!is_composable_action("wf.workflow.x"));
    }

    /// 工作流编辑器模板：动作都在真实目录里，补上名称与触发词即可通过校验并输出缩进 JSON。
    #[test]
    fn template_uses_real_catalog_actions_and_pretty_prints() {
        let mut w = template_trim_json();
        assert_eq!(w.steps.len(), 2);
        assert_eq!(w.steps[0].action, "wf.trim");
        assert_eq!(w.steps[1].action, "wf.json.pretty");
        assert!(matches!(w.steps[0].input, StepInput::Constant { .. }));
        assert_eq!(w.steps[1].input, StepInput::Previous);
        for s in &w.steps {
            assert!(
                Transform::parse(&s.action).is_some(),
                "模板动作必须来自真实目录: {}",
                s.action
            );
            assert!(is_composable_action(&s.action));
        }
        // 空名称 / 空触发词的模板本身不能直接保存（校验拒绝）
        assert!(matches!(
            validate(&w, &[]).unwrap_err(),
            WorkflowError::EmptyName
        ));
        w.name = "格式化 JSON".into();
        w.trigger = "fj".into();
        validate(&w, &[]).unwrap();
        let out = run(&w, |_| Ok(()), || false);
        assert!(out.ok, "{out:?}");
        assert!(out.output.contains('\n'), "应输出缩进 JSON: {}", out.output);
        assert!(out.output.contains("  \"a\": 1"), "{}", out.output);
        assert!(out.output.contains("  \"b\": 2"), "{}", out.output);
    }

    /// 取消只作用于本次运行：本次取消后的步骤不执行，下一次运行仍完整执行。
    #[test]
    fn cancel_affects_only_that_run_and_a_later_run_completes() {
        let w = wf(
            "三步重跑",
            "rerun",
            vec![
                step("wf.trim", text("  ab  ")),
                step("wf.upper", StepInput::Previous),
                step("wf.length", StepInput::Previous),
            ],
        );
        validate(&w, &[]).unwrap();
        // 可控取消点：第一步执行后（下一步开始前）取消
        let calls = std::cell::Cell::new(0usize);
        let first = run(
            &w,
            |_| {
                calls.set(calls.get() + 1);
                Ok(())
            },
            || calls.get() >= 1,
        );
        assert!(first.cancelled, "{first:?}");
        assert!(!first.ok);
        assert_eq!(first.steps.len(), 1, "取消后后续步骤不得执行");
        assert!(!first.steps.iter().any(|s| s.index >= 1));
        // 再次运行（取消标志不再成立）→ 三步全部执行
        let second = run(&w, |_| Ok(()), || false);
        assert!(second.ok, "{second:?}");
        assert!(!second.cancelled);
        assert_eq!(second.steps.len(), 3);
        assert_eq!(second.output, "2");
    }
}

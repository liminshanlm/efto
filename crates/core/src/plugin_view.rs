//! 插件声明式 UI 的规格校验（纯逻辑，无平台 API）。
//!
//! 规则（`docs/specs/2026-12-26-plugin-standard-ui.md`）：
//! - `showList`：`{ title?, items: [{ id, title, subtitle? }] }`。**id 必须唯一且非空**，title 必须是非空字符串。
//! - `showForm`：`{ title?, fields: [{ id, label, type, required?, default?, options? }] }`。
//!   `type` 限 `text` / `boolean` / `radio`；`radio` 必须有非空 `options` 且 `default`（若有）必须在选项内；
//!   `boolean` 的 `default` 必须是布尔；`text` 的 `default` 必须是字符串。
//! - 一切文本都按**纯文本**处理（校验层只检查类型，渲染层必须用 textContent）。
//! - 违规（重复 id、非法默认值、未知类型）一律返回明确错误，不静默纠正。

use serde::{Deserialize, Serialize};

/// 列表项。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListItem {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
}

/// 表单字段类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Boolean,
    Radio,
}

/// 单选选项。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RadioOption {
    pub value: String,
    pub label: String,
}

/// 表单字段。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormField {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: FieldKind,
    #[serde(default)]
    pub required: bool,
    /// 默认值：文本字段是字符串、布尔字段是布尔、单选字段是选项 value。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<RadioOption>,
}

/// 视图规格：列表或表单。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewSpec {
    List {
        #[serde(default)]
        title: String,
        items: Vec<ListItem>,
    },
    Form {
        #[serde(default)]
        title: String,
        fields: Vec<FormField>,
    },
}

/// 表单提交结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewResult {
    /// 列表确认：返回选中的 id
    List { id: String },
    /// 表单确认：字段 id → 值（文本 string / 布尔 bool / 单选 string）
    Form {
        values: serde_json::Map<String, serde_json::Value>,
    },
}

/// 解析列表规格。
pub fn parse_list(value: &serde_json::Value) -> Result<ViewSpec, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "showList 需要对象参数 { items: [...] }".to_string())?;
    let title = obj
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let items_val = obj
        .get("items")
        .ok_or_else(|| "showList 缺少 items 数组".to_string())?;
    let arr = items_val
        .as_array()
        .ok_or_else(|| "showList 的 items 必须是数组".to_string())?;
    if arr.is_empty() {
        return Err("showList 的 items 不能为空".into());
    }
    if arr.len() > 200 {
        return Err("showList 的 items 最多 200 条".into());
    }
    let mut items: Vec<ListItem> = Vec::with_capacity(arr.len());
    let mut seen: Vec<String> = Vec::with_capacity(arr.len());
    for (i, raw) in arr.iter().enumerate() {
        let o = raw
            .as_object()
            .ok_or_else(|| format!("items[{i}] 必须是对象 {{ id, title }}"))?;
        let id = o
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("items[{i}] 缺少非空字符串 id"))?;
        if seen.iter().any(|s| s == &id) {
            return Err(format!("items 里出现重复 id: {id}"));
        }
        let title = o
            .get("title")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("items[{i}] 缺少非空字符串 title"))?;
        let subtitle = o
            .get("subtitle")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        seen.push(id.clone());
        items.push(ListItem {
            id,
            title,
            subtitle,
        });
    }
    Ok(ViewSpec::List { title, items })
}

/// 解析表单规格。
pub fn parse_form(value: &serde_json::Value) -> Result<ViewSpec, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "showForm 需要对象参数 { fields: [...] }".to_string())?;
    let title = obj
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let fields_val = obj
        .get("fields")
        .ok_or_else(|| "showForm 缺少 fields 数组".to_string())?;
    let arr = fields_val
        .as_array()
        .ok_or_else(|| "showForm 的 fields 必须是数组".to_string())?;
    if arr.is_empty() {
        return Err("showForm 的 fields 不能为空".into());
    }
    if arr.len() > 50 {
        return Err("showForm 的 fields 最多 50 个".into());
    }
    let mut fields: Vec<FormField> = Vec::with_capacity(arr.len());
    let mut seen: Vec<String> = Vec::with_capacity(arr.len());
    for (i, raw) in arr.iter().enumerate() {
        let o = raw
            .as_object()
            .ok_or_else(|| format!("fields[{i}] 必须是对象"))?;
        let id = o
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("fields[{i}] 缺少非空字符串 id"))?;
        if seen.iter().any(|s| s == &id) {
            return Err(format!("fields 里出现重复 id: {id}"));
        }
        let label = o
            .get("label")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("fields[{i}] 缺少非空字符串 label"))?;
        let kind_raw = o
            .get("type")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("fields[{i}] 缺少 type（text / boolean / radio）"))?;
        let kind = match kind_raw {
            "text" => FieldKind::Text,
            "boolean" => FieldKind::Boolean,
            "radio" => FieldKind::Radio,
            other => {
                return Err(format!(
                    "fields[{i}] 的 type 不支持: {other}（只支持 text / boolean / radio）"
                ))
            }
        };
        let required = o.get("required").and_then(|v| v.as_bool()).unwrap_or(false);
        let mut options: Vec<RadioOption> = Vec::new();
        if kind == FieldKind::Radio {
            let raw_opts = o
                .get("options")
                .and_then(|v| v.as_array())
                .ok_or_else(|| format!("fields[{i}] 是 radio，缺少 options 数组"))?;
            if raw_opts.is_empty() {
                return Err(format!("fields[{i}] 的 options 不能为空"));
            }
            let mut opt_values: Vec<String> = Vec::new();
            for (j, ov) in raw_opts.iter().enumerate() {
                let value = match ov {
                    serde_json::Value::String(s) => s.trim().to_string(),
                    serde_json::Value::Object(oo) => oo
                        .get("value")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                if value.is_empty() {
                    return Err(format!("fields[{i}].options[{j}] 缺少非空 value"));
                }
                if opt_values.iter().any(|s| s == &value) {
                    return Err(format!("fields[{i}] 的 options 出现重复 value: {value}"));
                }
                let label = match ov {
                    serde_json::Value::String(s) => s.clone(),
                    serde_json::Value::Object(oo) => oo
                        .get("label")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| value.clone()),
                    _ => value.clone(),
                };
                opt_values.push(value.clone());
                options.push(RadioOption { value, label });
            }
        }
        let default = o.get("default").cloned().filter(|v| !v.is_null());
        // 默认值校验：类型不合法或不在选项内都明确拒绝
        if let Some(d) = &default {
            match kind {
                FieldKind::Text => {
                    if !d.is_string() {
                        return Err(format!(
                            "fields[{i}]（text）的 default 必须是字符串"
                        ));
                    }
                }
                FieldKind::Boolean => {
                    if !d.is_boolean() {
                        return Err(format!(
                            "fields[{i}]（boolean）的 default 必须是布尔值"
                        ));
                    }
                }
                FieldKind::Radio => {
                    let s = d.as_str().unwrap_or_default();
                    if !options.iter().any(|o| o.value == s) {
                        return Err(format!(
                            "fields[{i}]（radio）的 default {s:?} 不在 options 里"
                        ));
                    }
                }
            }
        }
        seen.push(id.clone());
        fields.push(FormField {
            id,
            label,
            kind,
            required,
            default,
            options,
        });
    }
    Ok(ViewSpec::Form { title, fields })
}

/// 校验并归一化表单提交值：只收已知字段、类型必须匹配、必填不能缺失或空。
pub fn validate_form_submit(
    spec: &ViewSpec,
    values: &serde_json::Value,
) -> Result<ViewResult, String> {
    let ViewSpec::Form { fields, .. } = spec else {
        return Err("当前不是表单视图".into());
    };
    let obj = values
        .as_object()
        .ok_or_else(|| "表单提交需要对象".to_string())?;
    let mut out = serde_json::Map::new();
    for f in fields {
        let raw = obj.get(&f.id);
        match f.kind {
            FieldKind::Text => {
                let s = match raw {
                    Some(serde_json::Value::String(s)) => s.trim().to_string(),
                    Some(serde_json::Value::Null) | None => String::new(),
                    Some(_) => return Err(format!("字段 {} 需要字符串", f.id)),
                };
                if f.required && s.is_empty() {
                    return Err(format!("「{}」为必填项", f.label));
                }
                out.insert(f.id.clone(), serde_json::Value::String(s));
            }
            FieldKind::Boolean => {
                let b = match raw {
                    Some(serde_json::Value::Bool(b)) => *b,
                    Some(serde_json::Value::Null) | None => false,
                    Some(_) => return Err(format!("字段 {} 需要布尔值", f.id)),
                };
                out.insert(f.id.clone(), serde_json::Value::Bool(b));
            }
            FieldKind::Radio => {
                let s = match raw {
                    Some(serde_json::Value::String(s)) => s.clone(),
                    Some(serde_json::Value::Null) | None => String::new(),
                    Some(_) => return Err(format!("字段 {} 需要字符串选项值", f.id)),
                };
                if s.is_empty() {
                    if f.required {
                        return Err(format!("「{}」为必填项", f.label));
                    }
                    out.insert(f.id.clone(), serde_json::Value::String(s));
                } else {
                    if !f.options.iter().any(|o| o.value == s) {
                        return Err(format!("字段 {} 的值不在选项里: {s}", f.id));
                    }
                    out.insert(f.id.clone(), serde_json::Value::String(s));
                }
            }
        }
    }
    Ok(ViewResult::Form { values: out })
}

/// 校验列表确认的 id 是否属于该列表。
pub fn validate_list_pick(spec: &ViewSpec, id: &str) -> Result<ViewResult, String> {
    let ViewSpec::List { items, .. } = spec else {
        return Err("当前不是列表视图".into());
    };
    if !items.iter().any(|it| it.id == id) {
        return Err(format!("列表里没有 id: {id}"));
    }
    Ok(ViewResult::List { id: id.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn list_requires_unique_ids_and_nonempty_titles() {
        let ok = parse_list(&json!({
            "title": "选择动作",
            "items": [
                { "id": "a", "title": "打开" },
                { "id": "b", "title": "复制", "subtitle": "到剪贴板" }
            ]
        }))
        .unwrap();
        match &ok {
            ViewSpec::List { title, items } => {
                assert_eq!(title, "选择动作");
                assert_eq!(items.len(), 2);
                assert_eq!(items[1].subtitle.as_deref(), Some("到剪贴板"));
            }
            _ => panic!(),
        }
        // 重复 id 明确拒绝
        let dup = parse_list(&json!({
            "items": [{ "id": "a", "title": "x" }, { "id": "a", "title": "y" }]
        }))
        .unwrap_err();
        assert!(dup.contains("重复 id"), "{dup}");
        // 空 id / 空 title 拒绝
        assert!(parse_list(&json!({"items": [{"id": " ", "title": "x"}]})).is_err());
        assert!(parse_list(&json!({"items": [{"id": "a", "title": "  "}]})).is_err());
        // 空列表 / 缺 items / 非数组
        assert!(parse_list(&json!({"items": []})).is_err());
        assert!(parse_list(&json!({})).is_err());
        assert!(parse_list(&json!({"items": "x"})).is_err());
        assert!(parse_list(&json!("nope")).is_err());
    }

    #[test]
    fn form_validates_types_options_and_defaults() {
        let spec = parse_form(&json!({
            "title": "设置",
            "fields": [
                { "id": "name", "label": "名称", "type": "text", "required": true, "default": "x" },
                { "id": "enabled", "label": "启用", "type": "boolean", "default": true },
                { "id": "mode", "label": "模式", "type": "radio",
                  "options": [{ "value": "a", "label": "A" }, { "value": "b", "label": "B" }],
                  "default": "a" }
            ]
        }))
        .unwrap();
        match &spec {
            ViewSpec::Form { fields, .. } => {
                assert_eq!(fields.len(), 3);
                assert_eq!(fields[2].options.len(), 2);
            }
            _ => panic!(),
        }
        // 非法默认值：文本给数字、布尔给字符串、单选给不在选项里的值
        assert!(parse_form(&json!({"fields": [
            { "id": "a", "label": "A", "type": "text", "default": 1 }
        ]}))
        .is_err());
        assert!(parse_form(&json!({"fields": [
            { "id": "a", "label": "A", "type": "boolean", "default": "yes" }
        ]}))
        .is_err());
        assert!(parse_form(&json!({"fields": [
            { "id": "a", "label": "A", "type": "radio", "options": ["x"], "default": "y" }
        ]}))
        .is_err());
        // 未知类型拒绝
        let bad = parse_form(&json!({"fields": [
            { "id": "a", "label": "A", "type": "date" }
        ]}))
        .unwrap_err();
        assert!(bad.contains("type 不支持"), "{bad}");
        // 重复字段 id 拒绝
        assert!(parse_form(&json!({"fields": [
            {"id": "a", "label": "A", "type": "text"},
            {"id": "a", "label": "B", "type": "text"}
        ]}))
        .is_err());
        // radio 缺 options / 重复 option value
        assert!(parse_form(&json!({"fields": [{"id":"a","label":"A","type":"radio"}]})).is_err());
        assert!(parse_form(&json!({"fields": [{"id":"a","label":"A","type":"radio","options":["x","x"]}]})).is_err());
    }

    #[test]
    fn form_submit_enforces_required_and_value_types() {
        let spec = parse_form(&json!({
            "fields": [
                { "id": "name", "label": "名称", "type": "text", "required": true },
                { "id": "ok", "label": "确认", "type": "boolean" }
            ]
        }))
        .unwrap();
        // 必填缺失阻止提交
        let e = validate_form_submit(&spec, &json!({"ok": true})).unwrap_err();
        assert!(e.contains("必填"), "{e}");
        let e = validate_form_submit(&spec, &json!({"name": "  "})).unwrap_err();
        assert!(e.contains("必填"), "{e}");
        // 合法提交返回归一化值
        let r = validate_form_submit(&spec, &json!({"name": "  abc  ", "ok": true})).unwrap();
        match r {
            ViewResult::Form { values } => {
                assert_eq!(values.get("name"), Some(&json!("abc")));
                assert_eq!(values.get("ok"), Some(&json!(true)));
            }
            _ => panic!(),
        }
        // 值类型不对拒绝
        assert!(validate_form_submit(&spec, &json!({"name": 1})).is_err());
        // 未知字段被忽略（不进入结果）
        let r = validate_form_submit(&spec, &json!({"name": "x", "extra": 1})).unwrap();
        match r {
            ViewResult::Form { values } => assert!(values.get("extra").is_none()),
            _ => panic!(),
        }
    }

    #[test]
    fn list_pick_rejects_unknown_id() {
        let spec = parse_list(&json!({"items": [{"id": "a", "title": "A"}]})).unwrap();
        assert_eq!(
            validate_list_pick(&spec, "a").unwrap(),
            ViewResult::List { id: "a".into() }
        );
        assert!(validate_list_pick(&spec, "zzz").is_err());
        // 拿表单规格去 pick 列表也拒绝
        let form = parse_form(&json!({"fields": [{"id": "a", "label": "A", "type": "text"}]})).unwrap();
        assert!(validate_list_pick(&form, "a").is_err());
    }

    #[test]
    fn text_is_plain_string_never_html() {
        // 恶意标签只是普通字符串，校验层不解析、不清洗、原样保留
        let spec = parse_list(&json!({
            "items": [{ "id": "<b>1</b>", "title": "<img src=x onerror=alert(1)>" }]
        }))
        .unwrap();
        match spec {
            ViewSpec::List { items, .. } => {
                assert_eq!(items[0].title, "<img src=x onerror=alert(1)>");
                assert_eq!(items[0].id, "<b>1</b>");
            }
            _ => panic!(),
        }
    }
}

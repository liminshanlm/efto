//! 选中即处理：JSON 的**保真**格式化与压缩（spec 2026-12-27-selection-json）。
//!
//! 为什么不用 `serde_json::Value` 往返：`Value` 用 `Map` 存对象，重复键会被后者覆盖；
//! 数字按 `i64/u64/f64` 解析再序列化，超出精度或带指数的数字会被改写。规范要求
//! 「大整数、重复键、键序、转义字符都不被错误修改，不能无损处理就拒绝并说明」。
//!
//! 因此这里做**词法级重排**：只改动字符串字面量之外的空白，值本身（数字 token、
//! 字符串的原始转义写法、键的顺序与重复）一律原样输出。解析器先严格校验整串是
//! 一个完整的 JSON 对象或数组（语法按 RFC 8259 的严格子集），再按结构重排。
//!
//! 只在字符串外增删空白：
//! - `format_json`：对象/数组成员换行并缩进，`:` 后一个空格，`,` 后换行；两空格缩进；
//! - `compact_json`：去掉所有字符串外的空白。
//!
//! 空对象 `{}` 与空数组 `[]` 保持紧凑（与常见格式化器一致，不展开成多行）。
//! 字符串里的转义序列（含 `\/`、`\uXXXX`、代理对）按原样保留，不重新编码。

use serde::{Deserialize, Serialize};

/// 能无损处理的 JSON 对象/数组根节点。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JsonOp {
    /// 两空格缩进格式化
    Format,
    /// 只去除字符串外的非必要空白
    Compact,
}

impl JsonOp {
    /// 动作 ID 里的名字（与 `actions.rs` 的内置动作 `json.pretty` / `json.compact` 一致）。
    pub fn id(self) -> &'static str {
        match self {
            JsonOp::Format => "json.pretty",
            JsonOp::Compact => "json.compact",
        }
    }

    /// 从动作 ID 解析。
    pub fn parse_id(id: &str) -> Option<Self> {
        match id.trim() {
            "json.pretty" => Some(JsonOp::Format),
            "json.compact" => Some(JsonOp::Compact),
            _ => None,
        }
    }
}

/// 变换失败的原因（不静默改写，调用方必须展示给用户）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonError {
    /// 空串 / 纯空白
    Empty,
    /// 根值不是对象或数组（标量、裸字符串/数字）
    NotContainer,
    /// 不是合法完整 JSON
    Invalid(String),
    /// 规范上无法无损处理（例如字符串里出现非法转义）
    Unsupported(String),
}

impl JsonError {
    /// 用户可读的原因。
    pub fn message(&self) -> String {
        match self {
            JsonError::Empty => "没有可处理的 JSON 内容".to_string(),
            JsonError::NotContainer => "只有完整的 JSON 对象或数组才能格式化 / 压缩".to_string(),
            JsonError::Invalid(d) => format!("不是合法的完整 JSON：{d}"),
            JsonError::Unsupported(d) => format!("无法无损处理：{d}"),
        }
    }
}

/// 词法单元：字符串（带原始引号与转义）、其它标量（数字 / true / false / null）、标点。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    /// 字符串字面量的**原始**文本（含引号）
    Str(String),
    /// 数字或字面量（原始文本）
    Atom(String),
    /// `{` `}` `[` `]` `:` `,`
    Punct(char),
}

/// 严格 JSON 分词。空白只用于分隔，不进入 token 内容。
fn tokenize(input: &str) -> Result<Vec<Tok>, JsonError> {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut out: Vec<Tok> = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b' ' | b'\t' | b'\r' | b'\n' => {
                i += 1;
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                out.push(Tok::Punct(b as char));
                i += 1;
            }
            b'"' => {
                let start = i;
                i += 1;
                let mut closed = false;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c == b'\\' {
                        // 转义：保留原始写法，但必须完整且合法
                        i += 1;
                        if i >= bytes.len() {
                            return Err(JsonError::Invalid("字符串以未完成的转义结尾".into()));
                        }
                        let e = bytes[i];
                        match e {
                            b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => i += 1,
                            b'u' => {
                                if i + 4 >= bytes.len()
                                    || !bytes[i + 1..i + 5].iter().all(|h| h.is_ascii_hexdigit())
                                {
                                    return Err(JsonError::Invalid(
                                        "\\u 转义必须是 4 位十六进制".into(),
                                    ));
                                }
                                i += 5;
                            }
                            _ => {
                                return Err(JsonError::Unsupported(format!(
                                    "字符串里有非法的转义序列 \\{}",
                                    e as char
                                )));
                            }
                        }
                    } else if c == b'"' {
                        i += 1;
                        closed = true;
                        break;
                    } else if c < 0x20 {
                        return Err(JsonError::Invalid("字符串里出现了未转义的控制字符".into()));
                    } else {
                        i += 1;
                    }
                }
                if !closed {
                    return Err(JsonError::Invalid("字符串没有闭合".into()));
                }
                // 原始切片必须是合法 UTF-8（入参是 &str，边界落在转义序列中间也不会拆开引号）
                let raw = std::str::from_utf8(&bytes[start..i])
                    .map_err(|_| JsonError::Unsupported("字符串不是合法 UTF-8".into()))?;
                out.push(Tok::Str(raw.to_string()));
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                // 数字语法（RFC 8259）：-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?
                if bytes[i] == b'-' {
                    i += 1;
                }
                let int_start = i;
                if i >= bytes.len() {
                    return Err(JsonError::Invalid("数字不完整".into()));
                }
                if bytes[i] == b'0' {
                    i += 1;
                } else if bytes[i].is_ascii_digit() {
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                } else {
                    return Err(JsonError::Invalid("数字格式不对".into()));
                }
                if i == int_start {
                    return Err(JsonError::Invalid("数字缺少整数部分".into()));
                }
                if i < bytes.len() && bytes[i] == b'.' {
                    i += 1;
                    let frac_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == frac_start {
                        return Err(JsonError::Invalid("小数点后缺少数字".into()));
                    }
                }
                if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                    i += 1;
                    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                        i += 1;
                    }
                    let exp_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == exp_start {
                        return Err(JsonError::Invalid("指数缺少数字".into()));
                    }
                }
                let raw = std::str::from_utf8(&bytes[start..i])
                    .map_err(|_| JsonError::Invalid("数字不是合法 UTF-8".into()))?;
                out.push(Tok::Atom(raw.to_string()));
            }
            b't' | b'f' | b'n' => {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let raw = std::str::from_utf8(&bytes[start..i])
                    .map_err(|_| JsonError::Invalid("字面量不是合法 UTF-8".into()))?;
                if raw != "true" && raw != "false" && raw != "null" {
                    return Err(JsonError::Invalid(format!("未知字面量 {raw}")));
                }
                out.push(Tok::Atom(raw.to_string()));
            }
            _ => {
                return Err(JsonError::Invalid(format!(
                    "第 {} 个字节处出现意外字符",
                    i
                )));
            }
        }
    }
    Ok(out)
}

/// 严格校验 token 序列是「一个完整的 JSON 对象或数组」，并检查嵌套深度。
///
/// 不做安全相关的深度上限：选中片段通常是几百字节到几兆，递归深度与嵌套一致；
/// 为防止恶意深嵌套撑爆栈，设一个宽松上限（256 层）并明确拒绝。
const MAX_DEPTH: usize = 256;

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn bump(&mut self) -> Option<&Tok> {
        let t = self.toks.get(self.pos);
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, c: char) -> Result<(), JsonError> {
        match self.bump() {
            Some(Tok::Punct(p)) if *p == c => Ok(()),
            _ => Err(JsonError::Invalid(format!("缺少 '{c}'"))),
        }
    }

    fn value(&mut self) -> Result<(), JsonError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(JsonError::Unsupported(format!("嵌套超过 {MAX_DEPTH} 层")));
        }
        let res = match self.bump() {
            Some(Tok::Str(_)) | Some(Tok::Atom(_)) => Ok(()),
            Some(Tok::Punct('{')) => self.object(),
            Some(Tok::Punct('[')) => self.array(),
            Some(other) => Err(JsonError::Invalid(format!("意外的 token {other:?}"))),
            None => Err(JsonError::Invalid("内容意外结束".into())),
        };
        self.depth -= 1;
        res
    }

    fn object(&mut self) -> Result<(), JsonError> {
        if matches!(self.peek(), Some(Tok::Punct('}'))) {
            self.pos += 1;
            return Ok(());
        }
        loop {
            match self.bump() {
                Some(Tok::Str(_)) => {}
                _ => return Err(JsonError::Invalid("对象的键必须是字符串".into())),
            }
            self.expect(':')?;
            self.value()?;
            match self.peek() {
                Some(Tok::Punct(',')) => {
                    self.pos += 1;
                }
                Some(Tok::Punct('}')) => {
                    self.pos += 1;
                    return Ok(());
                }
                _ => return Err(JsonError::Invalid("对象成员之间缺少 ',' 或 '}'".into())),
            }
        }
    }

    fn array(&mut self) -> Result<(), JsonError> {
        if matches!(self.peek(), Some(Tok::Punct(']'))) {
            self.pos += 1;
            return Ok(());
        }
        loop {
            self.value()?;
            match self.peek() {
                Some(Tok::Punct(',')) => {
                    self.pos += 1;
                }
                Some(Tok::Punct(']')) => {
                    self.pos += 1;
                    return Ok(());
                }
                _ => return Err(JsonError::Invalid("数组元素之间缺少 ',' 或 ']'".into())),
            }
        }
    }
}

/// 校验并分词：整串必须恰好是一个对象或数组（前后只允许空白）。
fn parse(input: &str) -> Result<Vec<Tok>, JsonError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(JsonError::Empty);
    }
    let first = trimmed.as_bytes()[0];
    if first != b'{' && first != b'[' {
        // 标量 / 残缺内容 / 普通文本：不误报为 JSON
        // 先做语法判断：如果是能解析的标量则明确是 NotContainer，否则 Invalid
        return Err(JsonError::NotContainer);
    }
    let toks = tokenize(trimmed)?;
    let mut p = Parser { toks: &toks, pos: 0, depth: 0 };
    // 根节点必须是对象或数组
    match toks.first() {
        Some(Tok::Punct('{')) => {
            p.pos = 1;
            p.object()?;
        }
        Some(Tok::Punct('[')) => {
            p.pos = 1;
            p.array()?;
        }
        _ => return Err(JsonError::NotContainer),
    }
    if p.pos != toks.len() {
        return Err(JsonError::Invalid("JSON 结束后还有多余内容".into()));
    }
    Ok(toks)
}

/// 两空格缩进地格式化一个 JSON 对象/数组；字符串字面量原样保留。
pub fn format_json(input: &str) -> Result<String, JsonError> {
    rewrite(input, JsonOp::Format)
}

/// 只删除字符串字面量之外的空白；字符串内部原样保留。
pub fn compact_json(input: &str) -> Result<String, JsonError> {
    rewrite(input, JsonOp::Compact)
}

fn rewrite(input: &str, op: JsonOp) -> Result<String, JsonError> {
    let toks = parse(input)?;
    let compact = op == JsonOp::Compact;
    let mut out = String::with_capacity(input.len() + 16);
    // 容器栈：true = 对象，false = 数组
    let mut stack: Vec<bool> = Vec::new();
    let mut i = 0usize;
    while i < toks.len() {
        let mut advance = true;
        match &toks[i] {
            Tok::Str(s) => out.push_str(s),
            Tok::Atom(a) => out.push_str(a),
            Tok::Punct('{') | Tok::Punct('[') => {
                let is_obj = matches!(toks[i], Tok::Punct('{'));
                out.push(if is_obj { '{' } else { '[' });
                stack.push(is_obj);
                i += 1;
                advance = false;
                if compact {
                    continue;
                }
                // 空容器保持紧凑：开括号后紧跟对应的闭括号时，直接原样输出两者。
                let closes_empty = match toks.get(i) {
                    Some(Tok::Punct('}')) => is_obj,
                    Some(Tok::Punct(']')) => !is_obj,
                    _ => false,
                };
                if closes_empty {
                    out.push(if is_obj { '}' } else { ']' });
                    stack.pop();
                    i += 1;
                } else {
                    newline_indent(&mut out, stack.len());
                }
            }
            Tok::Punct('}') => {
                out.push('}');
                stack.pop();
            }
            Tok::Punct(']') => {
                out.push(']');
                stack.pop();
            }
            Tok::Punct(':') => {
                out.push(':');
                if !compact {
                    out.push(' ');
                }
            }
            Tok::Punct(',') => {
                out.push(',');
                if !compact {
                    // 逗号后：仍在本容器内，层深 = stack.len()
                    newline_indent(&mut out, stack.len());
                }
            }
            Tok::Punct(other) => out.push(*other),
        }
        if advance {
            i += 1;
        }
        // 关闭括号前换行并退回本层缩进（下一 token 是 '}' 或 ']'）。
        // 不依赖 advance：刚写完一个空容器（`{}` / `[]`）时 advance=false，但它
        // 也可能紧挨着父容器的闭括号，同样需要换行。
        if !compact
            && !stack.is_empty()
            && matches!(toks.get(i), Some(Tok::Punct('}')) | Some(Tok::Punct(']')))
            && !out.ends_with(|c: char| c == '{' || c == '[')
        {
            newline_indent(&mut out, stack.len() - 1);
        }
    }
    Ok(out)
}

fn newline_indent(out: &mut String, depth: usize) {
    out.push('\n');
    for _ in 0..depth {
        out.push_str("  ");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_objects_and_arrays_with_two_space_indent() {
        assert_eq!(format_json("{\"a\":1,\"b\":[1,2]}").unwrap(), "{\n  \"a\": 1,\n  \"b\": [\n    1,\n    2\n  ]\n}");
        assert_eq!(format_json("[1,2,3]").unwrap(), "[\n  1,\n  2,\n  3\n]");
        // 空容器保持紧凑
        assert_eq!(format_json("{}").unwrap(), "{}");
        assert_eq!(format_json("[]").unwrap(), "[]");
        assert_eq!(format_json("{ }").unwrap(), "{}");
        assert_eq!(format_json("{\"a\":{},\"b\":[]}").unwrap(), "{\n  \"a\": {},\n  \"b\": []\n}");
    }

    #[test]
    fn compacts_without_touching_string_contents() {
        assert_eq!(compact_json("{ \"a\" : 1 , \"b\" : [ 1 , 2 ] }").unwrap(), "{\"a\":1,\"b\":[1,2]}");
        // 字符串里的空白与逗号、冒号不动
        assert_eq!(
            compact_json("{ \"a b\" : \" x , y : z \" }").unwrap(),
            "{\"a b\":\" x , y : z \"}"
        );
    }

    /// 验收 1：大整数、重复键、键序、引号转义往返不丢值。
    #[test]
    fn preserves_big_integers_duplicate_keys_key_order_and_escapes() {
        let src = r#"{"n":9007199254740993,"n":9007199254740994,"b":1,"a":"he said \"hi\", slash \\, tab \t, unicode \u4e2d","exp":1e400,"neg":-0.0}"#;
        let pretty = format_json(src).unwrap();
        let compact = compact_json(&pretty).unwrap();
        // 大整数与重复键都原样保留（serde_json::Value 会丢其中一个并改写精度）
        assert!(pretty.contains("9007199254740993"));
        assert!(pretty.contains("9007199254740994"));
        assert_eq!(pretty.matches("\"n\"").count(), 2, "重复键不得丢失: {pretty}");
        // 键序保持（n, n, b, a, exp, neg）
        let order: Vec<usize> = ["\"n\"", "\"b\"", "\"a\"", "\"exp\"", "\"neg\""]
            .iter()
            .map(|k| pretty.find(k).unwrap())
            .collect();
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(order, sorted, "键序必须保持: {pretty}");
        // 转义序列逐字保留（包括 \/ 与 \uXXXX 的原始大小写）
        assert!(pretty.contains(r#"he said \"hi\", slash \\, tab \t, unicode \u4e2d"#), "{pretty}");
        assert_eq!(compact, src);
        // 指数与负零不改写
        assert!(compact.contains("1e400"));
        assert!(compact.contains("-0.0"));
    }

    #[test]
    fn preserves_escaped_solidus_and_surrogate_pairs() {
        let src = r#"["a\/b","\uD83D\uDE00"]"#;
        assert!(format_json(src).unwrap().contains(r#""a\/b""#));
        assert!(compact_json(src).unwrap().contains(r#""\uD83D\uDE00""#));
    }

    /// 验收 2（反例）：残缺 JSON、网址、标量、空串都不被当作可处理 JSON。
    #[test]
    fn rejects_incomplete_scalars_urls_and_blanks() {
        for bad in ["{\"a\":1", "[1,2,", "{\"a\":,}", "{\"a\" 1}", "{}{\"a\":1}", "{\"a\":1} trailing"] {
            let e = format_json(bad).unwrap_err();
            assert!(matches!(e, JsonError::Invalid(_) | JsonError::NotContainer), "{bad}: {e:?}");
        }
        for scalar in ["123", "\"hi\"", "true", "null"] {
            assert_eq!(format_json(scalar).unwrap_err(), JsonError::NotContainer, "{scalar}");
            assert_eq!(compact_json(scalar).unwrap_err(), JsonError::NotContainer, "{scalar}");
        }
        assert_eq!(format_json("https://example.com/{\"a\":1}").unwrap_err(), JsonError::NotContainer);
        assert_eq!(format_json("   ").unwrap_err(), JsonError::Empty);
        assert_eq!(compact_json("").unwrap_err(), JsonError::Empty);
    }

    #[test]
    fn rejects_invalid_string_escapes_and_unclosed_strings() {
        let e = format_json(r#"{"a":"\x41"}"#).unwrap_err();
        assert!(matches!(e, JsonError::Unsupported(_)), "{e:?}");
        assert!(e.message().contains("无法无损处理"));
        assert!(matches!(format_json(r#"{"a":"oops}"#).unwrap_err(), JsonError::Invalid(_)));
        // 未转义控制字符
        assert!(matches!(format_json("{\"a\":\"x\ny\"}").unwrap_err(), JsonError::Invalid(_)));
    }

    #[test]
    fn op_ids_round_trip() {
        assert_eq!(JsonOp::parse_id("json.pretty"), Some(JsonOp::Format));
        assert_eq!(JsonOp::parse_id("json.compact"), Some(JsonOp::Compact));
        assert_eq!(JsonOp::parse_id("json.nope"), None);
        assert_eq!(JsonOp::Format.id(), "json.pretty");
        assert_eq!(JsonOp::Compact.id(), "json.compact");
    }

    #[test]
    fn deep_nesting_is_refused_not_crashing() {
        let deep = "[".repeat(300) + &"]".repeat(300);
        let e = format_json(&deep).unwrap_err();
        assert!(matches!(e, JsonError::Unsupported(_)), "{e:?}");
    }
}

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::fsutil;
use crate::placement::MonitorPlacement;

/// 一个 OpenAI 兼容的模型配置（`POST {base_url}/chat/completions`）。
///
/// 只支持这一种协议：OpenAI、DeepSeek、Kimi、通义、Ollama / LM Studio
/// 都兼容它，各家差异只在 `base_url` 与 `model` 上。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelConfig {
    /// 稳定标识，插件用 `efto.ai.chat({ model: id })` 指定；为空时加载阶段自动补 `model-<n>`。
    pub id: String,
    /// 设置页显示名。
    pub name: String,
    /// 接口根地址，例如 `https://api.openai.com/v1`；也接受已带 `/chat/completions` 的完整地址。
    pub base_url: String,
    /// 密钥。本地 Ollama 这类不需要鉴权的服务可以留空。
    pub api_key: String,
    /// 请求体里的 `model`，例如 `gpt-4o-mini`、`deepseek-chat`。
    pub model: String,
}

impl ModelConfig {
    fn trimmed(self) -> Self {
        Self {
            id: self.id.trim().to_string(),
            name: self.name.trim().to_string(),
            base_url: self.base_url.trim().to_string(),
            api_key: self.api_key.trim().to_string(),
            model: self.model.trim().to_string(),
        }
    }

    fn is_blank(&self) -> bool {
        self.id.is_empty()
            && self.name.is_empty()
            && self.base_url.is_empty()
            && self.api_key.is_empty()
            && self.model.is_empty()
    }
}

/// 界面主题：跟随系统 / 固定深色 / 固定浅色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::System
    }
}

/// 外观自定义：强调色、搜索框面板不透明度、界面缩放。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Appearance {
    /// 强调色 `#rrggbb`；空字符串表示使用内置强调色。
    pub accent_color: String,
    /// 搜索框主面板不透明度（百分比，60–100）。
    pub panel_opacity: u8,
    /// 界面缩放百分比，只接受 100 / 110 / 120。
    pub ui_scale: u16,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            accent_color: String::new(),
            panel_opacity: DEFAULT_PANEL_OPACITY,
            ui_scale: DEFAULT_UI_SCALE,
        }
    }
}

/// 搜索框主面板不透明度范围。
pub const MIN_PANEL_OPACITY: u8 = 60;
pub const MAX_PANEL_OPACITY: u8 = 100;
pub const DEFAULT_PANEL_OPACITY: u8 = 90;
/// 界面缩放默认值与可选档位。
pub const DEFAULT_UI_SCALE: u16 = 100;
pub const UI_SCALE_STEPS: [u16; 3] = [100, 110, 120];

/// 判断 `#rrggbb`（大小写均可）。
fn is_hex_color(s: &str) -> bool {
    s.len() == 7
        && s.as_bytes()[0] == b'#'
        && s.as_bytes()[1..].iter().all(|b| b.is_ascii_hexdigit())
}

impl Appearance {
    /// 收敛外观参数：非法强调色清空（回落内置色），不透明度夹到 60–100，
    /// 缩放只接受 100/110/120，其余回落默认档。
    pub fn normalize(&mut self) {
        let raw = self.accent_color.trim().to_ascii_lowercase();
        self.accent_color = if is_hex_color(&raw) { raw } else { String::new() };
        self.panel_opacity = self
            .panel_opacity
            .clamp(MIN_PANEL_OPACITY, MAX_PANEL_OPACITY);
        if !UI_SCALE_STEPS.contains(&self.ui_scale) {
            self.ui_scale = DEFAULT_UI_SCALE;
        }
    }
}

/// 外观字段宽松反序列化：单字段类型不对只回退该字段默认值，不拖垮整份设置
/// （serde 派生遇到 `"panel_opacity": "abc"` 会让整个 `Settings` 解析失败，
/// `Settings::load` 随即把全部设置重置成默认值）。越界数值由 `normalize` 夹取。
impl<'de> Deserialize<'de> for Appearance {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        let obj = match value.as_object() {
            Some(obj) => obj,
            None => return Ok(Self::default()),
        };
        let mut a = Self {
            accent_color: obj
                .get("accent_color")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            panel_opacity: obj
                .get("panel_opacity")
                .and_then(|v| v.as_f64())
                .map(|n| n.round().clamp(0.0, u8::MAX as f64) as u8)
                .unwrap_or(DEFAULT_PANEL_OPACITY),
            ui_scale: obj
                .get("ui_scale")
                .and_then(|v| v.as_f64())
                .map(|n| n.round().clamp(0.0, u16::MAX as f64) as u16)
                .unwrap_or(DEFAULT_UI_SCALE),
        };
        a.normalize();
        Ok(a)
    }
}

/// 截图输出格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShotFormat {
    Png,
    Jpeg,
}

impl Default for ShotFormat {
    fn default() -> Self {
        Self::Png
    }
}

impl ShotFormat {
    /// 文件扩展名（不含点）。
    pub fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }
}

/// 截图选区：鼠标下窗口/控件自动识别模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ShotDetectMode {
    /// 关闭识别，行为与传统截图一致。
    Off,
    /// 只识别顶层窗口。
    Window,
    /// 先识别界面元素，失败/超时退回窗口。
    Smart,
}

impl Default for ShotDetectMode {
    fn default() -> Self {
        Self::Window
    }
}

impl ShotDetectMode {
    /// 配置或前端传入的原始字符串 → 枚举；非法值回落到默认值（`window`）。
    pub fn from_raw(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" => Self::Off,
            "window" => Self::Window,
            "smart" => Self::Smart,
            _ => Self::default(),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Window => "window",
            Self::Smart => "smart",
        }
    }
}

impl<'de> Deserialize<'de> for ShotDetectMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(Self::from_raw(value.as_str().unwrap_or("")))
    }
}

/// 普通截图默认文件名模板。
pub const DEFAULT_SHOT_NAME_TEMPLATE: &str = "Screenshot_{datetime}";
/// 长截图默认文件名模板。
pub const DEFAULT_SHOT_LONG_NAME_TEMPLATE: &str = "LongShot_{datetime}";
/// JPEG 质量下限 / 上限。
pub const MIN_SHOT_JPEG_QUALITY: u8 = 60;
pub const MAX_SHOT_JPEG_QUALITY: u8 = 100;

/// 搜索框命令执行使用的 Shell。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CommandShell {
    /// Windows PowerShell 5.1（`powershell.exe`）。
    Powershell,
    /// PowerShell 7+（`pwsh.exe`）。
    Pwsh,
    /// 经典命令提示符（`cmd.exe`）。
    Cmd,
    /// Git Bash（`bash.exe`）。
    GitBash,
    /// WSL 默认发行版的 bash。
    Wsl,
    /// zsh（macOS 默认 Shell）。
    Zsh,
    /// bash。
    Bash,
    /// fish。
    Fish,
    /// 用户自填的可执行文件 + 参数模板。
    Custom,
}

impl Default for CommandShell {
    fn default() -> Self {
        // 平台默认：Windows 用 PowerShell，macOS/Linux 用 zsh。
        // 加载旧配置时的跨平台回落见 Settings::normalize_for_platform。
        #[cfg(windows)]
        {
            Self::Powershell
        }
        #[cfg(not(windows))]
        {
            Self::Zsh
        }
    }
}

impl CommandShell {
    /// 设置页显示名。
    pub fn display(self) -> &'static str {
        match self {
            Self::Powershell => "PowerShell",
            Self::Pwsh => "PowerShell 7+",
            Self::Cmd => "cmd",
            Self::GitBash => "Git Bash",
            Self::Wsl => "WSL",
            Self::Zsh => "zsh",
            Self::Bash => "bash",
            Self::Fish => "fish",
            Self::Custom => "自定义",
        }
    }

    /// 该 shell 是否是本平台可执行的选择（设置页下拉与配置归一都用它）。
    pub fn available_on_platform(self) -> bool {
        match self {
            // Windows 系：macOS/Linux 上即使装了 pwsh 也走「自定义」显式配置
            Self::Powershell | Self::Pwsh | Self::Cmd | Self::GitBash | Self::Wsl => cfg!(windows),
            Self::Zsh | Self::Bash | Self::Fish => !cfg!(windows),
            Self::Custom => true,
        }
    }
}

/// 界面语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    /// 跟随系统区域；无法识别时回落中文。
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "zh-CN", alias = "zhcn")]
    ZhCn,
    #[serde(rename = "en-US", alias = "enus")]
    EnUs,
}

impl Language {
    /// 解析成实际使用的语言代码。
    pub fn code(self) -> &'static str {
        match self {
            Self::EnUs => "en-US",
            _ => "zh-CN",
        }
    }
}

/// 命令执行后结果的呈现方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CommandRunMode {
    /// 结果回填到搜索框下拉列表，可复制。
    #[default]
    Inline,
    /// 打开一个终端窗口执行（交互式程序用）。
    Terminal,
}

/// 默认命令前缀。
pub const DEFAULT_COMMAND_PREFIX: &str = ">";
/// 通用动作的默认热键。
pub const DEFAULT_UNIVERSAL_ACTIONS_HOTKEY: &str = "Ctrl+Alt+Space";
/// 划词翻译的默认热键；与上面两个冲突时依次退到 [`SELECTION_TRANSLATE_FALLBACK_HOTKEY`]。
///
/// 按平台给出**用户看得懂**的写法而不是统一用 `CmdOrCtrl`：Windows 上就是 `Ctrl`，
/// 设置页输入框直接显示原值，不该让用户看到 `CmdOrCtrl` 这种适配层语法。
/// macOS 用 `CmdOrCtrl`（`global-hotkey` 在 mac 上把它解析成 SUPER/Command）——
/// mac 用户对"启动器组合键"的预期是 Command，且 `Ctrl+Alt+T` 里的 Option 在文本
/// 输入中会产出组合字符（Option+T 是 `†`）。
#[cfg(windows)]
pub const DEFAULT_SELECTION_TRANSLATE_HOTKEY: &str = "Ctrl+Alt+T";
/// 见上；macOS 与其它平台用适配写法。
#[cfg(not(windows))]
pub const DEFAULT_SELECTION_TRANSLATE_HOTKEY: &str = "CmdOrCtrl+Alt+T";

/// 划词翻译热键首选值被占用时的备用键位。
#[cfg(windows)]
pub const SELECTION_TRANSLATE_FALLBACK_HOTKEY: &str = "Ctrl+Alt+Shift+T";
/// 见上。
#[cfg(not(windows))]
pub const SELECTION_TRANSLATE_FALLBACK_HOTKEY: &str = "CmdOrCtrl+Alt+Shift+T";

/// 单项热键默认值：`Ctrl+Alt+1..7` 依次对应 [`DEFAULT_TOOLS`]。
///
/// 只作为**字段缺失时**的默认值（`#[serde(default)]`）；用户在设置页清空后
/// 保存的是显式空表，不会再被补回来，否则"解绑"就永远无效。
pub fn default_tool_hotkeys() -> std::collections::BTreeMap<String, String> {
    DEFAULT_TOOLS
        .iter()
        .enumerate()
        .map(|(i, tool)| ((*tool).to_string(), format!("Ctrl+Alt+{}", i + 1)))
        .collect()
}

/// 命令超时上限（秒）。
pub const MAX_COMMAND_TIMEOUT_SECS: u64 = 60;

/// 用户设置，落在 `~/.efto/settings.json`。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// 全局唤起热键，Tauri global-shortcut 语法，例如 `Alt+Space`、`CmdOrCtrl+Space`。
    pub hotkey: String,
    /// 扫描根目录覆盖；为空时使用平台默认（Program Files 等）。
    pub scan_roots: Vec<PathBuf>,
    /// 额外索引目录（自定义文件夹里的绿色软件）。
    pub extra_dirs: Vec<PathBuf>,
    /// 忽略规则，glob 语法，匹配完整路径。
    pub ignore_globs: Vec<String>,
    /// 插件搜索目录。
    pub plugin_dirs: Vec<PathBuf>,
    /// 插件命令的自定义触发词：`plugin_id` → 原始 `cmd` → 用户自定义词。
    /// 自定义词与清单里的原词**同时**生效（两个词都能搜到）；删掉条目即恢复原词。
    pub cmd_aliases: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    /// 被用户停用的插件 id。停用后不进搜索、不能被唤起，运行时也会被释放；
    /// 目录与清单保留，设置页据此显示"已停用"并可重新启用。
    pub disabled_plugins: Vec<String>,
    /// 搜索结果条数上限。
    pub max_results: usize,
    /// 索引自动刷新间隔（秒），0 = 仅手动。
    pub refresh_interval_secs: u64,
    /// 是否索引注册表卸载项（拿到正规产品名与安装位置）。
    pub enable_registry: bool,
    /// 是否扫描安装目录里的裸 exe。
    pub enable_dir_scan: bool,
    /// 是否把 Chrome / Edge 收藏夹纳入搜索。
    pub enable_bookmarks: bool,
    /// macOS Spotlight 文件检索的**额外**目录（默认已含桌面/文档/下载）。
    ///
    /// 只在 macOS 生效：`mdfind` 用它拼 `-onlyin`。路径必须是绝对路径，
    /// 相对路径与不存在的目录在 `effective_file_search_dirs` 里被丢弃。
    pub file_search_dirs: Vec<PathBuf>,
    /// Everything 命令行工具 `es.exe` 的位置（文件或所在目录）。
    /// 留空时按"数据目录 → PATH → Everything 安装目录"顺序自动发现。
    /// 无论来自哪里，**都必须通过内置 sha256 校验才会被执行**。
    pub everything_es_path: Option<String>,
    /// 界面主题，默认跟随系统明暗。
    pub theme: ThemeMode,
    /// 外观自定义（强调色 / 搜索框面板不透明度 / 界面缩放）。
    pub appearance: Appearance,
    /// 窗口失焦自动隐藏。
    pub hide_on_blur: bool,
    /// 置顶显示。
    pub always_on_top: bool,
    /// 默认面板第二行展示的常用工具，顺序即展示顺序（也是 Alt+1..9 的编号）。
    ///
    /// 条目有三种形态：内置工具 id（`screenshot` 等）、`app:<应用 id>`、
    /// `plugin:<插件 id>`。后两种在面板构建时按当前索引/插件表解析，失效项直接跳过。
    pub tools: Vec<String>,
    /// 插件可用的 Node.js 解释器（node.exe 完整路径，或 PATH 上的名字）。
    /// 为空 = 未配置，插件调用 `efto.node.run` 会被明确拒绝。
    pub node_path: Option<String>,
    /// 插件可用的 Python 解释器（python.exe 完整路径，或 PATH 上的名字）。
    /// 为空 = 未配置，插件调用 `efto.python.run` 会被明确拒绝。
    pub python_path: Option<String>,
    /// 已配置的大模型（OpenAI 兼容 chat/completions），插件通过 `efto.ai.chat` 调用。
    pub models: Vec<ModelConfig>,
    /// 默认模型 id。只要 [`Settings::models`] 非空，它就必定指向其中一个。
    pub default_model: Option<String>,
    /// 是否允许在搜索框里用前缀直接执行命令。
    pub command_enabled: bool,
    /// 命令前缀，必须以它开头才会进入命令源（默认 `>`）。
    pub command_prefix: String,
    /// 命令执行使用的 Shell。
    pub command_shell: CommandShell,
    /// 自定义可执行文件路径；为空时按 [`Settings::command_shell`] 自动发现。
    pub command_shell_path: Option<String>,
    /// WSL 发行版名；为空使用默认发行版。
    pub command_wsl_distro: Option<String>,
    /// 自定义 Shell 的参数模板，`{cmd}` 会被替换成实际命令；不含占位符时命令追加在末尾。
    pub command_custom_args: String,
    /// 命令超时（秒），1..=[`MAX_COMMAND_TIMEOUT_SECS`]。
    pub command_timeout_secs: u64,
    /// 命令结果的呈现方式。
    pub command_run_mode: CommandRunMode,
    /// 界面语言（托盘、设置页、帮助文档）。
    pub language: Language,
    /// 通用动作：按全局热键抓取前台选中文本并弹出动作菜单。
    pub universal_actions_enabled: bool,
    /// 通用动作的全局热键，不能与 [`Settings::hotkey`] 相同。
    pub universal_actions_hotkey: String,
    /// 划词翻译热键：选中任意窗口的文字后按下，抓取选中文本、打开搜索框并直接翻译。
    /// 空字符串表示不绑定；与另外两个热键冲突时由 `normalize_selection_translate` 收敛。
    pub selection_translate_hotkey: String,
    /// 自定义网页搜索：关键词 + 空格 + 正文时直接打开对应搜索引擎。
    pub web_searches: Vec<crate::websearch::WebSearch>,
    /// 本地没有结果时，追加一条“用默认引擎搜索”的兜底项。
    pub web_search_fallback: bool,
    /// 兜底使用的引擎关键词；失效时回落到列表第一项。
    pub web_search_engine: String,
    /// 给内置工具绑定的独立全局热键：工具 id → 热键。空字符串表示不绑定。
    pub tool_hotkeys: std::collections::BTreeMap<String, String>,
    /// 单项热键是否已经落过默认值。用于区分"老配置文件从未配置过"与
    /// "用户主动全部解绑"，避免解绑后下次启动又被补回来。
    pub tool_hotkeys_seeded: bool,
    /// 截图保存目录；为空时使用系统 Pictures 下的 `efto/Screenshots`。
    pub shot_dir: Option<PathBuf>,
    /// 截图输出格式（PNG / JPEG）。
    pub shot_format: ShotFormat,
    /// JPEG 质量（60–100），仅 JPEG 生效。
    pub shot_jpeg_quality: u8,
    /// 普通截图文件名模板，支持 `{date}`、`{time}`、`{datetime}`、`{seq}`。
    pub shot_name_template: String,
    /// 长截图文件名模板，占位符同上。
    pub shot_long_name_template: String,
    /// 复制或钉图时是否同时往保存目录落一份盘。
    pub shot_also_save_on_copy: bool,
    /// 截图时鼠标下窗口/控件自动识别模式：`off` / `window` / `smart`。
    pub shot_detect_mode: ShotDetectMode,
    /// 性能探针（启动器性能基线与回归）：开启后只记录匿名会话编号、分段名与毫秒数，
    /// 不采集查询词、不上传。默认关闭；基准脚本用环境变量 `EFTO_PERF_PROBE=1` 亦可开启。
    pub perf_probe_enabled: bool,
    /// 本地查询习惯学习：同一缩写词下记住"哪个应用被选过几次"，只用于同匹配等级内重排。
    /// 默认关闭（避免本地留存输入）；只记 1–16 位字母数字词与目标 id，不记命令/路径/失败。
    pub query_learning_enabled: bool,
    /// 主窗口定位模式：`current`（沿用现状，默认）/ `pointer`（跟随指针）/
    /// `foreground`（跟随前台窗口）/ `fixed`（固定显示器，见 `fixed_monitor`）。
    /// 只影响主窗口，不改截图、钉图与独立插件窗口。
    pub monitor_placement: MonitorPlacement,
    /// 固定显示器的编号（从 0 起，按系统枚举顺序）。拔掉时临时回退主屏、不修改本值。
    pub fixed_monitor: usize,
    /// 主动取消（Esc / 再按热键）后把焦点还给唤起前的窗口（仅当焦点仍属启动器且原窗口有效）。
    /// 失焦隐藏与启动新应用时不抢焦点。
    pub restore_focus_on_cancel: bool,
}

/// efto 自带工具的 id，顺序即设置页的基础顺序。当前 Windows / macOS 提供同一批；
/// 未来出现平台差异再按平台拆分（`normalize_tools` 会丢弃本表之外的内置 id）。
pub const KNOWN_TOOLS: &[&str] = &[
    "screenshot",
    "clipboard",
    "lock_screen",
    "tile_windows",
    "shortcut_guide",
    "snippets",
    "file_buffer",
    "color_picker",
    "sticky_note",
    "system_status",
];

/// 默认进入"常用工具"的内置工具，顺序即面板卡片顺序与默认 `Alt+1..9` 编号。
///
/// 与 [`KNOWN_TOOLS`] 分开：颜色提取器、便签纸默认**不进**常用工具，用户可在
/// 设置页勾选后再加入；默认单项热键也只发给这一组，避免静默占用新的全局热键。
pub const DEFAULT_TOOLS: &[&str] = &[
    "screenshot",
    "clipboard",
    "lock_screen",
    "tile_windows",
    "shortcut_guide",
    "snippets",
    "file_buffer",
];

/// 常用工具里用户自选应用的条目前缀（后接 [`crate::apps::model::AppEntry::id`]）。
pub const TOOL_APP_PREFIX: &str = "app:";
/// 常用工具里用户自选插件的条目前缀（后接插件清单里的 name）。
pub const TOOL_PLUGIN_PREFIX: &str = "plugin:";
/// 最多 9 个，对应 Alt+1..9。
pub const MAX_TOOLS: usize = 9;

/// 条目是否是合法形态（内置 id，或带非空 id 的 app:/plugin: 前缀）。
pub fn is_known_tool(entry: &str) -> bool {
    if KNOWN_TOOLS.contains(&entry) {
        return true;
    }
    if let Some(id) = entry.strip_prefix(TOOL_APP_PREFIX) {
        return !id.trim().is_empty();
    }
    if let Some(id) = entry.strip_prefix(TOOL_PLUGIN_PREFIX) {
        return !id.trim().is_empty();
    }
    false
}

/// 去重、丢未知项，**保留用户给定顺序**（顺序即卡片顺序与 Alt+编号），最多 [`MAX_TOOLS`] 个。
///
/// 以前这里按 [`KNOWN_TOOLS`] 重排，那是因为只有内置工具；现在顺序本身是
/// 用户可感知的（Alt+1 必须是第一张卡片），不能再被规整掉。
pub fn normalize_tools(ids: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in ids {
        let v = raw.trim().to_string();
        if !is_known_tool(&v) || out.iter().any(|x| *x == v) {
            continue;
        }
        out.push(v);
        if out.len() == MAX_TOOLS {
            break;
        }
    }
    out
}

/// 默认忽略规则，按平台取不同集合：规则必须"每条都真的能命中"（见 startmenu 的
/// `every_default_ignore_rule_matches_something`），Windows 专有噪音目录放在 mac
/// 默认集里就是死规则。用户改过的 settings.json 不受影响，这里只管缺省值。
pub fn default_ignore_globs() -> Vec<String> {
    #[cfg(windows)]
    {
        vec![
            "**/WindowsApps/**".into(),
            "**/$Recycle.Bin/**".into(),
            "**/WinSxS/**".into(),
            "**/Temp/**".into(),
            "**/node_modules/**".into(),
            "**/.git/**".into(),
            // .NET/Mono 的依赖目录，与 scanner.rs 的目录名黑名单保持一致。
            // 这里以前写成 "**/ assemblies/**"（多一个前导空格），
            // 只能匹配名字真以空格开头的目录 —— 等于一条死规则，且无人发现，
            // 因为忽略规则当时一条测试都没有。
            "**/assemblies/**".into(),
        ]
    }
    #[cfg(not(windows))]
    {
        vec!["**/node_modules/**".into(), "**/.git/**".into()]
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".into(),
            scan_roots: vec![],
            extra_dirs: vec![],
            ignore_globs: default_ignore_globs(),
            plugin_dirs: vec![],
            cmd_aliases: Default::default(),
            disabled_plugins: vec![],
            file_search_dirs: vec![],
            everything_es_path: None,
            max_results: 12,
            refresh_interval_secs: 600,
            enable_registry: true,
            enable_dir_scan: true,
            enable_bookmarks: false,
            theme: ThemeMode::System,
            appearance: Appearance::default(),
            hide_on_blur: true,
            always_on_top: true,
            tools: DEFAULT_TOOLS.iter().map(|s| (*s).to_string()).collect(),
            node_path: None,
            python_path: None,
            models: vec![],
            default_model: None,
            command_enabled: true,
            command_prefix: DEFAULT_COMMAND_PREFIX.into(),
            command_shell: CommandShell::default(),
            command_shell_path: None,
            command_wsl_distro: None,
            command_custom_args: String::new(),
            command_timeout_secs: 10,
            command_run_mode: CommandRunMode::Inline,
            language: Language::Auto,
            universal_actions_enabled: true,
            universal_actions_hotkey: DEFAULT_UNIVERSAL_ACTIONS_HOTKEY.into(),
            selection_translate_hotkey: DEFAULT_SELECTION_TRANSLATE_HOTKEY.into(),
            web_searches: crate::websearch::default_engines(),
            web_search_fallback: true,
            web_search_engine: "g".into(),
            tool_hotkeys: default_tool_hotkeys(),
            tool_hotkeys_seeded: true,
            shot_dir: None,
            shot_format: ShotFormat::Png,
            shot_jpeg_quality: 90,
            shot_name_template: DEFAULT_SHOT_NAME_TEMPLATE.into(),
            shot_long_name_template: DEFAULT_SHOT_LONG_NAME_TEMPLATE.into(),
            shot_also_save_on_copy: false,
            shot_detect_mode: ShotDetectMode::default(),
            perf_probe_enabled: false,
            query_learning_enabled: false,
            monitor_placement: MonitorPlacement::default(),
            fixed_monitor: 0,
            restore_focus_on_cancel: true,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        fsutil::data_root().join("settings.json")
    }

    /// 读设置；文件不存在返回默认值，解析失败也回退默认值但会打日志。
    pub fn load() -> Self {
        let path = Self::path();
        match fsutil::read_to_string_opt(&path) {
            None => Self::default(),
            Some(s) => match serde_json::from_str::<Settings>(&s) {
                Ok(mut v) => {
                    // 手改 settings.json 可能漏 id / 让默认模型悬空，加载时统一收敛
                    v.normalize_for_platform();
                    v.seed_tool_hotkeys();
                    v.normalize_models();
                    v.normalize_command();
                    v.normalize_universal_actions();
                    v.normalize_selection_translate();
                    v.normalize_web_searches();
                    v.normalize_tool_hotkeys();
                    v.normalize_shot_settings();
                    v.normalize_monitor_placement();
                    v.normalize_appearance();
                    v
                }
                Err(e) => {
                    tracing::warn!("settings.json 解析失败({e})，使用默认配置");
                    Self::default()
                }
            },
        }
    }

    pub fn save(&self) -> crate::Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        fsutil::write_atomic(&Self::path(), json.as_bytes())
    }

    /// 命令前缀校验：非空、最多 4 个字符、不含空白或字母数字。
    ///
    /// 允许字母数字会让 `>` 这类前缀退化成普通搜索劫持：例如把前缀设为 `c`，
    /// 用户输入 `chrome` 就会直接变成命令。宁可拒绝，也不让搜索源互相抢入口。
    pub fn validate_command_prefix(raw: &str) -> Result<String, String> {
        let p = raw.trim();
        if p.is_empty() {
            return Err("命令前缀不能为空".into());
        }
        if p.chars().count() > 4 {
            return Err("命令前缀最多 4 个字符".into());
        }
        if p.chars().any(|c| c.is_whitespace() || c.is_alphanumeric()) {
            return Err("命令前缀不能包含空白或字母数字（否则会抢走普通搜索）".into());
        }
        Ok(p.to_string())
    }

    /// 跨平台回落：同一份 settings.json 可能来自另一个平台（换机复用）。
    /// 不适用的 shell 回落平台默认，旧 shell 的显式路径/发行版一并清掉
    /// （留着会被当成新 shell 的路径去启动），失效的工具 id 丢弃。只在加载时调用。
    pub fn normalize_for_platform(&mut self) {
        if !self.command_shell.available_on_platform() {
            self.command_shell = CommandShell::default();
            self.command_shell_path = None;
            self.command_wsl_distro = None;
        }
        self.tools = normalize_tools(self.tools.clone());
    }

    /// 加载与保存时统一收敛命令相关字段，避免手改 settings.json 后状态悬空。
    pub fn normalize_command(&mut self) {
        if let Ok(p) = Self::validate_command_prefix(&self.command_prefix) {
            self.command_prefix = p;
        } else {
            self.command_prefix = DEFAULT_COMMAND_PREFIX.into();
        }
        self.command_timeout_secs = self.command_timeout_secs.clamp(1, MAX_COMMAND_TIMEOUT_SECS);
        self.command_shell_path = blank_to_none(self.command_shell_path.take());
        self.command_wsl_distro = blank_to_none(self.command_wsl_distro.take());
        self.command_custom_args = self.command_custom_args.trim().to_string();
    }

    /// 加载与保存时收敛外观参数，避免手改 settings.json 后落脏值。
    pub fn normalize_appearance(&mut self) {
        self.appearance.normalize();
    }

    /// 收敛截图输出设置：质量夹到 60–100；目录去首尾空白、空则视为未配置；
    /// 模板去空白、空则回落默认值；未知占位符保留原样，不报错。
    pub fn normalize_shot_settings(&mut self) {
        self.shot_jpeg_quality = self
            .shot_jpeg_quality
            .clamp(MIN_SHOT_JPEG_QUALITY, MAX_SHOT_JPEG_QUALITY);
        self.shot_dir = self.shot_dir.take().and_then(|p| {
            let raw = p.to_string_lossy().trim().to_string();
            if raw.is_empty() {
                None
            } else {
                Some(PathBuf::from(raw))
            }
        });
        let name = self.shot_name_template.trim().to_string();
        self.shot_name_template = if name.is_empty() {
            DEFAULT_SHOT_NAME_TEMPLATE.into()
        } else {
            name
        };
        let long = self.shot_long_name_template.trim().to_string();
        self.shot_long_name_template = if long.is_empty() {
            DEFAULT_SHOT_LONG_NAME_TEMPLATE.into()
        } else {
            long
        };
        self.shot_detect_mode = ShotDetectMode::from_raw(self.shot_detect_mode.as_str());
    }

    /// 收敛主窗口定位设置：模式不认识回落 `current`（默认），固定屏编号限 0..=15。
    pub fn normalize_monitor_placement(&mut self) {
        self.monitor_placement =
            crate::placement::MonitorPlacement::from_raw(self.monitor_placement.as_str());
        if self.fixed_monitor > 15 {
            self.fixed_monitor = 0;
        }
    }

    /// 已收敛的命令超时。
    pub fn command_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.command_timeout_secs.clamp(1, MAX_COMMAND_TIMEOUT_SECS))
    }

    /// 通用动作热键不能为空；与唤起热键冲突时回退默认值，
    /// 否则注册第二个全局热键会失败，用户只会看到"热键没反应"。
    pub fn normalize_universal_actions(&mut self) {
        let key = self.universal_actions_hotkey.trim();
        let key = if key.is_empty() {
            DEFAULT_UNIVERSAL_ACTIONS_HOTKEY
        } else {
            key
        };
        self.universal_actions_hotkey = if key.eq_ignore_ascii_case(self.hotkey.trim()) {
            "Ctrl+Alt+Shift+Space".to_string()
        } else {
            key.to_string()
        };
    }

    /// 划词翻译热键：空 = 不绑定；与唤起热键/通用动作热键冲突时先退默认值、
    /// 再退 [`SELECTION_TRANSLATE_FALLBACK_HOTKEY`]，两者都被占用就置空，
    /// 不留"注册失败但设置页看着正常"的键位。
    pub fn normalize_selection_translate(&mut self) {
        let key = self.selection_translate_hotkey.trim().to_string();
        if key.is_empty() {
            self.selection_translate_hotkey = String::new();
            return;
        }
        let taken = [
            self.hotkey.trim().to_ascii_lowercase(),
            self.universal_actions_hotkey.trim().to_ascii_lowercase(),
        ];
        let busy = |k: &str| taken.iter().any(|t| *t == k.to_ascii_lowercase());
        self.selection_translate_hotkey = if !busy(&key) {
            key
        } else if !busy(DEFAULT_SELECTION_TRANSLATE_HOTKEY) {
            DEFAULT_SELECTION_TRANSLATE_HOTKEY.to_string()
        } else if !busy(SELECTION_TRANSLATE_FALLBACK_HOTKEY) {
            SELECTION_TRANSLATE_FALLBACK_HOTKEY.to_string()
        } else {
            String::new()
        };
    }

    /// 收敛网页搜索引擎列表，并保证兜底引擎指向现存项。
    pub fn normalize_web_searches(&mut self) {
        self.web_searches =
            crate::websearch::normalize_engines(std::mem::take(&mut self.web_searches));
        let want = self.web_search_engine.trim();
        self.web_search_engine = self
            .web_searches
            .iter()
            .find(|e| e.keyword.eq_ignore_ascii_case(want))
            .or_else(|| self.web_searches.first())
            .map(|e| e.keyword.clone())
            .unwrap_or_default();
    }

    /// 老配置文件（没有 `tool_hotkeys_seeded`）在整份表为空时补上默认单项热键。
    ///
    /// 只在**表为空**时补：用户逐个解绑后表非空，显式全部解绑则由
    /// `tool_hotkeys_seeded` 标记守护，不会"解绑了下次启动又被装上"。
    fn seed_tool_hotkeys(&mut self) {
        if self.tool_hotkeys_seeded {
            return;
        }
        self.tool_hotkeys_seeded = true;
        if self.tool_hotkeys.is_empty() {
            self.tool_hotkeys = default_tool_hotkeys();
        }
    }

    /// 单项热键：只接受内置工具；与唤起热键/通用动作热键冲突的直接丢弃。
    /// 手改 settings.json 时重复绑定很常见，静默丢弃比留着"注册失败但看不出来"好。
    pub fn normalize_tool_hotkeys(&mut self) {
        let mut seen = vec![
            self.hotkey.trim().to_ascii_lowercase(),
            self.universal_actions_hotkey.trim().to_ascii_lowercase(),
            self.selection_translate_hotkey.trim().to_ascii_lowercase(),
        ];
        let mut out = std::collections::BTreeMap::new();
        for (tool, keys) in std::mem::take(&mut self.tool_hotkeys) {
            if !KNOWN_TOOLS.contains(&tool.as_str()) {
                continue;
            }
            let keys = keys.trim().to_string();
            if keys.is_empty() {
                continue;
            }
            let low = keys.to_ascii_lowercase();
            if seen.iter().any(|s| *s == low) {
                continue;
            }
            seen.push(low);
            out.insert(tool, keys);
        }
        self.tool_hotkeys = out;
    }

    /// 未显式配置时，补上默认插件目录（数据目录下的 plugins/）。
    ///
    /// 顺序：环境变量 EFTO_PLUGIN_DIRS → settings.plugin_dirs → 内置数据目录。
    /// 环境变量必须在 core 这里统一读取：之前只有 CLI 路径读它，导致
    /// `EFTO_PLUGIN_DIRS=... efto.exe`（GUI）里"发现 0 个插件"，两条路径行为不一致。
    pub fn effective_plugin_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Self::env_plugin_dirs();
        dirs.extend(self.plugin_dirs.iter().cloned());
        // 数据目录下的 plugins/：用户安装/自建插件的家，优先级高于内置副本
        let builtin = fsutil::data_root().join("plugins");
        if !dirs.contains(&builtin) {
            dirs.push(builtin);
        }
        // 随安装包分发的内置插件（只读）。排在最后：同 id 的插件由用户目录里的
        // 那一份胜出（见 PluginRegistry::discover 的 id 级去重），
        // 这样"换机器开箱可用"与"用户可覆盖"同时成立。
        if let Some(bundled) = Self::bundled_plugin_dir() {
            if !dirs.contains(&bundled) {
                dirs.push(bundled);
            }
        }
        let mut seen: Vec<PathBuf> = Vec::new();
        let mut out = Vec::new();
        for d in dirs {
            if !seen.contains(&d) {
                seen.push(d.clone());
                out.push(d);
            }
        }
        out
    }

    /// macOS Spotlight 的实际检索目录：默认常用目录 + 用户额外配置。
    ///
    /// 规则：
    /// 1. 默认三个（桌面/文档/下载）里**存在**的才加入；
    /// 2. 用户配置的目录必须是绝对路径、存在且是目录，否则丢弃（不做 glob 展开）；
    /// 3. 去重后顺序稳定：默认目录在前，用户追加在后 —— 与 `effective_plugin_dirs`
    ///    同一约定，避免"配置一次顺序就变"。
    ///
    /// 只在 macOS 有意义；其它平台返回空（文件源本来就不走 mdfind）。
    pub fn effective_file_search_dirs(&self) -> Vec<PathBuf> {
        if !cfg!(target_os = "macos") {
            return Vec::new();
        }
        let mut out: Vec<PathBuf> = Vec::new();
        if let Some(home) = dirs::home_dir() {
            for sub in ["Desktop", "Documents", "Downloads"] {
                let p = home.join(sub);
                if p.is_dir() && !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        for raw in &self.file_search_dirs {
            let p = raw.clone();
            if !p.is_absolute() || !p.is_dir() || out.contains(&p) {
                continue;
            }
            out.push(p);
        }
        out
    }

    /// 安装包内附带的内置插件目录（不存在时返回 None）。
    ///
    /// 打包时 `plugins/` 被放到资源目录下（`bundle.resources`），布局：
    /// - macOS：`efto.app/Contents/Resources/plugins`
    /// - Windows / Linux：可执行文件同级的 `plugins/`
    ///
    /// 两个候选都探一下而不是只按平台分支：`cargo run` 的 target 目录与将来的
    /// 绿色版布局可能落在"同级"这条上，按平台写死会让开发态发现不到。
    /// 也支持 `EFTO_BUNDLED_PLUGINS` 显式指定（测试与调试用）。
    pub fn bundled_plugin_dir() -> Option<PathBuf> {
        if let Ok(raw) = std::env::var("EFTO_BUNDLED_PLUGINS") {
            let p = PathBuf::from(raw);
            if p.is_dir() {
                return Some(p);
            }
        }
        let exe = std::env::current_exe().ok()?;
        let exe_dir = exe.parent()?;
        let candidates = [
            // macOS .app：MacOS/efto → Contents/Resources/plugins
            exe_dir.parent().map(|contents| contents.join("Resources/plugins")),
            // Windows / Linux / 绿色版：exe 同级 plugins/
            Some(exe_dir.join("plugins")),
        ];
        candidates
            .into_iter()
            .flatten()
            .find(|p| p.is_dir())
    }

    /// 解析插件目录环境变量（`EFTO_PLUGIN_DIRS`）。
    /// Windows 用 `;` 分隔，其他平台用 `:`（Windows 路径本身含 `C:`）。
    pub fn env_plugin_dirs() -> Vec<PathBuf> {
        let raw = match std::env::var("EFTO_PLUGIN_DIRS") {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };
        if raw.trim().is_empty() {
            return Vec::new();
        }
        let sep = if cfg!(windows) { ';' } else { ':' };
        raw.split(sep)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()
    }

    /// 校验设置页提交的模型列表：缺字段就拒绝，不做"猜你想填什么"。
    ///
    /// 空白行由设置页在提交前过滤；能走到这里的空白项视为用户明确要保存的半成品，
    /// 明确报错比静默丢弃更容易发现问题。
    pub fn validate_models(models: Vec<ModelConfig>) -> Result<Vec<ModelConfig>, String> {
        let mut out = Vec::with_capacity(models.len());
        for (i, m) in models.into_iter().map(ModelConfig::trimmed).enumerate() {
            let n = i + 1;
            if m.name.is_empty() {
                return Err(format!("第 {n} 个模型缺少名称"));
            }
            if m.model.is_empty() {
                return Err(format!("模型「{}」缺少模型名（例如 deepseek-flash）", m.name));
            }
            if m.base_url.is_empty() {
                return Err(format!("模型「{}」缺少 Base URL", m.name));
            }
            if !(m.base_url.starts_with("http://") || m.base_url.starts_with("https://")) {
                return Err(format!(
                    "模型「{}」的 Base URL 必须以 http:// 或 https:// 开头",
                    m.name
                ));
            }
            out.push(m);
        }
        Ok(out)
    }

    /// 收敛模型状态：去空白、补 id、id 去重，并保证默认模型指向现存项。
    ///
    /// 只在空列表时清空默认模型 —— 有模型却没有默认值会让翻译这类插件无处可去。
    pub fn normalize_models(&mut self) {
        let mut seen = std::collections::HashSet::new();
        let mut models: Vec<ModelConfig> = Vec::with_capacity(self.models.len());
        for (i, m) in std::mem::take(&mut self.models).into_iter().enumerate() {
            let mut m = m.trimmed();
            if m.is_blank() {
                continue;
            }
            if m.id.is_empty() {
                m.id = format!("model-{}", i + 1);
            }
            let base = m.id.clone();
            let mut n = 2;
            while !seen.insert(m.id.clone()) {
                m.id = format!("{base}-{n}");
                n += 1;
            }
            models.push(m);
        }
        self.models = models;

        let valid = |id: &str| self.models.iter().any(|m| m.id == id);
        let keep = self.default_model.as_deref().map(valid).unwrap_or(false);
        self.default_model = if keep {
            self.default_model.clone()
        } else {
            self.models.first().map(|m| m.id.clone())
        };
    }

    /// 取要调用的模型：显式 `id`（也接受显示名或底层模型名）优先，否则用默认模型。
    pub fn resolve_model(&self, id: Option<&str>) -> Result<&ModelConfig, String> {
        let want = id.map(str::trim).filter(|s| !s.is_empty());
        if let Some(want) = want {
            return self
                .models
                .iter()
                .find(|m| m.id == want || m.name == want || m.model == want)
                .ok_or_else(|| {
                    format!("未找到模型 {want:?}；可用模型：{}", self.model_names())
                });
        }
        if let Some(d) = self.default_model.as_deref() {
            if let Some(m) = self.models.iter().find(|m| m.id == d) {
                return Ok(m);
            }
        }
        self.models
            .first()
            .ok_or_else(|| "未配置模型：请在 设置 → 模型 中添加模型并设为默认".to_string())
    }

    fn model_names(&self) -> String {
        if self.models.is_empty() {
            return "（无）".into();
        }
        self.models
            .iter()
            .map(|m| format!("{}={}", m.id, m.name))
            .collect::<Vec<_>>()
            .join("、")
    }
}

fn blank_to_none(v: Option<String>) -> Option<String> {
    v.and_then(|s| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_roundtrip() {
        let s = Settings::default();
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.hotkey, "Alt+Space");
        assert_eq!(back.max_results, 12);
        // 命令执行默认开启，前缀 `>`，走平台默认 shell 内联（Windows PowerShell / mac zsh）
        assert!(back.command_enabled);
        assert_eq!(back.command_prefix, ">");
        assert_eq!(back.command_shell, CommandShell::default());
        assert_eq!(back.command_run_mode, CommandRunMode::Inline);
        assert_eq!(back.command_timeout_secs, 10);
    }

    #[test]
    fn normalize_shot_settings_clamps_quality() {
        let mut s = Settings::default();
        assert_eq!(s.shot_format, ShotFormat::Png);
        assert_eq!(s.shot_jpeg_quality, 90);
        assert!(!s.shot_also_save_on_copy);

        s.shot_jpeg_quality = 0;
        s.normalize_shot_settings();
        assert_eq!(s.shot_jpeg_quality, MIN_SHOT_JPEG_QUALITY);

        s.shot_jpeg_quality = 255;
        s.normalize_shot_settings();
        assert_eq!(s.shot_jpeg_quality, MAX_SHOT_JPEG_QUALITY);

        s.shot_jpeg_quality = 73;
        s.normalize_shot_settings();
        assert_eq!(s.shot_jpeg_quality, 73);

        // 目录全空白视同未配置
        s.shot_dir = Some(PathBuf::from("   "));
        s.normalize_shot_settings();
        assert_eq!(s.shot_dir, None);
    }

    #[test]
    fn normalize_shot_settings_falls_back_to_default_template() {
        let mut s = Settings::default();
        s.shot_name_template = "   ".into();
        s.shot_long_name_template = "".into();
        s.normalize_shot_settings();
        assert_eq!(s.shot_name_template, DEFAULT_SHOT_NAME_TEMPLATE);
        assert_eq!(s.shot_long_name_template, DEFAULT_SHOT_LONG_NAME_TEMPLATE);

        // 未知占位符原样保留，不吞字符
        s.shot_name_template = "  DCS_{date}_{foo}  ".into();
        s.normalize_shot_settings();
        assert_eq!(s.shot_name_template, "DCS_{date}_{foo}");

        // 旧配置缺字段时走默认值
        let old: Settings = serde_json::from_str(r#"{"hotkey":"Alt+Space"}"#).unwrap();
        assert_eq!(old.shot_format, ShotFormat::Png);
        assert_eq!(old.shot_jpeg_quality, 90);
        assert_eq!(old.shot_name_template, DEFAULT_SHOT_NAME_TEMPLATE);
        assert_eq!(old.shot_long_name_template, DEFAULT_SHOT_LONG_NAME_TEMPLATE);
    }

    #[test]
    fn shot_detect_mode_normalizes_and_falls_back_to_default() {
        assert_eq!(ShotDetectMode::default(), ShotDetectMode::Window);
        assert_eq!(ShotDetectMode::from_raw("off"), ShotDetectMode::Off);
        assert_eq!(ShotDetectMode::from_raw(" Window "), ShotDetectMode::Window);
        assert_eq!(ShotDetectMode::from_raw("SMART"), ShotDetectMode::Smart);
        // 非法值回落默认 window，不报错
        assert_eq!(ShotDetectMode::from_raw(""), ShotDetectMode::Window);
        assert_eq!(ShotDetectMode::from_raw("bogus"), ShotDetectMode::Window);

        let mut s = Settings::default();
        assert_eq!(s.shot_detect_mode, ShotDetectMode::Window);
        s.shot_detect_mode = ShotDetectMode::Smart;
        s.normalize_shot_settings();
        assert_eq!(s.shot_detect_mode, ShotDetectMode::Smart);

        // 旧配置缺字段 → 默认 window
        let old: Settings = serde_json::from_str(r#"{"hotkey":"Alt+Space"}"#).unwrap();
        assert_eq!(old.shot_detect_mode, ShotDetectMode::Window);
        // 配置文件里写了非法值 → 回落默认，不拖垮其余设置
        let bad: Settings =
            serde_json::from_str(r#"{"hotkey":"Ctrl+K","shot_detect_mode":"bogus"}"#).unwrap();
        assert_eq!(bad.hotkey, "Ctrl+K");
        assert_eq!(bad.shot_detect_mode, ShotDetectMode::Window);
        // 合法值按小写序列化/反序列化
        let json = serde_json::to_string(&ShotDetectMode::Smart).unwrap();
        assert_eq!(json, "\"smart\"");
    }

    #[test]
    fn disabled_plugins_default_empty_and_roundtrip() {
        // 旧 settings.json 没有该字段：默认空列表（全部插件启用）
        let s: Settings = serde_json::from_str(r#"{"hotkey":"Ctrl+Shift+P"}"#).unwrap();
        assert!(s.disabled_plugins.is_empty());
        let s: Settings = serde_json::from_str(r#"{"disabled_plugins":["timer"]}"#).unwrap();
        assert_eq!(s.disabled_plugins, vec!["timer".to_string()]);
    }

    #[test]
    fn missing_command_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"hotkey":"Ctrl+Shift+P"}"#).unwrap();
        assert!(s.command_enabled);
        assert_eq!(s.command_prefix, ">");
        assert_eq!(s.command_shell, CommandShell::default());
        assert_eq!(s.command_timeout().as_secs(), 10);
    }

    #[test]
    fn tool_hotkeys_seed_defaults_only_once() {
        // 老配置（没有标记、表为空）→ 补默认 Ctrl+Alt+1..N（N 取平台工具数）
        let mut s = Settings::default();
        s.tool_hotkeys_seeded = false;
        s.tool_hotkeys.clear();
        s.seed_tool_hotkeys();
        assert_eq!(s.tool_hotkeys.len(), DEFAULT_TOOLS.len());
        assert_eq!(s.tool_hotkeys[DEFAULT_TOOLS[0]], "Ctrl+Alt+1");
        assert_eq!(
            s.tool_hotkeys[DEFAULT_TOOLS[DEFAULT_TOOLS.len() - 1]],
            format!("Ctrl+Alt+{}", DEFAULT_TOOLS.len())
        );

        // 显式全部解绑后不再回填
        s.tool_hotkeys.clear();
        s.seed_tool_hotkeys();
        assert!(s.tool_hotkeys.is_empty());

        // 已有自定义项时不覆盖
        let mut t = Settings::default();
        t.tool_hotkeys_seeded = false;
        t.tool_hotkeys.clear();
        t.tool_hotkeys.insert(KNOWN_TOOLS[0].into(), "Ctrl+Shift+F1".into());
        t.seed_tool_hotkeys();
        assert_eq!(t.tool_hotkeys[KNOWN_TOOLS[0]], "Ctrl+Shift+F1");
    }

    #[test]
    fn command_prefix_rejects_alnum_and_whitespace() {
        assert_eq!(Settings::validate_command_prefix(">").unwrap(), ">");
        assert_eq!(Settings::validate_command_prefix(" / ").unwrap(), "/");
        assert!(Settings::validate_command_prefix("  ").is_err());
        assert!(Settings::validate_command_prefix("c").is_err());
        // 首尾空白会被裁掉，不构成"含空白"的非法前缀
        assert_eq!(Settings::validate_command_prefix("> ").unwrap(), ">");
        assert!(Settings::validate_command_prefix("> >").is_err());
        assert!(Settings::validate_command_prefix(">>>>>").is_err());
    }

    #[test]
    fn universal_actions_hotkey_normalizes() {
        let mut s = Settings::default();
        s.universal_actions_hotkey = "  ".into();
        s.normalize_universal_actions();
        assert_eq!(s.universal_actions_hotkey, DEFAULT_UNIVERSAL_ACTIONS_HOTKEY);

        // 与唤起热键冲突时必须换一个能注册的键位
        s.hotkey = DEFAULT_UNIVERSAL_ACTIONS_HOTKEY.into();
        s.universal_actions_hotkey = DEFAULT_UNIVERSAL_ACTIONS_HOTKEY.into();
        s.normalize_universal_actions();
        assert_ne!(s.universal_actions_hotkey, s.hotkey);
    }

    #[test]
    fn selection_translate_hotkey_normalizes() {
        let mut s = Settings::default();

        // 空 = 不绑定，不拿默认值覆盖用户的显式解绑
        s.selection_translate_hotkey = "  ".into();
        s.normalize_selection_translate();
        assert!(s.selection_translate_hotkey.is_empty());

        // 与唤起热键冲突：退默认值
        s.selection_translate_hotkey = "Alt+Space".into();
        s.normalize_selection_translate();
        assert_eq!(s.selection_translate_hotkey, DEFAULT_SELECTION_TRANSLATE_HOTKEY);

        // 默认值也被占用：退备用键位
        s.hotkey = DEFAULT_SELECTION_TRANSLATE_HOTKEY.into();
        s.selection_translate_hotkey = DEFAULT_SELECTION_TRANSLATE_HOTKEY.into();
        s.normalize_selection_translate();
        assert_eq!(s.selection_translate_hotkey, SELECTION_TRANSLATE_FALLBACK_HOTKEY);

        // 三个键位全被占用：置空，不注册
        s.hotkey = DEFAULT_SELECTION_TRANSLATE_HOTKEY.into();
        s.universal_actions_hotkey = SELECTION_TRANSLATE_FALLBACK_HOTKEY.into();
        s.selection_translate_hotkey = DEFAULT_SELECTION_TRANSLATE_HOTKEY.into();
        s.normalize_selection_translate();
        assert!(s.selection_translate_hotkey.is_empty());
    }

    /// 划词翻译热键占住的键位，单项热键不能再绑同一个组合。
    #[test]
    fn tool_hotkey_drops_selection_translate_conflict() {
        let mut s = Settings::default();
        s.selection_translate_hotkey = "Ctrl+Shift+F5".into();
        s.tool_hotkeys
            .insert("screenshot".into(), "Ctrl+Shift+F5".into());
        s.normalize_tool_hotkeys();
        assert!(!s.tool_hotkeys.contains_key("screenshot"));
    }

    #[test]
    fn normalize_command_falls_back_and_clamps() {
        let mut s = Settings::default();
        s.command_prefix = "run".into();
        s.command_timeout_secs = 0;
        s.command_shell_path = Some("   ".into());
        s.command_custom_args = "  -x {cmd} ".into();
        s.normalize_command();
        assert_eq!(s.command_prefix, ">");
        assert_eq!(s.command_timeout_secs, 1);
        assert_eq!(s.command_timeout().as_secs(), 1);
        assert_eq!(s.command_shell_path, None);
        assert_eq!(s.command_custom_args, "-x {cmd}");

        s.command_timeout_secs = 9999;
        s.normalize_command();
        assert_eq!(s.command_timeout_secs, MAX_COMMAND_TIMEOUT_SECS);
    }

    /// 跨平台回落：Windows 配置在 mac 上（反向同理）shell 要回落平台默认，
    /// 旧 shell 的显式路径/发行版不能留着冒充新 shell 的启动路径。
    #[test]
    fn normalize_for_platform_falls_back_shell() {
        let mut s = Settings::default();
        #[cfg(windows)]
        {
            s.command_shell = CommandShell::Zsh;
            s.command_shell_path = Some("/bin/zsh".into());
            s.command_wsl_distro = Some("Ubuntu".into());
            s.normalize_for_platform();
            assert_eq!(s.command_shell, CommandShell::Powershell);
            assert_eq!(s.command_shell_path, None);
            assert_eq!(s.command_wsl_distro, None);
        }
        #[cfg(not(windows))]
        {
            s.command_shell = CommandShell::Cmd;
            s.command_shell_path = Some("C:\\Windows\\System32\\cmd.exe".into());
            s.normalize_for_platform();
            assert_eq!(s.command_shell, CommandShell::Zsh);
            assert_eq!(s.command_shell_path, None);
            // Custom 两个平台都合法：不回落，路径保留
            s.command_shell = CommandShell::Custom;
            s.command_shell_path = Some("/bin/sh".into());
            s.normalize_for_platform();
            assert_eq!(s.command_shell, CommandShell::Custom);
            assert_eq!(s.command_shell_path, Some("/bin/sh".into()));
        }
        // 工具列表里的未知 id 要被丢掉（KNOWN_TOOLS 之外的内置 id）
        s.tools = vec!["bogus_tool".into(), "snippets".into()];
        s.normalize_for_platform();
        assert_eq!(s.tools, vec!["snippets"]);;
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"hotkey":"Ctrl+Shift+P"}"#).unwrap();
        assert_eq!(s.hotkey, "Ctrl+Shift+P");
        assert!(s.enable_registry);
        // 默认工具列表只含 config::DEFAULT_TOOLS（颜色提取器/便签纸默认不加）
        assert_eq!(
            s.tools,
            DEFAULT_TOOLS.iter().map(|s| (*s).to_string()).collect::<Vec<_>>()
        );
        assert!(!s.tools.iter().any(|t| t == "color_picker" || t == "sticky_note"));
        // 旧 settings.json 没有运行时字段：默认未配置，而不是空字符串
        assert_eq!(s.node_path, None);
        assert_eq!(s.python_path, None);
        // 没有 theme 字段的旧配置按"跟随系统"处理
        assert_eq!(s.theme, ThemeMode::System);
    }

    #[test]
    fn tools_are_normalized_and_unknown_dropped() {
        // 顺序必须原样保留：卡片顺序和 Alt+1..9 的编号都依赖它。
        // fixture 用双平台都有"锁屏/片段"，screenshot 之类是平台子集不通用
        let got = normalize_tools(vec![
            "lock_screen".into(),
            "bogus".into(),
            "snippets".into(),
            "snippets".into(),
        ]);
        assert_eq!(got, vec!["lock_screen", "snippets"]);
        assert!(normalize_tools(Vec::new()).is_empty());
    }

    #[test]
    fn tools_accept_app_and_plugin_entries() {
        let got = normalize_tools(vec![
            "app:C:\\p\\code.exe".into(),
            "plugin:timestamp-ts".into(),
            "app:".into(),
            "plugin:  ".into(),
            "snippets".into(),
        ]);
        assert_eq!(
            got,
            vec!["app:C:\\p\\code.exe", "plugin:timestamp-ts", "snippets"]
        );
    }

    #[test]
    fn tools_are_capped_for_alt_digits() {
        let raw: Vec<String> = (0..12).map(|i| format!("app:C:\\p\\a{i}.exe")).collect();
        let got = normalize_tools(raw);
        assert_eq!(got.len(), MAX_TOOLS);
        assert_eq!(got[0], "app:C:\\p\\a0.exe");
        assert_eq!(got[MAX_TOOLS - 1], format!("app:C:\\p\\a{}.exe", MAX_TOOLS - 1));
    }

    fn model(id: &str, name: &str, model: &str) -> ModelConfig {
        ModelConfig {
            id: id.into(),
            name: name.into(),
            base_url: "https://api.example.com/v1".into(),
            api_key: "sk-test".into(),
            model: model.into(),
        }
    }

    /// 旧 settings.json 没有模型字段：默认空列表，不能凭空造一个默认模型。
    #[test]
    fn missing_model_fields_default_to_empty() {
        let s: Settings = serde_json::from_str(r#"{"hotkey":"Ctrl+Shift+P"}"#).unwrap();
        assert!(s.models.is_empty());
        assert_eq!(s.default_model, None);
        assert!(s.resolve_model(None).unwrap_err().contains("未配置模型"));
    }

    #[test]
    fn normalize_assigns_ids_and_keeps_one_default() {
        let mut s = Settings::default();
        s.models = vec![
            ModelConfig {
                name: "DeepSeek".into(),
                base_url: " https://api.deepseek.com/v1 ".into(),
                api_key: " sk-x ".into(),
                model: " deepseek-chat ".into(),
                ..Default::default()
            },
            model("b", "备用", "gpt-4o-mini"),
        ];
        // 悬空的默认模型必须纠正为第一个
        s.default_model = Some("gone".into());
        s.normalize_models();
        assert_eq!(s.models[0].id, "model-1");
        assert_eq!(s.models[0].base_url, "https://api.deepseek.com/v1");
        assert_eq!(s.models[0].api_key, "sk-x");
        assert_eq!(s.default_model.as_deref(), Some("model-1"));

        // 空列表必须清空默认值
        s.models.clear();
        s.normalize_models();
        assert_eq!(s.default_model, None);
    }

    #[test]
    fn duplicate_model_ids_are_disambiguated() {
        let mut s = Settings::default();
        s.models = vec![model("dup", "A", "a"), model("dup", "B", "b")];
        s.normalize_models();
        assert_eq!(s.models[0].id, "dup");
        assert_eq!(s.models[1].id, "dup-2");
    }

    #[test]
    fn resolve_model_prefers_explicit_then_default() {
        let mut s = Settings::default();
        s.models = vec![model("a", "DeepSeek", "deepseek-chat"), model("b", "OpenAI", "gpt-4o-mini")];
        s.normalize_models();
        assert_eq!(s.resolve_model(None).unwrap().id, "a");
        assert_eq!(s.resolve_model(Some("b")).unwrap().id, "b");
        assert_eq!(s.resolve_model(Some("OpenAI")).unwrap().id, "b");
        assert_eq!(s.resolve_model(Some("gpt-4o-mini")).unwrap().id, "b");
        s.default_model = Some("b".into());
        assert_eq!(s.resolve_model(None).unwrap().id, "b");
        let err = s.resolve_model(Some("nope")).unwrap_err();
        assert!(err.contains("未找到模型"), "{err}");
    }

    #[test]
    fn validate_models_rejects_incomplete_entries() {
        let ok = Settings::validate_models(vec![model("a", "A", "m")]).unwrap();
        assert_eq!(ok.len(), 1);

        let mut bad = model("a", "A", "m");
        bad.base_url = "ftp://x".into();
        let err = Settings::validate_models(vec![bad]).unwrap_err();
        assert!(err.contains("http://"), "{err}");

        let mut no_name = model("a", "", "m");
        assert!(Settings::validate_models(vec![no_name.clone()]).unwrap_err().contains("缺少名称"));
        no_name.name = "A".into();
        assert!(Settings::validate_models(vec![no_name]).is_ok());
    }

    /// 文件检索目录：默认常用目录在前，用户追加在后；相对路径/不存在/重复都被丢弃。
    #[test]
    fn file_search_dirs_defaults_then_user_extra() {
        if !cfg!(target_os = "macos") {
            // 其它平台不启用 mdfind，返回空是明确约定
            assert!(Settings::default().effective_file_search_dirs().is_empty());
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let extra = tmp.path().to_path_buf();

        // 只配一个真实存在的绝对目录：它必须出现在结果末尾
        let mut s = Settings::default();
        s.file_search_dirs = vec![extra.clone()];
        let dirs = s.effective_file_search_dirs();
        assert_eq!(dirs.last(), Some(&extra), "用户追加的目录应排在默认目录之后");

        // 相对路径与不存在的目录必须被丢弃
        let mut s2 = Settings::default();
        s2.file_search_dirs = vec![
            PathBuf::from("relative/dir"),
            PathBuf::from("/this/does/not/exist/efto"),
        ];
        assert!(
            s2.effective_file_search_dirs().is_empty() || !s2
                .effective_file_search_dirs()
                .iter()
                .any(|p| !p.is_absolute() || !p.is_dir()),
            "相对路径与不存在的目录不该进检索范围"
        );

        // 重复配置同一个目录只保留一条
        let mut s3 = Settings::default();
        s3.file_search_dirs = vec![extra.clone(), extra.clone()];
        let dirs3 = s3.effective_file_search_dirs();
        assert_eq!(dirs3.iter().filter(|p| **p == extra).count(), 1);
    }

    /// 回归：GUI 路径以前不读 EFTO_PLUGIN_DIRS，导致同一个环境变量在 CLI 能找到插件、
    /// 在 GUI 里"发现 0 个插件"。现在两条路径共用 effective_plugin_dirs。
    /// 合成一个测试：环境变量是进程级状态，拆成两个会被并行执行而互相干扰。
    #[test]
    fn env_plugin_dirs_roundtrip() {
        std::env::remove_var("EFTO_PLUGIN_DIRS");
        assert!(Settings::env_plugin_dirs().is_empty());
        let base = Settings::default().effective_plugin_dirs();
        assert_eq!(base.len(), 1, "无 env 时只应有内置目录：{base:?}");
        assert!(base[0].to_string_lossy().ends_with("plugins"));

        std::env::set_var("EFTO_PLUGIN_DIRS", "C:\\plugins;D:\\tools");
        let dirs = Settings::env_plugin_dirs();
        if cfg!(windows) {
            assert!(dirs.iter().any(|d| d.to_string_lossy() == "C:\\plugins"), "{dirs:?}");
            assert!(dirs.iter().any(|d| d.to_string_lossy() == "D:\\tools"), "{dirs:?}");
            assert!(!dirs.iter().any(|d| d.as_os_str() == "C"), "盘符被切断：{dirs:?}");
            let all = Settings::default().effective_plugin_dirs();
            assert_eq!(all[0].to_string_lossy(), "C:\\plugins", "env 目录应排在最前");
            // 内置目录直接和 data_root() 比，不做字符串嗅探
            let builtin = crate::fsutil::data_root().join("plugins");
            assert!(all.contains(&builtin), "内置目录不能丢：{all:?} (builtin={builtin:?})");
        }

        // 3) 与 settings.plugin_dirs 重复时不应出现两次
        let mut s = Settings::default();
        s.plugin_dirs = vec![PathBuf::from("C:\\plugins")];
        let all = s.effective_plugin_dirs();
        let dup = all.iter().filter(|d| d.to_string_lossy() == "C:\\plugins").count();
        assert_eq!(dup, 1, "同一目录应去重：{all:?}");

        std::env::remove_var("EFTO_PLUGIN_DIRS");
    }

    #[test]
    fn appearance_normalizes_invalid_values() {
        let mut s = Settings::default();
        assert_eq!(s.appearance, Appearance::default());
        assert_eq!(s.appearance.panel_opacity, DEFAULT_PANEL_OPACITY);
        assert_eq!(s.appearance.ui_scale, DEFAULT_UI_SCALE);

        s.appearance.accent_color = "  #AbCdEf ".into();
        s.appearance.panel_opacity = 10;
        s.appearance.ui_scale = 105;
        s.normalize_appearance();
        assert_eq!(s.appearance.accent_color, "#abcdef");
        assert_eq!(s.appearance.panel_opacity, MIN_PANEL_OPACITY);
        assert_eq!(s.appearance.ui_scale, DEFAULT_UI_SCALE);

        s.appearance.accent_color = "red".into();
        s.appearance.panel_opacity = 255;
        s.appearance.ui_scale = 120;
        s.normalize_appearance();
        assert_eq!(s.appearance.accent_color, "");
        assert_eq!(s.appearance.panel_opacity, MAX_PANEL_OPACITY);
        assert_eq!(s.appearance.ui_scale, 120);

        s.appearance.accent_color = "#12345".into();
        s.normalize_appearance();
        assert_eq!(s.appearance.accent_color, "");
    }

    #[test]
    fn appearance_missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(s.appearance, Appearance::default());
    }

    /// appearance 单字段类型不对只回退该字段，不得把整份 settings.json 重置掉。
    #[test]
    fn appearance_bad_field_types_do_not_reset_all_settings() {
        let s: Settings = serde_json::from_str(
            r#"{"appearance":{"panel_opacity":"abc","ui_scale":1.5,"accent_color":5},"hotkey":"Alt+Space","theme":"dark"}"#,
        )
        .unwrap();
        assert_eq!(s.appearance, Appearance::default());
        assert_eq!(s.hotkey, "Alt+Space");
        assert_eq!(s.theme, ThemeMode::Dark);
    }

    /// 数据目录固定在用户主目录下的 `.efto`，不再跟随 %APPDATA%。
    #[test]
    fn data_root_is_home_dot_efto() {
        let root = crate::fsutil::data_root();
        assert_eq!(
            root.file_name().and_then(|s| s.to_str()),
            Some(".efto"),
            "{root:?}"
        );
        if let Some(home) = dirs::home_dir() {
            assert_eq!(root, home.join(".efto"), "{root:?}");
        }
    }
}

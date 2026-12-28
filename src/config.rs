//! Haresay 统一配置。
//!
//! 唯一真相是工程根目录的 `config.toml`（可用 `--config` 或 `$NL2PY_CONFIG` 覆盖）。
//! 优先级：内置默认值 -> `AI_REPLY_*` 环境变量 -> `config.toml` -> 命令行参数。
//!
//! 流水线固定为：Lepus 源码 ->（前端词法/文法检查）-> Token 流 -> AI -> 目标后端。
//! 目标后端由 `target.backend` 配置：
//!   - rust   : AI 输出 Rust 代码，rustc 编译运行验证（默认）
//!   - python : AI 输出 Python 代码，python 运行验证
//!   - direct : AI 直接给出该 Lepus 程序的运行结果（stdout），按期望输出比对

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// 默认值与硬性上限
// ---------------------------------------------------------------------------

/// DeepSeek 当前模型（deepseek-flash / deepseek-v4-pro）上限：384K 输出、1M 上下文。
pub const API_MAX_TOKENS: u32 = 393_216;   // 384K
/// DeepSeek 当前模型的最大上下文窗口（1M token）。
pub const API_MAX_CONTEXT: u32 = 1_048_576; // 1M
/// 默认最大输出 token，与模型输出上限一致。
pub const DEFAULT_MAX_TOKENS: u32 = API_MAX_TOKENS;
/// 默认上下文窗口，与模型上下文上限一致。
pub const DEFAULT_CONTEXT_WINDOW: u32 = API_MAX_CONTEXT;
/// 默认自动纠错次数；加上首次生成共 5 次机会。
pub const DEFAULT_MAX_RETRIES: u32 = 4;
/// 单个用例的总机会数硬上限，防止配置出无限纠错循环。
pub const HARD_MAX_ATTEMPTS: u32 = 10;
/// HTTP 请求默认超时秒数。
pub const DEFAULT_API_TIMEOUT_SECS: u64 = 180;
/// 生成程序运行默认超时秒数。
pub const DEFAULT_RUN_TIMEOUT_SECS: u64 = 15;

// ---------------------------------------------------------------------------
// 后端与产物模式
// ---------------------------------------------------------------------------

/// 目标后端：AI 把 Lepus 转成什么（rust / python / direct）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Rust,
    Python,
    Direct,
}

impl Backend {
    /// 解析后端名字符串（别名：rs / py / stdout / output / result）。
    /// - s：配置或命令行中的名字。返回 Backend；无法识别时返回 Err。
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "rust" | "rs" => Ok(Self::Rust),
            "python" | "py" => Ok(Self::Python),
            "direct" | "stdout" | "output" | "result" => Ok(Self::Direct),
            other => Err(anyhow!("unsupported backend `{other}` (expected rust, python or direct)")),
        }
    }
    /// 返回后端的规范名称（用于日志与报告）。
    pub fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::Direct => "direct",
        }
    }
    /// AI 输出代码块的语言标签（direct 无代码块，返回 text）。
    pub fn output_name(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::Direct => "text",
        }
    }
}

/// 产物组织模式：单文件（Single）或多文件工程（Project）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Single,
    Project,
}

impl Mode {
    /// 解析模式名字符串（别名：single-file / one / multi / multi-file / engineering）。
    /// - s：配置或命令行中的名字。返回 Mode；无法识别时返回 Err。
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "single" | "single-file" | "one" => Ok(Self::Single),
            "project" | "multi" | "multi-file" | "engineering" => Ok(Self::Project),
            other => Err(anyhow!("unsupported mode `{other}` (expected single or project)")),
        }
    }
    /// 返回模式的规范名称（用于日志与报告）。
    pub fn name(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Project => "project",
        }
    }
}

// ---------------------------------------------------------------------------
// 完全解析后的配置
// ---------------------------------------------------------------------------

/// 完全解析后的配置。
#[derive(Clone, Debug)]
pub struct Config {
    // [api]
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f64,
    pub max_tokens: u32,
    pub context_window: u32,
    pub thinking: bool,
    pub api_timeout_secs: u64,
    // [generation]
    pub max_retries: u32,
    pub run_timeout_secs: u64,
    // [tests]
    pub tests_required: bool,
    pub tests_min: usize,
    pub tests_max: usize,
    pub tests_embedded: bool,
    // [target]
    pub backend: Backend,
    pub mode: Mode,
    pub python: String,
    pub rustc: String,
    pub rust_edition: String,
    pub min_project_files: usize,
    /// 真实 Lepus 编译器路径（统一工具链入口，形如 `lepus run <file>`）。
    /// direct 模式直接用它的输出；其他模式把它的输出作为参考发给 AI。空 = 未配置。
    pub lepus: String,
    // [prompts]（相对配置文件目录解析）
    pub prompt_rust_single: PathBuf,
    pub prompt_rust_project: PathBuf,
    pub prompt_python_single: PathBuf,
    pub prompt_python_project: PathBuf,
    pub prompt_direct: PathBuf,
    /// 是否把运行时事实（时间/OS/工具链/stdout 编码）作为独立 system message 注入。
    pub runtime_context: bool,
    // [modules]（相对配置文件目录解析）
    pub modules_enabled: bool,
    pub core_api: PathBuf,          // 手写固化的 std::core API 摘要 md，放稳定区
    pub module_paths: Vec<PathBuf>, // import 搜索路径
    // [symbols]（高级认字先生：名字绑定 + 作用域解析，不记类型）
    pub symbols_enabled: bool,      // 是否跑符号分析并把绑定表注入提示词

    pub config_path: Option<PathBuf>,
    pub config_dir: PathBuf,
}

impl Config {
    /// 每个用例的机会数：首次生成 + `max_retries` 次自动纠错。
    pub fn attempts(&self) -> u32 {
        (self.max_retries + 1).clamp(1, HARD_MAX_ATTEMPTS)
    }
    /// 产物入口文件；direct 模式无文件产物。
    pub fn entry_file(&self) -> &'static str {
        match self.backend {
            Backend::Rust => "src/main.rs",
            Backend::Python => "main.py",
            Backend::Direct => "",
        }
    }
    /// 按 (后端, 模式) 选择当前生效的系统提示词路径；direct 固定用 prompt_direct。
    pub fn system_prompt_path(&self) -> &PathBuf {
        match (self.backend, self.mode) {
            (Backend::Rust, Mode::Single) => &self.prompt_rust_single,
            (Backend::Rust, Mode::Project) => &self.prompt_rust_project,
            (Backend::Python, Mode::Single) => &self.prompt_python_single,
            (Backend::Python, Mode::Project) => &self.prompt_python_project,
            (Backend::Direct, _) => &self.prompt_direct,
        }
    }
    /// 返回掩码后的 API key（仅显示字符数），避免日志泄露密钥。
    pub fn masked_key(&self) -> String {
        if self.api_key.is_empty() {
            "(empty)".to_string()
        } else {
            format!("*** ({} chars)", self.api_key.chars().count())
        }
    }
}

// ---------------------------------------------------------------------------
// raw TOML schema（全部可选，以区分“未设置”）
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default)]
/// 与 config.toml 对应的 raw schema；所有字段可选，以区分“未设置”。
struct FileConfig {
    api: FileApi,
    generation: FileGeneration,
    target: FileTarget,
    prompts: FilePrompts,
    tests: FileTests,
    modules: FileModules,
    symbols: FileSymbols,
}

#[derive(Deserialize, Default)]
#[serde(default)]
/// [symbols] 段：是否启用符号与作用域分析。
struct FileSymbols {
    enabled: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
/// [modules] 段：模块系统开关、core API 摘要路径与搜索路径。
struct FileModules {
    enabled: Option<bool>,
    core_api: Option<String>,
    paths: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
/// [api] 段：端点、密钥、模型、温度、token 上限等。
struct FileApi {
    base_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
    temperature: Option<f64>,
    max_tokens: Option<u32>,
    context_window: Option<u32>,
    thinking: Option<bool>,
    timeout_secs: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
/// [generation] 段：纠错次数与运行超时。
struct FileGeneration {
    max_retries: Option<u32>,
    timeout_secs: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
/// [target] 段：目标后端、模式、工具链路径与编译器路径。
struct FileTarget {
    /// 兼容旧配置：若设置 language 则给出明确迁移提示。
    language: Option<String>,
    backend: Option<String>,
    mode: Option<String>,
    python: Option<String>,
    rustc: Option<String>,
    rust_edition: Option<String>,
    min_project_files: Option<usize>,
    lepus: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
/// [tests] 段：tests 块要求与数量上下界。
struct FileTests {
    required: Option<bool>,
    min_tests: Option<usize>,
    max_tests: Option<usize>,
    embedded: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
/// [prompts] 段：各目标的系统提示词路径与运行时上下文开关。
struct FilePrompts {
    rust_single: Option<String>,
    rust_project: Option<String>,
    python_single: Option<String>,
    python_project: Option<String>,
    direct: Option<String>,
    runtime_context: Option<bool>,
}

// ---------------------------------------------------------------------------
// loading
// ---------------------------------------------------------------------------

/// 构造内置默认配置（优先级最低的一层）。
pub(crate) fn default_config() -> Config {
    Config {
        base_url: "https://api.deepseek.com".to_string(),
        api_key: String::new(),
        model: "deepseek-flash".to_string(),
        temperature: 0.0,
        max_tokens: DEFAULT_MAX_TOKENS,
        context_window: DEFAULT_CONTEXT_WINDOW,
        thinking: true,
        api_timeout_secs: DEFAULT_API_TIMEOUT_SECS,
        max_retries: DEFAULT_MAX_RETRIES,
        run_timeout_secs: DEFAULT_RUN_TIMEOUT_SECS,
        tests_required: true,
        tests_min: 2,
        tests_max: 8,
        tests_embedded: true,
        backend: Backend::Rust,
        mode: Mode::Single,
        python: "python".to_string(),
        rustc: "rustc".to_string(),
        rust_edition: "2021".to_string(),
        min_project_files: 2,
        lepus: String::new(),
        prompt_rust_single: PathBuf::from("prompts/lepus_to_rust.en.md"),
        prompt_rust_project: PathBuf::from("prompts/lepus_to_rust_project.en.md"),
        prompt_python_single: PathBuf::from("prompts/lepus_to_python.en.md"),
        prompt_python_project: PathBuf::from("prompts/lepus_to_python_project.en.md"),
        prompt_direct: PathBuf::from("prompts/lepus_direct.en.md"),
        runtime_context: true,
        modules_enabled: true,
        core_api: PathBuf::from("prompts/core_api.md"),
        module_paths: Vec::new(),
        symbols_enabled: true,
        config_path: None,
        config_dir: project_root(),
    }
}

/// 返回项目根目录：优先取 NL2PY_HOME，否则取编译时清单目录。
pub fn project_root() -> PathBuf {
    if let Ok(p) = std::env::var("NL2PY_HOME") {
        return PathBuf::from(p);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 读取环境变量并过滤掉空串/全空白，返回 None 表示未设置。
fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// 把 1/true/on/yes/enabled 与 0/false/off/no/disabled 解析为布尔值。
/// - s：待解析文本。返回 bool；其他取值返回 Err。
fn parse_bool(s: &str) -> Result<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        // 兼容数字、布尔与开关等多种写法。
        "1" | "true" | "on" | "yes" | "enabled" => Ok(true),
        "0" | "false" | "off" | "no" | "disabled" => Ok(false),
        other => Err(anyhow!("invalid boolean `{other}` (expected on/off or true/false)")),
    }
}

/// 从默认值、环境变量、`config.toml` 和命令行参数解析配置。
/// - flags：命令行参数键值表。返回 Config；读文件/解析 TOML/非法取值时返回 Err。
///
/// 请求路径的每一步都使用 `?` 或 `Option` 处理失败：配置文件缺失时退回默认值，
/// 路径转换与密钥兜底不会越界或 panic，非法枚举、数值与 TOML 语法则逐层返回 Err。
pub fn load(flags: &HashMap<String, String>) -> Result<Config> {
    let mut c = default_config();

    if let Some(v) = env_nonempty("AI_REPLY_BASE_URL") {
        c.base_url = v;
    }
    if let Some(v) = env_nonempty("AI_REPLY_API_KEY") {
        c.api_key = v;
    }
    if let Some(v) = env_nonempty("AI_REPLY_MODEL") {
        c.model = v;
    }
    if let Some(v) = env_nonempty("AI_REPLY_TEMPERATURE") {
        if let Ok(t) = v.parse() {
            c.temperature = t;
        }
    }

    // 配置文件路径：--config > NL2PY_CONFIG > 项目根 config.toml。
    let cfg_path: Option<PathBuf> = flags
        .get("config")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| env_nonempty("NL2PY_CONFIG").map(PathBuf::from))
        .or_else(|| {
            let p = project_root().join("config.toml");
            if p.exists() { Some(p) } else { None }
        });

    if let Some(path) = cfg_path {
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read config file {}", path.display()))?;
        let file: FileConfig = toml::from_str(&text)
            .with_context(|| format!("invalid TOML in {}", path.display()))?;
        c.config_dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
        apply_file_config(&mut c, file)?;
        c.config_path = Some(path);
    }

    apply_flags(&mut c, flags)?;

    let dir = c.config_dir.clone();
    for p in [
        &mut c.prompt_rust_single,
        &mut c.prompt_rust_project,
        &mut c.prompt_python_single,
        &mut c.prompt_python_project,
        &mut c.prompt_direct,
        &mut c.core_api,
    ] {
        if p.is_relative() {
            *p = dir.join(&*p);
        }
    }
    for p in &mut c.module_paths {
        // 相对路径统一相对配置文件目录解析。
        if p.is_relative() {
            *p = dir.join(&*p);
        }
    }

    // 最终兜底：仍无密钥时尝试从 ai-companion 配置继承。
    if c.api_key.trim().is_empty() {
        if let Some(key) = env_nonempty("AI_REPLY_API_KEY") {
            c.api_key = key;
        } else if let Some((_, k, _, _)) = load_ai_companion_config() {
            c.api_key = k;
        }
    }
    Ok(c)
}

/// 把 config.toml 的内容覆盖到配置上（仅覆盖显式设置的字段）。
/// - c：待更新的配置；f：解析后的 raw schema。返回 Err 表示存在非法/废弃字段。
fn apply_file_config(c: &mut Config, f: FileConfig) -> Result<()> {
    let a = f.api;
    if let Some(v) = a.base_url {
        if !v.trim().is_empty() {
            c.base_url = v;
        }
    }
    if let Some(v) = a.api_key {
        if !v.trim().is_empty() {
            c.api_key = v;
        }
    }
    if let Some(v) = a.model {
        if !v.trim().is_empty() {
            c.model = v;
        }
    }
    if let Some(v) = a.temperature {
        c.temperature = v.clamp(0.0, 2.0);
    }
    if let Some(v) = a.max_tokens {
        c.max_tokens = v.min(API_MAX_TOKENS);
    }
    if let Some(v) = a.context_window {
        c.context_window = v.min(API_MAX_CONTEXT);
    }
    if let Some(v) = a.thinking {
        c.thinking = v;
    }
    if let Some(v) = a.timeout_secs {
        c.api_timeout_secs = v.max(1);
    }

    let g = f.generation;
    if let Some(v) = g.max_retries {
        // 总机会数不得超过硬上限。
        if v as u64 + 1 > HARD_MAX_ATTEMPTS as u64 {
            return Err(anyhow!(
                "generation.max_retries = {v} is too large (total chances must be <= {HARD_MAX_ATTEMPTS})"
            ));
        }
        c.max_retries = v;
    }
    if let Some(v) = g.timeout_secs {
        c.run_timeout_secs = v.max(1);
    }

    let ts = f.tests;
    if let Some(v) = ts.required {
        c.tests_required = v;
    }
    if let Some(v) = ts.min_tests {
        c.tests_min = v;
    }
    if let Some(v) = ts.max_tests {
        c.tests_max = v.max(1);
    }
    if let Some(v) = ts.embedded {
        c.tests_embedded = v;
    }

    let t = f.target;
    // 旧字段 language 已废弃，直接给出迁移提示。
    if t.language.is_some() {
        return Err(anyhow!(
            "target.language is obsolete: this build always reads Lepus source. Use target.backend = \"rust\" | \"python\" | \"direct\""
        ));
    }
    if let Some(v) = t.backend {
        if !v.trim().is_empty() {
            c.backend = Backend::parse(&v)?;
        }
    }
    if let Some(v) = t.mode {
        if !v.trim().is_empty() {
            c.mode = Mode::parse(&v)?;
        }
    }
    if let Some(v) = t.python {
        if !v.trim().is_empty() {
            c.python = v;
        }
    }
    if let Some(v) = t.rustc {
        if !v.trim().is_empty() {
            c.rustc = v;
        }
    }
    if let Some(v) = t.rust_edition {
        if !v.trim().is_empty() {
            c.rust_edition = v;
        }
    }
    if let Some(v) = t.min_project_files {
        c.min_project_files = v.max(1);
    }
    if let Some(v) = t.lepus {
        if !v.trim().is_empty() {
            c.lepus = v;
        }
    }

    let p = f.prompts;
    if let Some(v) = p.rust_single {
        c.prompt_rust_single = PathBuf::from(v);
    }
    if let Some(v) = p.rust_project {
        c.prompt_rust_project = PathBuf::from(v);
    }
    if let Some(v) = p.python_single {
        c.prompt_python_single = PathBuf::from(v);
    }
    if let Some(v) = p.python_project {
        c.prompt_python_project = PathBuf::from(v);
    }
    if let Some(v) = p.direct {
        c.prompt_direct = PathBuf::from(v);
    }
    if let Some(v) = p.runtime_context {
        c.runtime_context = v;
    }

    let m = f.modules;
    if let Some(v) = m.enabled {
        c.modules_enabled = v;
    }
    if let Some(v) = m.core_api {
        if !v.trim().is_empty() {
            c.core_api = PathBuf::from(v);
        }
    }
    if let Some(v) = m.paths {
        c.module_paths = v.into_iter().map(PathBuf::from).collect();
    }

    let sy = f.symbols;
    if let Some(v) = sy.enabled {
        c.symbols_enabled = v;
    }
    Ok(())
}

/// 把命令行参数覆盖到配置上（最高优先级）。
/// - c：待更新的配置；flags：参数键值表。返回 Err 表示数值/布尔/枚举非法。
fn apply_flags(c: &mut Config, flags: &HashMap<String, String>) -> Result<()> {
    let get = |k: &str| flags.get(k).map(|s| s.trim()).filter(|s| !s.is_empty());
    if let Some(v) = get("base-url") {
        c.base_url = v.to_string();
    }
    if let Some(v) = get("api-key") {
        c.api_key = v.to_string();
    }
    if let Some(v) = get("model") {
        c.model = v.to_string();
    }
    if let Some(v) = get("temperature") {
        c.temperature = v.parse().map_err(|_| anyhow!("invalid --temperature `{v}`"))?;
    }
    if let Some(v) = get("max-tokens") {
        let n: u32 = v.parse().map_err(|_| anyhow!("invalid --max-tokens `{v}`"))?;
        c.max_tokens = n.min(API_MAX_TOKENS);
    }
    if let Some(v) = get("context-window") {
        let n: u32 = v.parse().map_err(|_| anyhow!("invalid --context-window `{v}`"))?;
        c.context_window = n.min(API_MAX_CONTEXT);
    }
    if let Some(v) = get("thinking") {
        c.thinking = parse_bool(v)?;
    }
    if let Some(v) = get("runtime-context") {
        c.runtime_context = parse_bool(v)?;
    }
    if let Some(v) = get("backend") {
        c.backend = Backend::parse(v)?;
    }
    if let Some(v) = get("mode") {
        c.mode = Mode::parse(v)?;
    }
    if let Some(v) = get("max-retries") {
        let r: u32 = v.parse().map_err(|_| anyhow!("invalid --max-retries `{v}`"))?;
        c.max_retries = r;
    }
    // --max-attempts 是总机会数，换算成重试次数。
    if let Some(v) = get("max-attempts") {
        let a: u32 = v.parse().map_err(|_| anyhow!("invalid --max-attempts `{v}`"))?;
        c.max_retries = a.saturating_sub(1);
    }
    if (c.max_retries as u64 + 1) > HARD_MAX_ATTEMPTS as u64 {
        return Err(anyhow!("too many attempts: 1 + max_retries must be <= {HARD_MAX_ATTEMPTS}"));
    }
    if let Some(v) = get("timeout") {
        c.run_timeout_secs = v.parse().map_err(|_| anyhow!("invalid --timeout `{v}`"))?;
    }
    if let Some(v) = get("python") {
        c.python = v.to_string();
    }
    if let Some(v) = get("rustc") {
        c.rustc = v.to_string();
    }
    if let Some(v) = get("lepus") {
        c.lepus = v.to_string();
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 配置渲染与相邻配置兜底
// ---------------------------------------------------------------------------

/// 有效配置渲染为 TOML（api_key 掩码）。
pub fn render_toml(c: &Config) -> String {
    let mut s = String::new();
    s.push_str("# effective configuration (api_key masked)\n");
    s.push_str(&format!("# config file: {}\n\n", c.config_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "(none, using defaults + env + flags)".to_string())));
    s.push_str("[api]\n");
    s.push_str(&format!("base_url = {:?}\n", c.base_url));
    s.push_str(&format!("api_key = {:?}\n", c.masked_key()));
    s.push_str(&format!("model = {:?}\n", c.model));
    s.push_str(&format!("temperature = {}\n", c.temperature));
    s.push_str(&format!("max_tokens = {}\n", c.max_tokens));
    s.push_str(&format!("context_window = {}\n", c.context_window));
    s.push_str(&format!("thinking = {}\n", c.thinking));
    s.push_str(&format!("timeout_secs = {}\n\n", c.api_timeout_secs));
    s.push_str("[generation]\n");
    s.push_str(&format!("max_retries = {}   # total chances per case = 1 + max_retries = {}\n", c.max_retries, c.attempts()));
    s.push_str(&format!("timeout_secs = {}\n\n", c.run_timeout_secs));
    s.push_str("[tests]\n");
    s.push_str(&format!("required = {}   # rust/python replies must include a ```tests block\n", c.tests_required));
    s.push_str(&format!("min_tests = {}\n", c.tests_min));
    s.push_str(&format!("max_tests = {}\n", c.tests_max));
    s.push_str(&format!("embedded = {}   # program must support `--self-test`\n\n", c.tests_embedded));
    s.push_str("[target]\n");
    s.push_str(&format!("backend = {:?}\n", c.backend.name()));
    s.push_str(&format!("mode = {:?}\n", c.mode.name()));
    s.push_str(&format!("python = {:?}\n", c.python));
    s.push_str(&format!("rustc = {:?}\n", c.rustc));
    s.push_str(&format!("rust_edition = {:?}\n", c.rust_edition));
    s.push_str(&format!("min_project_files = {}\n", c.min_project_files));
    s.push_str(&format!("lepus = {:?}   # real Lepus compiler; direct mode runs it, other modes send its output to AI\n\n", c.lepus));
    s.push_str("[prompts]\n");
    s.push_str(&format!("rust_single = {:?}\n", c.prompt_rust_single.display().to_string()));
    s.push_str(&format!("rust_project = {:?}\n", c.prompt_rust_project.display().to_string()));
    s.push_str(&format!("python_single = {:?}\n", c.prompt_python_single.display().to_string()));
    s.push_str(&format!("python_project = {:?}\n", c.prompt_python_project.display().to_string()));
    s.push_str(&format!("direct = {:?}\n", c.prompt_direct.display().to_string()));
    s.push_str(&format!("runtime_context = {}   # inject live time/OS/toolchain/stdout-encoding facts + UTF-8 hard rule\n\n", c.runtime_context));
    s.push_str("[modules]\n");
    s.push_str(&format!("enabled = {}   # core in stable zone, imports in unstable zone\n", c.modules_enabled));
    s.push_str(&format!("core_api = {:?}\n", c.core_api.display().to_string()));
    let paths: Vec<String> = c.module_paths.iter().map(|p| p.display().to_string()).collect();
    s.push_str(&format!("paths = {:?}\n\n", paths));
    s.push_str("[symbols]\n");
    s.push_str(&format!("enabled = {}   # name binding + scope resolution (no types); inject binding table into prompt\n\n", c.symbols_enabled));
    s.push_str(&format!("# active system prompt: {}\n", c.system_prompt_path().display()));
    s
}

// ---------------------------------------------------------------------------
// ai-companion fallback
// ---------------------------------------------------------------------------

/// 尝试从相邻的 ai-companion/cli/config.toml 继承 API 配置。
/// 返回 (base_url, api_key, model, temperature)；找不到返回 None。
fn load_ai_companion_config() -> Option<(String, String, String, f64)> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    candidates.push(project_root().join("..").join("ai-companion").join("cli").join("config.toml"));
    candidates.push(PathBuf::from("../ai-companion/cli/config.toml"));
    for p in candidates {
        if let Ok(text) = std::fs::read_to_string(&p) {
            if let Some((base, key, model, temp)) = parse_api_section(&text) {
                return Some((base, key, model, temp));
            }
        }
    }
    None
}

/// 从 TOML 文本中手工提取 [api] 段（无需 toml 依赖的轻量兜底）。
/// - text：配置文件全文。返回四元组；缺少 base_url 或 key 时返回 None。
fn parse_api_section(text: &str) -> Option<(String, String, String, f64)> {
    let mut in_api = false;
    let mut base = None;
    let mut key = None;
    let mut model = None;
    let mut temp = None;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_api = l == "[api]";
            continue;
        }
        if !in_api || l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let k = k.trim();
            let v = v.split('#').next().unwrap_or("").trim().trim_matches('"').to_string();
            match k {
                "base_url" => base = Some(v),
                "api_key" => key = Some(v),
                "model" => model = Some(v),
                "temperature" => temp = v.parse().ok(),
                _ => {}
            }
        }
    }
    match (base, key) {
        (Some(b), Some(k)) if !k.is_empty() && !b.is_empty() => {
            Some((b, k, model.unwrap_or_else(|| "deepseek-flash".to_string()), temp.unwrap_or(0.0)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试：布尔值与后端/模式枚举的别名解析。
    #[test]
    fn bool_and_enum_parsing() {
        assert!(parse_bool("on").unwrap());
        assert!(!parse_bool("OFF").unwrap());
        assert_eq!(Backend::parse("rs").unwrap(), Backend::Rust);
        assert_eq!(Backend::parse("py").unwrap(), Backend::Python);
        assert_eq!(Backend::parse("stdout").unwrap(), Backend::Direct);
        assert!(Backend::parse("go").is_err());
        assert_eq!(Mode::parse("multi-file").unwrap(), Mode::Project);
    }

    /// 测试：文件配置覆盖默认值，机会数计算正确。
    #[test]
    fn file_config_overrides_and_attempts() {
        let mut c = default_config();
        let f: FileConfig = toml::from_str(
            r#"
            [api]
            model = "m1"
            max_tokens = 512
            context_window = 2048
            thinking = false
            [generation]
            max_retries = 2
            [target]
            backend = "python"
            mode = "project"
            "#,
        )
        .unwrap();
        apply_file_config(&mut c, f).unwrap();
        assert_eq!(c.model, "m1");
        assert_eq!(c.max_tokens, 512);
        assert_eq!(c.context_window, 2048);
        assert!(!c.thinking);
        assert_eq!(c.attempts(), 3);
        assert_eq!(c.backend, Backend::Python);
        assert_eq!(c.mode, Mode::Project);
        assert_eq!(c.entry_file(), "main.py");
    }

    /// 测试：编译器路径可从文件与命令行设置。
    #[test]
    fn lepus_compiler_path_config() {
        let mut c = default_config();
        let f: FileConfig = toml::from_str("[target]\nlepus = \"C:/tools/lepus.exe\"\n").unwrap();
        apply_file_config(&mut c, f).unwrap();
        assert_eq!(c.lepus, "C:/tools/lepus.exe");

        let mut flags = std::collections::HashMap::new();
        flags.insert("lepus".to_string(), "/usr/bin/lepus".to_string());
        apply_flags(&mut c, &flags).unwrap();
        assert_eq!(c.lepus, "/usr/bin/lepus");

        let rendered = render_toml(&c);
        assert!(rendered.contains("lepus ="));
    }

    /// 测试：token 上限被夹到模型允许的最大值。
    #[test]
    fn token_limits_are_clamped_to_deepseek_max() {
        let mut c = default_config();
        let f: FileConfig = toml::from_str(
            "[api]\nmax_tokens = 99999999\ncontext_window = 99999999\n",
        ).unwrap();
        apply_file_config(&mut c, f).unwrap();
        assert_eq!(c.max_tokens, API_MAX_TOKENS);
        assert_eq!(c.context_window, API_MAX_CONTEXT);
        assert_eq!(default_config().max_tokens, 393_216);
    }

    /// 测试：废弃的 target.language 字段会被拒绝。
    #[test]
    fn obsolete_language_field_is_rejected() {
        let mut c = default_config();
        let f: FileConfig = toml::from_str("[target]\nlanguage = \"python\"\n").unwrap();
        assert!(apply_file_config(&mut c, f).is_err());
    }
}

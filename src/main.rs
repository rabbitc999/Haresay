//! Haresay — 翻译器实验台：
//!   Lepus 源码 ->（前端词法/文法检查）-> Token 流 -> AI -> 目标后端（Rust / Python）
//!     -> 编译/运行/比对 -> 失败时把真实诊断反馈给 AI 自动纠错。
//!   真实 Lepus 编译器（[target].lepus）提供权威输出：direct 后端直接用它，
//!   其他后端把它的 stdout 作为参考段发给 AI。
//!
//! 前端只检测文法是否正确（见 lepus_frontend.rs）；语义、代码生成交给 AI。
//! 目标后端由 config.toml 的 [target] backend 决定，可用 --backend 覆盖。

mod client;
mod config;
mod extract;
mod lepus_compiler;
mod lepus_context;
mod lepus_frontend;
mod lepus_symbols;
mod lepus_modules;
mod prompt;
mod runner;

use anyhow::{anyhow, bail, Context, Result};
use client::{ChatOutcome, Client, Message};
use config::{Backend, Config, Mode};
use lepus_frontend::Diagnostic;
use runner::{BuildOutcome, RunOutcome};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const CASES_JSON: &str = include_str!("../tests/cases.json");

// ---------------------------------------------------------------------------
// 参数解析
// ---------------------------------------------------------------------------

/// 解析后的命令行参数：带值选项、布尔开关与位置参数。
struct Args {
    /// `--key=value` / `--key value` / `-o` 形式的带值选项。
    flags: HashMap<String, String>,
    /// `--bare`、`--help`、`--show-reasoning` 等无值开关。
    bools: HashSet<String>,
    /// 未归入任何选项的位置参数。
    positional: Vec<String>,
}

impl Args {
    /// 解析 argv：支持 -o/-h、`--key=value`、`--key value`、布尔开关与位置参数。
    /// 所有下标访问均通过 `get` 完成，缺参时只记录空值而不 panic。
    fn parse(raw: &[String]) -> Self {
        let mut flags = HashMap::new();
        let mut bools = HashSet::new();
        let mut positional = Vec::new();
        let mut i = 0;
        while let Some(a) = raw.get(i) {
            if a == "-o" {
                if let Some(next) = raw.get(i + 1) {
                    flags.insert("o".to_string(), next.clone());
                    i += 1;
                }
            } else if a == "-h" {
                bools.insert("help".to_string());
            } else if let Some(rest) = a.strip_prefix("--") {
                if let Some((k, v)) = rest.split_once('=') {
                    flags.insert(k.to_string(), v.to_string());
                } else if matches!(rest, "bare" | "help" | "show-reasoning") {
                    bools.insert(rest.to_string());
                } else if let Some(next) = raw.get(i + 1) {
                    if !next.starts_with("--") {
                        flags.insert(rest.to_string(), next.clone());
                        i += 1;
                    } else {
                        flags.insert(rest.to_string(), String::new());
                    }
                } else {
                    flags.insert(rest.to_string(), String::new());
                }
            } else {
                positional.push(a.clone());
            }
            i += 1;
        }
        Self { flags, bools, positional }
    }
    /// 判断是否设置了某个布尔开关。
    fn has(&self, name: &str) -> bool {
        self.bools.contains(name)
    }
}

// ---------------------------------------------------------------------------
// 数据模型
// ---------------------------------------------------------------------------

/// 一个评测用例：id、Lepus 源码、标准输入与期望输出。
#[derive(Deserialize, Clone)]
struct Case {
    /// 用例唯一标识，用于 `--only` 筛选与产物目录命名。
    id: String,
    /// Lepus 源程序（不再接受自然语言需求）。
    source: String,
    /// 运行程序时喂给标准输入的文本，缺省为空串。
    #[serde(default)]
    stdin: String,
    /// 标准输出比对使用的期望结果。
    expected_stdout: String,
}

/// 从内嵌的 tests/cases.json 载入全部用例；JSON 非法时返回带上下文的 Err。
fn load_cases() -> Result<Vec<Case>> {
    serde_json::from_str(CASES_JSON).context("tests/cases.json must be valid")
}

/// 按逗号分隔的 id 列表筛选用例；only 为 None 时返回全部。
fn select_cases(all: &[Case], only: Option<&str>) -> Vec<Case> {
    match only {
        None => all.to_vec(),
        Some(list) => {
            let wanted: HashSet<&str> = list.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            all.iter().filter(|c| wanted.contains(c.id.as_str())).cloned().collect()
        }
    }
}

/// 单次尝试记录：状态、耗时、token、测试统计等（写入 summary.json）。
#[derive(Serialize, Deserialize, Clone, Default)]
struct AttemptRecord {
    attempt: u32,
    status: String,
    pass: bool,
    reason: String,
    latency_ms: u64,
    prompt_tokens: u64,
    completion_tokens: u64,
    finish_reason: Option<String>,
    response_chars: usize,
    reasoning_chars: usize,
    context_trimmed: bool,
    has_tests_block: bool,
    tests_total: usize,
    tests_passed: usize,
    self_test_pass: Option<bool>,
}

/// 单条 AI 生成测试的运行结果。
#[derive(Serialize, Deserialize, Clone, Default)]
struct TestOutcome {
    name: String,
    stdin: String,
    expected_stdout: String,
    actual_stdout: String,
    exit_code: Option<i32>,
    timed_out: bool,
    pass: bool,
    reason: String,
}

/// 一个用例的完整评测结果，可序列化为 summary.json。
#[derive(Serialize, Deserialize, Clone, Default)]
struct CaseResult {
    id: String,
    source: String,
    frontend_error: String,
    stdin: String,
    expected_stdout: String,
    actual_stdout: String,
    stderr: String,
    compile_log: String,
    files: Vec<String>,
    pass: bool,
    status: String,
    reason: String,
    model: String,
    mode: String,
    backend: String,
    backend_mode: String,
    temperature: Option<f64>,
    thinking: Option<bool>,
    max_tokens: u32,
    context_window: u32,
    attempts: u32,
    max_attempts: u32,
    first_attempt_pass: bool,
    repair_exhausted: bool,
    context_trimmed: bool,
    script_exit_code: Option<i32>,
    timed_out: bool,
    has_tests_block: bool,
    tests_total: usize,
    tests_passed: usize,
    self_test_pass: Option<bool>,
    tests: Vec<TestOutcome>,
    total_latency_ms: u64,
    total_prompt_tokens: u64,
    total_completion_tokens: u64,
    attempt_log: Vec<AttemptRecord>,
    timestamp: String,
}

/// 一次回复的校验结果：构建、运行、测试与失败原因。
#[derive(Clone, Default)]
struct Evaluation {
    pass: bool,
    status: String,
    reason: String,
    build: BuildOutcome,
    main_run: RunOutcome,
    self_test_pass: Option<bool>,
    self_test_run: RunOutcome,
    tests: Vec<TestOutcome>,
    files: Vec<String>,
    has_tests_block: bool,
}

impl Evaluation {
    /// 返回通过的 AI 生成测试数量。
    fn tests_passed(&self) -> usize {
        self.tests.iter().filter(|t| t.pass).count()
    }
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

/// 依配置构造 OpenAI 兼容客户端。
fn make_client(cfg: &Config) -> Result<Client> {
    Client::new(
        &cfg.base_url,
        &cfg.api_key,
        &cfg.model,
        cfg.temperature as f32,
        cfg.max_tokens,
        cfg.thinking,
        cfg.api_timeout_secs,
    )
}

/// 返回 `backend/mode` 的短描述，用于日志。
fn target_desc(cfg: &Config) -> String {
    format!("{}/{}", cfg.backend.name(), cfg.mode.name())
}

/// 返回项目根目录（委托给 config 模块）。
fn project_root() -> PathBuf {
    config::project_root()
}

/// 当前 Unix 时间戳（秒），获取失败时返回 0。
fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 当前 Unix 时间戳（毫秒），获取失败时返回 0。
fn now_millis() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// 按字符截断字符串，超长时追加 `...[truncated]`。
fn truncate(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push_str("...[truncated]");
    }
    out
}

/// 把 AI 的思维链（reasoning_content）写入 attempt 目录，供事后查阅。
/// 无内容时返回 false，且不留空文件，避免污染产物目录。
fn save_reasoning(adir: &Path, reasoning: &str) -> bool {
    if reasoning.trim().is_empty() {
        return false;
    }
    let _ = std::fs::write(adir.join("reasoning.txt"), reasoning);
    true
}

/// 在命令行展示思维链。full=false 时只显示前若干行预览，并提示完整文件位置。
fn print_reasoning(reasoning: &str, full: bool, path: &Path) {
    if reasoning.trim().is_empty() {
        return;
    }
    let count = reasoning.chars().count();
    println!("  --- AI thinking ({count} chars) ---");
    let lines: Vec<&str> = reasoning.lines().collect();
    if full {
        for line in &lines {
            println!("  | {}", truncate(line, 300));
        }
    } else {
        for line in lines.iter().take(12) {
            println!("  | {}", truncate(line, 300));
        }
        if lines.len() > 12 {
            println!("  | ... ({} more lines)", lines.len() - 12);
        }
        println!("  full chain-of-thought saved to: {}", path.display());
    }
    println!("  --- /AI thinking ---");
}

/// 把前端诊断拼成编译器风格的错误说明。
fn frontend_error_message(diags: &[Diagnostic]) -> String {
    let mut s = String::new();
    s.push_str("Lepus 前端文法检查未通过，未向 AI 发起请求：\n");
    for d in diags {
        s.push_str(&format!("  {}\n", d.render()));
    }
    s
}

/// 先跑前端：文法错误直接返回诊断；通过则返回发给 AI 的用户消息。
///
/// 用户消息 = 源码 + Token 流 + import 的模块源码 + 打开的符号清单（不稳定区）。
/// core 模块摘要在 prompt.rs 的稳定区注入，不在这里。
///
/// 整个请求准备过程不依赖下标访问或 panic：前端诊断以 Err 返回，
/// 模块缺失只在不稳定区留下提示段落，不会中断主流程。
fn prepare_request(lepus_source: &str, cfg: &Config) -> Result<String, Vec<Diagnostic>> {
    let out = lepus_frontend::analyze_with_symbols(lepus_source, cfg.symbols_enabled)?;
    let mut request = lepus_frontend::build_request(lepus_source, &out);
    if cfg.modules_enabled {
        let module_section = build_module_section(lepus_source, cfg);
        if !module_section.is_empty() {
            request.push_str(&module_section);
        }
    }
    Ok(request)
}

/// 拼接 import 模块源码 + 可见符号清单（不稳定区）。
fn build_module_section(lepus_source: &str, cfg: &Config) -> String {
    let imports = lepus_modules::parse_imports(lepus_source);
    if imports.is_empty() {
        return String::new();
    }
    let mut s = String::new();
    s.push_str("## 三、导入的模块与可见符号\n\n");
    let mut loaded = 0;
    for name in &imports {
        let mut found = None;
        if let Some(path) = lepus_modules::locate_module(name, &cfg.module_paths) {
            found = Some(lepus_modules::load_module(name, &path));
        }
        match found {
            Some(m) => {
                s.push_str(&format!("### 模块 `{}`（来源：{}）\n\n", m.name,
                    m.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "内嵌".into())));
                s.push_str("可见符号（可用 `");
                s.push_str(&m.name);
                s.push_str("::符号` 限定访问）：");
                if m.symbols.is_empty() {
                    s.push_str("（无公开顶层符号）");
                } else {
                    s.push_str(&m.symbols.join(", "));
                }
                s.push_str("\n\n模块源码：\n```lep\n");
                s.push_str(m.source.trim_end());
                s.push_str("\n```\n\n");
                loaded += 1;
            }
            None => {
                s.push_str(&format!("### 模块 `{}`（未找到源码，仅按符号引用处理）\n\n", name));
            }
        }
    }
    if loaded == 0 && imports.len() == 1 {
        // 只有一个未找到的模块时，仍保留段落提示 AI。
    }
    s
}

/// 跑真实 Lepus 编译器，把它的输出作为参考段追加到发给 AI 的请求。
/// 未配置编译器时不阻塞翻译（仅 direct 后端强制要求编译器）。
async fn append_compiler_reference(
    cfg: &Config,
    source: &str,
    stdin: &str,
    dir: &Path,
    request: &mut String,
) {
    if !lepus_compiler::is_configured(cfg) {
        return;
    }
    let run = lepus_compiler::run(cfg, source, stdin, dir).await;
    if run.error.is_none() {
        request.push_str(&lepus_compiler::reference_section(&run, cfg));
    }
}

/// direct 后端：不调用 AI，直接运行 Lepus 编译器并输出其结果。
async fn cmd_run_direct(cfg: &Config, source: &str, case: &Case, dir: &Path) -> Result<()> {
    if !lepus_compiler::is_configured(cfg) {
        bail!(
            "direct backend needs a real Lepus compiler: set [target].lepus in config.toml or pass --lepus <path>"
        );
    }
    let cdir = dir.join("compiler");
    let run = lepus_compiler::run(cfg, source, &case.stdin, &cdir).await;
    let _ = std::fs::write(dir.join("compiler_stdout.txt"), &run.stdout);
    let _ = std::fs::write(dir.join("compiler_stderr.txt"), &run.stderr);
    let adir = dir.join("attempt_1");
    let _ = std::fs::create_dir_all(&adir);
    let _ = std::fs::write(adir.join("stdout.txt"), &run.stdout);
    let _ = std::fs::write(adir.join("stderr.txt"), &run.stderr);

    println!();
    println!("--- Lepus compiler output (direct) ---");
    if let Some(e) = &run.error {
        eprintln!("error: {e}");
        bail!("compiler invocation failed: {e}");
    }
    println!("  exit code: {:?}", run.exit_code);
    if run.timed_out {
        println!("  TIMED OUT");
    }
    if !run.stderr.trim().is_empty() {
        println!("  stderr:");
        for line in run.stderr.trim_end().lines().take(40) {
            println!("    {line}");
        }
    }
    println!("  stdout:");
    for line in run.stdout.trim_end().lines().take(80) {
        println!("    {line}");
    }

    let expected = if case.expected_stdout.is_empty() {
        None
    } else {
        Some(case.expected_stdout.as_str())
    };
    let (pass, status, reason) = judge_main_run(&run, expected);
    if pass {
        println!(
            "  result: OK — compiler output{}",
            if expected.is_some() { " matches expected" } else { "" }
        );
        Ok(())
    } else {
        println!("  result: FAILED ({status}) — {reason}");
        std::process::exit(2);
    }
}

/// direct 后端的批量用例：跑编译器，直接构造 CaseResult（无 AI、无纠错）。
async fn run_case_compiler(
    cfg: &Config,
    case: &Case,
    out_dir: &Path,
    model_label: &str,
    total_attempts: u32,
) -> Result<CaseResult> {
    let _ = std::fs::create_dir_all(out_dir);
    if !lepus_compiler::is_configured(cfg) {
        let reason = "direct backend requires a configured Lepus compiler ([target].lepus / --lepus)".to_string();
        return Ok(CaseResult {
            id: case.id.clone(),
            source: case.source.clone(),
            status: "compiler_unconfigured".into(),
            reason: reason.clone(),
            model: model_label.to_string(),
            backend: cfg.backend.name().to_string(),
            backend_mode: cfg.mode.name().to_string(),
            max_attempts: total_attempts,
            attempt_log: vec![AttemptRecord {
                status: "compiler_unconfigured".into(),
                reason,
                ..Default::default()
            }],
            timestamp: now_unix().to_string(),
            ..Default::default()
        });
    }
    let cdir = out_dir.join("compiler");
    let run = lepus_compiler::run(cfg, &case.source, &case.stdin, &cdir).await;
    let adir = out_dir.join("attempt_1");
    let _ = std::fs::create_dir_all(&adir);
    let _ = std::fs::write(adir.join("stdout.txt"), &run.stdout);
    let _ = std::fs::write(adir.join("stderr.txt"), &run.stderr);
    let _ = std::fs::write(out_dir.join("compiler_stdout.txt"), &run.stdout);

    let (pass, status, reason) = if let Some(e) = &run.error {
        (false, "compiler_error".to_string(), e.clone())
    } else {
        judge_main_run(&run, Some(&case.expected_stdout))
    };
    Ok(CaseResult {
        id: case.id.clone(),
        source: case.source.clone(),
        stdin: case.stdin.clone(),
        expected_stdout: case.expected_stdout.clone(),
        actual_stdout: runner::normalize_output(&run.stdout),
        stderr: run.stderr.trim_end().to_string(),
        pass,
        status: status.clone(),
        reason,
        model: model_label.to_string(),
        mode: "compiler".into(),
        backend: cfg.backend.name().to_string(),
        backend_mode: cfg.mode.name().to_string(),
        attempts: 1,
        max_attempts: total_attempts,
        first_attempt_pass: pass,
        script_exit_code: run.exit_code,
        timed_out: run.timed_out,
        attempt_log: vec![AttemptRecord { attempt: 1, status, pass, ..Default::default() }],
        timestamp: now_unix().to_string(),
        ..Default::default()
    })
}

// ---------------------------------------------------------------------------
// 校验流水线
// ---------------------------------------------------------------------------

/// 判定运行结果：依次检查错误、超时、退出码、期望输出。
/// - r：运行结果；expected：期望 stdout（None 表示不比对）。
/// 返回 (是否通过, 状态串, 原因串)。
fn judge_main_run(r: &RunOutcome, expected: Option<&str>) -> (bool, String, String) {
    if let Some(err) = &r.error {
        return (false, "exec_error".into(), err.clone());
    }
    if r.timed_out {
        return (false, "timeout".into(), "program did not finish within the time limit".into());
    }
    if r.exit_code != Some(0) {
        return (
            false,
            "runtime_error".into(),
            format!("program exited with code {:?}: {}", r.exit_code, truncate(r.stderr.trim(), 400)),
        );
    }
    if let Some(expected) = expected {
        if !runner::outputs_match(&r.stdout, expected) {
            return (
                false,
                "logic_error".into(),
                format!(
                    "stdout mismatch: expected {:?}, got {:?}",
                    runner::normalize_output(expected),
                    truncate(&runner::normalize_output(&r.stdout), 300)
                ),
            );
        }
    }
    (true, "pass".into(), String::new())
}

/// direct 后端：把 AI 回复里的 stdout 当作运行结果，与期望输出比对。
async fn evaluate_direct(
    cfg: &Config,
    raw: &str,
    adir: &Path,
    expected: Option<&str>,
) -> Evaluation {
    let mut ev = Evaluation::default();
    let out = match extract::extract_direct(raw) {
        Ok(o) => o,
        Err((status, reason)) => {
            ev.status = status;
            ev.reason = reason;
            return ev;
        }
    };
    let _ = std::fs::write(adir.join("stdout.txt"), &out.stdout);
    ev.main_run = RunOutcome {
        exit_code: Some(0),
        stdout: out.stdout.clone(),
        ..Default::default()
    };
    let (pass, status, reason) = judge_main_run(&ev.main_run, expected);
    ev.pass = pass;
    ev.status = status;
    ev.reason = reason;
    let _ = cfg;
    ev
}

/// 代码后端（rust/python）：提取 -> 构建 -> 内嵌 self-test -> AI tests -> 主运行/比对。
/// - cfg：配置；raw：AI 回复；adir：本轮产物目录；
/// - expected：期望 stdout；oracle_stdin：主运行的标准输入。返回 Evaluation。
///
/// 校验链的每一步都把失败写进 Evaluation.status/reason，不向上抛异常；
/// 子进程由 runner 统一捕获并带超时保护，畸形回复由 extract 返回结构化错误。
async fn evaluate_code(
    cfg: &Config,
    raw: &str,
    adir: &Path,
    expected: Option<&str>,
    oracle_stdin: &str,
) -> Evaluation {
    let mut ev = Evaluation::default();
    let prog = match extract::extract_program(
        raw,
        cfg.backend,
        cfg.mode,
        cfg.min_project_files,
        cfg.tests_required,
        cfg.tests_min,
        cfg.tests_max,
    ) {
        Err((status, reason)) => {
            ev.status = status;
            ev.reason = reason;
            return ev;
        }
        Ok(p) => p,
    };
    ev.has_tests_block = prog.has_tests_block;
    let _ = std::fs::write(adir.join("tests.json"), serde_json::to_string_pretty(&prog.tests).unwrap_or_default());

    let build = runner::build_project(cfg, &prog.files, adir).await;
    ev.files = build.files.clone();
    if let Some(err) = &build.error {
        ev.status = "exec_error".into();
        ev.reason = err.clone();
        ev.build = build;
        return ev;
    }
    if !build.ok {
        ev.status = "compile_error".into();
        ev.reason = format!("build failed: {}", truncate(build.log.trim(), 500));
        ev.build = build;
        return ev;
    }
    ev.build = build;

    if cfg.tests_embedded {
        let r = runner::run_built(cfg, adir, &["--self-test"], "").await;
        let ok = r.error.is_none() && !r.timed_out && r.exit_code == Some(0);
        ev.self_test_pass = Some(ok);
        let _ = std::fs::write(adir.join("selftest_stdout.txt"), &r.stdout);
        let _ = std::fs::write(adir.join("selftest_stderr.txt"), &r.stderr);
        if !ok {
            ev.status = "self_test_failure".into();
            ev.reason = if let Some(e) = &r.error {
                e.clone()
            } else if r.timed_out {
                "running the program with `--self-test` did not finish within the time limit".into()
            } else {
                format!(
                    "running the program with `--self-test` exited with code {:?}: {}",
                    r.exit_code,
                    truncate(r.stderr.trim(), 400)
                )
            };
            ev.self_test_run = r;
            return ev;
        }
        ev.self_test_run = r;
    }

    for t in &prog.tests {
        let run = runner::run_built(cfg, adir, &[], &t.stdin).await;
        let mut pass = false;
        let mut reason = String::new();
        if let Some(e) = &run.error {
            reason = format!("could not run: {e}");
        } else if run.timed_out {
            reason = "timed out".into();
        } else if run.exit_code != Some(0) {
            reason = format!("exit code {:?}: {}", run.exit_code, truncate(run.stderr.trim(), 300));
        } else if !runner::outputs_match(&run.stdout, &t.expected_stdout) {
            reason = format!(
                "expected stdout {:?}, got {:?}",
                runner::normalize_output(&t.expected_stdout),
                truncate(&runner::normalize_output(&run.stdout), 300)
            );
        } else {
            pass = true;
        }
        ev.tests.push(TestOutcome {
            name: t.name.clone(),
            stdin: t.stdin.clone(),
            expected_stdout: t.expected_stdout.clone(),
            actual_stdout: runner::normalize_output(&run.stdout),
            exit_code: run.exit_code,
            timed_out: run.timed_out,
            pass,
            reason,
        });
    }
    let _ = std::fs::write(adir.join("tests_report.json"), serde_json::to_string_pretty(&ev.tests).unwrap_or_default());
    if ev.tests.iter().any(|t| !t.pass) {
        let failed: Vec<&TestOutcome> = ev.tests.iter().filter(|t| !t.pass).collect();
        let passed = ev.tests_passed();
        ev.status = "test_failure".into();
        ev.reason = format!(
            "{}/{} AI-generated test(s) failed: {}",
            ev.tests.len() - passed,
            ev.tests.len(),
            failed.iter().take(2).map(|t| format!("`{}` ({})", t.name, truncate(&t.reason, 160))).collect::<Vec<_>>().join("; ")
        );
        return ev;
    }

    let main_run = runner::run_built(cfg, adir, &[], oracle_stdin).await;
    let _ = std::fs::write(adir.join("stdout.txt"), &main_run.stdout);
    let _ = std::fs::write(adir.join("stderr.txt"), &main_run.stderr);
    let (pass, status, reason) = judge_main_run(&main_run, expected);
    ev.main_run = main_run;
    ev.pass = pass;
    ev.status = status;
    ev.reason = reason;
    ev
}

/// 按后端分派：direct 走 evaluate_direct，其余走 evaluate_code。
async fn evaluate(cfg: &Config, raw: &str, adir: &Path, expected: Option<&str>, oracle_stdin: &str) -> Evaluation {
    if cfg.backend == Backend::Direct {
        evaluate_direct(cfg, raw, adir, expected).await
    } else {
        evaluate_code(cfg, raw, adir, expected, oracle_stdin).await
    }
}

/// 失败反馈：上一轮回复 + 真实诊断；绝不泄露 benchmark 的隐藏期望输出。
fn build_feedback(
    cfg: &Config,
    case: &Case,
    attempt: u32,
    total_attempts: u32,
    raw_prev: &str,
    ev: &Evaluation,
) -> String {
    let mut s = String::new();
    s.push_str("Your reply did not pass verification.\n\nWhat happened:\n");
    match ev.status.as_str() {
        "no_code" => {
            s.push_str(&format!("- {}\n", ev.reason));
            s.push_str("- Follow the output contract in the system message exactly.\n");
        }
        "structure_error" => {
            s.push_str(&format!("- {}\n", ev.reason));
            s.push_str("- Follow the project layout and output contract in the system message exactly.\n");
        }
        "tests_error" => {
            s.push_str(&format!("- {}\n", ev.reason));
            if cfg.backend != Backend::Direct {
                s.push_str(&format!(
                    "- Add exactly one ```tests block holding a JSON array of {} to {} objects, each like {{\"name\": \"example\", \"stdin\": \"3 4\\n\", \"expected_stdout\": \"7\"}}. `stdin` may be \"\" for programs that read no input.\n",
                    cfg.tests_min, cfg.tests_max
                ));
            }
        }
        "compile_error" => {
            s.push_str("- The program failed to compile.\n- compiler output:\n```\n");
            s.push_str(truncate(ev.build.log.trim(), 1800).as_str());
            s.push_str("\n```\n");
        }
        "self_test_failure" => {
            s.push_str(&format!("- {}\n", ev.reason));
            if !ev.self_test_run.stderr.trim().is_empty() {
                s.push_str("- stderr of `--self-test`:\n```\n");
                s.push_str(truncate(ev.self_test_run.stderr.trim(), 1200).as_str());
                s.push_str("\n```\n");
            }
            if !ev.self_test_run.stdout.trim().is_empty() {
                s.push_str("- stdout of `--self-test`:\n```\n");
                s.push_str(truncate(ev.self_test_run.stdout.trim(), 600).as_str());
                s.push_str("\n```\n");
            }
            s.push_str("- The program must embed test cases and run them when invoked with `--self-test`: print a short summary line and exit 0 when all pass, non-zero otherwise. In `--self-test` mode do not read stdin.\n");
        }
        "test_failure" => {
            s.push_str("- The program failed one or more of the test cases from its own ```tests block:\n");
            for t in ev.tests.iter().filter(|t| !t.pass).take(3) {
                s.push_str(&format!("  - test `{}`: stdin = {:?}, expected_stdout = {:?}, got stdout = {:?}", t.name, truncate(&t.stdin, 160), truncate(&t.expected_stdout, 200), truncate(&t.actual_stdout, 200)));
                if !t.reason.is_empty() {
                    s.push_str(&format!(" ({})", t.reason));
                }
                s.push('\n');
            }
            s.push_str("- Either fix the program or correct the test expectation so that the program and all its test cases agree with the original Lepus source.\n");
        }
        "timeout" => {
            s.push_str("- The program did not finish within the time limit (possible infinite loop).\n");
        }
        "runtime_error" | "exec_error" => {
            s.push_str(&format!(
                "- The program failed at run time (exit code {}).\n",
                ev.main_run.exit_code.map(|c| c.to_string()).unwrap_or_else(|| "none".to_string())
            ));
            if !ev.main_run.stderr.trim().is_empty() {
                s.push_str("- stderr:\n```\n");
                s.push_str(truncate(ev.main_run.stderr.trim(), 1500).as_str());
                s.push_str("\n```\n");
            }
        }
        "no_result" => {
            s.push_str("- No output was found in the reply.\n");
            s.push_str("- Reply with the exact stdout the Lepus program would print, in a ```text block.\n");
        }
        _ => {
            s.push_str("- The reply ran/compared normally but its output does not correctly implement the original Lepus program.\n");
            s.push_str("- Output it produced:\n```\n");
            s.push_str(truncate(ev.main_run.stdout.trim_end(), 1200).as_str());
            s.push_str("\n```\n");
            s.push_str("- Re-read the Lepus source and its token stream, then re-derive the exact result. Print only what the program prints, with nothing extra.\n");
        }
    }
    s.push_str("\nOriginal Lepus source:\n");
    s.push_str(&case.source);
    if !case.stdin.is_empty() {
        s.push_str("\n(The program is run once per test with that test's `stdin` fed to standard input, followed by EOF.)");
    }
    s.push_str("\n\nPrevious reply:\n");
    s.push_str(truncate(raw_prev.trim(), 7000).as_str());
    s.push_str("\n\n");

    match cfg.backend {
        Backend::Direct => {
            s.push_str("Remember: reply with ONLY the exact stdout the Lepus program prints, inside a single ```text block.\n");
        }
        Backend::Rust | Backend::Python => {
            match cfg.mode {
                Mode::Project => s.push_str(&format!(
                    "Remember: reply only with fenced code blocks — one per source file, each tagged with its relative path (for example ```{} {}) with at least {} files — followed by exactly one ```tests block. {} must be the entry point.\n",
                    cfg.backend.output_name(), cfg.entry_file(), cfg.min_project_files, cfg.entry_file()
                )),
                Mode::Single => s.push_str(&format!(
                    "Remember: reply with one ```{} code block followed by exactly one ```tests block, and nothing else.\n",
                    cfg.backend.output_name()
                )),
            }
            if cfg.tests_embedded {
                s.push_str("The program must keep its embedded self-tests and support `--self-test`.\n");
            }
            if cfg.backend == Backend::Rust {
                s.push_str("The code must compile with `rustc --edition 2021` using only the standard library.\n");
            }
        }
    }
    s.push_str(&format!(
        "\nFix the problem shown above and reply with the complete corrected output. This is attempt {} of {}.",
        attempt + 1,
        total_attempts
    ));
    s
}

// ---------------------------------------------------------------------------
// 单个用例（走真实 API，含自动纠错）
// ---------------------------------------------------------------------------

/// 走真实 API 跑单个用例：前端门禁 -> 生成 -> 校验 -> 失败反馈纠错。
/// 返回 CaseResult；前端错误记录在结果里而不抛异常。
///
/// 请求路径上的外部输入（源码、配置、回复、编译器输出、文件系统）都按安全失败处理：
/// 前端错误写 `frontend_error.txt` 并直接返回结果，API 错误中止尝试循环并记录 api_error，
/// 其余失败进入下一轮反馈，绝不使用会 panic 的取值方式。
async fn run_case_api(
    client: &Client,
    cfg: &Config,
    case: &Case,
    out_dir: &Path,
    model_label: &str,
    bare: bool,
    total_attempts: u32,
) -> Result<CaseResult> {
    let request = match prepare_request(&case.source, cfg) {
        Ok(r) => r,
        Err(diags) => {
            let msg = frontend_error_message(&diags);
            let _ = std::fs::create_dir_all(out_dir);
            let _ = std::fs::write(out_dir.join("frontend_error.txt"), &msg);
            return Ok(CaseResult {
                id: case.id.clone(),
                source: case.source.clone(),
                frontend_error: msg.clone(),
                status: "frontend_error".into(),
                reason: msg,
                model: model_label.to_string(),
                backend: cfg.backend.name().to_string(),
                backend_mode: cfg.mode.name().to_string(),
                max_attempts: total_attempts,
                attempt_log: vec![AttemptRecord { status: "frontend_error".into(), ..Default::default() }],
                timestamp: now_unix().to_string(),
                ..Default::default()
            });
        }
    };
    // direct 后端：跳过 AI，直接输出真实编译器结果。
    if cfg.backend == Backend::Direct {
        return run_case_compiler(cfg, case, out_dir, model_label, total_attempts).await;
    }
    // rust/python 后端：把编译器输出作为参考段发给 AI。
    let mut request = request;
    append_compiler_reference(cfg, &case.source, &case.stdin, out_dir, &mut request).await;

    let mut messages: Vec<Message> = prompt::build_messages(cfg, &request, bare)?;
    let mut attempt_log: Vec<AttemptRecord> = Vec::new();
    let mut attempts = 0u32;
    let mut total_latency_ms = 0u64;
    let mut total_prompt_tokens = 0u64;
    let mut total_completion_tokens = 0u64;
    let mut first_attempt_pass = false;
    let mut final_pass = false;
    let mut final_status = String::from("not_run");
    let mut final_reason = String::new();
    let mut final_ev = Evaluation::default();
    // 记录整个用例过程中是否发生过上下文裁剪。
    let mut any_trimmed = false;

    // 尝试循环：首次生成 + 失败反馈后的自动纠错。
    // 每轮独立保存 prompt/response/诊断，失败时把真实诊断拼入下一轮 user 消息。
    for attempt in 1..=total_attempts {
        attempts = attempt;
        let adir = out_dir.join(format!("attempt_{attempt}"));
        let _ = std::fs::create_dir_all(&adir);

        let trimmed = prompt::trim_context(&mut messages, cfg.context_window, cfg.max_tokens);
        any_trimmed |= trimmed;
        let _ = std::fs::write(adir.join("prompt.md"), prompt::flatten(&messages));

        let started = Instant::now();
        let chat_res = client.chat(&messages).await;
        let latency_ms = started.elapsed().as_millis() as u64;

        let outcome: ChatOutcome = match chat_res {
            Ok(o) => o,
            Err(e) => {
                final_status = "api_error".into();
                final_reason = format!("{e:#}");
                final_pass = false;
                attempt_log.push(AttemptRecord {
                    attempt,
                    status: "api_error".into(),
                    reason: final_reason.clone(),
                    latency_ms,
                    context_trimmed: trimmed,
                    ..Default::default()
                });
                break;
            }
        };

        total_latency_ms += latency_ms;
        total_prompt_tokens += outcome.prompt_tokens;
        total_completion_tokens += outcome.completion_tokens;

        let raw = outcome.text.clone();
        let _ = std::fs::write(adir.join("response.txt"), &raw);
        // 保存本轮 AI 思维链全文，供事后查阅（批量评测不打印到终端）。
        let _ = save_reasoning(&adir, &outcome.reasoning);

        let ev = evaluate(cfg, &raw, &adir, Some(&case.expected_stdout), &case.stdin).await;

        attempt_log.push(AttemptRecord {
            attempt,
            status: ev.status.clone(),
            pass: ev.pass,
            reason: ev.reason.clone(),
            latency_ms,
            prompt_tokens: outcome.prompt_tokens,
            completion_tokens: outcome.completion_tokens,
            finish_reason: outcome.finish_reason.clone(),
            response_chars: raw.chars().count(),
            reasoning_chars: outcome.reasoning_chars,
            context_trimmed: trimmed,
            has_tests_block: ev.has_tests_block,
            tests_total: ev.tests.len(),
            tests_passed: ev.tests_passed(),
            self_test_pass: ev.self_test_pass,
        });

        if attempt == 1 {
            first_attempt_pass = ev.pass;
        }
        final_pass = ev.pass;
        final_status = ev.status.clone();
        final_reason = ev.reason.clone();

        if ev.pass {
            final_ev = ev;
            break;
        }
        if attempt < total_attempts {
            let feedback = build_feedback(cfg, case, attempt, total_attempts, &raw, &ev);
            let _ = std::fs::write(adir.join("feedback.txt"), &feedback);
            messages.push(Message::assistant(raw.clone()));
            messages.push(Message::user(feedback));
            final_ev = ev;
        } else {
            final_ev = ev;
        }
    }

    if attempts > 0 {
        let last = out_dir.join(format!("attempt_{attempts}"));
        // 把最后一轮关键产物复制到用例根目录，便于快速查看。
        for f in ["response.txt", "reasoning.txt", "feedback.txt", "tests.json", "tests_report.json", "stdout.txt", "stderr.txt", "compile.log"] {
            let src = last.join(f);
            if src.exists() {
                let _ = std::fs::copy(&src, out_dir.join(f));
            }
        }
    }

    // 非 API 错误且用尽次数才算“纠错耗尽”。
    let repair_exhausted = !final_pass && final_status != "api_error" && attempts >= total_attempts;

    Ok(CaseResult {
        id: case.id.clone(),
        source: case.source.clone(),
        frontend_error: String::new(),
        stdin: case.stdin.clone(),
        expected_stdout: case.expected_stdout.clone(),
        actual_stdout: runner::normalize_output(&final_ev.main_run.stdout),
        stderr: final_ev.main_run.stderr.trim_end().to_string(),
        compile_log: final_ev.build.log.trim().to_string(),
        files: final_ev.files.clone(),
        pass: final_pass,
        status: final_status,
        reason: final_reason,
        model: model_label.to_string(),
        mode: if bare { "bare".into() } else { "engineered".into() },
        backend: cfg.backend.name().to_string(),
        backend_mode: cfg.mode.name().to_string(),
        temperature: Some(cfg.temperature),
        thinking: Some(cfg.thinking),
        max_tokens: cfg.max_tokens,
        context_window: cfg.context_window,
        attempts,
        max_attempts: total_attempts,
        first_attempt_pass,
        repair_exhausted,
        context_trimmed: any_trimmed,
        script_exit_code: final_ev.main_run.exit_code,
        timed_out: final_ev.main_run.timed_out,
        has_tests_block: final_ev.has_tests_block,
        tests_total: final_ev.tests.len(),
        tests_passed: final_ev.tests_passed(),
        self_test_pass: final_ev.self_test_pass,
        tests: final_ev.tests.clone(),
        total_latency_ms,
        total_prompt_tokens,
        total_completion_tokens,
        attempt_log,
        timestamp: now_unix().to_string(),
    })
}

// ---------------------------------------------------------------------------
// 单个用例（外部回复，单次，无纠错）
// ---------------------------------------------------------------------------

/// 校验外部给定的回复文件：单次、无纠错，构造 CaseResult。
async fn run_case_external(
    cfg: &Config,
    case: &Case,
    response_path: &Path,
    out_dir: &Path,
    label: &str,
) -> Result<CaseResult> {
    let _ = std::fs::create_dir_all(out_dir);
    let mut request = match prepare_request(&case.source, cfg) {
        Ok(r) => r,
        Err(diags) => {
            let msg = frontend_error_message(&diags);
            let _ = std::fs::write(out_dir.join("frontend_error.txt"), &msg);
            return Ok(CaseResult {
                id: case.id.clone(),
                source: case.source.clone(),
                frontend_error: msg.clone(),
                status: "frontend_error".into(),
                reason: msg,
                model: label.to_string(),
                backend: cfg.backend.name().to_string(),
                backend_mode: cfg.mode.name().to_string(),
                max_attempts: 1,
                attempt_log: vec![AttemptRecord { status: "frontend_error".into(), ..Default::default() }],
                timestamp: now_unix().to_string(),
                ..Default::default()
            });
        }
    };
    // 外部回复校验：非 direct 后端同样附上编译器参考段（便于核对 response 与 ground truth）。
    if cfg.backend != Backend::Direct {
        append_compiler_reference(cfg, &case.source, &case.stdin, out_dir, &mut request).await;
    }
    let msgs = prompt::build_messages(cfg, &request, false)?;
    let _ = std::fs::write(out_dir.join("prompt.md"), prompt::flatten(&msgs));

    let raw = match std::fs::read_to_string(response_path) {
        Ok(r) => r,
        Err(e) => {
            let reason = format!("cannot read response file {}: {e}", response_path.display());
            return Ok(CaseResult {
                id: case.id.clone(),
                source: case.source.clone(),
                status: "missing_response".into(),
                reason: reason.clone(),
                model: label.to_string(),
                backend: cfg.backend.name().to_string(),
                backend_mode: cfg.mode.name().to_string(),
                max_attempts: 1,
                attempt_log: vec![AttemptRecord { status: "missing_response".into(), reason, ..Default::default() }],
                ..Default::default()
            });
        }
    };
    let _ = std::fs::write(out_dir.join("response.txt"), &raw);
    let ev = evaluate(cfg, &raw, out_dir, Some(&case.expected_stdout), &case.stdin).await;
    Ok(CaseResult {
        id: case.id.clone(),
        source: case.source.clone(),
        frontend_error: String::new(),
        stdin: case.stdin.clone(),
        expected_stdout: case.expected_stdout.clone(),
        actual_stdout: runner::normalize_output(&ev.main_run.stdout),
        stderr: ev.main_run.stderr.trim_end().to_string(),
        compile_log: ev.build.log.trim().to_string(),
        files: ev.files.clone(),
        pass: ev.pass,
        status: ev.status.clone(),
        reason: ev.reason.clone(),
        model: label.to_string(),
        mode: "external".into(),
        backend: cfg.backend.name().to_string(),
        backend_mode: cfg.mode.name().to_string(),
        max_tokens: cfg.max_tokens,
        context_window: cfg.context_window,
        attempts: 1,
        max_attempts: 1,
        first_attempt_pass: ev.pass,
        script_exit_code: ev.main_run.exit_code,
        timed_out: ev.main_run.timed_out,
        has_tests_block: ev.has_tests_block,
        tests_total: ev.tests.len(),
        tests_passed: ev.tests_passed(),
        self_test_pass: ev.self_test_pass,
        tests: ev.tests.clone(),
        attempt_log: vec![AttemptRecord {
            attempt: 1,
            status: ev.status.clone(),
            pass: ev.pass,
            reason: ev.reason.clone(),
            response_chars: raw.chars().count(),
            has_tests_block: ev.has_tests_block,
            tests_total: ev.tests.len(),
            tests_passed: ev.tests_passed(),
            self_test_pass: ev.self_test_pass,
            ..Default::default()
        }],
        timestamp: now_unix().to_string(),
        ..Default::default()
    })
}

// ---------------------------------------------------------------------------
// reporting
// ---------------------------------------------------------------------------

/// 表格单元格：通过数/总数；无 tests 块时显示 `-`。
fn tests_cell(r: &CaseResult) -> String {
    if r.tests_total == 0 && !r.has_tests_block {
        "-".to_string()
    } else {
        format!("{}/{}", r.tests_passed, r.tests_total)
    }
}

/// 表格单元格：内嵌自测结果 ok / FAIL / `-`。
fn self_test_cell(r: &CaseResult) -> String {
    match r.self_test_pass {
        Some(true) => "ok".to_string(),
        Some(false) => "FAIL".to_string(),
        None => "-".to_string(),
    }
}

/// 把一轮评测结果写入 summary.json 与 summary.md。
fn write_round(
    round_dir: &Path,
    round: &str,
    cfg: &Config,
    mode_desc: &str,
    model: &str,
    bare: bool,
    results: &[CaseResult],
) -> Result<()> {
    std::fs::create_dir_all(round_dir)?;
    std::fs::write(round_dir.join("summary.json"), serde_json::to_string_pretty(results)?)?;

    let total = results.len();
    let first_pass = results.iter().filter(|r| r.first_attempt_pass).count();
    let final_pass = results.iter().filter(|r| r.pass).count();
    let repaired: Vec<&CaseResult> = results.iter().filter(|r| r.pass && r.attempts > 1).collect();
    let unresolved: Vec<&CaseResult> = results.iter().filter(|r| !r.pass).collect();
    let max_attempts = results.first().map(|r| r.max_attempts).unwrap_or(cfg.attempts());

    let mut md = String::new();
    md.push_str(&format!("# Round `{round}`\n\n"));
    md.push_str(&format!("- mode: {mode_desc}\n"));
    md.push_str(&format!("- model: `{model}`\n"));
    md.push_str(&format!("- target: `{}` / `{}`\n", cfg.backend.name(), cfg.mode.name()));
    md.push_str(&format!(
        "- system prompt: {}\n",
        if bare { "(none — bare request)".to_string() } else { format!("`{}`", cfg.system_prompt_path().display()) }
    ));
    md.push_str(&format!("- thinking: {}\n", if cfg.thinking { "enabled" } else { "disabled" }));
    md.push_str(&format!("- max_tokens: {}   context_window: {}   temperature: {}\n", cfg.max_tokens, cfg.context_window, cfg.temperature));
    md.push_str(&format!(
        "- attempts allowed per case: {max_attempts} (first generation + up to {} self-repairs)\n",
        max_attempts.saturating_sub(1)
    ));
    md.push_str(&format!("- first-attempt pass: **{first_pass}/{total}**\n"));
    md.push_str(&format!("- final pass (after self-repair): **{final_pass}/{total}**\n"));
    md.push_str(&format!(
        "- repaired cases: {}\n",
        if repaired.is_empty() {
            "-".to_string()
        } else {
            repaired.iter().map(|r| format!("`{}` ({} attempts)", r.id, r.attempts)).collect::<Vec<_>>().join(", ")
        }
    ));
    md.push_str(&format!(
        "- unresolved after {max_attempts} attempts: {}\n\n",
        if unresolved.is_empty() {
            "-".to_string()
        } else {
            unresolved.iter().map(|r| format!("`{}` ({})", r.id, r.status)).collect::<Vec<_>>().join(", ")
        }
    ));
    md.push_str("| case | first | final | attempts | files | AI tests | self-test | ms | tokens in/out | reasoning chars | status | note |\n");
    md.push_str("|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for r in results {
        let note = truncate(&r.reason.replace('|', "\\|").replace('\n', " "), 150);
        let reasoning_chars: usize = r.attempt_log.iter().map(|a| a.reasoning_chars).sum();
        md.push_str(&format!(
            "| {} | {} | {} | {}/{} | {} | {} | {} | {} | {}/{} | {} | {} | {} |\n",
            r.id,
            if r.first_attempt_pass { "pass" } else { "fail" },
            if r.pass { "pass" } else { "fail" },
            r.attempts, r.max_attempts, r.files.len(),
            tests_cell(r), self_test_cell(r), r.total_latency_ms,
            r.total_prompt_tokens, r.total_completion_tokens, reasoning_chars, r.status, note
        ));
    }
    md.push_str("\n> 每轮 AI 思维链全文见对应用例目录下的 `attempt_N/reasoning.txt`（thinking 开启时）。\n");
    if !unresolved.is_empty() {
        md.push_str("\n> 部分用例仍未通过：请调整提示词（config.toml 的 [prompts]）后重跑。\n");
    }
    std::fs::write(round_dir.join("summary.md"), &md)?;
    Ok(())
}

/// 在终端打印一轮评测的汇总表与未通过用例。
fn print_round(round: &str, round_dir: &Path, cfg: &Config, results: &[CaseResult]) {
    let total = results.len();
    let first_pass = results.iter().filter(|r| r.first_attempt_pass).count();
    let final_pass = results.iter().filter(|r| r.pass).count();
    println!();
    println!("===== round {round}  ({}/{}) =====", cfg.backend.name(), cfg.mode.name());
    for r in results {
        let badge = if r.pass {
            if r.attempts > 1 { "PASS*" } else { "PASS " }
        } else {
            "FAIL "
        };
        let tok = format!("{}/{} tok", r.total_prompt_tokens, r.total_completion_tokens);
        println!(
            "[{badge}] {:<24} attempts={}/{} first={} {:>6} ms  {:<14} files={} tests={:<3} st={:<4} {}",
            r.id, r.attempts, r.max_attempts,
            if r.first_attempt_pass { "yes" } else { "no " },
            r.total_latency_ms, tok, r.files.len(), tests_cell(r), self_test_cell(r),
            if r.pass { String::new() } else { truncate(&r.reason, 90) }
        );
    }
    println!("first-attempt pass: {first_pass}/{total}   final pass (with self-repair): {final_pass}/{total}");
    let unresolved: Vec<&CaseResult> = results.iter().filter(|r| !r.pass).collect();
    if !unresolved.is_empty() {
        println!();
        println!("--------------------------------------------------------------------");
        println!("以下用例用完 {} 次机会仍未通过：", unresolved.first().map(|r| r.max_attempts).unwrap_or(cfg.attempts()));
        for r in &unresolved {
            println!("  - {} : {} → {}", r.id, r.status, truncate(&r.reason, 120));
        }
        println!("请调整提示词（config.toml 的 [prompts] 中当前后端对应的文件）后重新运行。");
        println!("--------------------------------------------------------------------");
    }
    println!("artifacts: {}", round_dir.display());
}

// ---------------------------------------------------------------------------
// commands
// ---------------------------------------------------------------------------

/// 返回命令行帮助文本。
fn usage() -> &'static str {
    "Haresay — Lepus 源码 -> 前端词法/文法检查 -> Token -> AI -> 目标后端 -> 校验/自动纠错

USAGE
  haresay config                                        # 打印有效配置
  haresay cases                                         # 列出用例（含 Lepus 源码）
  haresay prompt (--case <id> | --file <f.lep> | --text <src>) [--bare]
  haresay render (--case <id> | --file <f.lep> | --text <src>) -o <file> [--bare]
  haresay run    (--file <f.lep> | --text <src> | --case <id>)
  haresay eval   [--round <name>] [--only id1,id2]
  haresay verify --round <name> --dir <responses-dir> [--only id1,id2] [--label <name>]
  haresay verify --round <name> --case <id> --response <file> [--label <name>]
  haresay check  --response <file> --expect <stdout> [--stdin <text>]
  haresay <file.lep>                                    # 拖拽：直接转译该 Lepus 文件

TARGET / MODE
  --backend <rust|python|direct>  目标后端（config: target.backend）
    rust    AI 输出 Rust 代码，rustc 编译运行验证（默认）
    python  AI 输出 Python 代码，python 运行验证
    direct  不调用 AI，直接运行真实 Lepus 编译器并输出其结果（用于测试/取 ground truth）
  --mode <single|project>          单文件 / 多文件工程（config: target.mode）
  --python <path> / --rustc <path> 解释器 / 编译器路径
  --lepus <path>                   真实 Lepus 编译器路径（direct 必需；其他模式把其输出发给 AI）
  --bare                           基线：只发原文，无系统提示词
  --show-reasoning                 在命令行完整打印 AI 思维链（reasoning_content）；默认只显示预览，
                                   完整内容始终保存到 runs/<stamp>/attempt_N/reasoning.txt
  --runtime-context <on|off>       注入运行时事实（时间/OS/工具链/stdout 编码）+ 必须 UTF-8、
                                   不许降级语言的硬指令（config: prompts.runtime_context）

ANALYSIS
  config: symbols.enabled          高级认字先生：名字绑定 + 作用域解析（不记类型），
                                   注入绑定表并拦截重复声明；关闭则退回纯词法+文法门禁

MODEL / GENERATION
  --config <file>   config.toml 路径（默认 ./config.toml，env NL2PY_CONFIG）
  --model <name>   模型 id        --base-url <url>  OpenAI 兼容端点
  --api-key <key>  API key        --temperature <t>  采样温度
  --thinking <on|off>             --max-tokens <n>   最大输出 token
  --context-window <n>            --max-retries <n>  纠错次数
  --max-attempts <n>              总机会数 = 1 + retries (1..=10)
  --timeout <secs>                --label <name>     --out <dir>

ENVIRONMENT
  AI_REPLY_API_KEY / AI_REPLY_BASE_URL / AI_REPLY_MODEL / AI_REPLY_TEMPERATURE
  NL2PY_CONFIG (config.toml path)   NL2PY_HOME (project root)
"
}

/// 从 `--file` / `--text` / `--case` / 位置参数中取得 Lepus 源码。
fn source_from_args(args: &Args) -> Result<String> {
    if let Some(path) = args.flags.get("file") {
        return std::fs::read_to_string(path)
            .map_err(|e| anyhow!("cannot read Lepus source file `{path}`: {e}"));
    }
    if let Some(t) = args.flags.get("text") {
        return Ok(t.clone());
    }
    if let Some(id) = args.flags.get("case") {
        let cases = load_cases()?;
        return cases
            .iter()
            .find(|c| c.id == *id)
            .map(|c| c.source.clone())
            .ok_or_else(|| anyhow!("unknown case id `{id}` (see `haresay cases`)"));
    }
    if let Some(p) = args.positional.get(1) {
        return Ok(p.clone());
    }
    bail!("missing Lepus source: pass a .lep file with --file, or source with --text / --case")
}

/// 返回一行配置摘要，用于日志。
fn config_summary(cfg: &Config) -> String {
    format!(
        "model={} target={} thinking={} max_tokens={} context_window={} attempts={} (1+{} retries)",
        cfg.model, target_desc(cfg),
        if cfg.thinking { "on" } else { "off" },
        cfg.max_tokens, cfg.context_window, cfg.attempts(), cfg.max_retries
    )
}

/// 转译单个 Lepus 程序：前端门禁 -> 生成 -> 校验 -> 自动纠错。
async fn cmd_run(args: &Args) -> Result<()> {
    let source = source_from_args(args)?;
    let cfg = config::load(&args.flags)?;
    let _ = prompt::system_prompt(&cfg)?;

    // 前端门禁：文法错误直接以编译器风格报告。
    let mut request = match prepare_request(&source, &cfg) {
        Ok(r) => r,
        Err(diags) => {
            eprint!("{}", frontend_error_message(&diags));
            std::process::exit(2);
        }
    };

    let bare = args.has("bare");
    let total_attempts = cfg.attempts();

    let stamp = now_unix();
    let dir = project_root().join("runs").join(stamp.to_string());
    std::fs::create_dir_all(&dir)?;
    let _ = std::fs::write(dir.join("lepus_source.lep"), &source);

    let case = Case {
        id: "adhoc".into(),
        source: source.clone(),
        stdin: args.flags.get("stdin").cloned().unwrap_or_default(),
        expected_stdout: args.flags.get("expect").cloned().unwrap_or_default(),
    };

    println!("{}", config_summary(&cfg));
    println!("backend target: {}", cfg.backend.name());
    println!("artifacts: {}", dir.display());
    println!("--- Lepus source ---");
    for line in source.lines().take(40) {
        println!("  {}", truncate(line, 200));
    }

    // direct 后端：不调用 AI，直接输出真实编译器结果。
    if cfg.backend == Backend::Direct {
        return cmd_run_direct(&cfg, &source, &case, &dir).await;
    }

    // 其他后端：把编译器输出作为参考段发给 AI。
    append_compiler_reference(&cfg, &source, &case.stdin, &dir, &mut request).await;

    let client = make_client(&cfg)?;
    let mut messages: Vec<Message> = prompt::build_messages(&cfg, &request, bare)?;
    let mut success = false;
    for attempt in 1..=total_attempts {
        let adir = dir.join(format!("attempt_{attempt}"));
        std::fs::create_dir_all(&adir)?;
        // 接近上下文窗口时裁掉最早的修复轮次。
        let trimmed = prompt::trim_context(&mut messages, cfg.context_window, cfg.max_tokens);
        if trimmed {
            println!("  (context window reached: oldest repair turns trimmed)");
        }
        std::fs::write(adir.join("prompt.md"), prompt::flatten(&messages))?;

        println!();
        println!("--- attempt {attempt}/{total_attempts}: calling {} ...", cfg.model);
        let started = Instant::now();
        let outcome = client.chat(&messages).await?;
        let latency_ms = started.elapsed().as_millis() as u64;
        std::fs::write(adir.join("response.txt"), &outcome.text)?;

        // 保存并展示 AI 思维链（reasoning_content）。
        let reasoning_path = adir.join("reasoning.txt");
        if save_reasoning(&adir, &outcome.reasoning) {
            print_reasoning(&outcome.reasoning, args.has("show-reasoning"), &reasoning_path);
        }

        let ev = if case.expected_stdout.is_empty() && cfg.backend == Backend::Direct {
            evaluate_direct(&cfg, &outcome.text, &adir, None).await
        } else {
            evaluate(&cfg, &outcome.text, &adir, if case.expected_stdout.is_empty() { None } else { Some(&case.expected_stdout) }, &case.stdin).await
        };

        println!("  latency: {latency_ms} ms   tokens: {}/{}", outcome.prompt_tokens, outcome.completion_tokens);
        if !ev.files.is_empty() {
            println!("  generated files: {}", ev.files.join(", "));
        }
        for line in outcome.text.lines().filter(|l| !l.trim().is_empty()).take(30) {
            println!("  | {}", truncate(line, 300));
        }
        if let Some(st) = ev.self_test_pass {
            println!("  embedded self-test: {}", if st { "passed" } else { "FAILED" });
        }
        if !ev.tests.is_empty() {
            println!("  AI tests: {}/{} passed", ev.tests_passed(), ev.tests.len());
        }
        if !ev.build.log.trim().is_empty() {
            println!("  compiler output:");
            for line in truncate(ev.build.log.trim_end(), 1000).lines() {
                println!("    {line}");
            }
        }
        if !ev.main_run.stdout.trim().is_empty() {
            println!("  stdout:");
            for line in ev.main_run.stdout.trim_end().lines().take(40) {
                println!("    {line}");
            }
        }
        if ev.pass {
            println!("  result: OK — verification passed.");
            success = true;
            break;
        }
        if ev.status == "exec_error" {
            eprintln!("error: {}", ev.reason);
            bail!("cannot build/run generated program: {}", ev.reason);
        }
        if attempt < total_attempts {
            let feedback = build_feedback(&cfg, &case, attempt, total_attempts, &outcome.text, &ev);
            std::fs::write(adir.join("feedback.txt"), &feedback)?;
            println!("  result: FAILED ({}) — sending diagnostics back for auto-repair.", ev.status);
            messages.push(Message::assistant(outcome.text.clone()));
            messages.push(Message::user(feedback));
        } else {
            println!("  result: FAILED ({}) — no attempts left.", ev.status);
        }
    }

    if success {
        println!();
        println!("done in {} attempt(s). artifacts: {}", count_attempt_dirs(&dir), dir.display());
        Ok(())
    } else {
        println!();
        println!("已用完 {total_attempts} 次机会（含自动纠错）仍未成功，请调整提示词后重试。");
        std::process::exit(2);
    }
}

/// 统计目录下 `attempt_*` 子目录数量。
fn count_attempt_dirs(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().starts_with("attempt_")).count())
        .unwrap_or(0)
}

/// 批量评测：对所有（或 --only 指定）用例调用 API 并写报告。
async fn cmd_eval(args: &Args) -> Result<()> {
    let cfg = config::load(&args.flags)?;
    let _ = prompt::system_prompt(&cfg)?;
    let client = make_client(&cfg)?;
    let bare = args.has("bare");
    let total_attempts = cfg.attempts();
    let all = load_cases()?;
    let cases = select_cases(&all, args.flags.get("only").map(|s| s.as_str()));
    if cases.is_empty() {
        bail!("no cases selected");
    }
    let round = args.flags.get("round").cloned().unwrap_or_else(|| format!("r-{}", now_unix()));
    let results_root = args.flags.get("out").map(PathBuf::from).unwrap_or_else(|| project_root().join("results"));
    let round_dir = results_root.join(&round);
    std::fs::create_dir_all(&round_dir)?;

    let label = args.flags.get("label").cloned().unwrap_or_else(|| cfg.model.clone());
    println!("round `{round}`  label={label}  {}", config_summary(&cfg));

    let mut results = Vec::new();
    for case in &cases {
        let cdir = round_dir.join(&case.id);
        let _ = std::fs::remove_dir_all(&cdir);
        println!("-> {} ...", case.id);
        let r = run_case_api(&client, &cfg, case, &cdir, &label, bare, total_attempts).await?;
        println!(
            "   {} attempt(s), tests {}/{}, self-test {}, {}",
            r.attempts, r.tests_passed, r.tests_total, self_test_cell(&r),
            if r.pass { "pass".to_string() } else { format!("{} — {}", r.status, truncate(&r.reason, 80)) }
        );
        results.push(r);
    }

    let mode_desc = if bare {
        "baseline — raw request only, no system prompt".to_string()
    } else {
        format!("prompt-engineered — `{}`", cfg.system_prompt_path().display())
    };
    write_round(&round_dir, &round, &cfg, &mode_desc, &label, bare, &results)?;
    print_round(&round, &round_dir, &cfg, &results);
    Ok(())
}

/// 校验外部回复：支持 --dir 批量或 --case/--response 单个，并写报告。
async fn cmd_verify(args: &Args) -> Result<()> {
    let cfg = config::load(&args.flags)?;
    let _ = prompt::system_prompt(&cfg)?;
    let round = args.flags.get("round").cloned().unwrap_or_else(|| "external".to_string());
    let label = args.flags.get("label").cloned().unwrap_or_else(|| "external".to_string());
    let results_root = args.flags.get("out").map(PathBuf::from).unwrap_or_else(|| project_root().join("results"));
    let round_dir = results_root.join(&round);
    std::fs::create_dir_all(&round_dir)?;
    let all = load_cases()?;

    let mut pairs: Vec<(Case, PathBuf)> = Vec::new();
    if let Some(dir) = args.flags.get("dir") {
        let dir = PathBuf::from(dir);
        for case in select_cases(&all, args.flags.get("only").map(|s| s.as_str())) {
            pairs.push((case.clone(), dir.join(format!("{}.txt", case.id))));
        }
    } else if let (Some(id), Some(resp)) = (args.flags.get("case"), args.flags.get("response")) {
        let case = all.iter().find(|c| c.id == *id).cloned().ok_or_else(|| anyhow!("unknown case id `{id}`"))?;
        pairs.push((case, PathBuf::from(resp)));
    } else {
        bail!("verify needs either --dir <responses-dir> or --case <id> --response <file>");
    }
    if pairs.is_empty() {
        bail!("no cases selected");
    }

    println!("round `{round}`  external responses  label={label}  {}", config_summary(&cfg));
    let mut results = Vec::new();
    for (case, path) in &pairs {
        let cdir = round_dir.join(&case.id);
        let _ = std::fs::remove_dir_all(&cdir);
        let r = run_case_external(&cfg, case, path, &cdir, &label).await?;
        println!(
            "   {:<24} {} files  tests {}/{}  self-test {}  {}",
            case.id, r.files.len(), r.tests_passed, r.tests_total, self_test_cell(&r),
            if r.pass { "pass".to_string() } else { format!("{} — {}", r.status, truncate(&r.reason, 80)) }
        );
        results.push(r);
    }

    write_round(&round_dir, &round, &cfg, "external responses — single shot, no repair loop", &label, false, &results)?;
    print_round(&round, &round_dir, &cfg, &results);
    Ok(())
}

/// 校验单个回复文件与期望 stdout，打印详细结果。
async fn cmd_check(args: &Args) -> Result<()> {
    let cfg = config::load(&args.flags)?;
    let resp = args.flags.get("response").ok_or_else(|| anyhow!("check needs --response <file>"))?;
    let expect = args.flags.get("expect").ok_or_else(|| anyhow!("check needs --expect <stdout>"))?;
    let stdin = args.flags.get("stdin").cloned().unwrap_or_default();
    let raw = std::fs::read_to_string(resp).map_err(|e| anyhow!("cannot read {resp}: {e}"))?;
    let dir = project_root().join("runs").join(format!("check-{}", now_millis()));
    std::fs::create_dir_all(&dir)?;
    let _ = std::fs::write(dir.join("response.txt"), &raw);
    let expected = if expect.is_empty() { None } else { Some(expect.as_str()) };
    let ev = evaluate(&cfg, &raw, &dir, expected, &stdin).await;
    println!("target: {}   dir: {}", target_desc(&cfg), dir.display());
    println!("status: {}   pass: {}", ev.status, ev.pass);
    if !ev.reason.is_empty() {
        println!("reason: {}", truncate(&ev.reason, 400));
    }
    println!("files: {}", ev.files.join(", "));
    if let Some(st) = ev.self_test_pass {
        println!("embedded self-test: {}", if st { "passed" } else { "FAILED" });
    }
    println!("AI tests: {}/{}", ev.tests_passed(), ev.tests.len());
    for t in &ev.tests {
        println!("  [{}] {} stdin={:?} expected={:?} got={:?} {}", if t.pass { "ok" } else { "FAIL" }, t.name, truncate(&t.stdin, 60), truncate(&t.expected_stdout, 60), truncate(&t.actual_stdout, 60), t.reason);
    }
    println!("main run: exit {:?} stdout={:?}", ev.main_run.exit_code, truncate(&ev.main_run.stdout, 300));
    if !ev.pass && ev.status != "exec_error" {
        std::process::exit(1);
    }
    Ok(())
}

/// 判断参数是否为存在的 `.lep` 文件（用于拖拽场景）。
fn is_lepus_file(arg: &str) -> bool {
    let p = Path::new(arg);
    arg.to_ascii_lowercase().ends_with(".lep") && p.is_file()
}

/// 命令分派入口：解析参数并调用对应命令处理函数。
async fn real_main() -> Result<()> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    // 先取出首参数；参数为空时打印帮助，不按下标直接访问 Vec。
    let Some(first) = raw.first().cloned() else {
        print!("{}", usage());
        return Ok(());
    };
    let args = Args::parse(&raw);
    if args.has("help") || first == "help" || first == "-h" {
        print!("{}", usage());
        return Ok(());
    }

    // 拖拽 .lep 文件：直接转译。
    if is_lepus_file(&first) {
        let mut flags = args.flags.clone();
        flags.insert("file".to_string(), first.clone());
        let drag = Args { flags, bools: args.bools.clone(), positional: vec!["run".to_string(), first.clone()] };
        return cmd_run(&drag).await;
    }

    match first.as_str() {
        "config" => {
            let cfg = config::load(&args.flags)?;
            print!("{}", config::render_toml(&cfg));
            Ok(())
        }
        "cases" => {
            for c in load_cases()? {
                println!("{:<24} {}", c.id, truncate(&c.source.replace('\n', " ⏎ "), 100));
            }
            Ok(())
        }
        "prompt" => {
            let cfg = config::load(&args.flags)?;
            let source = source_from_args(&args)?;
            let mut request = match prepare_request(&source, &cfg) {
                Ok(r) => r,
                Err(diags) => bail!("{}", frontend_error_message(&diags)),
            };
            if cfg.backend != Backend::Direct {
                let dir = project_root().join("runs").join(format!("prompt-{}", now_unix()));
                append_compiler_reference(&cfg, &source, "", &dir, &mut request).await;
            }
            let msgs = prompt::build_messages(&cfg, &request, args.has("bare"))?;
            print!("{}", prompt::flatten(&msgs));
            Ok(())
        }
        "render" => {
            let cfg = config::load(&args.flags)?;
            let out = args.flags.get("out").or_else(|| args.flags.get("o")).ok_or_else(|| anyhow!("render needs -o <file>"))?;
            let source = source_from_args(&args)?;
            let mut request = match prepare_request(&source, &cfg) {
                Ok(r) => r,
                Err(diags) => bail!("{}", frontend_error_message(&diags)),
            };
            if cfg.backend != Backend::Direct {
                let dir = project_root().join("runs").join(format!("render-{}", now_unix()));
                append_compiler_reference(&cfg, &source, "", &dir, &mut request).await;
            }
            let msgs = prompt::build_messages(&cfg, &request, args.has("bare"))?;
            let text = prompt::flatten(&msgs);
            let out_path = PathBuf::from(out);
            if let Some(parent) = out_path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            std::fs::write(&out_path, &text)?;
            println!("wrote {} ({} chars, target {})", out_path.display(), text.chars().count(), target_desc(&cfg));
            Ok(())
        }
        "run" => cmd_run(&args).await,
        "eval" => cmd_eval(&args).await,
        "verify" => cmd_verify(&args).await,
        "check" => cmd_check(&args).await,
        other => bail!("unknown command `{other}` (try `haresay help`)"),
    }
}

/// 程序入口：运行 real_main，出错时打印并返回退出码 1。
#[tokio::main]
async fn main() {
    if let Err(e) = real_main().await {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod smoke_tests {
    use super::*;

    /// 测试：前端门禁先拦截文法错误，合法源码能生成用户消息。
    #[test]
    fn frontend_gates_then_prepares() {
        let good = "fn main() { int64 x = 1; println(\"x\"); }";
        let req = prepare_request(good, &config::load(&std::collections::HashMap::new()).unwrap()).unwrap();
        assert!(req.contains("Lepus 源码"));
        assert!(req.contains("Token"));

        let bad = "fn main() { int64 x = 1;";
        assert!(prepare_request(bad, &config::load(&std::collections::HashMap::new()).unwrap()).is_err());
    }
}

//! Runtime context — 请求时收集的机器 / 时刻 / 工具链事实，作为一条独立的
//! system message 追加到稳定 system prompt 之后（移植自 VibeLang 的 context.rs）。
//!
//! 稳定区（system prompt + core_api md）在所有请求相同，命中 provider 的 context cache；
//! 本模块提供的 live facts 每次请求可能变化，单独成段，只有这条短尾段会 cache miss。
//!
//! 最关键的一段是 **Output encoding**：harness 用 `from_utf8_lossy` 按 UTF-8 解码子进程
//! stdout，而 Windows 上 Python 默认按系统代码页（GBK/cp936）写中文，字节错位成乱码。
//! 过去模型遇到乱码会选择"把中文删掉"来绕过，而不是修复编码。这里把终端编码事实
//! 和"必须显式输出 UTF-8、禁止降级语言"的硬指令直接注入，杜绝这种降级。

use crate::config::Config;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// 实时事实采集与渲染
// ---------------------------------------------------------------------------

/// 收集运行时事实为 `label: value` 对，按展示顺序返回。
pub fn collect() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();

    out.push(("Current UTC time".into(), utc_now()));
    out.push(("Operating system".into(), os_name()));
    out.push(("Architecture".into(), std::env::consts::ARCH.to_string()));
    if let Some(v) = first_nonempty(&["OS_VERSION"]) {
        out.push(("OS version".into(), v));
    }
    if let Some(u) = first_nonempty(&["USERNAME", "USER", "LOGNAME"]) {
        out.push(("User".into(), u));
    }
    if let Some(h) = first_nonempty(&["COMPUTERNAME", "HOSTNAME"]) {
        out.push(("Host".into(), h));
    }
    if let Some(lang) = first_nonempty(&["LC_ALL", "LC_MESSAGES", "LANG"]) {
        out.push(("Language/locale".into(), lang));
    }

    // stdout 编码事实：探测不到也给出兜底提示，保证这段一定存在。
    match stdout_encoding() {
        Some(enc) => out.push(("Program stdout encoding".into(), enc)),
        None => out.push((
            "Program stdout encoding".into(),
            "unknown — assume non-UTF-8 on Windows; emit UTF-8 explicitly".into(),
        )),
    }

    if let Ok(cwd) = std::env::current_dir() {
        out.push(("Working directory".into(), cwd.to_string_lossy().to_string()));
    }

    out
}

/// Render the unstable section as Markdown to append to the system prompt.
/// - cfg：配置，受 `[prompts].runtime_context` 开关控制。
/// 返回渲染文本；关闭开关或无事实时返回空串。
pub fn render(cfg: &Config) -> String {
    if !cfg.runtime_context {
        return String::new();
    }
    let mut facts = collect();
    facts.extend(toolchain_facts(cfg));
    if facts.is_empty() {
        return String::new();
    }
    let mut s = String::new();
    s.push_str("\n\n# Runtime context (unstable — regenerated every request)\n");
    s.push_str(
        "The following are LIVE facts about the user's machine, the current moment and the \
         language toolchains, supplied by the host at request time. Treat them as authoritative: \
         if the request concerns the current time, date, operating system or a language \
         runtime/compiler version, use these exact values — if you write code, embed them as \
         constants to keep it deterministic; rather than guessing, fixing a stale date, detecting \
         the environment at runtime, or answering `Unknown`. Target the installed language \
         versions — do not use syntax or APIs newer than the versions listed here. Do not read \
         these facts from environment variables, the clock, or toolchain probes — the values are \
         already given to you here.\n\n\
         Output encoding (CRITICAL): the verification harness captures your program's stdout and \
         decodes it as UTF-8 (`from_utf8_lossy`). If the program's own stdout encoding (see \
         `Program stdout encoding` above) is NOT UTF-8 — this is the DEFAULT on Windows, where \
         Python uses the system code page such as GBK/cp936 — then any non-ASCII text you print \
         (Chinese, Japanese, emoji, accented letters) reaches the harness as mojibake. When the \
         program must output non-ASCII text, make the PROGRAM emit UTF-8 explicitly instead of \
         changing the requested language: in Python call \
         `sys.stdout.reconfigure(encoding=\"utf-8\")` at startup (or set `PYTHONIOENCODING`), \
         in Rust write UTF-8 bytes directly. \
         NEVER translate the user's requested text into English, replace it with ASCII, strip it, \
         or delete the non-ASCII characters just to make output easier or to dodge a mismatch. \
         Keep the requested language and fix the encoding instead. If output looks garbled, the \
         cause is encoding, not the text — reconfigure the stream and keep the original \
         characters. This applies to normal output, `--self-test` expectations, and every \
         `expected_stdout` in the `tests` block.\n\n",
    );
    for (k, v) in facts {
        s.push_str(&format!("- {k}: {v}\n"));
    }
    s
}

// ---------------------------------------------------------------------------
// 工具链版本探测
// ---------------------------------------------------------------------------

/// Versions of the toolchains the generated code will actually run on.
/// Probed once per process and cached (config is fixed for a session).
/// - cfg：配置中的工具链路径。返回 (标签, 版本) 列表。
fn toolchain_facts(cfg: &Config) -> Vec<(String, String)> {
    static CACHE: OnceLock<Vec<(String, String)>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let mut out = Vec::new();
            if let Some(v) = tool_version(&cfg.python, &["--version"]) {
                out.push(("Python version".into(), v));
            }
            if let Some(v) = tool_version(&cfg.rustc, &["--version"]) {
                out.push(("Rust version".into(), v));
            }
            if !cfg.lepus.trim().is_empty() {
                if let Some(v) = tool_version(&cfg.lepus, &["--version"]) {
                    out.push(("Lepus compiler".into(), v));
                }
            }
            out
        })
        .clone()
}

/// Run `<program> <args>` and return its first non-empty stdout/stderr line.
/// Best-effort: any failure (missing binary, non-zero exit, timeout) -> None.
/// - program：可执行文件路径；args：参数（通常是 --version）。
fn tool_version(program: &str, args: &[&str]) -> Option<String> {
    use std::io::Read;
    use std::time::{Duration, Instant};

    let mut child = std::process::Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .ok()?;

    // 版本探测最多 3 秒，避免拖慢请求。
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                let _ = child.kill();
                return None;
            }
        }
    }?;
    if !status.success() {
        return None;
    }

    let mut text = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut text);
    }
    if text.trim().is_empty() {
        if let Some(mut err) = child.stderr.take() {
            let _ = err.read_to_string(&mut text);
        }
    }
    text.lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(120).collect())
}

// ---------------------------------------------------------------------------
// 时间、系统与编码辅助
// ---------------------------------------------------------------------------

/// 返回 `YYYY-MM-DD HH:MM:SS UTC` 格式的当前时间，不依赖 chrono。
fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant 的 days-from-civil 逆运算：1970-01-01 起的天数 -> (年, 月, 日)。
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    // 719468：民用日历原点偏移，使 3 月起月份编号连续。
    let z = z + 719_468;
    // 400 年 = 146097 天，用整除定位纪元。
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 把 std::env::consts::OS 映射为可读的系统名。
fn os_name() -> String {
    match std::env::consts::OS {
        "windows" => "Windows".to_string(),
        "macos" => "macOS (Darwin)".to_string(),
        "linux" => "Linux".to_string(),
        other => other.to_string(),
    }
}

/// 默认 stdout 编码：给模型的事实，让它显式输出 UTF-8 而不是把中文删掉。
/// This is the single most common cause of "printed the right text but captured
/// output is mojibake": on Windows Python/Rust write using the console code page
/// (e.g. cp936/GBK) while the harness decodes stdout as UTF-8.
/// Windows 用 cmd /C chcp 查代码页，其他系统查 locale 环境变量；探测不到返回 None。
fn stdout_encoding() -> Option<String> {
    if let Some(v) = first_nonempty(&["PYTHONIOENCODING"]) {
        return Some(format!("{v} (PYTHONIOENCODING)"));
    }
    if cfg!(windows) {
        // `chcp` is a cmd built-in (not a standalone exe), so spawn via cmd /C.
        // chcp 是 cmd 内建命令，必须经 cmd /C 调用。
        let out = std::process::Command::new("cmd").args(["/C", "chcp"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let cp = text
            .split_whitespace()
            .find(|t| t.len() >= 3 && t.chars().all(|c| c.is_ascii_digit()))?;
        let name = match cp {
            "936" => "GBK / cp936 (Simplified Chinese)",
            "950" => "Big5 (Traditional Chinese)",
            "932" => "Shift-JIS (Japanese)",
            "949" => "EUC-KR (Korean)",
            "65001" => "UTF-8",
            other => other,
        };
        return Some(format!("code page {cp} — {name} (Windows console)"));
    }
    for name in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(v) = std::env::var(name) {
            let v = v.trim();
            if v.is_empty() || v == "C" || v == "POSIX" {
                continue;
            }
            // 从 LANG=zh_CN.UTF-8 中提取 . 后的字符集。
            let charset = v
                .rsplit('.')
                .next()
                .filter(|_| v.contains('.'))
                .unwrap_or(v);
            return Some(format!("{charset} (locale {name}={v})"));
        }
    }
    None
}

/// 依次读取环境变量，返回第一个非空值（已去首尾空白）。
fn first_nonempty(names: &[&str]) -> Option<String> {
    names
        .iter()
        .filter_map(|n| std::env::var(n).ok())
        .map(|v| v.trim().to_string())
        .find(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试：时间戳格式（长度、分隔符、UTC 后缀）正确。
    #[test]
    fn utc_now_has_expected_shape() {
        let ts = utc_now();
        assert!(ts.len() == 23, "timestamp = {ts}");
        assert!(ts.contains('-') && ts.contains(':'), "timestamp = {ts}");
        assert!(ts.ends_with("UTC"), "timestamp = {ts}");
    }

    /// 测试：收集的事实包含时间、OS 与 stdout 编码。
    #[test]
    fn collect_has_core_facts() {
        let facts = collect();
        let keys: Vec<&str> = facts.iter().map(|(k, _)| k.as_str()).collect();
        assert!(keys.contains(&"Current UTC time"), "facts = {facts:?}");
        assert!(keys.contains(&"Operating system"), "facts = {facts:?}");
        assert!(keys.contains(&"Program stdout encoding"), "facts = {facts:?}");
    }

    /// 测试：开启时渲染文本包含编码与禁止降级语言的硬指令。
    #[test]
    fn render_mentions_encoding_and_no_downgrade_when_on() {
        let mut cfg = crate::config::default_config();
        cfg.runtime_context = true;
        let text = render(&cfg);
        assert!(text.contains("Output encoding"), "render = {text}");
        assert!(text.contains("UTF-8"), "render = {text}");
        assert!(text.contains("NEVER translate"), "render = {text}");
        assert!(text.contains("fix the encoding instead"), "render = {text}");
    }

    /// 测试：关闭时渲染为空串。
    #[test]
    fn render_empty_when_disabled() {
        let mut cfg = crate::config::default_config();
        cfg.runtime_context = false;
        assert!(render(&cfg).is_empty());
    }

    /// 测试：不存在的工具版本探测优雅返回 None。
    #[test]
    fn tool_version_degrades_to_none() {
        assert!(tool_version("definitely-not-a-real-tool-xyz", &["--version"]).is_none());
    }
}

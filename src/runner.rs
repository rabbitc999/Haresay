//! 构建并运行 AI 产物：Rust 用 rustc，Python 用解释器，direct 不运行（直接取 AI 输出）。
//! 所有子进程都带超时与输出捕获。

use crate::config::{Backend, Config};
use crate::extract::CodeFile;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---------------------------------------------------------------------------
// 结果模型
// ---------------------------------------------------------------------------

/// 构建结果：是否成功、日志、写入的文件列表与错误信息。
#[derive(Debug, Clone, Default)]
pub struct BuildOutcome {
    /// 构建是否成功完成。
    pub ok: bool,
    /// 编译器标准输出与标准错误合并后的日志。
    pub log: String,
    /// 实际写入工作目录的文件路径列表。
    pub files: Vec<String>,
    /// 建目录、写文件或启动编译器失败时的原因。
    pub error: Option<String>,
}

/// 运行结果：退出码、stdout/stderr、超时标记与错误信息。
#[derive(Debug, Clone, Default)]
pub struct RunOutcome {
    /// 进程退出码；被信号终止或未能启动时为 None。
    pub exit_code: Option<i32>,
    /// 子进程标准输出，按 UTF-8 有损解码。
    pub stdout: String,
    /// 子进程标准错误，按 UTF-8 有损解码。
    pub stderr: String,
    /// 是否因为超过时限被强制结束。
    pub timed_out: bool,
    /// 启动或等待子进程失败时的原因。
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// 子进程执行
// ---------------------------------------------------------------------------

/// 按平台返回生成的可执行文件名（Windows 带 .exe）。
fn exe_name() -> &'static str {
    if cfg!(windows) { "program.exe" } else { "program" }
}

/// 启动子进程并捕获输出，带超时保护。
/// - cmd：待执行命令；stdin_data：写入子进程 stdin 的数据；timeout：超时时长。
/// 返回 (退出码, stdout, stderr, 是否超时, 错误信息)。
/// 启动失败或 wait 失败时通过第 5 项返回错误。
pub(crate) async fn capture_with_timeout(
    mut cmd: tokio::process::Command,
    stdin_data: &str,
    timeout: Duration,
) -> (Option<i32>, String, String, bool, Option<String>) {
    // kill_on_drop：超时或任务取消时子进程随句柄一起退出，避免遗留进程。
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (None, String::new(), String::new(), false, Some(format!("cannot spawn process: {e}"))),
    };

    if let Some(mut stdin_pipe) = child.stdin.take() {
        // 先把输入拷进任务，避免把父栈上的借用跨到 tokio::spawn。
        let data = stdin_data.as_bytes().to_vec();
        tokio::spawn(async move {
            let _ = stdin_pipe.write_all(&data).await;
            let _ = stdin_pipe.shutdown().await;
        });
    }

    // 显式校验管道是否成功建立：即使前面配置了 Stdio::piped，
    // 也不假设 take() 必然返回 Some，避免请求路径上出现 panic。
    let (Some(mut out_pipe), Some(mut err_pipe)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return (None, String::new(), String::new(), false, Some("piped stdout/stderr unavailable".into()));
    };
    let out_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = out_pipe.read_to_end(&mut buf).await;
        buf
    });
    let err_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = err_pipe.read_to_end(&mut buf).await;
        buf
    });
    let mut timed_out = false;
    let mut code = None;
    // 超时先 kill 再 wait，确保回收子进程。
    match tokio::time::timeout(timeout, child.wait()).await {
        Ok(Ok(status)) => code = status.code(),
        Ok(Err(e)) => return (None, String::new(), String::new(), false, Some(format!("wait failed: {e}"))),
        Err(_) => {
            timed_out = true;
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }
    let stdout = out_task.await.map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
    let stderr = err_task.await.map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
    (code, stdout, stderr, timed_out, None)
}

// ---------------------------------------------------------------------------
// 构建与运行
// ---------------------------------------------------------------------------

/// 写文件；Rust 后端额外用 rustc 编译到 project/program(.exe)。
/// - cfg：配置（后端、rustc、edition）；files：产物文件；workdir：工作目录。
/// 返回 BuildOutcome；建目录/写文件/编译失败时 ok=false 并填入 error/log。
pub async fn build_project(cfg: &Config, files: &[CodeFile], workdir: &Path) -> BuildOutcome {
    let mut res = BuildOutcome { ok: true, ..Default::default() };
    let proj = workdir.join("project");
    if let Err(e) = std::fs::create_dir_all(&proj) {
        res.error = Some(format!("cannot create project dir {}: {e}", proj.display()));
        res.ok = false;
        return res;
    }
    for f in files {
        let dst = proj.join(&f.path);
        if let Some(parent) = dst.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                res.error = Some(format!("cannot create {}: {e}", parent.display()));
                res.ok = false;
                return res;
            }
        }
        if let Err(e) = std::fs::write(&dst, &f.code) {
            res.error = Some(format!("cannot write {}: {e}", dst.display()));
            res.ok = false;
            return res;
        }
        res.files.push(f.path.clone());
    }

    if cfg.backend == Backend::Rust {
        let entry = cfg.entry_file();
        let exe = proj.join(exe_name());
        let mut cmd = tokio::process::Command::new(&cfg.rustc);
        cmd.arg("--edition")
            .arg(&cfg.rust_edition)
            .arg("-O")
            .arg(entry)
            .arg("-o")
            .arg(&exe)
            .current_dir(&proj);
        // 编译固定给 120 秒，比运行超时更宽松。
        let (code, stdout, stderr, timed_out, err) =
            capture_with_timeout(cmd, "", Duration::from_secs(120)).await;
        res.log = format!("{stdout}{stderr}").trim().to_string();
        let _ = std::fs::write(workdir.join("compile.log"), &res.log);
        if let Some(e) = err {
            res.ok = false;
            res.error = Some(format!("rustc could not be started ({}): {e}", cfg.rustc));
            return res;
        }
        // 非零退出或超时都视为编译失败。
        if timed_out || code != Some(0) {
            res.ok = false;
            return res;
        }
    }
    res
}

/// 运行产物。direct 后端不调用（由 main 直接取 AI stdout）。
/// - cfg：配置（python/rustc、运行超时）；workdir：工作目录；
/// - args：追加到命令行的参数；stdin_data：标准输入。
/// 返回 RunOutcome；direct 后端直接返回默认值。
pub async fn run_built(cfg: &Config, workdir: &Path, args: &[&str], stdin_data: &str) -> RunOutcome {
    let proj = workdir.join("project");
    let mut cmd = match cfg.backend {
        Backend::Python => {
            let mut c = tokio::process::Command::new(&cfg.python);
            c.arg(cfg.entry_file());
            // Windows 上 Python 默认按系统代码页（GBK/cp936）写 stdout，而 harness 用
            // from_utf8_lossy 按 UTF-8 解码（见 capture_with_timeout），中文会错位成乱码。
            // 强制子进程以 UTF-8 输出，从根上消除字节错位；模型侧另有 runtime-context
            // 硬指令要求显式 reconfigure，二者互为保险。
            c.env("PYTHONIOENCODING", "utf-8");
            c
        }
        Backend::Rust => tokio::process::Command::new(proj.join(exe_name())),
        Backend::Direct => return RunOutcome::default(),
    };
    for a in args {
        cmd.arg(a);
    }
    cmd.current_dir(&proj);
    let (code, stdout, stderr, timed_out, err) =
        capture_with_timeout(cmd, stdin_data, Duration::from_secs(cfg.run_timeout_secs.max(1))).await;
    RunOutcome { exit_code: code, stdout, stderr, timed_out, error: err }
}

// ---------------------------------------------------------------------------
// 输出归一化与比对
// ---------------------------------------------------------------------------

/// 归一化输出：统一换行、去掉每行行尾空白与末尾空行，用于 stdout 比对。
pub fn normalize_output(s: &str) -> String {
    let unified = s.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = unified.split('\n').map(|l| l.trim_end().to_string()).collect();
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines.join("\n")
}

/// 按归一化规则比对实际与期望 stdout，返回是否一致。
pub fn outputs_match(actual: &str, expected: &str) -> bool {
    normalize_output(actual) == normalize_output(expected)
}

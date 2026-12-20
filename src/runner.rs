//! 构建并运行 AI 产物：Rust 用 rustc，Python 用解释器，direct 不运行（直接取 AI 输出）。
//! 所有子进程都带超时与输出捕获。

use crate::config::{Backend, Config};
use crate::extract::CodeFile;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Debug, Clone, Default)]
pub struct BuildOutcome {
    pub ok: bool,
    pub log: String,
    pub files: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct RunOutcome {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub error: Option<String>,
}

fn exe_name() -> &'static str {
    if cfg!(windows) { "program.exe" } else { "program" }
}

pub(crate) async fn capture_with_timeout(
    mut cmd: tokio::process::Command,
    stdin_data: &str,
    timeout: Duration,
) -> (Option<i32>, String, String, bool, Option<String>) {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (None, String::new(), String::new(), false, Some(format!("cannot spawn process: {e}"))),
    };

    if let Some(mut stdin_pipe) = child.stdin.take() {
        let data = stdin_data.as_bytes().to_vec();
        tokio::spawn(async move {
            let _ = stdin_pipe.write_all(&data).await;
            let _ = stdin_pipe.shutdown().await;
        });
    }

    let mut out_pipe = child.stdout.take().expect("piped stdout");
    let mut err_pipe = child.stderr.take().expect("piped stderr");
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

/// 写文件；Rust 后端额外用 rustc 编译到 project/program(.exe)。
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
        let (code, stdout, stderr, timed_out, err) =
            capture_with_timeout(cmd, "", Duration::from_secs(120)).await;
        res.log = format!("{stdout}{stderr}").trim().to_string();
        let _ = std::fs::write(workdir.join("compile.log"), &res.log);
        if let Some(e) = err {
            res.ok = false;
            res.error = Some(format!("rustc could not be started ({}): {e}", cfg.rustc));
            return res;
        }
        if timed_out || code != Some(0) {
            res.ok = false;
            return res;
        }
    }
    res
}

/// 运行产物。direct 后端不调用（由 main 直接取 AI stdout）。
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

pub fn normalize_output(s: &str) -> String {
    let unified = s.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = unified.split('\n').map(|l| l.trim_end().to_string()).collect();
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines.join("\n")
}

pub fn outputs_match(actual: &str, expected: &str) -> bool {
    normalize_output(actual) == normalize_output(expected)
}

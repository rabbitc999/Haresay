//! 真实 Lepus 编译器调用器。
//!
//! 本工具现在定位为「翻译器」：前端只做词法/文法门禁，权威语义由真实 Lepus 编译器给出。
//! - `direct` 后端：直接运行编译器，把它的 stdout 当结果输出（用于测试/取 ground truth）。
//! - `rust` / `python` 后端：运行编译器，把其输出作为参考段发给 AI。
//!
//! 调用形式是统一工具链入口的 `lepus run <file>`，源码写到工作目录下的 `.lep` 文件。

use crate::config::Config;
use crate::runner::RunOutcome;
use std::path::Path;
use std::time::Duration;

const SOURCE_FILE: &str = "lepus_input.lep";

// ---------------------------------------------------------------------------
// 编译器可用性探测
// ---------------------------------------------------------------------------

/// 编译器是否可用：路径非空且可执行文件存在（绝对路径或相对路径均检查）。
/// - cfg：全局配置，读取 `lepus` 字段。返回是否可用。
pub fn is_configured(cfg: &Config) -> bool {
    if cfg.lepus.trim().is_empty() {
        return false;
    }
    let p = Path::new(&cfg.lepus);
    if p.is_file() {
        return true;
    }
    // 允许 PATH 中的裸命令名（如 "lepus"）——用 which 风格的浅查找。
    which(&cfg.lepus).is_some()
}

/// 类 which 的浅查找：不含路径分隔符时按 PATHEXT/PATH 逐目录探测可执行文件。
fn which(name: &str) -> Option<std::path::PathBuf> {
    if name.contains(std::path::MAIN_SEPARATOR) || name.contains('/') {
        return None;
    }
    let pathext = if cfg!(windows) {
        std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.BAT;.CMD".into())
    } else {
        String::new()
    };
    let exts: Vec<&str> = if cfg!(windows) {
        pathext.split(';').filter(|e| !e.is_empty()).collect()
    } else {
        vec![""]
    };
    let dirs = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&dirs) {
        for ext in &exts {
            let cand = dir.join(format!("{name}{ext}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// 调用编译器与生成参考段
// ---------------------------------------------------------------------------

/// 运行真实编译器执行源码，返回其退出码 / stdout / stderr / 超时状态。
///
/// - cfg：配置（编译器路径、运行超时）；source：Lepus 源码；
/// - stdin_data：透传给编译器的标准输入；workdir：临时工作目录。
/// - 源码写入 `workdir/lepus_input.lep`，以 `lepus run <file>` 调用，stdin 透传；
/// - 超时用 `[generation].timeout_secs`。
/// 未配置编译器路径、建目录或写文件失败时在 RunOutcome.error 中返回原因，不抛异常。
pub async fn run(
    cfg: &Config,
    source: &str,
    stdin_data: &str,
    workdir: &Path,
) -> RunOutcome {
    if cfg.lepus.trim().is_empty() {
        return RunOutcome {
            error: Some(
                "Lepus compiler path is not configured; set [target].lepus in config.toml or pass --lepus <path>".into(),
            ),
            ..Default::default()
        };
    }

    if let Err(e) = std::fs::create_dir_all(workdir) {
        return RunOutcome {
            error: Some(format!("cannot create workdir {}: {e}", workdir.display())),
            ..Default::default()
        };
    }
    // 统一写固定文件名，编译器入口总是 lepus_input.lep。
    let src_path = workdir.join(SOURCE_FILE);
    if let Err(e) = std::fs::write(&src_path, source) {
        return RunOutcome {
            error: Some(format!("cannot write lepus source {}: {e}", src_path.display())),
            ..Default::default()
        };
    }
    // 额外留一份便于人工排查输入。
    let _ = std::fs::write(workdir.join("compiler_input.lep"), source);

    let mut cmd = tokio::process::Command::new(&cfg.lepus);
    // 统一工具链入口：lepus run <file>。
    cmd.arg("run").arg(&src_path).current_dir(workdir);
    let (code, stdout, stderr, timed_out, err) = crate::runner::capture_with_timeout(
        cmd,
        stdin_data,
        Duration::from_secs(cfg.run_timeout_secs.max(1)),
    )
    .await;
    RunOutcome { exit_code: code, stdout, stderr, timed_out, error: err }
}

/// 把编译器输出拼成发给 AI 的参考段（不稳定区，随源码变化）。
/// - run：编译器运行结果；cfg：配置（当前仅用于签名兼容）。
/// 返回 Markdown 参考段；编译器未配置或启动失败时返回失败说明，不阻塞翻译。
///
/// 参考段只读取 `RunOutcome` 的 Option/String 字段，不访问任何集合下标，
/// 因此编译器超时、崩溃或输出为空时都能安全拼装提示词。
pub fn reference_section(run: &RunOutcome, cfg: &Config) -> String {
    if let Some(e) = &run.error {
        return format!(
            "\n\n## 四、Lepus 编译器参考输出\n\n（编译器调用失败：{e}）\n"
        );
    }
    let mut s = String::new();
    s.push_str("\n\n## 四、Lepus 编译器参考输出（ground truth）\n\n");
    s.push_str("以下由真实 Lepus 编译器执行同一份源码得到，供你核对翻译行为，不要照抄为最终答案：\n\n");
    s.push_str(&format!("- exit code: {:?}\n", run.exit_code));
    if run.timed_out {
        s.push_str("- 执行超时\n");
    }
    s.push_str("- stdout:\n```text\n");
    s.push_str(run.stdout.trim_end());
    s.push_str("\n```\n");
    if !run.stderr.trim().is_empty() {
        s.push_str("- stderr:\n```text\n");
        s.push_str(run.stderr.trim_end());
        s.push_str("\n```\n");
    }
    // cfg 目前不参与参考段内容，仅保留参数以兼容调用方。
    let _ = cfg;
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试：清空编译器路径后 is_configured 应为 false。
    #[test]
    fn unconfigured_compiler_returns_error() {
        let mut cfg = crate::config::load(&std::collections::HashMap::new()).unwrap();
        cfg.lepus.clear();
        assert!(!is_configured(&cfg));
    }

    /// 测试：参考段应包含编译器 stdout 与 ground truth 标记。
    #[test]
    fn reference_section_includes_stdout() {
        let cfg = crate::config::load(&std::collections::HashMap::new()).unwrap();
        let run = RunOutcome {
            exit_code: Some(0),
            stdout: "hello\n".into(),
            ..Default::default()
        };
        let s = reference_section(&run, &cfg);
        assert!(s.contains("hello"));
        assert!(s.contains("ground truth"));
    }
}

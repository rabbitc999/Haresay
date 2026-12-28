//! 从 AI 回复中提取产物。
//!
//! - rust/python 后端：fenced 代码块 + 一个 ```tests JSON 块（与原 harness 一致）。
//!   single 模式一个代码块写到入口路径；project 模式每个块带相对路径标签。
//! - direct 后端：AI 直接给出结果，支持从纯文本或 ```text / ```output / ``` 块中提取 stdout；
//!   不要求 tests 块。

use crate::config::{Backend, Mode};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// 提取结果模型
// ---------------------------------------------------------------------------

/// 一个产物源文件：相对路径 + 代码正文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeFile {
    /// 经过安全校验的相对路径，始终留在项目目录内。
    pub path: String,
    /// 该文件对应的完整源码正文。
    pub code: String,
}

/// 一条测试：名称、标准输入、期望标准输出。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TestSpec {
    /// 测试名；AI 省略时按序号补 `test N`。
    #[serde(default)]
    pub name: String,
    /// 传给程序的标准输入，可为空串。
    #[serde(default)]
    pub stdin: String,
    /// 程序在该输入下应当打印的标准输出。
    pub expected_stdout: String,
}

/// 提取结果：源文件、测试列表以及是否含 tests 块。
#[derive(Debug, Clone)]
pub struct ExtractedProgram {
    /// 写入工作目录的源文件列表。
    pub files: Vec<CodeFile>,
    /// 从唯一 ```tests 块解析出的测试列表。
    pub tests: Vec<TestSpec>,
    /// 回复里是否出现过 tests 块（用于区分“没有要求”与“空数组”）。
    pub has_tests_block: bool,
}

/// direct 后端的结果：AI 给出的 stdout 文本。
#[derive(Debug, Clone)]
pub struct DirectOutput {
    /// 从围栏块或纯文本中提取出的 stdout。
    pub stdout: String,
}

// ---------------------------------------------------------------------------
// 围栏块扫描与路径校验
// ---------------------------------------------------------------------------

/// 解析出的原始围栏块：info 首词、语言、可选路径与正文。
#[derive(Debug, Clone)]
struct RawBlock {
    info_first: String,
    lang: Option<Backend>,
    path: Option<String>,
    body: String,
}

/// 从围栏 info 首词识别后端语言；不认识返回 None。
fn block_lang(token: &str) -> Option<Backend> {
    // 标签大小写不敏感。
    let t = token.to_ascii_lowercase();
    if t.contains("rust") || t == "rs" {
        Some(Backend::Rust)
    } else if t.contains("python") || t == "py" || t == "py3" {
        Some(Backend::Python)
    } else {
        None
    }
}

/// 返回各后端的默认入口文件路径；direct 无文件产物，返回空串。
fn default_entry(backend: Backend) -> &'static str {
    match backend {
        Backend::Rust => "src/main.rs",
        Backend::Python => "main.py",
        Backend::Direct => "",
    }
}

/// 判断 info 首词是否为 tests 块标签（兼容多种常见写法）。
fn is_tests_tag(token: &str) -> bool {
    matches!(
        token.to_ascii_lowercase().as_str(),
        "tests" | "test" | "testcases" | "test-cases" | "tests-json" | "tests_json"
    )
}

/// 判断 info 首词是否为非代码标签，避免把 JSON/文本误当源码。
fn is_non_code_tag(token: &str) -> bool {
    matches!(
        token.to_ascii_lowercase().as_str(),
        "json" | "text" | "txt" | "output" | "stdout" | "result" | "bash" | "sh" | "shell" |
        "toml" | "yaml" | "md" | "markdown"
    )
}

/// 扫描全文 ``` 围栏块，解析语言/路径标签并收集非空正文。
///
/// 逐行通过 `get` 访问，遇到未闭合围栏时直接消费到文末；
/// 这样任意畸形回复都不会触发下标越界。
fn parse_blocks(raw: &str) -> Vec<RawBlock> {
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    // 统一换行，避免 CRLF 残留干扰围栏匹配。
    let lines: Vec<&str> = text.split('\n').collect();
    let mut blocks = Vec::new();
    let mut i = 0;
    while let Some(&line) = lines.get(i) {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            let info = rest.trim();
            let mut tokens = info.split_whitespace();
            let first = tokens.next().unwrap_or("").trim_matches(|c| c == '"' || c == '\'').to_string();
            let lang = block_lang(&first);
            // 路径标签：含 . 或 / 且不含 =，兼容引号/逗号包裹。
            let path = tokens
                .map(|t| t.trim_matches(|c| c == '"' || c == '\'' || c == ','))
                .find(|t| !t.is_empty() && (t.contains('.') || t.contains('/')) && !t.contains('='))
                .map(|t| t.to_string());
            let mut body = String::new();
            let mut j = i + 1;
            let mut closed = false;
            while let Some(&inner) = lines.get(j) {
                if inner.trim_start().starts_with("```") {
                    closed = true;
                    break;
                }
                body.push_str(inner);
                body.push('\n');
                j += 1;
            }
            let body = body.trim_matches('\n').to_string();
            // 空块直接丢弃，避免被误判为代码。
            if !body.trim().is_empty() {
                blocks.push(RawBlock { info_first: first, lang, path, body });
            }
            i = if closed { j + 1 } else { lines.len() };
        } else {
            i += 1;
        }
    }
    blocks
}

/// 校验并规范化相对路径：拒绝绝对路径、盘符、`..` 与非法字符，防止写出项目目录。
fn safe_relative_path(path: &str) -> Result<String, String> {
    let p = path.replace('\\', "/");
    let p = p.trim();
    if p.is_empty() {
        return Err("empty file path".to_string());
    }
    // 拒绝 Unix 绝对路径与 Windows 盘符。
    if p.starts_with('/') || p.contains(':') {
        return Err(format!("file path `{p}` must be relative (no drive letter, no leading `/`)"));
    }
    let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    // 拒绝目录穿越，所有产物必须留在项目目录内。
    if parts.is_empty() || parts.iter().any(|s| *s == "..") {
        return Err(format!("file path `{p}` must stay inside the project (no `..`)"));
    }
    if parts.iter().any(|s| {
        s.contains('*') || s.contains('?') || s.contains('"') || s.contains('<') || s.contains('>') || s.contains('|')
    }) {
        return Err(format!("file path `{p}` contains characters that are not allowed"));
    }
    Ok(parts.join("/"))
}

/// 解析 tests 块的 JSON 数组。
/// - body：块正文；min_tests / max_tests：用例数量上下界。
/// 返回测试列表；JSON 非法或数量越界时返回 (状态, 原因)。
fn parse_tests_block(body: &str, min_tests: usize, max_tests: usize) -> Result<Vec<TestSpec>, (String, String)> {
    let mut tests: Vec<TestSpec> = serde_json::from_str(body).map_err(|e| {
        (
            "tests_error".to_string(),
            format!("the ```tests block is not a valid JSON array of test objects: {e}"),
        )
    })?;
    if tests.len() < min_tests {
        return Err((
            "tests_error".to_string(),
            format!("the ```tests block has {} test(s); at least {} are required", tests.len(), min_tests),
        ));
    }
    if tests.len() > max_tests {
        return Err((
            "tests_error".to_string(),
            format!("the ```tests block has {} test(s); at most {} are allowed", tests.len(), max_tests),
        ));
    }
    // 缺失名字时按序号补 `test N`，保证报告可读。
    for (i, t) in tests.iter_mut().enumerate() {
        if t.name.trim().is_empty() {
            t.name = format!("test {}", i + 1);
        }
    }
    Ok(tests)
}

// ---------------------------------------------------------------------------
// 按后端提取产物
// ---------------------------------------------------------------------------

/// 提取 rust/python 代码块 + tests。
/// - raw：AI 原始回复；backend / mode：目标后端与单文件/工程模式；
/// - min_project_files：工程模式最少文件数；tests_required：是否必须有 tests 块；
/// - min_tests / max_tests：用例数量上下界。
/// 返回 ExtractedProgram；格式不符时返回 (状态, 原因)。
pub fn extract_program(
    raw: &str,
    backend: Backend,
    mode: Mode,
    min_project_files: usize,
    tests_required: bool,
    min_tests: usize,
    max_tests: usize,
) -> Result<ExtractedProgram, (String, String)> {
    let blocks = parse_blocks(raw);

    let test_blocks: Vec<&RawBlock> = blocks.iter().filter(|b| is_tests_tag(&b.info_first)).collect();
    // 用切片模式匹配区分「无 tests 块 / 恰好一个 / 多个」，避免按下标取元素。
    let (tests, has_tests_block) = match test_blocks.as_slice() {
        [] => {
            if tests_required {
                return Err((
                    "tests_error".to_string(),
                    format!(
                        "the reply has no ```tests block; a JSON array of at least {min_tests} test cases \
                         ({{\"name\", \"stdin\", \"expected_stdout\"}}) is required"
                    ),
                ));
            }
            (Vec::new(), false)
        }
        [only] => (parse_tests_block(&only.body, min_tests, max_tests)?, true),
        many => {
            return Err((
                "tests_error".to_string(),
                format!("found {} ```tests blocks; exactly one JSON array is expected", many.len()),
            ));
        }
    };

    // 排除 tests 与非代码标签，只保留目标后端或未标注语言的块。
    let candidates: Vec<&RawBlock> = blocks
        .iter()
        .filter(|b| !is_tests_tag(&b.info_first) && !is_non_code_tag(&b.info_first))
        .filter(|b| b.lang.is_none() || b.lang == Some(backend))
        .collect();

    if candidates.is_empty() {
        return Err((
            "no_code".to_string(),
            format!("the reply contained no source code block for the requested backend ({})", backend.name()),
        ));
    }

    let files: Vec<CodeFile> = match mode {
        Mode::Single => {
            let chosen = candidates
                .iter()
                .find(|b| b.lang == Some(backend))
                .or_else(|| candidates.first())
                .copied();
            let Some(chosen) = chosen else {
                return Err((
                    "no_code".to_string(),
                    format!("the reply contained no source code block for the requested backend ({})", backend.name()),
                ));
            };
            vec![CodeFile { path: default_entry(backend).to_string(), code: chosen.body.clone() }]
        }
        // 工程模式：每个块都要带相对路径，重复路径后写覆盖前写。
        Mode::Project => {
            let entry = default_entry(backend);
            let mut out: Vec<CodeFile> = Vec::new();
            for b in &candidates {
                let raw_path = match &b.path {
                    Some(p) => p.clone(),
                    None => {
                        return Err((
                            "structure_error".to_string(),
                            format!(
                                "project mode needs every block tagged with its relative file path, e.g. ```{} {} — one block had no path",
                                backend.name(), entry
                            ),
                        ));
                    }
                };
                let path = safe_relative_path(&raw_path).map_err(|e| ("structure_error".to_string(), e))?;
                if let Some(existing) = out.iter_mut().find(|f| f.path == path) {
                    existing.code = b.body.clone();
                } else {
                    out.push(CodeFile { path, code: b.body.clone() });
                }
            }
            let min = min_project_files.max(1);
            if out.len() < min {
                return Err((
                    "structure_error".to_string(),
                    format!(
                        "project mode needs at least {min} source files, but the reply contained {} ({})",
                        out.len(),
                        out.iter().map(|f| f.path.as_str()).collect::<Vec<_>>().join(", ")
                    ),
                ));
            }
            if !out.iter().any(|f| f.path == entry) {
                return Err((
                    "structure_error".to_string(),
                    format!(
                        "project mode needs the entry file `{entry}` (with its own ```{} {entry} block); files given: {}",
                        backend.name(),
                        out.iter().map(|f| f.path.as_str()).collect::<Vec<_>>().join(", ")
                    ),
                ));
            }
            out
        }
    };

    Ok(ExtractedProgram { files, tests, has_tests_block })
}

/// 提取 direct 后端的 stdout：优先取 ```text/```output/```stdout/``` 块，否则取整段文本。
/// - raw：AI 原始回复。返回 DirectOutput；完全无内容时返回 no_result 错误。
pub fn extract_direct(raw: &str) -> Result<DirectOutput, (String, String)> {
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut i = 0;
    while let Some(&line) = lines.get(i) {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            let info = rest.trim().to_ascii_lowercase();
            let first = info.split_whitespace().next().unwrap_or("").to_string();
            if first.is_empty() || matches!(first.as_str(), "text" | "txt" | "output" | "stdout" | "result" | "plain") {
                let mut body = String::new();
                let mut j = i + 1;
                while let Some(&inner) = lines.get(j) {
                    if inner.trim_start().starts_with("```") {
                        break;
                    }
                    body.push_str(inner);
                    body.push('\n');
                    j += 1;
                }
                let body = body.trim_end_matches('\n').to_string();
                if !body.trim().is_empty() {
                    return Ok(DirectOutput { stdout: body });
                }
            }
            i += 1;
        } else {
            i += 1;
        }
    }
    // 没有代码块：整段作为结果，去掉外围空行。
    let stdout = text.trim_matches('\n').to_string();
    if stdout.trim().is_empty() {
        return Err(("no_result".to_string(), "the reply contained no output".to_string()));
    }
    Ok(DirectOutput { stdout })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD_TESTS: &str = "```tests\n[{\"name\":\"a\",\"stdin\":\"\",\"expected_stdout\":\"1\"},{\"name\":\"b\",\"stdin\":\"\",\"expected_stdout\":\"2\"}]\n```";

    /// 测试：单个 rust 代码块 + tests 块能正确提取。
    #[test]
    fn single_rust_block_plus_tests() {
        let raw = format!("```rust\nfn main() {{}}\n```\n{GOOD_TESTS}");
        let p = extract_program(&raw, Backend::Rust, Mode::Single, 2, true, 2, 8).unwrap();
        assert_eq!(p.files.len(), 1);
        assert_eq!(p.files[0].path, "src/main.rs");
        assert_eq!(p.tests.len(), 2);
    }

    /// 测试：单个 python 代码块能正确提取。
    #[test]
    fn single_python_block_plus_tests() {
        let raw = format!("```python\nprint(1)\n```\n{GOOD_TESTS}");
        let p = extract_program(&raw, Backend::Python, Mode::Single, 2, true, 2, 8).unwrap();
        assert_eq!(p.files[0].path, "main.py");
    }

    /// 测试：语言标签与目标后端不符时返回 no_code。
    #[test]
    fn wrong_backend_is_no_code() {
        let raw = format!("```python\nprint(1)\n```\n{GOOD_TESTS}");
        let err = extract_program(&raw, Backend::Rust, Mode::Single, 2, true, 2, 8).unwrap_err();
        assert_eq!(err.0, "no_code");
    }

    /// 测试：direct 模式优先取围栏中的输出。
    #[test]
    fn direct_extracts_fenced_output() {
        let out = extract_direct("结果如下：\n```text\n5050\n```\n").unwrap();
        assert_eq!(out.stdout, "5050");
    }

    /// 测试：direct 模式无围栏时取整段纯文本。
    #[test]
    fn direct_extracts_plain_text() {
        let out = extract_direct("5050\n").unwrap();
        assert_eq!(out.stdout, "5050");
    }

    /// 测试：工程模式多文件 rust 代码块能正确提取。
    #[test]
    fn project_multifile_rust_with_tests() {
        let raw = format!(
            "```rust src/main.rs\nmod math;\nfn main() {{}}\n```\n\
             ```rust src/math.rs\npub fn s() {{}}\n```\n{GOOD_TESTS}"
        );
        let p = extract_program(&raw, Backend::Rust, Mode::Project, 2, true, 2, 8).unwrap();
        assert_eq!(p.files.len(), 2);
        assert_eq!(p.files[0].path, "src/main.rs");
    }
}

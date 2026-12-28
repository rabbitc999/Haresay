//! Lepus 模块系统：解析 `import`，加载模块源码，提取可见符号。
//!
//! 分区策略（配合 prompt 缓存）：
//!   - `std::core` → 稳定区：手写固化的 `prompts/core_api.md`，所有请求都一样，
//!     放 system prompt 前缀（像 Rust std 文档一样人工维护，不从源码生成）。
//!   - 用户 import 的其他模块 → 不稳定区：随源码变化，拼接进用户消息。
//!
//! 符号提取参考原工程 `lepus_module.hpp` 的 `module`/`import` 指令解析：
//! 模块源码以 `module X::Y;` 开头，公开符号是顶层的 fn/struct/enum/trait/
//! opcode/interface/全局变量/宏定义，调用方用 `X::Y::name` 限定访问。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// 模块数据模型
// ---------------------------------------------------------------------------

/// 已加载模块：名字、源码、来源路径与顶层可见符号。
#[derive(Clone, Debug)]
pub struct Module {
    /// 模块路径名，如 `std::core`。
    pub name: String,
    /// 模块源码正文；读取失败时为空串。
    pub source: String,
    /// 磁盘上的实际路径；内嵌或读取失败时为 None。
    pub path: Option<PathBuf>,
    /// 排序去重后的顶层可见符号列表。
    pub symbols: Vec<String>,
}

// ---------------------------------------------------------------------------
// import / module 指令解析
// ---------------------------------------------------------------------------

/// 从源码里解析 `import X::Y;` 声明（参考原工程 lepus_module.hpp 的 directive）。
/// 去掉注释与字符串内容后按分号切分，只认行首的 `import <module-path>;`。
/// - source：Lepus 源码。返回模块路径列表；注释与字符串里的 import 会被忽略。
pub fn parse_imports(source: &str) -> Vec<String> {
    // 先屏蔽注释与字符串，避免其中的 `import` 被误认。
    let visible = mask_comments_and_strings(source);
    let mut out = Vec::new();
    for stmt in visible.split(';') {
        let t = stmt.trim();
        if let Some(rest) = t.strip_prefix("import") {
            if rest.starts_with(char::is_whitespace) {
                let name = rest.trim();
                if is_module_path(name) {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

/// 从源码里解析 `module X::Y;` 声明，返回模块路径或 None。
#[allow(dead_code)] // 供将来校验模块名与 import 匹配
pub fn parse_module_name(source: &str) -> Option<String> {
    let visible = mask_comments_and_strings(source);
    for stmt in visible.split(';') {
        let t = stmt.trim();
        if let Some(rest) = t.strip_prefix("module") {
            if rest.starts_with(char::is_whitespace) {
                let name = rest.trim();
                if is_module_path(name) {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

/// 校验模块路径：`a` / `a::b` / `std::core`，每段必须是合法标识符。
fn is_module_path(s: &str) -> bool {
    if s.is_empty() { return false; }
    s.split("::").all(|part| {
        let mut ch = part.chars();
        match ch.next() {
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
            _ => return false,
        }
        ch.all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// 把注释与字符串内容替换成空格（保留长度与换行），便于词法可见的头部解析。
fn mask_comments_and_strings(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = chars.clone();
    let n = chars.len();
    let mut blank = |i: usize| {
        if let Some(slot) = out.get_mut(i) {
            *slot = ' ';
        }
    };
    let mut i = 0;
    // 用空格替换原字符，保持长度与行列不变；读写都走 get/get_mut，杜绝下标越界。
    while i < n {
        let c = chars.get(i).copied();
        let next = chars.get(i + 1).copied();
        if c == Some('/') && next == Some('/') {
            while let Some(&ch) = chars.get(i) {
                if ch == '\n' { break; }
                blank(i);
                i += 1;
            }
        } else if c == Some('/') && next == Some('*') {
            blank(i);
            blank(i + 1);
            i += 2;
            while let Some(&ch) = chars.get(i) {
                if ch == '*' && chars.get(i + 1) == Some(&'/') {
                    blank(i);
                    blank(i + 1);
                    i += 2;
                    break;
                }
                if ch != '\n' { blank(i); }
                i += 1;
            }
        } else if c == Some('"') || c == Some('\'') {
            let quote = c;
            blank(i);
            i += 1;
            while let Some(&ch) = chars.get(i) {
                if ch == '\\' {
                    blank(i);
                    if chars.get(i + 1).is_some() {
                        blank(i + 1);
                        i += 2;
                    } else {
                        i += 1;
                    }
                    continue;
                }
                if Some(ch) == quote { blank(i); i += 1; break; }
                if ch != '\n' { blank(i); }
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out.into_iter().collect()
}

// ---------------------------------------------------------------------------
// 可见符号提取
// ---------------------------------------------------------------------------

/// 提取模块顶层可见符号（函数/类型/opcode/trait/全局变量/宏）。
/// 只取顶层（花括号深度 0）的声明，且跳过 `__` 开头的内部符号。
/// - source：模块源码。返回排序去重后的符号名列表；只取花括号深度 0 的声明。
pub fn extract_symbols(source: &str) -> Vec<String> {
    let visible = mask_comments_and_strings(source);
    let mut syms = BTreeSet::new();
    // 只取花括号深度为 0 的顶层声明。
    let mut depth = 0i32;
    let lines: Vec<&str> = visible.lines().collect();
    for line in lines {
        let t = line.trim();
        if depth == 0 {
            if let Some(name) = declaration_name(t) {
                if !name.starts_with("__") {
                    syms.insert(name.to_string());
                }
            }
        }
        for c in line.chars() {
            if c == '{' { depth += 1; }
            if c == '}' { depth -= 1; }
        }
    }
    syms.into_iter().collect()
}

/// 从一行顶层声明里提取名字。
fn declaration_name(line: &str) -> Option<String> {
    let mut words = line.split_whitespace();
    let first = words.next()?;
    let name_candidate: Option<&str> = match first {
        // `inline fn foo` / `unsafe fn foo` / `export fn foo` 等：跳过修饰符再看关键字
        "inline" | "unsafe" | "export" | "const" | "static" => {
            let second = words.next()?;
            if is_decl_keyword(second) { words.next() } else { None }
        }
        // `fn foo` / `struct Foo` / `opcode String` / `$macro NAME` 等
        k if is_decl_keyword(k) || k == "$macro" || k == "$replace" => words.next(),
        // 全局变量：`int64 name = ...` / `String name;` —— 类型名后跟标识符
        t if is_type_name(t) => words.next(),
        _ => None,
    };
    let name = name_candidate?;
    // 只保留标识符主体（去掉泛型 `<...>`、参数表 `(`、数组 `[` 等后缀）
    let clean: String = name.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if clean.is_empty() { None } else { Some(clean) }
}

/// 判断是否为声明关键字（fn/struct/enum/trait/interface/opcode/type）。
fn is_decl_keyword(s: &str) -> bool {
    matches!(s, "fn" | "struct" | "enum" | "trait" | "interface" | "opcode" | "type")
}

/// 判断是否为内建类型名，或大写开头的自定义类型名。
fn is_type_name(s: &str) -> bool {
    matches!(s,
        "int8" | "int16" | "int32" | "int64" | "uint8" | "uint16" | "uint32" | "uint64"
        | "float32" | "float64" | "bool" | "char" | "byte" | "void" | "String" | "List"
        | "Map" | "Set" | "Option" | "Result" | "Iterator" | "Range" | "Any" | "cell"
        | "arc" | "weak" | "atom" | "rwlock")
        || (s.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false))
}

// ---------------------------------------------------------------------------
// 模块定位与加载
// ---------------------------------------------------------------------------

/// 模块路径 → 候选文件路径（相对搜索路径），支持 `a::b` → `a/b.lep` 与 `a/b/mod.lep`。
pub fn module_file_candidates(name: &str) -> Vec<PathBuf> {
    let rel = name.replace("::", "/");
    vec![
        PathBuf::from(format!("{}.lep", rel)),
        PathBuf::from(format!("{}/mod.lep", rel)),
    ]
}

/// 在搜索路径里定位模块文件，返回第一个存在的候选路径。
pub fn locate_module(name: &str, search_dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in search_dirs {
        for cand in module_file_candidates(name) {
            let p = dir.join(&cand);
            if p.is_file() { return Some(p); }
        }
    }
    None
}

/// 加载一个模块：读源码 + 提取顶层可见符号；读文件失败时按空源码处理。
///
/// 模块内容属于提示词的不稳定区，缺失或不可读时只降级为空源码，
/// 不会影响主请求的组装，也不会因为文件系统异常中断整个翻译流程。
pub fn load_module(name: &str, path: &Path) -> Module {
    let source = std::fs::read_to_string(path).unwrap_or_default();
    let symbols = extract_symbols(&source);
    Module { name: name.to_string(), source, path: Some(path.to_path_buf()), symbols }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试：能解析 import 且忽略注释中的假 import。
    #[test]
    fn parses_imports() {
        let src = "import std::core;\nimport a::b;\n// import fake;\nfn main() {}\n";
        let imports = parse_imports(src);
        assert!(imports.contains(&"std::core".to_string()));
        assert!(imports.contains(&"a::b".to_string()));
        assert!(!imports.iter().any(|s| s.contains("fake")));
    }

    /// 测试：能解析 module 声明。
    #[test]
    fn parses_module_name() {
        assert_eq!(parse_module_name("module a::b;\nfn main() {}"), Some("a::b".to_string()));
    }

    /// 测试：能提取顶层符号并跳过双下划线内部符号。
    #[test]
    fn extracts_symbols() {
        let src = "module m;\nfn foo() {}\nstruct Bar { int64 x; }\nunsafe fn __internal() {}\n";
        let syms = extract_symbols(src);
        assert!(syms.contains(&"foo".to_string()));
        assert!(syms.contains(&"Bar".to_string()));
        assert!(!syms.iter().any(|s| s.starts_with("__")));
    }
}

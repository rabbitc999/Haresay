//! Lepus 严格语法检查器（HareParse IELR(1) 生成，零外部依赖）。
//!
//! 由 `grammar/lepus_check.gram`（从官方 lepus.gram 剥离语义动作得到）生成。
//! 只做语法检验，不建语义、不生成代码。

#![allow(unused_variables, unused_mut, dead_code)]

#[allow(dead_code)]
mod token;
#[allow(dead_code)]
mod parser;

use parser::{Parser, ParserError};

/// 语法错误：带行列号与可读信息。
#[derive(Clone, Debug)]
pub struct SyntaxError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// 严格语法检验：成功返回 Ok(())，失败返回首个语法错误。
pub fn check(source: &str) -> Result<(), SyntaxError> {
    let mut engine = Parser::new();
    match engine.run_text(source) {
        Ok(()) => Ok(()),
        Err(failure) => {
            let e: Option<SyntaxError> = failure.first().map(as_syntax_error);
            Err(e.unwrap_or_else(|| SyntaxError {
                line: 0,
                column: 0,
                message: format!("语法错误：{}", parser::status_name(failure.status)),
            }))
        }
    }
}

fn as_syntax_error(e: &ParserError) -> SyntaxError {
    SyntaxError {
        line: e.line as usize,
        column: e.column as usize,
        message: if e.message.is_empty() {
            format!("语法错误（code={}）", e.code)
        } else {
            e.message.clone()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_program() {
        assert!(check("fn main() { int64 x = 1; }\n").is_ok());
    }

    #[test]
    fn rejects_missing_brace() {
        let e = check("fn main() { int64 x = 1;\n").unwrap_err();
        assert!(e.line >= 1);
        assert!(!e.message.is_empty());
    }
}

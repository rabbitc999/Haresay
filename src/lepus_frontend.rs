//! Lepus 前端：词法分析 + 轻量文法检查。
//!
//! 这是整条流水线的“前端”：只负责回答“这份源码在词法/文法上是否合法”，
//! 并把源码切分成结构化的词法 Token 流。**不做**语义分析、类型检查或代码
//! 生成——把 Lepus 翻译成 Rust 的是后面的 AI（“后端”）。
//!
//! 设计目标：
//!   - 错误信息带 行:列，像真正的编译器一样可读；
//!   - Token 流可序列化进提示词，让 AI 拿到比原始字符串更规整的输入；
//!   - 保持克制：只的检查确定的词法/结构错误，宁可放过也不误报合法程序。

use std::fmt::Write as _;

// ---------------------------------------------------------------------------
// 数据模型
// ---------------------------------------------------------------------------

/// 词法 Token 类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// 控制流与声明关键字，如 `fn`、`if`、`return`。
    Keyword,
    /// 内建类型名，如 `int64`、`String`。
    Type,
    /// 用户自定义标识符。
    Ident,
    /// 十进制或十六进制整数字面量。
    IntLit,
    /// 浮点字面量（含指数写法）。
    FloatLit,
    /// 双引号字符串字面量。
    StringLit,
    /// 单引号字符字面量。
    CharLit,
    /// 单字符或双字符运算符。
    Op,
    /// 括号、分号、逗号等标点符号。
    Punct,
    /// `#` / `@` 引导的属性、导出指令。
    Attribute,
    /// `$name` / `$!FLAG` 宏关键字与宏调用。
    Macro,
    /// 行注释与块注释。
    Comment,
    /// 源码结尾标记。
    Eof,
}

impl TokenKind {
    /// 返回该类别的短标签（KW/TYPE/IDENT/...），用于 Token 流渲染。
    pub fn label(self) -> &'static str {
        match self {
            TokenKind::Keyword => "KW",
            TokenKind::Type => "TYPE",
            TokenKind::Ident => "IDENT",
            TokenKind::IntLit => "INT",
            TokenKind::FloatLit => "FLOAT",
            TokenKind::StringLit => "STRING",
            TokenKind::CharLit => "CHAR",
            TokenKind::Op => "OP",
            TokenKind::Punct => "PUNCT",
            TokenKind::Attribute => "ATTR",
            TokenKind::Macro => "MACRO",
            TokenKind::Comment => "COMMENT",
            TokenKind::Eof => "EOF",
        }
    }
}

/// 一个词法 Token：类别、词素与行列位置。
#[derive(Clone, Debug)]
pub struct Token {
    /// 词法类别。
    pub kind: TokenKind,
    /// 源码中的原始词素（EOF 为空串）。
    pub text: String,
    /// 起始行号，从 1 开始。
    pub line: usize,
    /// 起始列号，从 1 开始。
    pub col: usize,
}

/// 编译风格诊断：行号、列号与消息。
#[derive(Clone, Debug)]
pub struct Diagnostic {
    /// 诊断所在行号，从 1 开始。
    pub line: usize,
    /// 诊断所在列号，从 1 开始。
    pub col: usize,
    /// 可直接展示给用户的错误说明。
    pub message: String,
}

impl Diagnostic {
    /// 渲染为 `lepus:行:列: error: 消息`。
    pub fn render(&self) -> String {
        format!("lepus:{}:{}: error: {}", self.line, self.col, self.message)
    }
}

/// 前端成功输出：Token 流、行列统计与符号表。
#[derive(Clone, Debug)]
pub struct FrontendOutput {
    /// 完整 Token 流，末尾含一个 Eof token。
    pub tokens: Vec<Token>,
    /// 源码总行数，空源码按 1 行计。
    pub line_count: usize,
    /// 有效词法 Token 数量，不含注释与 EOF。
    pub token_count: usize,
    /// 符号与作用域分析结果（高级认字先生）：名字绑定，不含类型。
    pub symbols: crate::lepus_symbols::SymbolTable,
}

/// 前端分析结果：成功携带 Token 流，失败携带带行列号的诊断列表。
pub type FrontendResult = Result<FrontendOutput, Vec<Diagnostic>>;

// ---------------------------------------------------------------------------
// 关键字与内置类型
// ---------------------------------------------------------------------------

/// 词法识别用的 Lepus 关键字表。
const KEYWORDS: &[&str] = &[
    "fn", "let", "mut", "const", "if", "else", "while", "for", "in", "return",
    "struct", "enum", "trait", "interface", "impl", "import", "as", "is",
    "match", "switch", "case", "default", "break", "continue", "true", "false",
    "null", "new", "self", "this", "panic", "assert", "move", "ref", "where",
];

/// 词法识别用的 Lepus 内建类型名表。
const TYPES: &[&str] = &[
    "int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64",
    "float32", "float64", "bool", "char", "byte", "void", "any", "String",
    "List", "Map", "Set", "Option", "Result", "Iterator", "Range",
];

// ---------------------------------------------------------------------------
// 词法分析器
// ---------------------------------------------------------------------------

/// 字符级词法扫描器，维护当前位置与行列号。
struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
}

impl Lexer {
    /// 从源码创建扫描器，初始位置 0，行列均为 1。
    fn new(src: &str) -> Self {
        Self { chars: src.chars().collect(), pos: 0, line: 1, col: 1 }
    }
    /// 是否已扫描到源码末尾。
    fn eof(&self) -> bool {
        self.pos >= self.chars.len()
    }
    /// 查看当前字符但不前进。
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }
    /// 查看下一个字符但不前进，用于识别双字符运算符。
    fn peek2(&self) -> Option<char> {
        self.chars.get(self.pos + 1).copied()
    }
    /// 消费当前字符，并在换行时重置列号、递增行号。
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }
    /// 在当前位置生成一条诊断。
    fn diag(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic { line: self.line, col: self.col, message: message.into() }
    }
}

/// 把源码切成 Token 流。词法层错误（未闭合字面量/非法字符）随 Token 一起返回。
/// - source：Lepus 源码。返回 (Token 列表, 诊断列表)；末尾追加一个 Eof token。
pub fn lex(source: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lx = Lexer::new(source);
    let mut tokens = Vec::new();
    let mut errors = Vec::new();

    while !lx.eof() {
        // 用模式匹配取当前字符，不假设 peek 必然成功。
        let Some(c) = lx.peek() else { break; };

        // 空白
        if c.is_whitespace() {
            lx.bump();
            continue;
        }
        let (line, col) = (lx.line, lx.col);

        // 行注释 // ...
        if c == '/' && lx.peek2() == Some('/') {
            let mut s = String::new();
            while let Some(ch) = lx.peek() {
                if ch == '\n' {
                    break;
                }
                s.push(ch);
                lx.bump();
            }
            tokens.push(Token { kind: TokenKind::Comment, text: s, line, col });
            continue;
        }

        // 块注释 /* ... */
        if c == '/' && lx.peek2() == Some('*') {
            lx.bump();
            lx.bump();
            let mut s = String::from("/*");
            let mut closed = false;
            while let Some(ch) = lx.peek() {
                if ch == '*' && lx.peek2() == Some('/') {
                    lx.bump();
                    lx.bump();
                    s.push_str("*/");
                    closed = true;
                    break;
                }
                s.push(ch);
                lx.bump();
            }
            if !closed {
                errors.push(Diagnostic { line, col, message: "未闭合的块注释 `/* ... */`".into() });
            }
            tokens.push(Token { kind: TokenKind::Comment, text: s, line, col });
            continue;
        }

        // 字符串字面量 "..."
        if c == '"' {
            lx.bump();
            let mut s = String::from("\"");
            let mut closed = false;
            while let Some(ch) = lx.peek() {
                if ch == '\n' {
                    errors.push(Diagnostic { line, col, message: "字符串字面量不能跨行".into() });
                    break;
                }
                if ch == '\\' {
                    s.push(ch);
                    lx.bump();
                    if let Some(esc) = lx.peek() {
                        s.push(esc);
                        lx.bump();
                    }
                    continue;
                }
                if ch == '"' {
                    s.push(ch);
                    lx.bump();
                    closed = true;
                    break;
                }
                s.push(ch);
                lx.bump();
            }
            if !closed {
                errors.push(Diagnostic { line, col, message: "未闭合的字符串字面量 `\"`".into() });
            }
            tokens.push(Token { kind: TokenKind::StringLit, text: s, line, col });
            continue;
        }

        // 字符字面量 'x'（含转义）
        if c == '\'' {
            lx.bump();
            let mut s = String::from("'");
            let mut closed = false;
            while let Some(ch) = lx.peek() {
                if ch == '\n' {
                    errors.push(Diagnostic { line, col, message: "字符字面量不能跨行".into() });
                    break;
                }
                if ch == '\\' {
                    s.push(ch);
                    lx.bump();
                    if let Some(esc) = lx.peek() {
                        s.push(esc);
                        lx.bump();
                    }
                    continue;
                }
                if ch == '\'' {
                    s.push(ch);
                    lx.bump();
                    closed = true;
                    break;
                }
                s.push(ch);
                lx.bump();
            }
            if !closed {
                errors.push(Diagnostic { line, col, message: "未闭合的字符字面量 `'`".into() });
            }
            tokens.push(Token { kind: TokenKind::CharLit, text: s, line, col });
            continue;
        }

        // 数字字面量：0x 十六进制 / 十进制整数 / 浮点（含 e 指数）
        if c.is_ascii_digit() {
            let mut s = String::new();
            let mut is_float = false;
            if c == '0' && lx.peek2().map(|x| x == 'x' || x == 'X').unwrap_or(false) {
                if let Some(ch) = lx.bump() { s.push(ch); } // 0
                if let Some(ch) = lx.bump() { s.push(ch); } // x
                while let Some(ch) = lx.peek() {
                    if ch.is_ascii_hexdigit() {
                        s.push(ch);
                        lx.bump();
                    } else {
                        break;
                    }
                }
            } else {
                while let Some(ch) = lx.peek() {
                    if ch.is_ascii_digit() {
                        s.push(ch);
                        lx.bump();
                    } else if ch == '.' && lx.peek2().map(|d| d.is_ascii_digit()).unwrap_or(false) {
                        is_float = true;
                        s.push(ch);
                        lx.bump();
                    } else if ch == 'e' || ch == 'E' {
                        is_float = true;
                        s.push(ch);
                        lx.bump();
                        if let Some(sign) = lx.peek() {
                            if sign == '+' || sign == '-' {
                                s.push(sign);
                                lx.bump();
                            }
                        }
                    } else {
                        break;
                    }
                }
            }
            let kind = if is_float { TokenKind::FloatLit } else { TokenKind::IntLit };
            tokens.push(Token { kind, text: s, line, col });
            continue;
        }

        // 标识符 / 关键字 / 类型
        if c.is_ascii_alphabetic() || c == '_' {
            let mut s = String::new();
            while let Some(ch) = lx.peek() {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    s.push(ch);
                    lx.bump();
                } else {
                    break;
                }
            }
            let kind = if KEYWORDS.contains(&s.as_str()) {
                TokenKind::Keyword
            } else if TYPES.contains(&s.as_str()) {
                TokenKind::Type
            } else {
                TokenKind::Ident
            };
            tokens.push(Token { kind, text: s, line, col });
            continue;
        }

        // 宏语法：`$name` / `$!FLAG` 以及单独的 `$`。
        // Lepus 的宏系统（$macro/$if/$for/$stringify/$concat/.../$NAME(...)）全部以 `$` 为前缀，
        // 这里只做词法切分，不展开、不校验宏语义——那部分交给 AI。宽容处理：即使 `$` 后面
        // 不是标识符也照常产出 MACRO token，绝不因为宏写法而误报非法字符。
        if c == '$' {
            let mut s = String::new();
            if let Some(ch) = lx.bump() { s.push(ch); } // $
            if lx.peek() == Some('!') {
                if let Some(ch) = lx.bump() { s.push(ch); } // $!FLAG 形式
            }
            while let Some(ch) = lx.peek() {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    s.push(ch);
                    lx.bump();
                } else {
                    break;
                }
            }
            tokens.push(Token { kind: TokenKind::Macro, text: s, line, col });
            continue;
        }

        // 双字符运算符
        let two = match (c, lx.peek2()) {
            ('-', Some('>')) => Some("->"),
            (':', Some(':')) => Some("::"),
            ('=', Some('=')) => Some("=="),
            ('!', Some('=')) => Some("!="),
            ('<', Some('=')) => Some("<="),
            ('>', Some('=')) => Some(">="),
            ('&', Some('&')) => Some("&&"),
            ('|', Some('|')) => Some("||"),
            ('<', Some('<')) => Some("<<"),
            ('>', Some('>')) => Some(">>"),
            ('+', Some('=')) => Some("+="),
            ('-', Some('=')) => Some("-="),
            ('*', Some('=')) => Some("*="),
            ('/', Some('=')) => Some("/="),
            ('%', Some('=')) => Some("%="),
            ('+', Some('+')) => Some("++"),
            ('-', Some('-')) => Some("--"),
            ('&', Some('=')) => Some("&="),
            ('|', Some('=')) => Some("|="),
            ('^', Some('=')) => Some("^="),
            _ => None,
        };
        if let Some(op) = two {
            lx.bump();
            lx.bump();
            tokens.push(Token { kind: TokenKind::Op, text: op.into(), line, col });
            continue;
        }

        // 单字符符号
        let kind = match c {
            '#' | '@' => TokenKind::Attribute,
            '(' | ')' | '[' | ']' | '{' | '}' | ';' | ',' | '.' | ':' => TokenKind::Punct,
            '+' | '-' | '*' | '/' | '%' | '=' | '<' | '>' | '!' | '&' | '|' | '^' | '~' => TokenKind::Op,
            _ => {
                errors.push(lx.diag(format!("非法字符 `{}`", c)));
                lx.bump();
                continue;
            }
        };
        let mut s = String::new();
        s.push(c);
        lx.bump();
        tokens.push(Token { kind, text: s, line, col });
    }

    tokens.push(Token { kind: TokenKind::Eof, text: String::new(), line: lx.line, col: lx.col });
    (tokens, errors)
}

// ---------------------------------------------------------------------------
// 轻量文法检查
// ---------------------------------------------------------------------------

/// 括号配对 + 基本结构检查。只报告确定的错误，避免误报合法程序。
/// - tokens：词法 Token 流。返回诊断列表。
fn grammar_check(tokens: &[Token]) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let significant: Vec<&Token> = tokens
        .iter()
        .filter(|t| t.kind != TokenKind::Comment && t.kind != TokenKind::Eof)
        .collect();

    if significant.is_empty() {
        errors.push(Diagnostic { line: 1, col: 1, message: "源文件为空，没有任何词法 Token".into() });
        return errors;
    }

    // 1) 括号 / 方括号 / 花括号配对
    // 用栈配对括号，元素为 (开口符号, 行, 列)，便于报错时定位。
    let mut stack: Vec<(String, usize, usize)> = Vec::new(); // (开口, 行, 列)
    for t in &significant {
        match t.text.as_str() {
            "(" | "[" | "{" => stack.push((t.text.clone(), t.line, t.col)),
            ")" | "]" | "}" => {
                let want = match t.text.as_str() {
                    ")" => "(",
                    "]" => "[",
                    _ => "{",
                };
                match stack.pop() {
                    None => errors.push(Diagnostic {
                        line: t.line,
                        col: t.col,
                        message: format!("多余的闭括号 `{}`，没有匹配的 `{}`", t.text, want),
                    }),
                    Some((open, ol, oc)) if open != want => errors.push(Diagnostic {
                        line: t.line,
                        col: t.col,
                        message: format!("括号不匹配：`{}`（第 {}:{} 行）应由 `{}` 闭合，却遇到 `{}`", open, ol, oc, want, t.text),
                    }),
                    Some(_) => {}
                }
            }
            _ => {}
        }
    }
    for (open, ol, oc) in stack {
        errors.push(Diagnostic {
            line: ol,
            col: oc,
            message: format!("未闭合的 `{}`", open),
        });
    }

    // 2) `fn` 之后必须是标识符（函数名）
    for (i, t) in significant.iter().enumerate() {
        if t.kind == TokenKind::Keyword && t.text == "fn" {
            match significant.get(i + 1) {
                Some(n) if n.kind == TokenKind::Ident => {}
                Some(n) => errors.push(Diagnostic {
                    line: n.line,
                    col: n.col,
                    message: format!("`fn` 之后应为函数名，却得到 `{}`", n.text),
                }),
                None => errors.push(Diagnostic {
                    line: t.line,
                    col: t.col,
                    message: "`fn` 之后缺少函数名".into(),
                }),
            }
        }
    }

    // 3) 控制关键字后应跟 `(`，再跟表达式。
    //    `impl Trait for Type` 中的 `for` 不是循环，遇到就跳过。
    for (i, t) in significant.iter().enumerate() {
        if t.kind == TokenKind::Keyword && matches!(t.text.as_str(), "if" | "while" | "for" | "match" | "switch") {
            if t.text == "for" {
                let mut j = i;
                let mut in_impl = false;
                while j > 0 {
                    j -= 1;
                    let Some(p) = significant.get(j) else { break; };
                    if matches!(p.text.as_str(), ";" | "{" | "}") {
                        break;
                    }
                    if p.kind == TokenKind::Keyword && p.text == "impl" {
                        in_impl = true;
                        break;
                    }
                }
                if in_impl {
                    continue;
                }
            }
            match significant.get(i + 1) {
                Some(n) if n.text == "(" => {}
                Some(n) => errors.push(Diagnostic {
                    line: n.line,
                    col: n.col,
                    message: format!("`{}` 之后应为 `(` 引导的条件，却得到 `{}`", t.text, n.text),
                }),
                None => errors.push(Diagnostic {
                    line: t.line,
                    col: t.col,
                    message: format!("`{}` 之后缺少条件表达式", t.text),
                }),
            }
        }
    }

    errors
}

// 严格检验与降级判定
// ---------------------------------------------------------------------------

/// 严格语法检验：调用 HareParse 生成的 IELR(1) parser（由 `grammar/lepus_check.gram`
/// 定义，从官方 lepus.gram 剥离语义动作得到）。这是真正的文法驱动检验，不再是
/// 数括号式的近似检查。
/// - source：Lepus 源码。合法返回 Ok(())，否则返回带行列的诊断。
pub fn strict_syntax_check(source: &str) -> Result<(), Vec<Diagnostic>> {
    match lepus_parser::check(source) {
        Ok(()) => Ok(()),
        Err(e) => Err(vec![Diagnostic {
            line: e.line.max(1),
            col: e.column.max(1),
            message: format!("严格文法检查：{}", e.message),
        }]),
    }
}

/// 判断源码是否含有 HareParse parser 无法直接处理的"预处理期"特性。
///
/// Lepus 的 AST 宏（$macro/$replace/宏调用）与构建选项（$!FLAG）在真实编译器里
/// 由预处理阶段展开/替换后才进入语法分析；我们剥离了语义动作与 C++ 预处理逻辑，
/// 生成的 parser 只能检验预处理后的源码。对这些特性降级到轻量检查，避免误报。
/// - source：Lepus 源码。返回是否需要降级到轻量检查。
fn needs_preprocessing(source: &str) -> bool {
    let has_macro = source.contains("$macro") || source.contains("$replace")
        || source.contains("$!");
    // 宏调用 `$NAME(...)`：去掉纯词法的 $! 后再找 $ 后跟标识符
    let has_macro_call = {
        let bytes = source.as_bytes();
        (0..bytes.len().saturating_sub(1)).any(|i| {
            bytes.get(i) == Some(&b'$')
                && bytes.get(i + 1).map(|b| b.is_ascii_alphabetic() || *b == b'_').unwrap_or(false)
        })
    };
    // 编译期注解 @Borrow/@Export 也依赖预处理
    let has_ct_annotation = source.contains("@Borrow") || source.contains("@Export")
        || source.contains("@StaticSource") || source.contains("@OperatorDerive")
        || source.contains("@OperatorRight") || source.contains("@MoveOnly")
        || source.contains("@CopyOnly") || source.contains("@Native");
    has_macro || has_macro_call || has_ct_annotation
}

/// 前端总入口：词法分析 → 严格文法检验 → 轻量结构检查 → 符号分析。
///
/// 严格检验由文法文件生成的 parser 完成；含预处理期特性（宏/构建选项/编译期
/// 注解）的源码降级到轻量检查，避免误报。默认开启符号分析。
/// - source：Lepus 源码。成功返回 FrontendOutput，失败返回带行列的诊断列表。
#[allow(dead_code)] // 供测试与外部库调用；主程序走 analyze_with_symbols 以传配置开关
pub fn analyze(source: &str) -> FrontendResult {
    analyze_with_symbols(source, true)
}

/// 与 [`analyze`] 相同，但可用 `symbols_enabled` 关闭符号分析（高级认字先生）。
/// - source：Lepus 源码；symbols_enabled：是否做名字绑定与重复声明检查，关闭时绑定表为空。
/// 成功返回 FrontendOutput，失败返回诊断列表。
///
/// 请求路径先跑词法分析，再按源码是否含预处理期特性选择严格 IELR(1) 文法检查
/// 或轻量结构检查；只有 Error 级符号诊断会拦下请求，Warning 随绑定表交给 AI。
/// 所有阶段均以诊断或 Result 表达失败，不使用 panic。
pub fn analyze_with_symbols(source: &str, symbols_enabled: bool) -> FrontendResult {
    let (tokens, mut errors) = lex(source);
    if errors.is_empty() {
        // 含预处理期特性时跳过严格 parser，避免展开前误报。
        if needs_preprocessing(source) {
            // 预处理期特性：parser 无法直接检验，交给轻量检查 + AI。
        } else if let Err(mut strict_errors) = strict_syntax_check(source) {
            errors.append(&mut strict_errors);
        }
        errors.extend(grammar_check(&tokens));
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    // 高级认字先生：名字绑定 + 作用域解析（不记类型）。
    // Error（同一作用域重复声明）直接拦下；Warning（未声明使用）随绑定表发给 AI 参考。
    let symbols = if symbols_enabled {
        crate::lepus_symbols::analyze(&tokens)
    } else {
        crate::lepus_symbols::SymbolTable::default()
    };
    for d in &symbols.diagnostics {
        if d.severity == crate::lepus_symbols::Severity::Error {
            errors.push(Diagnostic {
                line: d.line,
                col: d.col,
                message: format!("符号检查：{}", d.message),
            });
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let token_count = tokens
        .iter()
        .filter(|t| t.kind != TokenKind::Comment && t.kind != TokenKind::Eof)
        .count();
    let line_count = source.lines().count().max(1);
    Ok(FrontendOutput { tokens, line_count, token_count, symbols })
}

// ---------------------------------------------------------------------------
// 序列化：把源码 + Token 流变成发给 AI 的用户消息
// ---------------------------------------------------------------------------

/// 生成带行号的源码文本。
pub fn numbered_source(source: &str) -> String {
    let mut out = String::new();
    for (i, line) in source.lines().enumerate() {
        let _ = writeln!(out, "{:>4} | {}", i + 1, line);
    }
    out
}

/// 生成 Token 流文本（跳过注释与 EOF，便于 AI 阅读）。
pub fn render_tokens(out: &FrontendOutput) -> String {
    let mut s = String::new();
    for t in out.tokens.iter().filter(|t| t.kind != TokenKind::Comment && t.kind != TokenKind::Eof) {
        let _ = writeln!(s, "{:<8} {:>4}:{:<3} {}", t.kind.label(), t.line, t.col, t.text);
    }
    s
}

/// 组装发给 AI 的用户消息：原文 + 行号源码 + 词法 Token 流 + 符号绑定表。
/// - source：原始源码；out：前端分析结果。返回拼好的用户消息文本。
pub fn build_request(source: &str, out: &FrontendOutput) -> String {
    let mut s = String::new();
    s.push_str("以下是待转译的 Lepus 源程序。前端已完成词法分析与文法检查（通过）。\n");
    s.push_str(&format!(
        "源码共 {} 行，词法 Token {} 个（不含注释）。请把这段程序转译为等价的 Rust 程序。\n\n",
        out.line_count, out.token_count
    ));
    s.push_str("## 一、Lepus 源码（带行号）\n\n");
    s.push_str("```lep\n");
    s.push_str(&numbered_source(source));
    s.push_str("```\n\n");
    s.push_str("## 二、前端词法 Token 流\n\n");
    s.push_str("格式：`类别  行:列  词素`。类别：KW=关键字, TYPE=类型, IDENT=标识符, INT/FLOAT/STRING/CHAR=字面量, OP=运算符, PUNCT=标点, ATTR=属性, MACRO=宏语法（`$macro`/`$if`/`$stringify`/`$NAME(...)` 等）。\n\n");
    s.push_str("```text\n");
    s.push_str(&render_tokens(out));
    s.push_str("```\n\n");
    if out.tokens.iter().any(|t| t.kind == TokenKind::Macro) {
        s.push_str("注意：源码包含宏语法（MACRO token），请按系统消息中的「宏处理规则」先在脑中展开，再输出目标代码/结果。\n\n");
    }
    s.push_str("请以“一”中的源码语义为准，“二”中的 Token 流作为辅助，输出等价 Rust 代码与测试（遵循系统消息中的输出契约）。\n");
    let bindings = crate::lepus_symbols::render_bindings(&out.symbols);
    if !bindings.is_empty() {
        s.push('\n');
        s.push_str(&bindings);
    }
    s
}

// ---------------------------------------------------------------------------
// 单元测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试：简单程序能被正确切分出关键字/标识符/字面量。
    #[test]
    fn lex_simple_program() {
        let src = "fn main() {\n    int64 x = 42;\n    println(\"hi\");\n}\n";
        let out = analyze(src).unwrap();
        assert!(out.token_count > 10);
        let texts: Vec<&str> = out.tokens.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"fn"));
        assert!(texts.contains(&"main"));
        assert!(texts.contains(&"int64"));
        assert!(texts.contains(&"42"));
        assert!(texts.contains(&"\"hi\""));
    }

    /// 测试：未闭合花括号被检出。
    #[test]
    fn detects_unclosed_brace() {
        let errs = analyze("fn main() { int64 x = 1;").unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("未闭合")));
    }

    /// 测试：未闭合字符串字面量被检出。
    #[test]
    fn detects_unclosed_string() {
        let errs = analyze("fn main() { println(\"oops); }").unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("未闭合")));
    }

    /// 测试：fn 后缺函数名被检出。
    #[test]
    fn detects_fn_without_name() {
        let errs = analyze("fn () { return; }").unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("函数名")));
    }

    /// 测试：括号不匹配/未闭合被检出。
    #[test]
    fn detects_mismatched_paren() {
        let errs = analyze("fn main() { if (true { } }").unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("括号不匹配") || e.message.contains("未闭合")));
    }

    /// 测试：注释与属性被正确识别为 Token。
    #[test]
    fn comments_and_attrs_are_tokens() {
        let src = "#export(\"work\")\n@MoveOnly\n/* c */ fn work(int64 seed) -> int64 { return seed; } // tail\n";
        let out = analyze(src).unwrap();
        let kinds: Vec<TokenKind> = out.tokens.iter().map(|t| t.kind).collect();
        assert!(kinds.contains(&TokenKind::Attribute));
        assert!(out.tokens.iter().any(|t| t.kind == TokenKind::Comment));
    }

    /// 测试：用户消息包含源码与 Token 流。
    #[test]
    fn request_contains_source_and_tokens() {
        let src = "fn main() { int64 x = 1; }";
        let out = analyze(src).unwrap();
        let req = build_request(src, &out);
        assert!(req.contains("Lepus 源码"));
        assert!(req.contains("词法 Token"));
        assert!(req.contains("```lep"));
        assert!(req.contains("IDENT"));
    }

    /// 测试：宏语法被切分为 MACRO token 并在请求中提示 AI。
    #[test]
    fn lex_macro_syntax() {
        let src = "$macro DOUBLE(x) -> expr {\n    $let y = x + x;\n    $if (y > 0) { $set y = $!FLAG; }\n    y\n}\nfn main() { println(\"{}\", $DOUBLE(21)); }\n";
        let out = analyze(src).unwrap();
        let macros: Vec<&str> = out.tokens.iter()
            .filter(|t| t.kind == TokenKind::Macro)
            .map(|t| t.text.as_str())
            .collect();
        assert!(macros.contains(&"$macro"));
        assert!(macros.contains(&"$let"));
        assert!(macros.contains(&"$if"));
        assert!(macros.contains(&"$set"));
        assert!(macros.contains(&"$!FLAG"));
        assert!(macros.contains(&"$DOUBLE"));
        let req = build_request(src, &out);
        assert!(req.contains("MACRO=宏语法"));
        assert!(req.contains("宏处理规则"));
    }

    /// 测试：`$` 即使写法非常规也不会触发“非法字符”。
    #[test]
    fn dollar_is_never_illegal_char() {
        // 即使写法非常规，也不能让 `$` 触发“非法字符”而拦截 AI 请求。
        let out = analyze("$ $macro $stringify(x) $!FLAG").unwrap();
        assert!(out.tokens.iter().all(|t| t.kind != TokenKind::Eof || t.text.is_empty()));
        assert!(out.tokens.iter().any(|t| t.kind == TokenKind::Macro && t.text == "$"));
    }

    /// 测试：严格 parser 能拒绝明显语法错误。
    #[test]
    fn strict_parser_rejects_bad_syntax() {
        // 严格文法检验（HareParse 生成的 IELR parser）必须拒绝明显语法错误。
        let cases = [
            "fn main() { int64 x = 1;",       // 缺右括号
            "fn () { }",                       // fn 后无函数名
            "fn main() { int64 x = ; }",      // 赋值缺表达式
            "fn main() { if { } }",           // if 缺条件
        ];
        for src in cases {
            let errs = analyze(src).unwrap_err();
            assert!(errs.iter().any(|e| e.message.contains("严格文法检查")),
                "strict check should fire for: {src}");
        }
    }

    /// 测试：严格 parser 能接受合法程序。
    #[test]
    fn strict_parser_accepts_valid_syntax() {
        let valid = [
            "fn main() { int64 x = 1; }",
            "fn add(int64 a, int64 b) -> int64 { return a + b; }",
            "struct Point { int64 x; int64 y; }\nfn main() { Point p; p.x = 1; }",
        ];
        for src in valid {
            assert!(strict_syntax_check(src).is_ok(), "strict check should accept: {src}");
            assert!(analyze(src).is_ok(), "analyze should accept: {src}");
        }
    }

    /// 测试：预处理期特性降级到轻量检查，避免误报。
    #[test]
    fn preprocessing_features_degrade_to_lightweight() {
        // 宏/构建选项等预处理期特性，严格 parser 无法直接检验，应降级放行。
        let macro_src = "$macro DOUBLE(x) -> expr { x + x }\nfn main() { println(\"{}\", $DOUBLE(21)); }";
        assert!(needs_preprocessing(macro_src));
        assert!(analyze(macro_src).is_ok());
        assert!(!needs_preprocessing("fn main() { int64 x = 1; }"));
    }
}

//! Lepus 符号与作用域分析——「高级认字先生」。
//!
//! 前端（[`crate::lepus_frontend`]）只认字、查文法；本模块再往前走半步：
//! 建符号表 + 作用域栈，给每个标识符标注它指向哪个声明，并顺手抓两类错误
//! （同一作用域重复声明、未声明使用）。
//!
//! **刻意不记类型**：不做类型推断、泛型约束、重载决议。类型信息 AI 自己能从
//! 声明和上下文推出来，硬做会和真实编译器的语义分析重复劳动，复杂度爆炸。
//! 这里只做语法驱动、确定性强、零类型推断的活。
//!
//! 消歧示例：函数参数 `x` 遮蔽全局 `x` 时，绑定表会明确写出函数体里的 `x`
//! 指向 `param#f:0`，而不是全局那个 `x`。
//!
//! 保守原则（宁可放过，不误报合法程序）：
//!   - 宏语法（`$macro` / `$replace` / `$NAME(...)`）整体降级，不产出任何诊断；
//!   - 成员访问 `obj.field`、命名空间路径 `X::Y::name` 不参与名字解析；
//!   - 内建函数走白名单，未声明使用只报 Warning，不阻塞请求。

use crate::lepus_frontend::{Token, TokenKind};

// ---------------------------------------------------------------------------
// 数据模型：诊断、符号与绑定
// ---------------------------------------------------------------------------

/// 诊断级别：Error 会拦截请求，Warning 只随绑定表发给 AI 参考。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// 确定错误，直接拦下请求并返回给调用方。
    Error,
    /// 仅供参考的提示，随绑定表发给 AI。
    Warning,
}

impl Severity {
    /// 返回级别的小写标签（error / warning）。
    pub fn label(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

/// 符号分析诊断：行号、列号、级别与消息。
#[derive(Clone, Debug)]
pub struct SymbolDiagnostic {
    /// 诊断所在行号，从 1 开始。
    pub line: usize,
    /// 诊断所在列号，从 1 开始。
    pub col: usize,
    /// 决定该诊断是否拦截请求。
    pub severity: Severity,
    /// 可读的诊断说明。
    pub message: String,
}

impl SymbolDiagnostic {
    /// 渲染为 `lepus:行:列: 级别: 消息`。
    pub fn render(&self) -> String {
        format!("lepus:{}:{}: {}: {}", self.line, self.col, self.severity.label(), self.message)
    }
}

/// 符号类别：函数、形参、局部变量、全局变量、类型名。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    /// 函数声明。
    Function,
    /// 函数形参。
    Parameter,
    /// 函数或块内的局部变量。
    Local,
    /// 全局作用域变量。
    Global,
    /// struct / enum / trait 等类型名。
    TypeName,
}

impl SymbolKind {
    /// 返回类别短标签（fn / param / local / global / type）。
    pub fn label(self) -> &'static str {
        match self {
            SymbolKind::Function => "fn",
            SymbolKind::Parameter => "param",
            SymbolKind::Local => "local",
            SymbolKind::Global => "global",
            SymbolKind::TypeName => "type",
        }
    }
}

/// 一个符号声明：id、名字、类别、所属作用域/owner、位置与形参序号。
#[derive(Clone, Debug)]
pub struct Symbol {
    /// 符号表中的唯一编号，在绑定表里以 `S<n>` 展示。
    pub id: usize,
    /// 声明的标识符名字。
    pub name: String,
    /// 符号类别。
    pub kind: SymbolKind,
    /// 所属作用域 id。
    pub scope: usize,
    /// 所属函数或类型的可读名字（全局为 `global`）。
    pub owner: String,
    /// 声明所在行号，从 1 开始。
    pub line: usize,
    /// 声明所在列号，从 1 开始。
    pub col: usize,
    /// 形参在参数表中的位置，非形参为 None。
    pub param_index: Option<usize>,
}

impl Symbol {
    /// 可读标签，例如 `fn#fib`、`param#fib:0`、`local@fib:3:9`。
    pub fn label(&self) -> String {
        match self.kind {
            SymbolKind::Function => format!("fn#{}", self.name),
            SymbolKind::Parameter => format!("param#{}:{}", self.owner, self.param_index.unwrap_or(0)),
            SymbolKind::Local => format!("local@{}:{}:{}", self.owner, self.line, self.col),
            SymbolKind::Global => format!("global#{}@{}:{}", self.name, self.line, self.col),
            SymbolKind::TypeName => format!("type#{}@{}:{}", self.name, self.line, self.col),
        }
    }
}

/// 绑定类别：声明、引用、未解析、成员、路径段、内建。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingKind {
    /// 声明出现位置。
    Declaration,
    /// 引用到已声明符号。
    Use,
    /// 当前作用域未找到声明的标识符。
    Unresolved,
    /// `obj.field` 形式的成员访问，不参与名字解析。
    Member,
    /// `X::Y::name` 形式的命名空间路径段。
    PathSegment,
    /// 命中内建白名单的名字。
    Builtin,
}

impl BindingKind {
    /// 返回绑定类别标签。
    pub fn label(self) -> &'static str {
        match self {
            BindingKind::Declaration => "declaration",
            BindingKind::Use => "use",
            BindingKind::Unresolved => "unresolved",
            BindingKind::Member => "member",
            BindingKind::PathSegment => "path",
            BindingKind::Builtin => "builtin",
        }
    }
}

/// 一次标识符出现与它指向的符号（若有）。
#[derive(Clone, Debug)]
pub struct Binding {
    /// 该标识符在词法 Token 流中的位置（供将来做精确诊断 / 高亮）。
    #[allow(dead_code)]
    pub token_index: usize,
    /// 该次出现的标识符文本。
    pub name: String,
    /// 出现位置的行号，从 1 开始。
    pub line: usize,
    /// 出现位置的列号，从 1 开始。
    pub col: usize,
    /// 指向的符号 id；内建、成员与未解析绑定为 None。
    pub symbol: Option<usize>,
    /// 绑定类别，决定该次出现如何渲染进提示词。
    pub kind: BindingKind,
}

/// 符号分析结果：符号表、绑定表、诊断列表与降级标记。
#[derive(Clone, Debug, Default)]
pub struct SymbolTable {
    /// 全部符号声明，下标即符号 id。
    pub symbols: Vec<Symbol>,
    /// 全部标识符出现及其绑定目标。
    pub bindings: Vec<Binding>,
    /// 分析过程中产生的 Error / Warning 诊断。
    pub diagnostics: Vec<SymbolDiagnostic>,
    /// 含宏语法时整体降级：不产出绑定与诊断，避免展开前的符号误判。
    pub degraded: bool,
}

// ---------------------------------------------------------------------------
// 作用域
// ---------------------------------------------------------------------------

/// 作用域类别：全局、函数、控制头、普通块。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScopeKind {
    Global,
    Function,
    /// 控制头作用域：`for`/`while`/`if` 的条件括号。循环变量声明在这里，
    /// 随循环体一起结束，因此同函数里多个 for 可以复用 `i`。
    Control,
    Block,
}

/// 一个作用域：父作用域、类别、owner 与内部符号 id 列表。
struct Scope {
    #[allow(dead_code)]
    id: usize,
    parent: Option<usize>,
    kind: ScopeKind,
    owner: String,
    symbols: Vec<usize>,
}

// 内建函数 / 标准库常见符号：这些是 Ident token，但不在源码里声明。
// 未声明使用只报 Warning，所以白名单不必穷尽——漏掉只是多一条提示，不阻塞。
const BUILTINS: &[&str] = &[
    "println", "print", "eprint", "eprintln", "format", "input", "read_line",
    "len", "length", "size", "capacity", "is_empty", "clear", "resize",
    "push", "pop", "insert", "remove", "contains", "find", "index_of",
    "split", "join", "trim", "trim_start", "trim_end", "replace", "starts_with", "ends_with",
    "to_string", "to_int", "to_float", "parse", "chars", "bytes", "lower", "upper",
    "abs", "min", "max", "sqrt", "pow", "floor", "ceil", "round", "sign",
    "assert", "panic", "new", "delete", "drop", "clone", "copy", "move",
    "get", "set", "has", "keys", "values", "iter", "map", "filter", "reduce", "fold",
    "sum", "sort", "reverse", "zip", "enumerate", "collect", "any", "all",
    "open", "close", "read", "write", "flush", "exit", "sleep", "now", "random",
    "main", "Result", "Option", "Some", "None", "Ok", "Err", "range", "cmp",
];

/// 判断名字是否命中内建符号白名单。
fn is_builtin(name: &str) -> bool {
    BUILTINS.contains(&name)
}

// ---------------------------------------------------------------------------
// 作用域栈与分析器
// ---------------------------------------------------------------------------

/// 符号分析器：持有 Token 流、符号表、作用域栈与若干状态机标志。
struct Analyzer<'a> {
    tokens: &'a [Token],
    table: SymbolTable,
    scopes: Vec<Scope>,
    stack: Vec<usize>,
    // 函数签名状态机
    fn_name: Option<String>,
    fn_origin_scope: usize,
    pending_params: Vec<(String, usize, usize)>,
    in_params: bool,
    awaiting_fn_body: bool,
    // 控制关键字后的 `(` 要开 Control 作用域（装循环变量）
    pending_control_paren: bool,
    // 跳过 `impl Foo` / `as Type` 后的类型引用
    skip_next_ident: bool,
}

impl<'a> Analyzer<'a> {
    /// 创建分析器并压入全局作用域（id 0），所有状态机标志初始为关闭。
    fn new(tokens: &'a [Token]) -> Self {
        let global = Scope {
            id: 0,
            parent: None,
            kind: ScopeKind::Global,
            owner: "global".to_string(),
            symbols: Vec::new(),
        };
        Self {
            tokens,
            table: SymbolTable::default(),
            scopes: vec![global],
            stack: vec![0],
            fn_name: None,
            fn_origin_scope: 0,
            pending_params: Vec::new(),
            in_params: false,
            awaiting_fn_body: false,
            pending_control_paren: false,
            skip_next_ident: false,
        }
    }

    /// 返回栈顶作用域 id。
    fn current_scope(&self) -> usize {
        *self.stack.last().unwrap_or(&0)
    }

    /// 返回当前作用域的 owner 名字（来自函数/类型声明）；作用域缺失时退回 global。
    fn current_owner(&self) -> String {
        self.scopes
            .get(self.current_scope())
            .map(|sc| sc.owner.clone())
            .unwrap_or_else(|| "global".to_string())
    }

    /// 按符号 id 查名字；id 越界时返回 None。
    fn symbol_name(&self, id: usize) -> Option<&str> {
        self.table.symbols.get(id).map(|s| s.name.as_str())
    }

    /// 压入新作用域：以当前作用域为父，分配递增 id。
    fn push_scope(&mut self, kind: ScopeKind, owner: String) {
        let id = self.scopes.len();
        let parent = Some(self.current_scope());
        self.scopes.push(Scope { id, parent, kind, owner, symbols: Vec::new() });
        self.stack.push(id);
    }

    /// 弹出栈顶作用域，至少保留全局作用域。
    fn pop_scope(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    /// 在指定作用域声明符号，并顺手检查重复声明。
    fn declare(
        &mut self,
        token_index: usize,
        name: String,
        kind: SymbolKind,
        scope: usize,
        owner: String,
        line: usize,
        col: usize,
        param_index: Option<usize>,
    ) -> usize {
        // 只在同一作用域查重；外层同名视为遮蔽而非错误。
        // 作用域或符号 id 越界时直接跳过查重，不触发下标 panic。
        let dup = self.scopes.get(scope).and_then(|sc| {
            sc.symbols
                .iter()
                .find(|&&sid| self.symbol_name(sid) == Some(name.as_str()))
                .copied()
        });

        if let Some(prev) = dup {
            if let Some(psym) = self.table.symbols.get(prev) {
                let pk = psym.kind;
                let (pl, pc) = (psym.line, psym.col);
                let both_value = matches!(pk, SymbolKind::Local | SymbolKind::Parameter)
                    && matches!(kind, SymbolKind::Local | SymbolKind::Parameter);
                // 同类值重复声明 = 确定错误。
                if both_value && pk == kind {
                    self.table.diagnostics.push(SymbolDiagnostic {
                        line,
                        col,
                        severity: Severity::Error,
                        message: format!("同一作用域内重复声明 `{}`（首次声明在 {}:{}）", name, pl, pc),
                    });
                // 跨类别的值声明视为遮蔽，只报 Warning。
                } else if both_value {
                    self.table.diagnostics.push(SymbolDiagnostic {
                        line,
                        col,
                        severity: Severity::Warning,
                        message: format!("`{}` 遮蔽了外层声明（{:?} at {}:{}）", name, pk, pl, pc),
                    });
                }
                // 函数 / 类型同名不报：Lepus 可能支持重载或前向声明。
            }
        }

        let id = self.table.symbols.len();
        self.table.symbols.push(Symbol {
            id,
            name: name.clone(),
            kind,
            scope,
            owner,
            line,
            col,
            param_index,
        });
        if let Some(sc) = self.scopes.get_mut(scope) {
            sc.symbols.push(id);
        }
        self.table.bindings.push(Binding {
            token_index,
            name,
            line,
            col,
            symbol: Some(id),
            kind: BindingKind::Declaration,
        });
        id
    }

    /// 从当前作用域向外查找名字；找不到则按内建 / 未解析处理。
    fn resolve(&mut self, token_index: usize, name: String, line: usize, col: usize) {
        // 由内向外逐层查找，直到全局作用域。
        let mut found = None;
        let mut cur = self.current_scope();
        loop {
            if let Some(sid) = self.scopes.get(cur).and_then(|sc| {
                sc.symbols
                    .iter()
                    .find(|&&sid| self.symbol_name(sid) == Some(name.as_str()))
                    .copied()
            }) {
                found = Some(sid);
                break;
            }
            match self.scopes.get(cur).and_then(|sc| sc.parent) {
                Some(p) => cur = p,
                None => break,
            }
        }

        if let Some(sid) = found {
            self.table.bindings.push(Binding {
                token_index,
                name,
                line,
                col,
                symbol: Some(sid),
                kind: BindingKind::Use,
            });
        } else if is_builtin(&name) {
            self.table.bindings.push(Binding {
                token_index,
                name,
                line,
                col,
                symbol: None,
                kind: BindingKind::Builtin,
            });
        } else {
            self.table.bindings.push(Binding {
                token_index,
                name: name.clone(),
                line,
                col,
                symbol: None,
                kind: BindingKind::Unresolved,
            });
            self.table.diagnostics.push(SymbolDiagnostic {
                line,
                col,
                severity: Severity::Warning,
                message: format!("`{}` 未在当前作用域找到声明（可能是内建或外部符号，仅供参考）", name),
            });
        }
    }

    /// 收集一个形参并登记其 Declaration 绑定。与真实编译器一致：形参重名是确定的错误。
    fn push_param(&mut self, token_index: usize, name: String, line: usize, col: usize) {
        if let Some((prev_name, _, _)) = self.pending_params.iter().find(|(n, _, _)| *n == name) {
            let prev_name = prev_name.clone();
            self.table.diagnostics.push(SymbolDiagnostic {
                line,
                col,
                severity: Severity::Error,
                message: format!("形参重名：`{}`（与同一函数的另一个形参同名）", prev_name),
            });
        }
        self.pending_params.push((name.clone(), line, col));
        self.table.bindings.push(Binding {
            token_index,
            name,
            line,
            col,
            symbol: None,
            kind: BindingKind::Declaration,
        });
    }

    /// 取有效 Token 序列第 k 项的词素；越界返回 None。
    fn text_at(&self, sig: &[usize], k: usize) -> Option<&str> {
        sig.get(k)
            .and_then(|&i| self.tokens.get(i))
            .map(|t| t.text.as_str())
    }

    /// 取有效 Token 序列第 k 项的类别；越界返回 None。
    fn kind_at(&self, sig: &[usize], k: usize) -> Option<TokenKind> {
        sig.get(k).and_then(|&i| self.tokens.get(i)).map(|t| t.kind)
    }

    /// 取有效 Token 序列第 k 项的 (Token 下标, 词素, 行, 列)；越界返回 None。
    fn token_at(&self, sig: &[usize], k: usize) -> Option<(usize, String, usize, usize)> {
        let &ni = sig.get(k)?;
        let tok = self.tokens.get(ni)?;
        Some((ni, tok.text.clone(), tok.line, tok.col))
    }

    /// 跳过从 `k` 开始的 `<...>` 泛型参数（配对尖括号），返回尖括号之后的索引。
    fn skip_type_args(&self, sig: &[usize], mut k: usize) -> usize {
        if self.text_at(sig, k) != Some("<") {
            return k;
        }
        let mut depth = 0usize;
        while k < sig.len() {
            match self.text_at(sig, k) {
                Some("<") => depth += 1,
                Some(">") => {
                    depth -= 1;
                    if depth == 0 {
                        return k + 1;
                    }
                }
                _ => {}
            }
            k += 1;
        }
        k
    }

    /// 主循环：遍历有效 Token，按类别分派声明/引用/作用域切换。
    fn run(&mut self) {
        // 只遍历有效 token（去掉注释与 EOF），便于判断前驱 / 后继。
        let sig: Vec<usize> = self
            .tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind != TokenKind::Comment && t.kind != TokenKind::Eof)
            .map(|(i, _)| i)
            .collect();

        let mut k = 0usize;
        while k < sig.len() {
            let Some((idx, text, line, col)) = self.token_at(&sig, k) else { break; };
            let kind = self.kind_at(&sig, k).unwrap_or(TokenKind::Eof);

            // 非标识符会清掉「跳过下一个标识符」的标记。
            // 非标识符会中断“跳过下一个标识符”的状态。
            if kind != TokenKind::Ident {
                self.skip_next_ident = false;
            }

            match kind {
                TokenKind::Keyword => match text.as_str() {
                    "fn" => {
                        if self.kind_at(&sig, k + 1) == Some(TokenKind::Ident) {
                            let Some((ni, name, nl, nc)) = self.token_at(&sig, k + 1) else {
                                k += 1;
                                continue;
                            };
                            self.fn_origin_scope = self.current_scope();
                            let owner = self.current_owner();
                            self.declare(ni, name.clone(), SymbolKind::Function, self.fn_origin_scope,
                                         owner, nl, nc, None);
                            self.fn_name = Some(name);
                            self.pending_params.clear();
                            self.in_params = false;
                            self.awaiting_fn_body = false;
                            k += 2;
                            continue;
                        }
                        k += 1;
                        continue;
                    }
                    "struct" | "enum" | "trait" | "interface" | "opcode" | "type" => {
                        if self.kind_at(&sig, k + 1) == Some(TokenKind::Ident) {
                            let Some((ni, name, nl, nc)) = self.token_at(&sig, k + 1) else {
                                k += 1;
                                continue;
                            };
                            let scope = self.current_scope();
                            let owner = self.current_owner();
                            self.declare(ni, name, SymbolKind::TypeName, scope, owner, nl, nc, None);
                            k += 2;
                            continue;
                        }
                        k += 1;
                        continue;
                    }
                    "import" => {
                        k += 1;
                        continue;
                    }
                    "impl" | "as" | "is" => {
                        self.skip_next_ident = true;
                        k += 1;
                        continue;
                    }
                    "let" | "mut" | "const" | "static" => {
                        // Lepus 样本多用 `TYPE name`；这里兜底处理 `let name = ...`。
                        if self.kind_at(&sig, k + 1) == Some(TokenKind::Ident) {
                            let Some((ni, name, nl, nc)) = self.token_at(&sig, k + 1) else {
                                k += 1;
                                continue;
                            };
                            let scope = self.current_scope();
                            let owner = self.current_owner();
                            let kind = if self.scopes.get(scope).map(|sc| sc.kind) == Some(ScopeKind::Global) {
                                SymbolKind::Global
                            } else {
                                SymbolKind::Local
                            };
                            self.declare(ni, name, kind, scope, owner, nl, nc, None);
                            k += 2;
                            continue;
                        }
                        k += 1;
                        continue;
                    }
                    "for" | "while" | "if" | "switch" | "match" | "loop" => {
                        // 控制头：其后的 `(` 若是循环变量声明，应随循环体一起结束。
                        // 带标签写法 `label: for (...)` 同样适用。
                        self.pending_control_paren = true;
                        k += 1;
                        continue;
                    }
                    _ => {
                        k += 1;
                        continue;
                    }
                },
                TokenKind::Type => {
                    // 类型名后跟标识符 = 声明：`int64 x` / `List<String> parts` / `int64 a[10]`
                    // 强转 `(int64)parts` 后面是 `)`，不会误判。
                    let mut j = k + 1;
                    j = self.skip_type_args(&sig, j);
                    if self.kind_at(&sig, j) == Some(TokenKind::Ident) {
                        let Some((ni, name, nl, nc)) = self.token_at(&sig, j) else {
                            k += 1;
                            continue;
                        };
                        if self.in_params {
                            self.push_param(ni, name, nl, nc);
                        } else {
                            let scope = self.current_scope();
                            let owner = self.current_owner();
                            let kind = if self.scopes.get(scope).map(|sc| sc.kind) == Some(ScopeKind::Global) {
                                SymbolKind::Global
                            } else {
                                SymbolKind::Local
                            };
                            self.declare(ni, name, kind, scope, owner, nl, nc, None);
                        }
                        k = j + 1;
                        continue;
                    }
                    k += 1;
                    continue;
                }
                TokenKind::Ident => {
                    let prev = if k > 0 { self.text_at(&sig, k - 1) } else { None };
                    let next = self.text_at(&sig, k + 1);

                    if self.skip_next_ident {
                        self.table.bindings.push(Binding {
                            token_index: idx,
                            name: text.clone(),
                            line,
                            col,
                            symbol: None,
                            kind: BindingKind::PathSegment,
                        });
                        self.skip_next_ident = false;
                        k += 1;
                        continue;
                    }
                    // 成员访问 `obj.field`：字段属于类型系统，不记类型 => 不解析。
                    if prev == Some(".") {
                        self.table.bindings.push(Binding {
                            token_index: idx,
                            name: text.clone(),
                            line,
                            col,
                            symbol: None,
                            kind: BindingKind::Member,
                        });
                        k += 1;
                        continue;
                    }
                    // 命名空间路径 `X::Y::name` 的段，交给模块系统处理。
                    if prev == Some("::") || next == Some("::") {
                        self.table.bindings.push(Binding {
                            token_index: idx,
                            name: text.clone(),
                            line,
                            col,
                            symbol: None,
                            kind: BindingKind::PathSegment,
                        });
                        k += 1;
                        continue;
                    }
                    // `name: TYPE` 形式的参数声明（另一种 Lepus 写法）。
                    if self.in_params && next == Some(":") {
                        self.push_param(idx, text.clone(), line, col);
                        k += 1;
                        continue;
                    }
                    self.resolve(idx, text.clone(), line, col);
                    k += 1;
                    continue;
                }
                TokenKind::Punct => match text.as_str() {
                    "{" => {
                        // 函数体的 {：开 Function 作用域并登记形参为符号。
                        if self.awaiting_fn_body {
                            let owner = self.fn_name.clone().unwrap_or_else(|| "anonymous".to_string());
                            self.push_scope(ScopeKind::Function, owner.clone());
                            let scope = self.current_scope();
                            for (pi, (pname, pl, pc)) in self.pending_params.clone().into_iter().enumerate() {
                                self.declare(idx, pname, SymbolKind::Parameter, scope, owner.clone(),
                                             pl, pc, Some(pi));
                            }
                            self.fn_name = None;
                            self.pending_params.clear();
                            self.in_params = false;
                            self.awaiting_fn_body = false;
                        } else {
                            let owner = self.current_owner();
                            self.push_scope(ScopeKind::Block, owner);
                        }
                    }
                    "}" => {
                        self.pop_scope();
                        // 循环体结束：连同控制头作用域一起弹出，循环变量随之失效。
                        let top = self.current_scope();
                        if self.scopes.get(top).map(|sc| sc.kind) == Some(ScopeKind::Control) {
                            self.stack.pop();
                        }
                    }
                    "(" => {
                        if self.pending_control_paren {
                            let owner = self.current_owner();
                            self.push_scope(ScopeKind::Control, owner);
                            self.pending_control_paren = false;
                        } else if self.fn_name.is_some() && !self.in_params && !self.awaiting_fn_body {
                            self.in_params = true;
                        }
                    }
                    ")" => {
                        if self.in_params {
                            self.in_params = false;
                            self.awaiting_fn_body = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
            k += 1;
        }
    }
}

// ---------------------------------------------------------------------------
// 对外 API 与绑定表渲染
// ---------------------------------------------------------------------------

/// 对词法 Token 流做符号与作用域分析。
/// - tokens：前端产出的 Token 流。返回 SymbolTable；含宏语法时整体降级返回空表。
///
/// 分析器内部所有作用域表、符号表与 Token 流访问都经 `get` 完成，
/// 输入 Token 序列不完整或作用域栈异常时只降级跳过，不会 panic。
pub fn analyze(tokens: &[Token]) -> SymbolTable {
    // 含宏语法时整体降级：展开前无法可靠识别符号。
    if tokens.iter().any(|t| t.kind == TokenKind::Macro) {
        return SymbolTable { degraded: true, ..Default::default() };
    }
    let mut analyzer = Analyzer::new(tokens);
    analyzer.run();
    analyzer.table
}

/// 把绑定表渲染成发给 AI 的提示词段落（声明表 + 引用绑定 + 诊断）。
/// - table：符号分析结果。降级或空表时返回空串。
pub fn render_bindings(table: &SymbolTable) -> String {
    if table.degraded || table.symbols.is_empty() {
        return String::new();
    }
    let mut s = String::new();
    s.push_str("## 三、符号与作用域绑定表（前端分析，仅名字、不含类型）\n\n");
    s.push_str("前端已解析作用域与名字绑定。以下 `S<n>` 是声明编号；同名标识符指向哪个声明已明确标出，请据此消歧。\n\n");
    s.push_str("### 声明\n\n```text\n");
    for sym in &table.symbols {
        s.push_str(&format!(
            "S{:<3} {:<14} {:<26} scope {}  decl {}:{}\n",
            sym.id,
            sym.kind.label(),
            sym.label(),
            sym.scope,
            sym.line,
            sym.col,
        ));
    }
    s.push_str("```\n\n### 标识符绑定（行:列  名字 -> 符号）\n\n```text\n");
    for b in &table.bindings {
        if b.kind == BindingKind::Declaration {
            continue; // 声明已在上面列出，绑定段只列引用
        }
        let target = match b.symbol {
            Some(id) => format!("S{}", id),
            None => "-".to_string(),
        };
        s.push_str(&format!(
            "{:>4}:{:<3} {:<22} -> {:<5} {}\n",
            b.line, b.col, b.name, target, b.kind.label(),
        ));
    }
    s.push_str("```\n\n");

    let errors: Vec<_> = table.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
    let warnings: Vec<_> = table.diagnostics.iter().filter(|d| d.severity == Severity::Warning).collect();
    if !errors.is_empty() || !warnings.is_empty() {
        s.push_str("### 前端符号提示\n\n");
        for d in errors.iter().chain(warnings.iter()) {
            s.push_str(&format!("- {}\n", d.render()));
        }
        s.push_str("\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lepus_frontend::lex;

    /// 测试辅助：词法分析 + 符号分析，并断言词法无错误。
    fn table(src: &str) -> SymbolTable {
        let (tokens, errs) = lex(src);
        assert!(errs.is_empty(), "lex errors: {:?}", errs);
        analyze(&tokens)
    }

    /// 测试辅助：按行号与名字查找某个非声明绑定。
    fn binding_at<'a>(t: &'a SymbolTable, line: usize, name: &str) -> Option<&'a Binding> {
        t.bindings.iter().find(|b| b.line == line && b.name == name && b.kind != BindingKind::Declaration)
    }

    /// 测试：函数形参遮蔽全局同名变量。
    #[test]
    fn parameter_shadows_global() {
        let t = table("int64 x = 1;\nfn f(int64 x) {\n  int64 y = x + 1;\n}\n");
        let global_x = t.symbols.iter().find(|s| s.kind == SymbolKind::Global && s.name == "x").unwrap();
        let param_x = t.symbols.iter().find(|s| s.kind == SymbolKind::Parameter && s.name == "x").unwrap();
        let use_x = binding_at(&t, 3, "x").unwrap();
        assert_eq!(use_x.symbol, Some(param_x.id), "函数体里的 x 应绑定到参数，而非全局 x");
        assert_ne!(use_x.symbol, Some(global_x.id));
    }

    /// 测试：泛型、成员访问与内建符号不报未解析。
    #[test]
    fn generic_and_member_and_builtin_are_not_unresolved() {
        let t = table("fn f() {\n  List<String> parts = input();\n  parts.split(\" \");\n  println(parts);\n}\n");
        let unresolved: Vec<_> = t.bindings.iter().filter(|b| b.kind == BindingKind::Unresolved).collect();
        assert!(unresolved.is_empty(), "内建/成员/泛型变量不应报未解析: {:?}", unresolved);
        assert!(t.symbols.iter().any(|s| s.name == "parts" && s.kind == SymbolKind::Local));
    }

    /// 测试：多个循环可复用同名循环变量。
    #[test]
    fn loop_variables_may_reuse_name() {
        // 真实 Lepus 样例常见：同一函数多个 for 复用 `i`，循环变量作用域仅限循环。
        let src = "fn main() {\n  for (int64 i = 0; i < 3; i = i + 1) { }\n  for (int64 i = 0; i < 5; i = i + 1) { }\n}\n";
        let t = table(src);
        assert!(t.diagnostics.iter().all(|d| d.severity != Severity::Error),
            "循环变量不应触发重复声明: {:?}", t.diagnostics);
    }

    /// 测试：形参重名报 Error。
    #[test]
    fn duplicate_parameter_is_error() {
        let t = table("fn f(int64 a, int64 a) { return a; }\n");
        assert!(t.diagnostics.iter().any(|d| d.severity == Severity::Error
            && d.message.contains("形参重名")));
    }

    /// 测试：同作用域局部变量重复声明报 Error。
    #[test]
    fn duplicate_local_is_error() {
        let t = table("fn f() {\n  int64 x = 1;\n  int64 x = 2;\n}\n");
        assert!(t.diagnostics.iter().any(|d| d.severity == Severity::Error));
    }

    /// 测试：未声明使用只报 Warning，不阻塞。
    #[test]
    fn undeclared_use_is_warning_only() {
        let t = table("fn f() {\n  return mysteryName;\n}\n");
        assert!(t.diagnostics.iter().any(|d| d.severity == Severity::Warning));
        assert!(!t.diagnostics.iter().any(|d| d.severity == Severity::Error));
    }

    /// 测试：含宏语法的源码整体降级。
    #[test]
    fn macro_source_degrades() {
        let t = table("$replace DOUBLE(x) ((x) + (x))\nfn main() { println(format(\"{}\", $DOUBLE(21))); }\n");
        assert!(t.degraded);
        assert!(t.bindings.is_empty());
        assert!(t.diagnostics.is_empty());
    }

    /// 测试：类型强转不被误判为变量声明。
    #[test]
    fn cast_is_not_a_declaration() {
        let t = table("fn main() {\n  String line = input();\n  int64 a = (int64)line;\n}\n");
        assert!(t.symbols.iter().any(|s| s.name == "line"));
        assert!(t.diagnostics.iter().all(|d| d.severity != Severity::Error));
    }
}

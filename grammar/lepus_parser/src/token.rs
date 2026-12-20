//! token.rs —— Token 类型与词法单元（Rust 产物）
//!
//! 由 HareParse 自动生成，请勿手工修改。
//!
//! 目标语言是 Rust（只用标准库，没有第三方依赖）：
//!   - Token 类型是一组 `i32` 常量（`TOKEN_<名字>`），`TOKEN_NAMES` 是名字表；
//!   - `value` 的类型由文法的 `%value_type` / `%union` 决定；两者都没写时是
//!     `i64`（词法器给出数字，其它 Token 给 0）；
//!   - 语义值**按值拷贝**，所以语义值类型要满足 `Copy + Default + Debug`
//!     （`i64` / `f64` / `bool` 这类标量天然满足；`%union` 生成的
//!     `ParserValue` 会 `#[derive(Clone, Copy, Default, Debug)]`）；
//!   - 与 Java / C# 产物逐项对齐：类型名用 PascalCase（Token / Parser /
//!     ParserError / Tree），方法名沿用同一套写法（`token_name` 等按 Rust
//!     的 snake_case 习惯）。


#[allow(dead_code, non_snake_case, unused_variables, unused_mut)]
#[allow(unused_imports, unused_assignments, unused_parens)]
#[allow(non_upper_case_globals)]

pub const TOKEN_STRING: i32 = 0;
pub const TOKEN_NUMBER: i32 = 1;
pub const TOKEN_VARIABLE: i32 = 2;
pub const TOKEN_ANNOTATION: i32 = 3;
pub const TOKEN_AT: i32 = 4;
pub const TOKEN_CT_MOVE_ONLY: i32 = 5;
pub const TOKEN_CT_COPY_ONLY: i32 = 6;
pub const TOKEN_CT_OPERATOR_DERIVE: i32 = 7;
pub const TOKEN_CT_OPERATOR_RIGHT: i32 = 8;
pub const TOKEN_CT_BORROW: i32 = 9;
pub const TOKEN_CT_STATIC_SOURCE: i32 = 10;
pub const TOKEN_CT_NATIVE: i32 = 11;
pub const TOKEN_CT_EXPORT: i32 = 12;
pub const TOKEN_MACRO_DEFINE: i32 = 13;
pub const TOKEN_MACRO_REPLACE: i32 = 14;
pub const TOKEN_MACRO_REPLACE_END: i32 = 15;
pub const TOKEN_MACRO_BODY: i32 = 16;
pub const TOKEN_MACRO_ITEM: i32 = 17;
pub const TOKEN_MACRO_MEMBER: i32 = 18;
pub const TOKEN_MACRO_MATCH: i32 = 19;
pub const TOKEN_MACRO_ELSE: i32 = 20;
pub const TOKEN_MACRO_ELIF: i32 = 21;
pub const TOKEN_MACRO_ELSE_IF: i32 = 22;
pub const TOKEN_MACRO_IMPLEMENT: i32 = 23;
pub const TOKEN_MACRO_REGEX: i32 = 24;
pub const TOKEN_MACRO_FOR: i32 = 25;
pub const TOKEN_MACRO_WHILE: i32 = 26;
pub const TOKEN_MACRO_LOOP: i32 = 27;
pub const TOKEN_MACRO_BREAK: i32 = 28;
pub const TOKEN_MACRO_CONTINUE: i32 = 29;
pub const TOKEN_MACRO_SET: i32 = 30;
pub const TOKEN_MACRO_LET: i32 = 31;
pub const TOKEN_MACRO_IF: i32 = 32;
pub const TOKEN_MACRO_IS: i32 = 33;
pub const TOKEN_MACRO_EXPR: i32 = 34;
pub const TOKEN_MACRO_IDENT: i32 = 35;
pub const TOKEN_MACRO_BLOCK: i32 = 36;
pub const TOKEN_MACRO_STMT: i32 = 37;
pub const TOKEN_MACRO_PATTERN: i32 = 38;
pub const TOKEN_MACRO_PARSE_EXPR: i32 = 39;
pub const TOKEN_MACRO_PARSE_IDENT: i32 = 40;
pub const TOKEN_MACRO_PARSE_TYPE: i32 = 41;
pub const TOKEN_MACRO_PARSE_BLOCK: i32 = 42;
pub const TOKEN_MACRO_PARSE_STMT: i32 = 43;
pub const TOKEN_MACRO_PARSE_PATTERN: i32 = 44;
pub const TOKEN_MACRO_NAME: i32 = 45;
pub const TOKEN_MACRO_FRAGMENT: i32 = 46;
pub const TOKEN_STRUCT: i32 = 47;
pub const TOKEN_OPCODE: i32 = 48;
pub const TOKEN_ENUM: i32 = 49;
pub const TOKEN_INT8: i32 = 50;
pub const TOKEN_INT16: i32 = 51;
pub const TOKEN_INT32: i32 = 52;
pub const TOKEN_INT64: i32 = 53;
pub const TOKEN_VOID: i32 = 54;
pub const TOKEN_BOOL: i32 = 55;
pub const TOKEN_CHAR_T: i32 = 56;
pub const TOKEN_TRUE: i32 = 57;
pub const TOKEN_FALSE: i32 = 58;
pub const TOKEN_NULL_PTR: i32 = 59;
pub const TOKEN_CONST: i32 = 60;
pub const TOKEN_MUT: i32 = 61;
pub const TOKEN_NEW: i32 = 62;
pub const TOKEN_EXPORT: i32 = 63;
pub const TOKEN_DROP: i32 = 64;
pub const TOKEN_STATIC: i32 = 65;
pub const TOKEN_FN: i32 = 66;
pub const TOKEN_LET: i32 = 67;
pub const TOKEN_CELL: i32 = 68;
pub const TOKEN_ARC: i32 = 69;
pub const TOKEN_WEAK: i32 = 70;
pub const TOKEN_ATOM: i32 = 71;
pub const TOKEN_RWLOCK: i32 = 72;
pub const TOKEN_COPY: i32 = 73;
pub const TOKEN_MOVE: i32 = 74;
pub const TOKEN_INLINE: i32 = 75;
pub const TOKEN_IMPL: i32 = 76;
pub const TOKEN_TYPE_KW: i32 = 77;
pub const TOKEN_UNSAFE: i32 = 78;
pub const TOKEN_MODULE: i32 = 79;
pub const TOKEN_IMPORT: i32 = 80;
pub const TOKEN_CAST_KW: i32 = 81;
pub const TOKEN_UINT8: i32 = 82;
pub const TOKEN_UINT16: i32 = 83;
pub const TOKEN_UINT32: i32 = 84;
pub const TOKEN_UINT64: i32 = 85;
pub const TOKEN_FLOAT32: i32 = 86;
pub const TOKEN_FLOAT64: i32 = 87;
pub const TOKEN_IF: i32 = 88;
pub const TOKEN_ELIF: i32 = 89;
pub const TOKEN_ELSE: i32 = 90;
pub const TOKEN_WHILE: i32 = 91;
pub const TOKEN_FOR: i32 = 92;
pub const TOKEN_IN: i32 = 93;
pub const TOKEN_LOOP: i32 = 94;
pub const TOKEN_RETURN: i32 = 95;
pub const TOKEN_MATCH: i32 = 96;
pub const TOKEN_BREAK: i32 = 97;
pub const TOKEN_YIELD: i32 = 98;
pub const TOKEN_CONTINUE: i32 = 99;
pub const TOKEN_DEFER: i32 = 100;
pub const TOKEN_SCOPE_EXIT: i32 = 101;
pub const TOKEN_WILDCARD: i32 = 102;
pub const TOKEN_TRAIT: i32 = 103;
pub const TOKEN_INTERFACE: i32 = 104;
pub const TOKEN_TYPE_TAG: i32 = 105;
pub const TOKEN_RAW_SIZE: i32 = 106;
pub const TOKEN_RAW_ALIGN: i32 = 107;
pub const TOKEN_INCREMENT: i32 = 108;
pub const TOKEN_DECREMENT: i32 = 109;
pub const TOKEN_PLUS: i32 = 110;
pub const TOKEN_MINUS: i32 = 111;
pub const TOKEN_STAR: i32 = 112;
pub const TOKEN_SLASH: i32 = 113;
pub const TOKEN_PERCENT: i32 = 114;
pub const TOKEN_ASSIGN: i32 = 115;
pub const TOKEN_ADD_ASSIGN: i32 = 116;
pub const TOKEN_SUB_ASSIGN: i32 = 117;
pub const TOKEN_MUL_ASSIGN: i32 = 118;
pub const TOKEN_DIV_ASSIGN: i32 = 119;
pub const TOKEN_MOD_ASSIGN: i32 = 120;
pub const TOKEN_AND_ASSIGN: i32 = 121;
pub const TOKEN_OR_ASSIGN: i32 = 122;
pub const TOKEN_XOR_ASSIGN: i32 = 123;
pub const TOKEN_SHL_ASSIGN: i32 = 124;
pub const TOKEN_SHR_ASSIGN: i32 = 125;
pub const TOKEN_EQ: i32 = 126;
pub const TOKEN_NE: i32 = 127;
pub const TOKEN_LE: i32 = 128;
pub const TOKEN_GE: i32 = 129;
pub const TOKEN_LT: i32 = 130;
pub const TOKEN_GT: i32 = 131;
pub const TOKEN_AND: i32 = 132;
pub const TOKEN_OR: i32 = 133;
pub const TOKEN_NOT: i32 = 134;
pub const TOKEN_ARROW: i32 = 135;
pub const TOKEN_ELLIPSIS: i32 = 136;
pub const TOKEN_DOUBLE_DOT_ASSIGN: i32 = 137;
pub const TOKEN_DOUBLE_DOT: i32 = 138;
pub const TOKEN_DOT: i32 = 139;
pub const TOKEN_LPAREN: i32 = 140;
pub const TOKEN_RPAREN: i32 = 141;
pub const TOKEN_LBRACE: i32 = 142;
pub const TOKEN_RBRACE: i32 = 143;
pub const TOKEN_LBRACKET: i32 = 144;
pub const TOKEN_RBRACKET: i32 = 145;
pub const TOKEN_SEMI: i32 = 146;
pub const TOKEN_COMMA: i32 = 147;
pub const TOKEN_COLON: i32 = 148;
pub const TOKEN_SCOPE: i32 = 149;
pub const TOKEN_AMP: i32 = 150;
pub const TOKEN_PIPE: i32 = 151;
pub const TOKEN_CARET: i32 = 152;
pub const TOKEN_TILDE: i32 = 153;
pub const TOKEN_SHL: i32 = 154;
pub const TOKEN_SHR: i32 = 155;
pub const TOKEN_FATARROW: i32 = 156;
pub const TOKEN_QUESTION: i32 = 157;
pub const TOKEN_FLIT: i32 = 158;
pub const TOKEN_ULIT: i32 = 159;
pub const TOKEN_HEXLIT: i32 = 160;
pub const TOKEN_BINLIT: i32 = 161;
pub const TOKEN_CHRLIT: i32 = 162;
pub const TOKEN_FSTRING: i32 = 163;
pub const TOKEN_TYPECHECK: i32 = 164;
pub const TOKEN_TYPE_ARGS_BEGIN: i32 = 165;
pub const TOKEN_TYPE_ARGS_END: i32 = 166;
pub const TOKEN_RAW_STAR: i32 = 167;
pub const TOKEN_REF_MUT: i32 = 168;
pub const TOKEN_REF_CONST: i32 = 169;
pub const TOKEN_REF_CELL: i32 = 170;
pub const TOKEN_REF_ARC: i32 = 171;
pub const TOKEN_REF_WEAK: i32 = 172;
pub const TOKEN_REF_ATOM: i32 = 173;
pub const TOKEN_REF_RWLOCK: i32 = 174;
pub const TOKEN_CLOSURE_ARGS_BEGIN: i32 = 175;
pub const TOKEN_CLOSURE_ARGS_END: i32 = 176;
pub const TOKEN_END: i32 = 177;
pub const TOKEN_INVALID: i32 = 178;

/// Token 名称表：下标就是 Token 类型的值（末尾多一个 INVALID）。
pub const TOKEN_NAMES: [&str; 179] = [
    "STRING",
    "NUMBER",
    "VARIABLE",
    "ANNOTATION",
    "AT",
    "CT_MOVE_ONLY",
    "CT_COPY_ONLY",
    "CT_OPERATOR_DERIVE",
    "CT_OPERATOR_RIGHT",
    "CT_BORROW",
    "CT_STATIC_SOURCE",
    "CT_NATIVE",
    "CT_EXPORT",
    "MACRO_DEFINE",
    "MACRO_REPLACE",
    "MACRO_REPLACE_END",
    "MACRO_BODY",
    "MACRO_ITEM",
    "MACRO_MEMBER",
    "MACRO_MATCH",
    "MACRO_ELSE",
    "MACRO_ELIF",
    "MACRO_ELSE_IF",
    "MACRO_IMPLEMENT",
    "MACRO_REGEX",
    "MACRO_FOR",
    "MACRO_WHILE",
    "MACRO_LOOP",
    "MACRO_BREAK",
    "MACRO_CONTINUE",
    "MACRO_SET",
    "MACRO_LET",
    "MACRO_IF",
    "MACRO_IS",
    "MACRO_EXPR",
    "MACRO_IDENT",
    "MACRO_BLOCK",
    "MACRO_STMT",
    "MACRO_PATTERN",
    "MACRO_PARSE_EXPR",
    "MACRO_PARSE_IDENT",
    "MACRO_PARSE_TYPE",
    "MACRO_PARSE_BLOCK",
    "MACRO_PARSE_STMT",
    "MACRO_PARSE_PATTERN",
    "MACRO_NAME",
    "MACRO_FRAGMENT",
    "STRUCT",
    "OPCODE",
    "ENUM",
    "INT8",
    "INT16",
    "INT32",
    "INT64",
    "VOID",
    "BOOL",
    "CHAR_T",
    "TRUE",
    "FALSE",
    "NULL_PTR",
    "CONST",
    "MUT",
    "NEW",
    "EXPORT",
    "DROP",
    "STATIC",
    "FN",
    "LET",
    "CELL",
    "ARC",
    "WEAK",
    "ATOM",
    "RWLOCK",
    "COPY",
    "MOVE",
    "INLINE",
    "IMPL",
    "TYPE_KW",
    "UNSAFE",
    "MODULE",
    "IMPORT",
    "CAST_KW",
    "UINT8",
    "UINT16",
    "UINT32",
    "UINT64",
    "FLOAT32",
    "FLOAT64",
    "IF",
    "ELIF",
    "ELSE",
    "WHILE",
    "FOR",
    "IN",
    "LOOP",
    "RETURN",
    "MATCH",
    "BREAK",
    "YIELD",
    "CONTINUE",
    "DEFER",
    "SCOPE_EXIT",
    "WILDCARD",
    "TRAIT",
    "INTERFACE",
    "TYPE_TAG",
    "RAW_SIZE",
    "RAW_ALIGN",
    "INCREMENT",
    "DECREMENT",
    "PLUS",
    "MINUS",
    "STAR",
    "SLASH",
    "PERCENT",
    "ASSIGN",
    "ADD_ASSIGN",
    "SUB_ASSIGN",
    "MUL_ASSIGN",
    "DIV_ASSIGN",
    "MOD_ASSIGN",
    "AND_ASSIGN",
    "OR_ASSIGN",
    "XOR_ASSIGN",
    "SHL_ASSIGN",
    "SHR_ASSIGN",
    "EQ",
    "NE",
    "LE",
    "GE",
    "LT",
    "GT",
    "AND",
    "OR",
    "NOT",
    "ARROW",
    "ELLIPSIS",
    "DOUBLE_DOT_ASSIGN",
    "DOUBLE_DOT",
    "DOT",
    "LPAREN",
    "RPAREN",
    "LBRACE",
    "RBRACE",
    "LBRACKET",
    "RBRACKET",
    "SEMI",
    "COMMA",
    "COLON",
    "SCOPE",
    "AMP",
    "PIPE",
    "CARET",
    "TILDE",
    "SHL",
    "SHR",
    "FATARROW",
    "QUESTION",
    "FLIT",
    "ULIT",
    "HEXLIT",
    "BINLIT",
    "CHRLIT",
    "FSTRING",
    "TYPECHECK",
    "TYPE_ARGS_BEGIN",
    "TYPE_ARGS_END",
    "RAW_STAR",
    "REF_MUT",
    "REF_CONST",
    "REF_CELL",
    "REF_ARC",
    "REF_WEAK",
    "REF_ATOM",
    "REF_RWLOCK",
    "CLOSURE_ARGS_BEGIN",
    "CLOSURE_ARGS_END",
    "END",
    "INVALID",
];
pub fn token_aliases() -> std::collections::HashMap<&'static str, &'static str> {
    std::collections::HashMap::from([
    ])
}


/// 词法单元：类型 + 词素 + 语义值 + 行列号。
#[derive(Clone, Debug)]
pub struct Token
{
    /// Token 类型（`TOKEN_*` 常量）。
    pub kind: i32,
    /// Token 词素。
    pub text: String,
    /// Token 语义值（`%value_type` / `%union` 决定类型；没写时是 `i64`）。
    pub value: i64,
    /// 词素起始行号（1 起）。
    pub line: u32,
    /// 词素起始列号（1 起）。
    pub column: u32,
    /// 词素起点的 UTF-8 字节偏移（0 起）。
    pub offset: u32,
}

impl Token
{
    /// 建一个空 Token（类型 `TOKEN_INVALID`、词素空串、位置 1:1）。
    pub fn new() -> Token
    {
        Token {
            kind: TOKEN_INVALID,
            text: String::new(),
            value: Default::default(),
            line: 1,
            column: 1,
            offset: 0,
        }
    }

    /// 建一个只带类型的 Token。
    pub fn with_kind(kind: i32) -> Token
    {
        let mut item = Token::new();
        item.kind = kind;
        item
    }

    /// 建一个带类型 / 词素 / 位置的 Token。
    pub fn at(kind: i32, text: &str, line: u32, column: u32) -> Token
    {
        Token {
            kind,
            text: text.to_string(),
            value: Default::default(),
            line,
            column,
            offset: 0,
        }
    }

    /// 取 Token 类型名；越界返回 `"INVALID"`。
    pub fn token_name(kind: i32) -> &'static str
    {
        if (kind < 0) || (kind as usize >= TOKEN_NAMES.len())
        {
            return "INVALID";
        }
        TOKEN_NAMES[kind as usize]
    }

    /// 取 Token 的显示文本：优先词素，没有词素时退回类型名。
    pub fn token_text(item: &Token) -> String
    {
        if !item.text.is_empty()
        {
            return item.text.clone();
        }
        Token::token_name(item.kind).to_string()
    }
}

impl Default for Token
{
    fn default() -> Token
    {
        Token::new()
    }
}

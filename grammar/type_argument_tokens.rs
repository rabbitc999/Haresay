// HareParse %posttokens（Rust 版）：在语法分析前处理整批 Token。
// 从 Lepus 的 syntax/type_argument_tokens.inc（C++）翻译而来，用于纯语法检查。
// 语义依赖 `M_IsKnownGenericName` / `M_IsKnownRawPointerType` 用保守近似替代：
//   泛型名：首字母大写，或源码里 struct/enum/trait/type 声明过的名字；
//   裸指针类型：本地声明过的类型名。

if tokens.is_empty() { return; }

// 类型片段上下文里放宽泛型名判定。
let type_fragment = tokens[0].kind == TOKEN_MACRO_PARSE_TYPE;

// 扫描源码中声明的本地类型名（struct/enum/trait/opcode/type 后紧跟的名字）。
let mut local_types: std::collections::HashSet<String> = std::collections::HashSet::new();
for i in 1..tokens.len() {
    let prev = tokens[i - 1].kind;
    if tokens[i].kind == TOKEN_VARIABLE
        && (prev == TOKEN_STRUCT || prev == TOKEN_ENUM || prev == TOKEN_TRAIT
            || prev == TOKEN_OPCODE || prev == TOKEN_TYPE_KW)
    {
        local_types.insert(tokens[i].text.clone());
    }
}
// 保守近似：大写开头或已声明的类型名视为泛型名。
let is_generic_name = |name: &str| -> bool {
    if name.is_empty() { return false; }
    let first = name.as_bytes()[0];
    (first >= b'A' && first <= b'Z') || local_types.contains(name)
};

// ---- 1) 识别容器类型实参边界：把 <...> 里的 < > 改成 TYPE_ARGS_BEGIN/END ----
let mut splits: Vec<(usize, Token)> = Vec::new();
let mut open = 1usize;
while open < tokens.len() {
    if tokens[open].kind != TOKEN_LT { open += 1; continue; }
    let name = tokens[open - 1].clone();
    // cast / 宏名 / fn 后的 < 不当作模板实参边界。
    let plain_outer = name.kind == TOKEN_CAST_KW || name.kind == TOKEN_MACRO_NAME || name.kind == TOKEN_FN;
    if !plain_outer {
        if (name.kind != TOKEN_VARIABLE && name.kind != TOKEN_COPY) || name.text.is_empty() {
            open += 1; continue;
        }
        if open >= 2 && (tokens[open - 2].kind == TOKEN_MACRO_DEFINE || tokens[open - 2].kind == TOKEN_MACRO_REPLACE) {
            open += 1; continue;
        }
        if !type_fragment && !is_generic_name(&name.text) {
            open += 1; continue;
        }
    }

    // 已消费一个 <，从深度 1 开始找配对的 >。
    let mut depth = 1usize;
    let mut rounds = 0i32;
    let mut squares = 0i32;
    let mut close = open + 1;
    while close < tokens.len() {
        let kind = tokens[close].kind;
        if kind == TOKEN_LT { depth += 1; }
        if kind == TOKEN_GT || kind == TOKEN_GE || kind == TOKEN_SHR || kind == TOKEN_SHR_ASSIGN {
            let width = if kind == TOKEN_SHR || kind == TOKEN_SHR_ASSIGN { 2usize } else { 1 };
            if depth <= width {
                if depth == width && rounds == 0 && squares == 0 { depth = 0; }
                break;
            }
            if kind == TOKEN_GE || kind == TOKEN_SHR_ASSIGN { break; }
            depth -= width;
        }
        if kind == TOKEN_LPAREN { rounds += 1; }
        if kind == TOKEN_LBRACKET { squares += 1; }
        if (kind == TOKEN_RPAREN && { rounds -= 1; rounds < 0 }) || (kind == TOKEN_RBRACKET && { squares -= 1; squares < 0 }) { break; }
        // fn 模板参数里的 = 是默认值，不构成边界。
        if kind == TOKEN_ASSIGN && depth == 1 && name.kind == TOKEN_FN { close += 1; continue; }
        let is_boundary = matches!(kind,
            TOKEN_SEMI | TOKEN_LBRACE | TOKEN_RBRACE | TOKEN_ASSIGN | TOKEN_PLUS | TOKEN_SLASH
            | TOKEN_STRING | TOKEN_CHRLIT | TOKEN_AND | TOKEN_OR | TOKEN_LE | TOKEN_SHL
            | TOKEN_SHL_ASSIGN | TOKEN_EQ | TOKEN_NE | TOKEN_FATARROW | TOKEN_ADD_ASSIGN
            | TOKEN_SUB_ASSIGN | TOKEN_MUL_ASSIGN | TOKEN_DIV_ASSIGN | TOKEN_MOD_ASSIGN
            | TOKEN_AND_ASSIGN | TOKEN_OR_ASSIGN | TOKEN_XOR_ASSIGN | TOKEN_INCREMENT);
        if is_boundary { break; }
        close += 1;
    }
    if depth != 0 { open = close + 1; continue; }

    depth = 0;
    for index in open..=close {
        let kind = tokens[index].kind;
        if kind == TOKEN_LT {
            if !plain_outer || depth != 0 { tokens[index].kind = TOKEN_TYPE_ARGS_BEGIN; }
            depth += 1;
        } else if kind == TOKEN_GT {
            if !plain_outer || depth != 1 { tokens[index].kind = TOKEN_TYPE_ARGS_END; }
            depth = depth.saturating_sub(1);
        // >= / >> / >>= 可能被词法器合并，需拆回 > 与 =。
        } else if kind == TOKEN_GE || kind == TOKEN_SHR || kind == TOKEN_SHR_ASSIGN {
            let original = kind;
            let part = |kind: i32, text: &str, delta: u32| {
                let mut t = tokens[index].clone();
                t.kind = kind; t.text = text.to_string(); t.column += delta; t.offset += delta;
                t
            };
            let first = if plain_outer && depth == 1 { TOKEN_GT } else { TOKEN_TYPE_ARGS_END };
            if original == TOKEN_GE {
                splits.push((index, part(TOKEN_ASSIGN, "=", 1)));
            } else {
                let second = if plain_outer && depth == 2 { TOKEN_GT } else { TOKEN_TYPE_ARGS_END };
                splits.push((index, part(second, ">", 1)));
                if original == TOKEN_SHR_ASSIGN { splits.push((index, part(TOKEN_ASSIGN, "=", 2))); }
                depth = depth.saturating_sub(1);
            }
            tokens[index] = part(first, ">", 0);
            depth = depth.saturating_sub(1);
        }
    }
    open = close + 1;
}

// 拆分结果从后往前插入，避免搬动后续 Token。
// 从后往前插入，避免前面的插入改变后续下标。
splits.sort_by_key(|(index, _)| std::cmp::Reverse(*index));
for (index, token) in splits {
    tokens.insert(index + 1, token);
}

// ---- 2) 后置引用修饰符：& 后紧跟 mut/const/cell/... 合并为单 token ----
let mut write = 0usize;
let mut read = 0usize;
while read < tokens.len() {
    let mut current = tokens[read].clone();
    if current.kind == TOKEN_AMP && read + 1 < tokens.len() {
        let next = tokens[read + 1].kind;
        let (merged, spelling) = match next {
            TOKEN_MUT => (TOKEN_REF_MUT, "&mut"),
            TOKEN_CONST => (TOKEN_REF_CONST, "&const"),
            TOKEN_CELL => (TOKEN_REF_CELL, "&cell"),
            TOKEN_ARC => (TOKEN_REF_ARC, "&arc"),
            TOKEN_WEAK => (TOKEN_REF_WEAK, "&weak"),
            TOKEN_ATOM => (TOKEN_REF_ATOM, "&atom"),
            TOKEN_RWLOCK => (TOKEN_REF_RWLOCK, "&rwlock"),
            _ => (0, ""),
        };
        if merged != 0 {
            current.kind = merged; current.text = spelling.to_string();
            read += 1; // 吞掉修饰符
        }
    }
    tokens[write] = current;
    write += 1; read += 1;
}
tokens.truncate(write);

// ---- 3) 只有类型名后的星号标记成 RAW_STAR（类型后缀），值位置保留乘法 ----
let mut index = 1usize;
while index < tokens.len() {
    if tokens[index].kind != TOKEN_STAR { index += 1; continue; }
    let explicitly_mutable = tokens[index - 1].kind == TOKEN_MUT;
    if explicitly_mutable && index < 2 { index += 1; continue; }
    let base_index = index - if explicitly_mutable { 2 } else { 1 };
    let base_kind = tokens[base_index].kind;
    // 基础类型/类型参数后的 * 是裸指针后缀，不是乘法。
    let is_type_star = matches!(base_kind,
        TOKEN_RAW_STAR | TOKEN_TYPE_ARGS_END | TOKEN_INT8 | TOKEN_INT16 | TOKEN_INT32 | TOKEN_INT64
        | TOKEN_UINT8 | TOKEN_UINT16 | TOKEN_UINT32 | TOKEN_UINT64 | TOKEN_FLOAT32 | TOKEN_FLOAT64
        | TOKEN_BOOL | TOKEN_CHAR_T | TOKEN_VOID);
    let is_local_type = base_kind == TOKEN_VARIABLE && (explicitly_mutable || type_fragment || local_types.contains(&tokens[base_index].text));
    if is_type_star || is_local_type { tokens[index].kind = TOKEN_RAW_STAR; }
    index += 1;
}

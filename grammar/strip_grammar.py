#!/usr/bin/env python3
"""从 Lepus 的 lepus.gram + lepus_token.gram 生成"纯语法检查"文法。

去掉所有语义动作（{ ... }）、%code/%epilogue/%main 代码块、C++ 专属指令，
只保留 token 声明和产生式，供 HareParse 生成 Rust parser 做严格语法检验。

用法：
    python grammar/strip_grammar.py <lepus.gram> <lepus_token.gram> <out.gram>
"""
import re
import sys
from pathlib import Path


def strip_actions(text: str) -> str:
    # 字符串与注释按原样/等量换行保留；动作内花括号按深度配对，
    # 保证只删除语义动作而不破坏文法结构。
    """把产生式里的 { ... } 语义动作替换为空（支持嵌套花括号）。"""
    out = []
    i = 0
    n = len(text)
    while i < n:
        c = text[i]
        if c == '"':  # 字符串字面量，整体拷贝
            out.append(c)
            i += 1
            while i < n:
                out.append(text[i])
                if text[i] == '\\' and i + 1 < n:
                    out.append(text[i + 1])
                    i += 2
                    continue
                if text[i] == '"':
                    i += 1
                    break
                i += 1
            continue
        if c == '/' and i + 1 < n and text[i + 1] == '*':  # 块注释
            j = text.find('*/', i + 2)
            j = n if j < 0 else j + 2
            comment = text[i:j]
            out.append('\n' * comment.count('\n'))  # 用等量的换行替代，保持行结构
            i = j
            continue
        if c == '/' and i + 1 < n and text[i + 1] == '/':  # 行注释
            j = text.find('\n', i)
            j = n if j < 0 else j
            i = j
            continue
        if c == '{':  # 语义动作：跳过，直到配对右括号
            depth = 0
            while i < n:
                if text[i] == '"':  # 动作里的字符串
                    i += 1
                    while i < n and text[i] != '"':
                        i += 2 if text[i] == '\\' else 1
                elif text[i] == '{':
                    depth += 1
                elif text[i] == '}':
                    depth -= 1
                    if depth == 0:
                        i += 1
                        break
                i += 1
            out.append(' ')
            continue
        out.append(c)
        i += 1
    return ''.join(out)


def main():
    """读取两份官方 Lepus 文法，剥离 C++ 专属内容并生成纯语法检查文法。

    argv[1:4] 依次为 lepus.gram、lepus_token.gram、输出路径；无返回值。
    """
    gram_path, token_path, out_path = map(Path, sys.argv[1:4])
    token_text = token_path.read_text(encoding='utf-8')
    gram_text = gram_path.read_text(encoding='utf-8')

    # token 声明：把 C++ 的 %posttokens include 换成 Rust 版实现
    # （C++ 版依赖语义会话，Rust 后端用保守近似实现同一词法后处理）
    token_text = re.sub(
        r'^%posttokens\s+include[^\n]*$',
        '%posttokens include "type_argument_tokens.rs"',
        token_text, flags=re.M,
    )
    # token 文件原本靠 %include 并入主文法，这里统一由 header 提供，去掉重复声明
    for pat in [r'^%mode[^\n]*$', r'^%start[^\n]*$']:
        token_text = re.sub(pat, '', token_text, flags=re.M, count=1)

    # 文法：去掉 C++ 专属指令与代码块；%mode/%start 统一由 header 提供
    for pat in [
        r'^%cpp_lexer[^\n]*$', r'^%namespace[^\n]*$', r'^%value_type[^\n]*$',
        r'^%include[^\n]*$', r'^%expect[^\n]*$', r'^%code\s+include[^\n]*$',
        r'^%epilogue\s+include[^\n]*$', r'^%main\s+include[^\n]*$',
        r'^%mode[^\n]*$', r'^%start[^\n]*$',
        # 保留 %expect：Lepus 文法有已知的稳定冲突（见原 lepus.gram 注释）
    ]:
        gram_text = re.sub(pat, '', gram_text, flags=re.M)

    # 去掉 %code ... %endcode 块
    gram_text = re.sub(r'%code\b[\s\S]*?%endcode', '', gram_text)

    # 剥离语义动作
    gram_text = strip_actions(gram_text)

    # 清理产生式：动作剥离后常留下空行/孤立的 |，规整成一行一条
    lines = []
    for line in gram_text.splitlines():
        s = line.strip()
        if not s or s == '|':
            continue
        lines.append(s)
    gram_text = '\n'.join(lines) + '\n'

    # 组合：token 声明在前，产生式在后，改成纯语法检查配置
    header = (
        '/* Lepus 纯语法检查文法 —— 由 grammar/strip_grammar.py 从官方 lepus.gram 生成。\n'
        ' * 只保留词法声明与产生式，语义动作已剥离；供 HareParse 生成 Rust parser。\n'
        ' * 请勿手工修改：改文法请改 Lepus 源仓库的 lepus.gram 后重新生成。 */\n'
        '%mode ielr\n'
        '%tree\n'          # 生成语法树；纯语法检查不需要语义动作
        '%expect 104\n'    # Lepus 文法的已知稳定冲突（与原 lepus.gram 一致）
        '%start program\n\n'
    )
    out_path.write_text(header + token_text.rstrip() + '\n\n' + gram_text, encoding='utf-8')
    print(f'wrote {out_path} ({len((header + token_text + gram_text).splitlines())} lines)')


if __name__ == '__main__':
    main()

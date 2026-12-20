#!/usr/bin/env bash
# 重新生成严格语法检查器（HareParse → Rust parser）。
#
# 前置条件：
#   1. D:/Desktop/Workspace/Lepus 提供官方 lepus.gram / lepus_token.gram
#   2. D:/Desktop/Workspace/HareParse 提供 HareParse.exe（Rust 后端）
# 用法：bash grammar/regenerate.sh
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
PROJECT="$(cd "$HERE/.." && pwd)"
LEPUS="${LEPUS_ROOT:-D:/Desktop/Workspace/Lepus}"
HP="${HAREPARSE_ROOT:-D:/Desktop/Workspace/HareParse}"
HPexe="$HP/build/bin/HareParse.exe"
OUT="$HP/tmp/lepus_check_regen"

echo "[1/5] 剥离语义动作，生成纯语法检查文法..."
python "$HERE/strip_grammar.py" "$LEPUS/source/lepus.gram" "$LEPUS/source/lepus_token.gram" "$HERE/lepus_check.gram"

echo "[2/5] HareParse 生成 Rust parser..."
rm -rf "$OUT" && mkdir -p "$OUT"
"$HPexe" "$HERE/lepus_check.gram" --lang rust --mode ielr --out-dir "$OUT" --no-teach > "$OUT/generation.log" 2>&1 || {
    tail -30 "$OUT/generation.log"; exit 1;
}

echo "[3/5] 拷贝生成文件到 lepus_parser crate..."
cp "$OUT/src/parser.rs" "$HERE/lepus_parser/src/parser.rs"
cp "$OUT/src/token.rs" "$HERE/lepus_parser/src/token.rs"

echo "[4/5] 修正 crate 属性（#![...] → #[...]，作为模块编译）..."
python - "$HERE/lepus_parser/src" <<'PY'
from pathlib import Path
import sys
for name in ('parser.rs', 'token.rs'):
    p = Path(sys.argv[1]) / name
    p.write_text(p.read_text(encoding='utf-8').replace('#![allow(', '#[allow('), encoding='utf-8')
PY

echo "[5/5] 验证 crate 编译..."
cd "$HERE/lepus_parser" && cargo test -q

echo "完成。严格语法检查器已更新。"

# Haresay

> 一个"偷懒"的翻译器：自己不真正理解 Lepus，而是让 AI 把 Lepus 程序翻译成 Rust 或 Python，再请真实的 Lepus 编译器当裁判验货。

**名字的由来**：`Hare` 是野兔（Lepus 的英译），`say` 是"转述"——合起来谐音 `hearsay`（道听途说）。这正是一台 AI 翻译器干的事：把 Lepus 的话"转述"成 Rust / Python；而 `hearsay` 在法律上"不可全信、需佐证"的含义，又恰好对上了这个项目请真实编译器当裁判验货的设定。（旧名 Lepus-Rust 直白但没记忆点，工作区目录沿用旧名。）

## 这项目到底在干什么

Lepus 是一门编程语言。想把 Lepus 程序变成能运行的 Rust / Python 程序，传统做法是从零写一套编译器——要处理语义分析、类型系统、代码生成，工作量非常大。

这个项目走了另一条路：把机器擅长的事情交给代码，把需要"理解"的事情交给 AI。

```
Lepus 源码
   │
   ├─► 前端体检：词法 + 文法检查（只判断"写得对不对"，不理解含义）
   │
   ├─► 真实编译器运行一遍：拿到它的输出，当作标准答案
   │
   ▼
发给 AI：源码 + Token 流 + 编译器输出 + 提示词
   │
   ▼
AI 翻译成 Rust / Python
   │
   ▼
编译 → 运行 → 和标准答案比对
   │
   └─► 不对？把真实报错发回给 AI，让它重发完整结果（最多 5 次）
```

一句话概括：**前端把关，AI 翻译，编译器验货，错了重来。**

它刻意不手写 Lepus 的语义分析和代码生成——这是有意为之，也是这个项目的笑点。

## 两种玩法

这个工具有两种截然不同的用法，区别只在于**你有没有一个能运行的真实 Lepus 编译器**。

### 玩法一：指定编译器 → 当"翻译器"用

配好 `[target].lepus`（或 `--lepus <path>`）指向真实编译器后，它就成了一台有权威参照的翻译器：

- `direct` 模式：**不调用 AI**，直接跑真实编译器，原样输出它的结果——用来取标准答案、做测试基准。
- `rust` / `python` 模式：先跑编译器拿到权威输出，再连同源码一起发给 AI，让 AI 翻译时对齐真实行为——有 ground truth 兜底，翻得更准。

适合：你手上有能编译的 Lepus，想要可信的翻译结果或标准输出。

### 玩法二：不指定编译器 → 当"AI 编译器"用

不配 `lepus` 时，完全靠 AI 理解源码并翻译：

- 只能用 `rust` / `python` 模式，AI 凭借源码 + Token 流 + 提示词工作，跳过编译器参考段。
- `direct` 模式会直接报错——它本质上就是"跑编译器"，没编译器可跑。

适合：没有可用的 Lepus 编译器，或者就是想验证"AI 能不能自己看懂这门语言"。

> 一句话：**有编译器，它是翻译器；没编译器，它是 AI 编译器。** 编译器始终是可选增强，不是启动前提（仅 `direct` 例外）。

## 三种工作模式

`config.toml` 里的 `target.backend` 决定它怎么干活，也可以用 `--backend` 临时切换。

| 模式 | 谁在干活 | 适合什么时候用 |
|---|---|---|
| `rust`（默认） | AI 输出 Rust 代码，本机用 `rustc` 编译、运行、比对 | 想要一份真正能跑的 Rust 程序 |
| `python` | AI 输出 Python 代码，本机用 `python` 运行、比对 | Rust 不好写、想快速验证逻辑 |
| `direct` | **不调用 AI**，直接运行真实的 Lepus 编译器，原样输出它的结果 | 拿标准答案、做测试基准（调试用，必须配编译器） |

配了编译器时，前两种模式会把编译器输出作为"参考答案"一起发给 AI；没配就跳过。`direct` 模式必须配置编译器路径，否则报错。

`rust` / `python` 还支持单文件（`single`）和多文件工程（`project`）两种形态。AI 的回复里必须带一个 `--self-test` 自测入口和一个 ` ```tests ` 测试块（2–8 条），做任何一步失败都会触发自动纠错。

## 快速开始

### 准备

1. 装好 Rust 工具链（能跑 `cargo`）。
2. 准备一个 OpenAI 兼容的 API（项目默认配的是 DeepSeek），拿到 API key。
3. 可选：一个编译好的真实 Lepus 编译器（想用 `direct` 模式或给 AI 提供参考时需要）。

### 配置

编辑 `config.toml`，最少填这几项：

```toml
[api]
api_key = "你的 key"
model = "deepseek-flash"

[target]
backend = "rust"        # rust / python / direct
lepus = "path/to/lepus" # 真实编译器路径；不配也能用 rust/python 模式

[prompts]
runtime_context = true  # 注入本机编码等事实，防止中文变乱码
```

API key 也可以走环境变量 `AI_REPLY_API_KEY`，不必写进文件。

### 跑第一个程序

```bash
# 直接给一段源码
cargo run -- run --text 'fn main() { println(format("{}", 1 + 1)); }'

# 转译一个文件
cargo run -- run --file path/to/program.lep

# 懒得打命令：把 .lep 文件拖到程序上
cargo run -- path/to/program.lep

# 看看 AI 收到的提示词长什么样（调试提示词时很有用）
cargo run -- prompt --file path/to/program.lep
```

想换模式：`cargo run -- run --file x.lep --backend python`。

## 常用命令

按你想做的事分类，而不是按字母顺序：

**日常使用**

```bash
cargo run -- config                     # 看看当前生效的配置
cargo run -- cases                      # 列出内置测试用例
cargo run -- run --file x.lep           # 转译并验证（含自动纠错）
cargo run -- run --file x.lep --show-reasoning  # 同时完整打印 AI 的思维链
cargo run -- prompt --case sum_1_100    # 查看将发给 AI 的完整提示词
```

**批量与验证**

```bash
cargo run -- eval --round r1                         # 批量跑所有用例
cargo run -- verify --round ext --dir responses/     # 校验别的模型给的回复
cargo run -- check --response reply.txt --expect 5050 --backend direct
```

`cargo run -- help` 可以看全部参数。

## 几个有意思的设计

### 前端只当"语文老师"，不当"翻译官"

前端只判断源码在词法、文法上是否合法，然后产出 Token 流；它不理解代码含义，也不生成目标代码。文法检查不是拍脑袋数括号，而是用官方 `lepus.gram` 剥离语义动作后、经 HareParse 生成的 IELR(1) 解析器真正解析整份源码，语法错误会带精确行列号和期望的 token。

那些要等预处理后才存在的语法（宏 `$macro`、编译选项 `$!FLAG`、编译期注解等）会自动"降级"到轻量检查，交给 AI 去展开——规则写在系统提示词里。

### 高级认字先生：只记名字，不记类型

前端在词法/文法之后还会跑一遍**符号与作用域分析**（`src/lepus_symbols.rs`）：建符号表、走作用域栈，给每个标识符标出它指向哪个声明。函数参数 `x` 遮蔽全局 `x` 时，绑定表会明确写出函数体里的 `x` 指向 `param#f:0`——AI 不用再猜同名标识符是谁。

刻意**不记类型**：不做类型推断、泛型约束、重载决议。类型信息 AI 自己能从声明和上下文推出来，硬做就变成重写真实编译器的语义分析，复杂度爆炸。这份绑定表放在提示词的「三、符号与作用域绑定表」段。

顺手抓两类错误：**同一作用域重复声明**和**形参重名**是确定错误，直接拦下；**未声明使用**只作参考提示（可能是内建或外部符号），不阻塞。规则对齐真实编译器：循环变量（`for (int64 i = ...)`）作用域仅限循环体，同函数多个 for 可复用 `i`；函数重复定义是覆盖而非报错；含宏源码整体降级（宏有卫生性，展开前绑定无法确定）。用真实 Lepus 的 306 个样例校验过，零误报拦截。

由 `[symbols].enabled` 控制，关闭则退回纯词法 + 文法门禁。

### 标准库 API 像 Rust 官方文档一样人工维护

`prompts/core_api.md` 是 `std::core` 的 API 摘要：类型用大括号包住、方法归并到类型块里，函数体和 `__` 开头的内部符号都剔除了。它作为稳定区内容放进每次请求的开头，既省 token 又能命中缓存。文件是手写的，改它不用动代码——Rust 生态里本来也没有"从源码生成 std 文档"这种脚本。

### 中文乱码：从"删掉中文"到"修好编码"

一个真实踩过的坑：harness 用 UTF-8 解码子进程输出，而 Windows 上的 Python 默认按系统代码页（GBK/cp936）输出中文，结果就是乱码。模型看到乱码，不是去修编码，而是干脆把中文删掉——语言被降级了。

现在用两层办法堵住：

1. 每次请求探测本机 stdout 编码（`PYTHONIOENCODING` / `chcp` / locale），连同时间、系统、工具链版本一起注入提示词，并明确要求：程序必须输出 UTF-8（Python 用 `sys.stdout.reconfigure(encoding="utf-8")`），**禁止删除、剥离或把中文翻译成英文**——乱码是编码问题，不是文本问题。
2. runner 侧给 Python 子进程设 `PYTHONIOENCODING=utf-8`，从根上让字节正确。

这部分由 `[prompts].runtime_context` 控制，`--runtime-context off` 可关掉；5 个系统提示词里也各有一段同样的规则作为冗余。

### 把 AI 的思维链留下来

`[api].thinking = true` 时，请求会带上 `{"thinking":{"type":"enabled"}}`，模型在 `reasoning_content` 字段里返回自然语言思考过程。harness 现在把这段思维链**全文**接住并落盘，而不是只数个字符就丢掉——毕竟"看 AI 是怎么想的"本身就是实验的一部分。

- 每轮 AI 调用后，思维链写到 `runs/<stamp>/attempt_N/reasoning.txt`；没有内容时不留空文件。
- `run` 默认在命令行显示前 12 行预览并给出完整文件路径；加 `--show-reasoning` 打印全文。
- `eval` 把每轮思维链随其他产物一并保存，批量报告的 `summary.md` 增加 `reasoning chars` 一列，指向这些文件。

实测一条：`deepseek-flash` 翻译 `gcd(84,36)` 时会先在思维链里纠结"用户说要 Rust，但系统提示词要求输出 Python"，最后按系统提示词走——这些权衡过程现在都能看到。

### 出错会自己改

任何一步失败（编译不过、自测不过、输出不符），harness 会把上一轮完整回复 + 真实诊断一起发回模型，要求它**重发完整代码**，而不是打补丁。每个用例一共 `1 + max_retries` 次机会，默认 5 次。

## 目录结构

```
src/
  main.rs             命令与流水线（体检 → AI → 校验 → 纠错）
  lepus_frontend.rs   前端：词法 + 严格文法检查 + Token 流
  lepus_symbols.rs    符号与作用域：名字绑定 + 绑定表（不记类型）
  lepus_compiler.rs   调用真实 Lepus 编译器
  lepus_modules.rs    模块系统：import 解析 + 符号提取 + core 摘要
  lepus_context.rs    运行时上下文（终端编码事实 + UTF-8 硬指令）
  prompt.rs           提示词组装 + 上下文裁剪
  config.rs           配置解析
  client.rs           OpenAI 兼容客户端
  extract.rs          按模式提取代码块 / tests
  runner.rs           rustc / python 构建运行
grammar/              严格语法检查器（HareParse 生成，零外部依赖）
prompts/              5 个系统提示词 + core API 摘要
tests/cases.json      基准用例
config.toml           配置文件
runs/                 运行产物（已加入 .gitignore，不进版本控制）
```

## 常见疑问

**Q：一定要配置真实 Lepus 编译器吗？**
不一定，这正是两种玩法的分界。配了就是"翻译器"模式（`direct` 能直接跑，其他模式有参考答案）；没配就是"AI 编译器"模式，纯靠 AI 翻译（`direct` 会报错，只能用 `rust` / `python`）。

**Q：为什么不直接调用编译器生成代码？**
本项目刻意不实现语义分析和代码生成，把这部分交给 AI，用真实编译器做验证。这是一次"让 AI 当编译器后端"的实验。

**Q：AI 翻错了怎么办？**
会自动纠错：把真实报错发回去让它重写，最多 5 次。批量跑完可以用 `verify` 单独看哪些没过。

**Q：前端会不会把合法的宏代码判成语法错误？**
不会。带宏、`$!FLAG`、属性等预处理期特性的源码会自动降级到轻量检查，交给 AI 处理。

---

## 许可证

本项目采用 [MIT License](LICENSE)，Copyright (c) 2026 小兔糖糖_OvO (rabbitc999)。可自由使用、修改与再分发，但请保留版权与许可声明。

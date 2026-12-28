//! Prompt assembly + context-window management.
//!
//! The system prompt is a plain English Markdown file chosen by target
//! (language x mode), read from disk on every call so prompt engineering
//! iterations need no rebuild. Context management estimates tokens and trims
//! the oldest repair turns when the prompt would exceed `context_window`.

use crate::client::{Message, Role};
use crate::config::Config;
use anyhow::{Context, Result};

// ---------------------------------------------------------------------------
// 提示词组装
// ---------------------------------------------------------------------------

/// Read the system prompt configured for the active target.
/// - cfg：配置，由此决定提示词路径。返回文件内容；读取失败时返回带路径的 Err。
pub fn system_prompt(cfg: &Config) -> Result<String> {
    let path = cfg.system_prompt_path();
    std::fs::read_to_string(path)
        .with_context(|| format!("cannot read system prompt {}", path.display()))
}

/// Build the chat messages for one request.
/// `bare` = baseline mode: no system prompt at all, just the raw request.
///
/// 分区（prompt-cache friendly）：
///   - 稳定区：系统提示词 + std::core API 摘要（所有请求相同，命中 context cache）；
///   - 不稳定区：用户消息（源码 + Token 流 + import 模块 + 可见符号）。
/// - cfg：配置；request：用户请求正文；bare：基线模式（无系统提示词，只发原文）。
/// 返回消息列表；读取系统提示词失败时返回 Err。
pub fn build_messages(cfg: &Config, request: &str, bare: bool) -> Result<Vec<Message>> {
    if bare {
        return Ok(vec![Message::user(request.to_string())]);
    }
    let mut messages = vec![Message::system(system_prompt(cfg)?)];
    // 稳定区：手写固化的 core API 摘要（md 文件）。像 Rust std 文档一样人工维护，
    // 不从源码生成——内容完全静态、可人工审阅，也更容易命中 prompt cache。
    if cfg.modules_enabled {
        if let Ok(text) = std::fs::read_to_string(&cfg.core_api) {
            if !text.trim().is_empty() {
                messages.push(Message::system(text.trim_end().to_string()));
            }
        }
    }
    // 不稳定区：运行时事实（时间/OS/工具链/stdout 编码）+ 必须 UTF-8、不许降级语言的
    // 硬指令。单独成一条短 system message，只有这段 miss cache，稳定前缀不受影响。
    let runtime = crate::lepus_context::render(cfg);
    if !runtime.trim().is_empty() {
        messages.push(Message::system(runtime.trim_end().to_string()));
    }
    messages.push(Message::user(request.to_string()));
    Ok(messages)
}

// ---------------------------------------------------------------------------
// 会话展平与 token 估算
// ---------------------------------------------------------------------------

/// Flatten the conversation into a single text file (for inspection and for
/// sub-agents that play the role of the model under test).
/// - messages：消息列表。返回拼接后的文本。
pub fn flatten(messages: &[Message]) -> String {
    let mut out = String::new();
    for m in messages {
        let role = match m.role {
            Role::System => "SYSTEM MESSAGE",
            Role::User => "USER MESSAGE",
            Role::Assistant => "ASSISTANT MESSAGE",
        };
        out.push_str(&format!("===== {role} =====\n{}\n\n", m.content.trim_end()));
    }
    out
}

/// Rough token estimate: ASCII ~4 chars per token, non-ASCII ~1 token per char
/// (same heuristic as ai-companion's `estimate_tokens`).
/// - text：待估算文本。返回估算的整数 token 数。
pub fn estimate_tokens(text: &str) -> usize {
    let mut n = 0usize;
    let mut ascii_run = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_run += 1;
        } else {
            n += (ascii_run + 3) / 4 + 1;
            ascii_run = 0;
        }
    }
    n + (ascii_run + 3) / 4
}

/// 估算消息列表的 token 数：每条正文估算值 + 4（角色等固定开销）。
pub fn estimate_messages_tokens(messages: &[Message]) -> usize {
    messages.iter().map(|m| estimate_tokens(&m.content) + 4).sum()
}

/// Trim the oldest repair turns (assistant reply + user feedback pairs) until
/// the estimated prompt fits into `context_window - reserve_output`.
///
/// The initial exchange (system prompt if any + the original user request) is
/// never dropped. Returns `true` when at least one turn was removed.
/// - messages：就地裁剪的消息列表；context_window：上下文窗口；reserve_output：为输出预留的 token。
///
/// 固定前缀长度通过 `first()` 判断而非直接索引，保证空消息列表也能安全返回 false；
/// 裁剪以 `drain` 成对移除最早的 assistant/user 修复轮次，不破坏对话顺序。
pub fn trim_context(messages: &mut Vec<Message>, context_window: u32, reserve_output: u32) -> bool {
    if context_window == 0 || messages.is_empty() {
        return false;
    }
    // 预算 = 窗口 - 预留输出；预留过大导致非正时退回整个窗口。
    let budget = {
        let b = context_window.saturating_sub(reserve_output) as usize;
        if b == 0 { context_window as usize } else { b }
    };
    // Pinned prefix: system (optional) + first user request.
    // 固定前缀 = system（可选）+ 首条 user 请求，永不裁剪。
    let base = if messages.first().map(|m| &m.role) == Some(&Role::System) && messages.len() >= 2 { 2 } else { 1 };
    let mut trimmed = false;
    while estimate_messages_tokens(messages) > budget && messages.len() > base + 2 {
        // Drop the oldest repair turn: assistant reply followed by feedback.
        // 一轮修复 = assistant 回复 + user 反馈，成对删除。
        messages.drain(base..base + 2);
        trimmed = true;
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试辅助：用指定角色与正文构造一条消息。
    fn msg(role: Role, content: &str) -> Message {
        Message { role, content: content.to_string() }
    }

    /// 测试：ASCII 与非 ASCII 文本的 token 估算量级正确。
    #[test]
    fn token_estimate_basics() {
        assert!(estimate_tokens("hello world") >= 2);
        assert!(estimate_tokens("你好世界") >= 4);
    }

    /// 测试：超预算时裁掉最早轮次且保留固定前缀。
    #[test]
    fn trims_oldest_turns_but_keeps_prefix() {
        let mut msgs = vec![
            msg(Role::System, "sys"),
            msg(Role::User, "request"),
            msg(Role::Assistant, &"a".repeat(400)), // 100 tokens
            msg(Role::User, &"b".repeat(400)),
            msg(Role::Assistant, &"c".repeat(400)),
            msg(Role::User, &"d".repeat(400)),
        ];
        // Budget ~ 250 tokens: only the latest pair fits besides the prefix.
        let trimmed = trim_context(&mut msgs, 300, 50);
        assert!(trimmed);
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[0].role, Role::System);
        assert_eq!(msgs[1].content, "request");
        assert!(msgs[2].content.starts_with('c'));
        assert!(msgs[3].content.starts_with('d'));
    }

    /// 测试：窗口为 0 或预算充足时不裁剪。
    #[test]
    fn no_trim_when_within_budget_or_disabled() {
        let mut msgs = vec![msg(Role::User, "request"), msg(Role::Assistant, "x"), msg(Role::User, "y")];
        assert!(!trim_context(&mut msgs, 0, 4096));
        assert!(!trim_context(&mut msgs, 32768, 4096));
        assert_eq!(msgs.len(), 3);
    }
}

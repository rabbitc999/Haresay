//! OpenAI-compatible `chat/completions` client.
//!
//! Adapted from `ai-companion/cli/src/ai.rs` (same protocol subset: `messages`,
//! non-streaming choice parsing, bearer auth, `base_url` normalization), trimmed
//! down to the single non-streaming call this experiment needs. Adds two
//! request knobs used by the experiment config: `max_tokens` (max output) and
//! `thinking` (DeepSeek-style `{"type": "enabled" | "disabled"}`).

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

// ---------------------------------------------------------------------------
// 对话数据模型
// ---------------------------------------------------------------------------

/// 对话消息角色：system（系统）、user（用户）、assistant（助手），序列化为小写。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

/// 一条对话消息：角色 + 文本内容。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    /// 消息发送方角色，决定序列化后的 `role` 字段。
    pub role: Role,
    /// 消息正文，直接作为请求 JSON 的 `content` 字段发送。
    pub content: String,
}

impl Message {
    /// 构造系统消息。text：消息正文；返回构造好的 Message。
    pub fn system(text: impl Into<String>) -> Self {
        Self { role: Role::System, content: text.into() }
    }
    /// 构造用户消息。text：消息正文；返回构造好的 Message。
    pub fn user(text: impl Into<String>) -> Self {
        Self { role: Role::User, content: text.into() }
    }
    /// 构造助手消息。text：消息正文；返回构造好的 Message。
    pub fn assistant(text: impl Into<String>) -> Self {
        Self { role: Role::Assistant, content: text.into() }
    }
}

// ---------------------------------------------------------------------------
// 请求与响应协议体
// ---------------------------------------------------------------------------

/// DeepSeek-style thinking switch: `{"type": "enabled"}` / `{"type": "disabled"}`.
#[derive(Serialize)]
struct ThinkingParam {
    #[serde(rename = "type")]
    kind: &'static str,
}

/// 发给 chat/completions 的请求体；stream 固定为 false（非流式）。
#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [Message],
    temperature: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    thinking: ThinkingParam,
    stream: bool,
}

/// 响应体：只消费第一个 choice，usage 字段可缺省。
#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
    #[serde(default)]
    usage: Option<Usage>,
}

/// 单个候选项：消息正文与结束原因（finish_reason）。
#[derive(Deserialize)]
struct Choice {
    message: Option<ResponseMessage>,
    finish_reason: Option<String>,
}

/// 响应消息：content 是正文，reasoning_content 是 DeepSeek 思维链。
#[derive(Deserialize)]
struct ResponseMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
}

/// token 用量统计；缺省字段在解析时按 0 处理。
#[derive(Deserialize, Default, Clone)]
struct Usage {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
}

/// 一次非流式 chat completion 的解析结果：正文、思维链、结束原因与 token 用量。
#[derive(Debug, Clone, Default)]
pub struct ChatOutcome {
    /// 首个 choice 的 `message.content`，缺失时为空串。
    pub text: String,
    /// Full chain-of-thought text returned in `reasoning_content` (empty when
    /// thinking is disabled or the model returns none). Kept verbatim so the
    /// harness can persist and display how the model reasoned.
    pub reasoning: String,
    /// Number of characters in `reasoning` (kept for compact logging/compat).
    pub reasoning_chars: usize,
    /// 服务端给出的结束原因，例如 `stop` 或 `length`。
    pub finish_reason: Option<String>,
    /// 输入 token 数，响应未携带 usage 时按 0 处理。
    pub prompt_tokens: u64,
    /// 输出 token 数，响应未携带 usage 时按 0 处理。
    pub completion_tokens: u64,
}

// ---------------------------------------------------------------------------
// HTTP 客户端
// ---------------------------------------------------------------------------

/// OpenAI 兼容客户端：持有 HTTP 客户端、端点、密钥与生成参数。
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
    temperature: f32,
    max_tokens: u32,
    thinking: bool,
}

impl Client {
    /// 构造客户端。
    ///
    /// - base_url：OpenAI 兼容端点，可带 `/v1` 或 `/chat/completions` 后缀；
    /// - api_key：Bearer 密钥，为空时请求会提前失败；
    /// - model：模型 id；temperature：采样温度，夹到 0.0..=2.0；
    /// - max_tokens：最大输出 token；thinking：是否开启 DeepSeek 式思维链；
    /// - timeout_secs：HTTP 超时秒数，至少 1 秒。
    /// 返回 Result；底层 reqwest::Client 构建失败时返回 Err。
    pub fn new(
        base_url: &str,
        api_key: &str,
        model: &str,
        temperature: f32,
        max_tokens: u32,
        thinking: bool,
        timeout_secs: u64,
    ) -> Result<Self> {
        // 至少 1 秒，避免 0 被当成“立即超时”。
        let timeout = Duration::from_secs(timeout_secs.max(1));
        // Same normalization as ai-companion: accept a base URL ending in
        // `/v1`, `/v1/`, `/chat/completions` or nothing at all.
        // 先归一化：去掉末尾斜杠与端点后缀，后面统一拼 /chat/completions。
        let base_url = base_url
            .trim_end_matches('/')
            .trim_end_matches("/chat/completions")
            .to_string();
        Ok(Self {
            http: reqwest::Client::builder().timeout(timeout).build()?,
            base_url,
            api_key: api_key.to_string(),
            model: model.to_string(),
            temperature: temperature.clamp(0.0, 2.0),
            max_tokens,
            thinking,
        })
    }

    /// 返回归一化后的 chat/completions 完整 URL。
    pub fn url(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    /// 发起一次非流式请求并解析首个 choice。
    ///
    /// - messages：完整对话消息列表。
    /// 返回 ChatOutcome（正文、思维链、token 用量、结束原因）。
    /// 密钥为空、HTTP 非 2xx、无 choices 或 JSON 解析失败时返回 Err。
    ///
    /// 这是请求路径上对服务端响应做解析的唯一入口：choices、message 与 usage
    /// 全部通过 `into_iter().next()` 与 `Option` 兜底处理，不按下标取值，
    /// 畸形或截断的响应只会返回 Err 或空字段，不会让进程 panic。
    pub async fn chat(&self, messages: &[Message]) -> Result<ChatOutcome> {
        // 提前校验密钥，避免发出注定被 401 拒绝的请求。
        if self.api_key.trim().is_empty() {
            return Err(anyhow!(
                "API key is empty: set `api.api_key` in config.toml, set AI_REPLY_API_KEY, or pass --api-key"
            ));
        }
        let body = ChatRequest {
            model: &self.model,
            messages,
            temperature: self.temperature,
            max_tokens: if self.max_tokens > 0 { Some(self.max_tokens) } else { None },
            thinking: ThinkingParam { kind: if self.thinking { "enabled" } else { "disabled" } },
            stream: false,
        };
        let resp = self
            .http
            .post(self.url())
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .context("request to chat/completions failed")?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            // 截断错误正文，防止超长错误页刷屏日志。
            let cut: String = text.chars().take(600).collect();
            return Err(anyhow!("server returned HTTP {status}: {cut}"));
        }
        let parsed: ChatResponse = resp.json().await.context("failed to parse response JSON")?;
        let usage = parsed.usage.clone().unwrap_or_default();
        // 非流式响应只取第一个候选。
        let choice = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("response contained no choices"))?;
        let msg = choice.message.unwrap_or(ResponseMessage { content: None, reasoning_content: None });
        let reasoning = msg.reasoning_content.unwrap_or_default();
        let reasoning_chars = reasoning.chars().count();
        Ok(ChatOutcome {
            text: msg.content.unwrap_or_default(),
            reasoning,
            reasoning_chars,
            finish_reason: choice.finish_reason,
            prompt_tokens: usage.prompt_tokens.unwrap_or(0),
            completion_tokens: usage.completion_tokens.unwrap_or(0),
        })
    }
}

//! Minimal Anthropic Messages API client with SSE streaming and prompt-cache markers.

use std::collections::BTreeMap;
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use vni_copilot_core::CoreError;

use crate::sse::SseParser;

pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";

pub fn base_url_from_env() -> String {
    std::env::var("VN_COPILOT_ANTHROPIC_BASE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CacheControl {
    #[serde(rename = "type")]
    pub kind: &'static str,
}

impl CacheControl {
    pub fn ephemeral() -> Self {
        Self { kind: "ephemeral" }
    }
}

/// Content blocks we send back to the API (system, user and assistant turns).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<CacheControl>,
    },
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    ToolResult {
        tool_use_id: String,
        content: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        is_error: Option<bool>,
    },
}

impl ContentBlock {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            cache_control: None,
        }
    }

    /// Text block marked as a prompt-cache breakpoint.
    pub fn cached_text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            cache_control: Some(CacheControl::ephemeral()),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiMessage {
    pub role: String,
    pub content: Vec<ContentBlock>,
}

impl ApiMessage {
    pub fn user_text(text: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: vec![ContentBlock::text(text)],
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolChoice {
    Auto,
    Any,
    None,
    Tool { name: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct StreamRequest {
    pub model: String,
    pub max_tokens: u32,
    pub stream: bool,
    pub system: Vec<ContentBlock>,
    pub messages: Vec<ApiMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
}

impl StreamRequest {
    pub fn new(model: impl Into<String>, max_tokens: u32) -> Self {
        Self {
            model: model.into(),
            max_tokens,
            stream: true,
            system: Vec::new(),
            messages: Vec::new(),
            tools: Vec::new(),
            tool_choice: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Usage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
}

impl Usage {
    pub fn add(&mut self, other: &Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_creation_input_tokens += other.cache_creation_input_tokens;
        self.cache_read_input_tokens += other.cache_read_input_tokens;
    }
}

#[derive(Debug, Clone, Deserialize)]
struct UsagePatch {
    #[serde(default)]
    input_tokens: Option<u64>,
    #[serde(default)]
    output_tokens: Option<u64>,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
}

impl UsagePatch {
    fn apply(&self, usage: &mut Usage) {
        if let Some(v) = self.input_tokens {
            usage.input_tokens = v;
        }
        if let Some(v) = self.output_tokens {
            usage.output_tokens = v;
        }
        if let Some(v) = self.cache_creation_input_tokens {
            usage.cache_creation_input_tokens = v;
        }
        if let Some(v) = self.cache_read_input_tokens {
            usage.cache_read_input_tokens = v;
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolInvocation {
    pub id: String,
    pub name: String,
    pub input: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct MessageResult {
    pub text: String,
    /// Assistant content blocks in stream order, ready to append to the conversation.
    pub content: Vec<ContentBlock>,
    pub tool_uses: Vec<ToolInvocation>,
    pub stop_reason: Option<String>,
    pub usage: Usage,
}

#[derive(Deserialize)]
struct ApiErrorBody {
    error: ApiErrorDetail,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiErrorDetail {
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub message: String,
}

#[derive(Deserialize)]
struct MessageStart {
    #[serde(default)]
    usage: Usage,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum BlockStart {
    Text {
        #[serde(default)]
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[allow(clippy::enum_variant_names)]
enum Delta {
    TextDelta {
        text: String,
    },
    InputJsonDelta {
        partial_json: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct MessageDelta {
    #[serde(default)]
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum StreamEvent {
    #[serde(rename = "message_start")]
    MessageStart { message: MessageStart },
    #[serde(rename = "content_block_start")]
    ContentBlockStart {
        index: usize,
        content_block: BlockStart,
    },
    #[serde(rename = "content_block_delta")]
    ContentBlockDelta { index: usize, delta: Delta },
    #[serde(rename = "content_block_stop")]
    ContentBlockStop {
        #[allow(dead_code)]
        index: usize,
    },
    #[serde(rename = "message_delta")]
    MessageDelta {
        delta: MessageDelta,
        #[serde(default)]
        usage: Option<UsagePatch>,
    },
    #[serde(rename = "message_stop")]
    MessageStop,
    #[serde(rename = "error")]
    Error { error: ApiErrorDetail },
    #[serde(other)]
    Other,
}

enum PartialBlock {
    Text(String),
    ToolUse {
        id: String,
        name: String,
        json: String,
    },
}

#[derive(Default)]
struct StreamState {
    blocks: BTreeMap<usize, PartialBlock>,
    usage: Usage,
    stop_reason: Option<String>,
}

impl StreamState {
    fn handle_data<F: FnMut(&str)>(
        &mut self,
        data: &str,
        on_text: &mut F,
    ) -> Result<(), CoreError> {
        if data.trim().is_empty() || data.trim() == "[DONE]" {
            return Ok(());
        }
        let event: StreamEvent = serde_json::from_str(data)
            .map_err(|e| CoreError::Parse(format!("SSE event không hợp lệ: {e}")))?;
        match event {
            StreamEvent::MessageStart { message } => {
                self.usage = message.usage;
            }
            StreamEvent::ContentBlockStart {
                index,
                content_block,
            } => match content_block {
                BlockStart::Text { text } => {
                    if !text.is_empty() {
                        on_text(&text);
                    }
                    self.blocks.insert(index, PartialBlock::Text(text));
                }
                BlockStart::ToolUse { id, name } => {
                    self.blocks.insert(
                        index,
                        PartialBlock::ToolUse {
                            id,
                            name,
                            json: String::new(),
                        },
                    );
                }
                BlockStart::Other => {}
            },
            StreamEvent::ContentBlockDelta { index, delta } => match delta {
                Delta::TextDelta { text } => {
                    if let Some(PartialBlock::Text(buf)) = self.blocks.get_mut(&index) {
                        buf.push_str(&text);
                        on_text(&text);
                    }
                }
                Delta::InputJsonDelta { partial_json } => {
                    if let Some(PartialBlock::ToolUse { json, .. }) = self.blocks.get_mut(&index) {
                        json.push_str(&partial_json);
                    }
                }
                Delta::Other => {}
            },
            StreamEvent::ContentBlockStop { .. } => {}
            StreamEvent::MessageDelta { delta, usage } => {
                if delta.stop_reason.is_some() {
                    self.stop_reason = delta.stop_reason;
                }
                if let Some(patch) = &usage {
                    patch.apply(&mut self.usage);
                }
            }
            StreamEvent::MessageStop => {}
            StreamEvent::Error { error } => {
                let status = match error.kind.as_str() {
                    "overloaded_error" => 529,
                    "rate_limit_error" => 429,
                    "authentication_error" => 401,
                    _ => 500,
                };
                let code = if error.kind.is_empty() {
                    "stream_error".to_string()
                } else {
                    error.kind
                };
                let message = if error.message.is_empty() {
                    "Claude stream error".to_string()
                } else {
                    error.message
                };
                return Err(CoreError::Ai {
                    status,
                    code,
                    message,
                });
            }
            StreamEvent::Other => {}
        }
        Ok(())
    }

    fn finish(self) -> Result<MessageResult, CoreError> {
        let mut text = String::new();
        let mut content = Vec::new();
        let mut tool_uses = Vec::new();
        for block in self.blocks.into_values() {
            match block {
                PartialBlock::Text(t) => {
                    if t.is_empty() {
                        continue;
                    }
                    text.push_str(&t);
                    content.push(ContentBlock::text(t));
                }
                PartialBlock::ToolUse { id, name, json } => {
                    let input: serde_json::Value = if json.trim().is_empty() {
                        serde_json::json!({})
                    } else {
                        serde_json::from_str(&json).map_err(|e| {
                            CoreError::Parse(format!("tool_use `{name}` có JSON không hợp lệ: {e}"))
                        })?
                    };
                    content.push(ContentBlock::ToolUse {
                        id: id.clone(),
                        name: name.clone(),
                        input: input.clone(),
                    });
                    tool_uses.push(ToolInvocation { id, name, input });
                }
            }
        }
        Ok(MessageResult {
            text,
            content,
            tool_uses,
            stop_reason: self.stop_reason,
            usage: self.usage,
        })
    }
}

#[derive(Clone)]
pub struct ClaudeClient {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl ClaudeClient {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Result<Self, CoreError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|e| CoreError::Config(format!("khởi tạo HTTP client cho Claude: {e}")))?;
        Ok(Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
        })
    }

    /// Stream one Messages API response, calling `on_text` for each text delta.
    pub async fn stream_message<F: FnMut(&str)>(
        &self,
        request: &StreamRequest,
        on_text: &mut F,
    ) -> Result<MessageResult, CoreError> {
        let response = self
            .http
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .json(request)
            .send()
            .await
            .map_err(|e| CoreError::Ai {
                status: 0,
                code: "NETWORK_ERROR".into(),
                message: format!("{e}"),
            })?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            let mut code = format!("http_{}", status.as_u16());
            let mut message = if body.trim().is_empty() {
                status.to_string()
            } else {
                body.trim().to_string()
            };
            if let Ok(parsed) = serde_json::from_str::<ApiErrorBody>(&body) {
                if !parsed.error.kind.is_empty() {
                    code = parsed.error.kind;
                }
                if !parsed.error.message.is_empty() {
                    message = parsed.error.message;
                }
            }
            if message.len() > 600 {
                message.truncate(600);
            }
            return Err(CoreError::Ai {
                status: status.as_u16(),
                code,
                message,
            });
        }

        let mut parser = SseParser::default();
        let mut state = StreamState::default();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| CoreError::Ai {
                status: 0,
                code: "STREAM_ERROR".into(),
                message: format!("{e}"),
            })?;
            for data in parser.push(&bytes) {
                state.handle_data(&data, on_text)?;
            }
        }
        for data in parser.finish() {
            state.handle_data(&data, on_text)?;
        }
        state.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn sample_request() -> StreamRequest {
        let mut req = StreamRequest::new("claude-sonnet-5-5", 1024);
        req.system = vec![
            ContentBlock::cached_text("Bạn là trợ lý."),
            ContentBlock::cached_text("Dữ liệu: ..."),
        ];
        req.messages = vec![ApiMessage::user_text("Phân tích VCB")];
        req.tools = vec![ToolDef {
            name: "get_quote".into(),
            description: "Lấy báo giá".into(),
            input_schema: serde_json::json!({"type":"object","properties":{"symbols":{"type":"array","items":{"type":"string"}}}}),
        }];
        req.tool_choice = Some(ToolChoice::Auto);
        req
    }

    const STREAM_BODY: &str = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[],\"model\":\"claude-sonnet-5-5\",\"stop_reason\":null,\"usage\":{\"input_tokens\":120,\"output_tokens\":1,\"cache_creation_input_tokens\":80,\"cache_read_input_tokens\":40}}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"bí mật\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Xin chào \"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"bạn\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"get_quote\",\"input\":{}}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"symbols\\\":\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"[\\\"VCB\\\"]}\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
        "event: ping\n",
        "data: {\"type\":\"ping\"}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":50}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );

    #[tokio::test]
    async fn streams_text_and_tool_use_and_sends_cache_markers() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .and(header("x-api-key", "test-key"))
            .and(header("anthropic-version", ANTHROPIC_VERSION))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "text/event-stream")
                    .set_body_string(STREAM_BODY),
            )
            .expect(1)
            .mount(&server)
            .await;

        let client = ClaudeClient::new(server.uri(), "test-key").unwrap();
        let mut deltas: Vec<String> = Vec::new();
        let result = client
            .stream_message(&sample_request(), &mut |d| deltas.push(d.to_string()))
            .await
            .unwrap();

        assert_eq!(result.text, "Xin chào bạn");
        assert_eq!(deltas, vec!["Xin chào ", "bạn"]);
        assert_eq!(result.tool_uses.len(), 1);
        assert_eq!(result.tool_uses[0].id, "toolu_1");
        assert_eq!(result.tool_uses[0].name, "get_quote");
        assert_eq!(
            result.tool_uses[0].input,
            serde_json::json!({"symbols": ["VCB"]})
        );
        assert_eq!(result.stop_reason.as_deref(), Some("tool_use"));
        assert_eq!(result.content.len(), 2, "thinking block is ignored");
        assert_eq!(
            result.usage,
            Usage {
                input_tokens: 120,
                output_tokens: 50,
                cache_creation_input_tokens: 80,
                cache_read_input_tokens: 40
            }
        );

        let requests = server.received_requests().await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
        assert_eq!(body["stream"], true);
        assert_eq!(body["model"], "claude-sonnet-5-5");
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["system"][1]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["tools"][0]["name"], "get_quote");
        assert_eq!(body["tool_choice"]["type"], "auto");
        assert_eq!(body["messages"][0]["role"], "user");
        assert!(body.get("tool_choice").is_some());
    }

    #[tokio::test]
    async fn maps_http_errors_to_coded_core_errors() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(
                ResponseTemplate::new(401)
                    .set_body_json(serde_json::json!({"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}})),
            )
            .mount(&server)
            .await;
        let client = ClaudeClient::new(server.uri(), "bad").unwrap();
        let err = client
            .stream_message(&sample_request(), &mut |_| {})
            .await
            .unwrap_err();
        match &err {
            CoreError::Ai {
                status,
                code,
                message,
            } => {
                assert_eq!(*status, 401);
                assert_eq!(code, "authentication_error");
                assert_eq!(message, "invalid x-api-key");
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Unauthorized);
        assert!(!err.is_retryable());

        let server429 = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(
                ResponseTemplate::new(429)
                    .set_body_json(serde_json::json!({"type":"error","error":{"type":"rate_limit_error","message":"slow down"}})),
            )
            .mount(&server429)
            .await;
        let client = ClaudeClient::new(server429.uri(), "k").unwrap();
        let err = client
            .stream_message(&sample_request(), &mut |_| {})
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::RateLimited);
        assert!(err.is_retryable());
    }

    #[tokio::test]
    async fn maps_stream_error_event() {
        let server = MockServer::start().await;
        let body = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n";
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&server)
            .await;
        let client = ClaudeClient::new(server.uri(), "k").unwrap();
        let err = client
            .stream_message(&sample_request(), &mut |_| {})
            .await
            .unwrap_err();
        match &err {
            CoreError::Ai { status, code, .. } => {
                assert_eq!(*status, 529);
                assert_eq!(code, "overloaded_error");
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(err.is_retryable());
    }
}

//! Client for the local OpenCode service HTTP API. Free OpenCode models only run
//! through OpenCode itself, so the app bridges to the service already running on
//! `127.0.0.1` (connection info in `~/.local/state/opencode/service.json`).
//!
//! Each completion creates a throwaway session with every tool denied, sends one
//! prompt, waits until the session is idle, reads the assistant reply + token
//! usage, and deletes the session again.

use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::{Method, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use vni_copilot_core::CoreError;

const OPENCODE_USERNAME: &str = "opencode";
const SESSION_TITLE: &str = "VN Market Copilot";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(3);

const NOT_FOUND_MESSAGE: &str = "Chưa tìm thấy OpenCode service trên máy. Hãy cài đặt và mở OpenCode (hoặc chạy `opencode serve --service`) rồi thử lại.";
const UNAVAILABLE_MESSAGE: &str =
    "Không kết nối được tới OpenCode service. Hãy mở OpenCode rồi thử lại.";

#[derive(Debug, Clone, PartialEq)]
pub struct OpenCodeConnection {
    pub url: String,
    pub password: String,
}

impl OpenCodeConnection {
    /// Discover the running OpenCode service from its state file.
    pub fn discover() -> Result<Self, CoreError> {
        let path = state_file_path().ok_or_else(|| CoreError::Config(NOT_FOUND_MESSAGE.into()))?;
        Self::from_state_file(&path)
    }

    pub fn from_state_file(path: &Path) -> Result<Self, CoreError> {
        let raw = std::fs::read_to_string(path).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                CoreError::Config(NOT_FOUND_MESSAGE.into())
            } else {
                CoreError::Config(format!(
                    "Không đọc được thông tin OpenCode service ({}): {err}",
                    path.display()
                ))
            }
        })?;
        let state: ServiceState = serde_json::from_str(&raw).map_err(|err| {
            CoreError::Config(format!("Thông tin OpenCode service không hợp lệ: {err}"))
        })?;
        let url = state.url.trim().trim_end_matches('/').to_string();
        let password = state.password.trim().to_string();
        if url.is_empty() || password.is_empty() {
            return Err(CoreError::Config(
                "Thông tin OpenCode service thiếu url hoặc password.".into(),
            ));
        }
        Ok(Self { url, password })
    }
}

#[derive(Deserialize)]
struct ServiceState {
    url: String,
    password: String,
}

fn state_file_path() -> Option<PathBuf> {
    let state_home = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let home = if cfg!(windows) {
                std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
            } else {
                std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
            }?;
            Some(PathBuf::from(home).join(".local").join("state"))
        })?;
    Some(state_home.join("opencode").join("service.json"))
}

/// Token usage normalized to the fields stored in SQLite.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_input_tokens: u64,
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

#[derive(Debug, Clone)]
pub struct OpenCodeReply {
    pub text: String,
    pub usage: Usage,
}

#[derive(Clone)]
pub struct OpenCodeClient {
    http: reqwest::Client,
    url: String,
    password: String,
}

impl OpenCodeClient {
    pub fn new(connection: OpenCodeConnection) -> Result<Self, CoreError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|e| CoreError::Config(format!("khởi tạo HTTP client cho OpenCode: {e}")))?;
        Ok(Self {
            http,
            url: connection.url.trim_end_matches('/').to_string(),
            password: connection.password,
        })
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{}", self.url, path))
            .basic_auth(OPENCODE_USERNAME, Some(&self.password))
    }

    /// Check that the service is reachable and accepts our credentials.
    pub async fn health(&self) -> Result<(), CoreError> {
        let resp = self
            .request(Method::GET, "/api/info")
            .timeout(HEALTH_TIMEOUT)
            .send()
            .await
            .map_err(|err| map_transport_error(err, &self.url))?;
        ensure_success(resp).await.map(|_| ())
    }

    pub async fn complete(&self, model: &str, prompt: &str) -> Result<OpenCodeReply, CoreError> {
        let (provider, model_id) = parse_model_ref(model)?;
        let session = self.create_session(provider, model_id).await?;
        let result = async {
            self.send_prompt(&session, prompt).await?;
            self.wait_idle(&session).await?;
            self.read_reply(&session).await
        }
        .await;
        if let Err(err) = self.delete_session(&session).await {
            tracing::debug!(error = %err, "không xoá được phiên OpenCode tạm");
        }
        result
    }

    async fn create_session(&self, provider: &str, model_id: &str) -> Result<String, CoreError> {
        let body = json!({
            "title": SESSION_TITLE,
            "model": { "id": model_id, "providerID": provider },
            "permissions": [{ "action": "*", "resource": "*", "effect": "deny" }],
        });
        let resp = self
            .request(Method::POST, "/api/session")
            .json(&body)
            .send()
            .await
            .map_err(|err| map_transport_error(err, &self.url))?;
        let resp = ensure_success(resp).await?;
        #[derive(Deserialize)]
        struct Envelope {
            data: SessionData,
        }
        #[derive(Deserialize)]
        struct SessionData {
            id: String,
        }
        let envelope: Envelope = resp.json().await.map_err(|err| {
            CoreError::Parse(format!("Phản hồi tạo phiên OpenCode không hợp lệ: {err}"))
        })?;
        if envelope.data.id.trim().is_empty() {
            return Err(CoreError::Parse(
                "OpenCode không trả về mã phiên làm việc.".into(),
            ));
        }
        Ok(envelope.data.id)
    }

    async fn send_prompt(&self, session: &str, prompt: &str) -> Result<(), CoreError> {
        let resp = self
            .request(Method::POST, &format!("/api/session/{session}/prompt"))
            .json(&json!({ "text": prompt, "resume": true }))
            .send()
            .await
            .map_err(|err| map_transport_error(err, &self.url))?;
        ensure_success(resp).await.map(|_| ())
    }

    async fn wait_idle(&self, session: &str) -> Result<(), CoreError> {
        let resp = self
            .request(
                Method::POST,
                &format!("/api/experimental/session/{session}/wait"),
            )
            .send()
            .await
            .map_err(|err| map_transport_error(err, &self.url))?;
        ensure_success(resp).await.map(|_| ())
    }

    async fn read_reply(&self, session: &str) -> Result<OpenCodeReply, CoreError> {
        let resp = self
            .request(
                Method::GET,
                &format!("/api/session/{session}/message?order=asc"),
            )
            .send()
            .await
            .map_err(|err| map_transport_error(err, &self.url))?;
        let resp = ensure_success(resp).await?;
        let envelope: MessagesEnvelope = resp.json().await.map_err(|err| {
            CoreError::Parse(format!(
                "Phản hồi danh sách tin nhắn OpenCode không hợp lệ: {err}"
            ))
        })?;
        let message = envelope
            .data
            .into_iter()
            .rev()
            .find(|m| m.kind == "assistant")
            .ok_or_else(|| CoreError::Parse("OpenCode không trả về tin nhắn trợ lý.".into()))?;
        if let Some(err) = message.error.as_ref() {
            return Err(map_structured_error(err));
        }
        if message.finish.as_deref() == Some("error") {
            return Err(CoreError::Ai {
                status: 500,
                code: "OPENCODE_ERROR".into(),
                message: "OpenCode kết thúc lượt với lỗi không rõ nguyên nhân. Vui lòng thử lại."
                    .into(),
            });
        }
        let text = message
            .content
            .iter()
            .filter(|part| part.kind == "text")
            .map(|part| part.text.trim())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if text.trim().is_empty() {
            return Err(CoreError::Parse("OpenCode trả về câu trả lời rỗng.".into()));
        }
        let tokens = message.tokens.unwrap_or_default();
        let usage = Usage {
            input_tokens: tokens.input,
            output_tokens: tokens.output.saturating_add(tokens.reasoning),
            cache_creation_input_tokens: tokens.cache.write,
            cache_read_input_tokens: tokens.cache.read,
        };
        Ok(OpenCodeReply {
            text: text.trim().to_string(),
            usage,
        })
    }

    async fn delete_session(&self, session: &str) -> Result<(), CoreError> {
        let resp = self
            .request(Method::DELETE, &format!("/api/session/{session}"))
            .send()
            .await
            .map_err(|err| map_transport_error(err, &self.url))?;
        ensure_success(resp).await.map(|_| ())
    }
}

fn parse_model_ref(model: &str) -> Result<(&str, &str), CoreError> {
    let trimmed = model.trim();
    let (provider, id) = trimmed.split_once('/').ok_or_else(|| {
        CoreError::Config(format!(
            "model OpenCode phải có dạng provider/model: {model}"
        ))
    })?;
    let provider = provider.trim();
    let id = id.trim();
    if provider.is_empty() || id.is_empty() {
        return Err(CoreError::Config(format!(
            "model OpenCode phải có dạng provider/model: {model}"
        )));
    }
    Ok((provider, id))
}

#[derive(Deserialize)]
struct MessagesEnvelope {
    data: Vec<AssistantMessage>,
}

#[derive(Deserialize)]
struct AssistantMessage {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    content: Vec<ContentPart>,
    #[serde(default)]
    finish: Option<String>,
    #[serde(default)]
    error: Option<StructuredError>,
    #[serde(default)]
    tokens: Option<TokenInfo>,
}

#[derive(Deserialize)]
struct ContentPart {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Deserialize)]
struct StructuredError {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    status: Option<u16>,
    #[serde(default, rename = "retryAfterMs")]
    retry_after_ms: Option<u64>,
}

#[derive(Deserialize, Default)]
struct TokenInfo {
    #[serde(default)]
    input: u64,
    #[serde(default)]
    output: u64,
    #[serde(default)]
    reasoning: u64,
    #[serde(default)]
    cache: CacheInfo,
}

#[derive(Deserialize, Default)]
struct CacheInfo {
    #[serde(default)]
    read: u64,
    #[serde(default)]
    write: u64,
}

async fn ensure_success(resp: Response) -> Result<Response, CoreError> {
    if resp.status().is_success() {
        Ok(resp)
    } else {
        Err(http_error(resp).await)
    }
}

async fn http_error(resp: Response) -> CoreError {
    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    let detail = extract_error_detail(&body);
    match status {
        401 | 403 => CoreError::Ai {
            status,
            code: "OPENCODE_AUTH".into(),
            message: "OpenCode service từ chối xác thực (có thể service vừa khởi động lại). Hãy thử lại sau vài giây.".into(),
        },
        404 => CoreError::Ai {
            status,
            code: "OPENCODE_ENDPOINT_NOT_FOUND".into(),
            message: "OpenCode service không tìm thấy API cần dùng (phiên bản OpenCode có thể chưa tương thích).".into(),
        },
        _ => CoreError::Ai {
            status,
            code: format!("OPENCODE_HTTP_{status}"),
            message: format!("OpenCode service lỗi ({status}): {detail}"),
        },
    }
}

fn extract_error_detail(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "không có thông tin lỗi".into();
    }
    let from_json = serde_json::from_str::<Value>(trimmed)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|err| {
                    err.get("message")
                        .and_then(Value::as_str)
                        .or_else(|| err.as_str())
                })
                .or_else(|| value.get("message").and_then(Value::as_str))
                .map(str::to_string)
        });
    truncate(&from_json.unwrap_or_else(|| trimmed.to_string()), 400)
}

fn map_structured_error(err: &StructuredError) -> CoreError {
    let is_free_limit = err.kind == "provider.free-limit"
        || err.message.contains("Free usage limit")
        || err.message.contains("FreeUsageLimitError");
    if is_free_limit {
        let mut message = String::from("Hết hạn mức model miễn phí của OpenCode.");
        if let Some(ms) = err.retry_after_ms.filter(|ms| *ms > 0) {
            let minutes = ms.div_ceil(60_000).max(1);
            message.push_str(&format!(" Có thể thử lại sau khoảng {minutes} phút."));
        }
        message.push_str(
            " Hoặc đổi sang model khác trong config/models.toml (hoặc dùng gói OpenCode Go).",
        );
        return CoreError::Ai {
            status: 429,
            code: "FREE_USAGE_LIMIT".into(),
            message,
        };
    }
    let status = err.status.unwrap_or_else(|| {
        if err.kind.contains("limit") || err.kind.contains("rate") {
            429
        } else {
            500
        }
    });
    let raw = err.message.trim();
    let message = if raw.is_empty() {
        "OpenCode không xử lý được yêu cầu.".to_string()
    } else {
        format!("OpenCode không xử lý được yêu cầu: {}", truncate(raw, 400))
    };
    CoreError::Ai {
        status,
        code: if err.kind.trim().is_empty() {
            "OPENCODE_ERROR".into()
        } else {
            truncate(err.kind.trim(), 80)
        },
        message,
    }
}

fn map_transport_error(err: reqwest::Error, url: &str) -> CoreError {
    if err.is_timeout() {
        return CoreError::Ai {
            status: 408,
            code: "OPENCODE_TIMEOUT".into(),
            message: "OpenCode phản hồi quá lâu. Vui lòng thử lại.".into(),
        };
    }
    tracing::warn!(error = %err, url = %url, "không gọi được OpenCode service");
    CoreError::Ai {
        status: 0,
        code: "OPENCODE_UNAVAILABLE".into(),
        message: UNAVAILABLE_MESSAGE.into(),
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let cut: String = text.chars().take(max_chars).collect();
        format!("{cut}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const TEST_AUTH: &str = "Basic b3BlbmNvZGU6dGVzdC1zZWNyZXQ=";

    fn test_client(server: &MockServer) -> OpenCodeClient {
        OpenCodeClient::new(OpenCodeConnection {
            url: server.uri(),
            password: "test-secret".into(),
        })
        .unwrap()
    }

    fn temp_state_file(content: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "vn-copilot-opencode-state-{}.json",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn parses_state_file_and_rejects_missing_or_incomplete() {
        let path = temp_state_file(
            r#"{"id":"x","version":"2.6.3","url":"http://127.0.0.1:28894/","pid":1,"password":"secret"}"#,
        );
        let conn = OpenCodeConnection::from_state_file(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(conn.url, "http://127.0.0.1:28894");
        assert_eq!(conn.password, "secret");

        let missing = OpenCodeConnection::from_state_file(Path::new("definitely/not/here.json"));
        assert!(missing.unwrap_err().user_message().contains("OpenCode"));

        let bad = temp_state_file(r#"{"url":"http://127.0.0.1:1","password":""}"#);
        assert!(OpenCodeConnection::from_state_file(&bad).is_err());
        let _ = std::fs::remove_file(&bad);
    }

    #[test]
    fn model_refs_require_provider_and_model() {
        assert_eq!(
            parse_model_ref(" opencode/deepseek-v4.1-flash-free ").unwrap(),
            ("opencode", "deepseek-v4.1-flash-free")
        );
        assert_eq!(
            parse_model_ref("openrouter/anthropic/claude").unwrap(),
            ("openrouter", "anthropic/claude")
        );
        for bad in ["", "deepseek", "/model", "provider/"] {
            assert!(parse_model_ref(bad).is_err(), "{bad} should be rejected");
        }
    }

    async fn mount_session(server: &MockServer, sid: &str, message_response: Value) {
        Mock::given(method("POST"))
            .and(path("/api/session"))
            .and(header("authorization", TEST_AUTH))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": {"id": sid}})))
            .expect(1)
            .mount(server)
            .await;
        Mock::given(method("POST"))
            .and(path(format!("/api/session/{sid}/prompt")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(1)
            .mount(server)
            .await;
        Mock::given(method("POST"))
            .and(path(format!("/api/experimental/session/{sid}/wait")))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/api/session/{sid}/message")))
            .respond_with(ResponseTemplate::new(200).set_body_json(message_response))
            .expect(1)
            .mount(server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(format!("/api/session/{sid}")))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn complete_creates_sandboxed_session_and_reads_reply_usage() {
        let server = MockServer::start().await;
        mount_session(
            &server,
            "ses_ok",
            json!({"data": [
                {"id": "u", "type": "user", "text": "Phân tích VCB"},
                {
                    "id": "a",
                    "type": "assistant",
                    "content": [
                        {"type": "reasoning", "text": "suy nghĩ"},
                        {"type": "text", "text": "  {\"ok\":true}  "}
                    ],
                    "finish": "stop",
                    "tokens": {"input": 1000, "output": 80, "reasoning": 20, "cache": {"read": 300, "write": 50}}
                },
                {"id": "idle", "type": "idle"}
            ], "cursor": {"previous": null, "next": null}}),
        )
        .await;

        let client = test_client(&server);
        let reply = client
            .complete("opencode/deepseek-v4.1-flash-free", "Phân tích VCB")
            .await
            .unwrap();
        assert_eq!(reply.text, "{\"ok\":true}");
        assert_eq!(
            reply.usage,
            Usage {
                input_tokens: 1000,
                output_tokens: 100,
                cache_creation_input_tokens: 50,
                cache_read_input_tokens: 300,
            }
        );

        let requests = server.received_requests().await.unwrap();
        for req in &requests {
            assert_eq!(
                req.headers.get("authorization").unwrap().to_str().unwrap(),
                TEST_AUTH
            );
        }
        let create = requests
            .iter()
            .find(|r| r.url.path() == "/api/session")
            .unwrap();
        let body: Value = serde_json::from_slice(&create.body).unwrap();
        assert_eq!(
            body["model"],
            json!({"id": "deepseek-v4.1-flash-free", "providerID": "opencode"})
        );
        assert_eq!(
            body["permissions"],
            json!([{"action": "*", "resource": "*", "effect": "deny"}])
        );
        let prompt_req = requests
            .iter()
            .find(|r| r.url.path() == "/api/session/ses_ok/prompt")
            .unwrap();
        let prompt_body: Value = serde_json::from_slice(&prompt_req.body).unwrap();
        assert_eq!(prompt_body["text"], "Phân tích VCB");
        assert_eq!(prompt_body["resume"], true);
    }

    #[tokio::test]
    async fn complete_maps_free_limit_error_and_cleans_up_session() {
        let server = MockServer::start().await;
        mount_session(
            &server,
            "ses_limit",
            json!({"data": [{
                "id": "a",
                "type": "assistant",
                "content": [],
                "finish": "error",
                "error": {
                    "type": "provider.free-limit",
                    "message": "Free usage limit reached.",
                    "status": 429,
                    "retryAfterMs": 120000
                }
            }]}),
        )
        .await;

        let err = test_client(&server)
            .complete("opencode/deepseek-v4.1-flash-free", "hi")
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::RateLimited);
        assert!(err.is_retryable());
        let msg = err.user_message();
        assert!(msg.contains("miễn phí"), "{msg}");
        assert!(msg.contains("OpenCode"), "{msg}");
        assert!(msg.contains("2 phút"), "{msg}");
        // Session was still deleted (mock has expect(1) on DELETE).
        assert!(server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .any(|r| r.method.as_str() == "DELETE"));
    }

    #[tokio::test]
    async fn complete_maps_http_errors_and_reports_missing_reply() {
        let auth_fail = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/session"))
            .respond_with(
                ResponseTemplate::new(401)
                    .set_body_json(json!({"error": {"message": "bad password"}})),
            )
            .mount(&auth_fail)
            .await;
        let err = test_client(&auth_fail)
            .complete("opencode/model", "hi")
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Unauthorized);
        assert!(err.user_message().contains("OpenCode"));

        let empty = MockServer::start().await;
        mount_session(&empty, "ses_empty", json!({"data": []})).await;
        let err = test_client(&empty)
            .complete("opencode/model", "hi")
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Parse);
        assert!(err.user_message().contains("OpenCode"));
    }

    #[tokio::test]
    async fn health_checks_info_with_basic_auth() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/info"))
            .and(header("authorization", TEST_AUTH))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"version": "2.6.3"})))
            .expect(1)
            .mount(&server)
            .await;
        test_client(&server).health().await.unwrap();

        let denied = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/info"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&denied)
            .await;
        let err = test_client(&denied).health().await.unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Unauthorized);
        assert!(err.user_message().contains("xác thực"));
    }
}

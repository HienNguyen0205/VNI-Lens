//! Minimal Ollama HTTP client for the optional local rewriter. No `num_gpu` is sent
//! so Ollama decides GPU/CPU offload; callers keep one loaded model and cap tokens.

use std::time::Duration;

use reqwest::{Method, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use vni_copilot_core::CoreError;

const QUICK_TIMEOUT: Duration = Duration::from_secs(3);
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(15);
const CHAT_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Clone)]
pub struct OllamaClient {
    http: reqwest::Client,
    base_url: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct OllamaPsModel {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub size_vram: u64,
}

impl OllamaPsModel {
    pub fn display_name(&self) -> &str {
        if !self.model.is_empty() {
            &self.model
        } else {
            &self.name
        }
    }
    /// Percentage of the loaded model's memory placed on GPU (0..=100).
    pub fn gpu_ratio_pct(&self) -> f64 {
        if self.size == 0 {
            0.0
        } else {
            (self.size_vram as f64 / self.size as f64 * 100.0).clamp(0.0, 100.0)
        }
    }
    pub fn vram_mb(&self) -> u64 {
        self.size_vram / (1024 * 1024)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OllamaReply {
    pub text: String,
    pub prompt_tokens: u64,
    pub output_tokens: u64,
    pub eval_duration_ms: u64,
    pub tokens_per_sec: f64,
}

impl OllamaClient {
    pub fn new(base_url: &str) -> Result<Self, CoreError> {
        let base = base_url.trim().trim_end_matches('/');
        if !(base.starts_with("http://") || base.starts_with("https://")) || base.len() > 256 {
            return Err(CoreError::Config(
                "local.base_url phải là URL http(s) hợp lệ".into(),
            ));
        }
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .build()
            .map_err(|e| CoreError::Config(format!("khởi tạo HTTP client Ollama: {e}")))?;
        Ok(Self {
            http,
            base_url: base.to_string(),
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{}", self.base_url, path))
    }

    pub async fn version(&self) -> Result<String, CoreError> {
        let resp = self
            .request(Method::GET, "/api/version")
            .timeout(QUICK_TIMEOUT)
            .send()
            .await
            .map_err(|e| map_transport_error(&self.base_url, e))?;
        let resp = ensure_ok(resp, &self.base_url).await?;
        #[derive(Deserialize)]
        struct Version {
            #[serde(default)]
            version: String,
        }
        let v: Version = resp.json().await.map_err(|e| {
            CoreError::Parse(format!("phản hồi phiên bản Ollama không hợp lệ: {e}"))
        })?;
        if v.version.trim().is_empty() {
            return Err(CoreError::Parse("Ollama không trả về phiên bản".into()));
        }
        Ok(v.version)
    }

    pub async fn loaded_models(&self) -> Result<Vec<OllamaPsModel>, CoreError> {
        let resp = self
            .request(Method::GET, "/api/ps")
            .timeout(QUICK_TIMEOUT)
            .send()
            .await
            .map_err(|e| map_transport_error(&self.base_url, e))?;
        let resp = ensure_ok(resp, &self.base_url).await?;
        #[derive(Deserialize)]
        struct Ps {
            #[serde(default)]
            models: Vec<OllamaPsModel>,
        }
        let ps: Ps = resp
            .json()
            .await
            .map_err(|e| CoreError::Parse(format!("phản hồi /api/ps không hợp lệ: {e}")))?;
        Ok(ps.models)
    }

    /// Unload a model immediately (`keep_alive: 0`).
    pub async fn unload(&self, model: &str) -> Result<(), CoreError> {
        let resp = self
            .request(Method::POST, "/api/generate")
            .timeout(UNLOAD_TIMEOUT)
            .json(&json!({ "model": model, "keep_alive": 0, "stream": false }))
            .send()
            .await
            .map_err(|e| map_transport_error(&self.base_url, e))?;
        ensure_ok(resp, &self.base_url).await.map(|_| ())
    }

    /// Keep only `model` loaded (MAX_LOADED_MODELS=1 on the server side too).
    pub async fn ensure_only_model(&self, model: &str) -> Result<(), CoreError> {
        for loaded in self.loaded_models().await? {
            let name = loaded.display_name().to_string();
            if !name.is_empty() && name != model {
                self.unload(&name).await?;
            }
        }
        Ok(())
    }

    /// Single non-streaming JSON-schema chat call with strict token limits.
    pub async fn chat_json(
        &self,
        model: &str,
        prompt: &str,
        schema: &Value,
        num_ctx: u32,
        num_predict: u32,
        keep_alive: &str,
    ) -> Result<OllamaReply, CoreError> {
        let body = json!({
            "model": model,
            "messages": [
                { "role": "system", "content": "Chỉ trả lời bằng đối tượng JSON hợp lệ theo schema; không thêm chữ ngoài JSON." },
                { "role": "user", "content": prompt }
            ],
            "stream": false,
            "format": schema,
            "keep_alive": keep_alive,
            "options": {
                "num_ctx": num_ctx,
                "num_predict": num_predict,
                "temperature": 0.2
            }
        });
        let resp = self
            .request(Method::POST, "/api/chat")
            .timeout(CHAT_TIMEOUT)
            .json(&body)
            .send()
            .await
            .map_err(|e| map_transport_error(&self.base_url, e))?;
        let resp = ensure_ok(resp, &self.base_url).await?;
        let parsed: ChatResponse = resp
            .json()
            .await
            .map_err(|e| CoreError::Parse(format!("phản hồi /api/chat không hợp lệ: {e}")))?;
        let text = parsed.message.content.trim().to_string();
        if text.is_empty() {
            return Err(CoreError::Parse("Ollama trả về nội dung rỗng".into()));
        }
        let eval_duration_ms = parsed.eval_duration / 1_000_000;
        let tokens_per_sec = if parsed.eval_duration > 0 && parsed.eval_count > 0 {
            parsed.eval_count as f64 / (parsed.eval_duration as f64 / 1_000_000_000.0)
        } else {
            0.0
        };
        Ok(OllamaReply {
            text,
            prompt_tokens: parsed.prompt_eval_count,
            output_tokens: parsed.eval_count,
            eval_duration_ms,
            tokens_per_sec,
        })
    }

    /// Speed probe used at startup / recheck; returns output tokens/sec.
    pub async fn benchmark(
        &self,
        model: &str,
        num_ctx: u32,
        max_tokens: u32,
        keep_alive: &str,
    ) -> Result<OllamaReply, CoreError> {
        let schema = json!({
            "type": "object",
            "properties": { "ok": { "type": "boolean" } },
            "required": ["ok"],
            "additionalProperties": false
        });
        let reply = self
            .chat_json(
                model,
                "Trả lời JSON {\"ok\": true} để đo tốc độ model cục bộ.",
                &schema,
                num_ctx,
                max_tokens,
                keep_alive,
            )
            .await?;
        if reply.output_tokens == 0 || reply.eval_duration_ms == 0 || reply.tokens_per_sec <= 0.0 {
            return Err(CoreError::Parse(
                "Ollama không trả về thống kê tốc độ hợp lệ".into(),
            ));
        }
        Ok(reply)
    }
}

#[derive(Deserialize)]
struct ChatResponse {
    #[serde(default)]
    message: ChatMessage,
    #[serde(default)]
    prompt_eval_count: u64,
    #[serde(default)]
    eval_count: u64,
    #[serde(default)]
    eval_duration: u64,
}

#[derive(Deserialize, Default)]
struct ChatMessage {
    #[serde(default)]
    content: String,
}

async fn ensure_ok(resp: Response, base_url: &str) -> Result<Response, CoreError> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let code = status.as_u16();
    let body = resp.text().await.unwrap_or_default();
    let detail = extract_detail(&body);
    if code == 404 && detail.to_lowercase().contains("not found") {
        return Err(CoreError::Ai {
            status: code,
            code: "OLLAMA_MODEL_MISSING".into(),
            message: format!(
                "Ollama chưa có model cần dùng ({detail}). Hãy chạy `ollama pull <model>` rồi kiểm tra lại."
            ),
        });
    }
    Err(CoreError::Ai {
        status: code,
        code: format!("OLLAMA_HTTP_{code}"),
        message: format!("Ollama ({base_url}) lỗi {code}: {detail}"),
    })
}

fn extract_detail(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "không có chi tiết".into();
    }
    serde_json::from_str::<Value>(trimmed)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(|e| e.as_str())
                .map(|s| s.trim().to_string())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| trimmed.chars().take(200).collect())
}

fn map_transport_error(base_url: &str, err: reqwest::Error) -> CoreError {
    let message = format!(
        "Không kết nối được Ollama tại {base_url} ({}). Hãy cài đặt và mở Ollama (hoặc chạy `ollama serve`).",
        if err.is_timeout() {
            "hết thời gian chờ"
        } else {
            "kiểm tra dịch vụ đã chạy chưa"
        }
    );
    CoreError::Ai {
        status: 0,
        code: "OLLAMA_UNAVAILABLE".into(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn chat_json_sends_limits_and_parses_speed() {
        let server = MockServer::start().await;
        let expected = json!({
            "model": "qwen2.5:3b-instruct-q4_K_M",
            "messages": [
                { "role": "system", "content": "Chỉ trả lời bằng đối tượng JSON hợp lệ theo schema; không thêm chữ ngoài JSON." },
                { "role": "user", "content": "hello" }
            ],
            "stream": false,
            "format": { "type": "object" },
            "keep_alive": "10m",
            "options": { "num_ctx": 3072, "num_predict": 160, "temperature": 0.2 }
        });
        Mock::given(method("POST"))
            .and(path("/api/chat"))
            .and(body_json(expected))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "message": { "role": "assistant", "content": "{\"summary\":\"ok\"}" },
                "prompt_eval_count": 50,
                "eval_count": 20,
                "eval_duration": 2_000_000_000u64
            })))
            .expect(1)
            .mount(&server)
            .await;
        let client = OllamaClient::new(&server.uri()).unwrap();
        let reply = client
            .chat_json(
                "qwen2.5:3b-instruct-q4_K_M",
                "hello",
                &json!({ "type": "object" }),
                3072,
                160,
                "10m",
            )
            .await
            .unwrap();
        assert_eq!(reply.text, "{\"summary\":\"ok\"}");
        assert_eq!(reply.output_tokens, 20);
        assert!((reply.tokens_per_sec - 10.0).abs() < 1e-6);
    }

    #[tokio::test]
    async fn ensure_only_model_unloads_other_models() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/ps"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "models": [
                    { "name": "other:7b", "size": 1000, "size_vram": 500 },
                    { "name": "qwen2.5:3b-instruct-q4_K_M", "size": 1000, "size_vram": 900 }
                ]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/generate"))
            .and(body_json(
                json!({ "model": "other:7b", "keep_alive": 0, "stream": false }),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "done": true })))
            .expect(1)
            .mount(&server)
            .await;
        let client = OllamaClient::new(&server.uri()).unwrap();
        client
            .ensure_only_model("qwen2.5:3b-instruct-q4_K_M")
            .await
            .unwrap();
        let loaded = client.loaded_models().await.unwrap();
        assert_eq!(loaded[0].gpu_ratio_pct(), 50.0);
        assert_eq!(loaded[1].gpu_ratio_pct(), 90.0);
    }

    #[tokio::test]
    async fn missing_model_maps_to_clear_message() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/chat"))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({
                "error": "model \"qwen2.5:7b-instruct-q4_K_M\" not found, try pulling it first"
            })))
            .mount(&server)
            .await;
        let client = OllamaClient::new(&server.uri()).unwrap();
        let err = client
            .chat_json(
                "qwen2.5:7b-instruct-q4_K_M",
                "x",
                &json!({}),
                2048,
                32,
                "10m",
            )
            .await
            .unwrap_err();
        assert!(err.user_message().contains("ollama pull"));
    }

    #[tokio::test]
    async fn benchmark_returns_tokens_per_second() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/chat"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "message": { "content": "{\"ok\":true}" },
                "prompt_eval_count": 30,
                "eval_count": 24,
                "eval_duration": 1_500_000_000u64
            })))
            .mount(&server)
            .await;
        let client = OllamaClient::new(&server.uri()).unwrap();
        let reply = client
            .benchmark("qwen2.5:3b-instruct-q4_K_M", 3072, 24, "10m")
            .await
            .unwrap();
        assert!((reply.tokens_per_sec - 16.0).abs() < 1e-6);
    }
}

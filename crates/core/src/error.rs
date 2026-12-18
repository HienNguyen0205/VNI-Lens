use std::time::Duration;

use thiserror::Error;

/// Broad error category, safe to show to the UI and easy to match on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    Unauthorized,
    /// Sidecar is up but no vnstock source keys are configured.
    NoSource,
    NotFound,
    BadRequest,
    RateLimited,
    Upstream,
    SidecarUnavailable,
    Timeout,
    Config,
    Budget,
    Parse,
    Internal,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::Unauthorized => "UNAUTHORIZED",
            ErrorCode::NoSource => "NO_SOURCE_KEYS",
            ErrorCode::NotFound => "NOT_FOUND",
            ErrorCode::BadRequest => "BAD_REQUEST",
            ErrorCode::RateLimited => "RATE_LIMITED",
            ErrorCode::Upstream => "UPSTREAM_ERROR",
            ErrorCode::SidecarUnavailable => "SIDECAR_UNAVAILABLE",
            ErrorCode::Timeout => "TIMEOUT",
            ErrorCode::Config => "CONFIG_ERROR",
            ErrorCode::Budget => "BUDGET_EXCEEDED",
            ErrorCode::Parse => "PARSE_ERROR",
            ErrorCode::Internal => "INTERNAL",
        }
    }
}

/// Cloneable error used across async boundaries (singleflight, cache, Tauri commands).
#[derive(Debug, Clone, Error)]
pub enum CoreError {
    #[error("sidecar error {code}: {message}")]
    Sidecar {
        code: String,
        message: String,
        retryable: bool,
        retry_after: Option<Duration>,
    },
    #[error("sidecar request failed: {0}")]
    Transport(String),
    #[error("sidecar timed out after {0:?}")]
    Timeout(Duration),
    #[error("invalid response: {0}")]
    Parse(String),
    #[error("{0}")]
    Config(String),
    #[error("daily AI budget exceeded ({spent:.4} USD of {limit:.4} USD)")]
    BudgetExceeded { spent: f64, limit: f64 },
    /// Error returned by the Claude / Anthropic API (or a network failure when `status == 0`).
    #[error("Claude API error {status} ({code}): {message}")]
    Ai {
        status: u16,
        code: String,
        message: String,
    },
    #[error("{0}")]
    Other(String),
}

impl CoreError {
    pub fn sidecar(code: impl Into<String>, message: impl Into<String>, retryable: bool) -> Self {
        CoreError::Sidecar {
            code: code.into(),
            message: message.into(),
            retryable,
            retry_after: None,
        }
    }

    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            CoreError::Sidecar { retry_after, .. } => *retry_after,
            CoreError::Timeout(d) => Some(*d),
            _ => None,
        }
    }

    /// Whether the same call may succeed if retried (after a backoff).
    pub fn is_retryable(&self) -> bool {
        match self {
            CoreError::Sidecar {
                code, retryable, ..
            } => *retryable || code == "RATE_LIMITED" || code == "UPSTREAM_ERROR",
            CoreError::Transport(_) | CoreError::Timeout(_) => true,
            CoreError::Ai { status, code, .. } => {
                *status == 0
                    || *status == 408
                    || *status == 409
                    || *status == 429
                    || *status >= 500
                    || matches!(
                        code.as_str(),
                        "overloaded_error" | "rate_limit_error" | "api_error"
                    )
            }
            _ => false,
        }
    }

    pub fn code(&self) -> ErrorCode {
        match self {
            CoreError::Sidecar { code, .. } => match code.as_str() {
                "UNAUTHORIZED" => ErrorCode::Unauthorized,
                "NO_SOURCE_KEYS" | "NO_SOURCE_CONFIGURED" | "VNSTOCK_UNAVAILABLE" => {
                    ErrorCode::NoSource
                }
                "UNKNOWN_SYMBOL" | "NOT_FOUND" => ErrorCode::NotFound,
                "AUTH_KEY_INVALID" | "KEY_POLICY_BLOCKED" => ErrorCode::Unauthorized,
                "UPSTREAM_BAD_REQUEST"
                | "BAD_REQUEST"
                | "EMPTY_SYMBOLS"
                | "EMPTY_SYMBOL"
                | "UNSUPPORTED_INTERVAL"
                | "TOO_MANY_SYMBOLS" => ErrorCode::BadRequest,
                "RATE_LIMITED" | "UPSTREAM_RATE_LIMIT" => ErrorCode::RateLimited,
                _ => ErrorCode::Upstream,
            },
            CoreError::Transport(_) => ErrorCode::SidecarUnavailable,
            CoreError::Timeout(_) => ErrorCode::Timeout,
            CoreError::Parse(_) => ErrorCode::Parse,
            CoreError::Config(_) => ErrorCode::Config,
            CoreError::BudgetExceeded { .. } => ErrorCode::Budget,
            CoreError::Ai { status, .. } => match status {
                401 | 403 => ErrorCode::Unauthorized,
                429 => ErrorCode::RateLimited,
                _ => ErrorCode::Upstream,
            },
            CoreError::Other(_) => ErrorCode::Internal,
        }
    }

    /// Short Vietnamese message suitable for banners and toasts.
    pub fn user_message(&self) -> String {
        match self {
            CoreError::Sidecar { code, message, .. } if code == "NO_SOURCE_KEYS" => {
                "Chưa cấu hình khoá nguồn dữ liệu vnstock. Mở Cài đặt hoặc bật chế độ demo.".to_string()
            }
            CoreError::Sidecar { message, .. } => message.clone(),
            CoreError::Transport(_) | CoreError::Timeout(_) => {
                "Không kết nối được dịch vụ dữ liệu (sidecar). Đang thử khởi động lại…".to_string()
            }
            CoreError::BudgetExceeded { spent, limit } => format!(
                "Đã chạm ngân sách AI hàng ngày ({spent:.2} / {limit:.2} USD). Tăng ngân sách trong Cài đặt hoặc thử lại vào ngày mai."
            ),
            CoreError::Ai { status: 0, .. } => "Không kết nối được tới Anthropic API. Kiểm tra mạng rồi thử lại.".to_string(),
            CoreError::Ai { status: 401 | 403, .. } => {
                "Khoá Anthropic API chưa được cấu hình hoặc không hợp lệ. Kiểm tra lại trong Cài đặt.".to_string()
            }
            CoreError::Ai { status: 429, .. } => "Claude đang giới hạn tần suất. Vui lòng thử lại sau ít phút.".to_string(),
            CoreError::Ai { status, message, .. } => format!("Claude API lỗi ({status}): {message}"),
            other => other.to_string(),
        }
    }
}

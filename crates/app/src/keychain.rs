//! API key metadata and OS keychain access. Key values never leave this module
//! except into the sidecar child process environment or the AI client.

use vni_copilot_core::CoreError;

pub const SERVICE: &str = "vn-market-copilot";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    Data,
    Ai,
}

impl KeyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            KeyKind::Data => "data",
            KeyKind::Ai => "ai",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct KeyField {
    /// Environment variable name; also the keychain account name.
    pub env: &'static str,
    pub label: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct SourceSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub kind: KeyKind,
    pub fields: &'static [KeyField],
}

pub const SOURCES: &[SourceSpec] = &[
    SourceSpec {
        id: "fhsc",
        label: "FHS / FHSC",
        hint: "Nguồn chính cho bảng giá, độ rộng thị trường, sức mạnh ngành và dữ liệu cơ bản. Tạo API Key tại FHSC (invest.fhsc.com.vn/quan-ly-api); không dùng khoá tài khoản vnstocks.com.",
        kind: KeyKind::Data,
        fields: &[KeyField { env: "FHSC_API_KEY", label: "FHSC API Key" }],
    },
    SourceSpec {
        id: "ssi",
        label: "SSI",
        hint: "Thay thế cho nến, chỉ số và danh sách mã. Tạo khoá tại developers.ssi.com.vn.",
        kind: KeyKind::Data,
        fields: &[
            KeyField { env: "SSI_API_KEY", label: "SSI API Key" },
            KeyField { env: "SSI_API_SECRET", label: "SSI API Secret" },
        ],
    },
    SourceSpec {
        id: "dnse",
        label: "DNSE",
        hint: "Thay thế cho nến, chỉ số và sổ lệnh. Tạo khoá tại developers.dnse.com.vn (đăng nhập EntradeX; API Secret chỉ hiện một lần).",
        kind: KeyKind::Data,
        fields: &[
            KeyField { env: "DNSE_API_KEY", label: "DNSE API Key" },
            KeyField { env: "DNSE_API_SECRET", label: "DNSE API Secret" },
        ],
    },
    SourceSpec {
        id: "tcbs",
        label: "TCBS",
        hint: "Thay thế cho bảng giá và nến. Tạo khoá tại developers.tcbs.com.vn.",
        kind: KeyKind::Data,
        fields: &[KeyField { env: "TCBS_API_KEY", label: "TCBS API Key" }],
    },
    SourceSpec {
        id: "anthropic",
        label: "Anthropic (Claude)",
        hint: "Dùng cho trợ lý AI. Khoá chỉ được gửi tới api.anthropic.com khi bạn chạy phân tích.",
        kind: KeyKind::Ai,
        fields: &[KeyField { env: "ANTHROPIC_API_KEY", label: "Anthropic API Key" }],
    },
];

pub fn data_sources() -> impl Iterator<Item = &'static SourceSpec> {
    SOURCES.iter().filter(|s| s.kind == KeyKind::Data)
}

pub fn all_fields() -> impl Iterator<Item = &'static KeyField> {
    SOURCES.iter().flat_map(|s| s.fields.iter())
}

pub fn is_known_account(account: &str) -> bool {
    all_fields().any(|f| f.env == account)
}

fn entry(account: &str) -> Result<keyring::Entry, CoreError> {
    keyring::Entry::new(SERVICE, account).map_err(|e| CoreError::Other(format!("keychain: {e}")))
}

/// Read a secret from the OS keychain. Missing entries return `Ok(None)`.
pub fn get_secret(account: &str) -> Result<Option<String>, CoreError> {
    match entry(account)?.get_password() {
        Ok(value) if !value.is_empty() => Ok(Some(value)),
        Ok(_) => Ok(None),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(CoreError::Other(format!("keychain đọc {account}: {e}"))),
    }
}

/// Store a secret; an empty value deletes the entry.
pub fn set_secret(account: &str, value: &str) -> Result<(), CoreError> {
    if !is_known_account(account) {
        return Err(CoreError::Config(format!("khoá không hợp lệ: {account}")));
    }
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return delete_secret(account);
    }
    entry(account)?
        .set_password(trimmed)
        .map_err(|e| CoreError::Other(format!("keychain lưu {account}: {e}")))
}

pub fn delete_secret(account: &str) -> Result<(), CoreError> {
    match entry(account)?.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(CoreError::Other(format!("keychain xoá {account}: {e}"))),
    }
}

/// Collect every configured data-source secret as `(ENV_NAME, value)`.
/// Keychain takes precedence; process environment is used as a dev fallback.
pub fn collect_data_secrets() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for field in data_sources().flat_map(|s| s.fields.iter()) {
        let from_chain = get_secret(field.env).ok().flatten();
        let value = from_chain.or_else(|| {
            std::env::var(field.env)
                .ok()
                .filter(|v| !v.trim().is_empty())
        });
        if let Some(v) = value {
            out.push((field.env.to_string(), v));
        }
    }
    out
}

/// Anthropic API key from the OS keychain, falling back to the process environment.
pub fn anthropic_key() -> Option<String> {
    get_secret("ANTHROPIC_API_KEY").ok().flatten().or_else(|| {
        std::env::var("ANTHROPIC_API_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_specs_have_unique_env_names() {
        let mut names: Vec<&str> = all_fields().map(|f| f.env).collect();
        let total = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), total);
        assert!(is_known_account("FHSC_API_KEY"));
        assert!(is_known_account("ANTHROPIC_API_KEY"));
        assert!(!is_known_account("PATH"));
        assert!(data_sources().all(|s| s.kind == KeyKind::Data));
        assert!(data_sources().any(|s| s.id == "fhsc"));
        assert!(!data_sources().any(|s| s.id == "anthropic"));
    }
}

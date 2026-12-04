use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Authentication required")]
    Unauthenticated,

    #[error("Invalid access token or redirect URL")]
    InvalidToken,

    #[error("Invalid peer_id: {0}")]
    InvalidPeerId(String),

    #[error("VK API error ({code}): {message}")]
    VkApi {
        code: i64,
        message: String,
        captcha_sid: Option<String>,
        captcha_img: Option<String>,
    },

    #[error("Network error: {0}")]
    Network(String),

    #[error("URL validation failed: {0}")]
    UnsafeUrl(String),

    #[error("Path validation failed: {0}")]
    UnsafePath(String),

    #[error("Database error: {0}")]
    Database(String),

    #[error("Keyring error: {0}")]
    Keyring(String),

    #[error("Import error: {0}")]
    Import(String),

    #[error("I/O error: {0}")]
    Io(String),

    #[error("Cancelled")]
    Cancelled,

    #[error("{0}")]
    Other(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct SerializedError {
    pub code: String,
    pub message: String,
    pub vk_code: Option<i64>,
    pub captcha_sid: Option<String>,
    pub captcha_img: Option<String>,
}

impl From<AppError> for SerializedError {
    fn from(err: AppError) -> Self {
        match &err {
            AppError::Unauthenticated => Self {
                code: "UNAUTHENTICATED".into(),
                message: err.to_string(),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::InvalidToken => Self {
                code: "INVALID_TOKEN".into(),
                message: err.to_string(),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::InvalidPeerId(_) => Self {
                code: "INVALID_PEER_ID".into(),
                message: err.to_string(),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::VkApi {
                code,
                message,
                captcha_sid,
                captcha_img,
            } => Self {
                code: "VK_API_ERROR".into(),
                message: redact_sensitive(message),
                vk_code: Some(*code),
                captcha_sid: captcha_sid.clone(),
                captcha_img: captcha_img.clone(),
            },
            AppError::Network(msg) => Self {
                code: "NETWORK_ERROR".into(),
                message: redact_sensitive(msg),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::UnsafeUrl(msg) => Self {
                code: "UNSAFE_URL".into(),
                message: redact_sensitive(msg),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::UnsafePath(msg) => Self {
                code: "UNSAFE_PATH".into(),
                message: redact_sensitive(msg),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::Database(msg) => Self {
                code: "DATABASE_ERROR".into(),
                message: redact_sensitive(msg),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::Keyring(msg) => Self {
                code: "KEYRING_ERROR".into(),
                message: redact_sensitive(msg),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::Import(msg) => Self {
                code: "IMPORT_ERROR".into(),
                message: redact_sensitive(msg),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::Io(msg) => Self {
                code: "IO_ERROR".into(),
                message: redact_sensitive(msg),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::Cancelled => Self {
                code: "CANCELLED".into(),
                message: "Операция остановлена пользователем".into(),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
            AppError::Other(msg) => Self {
                code: "INTERNAL_ERROR".into(),
                message: redact_sensitive(msg),
                vk_code: None,
                captcha_sid: None,
                captcha_img: None,
            },
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Database(e.to_string())
    }
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        Self::Network(redact_sensitive(&e.to_string()))
    }
}

/// Strips VK tokens, OAuth access_token parameters, and signed CDN query strings from text before logging.
pub fn redact_sensitive(input: &str) -> String {
    static RE_VK1: OnceLock<Regex> = OnceLock::new();
    static RE_ACCESS_PARAM: OnceLock<Regex> = OnceLock::new();
    static RE_URL_QUERY: OnceLock<Regex> = OnceLock::new();

    let re_vk1 = RE_VK1
        .get_or_init(|| Regex::new(r"vk[0-9]+\.[a-z]\.[A-Za-z0-9._\-]+").expect("valid regex"));
    let re_access = RE_ACCESS_PARAM
        .get_or_init(|| Regex::new(r"(?i)(access_token|refresh_token|client_secret|code)=[^&\s#]+").expect("valid regex"));
    let re_cdn = RE_URL_QUERY
        .get_or_init(|| Regex::new(r"https?://[^\s?#]+\?[^\s]+").expect("valid regex"));

    let step1 = re_vk1.replace_all(input, "[REDACTED_TOKEN]");
    let step2 = re_access.replace_all(&step1, "$1=[REDACTED]");
    let step3 = re_cdn.replace_all(&step2, |caps: &regex::Captures| {
        let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
        match full.split_once('?') {
            Some((base, _)) => format!("{base}?[REDACTED_QUERY]"),
            None => full.to_string(),
        }
    });
    step3.into_owned()
}

#[cfg(test)]
mod tests {
    use super::redact_sensitive;

    #[test]
    fn redacts_vk1_tokens_and_query_params() {
        let raw = "Failed GET https://sun9-12.userapi.com/impf/photo.jpg?sign=secret123&cs=abc with vk1.a.AbCdEf123456_xyz";
        let clean = redact_sensitive(raw);
        assert!(!clean.contains("secret123"));
        assert!(!clean.contains("AbCdEf123456_xyz"));
        assert!(clean.contains("[REDACTED_QUERY]"));
        assert!(clean.contains("[REDACTED_TOKEN]"));
    }

    #[test]
    fn redacts_oauth_url_fragments() {
        let raw = "https://oauth.vk.com/blank.html#access_token=abcdef12345&expires_in=0";
        let clean = redact_sensitive(raw);
        assert!(!clean.contains("abcdef12345"));
        assert!(clean.contains("access_token=[REDACTED]"));
    }
}

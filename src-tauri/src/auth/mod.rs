pub mod bridge;

use crate::error::AppError;
use crate::vk::types::VkUserProfile;
use keyring::Entry;
use regex::Regex;
use serde::Serialize;
use std::fmt;
use std::sync::{Arc, OnceLock};
use tokio::sync::RwLock;
use url::Url;

const KEYRING_SERVICE: &str = "io.github.itslouan.vkarchive";
const LEGACY_KEYRING_SERVICE: &str = "io.github.itslouan.vkarchiver";
const KEYRING_USER: &str = "vk_access_token";

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TokenCapabilitiesDto {
    pub can_read_messages: bool,
    pub messages_diagnostic: Option<String>,
}

#[derive(Clone)]
pub struct ActiveSession {
    pub token: String,
    pub user_id: Option<i64>,
    pub full_name: Option<String>,
    pub screen_name: Option<String>,
    pub photo_url: Option<String>,
    pub persisted_in_keychain: bool,
    pub capabilities: TokenCapabilitiesDto,
}

impl fmt::Debug for ActiveSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActiveSession")
            .field("token", &mask_token(&self.token))
            .field("user_id", &self.user_id)
            .field("full_name", &self.full_name)
            .field("persisted_in_keychain", &self.persisted_in_keychain)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatusDto {
    pub authenticated: bool,
    pub user_id: Option<i64>,
    pub full_name: Option<String>,
    pub screen_name: Option<String>,
    pub photo_url: Option<String>,
    pub persisted_in_keychain: bool,
    pub token_fingerprint: Option<String>,
    pub capabilities: TokenCapabilitiesDto,
}

#[derive(Clone)]
pub struct AuthManager {
    session: Arc<RwLock<Option<ActiveSession>>>,
}

impl AuthManager {
    pub fn new() -> Self {
        Self {
            session: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn get_token(&self) -> Result<String, AppError> {
        let guard = self.session.read().await;
        guard
            .as_ref()
            .map(|s| s.token.clone())
            .ok_or(AppError::Unauthenticated)
    }

    pub async fn status(&self) -> AuthStatusDto {
        let guard = self.session.read().await;
        match guard.as_ref() {
            Some(s) => AuthStatusDto {
                authenticated: true,
                user_id: s.user_id,
                full_name: s.full_name.clone(),
                screen_name: s.screen_name.clone(),
                photo_url: s.photo_url.clone(),
                persisted_in_keychain: s.persisted_in_keychain,
                token_fingerprint: Some(mask_token(&s.token)),
                capabilities: s.capabilities.clone(),
            },
            None => AuthStatusDto {
                authenticated: false,
                user_id: None,
                full_name: None,
                screen_name: None,
                photo_url: None,
                persisted_in_keychain: has_keychain_token(),
                token_fingerprint: None,
                capabilities: TokenCapabilitiesDto::default(),
            },
        }
    }

    pub async fn set_session(
        &self,
        token: String,
        profile: Option<VkUserProfile>,
        remember: bool,
        capabilities: TokenCapabilitiesDto,
    ) -> Result<AuthStatusDto, AppError> {
        let mut persisted = false;
        if remember {
            save_keychain_token(&token)?;
            persisted = true;
        } else {
            let _ = delete_keychain_token();
        }
        let session = ActiveSession {
            token,
            user_id: profile.as_ref().map(|p| p.id),
            full_name: profile
                .as_ref()
                .map(|p| format!("{} {}", p.first_name, p.last_name).trim().to_string()),
            screen_name: profile.as_ref().and_then(|p| p.screen_name.clone()),
            photo_url: profile.as_ref().and_then(|p| p.photo_100.clone()),
            persisted_in_keychain: persisted,
            capabilities,
        };
        *self.session.write().await = Some(session);
        Ok(self.status().await)
    }

    pub async fn update_capabilities(&self, capabilities: TokenCapabilitiesDto) -> AuthStatusDto {
        if let Some(s) = self.session.write().await.as_mut() {
            s.capabilities = capabilities;
        }
        self.status().await
    }

    pub async fn load_from_keychain(&self) -> Result<Option<String>, AppError> {
        match read_keychain_token()? {
            Some(tok) => Ok(Some(tok)),
            None => Ok(None),
        }
    }

    pub async fn logout(&self) -> Result<AuthStatusDto, AppError> {
        *self.session.write().await = None;
        let _ = delete_keychain_token();
        Ok(self.status().await)
    }
}

impl Default for AuthManager {
    fn default() -> Self {
        Self::new()
    }
}

pub fn mask_token(token: &str) -> String {
    let chars: Vec<char> = token.chars().collect();
    if chars.len() <= 12 {
        return "****".to_string();
    }
    let head: String = chars.iter().take(6).collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}...{tail}")
}

/// Strictly validates a raw VK token or extracts `access_token` from an OAuth redirect URL.
pub fn extract_token(input: &str) -> Result<String, AppError> {
    static RE_TOKEN: OnceLock<Regex> = OnceLock::new();
    let re_token = RE_TOKEN
        .get_or_init(|| Regex::new(r"^[A-Za-z0-9._\-]{20,512}$").expect("valid token regex"));

    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidToken);
    }

    if trimmed.contains("access_token=") {
        if let Ok(parsed) = Url::parse(trimmed) {
            if let Some(frag) = parsed.fragment() {
                for (k, v) in url::form_urlencoded::parse(frag.as_bytes()) {
                    if k == "access_token" && re_token.is_match(&v) {
                        return Ok(v.into_owned());
                    }
                }
            }
            for (k, v) in parsed.query_pairs() {
                if k == "access_token" && re_token.is_match(&v) {
                    return Ok(v.into_owned());
                }
            }
        }
        // Fallback for partial URL fragments pasted without scheme
        let query_part = trimmed
            .split_once('#')
            .map(|(_, f)| f)
            .or_else(|| trimmed.split_once('?').map(|(_, q)| q))
            .unwrap_or(trimmed);
        for (k, v) in url::form_urlencoded::parse(query_part.as_bytes()) {
            if k == "access_token" && re_token.is_match(&v) {
                return Ok(v.into_owned());
            }
        }
        return Err(AppError::InvalidToken);
    }

    if re_token.is_match(trimmed) {
        return Ok(trimmed.to_string());
    }

    Err(AppError::InvalidToken)
}

fn keyring_entry() -> Result<Entry, AppError> {
    Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|e| AppError::Keyring(e.to_string()))
}

fn legacy_keyring_entry() -> Result<Entry, AppError> {
    Entry::new(LEGACY_KEYRING_SERVICE, KEYRING_USER).map_err(|e| AppError::Keyring(e.to_string()))
}

pub fn save_keychain_token(token: &str) -> Result<(), AppError> {
    let entry = keyring_entry()?;
    entry
        .set_password(token)
        .map_err(|e| AppError::Keyring(e.to_string()))?;
    if let Ok(legacy) = legacy_keyring_entry() {
        let _ = legacy.delete_credential();
    }
    Ok(())
}

pub fn read_keychain_token() -> Result<Option<String>, AppError> {
    let entry = keyring_entry()?;
    match entry.get_password() {
        Ok(pw) => Ok(Some(pw)),
        Err(keyring::Error::NoEntry) => {
            let Ok(legacy) = legacy_keyring_entry() else {
                return Ok(None);
            };
            match legacy.get_password() {
                Ok(pw) => {
                    // Migrate to v3 keyring service and clear legacy entry
                    let _ = save_keychain_token(&pw);
                    Ok(Some(pw))
                }
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(_) => Ok(None),
            }
        }
        Err(e) => Err(AppError::Keyring(e.to_string())),
    }
}

pub fn delete_keychain_token() -> Result<(), AppError> {
    if let Ok(legacy) = legacy_keyring_entry() {
        let _ = legacy.delete_credential();
    }
    let entry = keyring_entry()?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(AppError::Keyring(e.to_string())),
    }
}

pub fn has_keychain_token() -> bool {
    if let Ok(entry) = keyring_entry() {
        if entry.get_password().is_ok() {
            return true;
        }
    }
    if let Ok(legacy) = legacy_keyring_entry() {
        if legacy.get_password().is_ok() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_valid_vk1_and_redirect_tokens() {
        let raw = "vk1.a.AbCdEf1234567890_xyz-9876543210";
        assert_eq!(extract_token(raw).unwrap(), raw);

        let url = "https://oauth.vk.com/blank.html#access_token=vk1.a.AbCdEf1234567890_xyz&expires_in=0&user_id=1";
        assert_eq!(
            extract_token(url).unwrap(),
            "vk1.a.AbCdEf1234567890_xyz"
        );
    }

    #[test]
    fn rejects_whitespace_or_malformed_tokens() {
        assert!(extract_token("").is_err());
        assert!(extract_token("short").is_err());
        assert!(extract_token("vk1.a.hello world with spaces 12345").is_err());
        assert!(extract_token("https://evil.test/#access_token=bad%20token").is_err());
    }

    #[test]
    fn masks_token_safely() {
        let masked = mask_token("vk1.a.1234567890abcdefghij");
        assert_eq!(masked, "vk1.a....ghij");
        assert!(!masked.contains("1234567890"));
    }
}

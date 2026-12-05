use crate::auth::TokenCapabilitiesDto;
use crate::db::queries::{PeerRecord, UserRecord};
use crate::error::{redact_sensitive, AppError};
use crate::vk::rate_limiter::TokenBucketRateLimiter;
use crate::vk::types::{ConversationsPage, VkConversationSummary, VkGroupProfile, VkUserProfile};
use crate::vk::VK_API_VERSION;
use rand::Rng;
use reqwest::Client;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const VK_API_BASE: &str = "https://api.vk.com/method/";

#[derive(Clone)]
pub struct VkApiClient {
    http: Client,
    limiter: Arc<TokenBucketRateLimiter>,
}

impl VkApiClient {
    pub fn new() -> Result<Self, AppError> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .user_agent("VKLocalArchiver/2.0")
            .build()?;
        Ok(Self {
            http,
            limiter: Arc::new(TokenBucketRateLimiter::new(350)),
        })
    }

    pub async fn call_method(
        &self,
        token: &str,
        method: &str,
        params: &[(&str, String)],
    ) -> Result<Value, AppError> {
        self.call_method_with_captcha(token, method, params, None)
            .await
    }

    pub async fn call_method_with_captcha(
        &self,
        token: &str,
        method: &str,
        params: &[(&str, String)],
        captcha: Option<(&str, &str)>,
    ) -> Result<Value, AppError> {
        let url = format!("{VK_API_BASE}{method}");
        let mut attempt = 0u32;

        loop {
            attempt += 1;
            self.limiter.acquire().await;

            let mut form: Vec<(&str, &str)> = Vec::with_capacity(params.len() + 3);
            for (k, v) in params {
                form.push((*k, v.as_str()));
            }
            if let Some((sid, key)) = captcha {
                form.push(("captcha_sid", sid));
                form.push(("captcha_key", key));
            }
            form.push(("v", VK_API_VERSION));

            let send_res = self
                .http
                .post(&url)
                .bearer_auth(token)
                .form(&form)
                .send()
                .await;

            let resp = match send_res {
                Ok(r) => r,
                Err(e) => {
                    if attempt < 4 {
                        backoff_sleep(attempt).await;
                        continue;
                    }
                    return Err(AppError::Network(redact_sensitive(&e.to_string())));
                }
            };

            let status = resp.status();
            if status.as_u16() == 429 || status.is_server_error() {
                if attempt < 4 {
                    backoff_sleep(attempt).await;
                    continue;
                }
                return Err(AppError::Network(format!(
                    "VK HTTP error {status} calling {method}"
                )));
            }

            let body: Value = resp
                .json()
                .await
                .map_err(|e| AppError::Network(redact_sensitive(&e.to_string())))?;

            if let Some(err_obj) = body.get("error") {
                let code = err_obj.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);
                let raw_msg = err_obj
                    .get("error_msg")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown VK API error");

                if (code == 6 || code == 10) && attempt < 4 {
                    backoff_sleep(attempt).await;
                    continue;
                }

                let friendly_msg = match code {
                    5 => "Токен недействителен или отозван. Выполните вход заново.".to_string(),
                    6 => "Превышен лимит запросов VK API (код 6). Попробуйте чуть позже.".to_string(),
                    9 => "Сработало ограничение флуд-контроля VK (код 9).".to_string(),
                    14 => "VK запросил ввод капчи (код 14).".to_string(),
                    15 => format!("Доступ запрещён (код 15): проверьте права токена (scope messages). Детали: {raw_msg}"),
                    917 | 927 => format!("Нет доступа к беседе (код {code}): {raw_msg}"),
                    _ => raw_msg.to_string(),
                };

                return Err(AppError::VkApi {
                    code,
                    message: redact_sensitive(&friendly_msg),
                    captcha_sid: err_obj
                        .get("captcha_sid")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    captcha_img: err_obj
                        .get("captcha_img")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                });
            }

            return body
                .get("response")
                .cloned()
                .ok_or_else(|| AppError::Other(format!("Missing response field from {method}")));
        }
    }

    pub async fn get_current_user(&self, token: &str) -> Result<VkUserProfile, AppError> {
        let resp = self
            .call_method(
                token,
                "users.get",
                &[("fields", "photo_100,screen_name".to_string())],
            )
            .await?;
        let arr = resp
            .as_array()
            .and_then(|a| a.first())
            .ok_or_else(|| AppError::Other("VK users.get returned empty profile".into()))?;
        serde_json::from_value(arr.clone()).map_err(|e| AppError::Other(e.to_string()))
    }

    pub async fn get_conversations(
        &self,
        token: &str,
        offset: i64,
        count: i64,
    ) -> Result<ConversationsPage, AppError> {
        let resp = self
            .call_method(
                token,
                "messages.getConversations",
                &[
                    ("offset", offset.to_string()),
                    ("count", count.clamp(1, 200).to_string()),
                    ("extended", "1".to_string()),
                    ("fields", "photo_100,screen_name".to_string()),
                ],
            )
            .await?;

        let count_total = resp.get("count").and_then(|v| v.as_i64()).unwrap_or(0);
        let profiles = index_profiles(resp.get("profiles"));
        let groups = index_groups(resp.get("groups"));

        let mut items = Vec::new();
        if let Some(arr) = resp.get("items").and_then(|v| v.as_array()) {
            for item in arr {
                let Some(conv) = item.get("conversation") else {
                    continue;
                };
                let Some(peer) = conv.get("peer") else {
                    continue;
                };
                let peer_id = peer.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                let peer_type = peer
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("user")
                    .to_string();

                let (title, photo_url) = resolve_peer_display(peer_id, &peer_type, conv, &profiles, &groups);
                let last_msg = item.get("last_message");
                items.push(VkConversationSummary {
                    peer_id,
                    peer_type,
                    title,
                    photo_url,
                    last_message_id: last_msg.and_then(|m| m.get("id")).and_then(|v| v.as_i64()),
                    last_message_date: last_msg.and_then(|m| m.get("date")).and_then(|v| v.as_i64()),
                    last_message_preview: last_msg
                        .and_then(|m| m.get("text"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.chars().take(120).collect()),
                });
            }
        }

        Ok(ConversationsPage {
            count: count_total,
            items,
        })
    }

    pub async fn resolve_peer(&self, token: &str, peer_id: i64) -> Result<PeerRecord, AppError> {
        self.resolve_peer_with_captcha(token, peer_id, None).await
    }

    pub async fn resolve_peer_with_captcha(
        &self,
        token: &str,
        peer_id: i64,
        captcha: Option<(&str, &str)>,
    ) -> Result<PeerRecord, AppError> {
        if peer_id == 0 || peer_id == 2_000_000_000 {
            return Err(AppError::InvalidPeerId(format!(
                "Недопустимый peer_id={peer_id}"
            )));
        }
        let now = chrono::Utc::now().timestamp();

        if peer_id > 2_000_000_000 {
            let resp = self
                .call_method_with_captcha(
                    token,
                    "messages.getConversationsById",
                    &[("peer_ids", peer_id.to_string())],
                    captcha,
                )
                .await?;
            let conv = resp
                .get("items")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first());
            let title = conv
                .and_then(|c| c.get("chat_settings"))
                .and_then(|cs| cs.get("title"))
                .and_then(|t| t.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("Chat {peer_id}"));
            let photo_url = conv
                .and_then(|c| c.get("chat_settings"))
                .and_then(|cs| cs.get("photo"))
                .and_then(|p| p.get("photo_100"))
                .and_then(|u| u.as_str())
                .map(|s| s.to_string());
            return Ok(PeerRecord {
                peer_id,
                peer_type: "chat".into(),
                title,
                photo_url,
                last_synced_at: None,
                message_count: 0,
                updated_at: now,
            });
        }

        if peer_id < 0 {
            let gid = peer_id.unsigned_abs();
            let resp = self
                .call_method_with_captcha(
                    token,
                    "groups.getById",
                    &[
                        ("group_id", gid.to_string()),
                        ("fields", "photo_100,screen_name".to_string()),
                    ],
                    captcha,
                )
                .await?;
            let g_val = resp
                .get("groups")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .or_else(|| resp.as_array().and_then(|a| a.first()));
            let title = g_val
                .and_then(|g| g.get("name"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("Group {gid}"));
            let photo_url = g_val
                .and_then(|g| g.get("photo_100"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            return Ok(PeerRecord {
                peer_id,
                peer_type: "group".into(),
                title,
                photo_url,
                last_synced_at: None,
                message_count: 0,
                updated_at: now,
            });
        }

        let resp = self
            .call_method_with_captcha(
                token,
                "users.get",
                &[
                    ("user_ids", peer_id.to_string()),
                    ("fields", "photo_100,screen_name".to_string()),
                ],
                captcha,
            )
            .await?;
        let u_val = resp.as_array().and_then(|a| a.first());
        let title = u_val
            .map(|u| {
                let first = u.get("first_name").and_then(|v| v.as_str()).unwrap_or("");
                let last = u.get("last_name").and_then(|v| v.as_str()).unwrap_or("");
                format!("{first} {last}").trim().to_string()
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("id{peer_id}"));
        let photo_url = u_val
            .and_then(|u| u.get("photo_100"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        Ok(PeerRecord {
            peer_id,
            peer_type: "user".into(),
            title,
            photo_url,
            last_synced_at: None,
            message_count: 0,
            updated_at: now,
        })
    }

    pub async fn check_messages_access(&self, token: &str) -> TokenCapabilitiesDto {
        match self
            .call_method(token, "messages.getConversations", &[("count", "1".to_string())])
            .await
        {
            Ok(_) => TokenCapabilitiesDto {
                can_read_messages: true,
                messages_diagnostic: None,
            },
            Err(AppError::VkApi { code: 15 | 1051, .. }) => TokenCapabilitiesDto {
                can_read_messages: false,
                messages_diagnostic: Some(
                    "Токен не имеет доступа к сообщениям (VK ограничил доступ для Kate Mobile, VK Admin и стандартных VK ID). Для архивации диалогов нужен токен веб-сессии vk.com или импорт официального ZIP-архива."
                        .to_string(),
                ),
            },
            Err(e) => TokenCapabilitiesDto {
                can_read_messages: false,
                messages_diagnostic: Some(redact_sensitive(&e.to_string())),
            },
        }
    }

    pub async fn get_history_page(
        &self,
        token: &str,
        peer_id: i64,
        offset: i64,
        count: i64,
        start_message_id: Option<i64>,
    ) -> Result<Value, AppError> {
        self.get_history_page_with_captcha(token, peer_id, offset, count, start_message_id, None)
            .await
    }

    pub async fn get_history_page_with_captcha(
        &self,
        token: &str,
        peer_id: i64,
        offset: i64,
        count: i64,
        start_message_id: Option<i64>,
        captcha: Option<(&str, &str)>,
    ) -> Result<Value, AppError> {
        let mut params = vec![
            ("peer_id", peer_id.to_string()),
            ("offset", offset.to_string()),
            ("count", count.clamp(1, 200).to_string()),
            ("extended", "1".to_string()),
            ("fields", "photo_100,screen_name".to_string()),
        ];
        if let Some(smid) = start_message_id {
            params.push(("start_message_id", smid.to_string()));
        }
        self.call_method_with_captcha(token, "messages.getHistory", &params, captcha)
            .await
    }

    pub async fn get_videos_batch(
        &self,
        token: &str,
        video_specs: &[String],
        captcha: Option<(&str, &str)>,
    ) -> Result<Vec<Value>, AppError> {
        if video_specs.is_empty() {
            return Ok(Vec::new());
        }
        let joined = video_specs.join(",");
        let resp = self
            .call_method_with_captcha(
                token,
                "video.get",
                &[
                    ("videos", joined),
                    ("count", video_specs.len().clamp(1, 200).to_string()),
                    ("extended", "0".to_string()),
                ],
                captcha,
            )
            .await?;
        Ok(resp
            .get("items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default())
    }
}

#[derive(Debug, Clone)]
pub enum VideoResolvedTarget {
    DirectMp4 { url: String, quality: String },
    HlsPlaylist { url: String },
    ExternalOnly { external_url: Option<String> },
}

pub fn extract_video_download_target(video_val: &Value) -> VideoResolvedTarget {
    if let Some(files) = video_val.get("files") {
        for key in [
            "mp4_2160",
            "mp4_1440",
            "mp4_1080",
            "mp4_720",
            "mp4_480",
            "mp4_360",
            "mp4_240",
        ] {
            if let Some(url) = files.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                return VideoResolvedTarget::DirectMp4 {
                    url: url.to_string(),
                    quality: key.to_string(),
                };
            }
        }
        for key in ["hls", "hls_ondemand"] {
            if let Some(url) = files.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                return VideoResolvedTarget::HlsPlaylist {
                    url: url.to_string(),
                };
            }
        }
        if let Some(ext) = files
            .get("external")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            return VideoResolvedTarget::ExternalOnly {
                external_url: Some(ext.to_string()),
            };
        }
    }
    VideoResolvedTarget::ExternalOnly {
        external_url: video_val
            .get("player")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    }
}

pub fn extract_video_preview_url(video_val: &Value) -> Option<String> {
    if let Some(arr) = video_val.get("image").and_then(|v| v.as_array()) {
        if let Some(best) = arr
            .iter()
            .filter(|i| i.get("url").and_then(|u| u.as_str()).is_some_and(|s| !s.is_empty()))
            .max_by_key(|i| {
                i.get("width").and_then(|w| w.as_i64()).unwrap_or(0)
                    * i.get("height").and_then(|h| h.as_i64()).unwrap_or(0)
            })
        {
            return best.get("url").and_then(|u| u.as_str()).map(|s| s.to_string());
        }
    }
    for key in ["first_frame_800", "first_frame_320", "photo_800", "photo_320"] {
        if let Some(u) = video_val
            .get(key)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            return Some(u.to_string());
        }
    }
    None
}

pub fn extract_users_from_extended(resp: &Value) -> Vec<UserRecord> {
    let mut out = Vec::new();
    if let Some(profiles) = resp.get("profiles").and_then(|v| v.as_array()) {
        for p in profiles {
            if let Ok(u) = serde_json::from_value::<VkUserProfile>(p.clone()) {
                out.push(UserRecord {
                    id: u.id,
                    first_name: u.first_name,
                    last_name: u.last_name,
                    screen_name: u.screen_name,
                    photo_url: u.photo_100,
                    is_group: false,
                });
            }
        }
    }
    if let Some(groups) = resp.get("groups").and_then(|v| v.as_array()) {
        for g in groups {
            if let Ok(gr) = serde_json::from_value::<VkGroupProfile>(g.clone()) {
                out.push(UserRecord {
                    id: -gr.id.abs(),
                    first_name: gr.name,
                    last_name: String::new(),
                    screen_name: gr.screen_name,
                    photo_url: gr.photo_100,
                    is_group: true,
                });
            }
        }
    }
    out
}

fn index_profiles(val: Option<&Value>) -> HashMap<i64, VkUserProfile> {
    let mut map = HashMap::new();
    if let Some(arr) = val.and_then(|v| v.as_array()) {
        for item in arr {
            if let Ok(u) = serde_json::from_value::<VkUserProfile>(item.clone()) {
                map.insert(u.id, u);
            }
        }
    }
    map
}

fn index_groups(val: Option<&Value>) -> HashMap<i64, VkGroupProfile> {
    let mut map = HashMap::new();
    if let Some(arr) = val.and_then(|v| v.as_array()) {
        for item in arr {
            if let Ok(g) = serde_json::from_value::<VkGroupProfile>(item.clone()) {
                map.insert(g.id, g);
            }
        }
    }
    map
}

fn resolve_peer_display(
    peer_id: i64,
    peer_type: &str,
    conv: &Value,
    profiles: &HashMap<i64, VkUserProfile>,
    groups: &HashMap<i64, VkGroupProfile>,
) -> (String, Option<String>) {
    if peer_type == "chat" || peer_id > 2_000_000_000 {
        let cs = conv.get("chat_settings");
        let title = cs
            .and_then(|c| c.get("title"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Chat {peer_id}"));
        let photo = cs
            .and_then(|c| c.get("photo"))
            .and_then(|p| p.get("photo_100"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        return (title, photo);
    }

    if peer_type == "group" || peer_id < 0 {
        let gid = peer_id.abs();
        if let Some(g) = groups.get(&gid) {
            return (g.name.clone(), g.photo_100.clone());
        }
        return (format!("Group {gid}"), None);
    }

    if let Some(u) = profiles.get(&peer_id) {
        let full = format!("{} {}", u.first_name, u.last_name).trim().to_string();
        return (
            if full.is_empty() {
                format!("id{peer_id}")
            } else {
                full
            },
            u.photo_100.clone(),
        );
    }

    (format!("id{peer_id}"), None)
}

async fn backoff_sleep(attempt: u32) {
    let base_ms = 500u64.saturating_mul(2u64.saturating_pow(attempt.saturating_sub(1)));
    let jitter: u64 = rand::thread_rng().gen_range(50..300);
    tokio::time::sleep(Duration::from_millis(base_ms + jitter)).await;
}

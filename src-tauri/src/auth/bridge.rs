use crate::auth::{extract_token, AuthManager};
use crate::error::AppError;
use crate::settings::{load_settings, save_settings};
use crate::vk::client::VkApiClient;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

const BRIDGE_TTL_SECS: u64 = 180;
const MAX_HTTP_REQ_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthBridgeSessionDto {
    pub port: u16,
    pub nonce: String,
    pub expires_in_sec: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeTokenPayload {
    raw_input: String,
}

#[derive(Clone, Default)]
pub struct AuthBridgeManager {
    active_cancel: Arc<Mutex<Option<CancellationToken>>>,
}

impl AuthBridgeManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn stop(&self) {
        if let Some(tok) = self.active_cancel.lock().await.take() {
            tok.cancel();
        }
    }

    pub async fn start_session(
        &self,
        app: AppHandle,
        auth: AuthManager,
        vk: VkApiClient,
        remember: bool,
    ) -> Result<AuthBridgeSessionDto, AppError> {
        self.stop().await;

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| AppError::Other(format!("Не удалось открыть локальный порт 127.0.0.1: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| AppError::Other(e.to_string()))?
            .port();

        let mut nonce_bytes = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = hex::encode(nonce_bytes);

        let cancel = CancellationToken::new();
        *self.active_cancel.lock().await = Some(cancel.clone());

        let nonce_clone = nonce.clone();
        let active_slot = self.active_cancel.clone();

        tokio::spawn(async move {
            let deadline = tokio::time::sleep(Duration::from_secs(BRIDGE_TTL_SECS));
            tokio::pin!(deadline);

            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = &mut deadline => break,
                    accept_res = listener.accept() => {
                        let Ok((mut stream, _)) = accept_res else {
                            break;
                        };
                        let done = handle_connection(
                            &mut stream,
                            &nonce_clone,
                            &app,
                            &auth,
                            &vk,
                            remember,
                        )
                        .await;
                        if done {
                            break;
                        }
                    }
                }
            }

            let mut guard = active_slot.lock().await;
            if guard.as_ref().map(|c| c.is_cancelled()).unwrap_or(false) || cancel.is_cancelled() {
                *guard = None;
            }
        });

        Ok(AuthBridgeSessionDto {
            port,
            nonce,
            expires_in_sec: BRIDGE_TTL_SECS,
        })
    }
}

async fn handle_connection(
    stream: &mut TcpStream,
    expected_nonce: &str,
    app: &AppHandle,
    auth: &AuthManager,
    vk: &VkApiClient,
    remember: bool,
) -> bool {
    let mut buf = vec![0u8; MAX_HTTP_REQ_BYTES];
    let n = match tokio::time::timeout(Duration::from_secs(3), stream.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => n,
        _ => return false,
    };
    let req_text = String::from_utf8_lossy(&buf[..n]);
    let Some(header_end) = req_text.find("\r\n\r\n") else {
        let _ = write_json_response(stream, "400 Bad Request", None, r#"{"ok":false,"error":"bad request"}"#).await;
        return false;
    };

    let head = &req_text[..header_end];
    let body = &req_text[header_end + 4..];
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    let mut origin: Option<String> = None;
    let mut nonce_header: Option<String> = None;

    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "origin" {
                origin = Some(val.to_string());
            } else if key == "x-bridge-nonce" {
                nonce_header = Some(val.to_string());
            }
        }
    }

    let cors_origin = origin.as_deref().filter(|o| {
        o.starts_with("chrome-extension://") || o.starts_with("moz-extension://")
    });

    if method == "OPTIONS" && path == "/token" {
        if cors_origin.is_some() {
            let _ = write_cors_preflight(stream, cors_origin).await;
        } else {
            let _ = write_json_response(stream, "403 Forbidden", None, r#"{"ok":false}"#).await;
        }
        return false;
    }

    if method != "POST" || path != "/token" {
        let _ = write_json_response(stream, "404 Not Found", cors_origin, r#"{"ok":false}"#).await;
        return false;
    }

    if nonce_header.as_deref() != Some(expected_nonce) {
        let _ = write_json_response(
            stream,
            "403 Forbidden",
            cors_origin,
            r#"{"ok":false,"error":"invalid nonce"}"#,
        )
        .await;
        return false;
    }

    let payload: BridgeTokenPayload = match serde_json::from_str(body.trim()) {
        Ok(p) => p,
        Err(_) => {
            let _ = write_json_response(
                stream,
                "400 Bad Request",
                cors_origin,
                r#"{"ok":false,"error":"invalid json"}"#,
            )
            .await;
            return false;
        }
    };

    let token = match extract_token(&payload.raw_input) {
        Ok(t) => t,
        Err(_) => {
            let _ = write_json_response(
                stream,
                "400 Bad Request",
                cors_origin,
                r#"{"ok":false,"error":"invalid token"}"#,
            )
            .await;
            return false;
        }
    };

    let profile = vk.get_current_user(&token).await.ok();
    let caps = vk.check_messages_access(&token).await;
    match auth.set_session(token, profile, remember, caps).await {
        Ok(status) => {
            let mut s = load_settings();
            s.remember_token = remember;
            let _ = save_settings(&s);
            let _ = app.emit("auth:bridge-completed", status);
            let _ = write_json_response(stream, "200 OK", cors_origin, r#"{"ok":true}"#).await;
            true
        }
        Err(_) => {
            let _ = write_json_response(
                stream,
                "500 Internal Server Error",
                cors_origin,
                r#"{"ok":false,"error":"session error"}"#,
            )
            .await;
            false
        }
    }
}

async fn write_cors_preflight(stream: &mut TcpStream, cors_origin: Option<&str>) -> std::io::Result<()> {
    let allow = cors_origin.unwrap_or("null");
    let resp = format!(
        "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: {allow}\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, X-Bridge-Nonce\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(resp.as_bytes()).await
}

async fn write_json_response(
    stream: &mut TcpStream,
    status: &str,
    cors_origin: Option<&str>,
    body: &str,
) -> std::io::Result<()> {
    let cors_header = match cors_origin {
        Some(o) => format!("Access-Control-Allow-Origin: {o}\r\n"),
        None => String::new(),
    };
    let resp = format!(
        "HTTP/1.1 {status}\r\n{cors_header}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).await
}

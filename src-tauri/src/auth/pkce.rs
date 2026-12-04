use crate::error::{redact_sensitive, AppError};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

const MAX_HTTP_REQ_BYTES: usize = 16 * 1024;

#[derive(Debug, Deserialize)]
struct VkIdTokenResponse {
    access_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

pub fn generate_pkce_pair() -> (String, String, String) {
    let mut verifier_bytes = [0u8; 48];
    let mut state_bytes = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut verifier_bytes);
    rand::thread_rng().fill_bytes(&mut state_bytes);

    let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = URL_SAFE_NO_PAD.encode(state_bytes);
    (verifier, challenge, state)
}

/// Runs an official VK ID OAuth 2.1 + PKCE loopback flow using the user's own VK ID App ID.
pub async fn run_vk_id_pkce_flow<F>(
    client_id: &str,
    scope: &str,
    open_browser: F,
) -> Result<String, AppError>
where
    F: FnOnce(&str) -> Result<(), AppError>,
{
    let trimmed_id = client_id.trim();
    if trimmed_id.is_empty() || !trimmed_id.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::Other(
            "App ID для VK ID должен состоять только из цифр".into(),
        ));
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| AppError::Other(format!("Не удалось открыть локальный порт для OAuth: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| AppError::Other(e.to_string()))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");

    let (code_verifier, code_challenge, state) = generate_pkce_pair();

    let mut auth_url = Url::parse("https://id.vk.com/authorize")
        .map_err(|e| AppError::Other(e.to_string()))?;
    auth_url
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", trimmed_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("state", &state)
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("scope", scope);

    open_browser(auth_url.as_str())?;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
    let (code, device_id) = loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Err(AppError::Other(
                "Время ожидания авторизации VK ID истекло (180 с)".into(),
            ));
        }

        let accept_res = tokio::time::timeout(deadline - now, listener.accept())
            .await
            .map_err(|_| AppError::Other("Время ожидания авторизации VK ID истекло (180 с)".into()))?;
        let (mut socket, _) = accept_res.map_err(|e| AppError::Other(e.to_string()))?;

        let req_raw = match read_http_head(&mut socket).await {
            Ok(s) => s,
            Err(_) => {
                let _ = socket.shutdown().await;
                continue;
            }
        };

        let request_line = req_raw.lines().next().unwrap_or("");
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let path_and_query = parts.next().unwrap_or("/");

        let Ok(parsed) = Url::parse(&format!("http://127.0.0.1{path_and_query}")) else {
            let _ = write_http_response(&mut socket, "400 Bad Request", "Некорректный запрос").await;
            continue;
        };

        if method != "GET" || parsed.path() != "/callback" {
            let _ = write_http_response(&mut socket, "404 Not Found", "Ожидается OAuth callback").await;
            continue;
        }

        let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();

        if let Some(err) = params.get("error") {
            let desc = params.get("error_description").cloned().unwrap_or_default();
            let _ = write_http_response(&mut socket, "400 Bad Request", "Авторизация отклонена").await;
            return Err(AppError::Other(redact_sensitive(&format!(
                "VK ID отклонил вход: {err} {desc}"
            ))));
        }

        if params.get("state").map(|s| s.as_str()) != Some(state.as_str()) {
            let _ = write_http_response(&mut socket, "400 Bad Request", "Ошибка проверки CSRF state").await;
            return Err(AppError::Other("Несовпадение OAuth state (CSRF проверка)".into()));
        }

        let Some(code_val) = params.get("code").cloned().filter(|c| !c.is_empty()) else {
            let _ = write_http_response(&mut socket, "400 Bad Request", "Отсутствует code").await;
            return Err(AppError::Other("В ответе VK ID отсутствует code".into()));
        };

        let dev_id = params.get("device_id").cloned().unwrap_or_default();
        let _ = write_http_response(
            &mut socket,
            "200 OK",
            "Авторизация получена. Можно закрыть эту вкладку и вернуться в VK Local Archiver.",
        )
        .await;
        break (code_val, dev_id);
    };

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()?;

    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code_verifier", &code_verifier),
        ("redirect_uri", &redirect_uri),
        ("code", &code),
        ("client_id", trimmed_id),
        ("state", &state),
    ];
    if !device_id.is_empty() {
        form.push(("device_id", &device_id));
    }

    let resp = http
        .post("https://id.vk.com/oauth2/auth")
        .form(&form)
        .send()
        .await?;
    let status = resp.status();
    let parsed_token: VkIdTokenResponse = resp.json().await?;
    if !status.is_success() {
        let msg = parsed_token
            .error_description
            .or(parsed_token.error)
            .unwrap_or_else(|| format!("VK ID вернул HTTP {status}"));
        return Err(AppError::Other(redact_sensitive(&msg)));
    }
    if let Some(tok) = parsed_token.access_token {
        Ok(tok)
    } else {
        let msg = parsed_token
            .error_description
            .or(parsed_token.error)
            .unwrap_or_else(|| "Не удалось обменять code на token".into());
        Err(AppError::Other(redact_sensitive(&msg)))
    }
}

async fn read_http_head(socket: &mut tokio::net::TcpStream) -> Result<String, AppError> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    loop {
        let n = tokio::time::timeout(Duration::from_secs(5), socket.read(&mut chunk))
            .await
            .map_err(|_| AppError::Network("Таймаут чтения OAuth callback".into()))?
            .map_err(|e| AppError::Network(e.to_string()))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() >= MAX_HTTP_REQ_BYTES {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

async fn write_http_response(
    socket: &mut tokio::net::TcpStream,
    status: &str,
    message: &str,
) -> Result<(), AppError> {
    let html = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n\
        <!doctype html><html><body style=\"background:#09090b;color:#fafafa;font-family:sans-serif;padding:40px\">\
        <h2>VK Local Archiver</h2><p>{message}</p></body></html>"
    );
    socket.write_all(html.as_bytes()).await?;
    socket.shutdown().await?;
    Ok(())
}

use crate::db::queries::{AttachmentInput, MessageInput};
use serde_json::Value;

fn size_type_priority(t: &str) -> i64 {
    match t {
        "w" => 10,
        "z" => 9,
        "y" => 8,
        "r" => 7,
        "q" => 6,
        "p" => 5,
        "o" => 4,
        "x" => 3,
        "m" => 2,
        "s" => 1,
        _ => 0,
    }
}

/// Selects the highest-resolution photo URL, preferring `orig_photo.url` (API 5.199)
/// and falling back to `sizes[]` sorted by `(width * height, type_priority)`.
pub fn pick_best_photo(photo: &Value) -> (Option<String>, Option<i64>, Option<i64>) {
    if let Some(orig) = photo.get("orig_photo") {
        if let Some(url) = orig.get("url").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
            let w = orig.get("width").and_then(|v| v.as_i64());
            let h = orig.get("height").and_then(|v| v.as_i64());
            return (Some(url.to_string()), w, h);
        }
    }

    let Some(sizes) = photo.get("sizes").and_then(|v| v.as_array()) else {
        return (None, None, None);
    };

    let best = sizes
        .iter()
        .filter(|s| s.get("url").and_then(|u| u.as_str()).is_some_and(|u| !u.is_empty()))
        .max_by_key(|s| {
            let w = s.get("width").and_then(|v| v.as_i64()).unwrap_or(0).max(0);
            let h = s.get("height").and_then(|v| v.as_i64()).unwrap_or(0).max(0);
            let t = s.get("type").and_then(|v| v.as_str()).unwrap_or("");
            (w.saturating_mul(h), size_type_priority(t))
        });

    if let Some(b) = best {
        (
            b.get("url").and_then(|v| v.as_str()).map(|s| s.to_string()),
            b.get("width").and_then(|v| v.as_i64()),
            b.get("height").and_then(|v| v.as_i64()),
        )
    } else {
        (None, None, None)
    }
}

/// Selects the voice stream URL, preferring MP3 on WebKit platforms (macOS/Linux)
/// where OGG Opus `<audio>` playback may be unsupported, and OGG on Windows.
pub fn select_voice_stream(
    link_ogg: Option<&str>,
    link_mp3: Option<&str>,
    prefer_mp3: bool,
) -> (Option<String>, Option<String>, Option<String>) {
    if prefer_mp3 {
        if let Some(mp3) = link_mp3 {
            return (
                Some(mp3.to_string()),
                Some("mp3".into()),
                Some("audio/mpeg".into()),
            );
        }
        if let Some(ogg) = link_ogg {
            return (
                Some(ogg.to_string()),
                Some("ogg".into()),
                Some("audio/ogg".into()),
            );
        }
    } else {
        if let Some(ogg) = link_ogg {
            return (
                Some(ogg.to_string()),
                Some("ogg".into()),
                Some("audio/ogg".into()),
            );
        }
        if let Some(mp3) = link_mp3 {
            return (
                Some(mp3.to_string()),
                Some("mp3".into()),
                Some("audio/mpeg".into()),
            );
        }
    }
    (None, Some("ogg".into()), Some("audio/ogg".into()))
}

pub fn parse_message_value(peer_id: i64, msg: &Value, current_user_id: Option<i64>) -> Option<MessageInput> {
    let vk_message_id = msg.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let cmid = msg.get("conversation_message_id").and_then(|v| v.as_i64());
    let effective_id = if vk_message_id != 0 {
        vk_message_id
    } else {
        cmid?
    };

    let from_id = msg.get("from_id").and_then(|v| v.as_i64()).unwrap_or(0);
    let date = msg.get("date").and_then(|v| v.as_i64()).unwrap_or(0);
    let body = msg
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let is_outgoing = msg
        .get("out")
        .and_then(|v| v.as_i64())
        .map(|v| v == 1)
        .unwrap_or_else(|| current_user_id.is_some_and(|uid| uid == from_id));

    let reply_to_vk_id = msg
        .get("reply_message")
        .and_then(|r| r.get("id"))
        .and_then(|v| v.as_i64());

    let mut attachments = Vec::new();
    collect_attachments_recursive(msg, &mut attachments, 0);

    let fwd_json = msg
        .get("fwd_messages")
        .filter(|v| v.as_array().is_some_and(|a| !a.is_empty()))
        .map(|v| v.to_string());

    Some(MessageInput {
        peer_id,
        vk_message_id: effective_id,
        cmid,
        from_id,
        date,
        body,
        reply_to_vk_id,
        fwd_json,
        is_outgoing,
        source: "api".to_string(),
        attachments,
    })
}

fn collect_attachments_recursive(msg: &Value, out: &mut Vec<AttachmentInput>, depth: usize) {
    if depth > 8 {
        return;
    }
    let msg_date = msg.get("date").and_then(|v| v.as_i64());

    if let Some(atts) = msg.get("attachments").and_then(|v| v.as_array()) {
        for att in atts {
            if let Some(parsed) = parse_single_attachment(att, msg_date) {
                out.push(parsed);
            }
        }
    }

    if let Some(fwds) = msg.get("fwd_messages").and_then(|v| v.as_array()) {
        for fwd in fwds {
            collect_attachments_recursive(fwd, out, depth + 1);
        }
    }
}

fn parse_single_attachment(att: &Value, fallback_date: Option<i64>) -> Option<AttachmentInput> {
    let att_type = att.get("type").and_then(|v| v.as_str())?;
    let payload = att.get(att_type).unwrap_or(att);

    match att_type {
        "photo" => {
            let (url, width, height) = pick_best_photo(payload);
            let owner_id = payload.get("owner_id").and_then(|v| v.as_i64());
            let media_id = payload.get("id").and_then(|v| v.as_i64());
            let date = payload.get("date").and_then(|v| v.as_i64()).or(fallback_date);
            let status = if url.is_some() { "pending" } else { "metadata_only" };
            Some(AttachmentInput {
                att_type: "photo".into(),
                vk_owner_id: owner_id,
                vk_media_id: media_id,
                vk_access_key: None,
                date,
                title: payload
                    .get("text")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string()),
                ext: Some("jpg".into()),
                mime_type: Some("image/jpeg".into()),
                url,
                width,
                height,
                duration_sec: None,
                waveform_json: None,
                transcript: None,
                transcript_state: None,
                metadata_json: None,
                download_status: status.into(),
            })
        }
        "audio_message" => {
            let link_ogg = payload
                .get("link_ogg")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty());
            let link_mp3 = payload
                .get("link_mp3")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty());
            let prefer_mp3 = cfg!(any(target_os = "macos", target_os = "linux"));
            let (url, ext, mime) = select_voice_stream(link_ogg, link_mp3, prefer_mp3);
            let waveform_json = payload.get("waveform").map(|w| w.to_string());
            let transcript = payload
                .get("transcript")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let transcript_state = payload
                .get("transcript_state")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| transcript.as_ref().map(|_| "done".to_string()));
            let duration_sec = payload.get("duration").and_then(|v| v.as_i64());
            let owner_id = payload.get("owner_id").and_then(|v| v.as_i64());
            let media_id = payload.get("id").and_then(|v| v.as_i64());
            let status = if url.is_some() { "pending" } else { "metadata_only" };

            Some(AttachmentInput {
                att_type: "audio_message".into(),
                vk_owner_id: owner_id,
                vk_media_id: media_id,
                vk_access_key: None,
                date: fallback_date,
                title: Some(format!("voice_{}.{}", media_id.unwrap_or(0), ext.as_deref().unwrap_or("ogg"))),
                ext,
                mime_type: mime,
                url,
                width: None,
                height: None,
                duration_sec,
                waveform_json,
                transcript,
                transcript_state,
                metadata_json: None,
                download_status: status.into(),
            })
        }
        "doc" => {
            let url = payload
                .get("url")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            let ext = payload
                .get("ext")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_lowercase());
            let title = payload
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let status = if url.is_some() { "pending" } else { "metadata_only" };
            Some(AttachmentInput {
                att_type: "doc".into(),
                vk_owner_id: payload.get("owner_id").and_then(|v| v.as_i64()),
                vk_media_id: payload.get("id").and_then(|v| v.as_i64()),
                vk_access_key: None,
                date: payload.get("date").and_then(|v| v.as_i64()).or(fallback_date),
                title,
                ext,
                mime_type: None,
                url,
                width: None,
                height: None,
                duration_sec: None,
                waveform_json: None,
                transcript: None,
                transcript_state: None,
                metadata_json: Some(payload.to_string()),
                download_status: status.into(),
            })
        }
        "video" => {
            let owner_id = payload.get("owner_id").and_then(|v| v.as_i64());
            let media_id = payload.get("id").and_then(|v| v.as_i64());
            let access_key = payload
                .get("access_key")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());

            let direct_mp4 = payload
                .get("files")
                .and_then(|f| {
                    ["mp4_2160", "mp4_1440", "mp4_1080", "mp4_720", "mp4_480", "mp4_360", "mp4_240"]
                        .iter()
                        .find_map(|k| f.get(*k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
                })
                .map(|s| s.to_string());
            let hls_url = if direct_mp4.is_none() {
                payload
                    .get("files")
                    .and_then(|f| {
                        ["hls", "hls_ondemand"]
                            .iter()
                            .find_map(|k| f.get(*k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
                    })
                    .map(|s| s.to_string())
            } else {
                None
            };
            let resolved_url = direct_mp4.clone().or_else(|| hls_url.clone());
            let can_resolve_via_api = owner_id.is_some() && media_id.is_some();
            let status = if resolved_url.is_some() || can_resolve_via_api {
                "pending"
            } else {
                "metadata_only"
            };
            let ext = if direct_mp4.is_some() {
                Some("mp4".into())
            } else if hls_url.is_some() {
                Some("m3u8".into())
            } else {
                None
            };
            let mime_type = if direct_mp4.is_some() {
                Some("video/mp4".into())
            } else if hls_url.is_some() {
                Some("application/vnd.apple.mpegurl".into())
            } else {
                None
            };

            Some(AttachmentInput {
                att_type: "video".into(),
                vk_owner_id: owner_id,
                vk_media_id: media_id,
                vk_access_key: access_key,
                date: payload.get("date").and_then(|v| v.as_i64()).or(fallback_date),
                title: payload
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                ext,
                mime_type,
                url: resolved_url,
                width: payload.get("width").and_then(|v| v.as_i64()),
                height: payload.get("height").and_then(|v| v.as_i64()),
                duration_sec: payload.get("duration").and_then(|v| v.as_i64()),
                waveform_json: None,
                transcript: None,
                transcript_state: None,
                metadata_json: Some(payload.to_string()),
                download_status: status.into(),
            })
        }
        "audio" => {
            let url = payload
                .get("url")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            let artist = payload.get("artist").and_then(|v| v.as_str()).unwrap_or("");
            let track = payload.get("title").and_then(|v| v.as_str()).unwrap_or("Audio");
            let title = if artist.is_empty() {
                track.to_string()
            } else {
                format!("{artist} - {track}")
            };
            let status = if url.is_some() { "pending" } else { "metadata_only" };
            Some(AttachmentInput {
                att_type: "audio".into(),
                vk_owner_id: payload.get("owner_id").and_then(|v| v.as_i64()),
                vk_media_id: payload.get("id").and_then(|v| v.as_i64()),
                vk_access_key: None,
                date: payload.get("date").and_then(|v| v.as_i64()).or(fallback_date),
                title: Some(title),
                ext: url.as_ref().map(|_| "mp3".into()),
                mime_type: url.as_ref().map(|_| "audio/mpeg".into()),
                url,
                width: None,
                height: None,
                duration_sec: payload.get("duration").and_then(|v| v.as_i64()),
                waveform_json: None,
                transcript: None,
                transcript_state: None,
                metadata_json: Some(payload.to_string()),
                download_status: status.into(),
            })
        }
        "graffiti" => {
            let url = payload
                .get("url")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            let status = if url.is_some() { "pending" } else { "metadata_only" };
            Some(AttachmentInput {
                att_type: "graffiti".into(),
                vk_owner_id: payload.get("owner_id").and_then(|v| v.as_i64()),
                vk_media_id: payload.get("id").and_then(|v| v.as_i64()),
                vk_access_key: None,
                date: fallback_date,
                title: Some("graffiti".into()),
                ext: Some("png".into()),
                mime_type: Some("image/png".into()),
                url,
                width: payload.get("width").and_then(|v| v.as_i64()),
                height: payload.get("height").and_then(|v| v.as_i64()),
                duration_sec: None,
                waveform_json: None,
                transcript: None,
                transcript_state: None,
                metadata_json: None,
                download_status: status.into(),
            })
        }
        "sticker" => {
            let best_img = payload
                .get("images")
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter()
                        .filter(|i| i.get("url").and_then(|u| u.as_str()).is_some())
                        .max_by_key(|i| i.get("width").and_then(|w| w.as_i64()).unwrap_or(0))
                });
            let url = best_img
                .and_then(|i| i.get("url"))
                .and_then(|u| u.as_str())
                .map(|s| s.to_string());
            let status = if url.is_some() { "pending" } else { "metadata_only" };
            Some(AttachmentInput {
                att_type: "sticker".into(),
                vk_owner_id: payload.get("product_id").and_then(|v| v.as_i64()),
                vk_media_id: payload.get("sticker_id").and_then(|v| v.as_i64()),
                vk_access_key: None,
                date: fallback_date,
                title: Some(format!(
                    "sticker_{}",
                    payload.get("sticker_id").and_then(|v| v.as_i64()).unwrap_or(0)
                )),
                ext: Some("png".into()),
                mime_type: Some("image/png".into()),
                url,
                width: best_img.and_then(|i| i.get("width")).and_then(|v| v.as_i64()),
                height: best_img.and_then(|i| i.get("height")).and_then(|v| v.as_i64()),
                duration_sec: None,
                waveform_json: None,
                transcript: None,
                transcript_state: None,
                metadata_json: None,
                download_status: status.into(),
            })
        }
        other => {
            let title = payload
                .get("title")
                .or_else(|| payload.get("question"))
                .or_else(|| payload.get("text"))
                .and_then(|v| v.as_str())
                .map(|s| s.chars().take(120).collect::<String>());
            Some(AttachmentInput {
                att_type: other.to_string(),
                vk_owner_id: payload.get("owner_id").and_then(|v| v.as_i64()),
                vk_media_id: payload.get("id").and_then(|v| v.as_i64()),
                vk_access_key: None,
                date: fallback_date,
                title,
                ext: None,
                mime_type: None,
                url: None,
                width: None,
                height: None,
                duration_sec: None,
                waveform_json: None,
                transcript: None,
                transcript_state: None,
                metadata_json: Some(payload.to_string()),
                download_status: "metadata_only".into(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_orig_photo_or_falls_back_to_type_priority_on_zero_dimensions() {
        let with_orig = json!({
            "orig_photo": { "url": "https://sun9-1.userapi.com/orig.jpg", "width": 2000, "height": 1500 },
            "sizes": [{ "type": "x", "url": "https://sun9-1.userapi.com/x.jpg", "width": 604, "height": 453 }]
        });
        assert_eq!(
            pick_best_photo(&with_orig).0.as_deref(),
            Some("https://sun9-1.userapi.com/orig.jpg")
        );

        let legacy_zero = json!({
            "sizes": [
                { "type": "s", "url": "https://sun9-1.userapi.com/s.jpg", "width": 0, "height": 0 },
                { "type": "z", "url": "https://sun9-1.userapi.com/z.jpg", "width": 0, "height": 0 },
                { "type": "x", "url": "https://sun9-1.userapi.com/x.jpg", "width": 0, "height": 0 }
            ]
        });
        assert_eq!(
            pick_best_photo(&legacy_zero).0.as_deref(),
            Some("https://sun9-1.userapi.com/z.jpg")
        );
    }

    #[test]
    fn parses_voice_transcript_and_forwarded_photos() {
        let msg = json!({
            "id": 999,
            "from_id": 42,
            "date": 1700000000,
            "text": "Послушай это",
            "attachments": [
                {
                    "type": "audio_message",
                    "audio_message": {
                        "id": 77,
                        "owner_id": 42,
                        "duration": 12,
                        "link_ogg": "https://psv4.userapi.com/v.ogg",
                        "waveform": [0, 3, 15, 4],
                        "transcript": "Тестовая расшифровка",
                        "transcript_state": "done"
                    }
                }
            ],
            "fwd_messages": [
                {
                    "id": 100,
                    "from_id": 50,
                    "date": 1699999000,
                    "text": "Переслано",
                    "attachments": [
                        {
                            "type": "photo",
                            "photo": {
                                "id": 555,
                                "owner_id": 50,
                                "sizes": [
                                    { "type": "y", "url": "https://sun9-1.userapi.com/fwd.jpg", "width": 800, "height": 600 }
                                ]
                            }
                        }
                    ]
                }
            ]
        });

        let parsed = parse_message_value(42, &msg, Some(1)).unwrap();
        assert_eq!(parsed.attachments.len(), 2);
        assert_eq!(parsed.attachments[0].att_type, "audio_message");
        assert_eq!(parsed.attachments[0].transcript.as_deref(), Some("Тестовая расшифровка"));
        assert_eq!(parsed.attachments[1].att_type, "photo");
        assert_eq!(parsed.attachments[1].vk_media_id, Some(555));
    }

    #[test]
    fn selects_voice_stream_per_platform_preference() {
        let (url_win, ext_win, _) = select_voice_stream(
            Some("https://psv4.userapi.com/v.ogg"),
            Some("https://psv4.userapi.com/v.mp3"),
            false,
        );
        assert_eq!(url_win.as_deref(), Some("https://psv4.userapi.com/v.ogg"));
        assert_eq!(ext_win.as_deref(), Some("ogg"));

        let (url_webkit, ext_webkit, _) = select_voice_stream(
            Some("https://psv4.userapi.com/v.ogg"),
            Some("https://psv4.userapi.com/v.mp3"),
            true,
        );
        assert_eq!(url_webkit.as_deref(), Some("https://psv4.userapi.com/v.mp3"));
        assert_eq!(ext_webkit.as_deref(), Some("mp3"));

        let (url_fallback, ext_fallback, _) =
            select_voice_stream(Some("https://psv4.userapi.com/v.ogg"), None, true);
        assert_eq!(url_fallback.as_deref(), Some("https://psv4.userapi.com/v.ogg"));
        assert_eq!(ext_fallback.as_deref(), Some("ogg"));
    }
}

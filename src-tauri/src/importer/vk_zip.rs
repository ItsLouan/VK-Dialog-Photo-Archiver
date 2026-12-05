use crate::db::queries::{AttachmentInput, MessageInput, PeerRecord, UserRecord};
use crate::db::Database;
use crate::error::AppError;
use chrono::{NaiveDateTime, TimeZone, Utc};
use encoding_rs::WINDOWS_1251;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

const MAX_HTML_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub dialogs_imported: usize,
    pub messages_imported: usize,
    pub attachments_indexed: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgressEvent {
    pub current_file: String,
    pub processed_files: usize,
    pub total_files: usize,
    pub messages_imported: usize,
}

pub fn decode_vk_html(bytes: &[u8]) -> String {
    let probe = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    if probe.contains("windows-1251") || probe.contains("cp1251") {
        let (cow, _, _) = WINDOWS_1251.decode(bytes);
        return cow.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = WINDOWS_1251.decode(bytes);
            cow.into_owned()
        }
    }
}

pub fn import_vk_archive_zip(
    zip_path: &Path,
    db: &Database,
    app: Option<&AppHandle>,
) -> Result<ImportSummary, AppError> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| AppError::Import(format!("Не удалось открыть ZIP-архив: {e}")))?;

    let mut peer_titles: HashMap<i64, String> = HashMap::new();
    let mut message_html_indices: Vec<(usize, i64, String)> = Vec::new();
    let mut warnings = Vec::new();

    static RE_MSG_PATH: OnceLock<Regex> = OnceLock::new();
    let re_msg_path = RE_MSG_PATH.get_or_init(|| {
        Regex::new(r"(?i)(?:^|/)messages/(-?\d+)/messages\d*\.html?$").expect("valid regex")
    });

    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| AppError::Import(format!("Ошибка чтения записи ZIP: {e}")))?;

        let Some(safe_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            warnings.push(format!("Пропущен небезопасный путь в архиве: {}", entry.name()));
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let norm_name = safe_path.to_string_lossy().replace('\\', "/");

        if norm_name.eq_ignore_ascii_case("messages/index-messages.html")
            || norm_name.ends_with("/messages/index-messages.html")
        {
            let html_bytes = read_entry_capped(entry)?;
            let html_str = decode_vk_html(&html_bytes);
            for (pid, title) in parse_index_messages_html(&html_str) {
                peer_titles.insert(pid, title);
            }
        } else if let Some(caps) = re_msg_path.captures(&norm_name) {
            if let Ok(pid) = caps[1].parse::<i64>() {
                message_html_indices.push((i, pid, norm_name));
            }
        }
    }

    let total_files = message_html_indices.len();
    let mut dialogs_seen = HashSet::new();
    let mut total_messages = 0usize;
    let mut total_attachments = 0usize;
    let now = Utc::now().timestamp();

    for (idx, (zip_idx, peer_id, entry_name)) in message_html_indices.into_iter().enumerate() {
        if let Some(app_h) = app {
            let _ = app_h.emit(
                "import:progress",
                ImportProgressEvent {
                    current_file: entry_name.clone(),
                    processed_files: idx + 1,
                    total_files,
                    messages_imported: total_messages,
                },
            );
        }

        let entry = archive
            .by_index(zip_idx)
            .map_err(|e| AppError::Import(e.to_string()))?;
        let bytes = read_entry_capped(entry)?;
        let html_str = decode_vk_html(&bytes);

        let peer_type = if peer_id > 2_000_000_000 {
            "chat"
        } else if peer_id < 0 {
            "group"
        } else {
            "user"
        };
        let title = peer_titles
            .get(&peer_id)
            .cloned()
            .unwrap_or_else(|| format!("Dialog {peer_id}"));

        db.upsert_peer(&PeerRecord {
            peer_id,
            peer_type: peer_type.to_string(),
            title,
            photo_url: None,
            last_synced_at: Some(now),
            message_count: 0,
            updated_at: now,
        })?;
        dialogs_seen.insert(peer_id);

        let (parsed_msgs, synthetic_users) = parse_messages_html(peer_id, &html_str);
        db.upsert_users(&synthetic_users)?;
        total_attachments += parsed_msgs.iter().map(|m| m.attachments.len()).sum::<usize>();
        total_messages += parsed_msgs.len();
        db.upsert_messages_batch(&parsed_msgs)?;
    }

    Ok(ImportSummary {
        dialogs_imported: dialogs_seen.len(),
        messages_imported: total_messages,
        attachments_indexed: total_attachments,
        warnings,
    })
}

fn read_entry_capped<R: Read>(mut reader: R) -> Result<Vec<u8>, AppError> {
    let mut buf = Vec::new();
    let mut limited = (&mut reader).take(MAX_HTML_ENTRY_BYTES + 1);
    limited.read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_HTML_ENTRY_BYTES {
        return Err(AppError::Import("HTML-файл внутри ZIP превышает лимит 64 МБ".into()));
    }
    Ok(buf)
}

fn parse_index_messages_html(html: &str) -> Vec<(i64, String)> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse("a[href]").expect("valid selector");
    static RE_HREF: OnceLock<Regex> = OnceLock::new();
    let re_href = RE_HREF.get_or_init(|| Regex::new(r"(-?\d+)/messages").expect("valid regex"));

    let mut out = Vec::new();
    for el in doc.select(&sel) {
        if let Some(href) = el.value().attr("href") {
            if let Some(caps) = re_href.captures(href) {
                if let Ok(pid) = caps[1].parse::<i64>() {
                    let title = el.text().collect::<String>().trim().to_string();
                    if !title.is_empty() {
                        out.push((pid, title));
                    }
                }
            }
        }
    }
    out
}

fn extract_clean_body(node: ElementRef<'_>, sel_header: &Selector, sel_att_box: &Selector) -> String {
    let mut parts: Vec<String> = Vec::new();
    collect_text_outside(node, sel_header, sel_att_box, &mut parts);
    parts.join(" ")
}

fn collect_text_outside(
    node: ElementRef<'_>,
    sel_header: &Selector,
    sel_att_box: &Selector,
    parts: &mut Vec<String>,
) {
    for child in node.children() {
        match child.value() {
            scraper::Node::Text(t) => {
                let s = t.trim();
                if !s.is_empty() {
                    parts.push(s.to_string());
                }
            }
            scraper::Node::Element(_) => {
                if let Some(el) = ElementRef::wrap(child) {
                    if !sel_header.matches(&el) && !sel_att_box.matches(&el) {
                        collect_text_outside(el, sel_header, sel_att_box, parts);
                    }
                }
            }
            _ => {}
        }
    }
}

fn deterministic_neg_id(seed: &str) -> i64 {
    let digest = Sha256::digest(seed.as_bytes());
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    let raw = i64::from_be_bytes(bytes).abs();
    -(raw.max(1))
}

fn parse_messages_html(peer_id: i64, html: &str) -> (Vec<MessageInput>, Vec<UserRecord>) {
    let doc = Html::parse_document(html);
    let sel_msg = Selector::parse("div.message, div.item").expect("valid selector");
    let sel_header = Selector::parse("div.message__header, div.item__header").expect("valid selector");
    let sel_att_box = Selector::parse("div.attachment, div.kludges").expect("valid selector");
    let sel_att = Selector::parse("a.attachment__link, div.attachment a[href]").expect("valid selector");

    let mut out = Vec::new();
    let mut users_map: HashMap<i64, UserRecord> = HashMap::new();

    for (idx, node) in doc.select(&sel_msg).enumerate() {
        let header_text = node
            .select(&sel_header)
            .next()
            .map(|h| h.text().collect::<String>())
            .unwrap_or_default();

        let (sender_part, date_ts) = split_header_and_date(&header_text);
        let is_outgoing = sender_part.trim().eq_ignore_ascii_case("вы")
            || sender_part.trim().eq_ignore_ascii_case("you");

        let from_id = if is_outgoing {
            0
        } else if peer_id > 2_000_000_000 || sender_part.trim().is_empty() {
            let name = sender_part.trim();
            if name.is_empty() {
                0
            } else {
                let syn_uid = deterministic_neg_id(&format!("zip_user:{name}")) % 1_000_000_000 - 10_000_000;
                users_map.entry(syn_uid).or_insert_with(|| UserRecord {
                    id: syn_uid,
                    first_name: name.to_string(),
                    last_name: String::new(),
                    screen_name: None,
                    photo_url: None,
                    is_group: false,
                });
                syn_uid
            }
        } else {
            let syn_uid = peer_id;
            let name = sender_part.trim();
            if !name.is_empty() {
                users_map.entry(syn_uid).or_insert_with(|| UserRecord {
                    id: syn_uid,
                    first_name: name.to_string(),
                    last_name: String::new(),
                    screen_name: None,
                    photo_url: None,
                    is_group: peer_id < 0,
                });
            }
            syn_uid
        };

        let body = extract_clean_body(node, &sel_header, &sel_att_box);

        let mut attachments = Vec::new();
        for a in node.select(&sel_att) {
            if let Some(href) = a.value().attr("href") {
                let title = a.text().collect::<String>().trim().to_string();
                let att_type = classify_imported_attachment(href, &title);
                attachments.push(AttachmentInput {
                    att_type,
                    vk_owner_id: None,
                    vk_media_id: None,
                    vk_access_key: None,
                    date: Some(date_ts),
                    title: if title.is_empty() { None } else { Some(title) },
                    ext: None,
                    mime_type: None,
                    url: Some(href.to_string()),
                    width: None,
                    height: None,
                    duration_sec: None,
                    waveform_json: None,
                    transcript: None,
                    transcript_state: None,
                    metadata_json: None,
                    download_status: "metadata_only".into(),
                });
            }
        }

        if body.is_empty() && attachments.is_empty() {
            continue;
        }

        let vk_message_id = node
            .value()
            .attr("data-id")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or_else(|| {
                deterministic_neg_id(&format!("zip_msg:{peer_id}:{date_ts}:{sender_part}:{body}:{idx}"))
            });

        out.push(MessageInput {
            peer_id,
            vk_message_id,
            cmid: None,
            from_id,
            date: date_ts,
            body,
            reply_to_vk_id: None,
            fwd_json: None,
            is_outgoing,
            source: "vk_zip".into(),
            attachments,
        });
    }

    (out, users_map.into_values().collect())
}

fn split_header_and_date(header: &str) -> (&str, i64) {
    if let Some((sender, date_str)) = header.rsplit_once(',') {
        return (sender.trim(), parse_vk_export_date(date_str.trim()));
    }
    (header.trim(), 0)
}

fn parse_vk_export_date(s: &str) -> i64 {
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%d.%m.%Y %H:%M:%S") {
        return Utc.from_utc_datetime(&dt).timestamp();
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%d.%m.%Y %H:%M") {
        return Utc.from_utc_datetime(&dt).timestamp();
    }

    static RE_RU_DATE: OnceLock<Regex> = OnceLock::new();
    let re = RE_RU_DATE.get_or_init(|| {
        Regex::new(r"(\d{1,2})\s+([а-яА-Яa-zA-Z]+)\s+(\d{4})\s+в\s+(\d{1,2}):(\d{2})(?::(\d{2}))?")
            .expect("valid regex")
    });
    if let Some(c) = re.captures(s) {
        let day: u32 = c[1].parse().unwrap_or(1);
        let month = match c[2].to_lowercase().as_str() {
            "янв" | "января" => 1,
            "фев" | "февраля" => 2,
            "мар" | "марта" => 3,
            "апр" | "апреля" => 4,
            "май" | "мая" => 5,
            "июн" | "июня" => 6,
            "июл" | "июля" => 7,
            "авг" | "августа" => 8,
            "сен" | "сентября" => 9,
            "окт" | "октября" => 10,
            "ноя" | "ноября" => 11,
            "дек" | "декабря" => 12,
            _ => 1,
        };
        let year: i32 = c[3].parse().unwrap_or(1970);
        let hour: u32 = c[4].parse().unwrap_or(0);
        let min: u32 = c[5].parse().unwrap_or(0);
        let sec: u32 = c.get(6).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        if let Some(d) = chrono::NaiveDate::from_ymd_opt(year, month, day) {
            if let Some(dt) = d.and_hms_opt(hour, min, sec) {
                return Utc.from_utc_datetime(&dt).timestamp();
            }
        }
    }
    0
}

fn classify_imported_attachment(href: &str, title: &str) -> String {
    let lower = format!("{href} {title}").to_ascii_lowercase();
    if lower.contains("audio_message") || lower.contains("голосовое") || lower.ends_with(".ogg") {
        "audio_message".into()
    } else if lower.contains("photo") || lower.ends_with(".jpg") || lower.ends_with(".png") {
        "photo".into()
    } else if lower.contains("video") || lower.ends_with(".mp4") {
        "video".into()
    } else if lower.contains("audio") || lower.ends_with(".mp3") {
        "audio".into()
    } else {
        "doc".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::write::SimpleFileOptions;

    #[test]
    fn imports_cp1251_vk_zip_without_header_pollution_and_rejects_zip_slip() {
        let mut tmp = NamedTempFile::new().unwrap();
        {
            let mut zw = zip::ZipWriter::new(&mut tmp);
            let opts = SimpleFileOptions::default();

            zw.start_file("messages/index-messages.html", opts).unwrap();
            let index_html = r#"<html><meta charset="windows-1251"><body><a href="12345/messages0.html">Иван Тестов</a></body></html>"#;
            let (encoded, _, _) = WINDOWS_1251.encode(index_html);
            zw.write_all(&encoded).unwrap();

            zw.start_file("messages/12345/messages0.html", opts).unwrap();
            let msg_html = r##"<html><meta charset="windows-1251"><body>
                <div class="message" data-id="701">
                    <div class="message__header"><a href="#">Иван Тестов</a>, 14 мая 2024 в 18:30:05</div>
                    Привет из архива
                    <div class="attachment"><a class="attachment__link" href="https://sun9-1.userapi.com/p.jpg">Фотография</a></div>
                </div>
            </body></html>"##;
            let (encoded_m, _, _) = WINDOWS_1251.encode(msg_html);
            zw.write_all(&encoded_m).unwrap();

            zw.start_file("../../evil.html", opts).unwrap();
            zw.write_all(b"evil").unwrap();
            zw.finish().unwrap();
        }

        let db = Database::open_in_memory().unwrap();
        let summary = import_vk_archive_zip(tmp.path(), &db, None).unwrap();
        assert_eq!(summary.dialogs_imported, 1);
        assert_eq!(summary.messages_imported, 1);
        assert_eq!(summary.attachments_indexed, 1);
        assert_eq!(summary.warnings.len(), 1);

        let msgs = db.get_messages(12345, 10, 0, None).unwrap();
        assert_eq!(msgs[0].body, "Привет из архива");
    }
}

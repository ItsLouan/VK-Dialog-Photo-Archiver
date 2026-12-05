use crate::db::Database;
use crate::error::AppError;
use chrono::{Datelike, DateTime, Timelike, Utc};
use rusqlite::types::Value;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePoint {
    pub month: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeatmapCell {
    pub weekday: u32, // 0 = Mon .. 6 = Sun
    pub hour: u32,    // 0 .. 23
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantStat {
    pub from_id: i64,
    pub name: String,
    pub message_count: i64,
    pub voice_count: i64,
    pub attachment_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentBreakdown {
    pub att_type: String,
    pub count: i64,
    pub downloaded_count: i64,
    pub total_bytes: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeywordStat {
    pub word: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStats {
    pub total_count: i64,
    pub transcribed_count: i64,
    pub total_duration_sec: i64,
    pub avg_duration_sec: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DialogAnalyticsDto {
    pub peer_id: Option<i64>,
    pub total_messages: i64,
    pub total_attachments: i64,
    pub total_size_bytes: i64,
    pub first_date: Option<i64>,
    pub last_date: Option<i64>,
    pub timeline: Vec<TimelinePoint>,
    pub heatmap: Vec<HeatmapCell>,
    pub participants: Vec<ParticipantStat>,
    pub attachment_breakdown: Vec<AttachmentBreakdown>,
    pub voice_stats: VoiceStats,
    pub top_keywords: Vec<KeywordStat>,
}

const STOPWORDS: &[&str] = &[
    "что", "это", "как", "так", "или", "для", "при", "про", "без", "над", "под", "вот", "уже",
    "еще", "ещё", "там", "тут", "где", "когда", "если", "того", "этого", "меня", "тебя", "него",
    "было", "будет", "быть", "есть", "нет", "даже", "тоже", "очень", "просто", "можно", "нужно",
    "только", "потом", "сейчас", "сегодня", "завтра", "вчера", "почему", "потому", "конечно",
    "привет", "пока", "хорошо", "ладно", "давай", "спасибо", "the", "and", "for", "that", "this",
    "with", "you", "are", "was", "have", "from", "not", "but", "what", "when", "will", "just",
];

impl Database {
    pub fn get_analytics(&self, peer_id: Option<i64>) -> Result<DialogAnalyticsDto, AppError> {
        self.with_conn(|conn| {
            let stopwords: HashSet<&'static str> = STOPWORDS.iter().copied().collect();

            let (where_msg, where_att, bind): (&str, &str, Vec<Value>) = match peer_id {
                Some(pid) => (
                    "WHERE m.peer_id = ?1",
                    "WHERE a.peer_id = ?1",
                    vec![Value::Integer(pid)],
                ),
                None => ("", "", Vec::new()),
            };

            let summary_sql = format!(
                "SELECT COUNT(*), MIN(m.date), MAX(m.date) FROM messages m {where_msg}"
            );
            let (total_messages, first_date, last_date): (i64, Option<i64>, Option<i64>) = conn
                .query_row(&summary_sql, rusqlite::params_from_iter(bind.clone()), |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?;

            let att_sql = format!(
                "SELECT a.att_type, COUNT(*),
                        SUM(CASE WHEN a.download_status = 'downloaded' THEN 1 ELSE 0 END),
                        COALESCE(SUM(a.size_bytes), 0)
                 FROM attachments a {where_att}
                 GROUP BY a.att_type
                 ORDER BY COUNT(*) DESC"
            );
            let mut att_stmt = conn.prepare(&att_sql)?;
            let att_rows = att_stmt.query_map(rusqlite::params_from_iter(bind.clone()), |r| {
                Ok(AttachmentBreakdown {
                    att_type: r.get(0)?,
                    count: r.get(1)?,
                    downloaded_count: r.get(2)?,
                    total_bytes: r.get(3)?,
                })
            })?;
            let mut attachment_breakdown = Vec::new();
            let mut total_attachments = 0i64;
            let mut total_size_bytes = 0i64;
            for row in att_rows {
                let b = row?;
                total_attachments += b.count;
                total_size_bytes += b.total_bytes;
                attachment_breakdown.push(b);
            }

            let voice_sql = format!(
                "SELECT COUNT(*),
                        SUM(CASE WHEN a.transcript IS NOT NULL AND length(trim(a.transcript)) > 0 THEN 1 ELSE 0 END),
                        COALESCE(SUM(a.duration_sec), 0)
                 FROM attachments a
                 WHERE a.att_type = 'audio_message' {}",
                if peer_id.is_some() { "AND a.peer_id = ?1" } else { "" }
            );
            let (v_total, v_transcribed, v_dur): (i64, Option<i64>, i64) = conn.query_row(
                &voice_sql,
                rusqlite::params_from_iter(bind.clone()),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            let voice_stats = VoiceStats {
                total_count: v_total,
                transcribed_count: v_transcribed.unwrap_or(0),
                total_duration_sec: v_dur,
                avg_duration_sec: if v_total > 0 {
                    v_dur as f64 / v_total as f64
                } else {
                    0.0
                },
            };

            let part_sql = format!(
                "SELECT m.from_id,
                        COALESCE(NULLIF(TRIM(u.first_name || ' ' || u.last_name), ''), 'id' || m.from_id),
                        COUNT(DISTINCT m.id),
                        COUNT(CASE WHEN a.att_type = 'audio_message' THEN 1 END),
                        COUNT(a.id)
                 FROM messages m
                 LEFT JOIN users u ON u.id = m.from_id
                 LEFT JOIN attachments a ON a.message_id = m.id
                 {where_msg}
                 GROUP BY m.from_id
                 ORDER BY COUNT(DISTINCT m.id) DESC
                 LIMIT 15"
            );
            let mut part_stmt = conn.prepare(&part_sql)?;
            let part_rows = part_stmt.query_map(rusqlite::params_from_iter(bind.clone()), |r| {
                Ok(ParticipantStat {
                    from_id: r.get(0)?,
                    name: r.get(1)?,
                    message_count: r.get(2)?,
                    voice_count: r.get(3)?,
                    attachment_count: r.get(4)?,
                })
            })?;
            let mut participants = Vec::new();
            for row in part_rows {
                participants.push(row?);
            }

            // Timeline, 7x24 heatmap, and top keywords computed in a single streaming pass
            let msg_scan_sql = format!("SELECT m.date, m.body FROM messages m {where_msg}");
            let mut msg_stmt = conn.prepare(&msg_scan_sql)?;
            let mut months: BTreeMap<String, i64> = BTreeMap::new();
            let mut heat: [[i64; 24]; 7] = [[0; 24]; 7];
            let mut word_counts: HashMap<String, i64> = HashMap::new();

            let msg_rows = msg_stmt.query_map(rusqlite::params_from_iter(bind.clone()), |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in msg_rows {
                let (ts, body) = row?;
                if let Some(dt) = DateTime::<Utc>::from_timestamp(ts, 0) {
                    let month_key = dt.format("%Y-%m").to_string();
                    *months.entry(month_key).or_insert(0) += 1;
                    let wd = dt.weekday().num_days_from_monday() as usize;
                    let hr = dt.hour() as usize;
                    if wd < 7 && hr < 24 {
                        heat[wd][hr] += 1;
                    }
                }
                count_words(&body, &stopwords, &mut word_counts);
            }

            // Include voice transcripts in keyword frequency as well
            let tr_sql = format!(
                "SELECT a.transcript FROM attachments a
                 WHERE a.att_type = 'audio_message'
                   AND a.transcript IS NOT NULL {}",
                if peer_id.is_some() { "AND a.peer_id = ?1" } else { "" }
            );
            let mut tr_stmt = conn.prepare(&tr_sql)?;
            let tr_rows = tr_stmt.query_map(rusqlite::params_from_iter(bind), |r| r.get::<_, String>(0))?;
            for row in tr_rows {
                count_words(&row?, &stopwords, &mut word_counts);
            }

            let timeline: Vec<TimelinePoint> = months
                .into_iter()
                .map(|(month, count)| TimelinePoint { month, count })
                .collect();

            let mut heatmap = Vec::with_capacity(7 * 24);
            for (wd, row) in heat.iter().enumerate() {
                for (hr, &count) in row.iter().enumerate() {
                    heatmap.push(HeatmapCell {
                        weekday: wd as u32,
                        hour: hr as u32,
                        count,
                    });
                }
            }

            let mut kw_vec: Vec<KeywordStat> = word_counts
                .into_iter()
                .map(|(word, count)| KeywordStat { word, count })
                .collect();
            kw_vec.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.word.cmp(&b.word)));
            kw_vec.truncate(20);

            Ok(DialogAnalyticsDto {
                peer_id,
                total_messages,
                total_attachments,
                total_size_bytes,
                first_date,
                last_date,
                timeline,
                heatmap,
                participants,
                attachment_breakdown,
                voice_stats,
                top_keywords: kw_vec,
            })
        })
    }
}

fn count_words(text: &str, stopwords: &HashSet<&'static str>, out: &mut HashMap<String, i64>) {
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_alphabetic() {
            for lc in ch.to_lowercase() {
                current.push(lc);
            }
        } else if !current.is_empty() {
            if current.chars().count() >= 3 && !stopwords.contains(current.as_str()) {
                *out.entry(std::mem::take(&mut current)).or_insert(0) += 1;
            } else {
                current.clear();
            }
        }
    }
    if current.chars().count() >= 3 && !stopwords.contains(current.as_str()) {
        *out.entry(current).or_insert(0) += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::queries::{AttachmentInput, MessageInput, PeerRecord};

    #[test]
    fn computes_analytics_and_voice_coverage() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_peer(&PeerRecord {
            peer_id: 1,
            peer_type: "user".into(),
            title: "Bob".into(),
            photo_url: None,
            last_synced_at: None,
            message_count: 0,
            updated_at: 1_700_000_000,
        })
        .unwrap();
        db.upsert_messages_batch(&[
            MessageInput {
                peer_id: 1,
                vk_message_id: 1,
                cmid: None,
                from_id: 1,
                date: 1_700_000_000,
                body: "Поездка архив архив".into(),
                reply_to_vk_id: None,
                fwd_json: None,
                is_outgoing: false,
                source: "api".into(),
                attachments: vec![],
            },
            MessageInput {
                peer_id: 1,
                vk_message_id: 2,
                cmid: None,
                from_id: 2,
                date: 1_700_003_600,
                body: "".into(),
                reply_to_vk_id: None,
                fwd_json: None,
                is_outgoing: true,
                source: "api".into(),
                attachments: vec![AttachmentInput {
                    att_type: "audio_message".into(),
                    vk_owner_id: Some(2),
                    vk_media_id: Some(10),
                    vk_access_key: None,
                    date: Some(1_700_003_600),
                    title: None,
                    ext: Some("ogg".into()),
                    mime_type: None,
                    url: None,
                    width: None,
                    height: None,
                    duration_sec: Some(20),
                    waveform_json: None,
                    transcript: Some("архив готов".into()),
                    transcript_state: Some("done".into()),
                    metadata_json: None,
                    download_status: "downloaded".into(),
                }],
            },
        ])
        .unwrap();

        let stats = db.get_analytics(Some(1)).unwrap();
        assert_eq!(stats.total_messages, 2);
        assert_eq!(stats.voice_stats.total_count, 1);
        assert_eq!(stats.voice_stats.transcribed_count, 1);
        assert_eq!(stats.voice_stats.total_duration_sec, 20);
        assert_eq!(stats.top_keywords[0].word, "архив");
        assert_eq!(stats.top_keywords[0].count, 3);
    }
}

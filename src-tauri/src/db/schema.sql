PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;

CREATE TABLE IF NOT EXISTS peers (
    peer_id INTEGER PRIMARY KEY,
    peer_type TEXT NOT NULL,
    title TEXT NOT NULL,
    photo_url TEXT,
    last_synced_at INTEGER,
    message_count INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY,
    first_name TEXT NOT NULL,
    last_name TEXT NOT NULL,
    screen_name TEXT,
    photo_url TEXT,
    is_group INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    peer_id INTEGER NOT NULL,
    vk_message_id INTEGER NOT NULL,
    cmid INTEGER,
    from_id INTEGER NOT NULL,
    date INTEGER NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    reply_to_vk_id INTEGER,
    fwd_json TEXT,
    is_outgoing INTEGER NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT 'api',
    UNIQUE(peer_id, vk_message_id)
);

CREATE INDEX IF NOT EXISTS idx_messages_peer_date
    ON messages(peer_id, date DESC, vk_message_id DESC);

CREATE INDEX IF NOT EXISTS idx_messages_from
    ON messages(peer_id, from_id);

CREATE TABLE IF NOT EXISTS attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    peer_id INTEGER NOT NULL,
    att_key TEXT NOT NULL,
    att_type TEXT NOT NULL,
    vk_owner_id INTEGER,
    vk_media_id INTEGER,
    vk_access_key TEXT,
    date INTEGER,
    title TEXT,
    ext TEXT,
    mime_type TEXT,
    url TEXT,
    local_path TEXT,
    preview_local_path TEXT,
    sha256 TEXT,
    size_bytes INTEGER,
    width INTEGER,
    height INTEGER,
    duration_sec INTEGER,
    waveform_json TEXT,
    transcript TEXT,
    transcript_state TEXT,
    metadata_json TEXT,
    download_status TEXT NOT NULL DEFAULT 'pending',
    error_message TEXT,
    UNIQUE(message_id, att_key)
);

CREATE INDEX IF NOT EXISTS idx_attachments_msg
    ON attachments(message_id);

CREATE INDEX IF NOT EXISTS idx_attachments_peer_type
    ON attachments(peer_id, att_type, download_status);

CREATE INDEX IF NOT EXISTS idx_attachments_sha256
    ON attachments(sha256);

CREATE TABLE IF NOT EXISTS albums (
    owner_id INTEGER NOT NULL,
    album_id INTEGER NOT NULL,
    owner_name TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    size INTEGER NOT NULL DEFAULT 0,
    cover_url TEXT,
    cover_local_path TEXT,
    last_synced_at INTEGER,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (owner_id, album_id)
);

CREATE TABLE IF NOT EXISTS album_photos (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_id INTEGER NOT NULL,
    album_id INTEGER NOT NULL,
    photo_id INTEGER NOT NULL,
    date INTEGER NOT NULL DEFAULT 0,
    text TEXT NOT NULL DEFAULT '',
    width INTEGER,
    height INTEGER,
    url TEXT,
    local_path TEXT,
    sha256 TEXT,
    size_bytes INTEGER,
    download_status TEXT NOT NULL DEFAULT 'pending',
    error_message TEXT,
    UNIQUE(owner_id, album_id, photo_id)
);

CREATE INDEX IF NOT EXISTS idx_album_photos_album
    ON album_photos(owner_id, album_id, date DESC, photo_id DESC);

CREATE INDEX IF NOT EXISTS idx_album_photos_sha256
    ON album_photos(sha256);

CREATE TABLE IF NOT EXISTS sync_checkpoints (
    peer_id INTEGER PRIMARY KEY,
    newest_vk_id INTEGER,
    oldest_vk_id INTEGER,
    fully_backfilled INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    peer_id INTEGER NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    status TEXT NOT NULL,
    messages_synced INTEGER NOT NULL DEFAULT 0,
    files_downloaded INTEGER NOT NULL DEFAULT 0,
    files_skipped INTEGER NOT NULL DEFAULT 0,
    files_failed INTEGER NOT NULL DEFAULT 0,
    error_message TEXT
);

CREATE VIRTUAL TABLE IF NOT EXISTS search_index USING fts5(
    message_id UNINDEXED,
    peer_id UNINDEXED,
    source_kind UNINDEXED,
    content,
    tokenize = 'unicode61 remove_diacritics 1'
);

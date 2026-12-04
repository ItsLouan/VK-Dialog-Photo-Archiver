# Архитектура VK Local Archiver v2.0

## Общая схема

Приложение построено на **Tauri v2** с жёстким разделением между привилегированным **Rust-ядром** (`src-tauri/src/`) и изолированным **React/TypeScript UI** (`src/`).

```text
+-------------------------------------------------------------------+
| Presentation Layer (React 19 + TypeScript + Tailwind v4)          |
| - Views: Sync, Explorer, VoiceHub, Analytics, Import, Settings    |
| - Monochrome UI (Obsidian Dark / Paper Light)                     |
| - Виртуализация списков (@tanstack/react-virtual)                 |
+-------------------------------+-----------------------------------+
                                | Tauri IPC (invoke / events)
                                | + archive:// Range media protocol
+-------------------------------v-----------------------------------+
| Rust Core (src-tauri/src/)                                        |
|  1. auth/       -> Keyring (Credential Manager), PKCE, token mask |
|  2. vk/         -> VK API 5.199, TokenBucketRateLimiter, parser   |
|  3. sync/       -> Producer-Consumer pipeline, atomic .part I/O   |
|  4. importer/   -> Official VK ZIP HTML parser (CP1251/UTF-8)     |
|  5. db/         -> SQLite (WAL + FTS5), checkpoints, analytics    |
|  6. protocol.rs -> Sandboxed archive:// with HTTP 206 Byte Ranges |
+-------------------------------------------------------------------+
```

## Потоки данных

### 1. Синхронизация диалогов (`sync/engine.rs`)
- **Producer** постранично запрашивает `messages.getHistory` (`count=200`, `extended=1`, `v=5.199`) через `TokenBucketRateLimiter` (~3 req/s) с экспоненциальным backoff для HTTP 429/5xx и кодов VK `6`/`10`.
- Каждая страница сразу сохраняется транзакцией в SQLite (`peers`, `users`, `messages`, `attachments`, `search_index`) и обновляет `sync_checkpoints`.
- Задачи на скачивание медиа поступают в ограниченный канал `mpsc::channel(64)` — это исключает протухание подписанных CDN URL и не раздувает RAM.
- `N` воркеров скачивают файлы в `<target>.part` с проверкой `CancellationToken` на каждом чанке, подсчётом SHA-256, восстановлением `mtime` и атомарным `rename`. При паузе воркеры останавливаются **между** файлами, не удерживая открытые сокеты.

### 2. Локальный архив и FTS5 (`db/schema.sql`)
- `archive.db` в режиме `WAL` хранит диалоги, участников, сообщения, вложения (включая `waveform_json` и `transcript` голосовых) и историю чекпоинтов.
- Виртуальная таблица `search_index` (SQLite `FTS5` с токенизатором `unicode61`) индексирует как тексты сообщений (`source_kind = 'message'`), так и расшифровки голосовых (`source_kind = 'transcript'`).

### 3. Потоковое воспроизведение медиа (`protocol.rs`)
- Кастомная схема `archive://` (на Windows — `http://archive.localhost/`) обслуживает файлы строго внутри канонизированного `archive_root`, отклоняя `..` и симлинки.
- Поддержка заголовка `Range: bytes=...` (`206 Partial Content`) обеспечивает перемотку голосовых `.ogg`/`.mp3` и видео прямо в WebView2.

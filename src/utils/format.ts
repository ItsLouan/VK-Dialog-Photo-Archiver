export function formatBytes(bytes: number | null | undefined): string {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, idx);
  return `${val >= 10 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}

export function formatDuration(seconds: number | null | undefined): string {
  if (!seconds || seconds < 0) return "0:00";
  const total = Math.floor(seconds);
  const hrs = Math.floor(total / 3600);
  const mins = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  if (hrs > 0) {
    return `${hrs}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }
  return `${mins}:${String(secs).padStart(2, "0")}`;
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || seconds < 0) return "—";
  const total = Math.floor(seconds);
  const hrs = Math.floor(total / 3600);
  const mins = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  if (hrs > 0) return `${hrs}ч ${mins}м`;
  if (mins > 0) return `${mins}м ${secs}с`;
  return `${secs}с`;
}

export function formatTimestamp(unixSec: number | null | undefined): string {
  if (!unixSec || unixSec <= 0) return "—";
  return new Date(unixSec * 1000).toLocaleString("ru-RU", {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function parseWaveform(json: string | null | undefined): number[] {
  if (!json) return [2, 6, 12, 8, 16, 10, 4, 14, 18, 9, 5, 11, 7, 3, 12, 6];
  try {
    const arr = JSON.parse(json);
    if (Array.isArray(arr) && arr.length > 0) {
      return arr.map((n) => (typeof n === "number" ? Math.max(1, n) : 2));
    }
  } catch {
    // ignore malformed waveform json
  }
  return [2, 6, 12, 8, 16, 10, 4, 14, 18, 9, 5, 11, 7, 3, 12, 6];
}

export function mediaTypeLabel(attType: string): string {
  switch (attType) {
    case "photo":
      return "Фото";
    case "audio_message":
      return "Голосовые";
    case "doc":
      return "Документы";
    case "video":
      return "Видео";
    case "audio":
      return "Аудио";
    case "graffiti":
      return "Граффити";
    case "sticker":
      return "Стикеры";
    case "wall":
      return "Посты";
    case "link":
      return "Ссылки";
    case "poll":
      return "Опросы";
    case "story":
      return "Истории";
    default:
      return attType;
  }
}

export function archiveMediaUrl(relativePath: string | null | undefined): string | null {
  if (!relativePath) return null;
  const clean = relativePath.replace(/\\/g, "/").replace(/^\/+/, "");
  const encoded = clean
    .split("/")
    .map((seg) => encodeURIComponent(seg))
    .join("/");
  // On Windows WebView2, Tauri maps custom schemes to http://<scheme>.localhost/<path>
  if (typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent)) {
    return `http://archive.localhost/${encoded}`;
  }
  return `archive://localhost/${encoded}`;
}

export function peerTypeLabel(peerType: string): string {
  switch (peerType) {
    case "user":
      return "Личный чат";
    case "chat":
      return "Беседа";
    case "group":
      return "Сообщество";
    default:
      return peerType;
  }
}

export function syncStateLabel(state: string): string {
  switch (state) {
    case "idle":
      return "Ожидание";
    case "running":
      return "Идёт загрузка";
    case "paused":
      return "На паузе";
    case "stopping":
      return "Остановка...";
    case "stopped":
      return "Остановлено";
    case "completed":
      return "Завершено";
    case "error":
      return "Ошибка";
    default:
      return state;
  }
}

export function downloadStatusLabel(status: string): string {
  switch (status) {
    case "pending":
      return "В очереди";
    case "downloaded":
      return "Скачано";
    case "failed":
      return "Ошибка";
    case "metadata_only":
      return "Только описание";
    default:
      return status;
  }
}

export function formatError(err: unknown): string {
  if (typeof err === "string") return err;
  if (err && typeof err === "object" && "message" in err) {
    return String((err as { message: unknown }).message);
  }
  return "Неизвестная ошибка";
}

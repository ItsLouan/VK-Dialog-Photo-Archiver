import React, { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FileArchive, Upload } from "lucide-react";
import { api } from "../api/tauri";
import type { ImportProgressEvent, ImportSummary } from "../types/archive";
import { formatError } from "../utils/format";

export const ImportView: React.FC = () => {
  const [importing, setImporting] = useState(false);
  const [progress, setProgress] = useState<ImportProgressEvent | null>(null);
  const [summary, setSummary] = useState<ImportSummary | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    api.onImportProgress((ev) => setProgress(ev)).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const handleSelectZip = async () => {
    setErrorMsg(null);
    setSummary(null);
    try {
      const selected = await openDialog({
        multiple: false,
        filters: [{ name: "VK Archive ZIP", extensions: ["zip"] }],
      });
      if (!selected || typeof selected !== "string") return;

      setImporting(true);
      const res = await api.importVkZip(selected);
      setSummary(res);
    } catch (e) {
      setErrorMsg(formatError(e));
    } finally {
      setImporting(false);
    }
  };

  return (
    <div className="flex-1 overflow-y-auto p-6 max-w-3xl space-y-5">
      <div>
        <h1 className="text-lg font-semibold m-0">Импорт официального архива ВКонтакте (ZIP)</h1>
        <p className="text-xs text-[var(--text-secondary)] m-0 mt-1">
          Безопасная загрузка полной истории переписок без токенов и сторонних сервисов
        </p>
      </div>

      <div className="mono-card p-5 space-y-3 text-xs leading-relaxed text-[var(--text-secondary)]">
        <div className="flex items-center gap-2 text-[var(--text-primary)] font-semibold">
          <FileArchive className="w-4 h-4" />
          <span>Как получить официальный архив данных ВК</span>
        </div>
        <ol className="list-decimal pl-5 space-y-1.5 m-0">
          <li>
            Откройте страницу защиты данных ВКонтакте:{" "}
            <span className="font-mono-num text-[var(--text-primary)]">vk.com/data_protection</span>
          </li>
          <li>Запросите выгрузку раздела «Сообщения» (и других нужных разделов).</li>
          <li>
            Скачайте готовый ZIP-архив (поддерживаются кодировки Windows-1251 и UTF-8) и выберите
            его ниже.
          </li>
        </ol>
        <p className="text-[11px] text-[var(--text-muted)] m-0">
          Импорт выполняется локально с защитой от Zip-Slip; диалоги сразу индексируются в FTS5 для
          поиска и анализатора.
        </p>

        <div className="pt-2">
          <button
            type="button"
            onClick={handleSelectZip}
            disabled={importing}
            className="mono-btn-primary px-4 py-2 text-xs flex items-center gap-2"
          >
            <Upload className="w-3.5 h-3.5" />
            <span>{importing ? "Импорт архива..." : "Выбрать Archive.zip и импортировать"}</span>
          </button>
        </div>
      </div>

      {progress && importing && (
        <div className="mono-card p-4 space-y-2 text-xs">
          <div className="flex justify-between font-mono-num">
            <span className="truncate">{progress.currentFile}</span>
            <span>
              {progress.processedFiles}/{progress.totalFiles}
            </span>
          </div>
          <div className="w-full h-1.5 bg-[var(--bg)] border border-[var(--border)] rounded-full overflow-hidden">
            <div
              className="h-full bg-[var(--accent)]"
              style={{
                width: `${
                  progress.totalFiles > 0
                    ? Math.round((progress.processedFiles / progress.totalFiles) * 100)
                    : 0
                }%`,
              }}
            />
          </div>
        </div>
      )}

      {errorMsg && <div className="mono-card p-4 text-xs">{errorMsg}</div>}

      {summary && (
        <div className="mono-card p-4 space-y-2 text-xs">
          <div className="font-semibold">Импорт завершён</div>
          <div className="font-mono-num text-[var(--text-secondary)]">
            Диалогов: {summary.dialogsImported} · Сообщений: {summary.messagesImported} · Вложений:{" "}
            {summary.attachmentsIndexed}
          </div>
          {summary.warnings.length > 0 && (
            <div className="text-[11px] text-[var(--text-muted)]">
              Предупреждений: {summary.warnings.length}
            </div>
          )}
        </div>
      )}
    </div>
  );
};

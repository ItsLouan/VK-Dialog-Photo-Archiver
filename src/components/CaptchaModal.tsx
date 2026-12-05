import React, { useEffect, useState } from "react";
import type { CaptchaPromptEvent } from "../types/archive";

interface CaptchaModalProps {
  captcha: CaptchaPromptEvent;
  onSubmit: (sid: string, key: string | null) => void;
}

export const CaptchaModal: React.FC<CaptchaModalProps> = ({ captcha, onSubmit }) => {
  const [answer, setAnswer] = useState("");

  useEffect(() => {
    setAnswer("");
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onSubmit(captcha.sid, null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [captcha.sid, onSubmit]);

  const handleConfirm = (e: React.FormEvent) => {
    e.preventDefault();
    onSubmit(captcha.sid, answer.trim() || null);
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Проверка капчи ВКонтакте"
      className="fixed inset-0 z-50 bg-black/80 flex items-center justify-center p-6"
    >
      <form
        onSubmit={handleConfirm}
        className="mono-card w-full max-w-sm p-5 space-y-4"
      >
        <div>
          <h2 className="text-sm font-semibold m-0">VK запросил капчу</h2>
          <p className="text-xs text-[var(--text-secondary)] m-0 mt-1">
            Введите символы с изображения, чтобы продолжить синхронизацию.
          </p>
        </div>

        <div className="mono-elevated p-3 flex items-center justify-center bg-white">
          <img
            src={captcha.img}
            alt="Капча ВКонтакте"
            className="max-h-24 object-contain"
          />
        </div>

        <input
          type="text"
          autoFocus
          value={answer}
          onChange={(e) => setAnswer(e.target.value)}
          placeholder="Введите текст с картинки"
          className="mono-input w-full px-3 py-2 text-xs font-mono-num"
        />

        <div className="flex items-center justify-end gap-2">
          <button
            type="button"
            onClick={() => onSubmit(captcha.sid, null)}
            className="mono-btn-secondary px-3 py-1.5 text-xs"
          >
            Отменить загрузку
          </button>
          <button
            type="submit"
            disabled={!answer.trim()}
            className="mono-btn-primary px-3.5 py-1.5 text-xs"
          >
            Отправить
          </button>
        </div>
      </form>
    </div>
  );
};

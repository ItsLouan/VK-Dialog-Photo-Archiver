import React, { useEffect, useMemo, useRef, useState } from "react";
import { Check, Copy, FileText, Pause, Play, Volume2 } from "lucide-react";
import { archiveMediaUrl, formatDuration, parseWaveform } from "../utils/format";

export interface VoiceTrackMeta {
  attachmentId: number;
  localPath: string | null;
  durationSec: number | null;
  waveformJson: string | null;
  transcript: string | null;
  transcriptState: string | null;
  senderName?: string;
  dateLabel?: string;
}

interface VoicePlayerProps {
  track: VoiceTrackMeta;
  compact?: boolean;
  defaultExpandedTranscript?: boolean;
  onGlobalPlay?: (track: VoiceTrackMeta) => void;
}

const SPEEDS = [1, 1.25, 1.5, 2] as const;

// Ensure only one HTMLAudioElement plays at a time across the app
let activeAudioElement: HTMLAudioElement | null = null;

export const VoicePlayer: React.FC<VoicePlayerProps> = ({
  track,
  compact = false,
  defaultExpandedTranscript = false,
  onGlobalPlay,
}) => {
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const [playing, setPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState<number>(track.durationSec ?? 0);
  const [speedIdx, setSpeedIdx] = useState(0);
  const [showTranscript, setShowTranscript] = useState(defaultExpandedTranscript);
  const [copied, setCopied] = useState(false);
  const [audioErr, setAudioErr] = useState<string | null>(null);

  const mediaUrl = useMemo(() => archiveMediaUrl(track.localPath), [track.localPath]);
  const bars = useMemo(() => {
    const raw = parseWaveform(track.waveformJson);
    const targetCount = 28;
    if (raw.length === targetCount) return raw;
    const sampled: number[] = [];
    for (let i = 0; i < targetCount; i++) {
      const idx = Math.floor((i * raw.length) / targetCount);
      sampled.push(raw[Math.min(idx, raw.length - 1)] ?? 2);
    }
    return sampled;
  }, [track.waveformJson]);

  const maxBar = useMemo(() => Math.max(1, ...bars), [bars]);

  useEffect(() => {
    const el = audioRef.current;
    if (!el) return;
    el.playbackRate = SPEEDS[speedIdx];
  }, [speedIdx]);

  useEffect(() => {
    return () => {
      if (audioRef.current && activeAudioElement === audioRef.current) {
        activeAudioElement.pause();
        activeAudioElement = null;
      }
    };
  }, []);

  const togglePlay = async () => {
    if (!mediaUrl || !audioRef.current) return;
    const el = audioRef.current;
    setAudioErr(null);

    if (playing) {
      el.pause();
      setPlaying(false);
      return;
    }

    if (activeAudioElement && activeAudioElement !== el) {
      activeAudioElement.pause();
    }
    activeAudioElement = el;
    el.playbackRate = SPEEDS[speedIdx];

    try {
      await el.play();
      setPlaying(true);
      onGlobalPlay?.(track);
    } catch {
      setAudioErr("Не удалось воспроизвести файл");
      setPlaying(false);
    }
  };

  const handleSeekBar = (barIdx: number) => {
    const el = audioRef.current;
    if (!el || !duration) return;
    const ratio = (barIdx + 0.5) / bars.length;
    el.currentTime = Math.max(0, Math.min(duration, ratio * duration));
    setCurrentTime(el.currentTime);
  };

  const cycleSpeed = () => {
    setSpeedIdx((prev) => (prev + 1) % SPEEDS.length);
  };

  const copyTranscript = async () => {
    if (!track.transcript) return;
    try {
      await navigator.clipboard.writeText(track.transcript);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // ignore clipboard errors
    }
  };

  const progressRatio = duration > 0 ? Math.min(1, currentTime / duration) : 0;

  return (
    <div className="mono-elevated p-3 space-y-2.5">
      {mediaUrl && (
        <audio
          ref={audioRef}
          src={mediaUrl}
          preload="metadata"
          onTimeUpdate={() => {
            if (audioRef.current) setCurrentTime(audioRef.current.currentTime);
          }}
          onLoadedMetadata={() => {
            if (audioRef.current && Number.isFinite(audioRef.current.duration)) {
              setDuration(audioRef.current.duration);
            }
          }}
          onPause={() => setPlaying(false)}
          onEnded={() => {
            setPlaying(false);
            setCurrentTime(0);
          }}
          onError={() => {
            setPlaying(false);
            setAudioErr("Файл недоступен локально");
          }}
        />
      )}

      <div className="flex items-center gap-3">
        <button
          type="button"
          onClick={togglePlay}
          disabled={!mediaUrl}
          title={mediaUrl ? (playing ? "Пауза" : "Воспроизвести") : "Файл не скачан"}
          className="mono-btn-primary w-8 h-8 flex items-center justify-center shrink-0 rounded-full"
        >
          {playing ? <Pause className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5 ml-0.5" />}
        </button>

        {/* Interactive Monochrome Waveform */}
        <div
          className="flex-1 flex items-center gap-[3px] h-8 cursor-pointer select-none focus:outline-none focus:ring-1 focus:ring-[var(--accent)] rounded-xs"
          role="slider"
          tabIndex={0}
          aria-label="Позиция голосового сообщения"
          aria-valuemin={0}
          aria-valuemax={Math.round(duration)}
          aria-valuenow={Math.round(currentTime)}
          onKeyDown={(e) => {
            const el = audioRef.current;
            if (!el || !duration) return;
            if (e.key === "ArrowRight") {
              el.currentTime = Math.min(duration, el.currentTime + 5);
              setCurrentTime(el.currentTime);
            } else if (e.key === "ArrowLeft") {
              el.currentTime = Math.max(0, el.currentTime - 5);
              setCurrentTime(el.currentTime);
            }
          }}
        >
          {bars.map((val, idx) => {
            const pct = Math.max(18, Math.round((val / maxBar) * 100));
            const active = (idx + 1) / bars.length <= progressRatio;
            return (
              <div
                key={idx}
                onClick={() => handleSeekBar(idx)}
                className="flex-1 h-full flex items-center"
              >
                <div
                  style={{
                    height: `${pct}%`,
                    backgroundColor: active ? "var(--accent)" : "var(--border-strong)",
                  }}
                  className="w-full rounded-xs transition-colors duration-100"
                />
              </div>
            );
          })}
        </div>

        <span className="font-mono-num text-xs text-[var(--text-secondary)] shrink-0">
          {formatDuration(playing || currentTime > 0 ? currentTime : duration)}
        </span>

        <button
          type="button"
          onClick={cycleSpeed}
          className="mono-btn-secondary font-mono-num text-[11px] px-2 py-1 shrink-0"
          title="Скорость воспроизведения"
        >
          {SPEEDS[speedIdx]}x
        </button>

        {track.transcript && !compact && (
          <button
            type="button"
            onClick={() => setShowTranscript((v) => !v)}
            className="mono-btn-secondary text-xs px-2 py-1 flex items-center gap-1 shrink-0"
            title="Показать / скрыть расшифровку"
          >
            <FileText className="w-3.5 h-3.5" />
            <span>Текст</span>
          </button>
        )}
      </div>

      {!mediaUrl && (
        <div className="flex items-center gap-1.5 text-[11px] text-[var(--text-muted)]">
          <Volume2 className="w-3.5 h-3.5" />
          <span>Аудиофайл не скачан локально</span>
        </div>
      )}

      {audioErr && (
        <div className="text-[11px] text-[var(--text-secondary)]">{audioErr}</div>
      )}

      {(showTranscript || compact) && track.transcript && (
        <div className="border-t border-[var(--border)] pt-2 flex items-start justify-between gap-2">
          <p className="text-xs leading-relaxed text-[var(--text-secondary)] m-0">
            {track.transcript}
          </p>
          <button
            type="button"
            onClick={copyTranscript}
            className="mono-btn-secondary p-1.5 shrink-0"
            title="Копировать расшифровку"
          >
            {copied ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
          </button>
        </div>
      )}
    </div>
  );
};

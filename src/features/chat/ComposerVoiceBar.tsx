import { AlertCircle, ArrowUp, Check, Download, Loader2, Square, X } from "lucide-react";
import { type MutableRefObject, memo, useEffect, useState } from "react";
import type { VoiceDownloadProgressEvent_Serialize } from "../../bindings/tauri";
import {
  type ComposerVoiceState,
  formatVoiceDuration,
  type VoiceInlineError,
} from "./useComposerVoice";
import { VoiceWaveformMeter } from "./VoiceWaveformMeter";

interface VoiceElapsedTimerProps {
  elapsedMsRef: MutableRefObject<number>;
  startedAtLocalMsRef: MutableRefObject<number>;
  nearLimit: boolean;
}

const VoiceElapsedTimer = memo(function VoiceElapsedTimer({
  elapsedMsRef,
  startedAtLocalMsRef,
  nearLimit,
}: VoiceElapsedTimerProps) {
  const [displayMs, setDisplayMs] = useState(() => elapsedMsRef.current);

  useEffect(() => {
    const sync = () => {
      const fromLevels = elapsedMsRef.current;
      const fromClock = Math.max(0, Date.now() - startedAtLocalMsRef.current);
      setDisplayMs(fromLevels > 0 ? fromLevels : fromClock);
    };
    sync();
    const timer = window.setInterval(sync, 200);
    return () => window.clearInterval(timer);
  }, [elapsedMsRef, startedAtLocalMsRef]);

  return (
    <span
      data-testid="voice-elapsed-timer"
      className={`shrink-0 font-mono text-[11.5px] font-medium tabular-nums ${
        nearLimit ? "text-[var(--ds-warning-text)]" : "text-[var(--ds-text-primary)]"
      }`}
    >
      {formatVoiceDuration(displayMs)}
    </span>
  );
});

export interface ComposerVoiceBarProps {
  voiceState: Exclude<ComposerVoiceState, { phase: "idle" }>;
  levelsRef: MutableRefObject<Float32Array>;
  elapsedMsRef: MutableRefObject<number>;
  startedAtLocalMsRef: MutableRefObject<number>;
  autoSend: boolean;
  turnActive: boolean;
  onFinish: (forceInsertOnly?: boolean) => void;
  onCancel: () => void;
  onCancelTurn: () => void;
}

export const ComposerVoiceBar = memo(function ComposerVoiceBar({
  voiceState,
  levelsRef,
  elapsedMsRef,
  startedAtLocalMsRef,
  autoSend,
  turnActive,
  onFinish,
  onCancel,
  onCancelTurn,
}: ComposerVoiceBarProps) {
  const willAutoSend = autoSend && !turnActive;

  return (
    <div
      data-testid="composer-voice-bar"
      data-voice-phase={voiceState.phase}
      className="flex min-h-7 w-full items-center justify-between gap-2"
    >
      {voiceState.phase === "starting" && (
        <div className="flex min-w-0 flex-1 items-center gap-2 pl-1">
          <Loader2
            className="h-3.5 w-3.5 shrink-0 animate-spin text-[var(--ds-text-muted)]"
            strokeWidth={1.75}
          />
          <span className="truncate text-xs text-[var(--ds-text-secondary)]">
            Starting microphone...
          </span>
        </div>
      )}

      {voiceState.phase === "recording" && (
        <div className="flex min-w-0 flex-1 items-center gap-2.5 pl-1">
          <span
            aria-hidden="true"
            className="h-2 w-2 shrink-0 animate-pulse rounded-full bg-[var(--ds-status-red)] motion-reduce:animate-none"
          />
          <VoiceElapsedTimer
            elapsedMsRef={elapsedMsRef}
            startedAtLocalMsRef={startedAtLocalMsRef}
            nearLimit={voiceState.nearLimit}
          />
          <VoiceWaveformMeter levelsRef={levelsRef} active />
          {voiceState.silentWarning && (
            <span
              data-testid="voice-silent-warning"
              className="truncate text-[11px] text-[var(--ds-text-muted)]"
            >
              No audio detected
            </span>
          )}
        </div>
      )}

      {voiceState.phase === "transcribing" && (
        <div className="flex min-w-0 flex-1 items-center gap-2 pl-1">
          <Loader2
            className="h-3.5 w-3.5 shrink-0 animate-spin text-[var(--ds-text-secondary)]"
            strokeWidth={1.75}
          />
          <span className="shrink-0 text-xs font-medium text-[var(--ds-text-primary)]">
            Transcribing...
          </span>
          <span className="truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
            {voiceState.routeLabel}
          </span>
        </div>
      )}

      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          data-testid="voice-cancel-btn"
          aria-label={
            voiceState.phase === "transcribing" ? "Cancel transcription" : "Cancel voice recording"
          }
          title="Cancel (Esc)"
          onClick={onCancel}
          className="ds-focus-ring inline-flex h-7 items-center gap-1 rounded-[6px] px-2 text-xs text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <span>Cancel</span>
          <kbd className="hidden rounded-[4px] bg-[var(--ds-bg-recessed)] px-1 py-0.5 font-mono text-[9.5px] text-[var(--ds-text-muted)] sm:inline">
            Esc
          </kbd>
        </button>

        {voiceState.phase === "recording" && (
          <button
            type="button"
            data-testid="voice-finish-btn"
            aria-label={willAutoSend ? "Stop recording and send" : "Finish recording"}
            title={willAutoSend ? "Stop & send (Enter · Shift+Enter to insert)" : "Done (Enter)"}
            onClick={() => onFinish(false)}
            className="ds-focus-ring inline-flex h-7 items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-inverted)] px-2.5 text-xs font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
          >
            {willAutoSend ? (
              <>
                <ArrowUp className="h-3.5 w-3.5" strokeWidth={2} />
                <span>Send</span>
              </>
            ) : (
              <>
                <Check className="h-3.5 w-3.5" strokeWidth={2} />
                <span>Done</span>
              </>
            )}
          </button>
        )}

        {turnActive && (
          <button
            type="button"
            data-testid="chat-stop-btn"
            aria-label="Stop generating"
            title="Stop generating"
            onClick={onCancelTurn}
            className="ds-border ds-focus-ring inline-flex h-7 items-center gap-1.5 rounded-[6px] bg-[var(--ds-danger-bg)] px-2.5 text-xs font-medium text-[var(--ds-danger-text)] transition-colors hover:bg-[var(--ds-danger-bg-hover)]"
          >
            <Square className="h-3 w-3 fill-current" strokeWidth={1.5} />
            <span>Stop</span>
          </button>
        )}
      </div>
    </div>
  );
});

export interface ComposerVoiceErrorBarProps {
  error: VoiceInlineError | null;
  starterDownloading: boolean;
  starterDownloadProgress: VoiceDownloadProgressEvent_Serialize | null;
  onDownloadStarter: () => void;
  onCancelDownload: () => void;
  onOpenSettings: () => void;
  onDismiss: () => void;
}

export const ComposerVoiceErrorBar = memo(function ComposerVoiceErrorBar({
  error,
  starterDownloading,
  starterDownloadProgress,
  onDownloadStarter,
  onCancelDownload,
  onOpenSettings,
  onDismiss,
}: ComposerVoiceErrorBarProps) {
  const showDownloadStrip = starterDownloading || error?.code === "model-not-installed";

  if (!showDownloadStrip && !error) {
    return null;
  }

  const downloadPercent =
    starterDownloadProgress?.stage === "downloading"
      ? (starterDownloadProgress.percent ?? 0)
      : starterDownloadProgress?.stage === "verifying"
        ? 100
        : 0;

  if (showDownloadStrip) {
    return (
      <div
        data-testid="voice-inline-error"
        data-error-code="model-not-installed"
        className="flex flex-col gap-1.5 rounded-t-[11px] border-b border-[var(--ds-border-color)] bg-[var(--ds-bg-recessed)] px-3.5 py-2 text-[11.5px]"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex min-w-0 items-center gap-2 text-[var(--ds-text-primary)]">
            {starterDownloading ? (
              <Loader2
                className="h-3.5 w-3.5 shrink-0 animate-spin text-[var(--ds-text-secondary)]"
                strokeWidth={1.75}
              />
            ) : (
              <Download
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
                strokeWidth={1.6}
              />
            )}
            <span className="truncate">
              {starterDownloading
                ? starterDownloadProgress?.stage === "verifying"
                  ? "Verifying Whisper Tiny (Q8)..."
                  : `Downloading Whisper Tiny (Q8)... ${downloadPercent}%`
                : "Local Whisper model not downloaded yet"}
            </span>
          </div>

          <div className="flex shrink-0 items-center gap-2">
            {starterDownloading ? (
              <button
                type="button"
                data-testid="voice-download-cancel-btn"
                onClick={onCancelDownload}
                className="ds-focus-ring rounded-[6px] px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                Cancel
              </button>
            ) : (
              <button
                type="button"
                data-testid="voice-download-starter-btn"
                onClick={onDownloadStarter}
                className="ds-focus-ring inline-flex h-6 items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-inverted)] px-2.5 text-[11px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
              >
                <Download className="h-3 w-3" strokeWidth={1.75} />
                <span>Download Whisper Tiny (44 MB)</span>
              </button>
            )}

            <button
              type="button"
              data-testid="voice-open-settings-btn"
              onClick={onOpenSettings}
              className="ds-focus-ring rounded-[6px] px-1.5 py-0.5 text-[11px] text-[var(--ds-text-secondary)] underline-offset-2 transition-colors hover:text-[var(--ds-text-primary)] hover:underline"
            >
              Open Voice Settings
            </button>

            {!starterDownloading && (
              <button
                type="button"
                data-testid="voice-error-dismiss-btn"
                aria-label="Dismiss voice error"
                onClick={onDismiss}
                className="ds-focus-ring rounded-[6px] p-0.5 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.6} />
              </button>
            )}
          </div>
        </div>

        {starterDownloading && (
          <div
            role="progressbar"
            aria-valuenow={downloadPercent}
            aria-valuemin={0}
            aria-valuemax={100}
            data-testid="voice-inline-download-progress"
            className="h-1 w-full overflow-hidden rounded-full bg-[var(--ds-bg-active)]"
          >
            <div
              className="h-full bg-[var(--ds-text-primary)] transition-[width] duration-150"
              style={{ width: `${Math.max(4, Math.min(100, downloadPercent))}%` }}
            />
          </div>
        )}
      </div>
    );
  }

  return (
    <div
      role="alert"
      data-testid="voice-inline-error"
      data-error-code={error?.code}
      className="flex flex-wrap items-center justify-between gap-2 rounded-t-[11px] border-b border-[var(--ds-border-color)] bg-[var(--ds-danger-bg)] px-3.5 py-1.5 text-[11.5px] text-[var(--ds-danger-text)]"
    >
      <div className="flex min-w-0 flex-1 items-center gap-2">
        <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.6} />
        <span className="truncate">{error?.message}</span>
      </div>

      <div className="flex shrink-0 items-center gap-2">
        <button
          type="button"
          data-testid="voice-open-settings-btn"
          onClick={onOpenSettings}
          className="ds-focus-ring rounded-[6px] px-1.5 py-0.5 text-[11px] font-medium underline-offset-2 hover:underline"
        >
          Open Voice Settings
        </button>
        <button
          type="button"
          data-testid="voice-error-dismiss-btn"
          aria-label="Dismiss voice error"
          onClick={onDismiss}
          className="ds-focus-ring rounded-[6px] p-0.5 opacity-80 transition-opacity hover:opacity-100"
        >
          <X className="h-3.5 w-3.5" strokeWidth={1.6} />
        </button>
      </div>
    </div>
  );
});

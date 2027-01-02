import { type MutableRefObject, useCallback, useEffect, useRef, useState } from "react";
import type {
  VoiceConfigView_Serialize,
  VoiceDownloadProgressEvent_Serialize,
  VoiceErrorCode,
  VoiceTranscriptionResult_Serialize,
} from "../../bindings/tauri";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

export const VOICE_WAVEFORM_BARS = 28;
export const VOICE_HOLD_THRESHOLD_MS = 400;
export const VOICE_SILENCE_WARNING_DELAY_MS = 2500;
export const VOICE_SILENCE_PEAK_THRESHOLD = 0.008;

export interface VoiceTextRange {
  start: number;
  end: number;
}

export interface VoiceInlineError {
  code: VoiceErrorCode;
  message: string;
}

export type ComposerVoiceState =
  | { phase: "idle"; error: VoiceInlineError | null }
  | {
      phase: "starting";
      targetScopeKey: string;
      insertRange: VoiceTextRange;
      startedViaHoldAtMs: number | null;
    }
  | {
      phase: "recording";
      recordingId: string;
      deviceName: string;
      targetScopeKey: string;
      insertRange: VoiceTextRange;
      startedViaHoldAtMs: number | null;
      silentWarning: boolean;
      nearLimit: boolean;
    }
  | {
      phase: "transcribing";
      recordingId: string;
      routeLabel: string;
      targetScopeKey: string;
      insertRange: VoiceTextRange;
      forceInsertOnly: boolean;
    };

export function isMacPlatform(): boolean {
  if (typeof navigator === "undefined") return false;
  const platform = navigator.platform || navigator.userAgent || "";
  return /mac|iphone|ipad|ipod/i.test(platform);
}

export function voiceShortcutLabel(): string {
  return isMacPlatform() ? "⌘⇧M" : "Ctrl+Shift+M";
}

export function formatVoiceDuration(elapsedMs: number): string {
  const totalSeconds = Math.max(0, Math.floor(elapsedMs / 1000));
  const mins = Math.floor(totalSeconds / 60);
  const secs = totalSeconds % 60;
  return `${mins}:${secs.toString().padStart(2, "0")}`;
}

export function spliceTranscriptAtRange(
  currentText: string,
  range: VoiceTextRange,
  transcript: string,
): { nextText: string; caretPos: number } {
  const clean = transcript.trim();
  const clampedStart = Math.max(0, Math.min(range.start, currentText.length));
  const clampedEnd = Math.max(clampedStart, Math.min(range.end, currentText.length));
  if (clean.length === 0) {
    return { nextText: currentText, caretPos: clampedEnd };
  }

  const before = currentText.slice(0, clampedStart);
  const after = currentText.slice(clampedEnd);
  const needsLeadingSpace = before.length > 0 && !/\s$/.test(before);
  const needsTrailingSpace = after.length > 0 && !/^\s/.test(after) && !/^[.,!?;:)\]}]/.test(after);
  const leading = needsLeadingSpace ? " " : "";
  const trailing = needsTrailingSpace ? " " : "";
  const nextText = `${before}${leading}${clean}${trailing}${after}`;
  const caretPos = before.length + leading.length + clean.length;
  return { nextText, caretPos };
}

export function classifyVoiceError(
  err: unknown,
  voiceConfig: VoiceConfigView_Serialize | null,
  eventError?: VoiceInlineError | null,
): VoiceInlineError {
  if (eventError) {
    return eventError;
  }
  const message = formatError(err);
  if (/cancelled|canceled/i.test(message)) {
    return { code: "cancelled", message };
  }
  if (
    /not installed|not downloaded/i.test(message) ||
    (voiceConfig?.config.provider === "local-whisper" && voiceConfig.readiness.needsModelDownload)
  ) {
    return { code: "model-not-installed", message };
  }
  if (/api key|not an api key|credential/i.test(message) || voiceConfig?.readiness.needsApiKey) {
    return { code: "missing-api-key", message };
  }
  if (/base url|endpoint/i.test(message) || voiceConfig?.readiness.needsEndpoint) {
    return { code: "invalid-endpoint", message };
  }
  if (/permission|denied|access/i.test(message)) {
    return { code: "permission-denied", message };
  }
  if (/no audio input|no input device|no microphone/i.test(message)) {
    return { code: "no-input-device", message };
  }
  if (/disconnected/i.test(message)) {
    return { code: "device-disconnected", message };
  }
  return { code: "internal", message };
}

export interface UseComposerVoiceOptions {
  scopeKey: string;
  turnActive: boolean;
  draftRef: MutableRefObject<string>;
  textareaRef: MutableRefObject<HTMLTextAreaElement | null>;
  onInsertText: (nextText: string, caretPos: number) => void;
  onAutoSend: (nextText: string) => Promise<boolean>;
  onShowNotice: (message: string, durationMs: number) => void;
}

export interface UseComposerVoiceResult {
  voiceState: ComposerVoiceState;
  voiceEnabled: boolean;
  autoSend: boolean;
  shortcutLabel: string;
  levelsRef: MutableRefObject<Float32Array>;
  elapsedMsRef: MutableRefObject<number>;
  startedAtLocalMsRef: MutableRefObject<number>;
  starterDownloading: boolean;
  starterDownloadProgress: VoiceDownloadProgressEvent_Serialize | null;
  startRecording: () => Promise<void>;
  finishRecording: (forceInsertOnly?: boolean) => Promise<void>;
  cancelRecording: () => Promise<void>;
  dismissError: () => void;
  downloadStarterModel: () => Promise<void>;
  cancelStarterDownload: () => Promise<void>;
  openVoiceSettings: () => void;
}

export function useComposerVoice({
  scopeKey,
  turnActive,
  draftRef,
  textareaRef,
  onInsertText,
  onAutoSend,
  onShowNotice,
}: UseComposerVoiceOptions): UseComposerVoiceResult {
  const runtimeMode = useAppSelector((s) => s.runtime);
  const voiceConfig = useAppSelector((s) => s.voiceConfig);
  const voiceDownloadProgress = useAppSelector((s) => s.voiceDownloadProgress);
  const loadVoiceConfig = useAppSelector((s) => s.loadVoiceConfig);
  const saveVoiceConfig = useAppSelector((s) => s.saveVoiceConfig);
  const startVoiceRecordingAction = useAppSelector((s) => s.startVoiceRecording);
  const stopVoiceRecordingAction = useAppSelector((s) => s.stopVoiceRecording);
  const cancelVoiceRecordingAction = useAppSelector((s) => s.cancelVoiceRecording);
  const transcribeRemoteAudioAction = useAppSelector((s) => s.transcribeRemoteAudio);
  const downloadVoiceModelAction = useAppSelector((s) => s.downloadVoiceModel);
  const cancelVoiceDownloadAction = useAppSelector((s) => s.cancelVoiceDownload);
  const handleVoiceDownloadProgress = useAppSelector((s) => s.handleVoiceDownloadProgress);
  const subscribeVoiceSessionEvents = useAppSelector((s) => s.subscribeVoiceSessionEvents);
  const subscribeVoiceDownloadProgress = useAppSelector((s) => s.subscribeVoiceDownloadProgress);
  const openSettings = useAppSelector((s) => s.openSettings);
  const anyModalOpen = useAppSelector(
    (s) =>
      s.settingsOpen ||
      s.commandPaletteOpen ||
      s.newProjectModalOpen ||
      s.newAgentModalOpen ||
      s.reflexesOpen ||
      s.arenaOpen ||
      s.persistentOpen ||
      s.swarmOpen ||
      s.evolveModalOpen,
  );

  const [voiceState, setVoiceState] = useState<ComposerVoiceState>({
    phase: "idle",
    error: null,
  });
  const [starterDownloading, setStarterDownloading] = useState(false);

  const stateRef = useRef<ComposerVoiceState>(voiceState);
  stateRef.current = voiceState;

  const scopeKeyRef = useRef(scopeKey);
  scopeKeyRef.current = scopeKey;

  const turnActiveRef = useRef(turnActive);
  turnActiveRef.current = turnActive;

  const voiceConfigRef = useRef(voiceConfig);
  voiceConfigRef.current = voiceConfig;

  const anyModalOpenRef = useRef(anyModalOpen);
  anyModalOpenRef.current = anyModalOpen;

  const onInsertTextRef = useRef(onInsertText);
  onInsertTextRef.current = onInsertText;

  const onAutoSendRef = useRef(onAutoSend);
  onAutoSendRef.current = onAutoSend;

  const onShowNoticeRef = useRef(onShowNotice);
  onShowNoticeRef.current = onShowNotice;

  const levelsRef = useRef<Float32Array>(new Float32Array(VOICE_WAVEFORM_BARS));
  const elapsedMsRef = useRef<number>(0);
  const startedAtLocalMsRef = useRef<number>(0);
  const maxPeakRef = useRef<number>(0);

  const cancelledDuringStartRef = useRef(false);
  const holdClearedDuringStartRef = useRef(false);
  const pendingFinishAfterStartRef = useRef(false);
  const inFlightCommandRef = useRef(false);
  const lastEventErrorRef = useRef<VoiceInlineError | null>(null);
  const handledRecordingIdsRef = useRef<Set<string>>(new Set());
  const pendingTranscriptByScopeRef = useRef<Map<string, string>>(new Map());
  const prevScopeKeyRef = useRef(scopeKey);
  const remoteRecorderRef = useRef<MediaRecorder | null>(null);
  const remoteStreamRef = useRef<MediaStream | null>(null);
  const remoteChunksRef = useRef<Blob[]>([]);
  const remoteMimeRef = useRef<string>("audio/webm");

  const voiceEnabled = voiceConfig?.config.enabled ?? true;
  const shortcutEnabled = voiceConfig?.config.shortcutEnabled ?? true;
  const autoSend = voiceConfig?.config.autoSend ?? false;

  useEffect(() => {
    if (!voiceConfig) {
      void loadVoiceConfig().catch(() => {});
    }
  }, [loadVoiceConfig, voiceConfig]);

  const updateState = useCallback(
    (next: ComposerVoiceState | ((prev: ComposerVoiceState) => ComposerVoiceState)) => {
      const resolved = typeof next === "function" ? next(stateRef.current) : next;
      stateRef.current = resolved;
      setVoiceState(resolved);
    },
    [],
  );

  const applyTranscriptionResult = useCallback(
    async (
      result: VoiceTranscriptionResult_Serialize,
      meta: {
        targetScopeKey: string;
        insertRange: VoiceTextRange;
        forceInsertOnly: boolean;
      },
    ) => {
      handledRecordingIdsRef.current.add(result.recordingId);
      updateState({ phase: "idle", error: null });

      const trimmed = result.text.trim();
      if (result.wasSilence || trimmed.length === 0) {
        onShowNoticeRef.current("No speech detected", 2400);
        textareaRef.current?.focus();
        return;
      }

      if (scopeKeyRef.current !== meta.targetScopeKey) {
        pendingTranscriptByScopeRef.current.set(meta.targetScopeKey, trimmed);
        onShowNoticeRef.current("Voice transcript saved for previous session", 2600);
        return;
      }

      const { nextText, caretPos } = spliceTranscriptAtRange(
        draftRef.current,
        meta.insertRange,
        trimmed,
      );

      if (result.salvagedDisconnect) {
        onShowNoticeRef.current("Microphone disconnected — transcribed captured speech", 3000);
      }

      const shouldAutoSend =
        Boolean(voiceConfigRef.current?.config.autoSend) && !meta.forceInsertOnly;

      if (shouldAutoSend && !turnActiveRef.current) {
        const sent = await onAutoSendRef.current(nextText);
        if (sent) {
          return;
        }
      }

      onInsertTextRef.current(nextText, caretPos);
      if (shouldAutoSend && turnActiveRef.current) {
        onShowNoticeRef.current("Inserted into draft while response is running", 2600);
      }
    },
    [draftRef, textareaRef, updateState],
  );

  const finishRecording = useCallback(
    async (forceInsertOnly = false) => {
      const current = stateRef.current;
      if (current.phase === "starting") {
        pendingFinishAfterStartRef.current = true;
        return;
      }
      if (current.phase !== "recording") {
        return;
      }

      const meta = {
        recordingId: current.recordingId,
        targetScopeKey: current.targetScopeKey,
        insertRange: current.insertRange,
        forceInsertOnly,
      };
      const routeLabel = voiceConfigRef.current?.readiness.routeLabel ?? "Transcribing";
      lastEventErrorRef.current = null;
      updateState({
        phase: "transcribing",
        recordingId: meta.recordingId,
        routeLabel,
        targetScopeKey: meta.targetScopeKey,
        insertRange: meta.insertRange,
        forceInsertOnly: meta.forceInsertOnly,
      });

      inFlightCommandRef.current = true;
      try {
        if (runtimeMode === "remote" && remoteRecorderRef.current) {
          const recorder = remoteRecorderRef.current;
          const mimeType = remoteMimeRef.current || recorder.mimeType || "audio/webm";
          const audioBlob = await new Promise<Blob>((resolve) => {
            recorder.onstop = () => {
              resolve(new Blob(remoteChunksRef.current, { type: mimeType }));
            };
            if (recorder.state !== "inactive") {
              recorder.stop();
            } else {
              resolve(new Blob(remoteChunksRef.current, { type: mimeType }));
            }
          });
          remoteStreamRef.current?.getTracks().forEach((track) => {
            track.stop();
          });
          remoteStreamRef.current = null;
          remoteRecorderRef.current = null;
          remoteChunksRef.current = [];

          const dataUrl = await new Promise<string>((resolve, reject) => {
            const reader = new FileReader();
            reader.onload = () => resolve(String(reader.result ?? ""));
            reader.onerror = () => reject(new Error("Failed reading recorded audio"));
            reader.readAsDataURL(audioBlob);
          });
          const transcribed = await transcribeRemoteAudioAction(dataUrl, mimeType, "walkie.webm");
          const syntheticResult: VoiceTranscriptionResult_Serialize = {
            recordingId: meta.recordingId,
            text: transcribed.text,
            detectedLanguage: null,
            provider: voiceConfigRef.current?.config.provider ?? "local-whisper",
            routeLabel: transcribed.routeLabel,
            modelId: voiceConfigRef.current?.config.apiModel ?? "remote-audio",
            audioDurationMs: Math.max(100, Date.now() - startedAtLocalMsRef.current),
            processingMs: 0,
            wasSilence: transcribed.text.trim().length === 0,
            salvagedDisconnect: false,
          };
          if (stateRef.current.phase !== "transcribing") {
            return;
          }
          await applyTranscriptionResult(syntheticResult, meta);
          return;
        }

        const result = await stopVoiceRecordingAction();
        if (stateRef.current.phase !== "transcribing") {
          return;
        }
        if (handledRecordingIdsRef.current.has(result.recordingId)) {
          updateState({ phase: "idle", error: null });
          return;
        }
        await applyTranscriptionResult(result, meta);
      } catch (err) {
        const classified = classifyVoiceError(
          err,
          voiceConfigRef.current,
          lastEventErrorRef.current,
        );
        lastEventErrorRef.current = null;
        if (classified.code === "cancelled" || stateRef.current.phase === "idle") {
          updateState({ phase: "idle", error: null });
        } else {
          updateState({ phase: "idle", error: classified });
        }
      } finally {
        inFlightCommandRef.current = false;
      }
    },
    [
      applyTranscriptionResult,
      runtimeMode,
      stopVoiceRecordingAction,
      transcribeRemoteAudioAction,
      updateState,
    ],
  );

  const startRecordingInternal = useCallback(
    async (startedViaHoldAtMs: number | null) => {
      if (stateRef.current.phase !== "idle") {
        return;
      }
      if (voiceConfigRef.current && !voiceConfigRef.current.config.enabled) {
        return;
      }

      const targetScopeKey = scopeKeyRef.current;
      const el = textareaRef.current;
      const currentDraft = draftRef.current;
      const start = el?.selectionStart ?? currentDraft.length;
      const end = el?.selectionEnd ?? currentDraft.length;
      const insertRange: VoiceTextRange = { start, end };

      levelsRef.current.fill(0);
      elapsedMsRef.current = 0;
      startedAtLocalMsRef.current = Date.now();
      maxPeakRef.current = 0;
      cancelledDuringStartRef.current = false;
      holdClearedDuringStartRef.current = false;
      pendingFinishAfterStartRef.current = false;
      lastEventErrorRef.current = null;

      updateState({
        phase: "starting",
        targetScopeKey,
        insertRange,
        startedViaHoldAtMs,
      });

      inFlightCommandRef.current = true;
      try {
        if (runtimeMode === "remote") {
          if (
            typeof navigator === "undefined" ||
            !navigator.mediaDevices?.getUserMedia ||
            typeof MediaRecorder === "undefined"
          ) {
            throw new Error("Microphone capture is unavailable in this browser.");
          }
          const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
          const mimeType = MediaRecorder.isTypeSupported("audio/webm;codecs=opus")
            ? "audio/webm;codecs=opus"
            : MediaRecorder.isTypeSupported("audio/mp4")
              ? "audio/mp4"
              : "audio/webm";
          const recorder = new MediaRecorder(stream, { mimeType });
          remoteChunksRef.current = [];
          remoteMimeRef.current = mimeType;
          recorder.ondataavailable = (ev) => {
            if (ev.data.size > 0) {
              remoteChunksRef.current.push(ev.data);
            }
          };
          remoteStreamRef.current = stream;
          remoteRecorderRef.current = recorder;
          recorder.start(250);

          if (cancelledDuringStartRef.current || scopeKeyRef.current !== targetScopeKey) {
            recorder.stop();
            stream.getTracks().forEach((t) => {
              t.stop();
            });
            remoteStreamRef.current = null;
            remoteRecorderRef.current = null;
            updateState({ phase: "idle", error: null });
            return;
          }

          const effectiveHoldStart = holdClearedDuringStartRef.current ? null : startedViaHoldAtMs;
          startedAtLocalMsRef.current = Date.now();
          updateState({
            phase: "recording",
            recordingId: `remote-${Date.now()}`,
            deviceName: "Mobile Mic",
            targetScopeKey,
            insertRange,
            startedViaHoldAtMs: effectiveHoldStart,
            silentWarning: false,
            nearLimit: false,
          });
          return;
        }

        const started = await startVoiceRecordingAction();
        if (cancelledDuringStartRef.current || scopeKeyRef.current !== targetScopeKey) {
          void cancelVoiceRecordingAction();
          updateState({ phase: "idle", error: null });
          return;
        }
        if (started.state !== "recording") {
          updateState({ phase: "idle", error: null });
          return;
        }

        const effectiveHoldStart = holdClearedDuringStartRef.current ? null : startedViaHoldAtMs;
        startedAtLocalMsRef.current = Date.now();
        updateState({
          phase: "recording",
          recordingId: started.recordingId,
          deviceName: started.deviceName,
          targetScopeKey,
          insertRange,
          startedViaHoldAtMs: effectiveHoldStart,
          silentWarning: false,
          nearLimit: false,
        });

        if (pendingFinishAfterStartRef.current) {
          pendingFinishAfterStartRef.current = false;
          void finishRecording(false);
        }
      } catch (err) {
        const classified = classifyVoiceError(
          err,
          voiceConfigRef.current,
          lastEventErrorRef.current,
        );
        lastEventErrorRef.current = null;
        if (classified.code === "cancelled" || cancelledDuringStartRef.current) {
          updateState({ phase: "idle", error: null });
        } else {
          updateState({ phase: "idle", error: classified });
        }
      } finally {
        inFlightCommandRef.current = false;
      }
    },
    [
      cancelVoiceRecordingAction,
      draftRef,
      finishRecording,
      runtimeMode,
      startVoiceRecordingAction,
      textareaRef,
      updateState,
    ],
  );

  const startRecording = useCallback(async () => {
    await startRecordingInternal(null);
  }, [startRecordingInternal]);

  const cancelRecording = useCallback(async () => {
    const current = stateRef.current;
    if (current.phase === "idle") {
      return;
    }
    if (current.phase === "starting") {
      cancelledDuringStartRef.current = true;
    }
    pendingFinishAfterStartRef.current = false;
    levelsRef.current.fill(0);
    elapsedMsRef.current = 0;
    updateState({ phase: "idle", error: null });
    if (remoteRecorderRef.current) {
      try {
        if (remoteRecorderRef.current.state !== "inactive") {
          remoteRecorderRef.current.stop();
        }
      } catch {
        // ignore stop failure
      }
      remoteStreamRef.current?.getTracks().forEach((t) => {
        t.stop();
      });
      remoteStreamRef.current = null;
      remoteRecorderRef.current = null;
      remoteChunksRef.current = [];
      textareaRef.current?.focus();
      return;
    }
    try {
      await cancelVoiceRecordingAction();
    } catch {
      // ignore release failure
    }
    textareaRef.current?.focus();
  }, [cancelVoiceRecordingAction, textareaRef, updateState]);

  const dismissError = useCallback(() => {
    updateState((prev) => (prev.phase === "idle" ? { phase: "idle", error: null } : prev));
  }, [updateState]);

  const downloadStarterModel = useCallback(async () => {
    if (starterDownloading) return;
    setStarterDownloading(true);
    try {
      const updated = await downloadVoiceModelAction("tiny-q8");
      if (updated.config.provider === "local-whisper" && updated.config.localModel !== "tiny-q8") {
        await saveVoiceConfig({
          enabled: updated.config.enabled,
          provider: updated.config.provider,
          localModel: "tiny-q8",
          language: updated.config.language,
          initialPrompt: updated.config.initialPrompt,
          inputDeviceId: updated.config.inputDeviceId,
          apiModel: updated.config.apiModel,
          customBaseUrl: updated.config.customBaseUrl,
          credentialId: updated.config.credentialId,
          autoSend: updated.config.autoSend,
          shortcutEnabled: updated.config.shortcutEnabled,
          maxDurationSecs: updated.config.maxDurationSecs,
          customApiKey: null,
        });
      }
      updateState({ phase: "idle", error: null });
      onShowNoticeRef.current(
        `Whisper Tiny ready — click Mic or press ${voiceShortcutLabel()}`,
        3200,
      );
    } catch (err) {
      const msg = formatError(err);
      if (!/cancelled|canceled/i.test(msg)) {
        updateState({
          phase: "idle",
          error: { code: "network-error", message: msg },
        });
      }
    } finally {
      setStarterDownloading(false);
    }
  }, [downloadVoiceModelAction, saveVoiceConfig, starterDownloading, updateState]);

  const cancelStarterDownload = useCallback(async () => {
    try {
      await cancelVoiceDownloadAction("tiny-q8");
    } catch {
      // ignore cancellation failure
    }
  }, [cancelVoiceDownloadAction]);

  const openVoiceSettings = useCallback(() => {
    openSettings("extensions", "voice");
  }, [openSettings]);

  useEffect(() => {
    if (!starterDownloading) return;
    return subscribeVoiceDownloadProgress((event) => {
      handleVoiceDownloadProgress(event);
    });
  }, [handleVoiceDownloadProgress, starterDownloading, subscribeVoiceDownloadProgress]);

  useEffect(() => {
    return subscribeVoiceSessionEvents((event) => {
      const current = stateRef.current;
      if (event.type === "level") {
        if (current.phase !== "recording" || current.recordingId !== event.recordingId) {
          return;
        }
        const buf = levelsRef.current;
        buf.copyWithin(0, 1);
        const normalized = Math.min(1, Math.max(0, Math.max(event.rms * 4.5, event.peak * 1.4)));
        buf[buf.length - 1] = normalized;
        elapsedMsRef.current = event.elapsedMs;
        if (event.peak > maxPeakRef.current) {
          maxPeakRef.current = event.peak;
        }

        const nextSilentWarning =
          event.peak >= VOICE_SILENCE_PEAK_THRESHOLD
            ? false
            : current.silentWarning ||
              (event.elapsedMs >= VOICE_SILENCE_WARNING_DELAY_MS &&
                maxPeakRef.current < VOICE_SILENCE_PEAK_THRESHOLD);
        const nextNearLimit = current.nearLimit || event.nearLimit;

        if (nextSilentWarning !== current.silentWarning || nextNearLimit !== current.nearLimit) {
          updateState({
            ...current,
            silentWarning: nextSilentWarning,
            nearLimit: nextNearLimit,
          });
        }
        return;
      }

      if (event.type === "auto-stopped-max-duration") {
        if (current.phase === "recording" && current.recordingId === event.recordingId) {
          onShowNoticeRef.current("Max duration reached — transcribing...", 2400);
          void finishRecording(false);
        }
        return;
      }

      if (event.type === "device-disconnected") {
        if (current.phase === "recording" && current.recordingId === event.recordingId) {
          void finishRecording(false);
        }
        return;
      }

      if (event.type === "state-changed") {
        if (
          event.state.state === "transcribing" &&
          current.phase === "transcribing" &&
          current.recordingId === event.state.recordingId &&
          current.routeLabel !== event.state.routeLabel
        ) {
          updateState({
            ...current,
            routeLabel: event.state.routeLabel,
          });
        } else if (
          event.state.state === "idle" &&
          current.phase === "recording" &&
          !inFlightCommandRef.current
        ) {
          updateState({ phase: "idle", error: null });
        }
        return;
      }

      if (event.type === "transcribed") {
        if (
          !handledRecordingIdsRef.current.has(event.result.recordingId) &&
          current.phase === "transcribing" &&
          current.recordingId === event.result.recordingId
        ) {
          const normalizedResult: VoiceTranscriptionResult_Serialize = {
            ...event.result,
            detectedLanguage: event.result.detectedLanguage ?? null,
          };
          void applyTranscriptionResult(normalizedResult, {
            targetScopeKey: current.targetScopeKey,
            insertRange: current.insertRange,
            forceInsertOnly: current.forceInsertOnly,
          });
        }
        return;
      }

      if (event.type === "error") {
        const errInfo: VoiceInlineError = { code: event.code, message: event.message };
        lastEventErrorRef.current = errInfo;
        if (!inFlightCommandRef.current && event.code !== "cancelled") {
          updateState({ phase: "idle", error: errInfo });
        }
      }
    });
  }, [applyTranscriptionResult, finishRecording, subscribeVoiceSessionEvents, updateState]);

  useEffect(() => {
    if (prevScopeKeyRef.current === scopeKey) {
      return;
    }
    prevScopeKeyRef.current = scopeKey;
    const current = stateRef.current;
    if (current.phase === "starting" || current.phase === "recording") {
      if (current.phase === "starting") {
        cancelledDuringStartRef.current = true;
      }
      levelsRef.current.fill(0);
      elapsedMsRef.current = 0;
      updateState({ phase: "idle", error: null });
      void cancelVoiceRecordingAction();
      onShowNoticeRef.current("Voice recording cancelled", 2400);
    }

    const pending = pendingTranscriptByScopeRef.current.get(scopeKey);
    if (pending) {
      pendingTranscriptByScopeRef.current.delete(scopeKey);
      const { nextText, caretPos } = spliceTranscriptAtRange(
        draftRef.current,
        { start: draftRef.current.length, end: draftRef.current.length },
        pending,
      );
      onInsertTextRef.current(nextText, caretPos);
    }
  }, [cancelVoiceRecordingAction, draftRef, scopeKey, updateState]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.isComposing || event.keyCode === 229) {
        return;
      }
      if (anyModalOpenRef.current) {
        return;
      }

      const current = stateRef.current;
      const isVoiceShortcut =
        (event.ctrlKey || event.metaKey) &&
        !event.altKey &&
        event.shiftKey &&
        event.key.toLowerCase() === "m";

      if (isVoiceShortcut && voiceEnabled && shortcutEnabled) {
        if (event.repeat) {
          event.preventDefault();
          return;
        }
        event.preventDefault();
        event.stopPropagation();
        if (current.phase === "idle") {
          void startRecordingInternal(Date.now());
        } else if (current.phase === "recording") {
          void finishRecording(false);
        }
        return;
      }

      if (current.phase === "idle") {
        return;
      }

      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        void cancelRecording();
        return;
      }

      if (current.phase === "recording" && event.key === "Enter") {
        const target = event.target;
        if (
          target instanceof HTMLButtonElement &&
          (target.dataset.testid === "voice-cancel-btn" ||
            target.dataset.testid === "chat-stop-btn")
        ) {
          return;
        }
        event.preventDefault();
        event.stopPropagation();
        void finishRecording(event.shiftKey);
      }
    };

    const handleKeyUp = (event: KeyboardEvent) => {
      const lower = event.key.toLowerCase();
      if (lower !== "m" && lower !== "control" && lower !== "meta" && lower !== "shift") {
        return;
      }
      const current = stateRef.current;
      if (current.phase === "starting" && current.startedViaHoldAtMs !== null) {
        const heldMs = Date.now() - current.startedViaHoldAtMs;
        holdClearedDuringStartRef.current = true;
        if (heldMs >= VOICE_HOLD_THRESHOLD_MS) {
          pendingFinishAfterStartRef.current = true;
        }
        return;
      }
      if (current.phase === "recording" && current.startedViaHoldAtMs !== null) {
        const heldMs = Date.now() - current.startedViaHoldAtMs;
        updateState({ ...current, startedViaHoldAtMs: null });
        if (heldMs >= VOICE_HOLD_THRESHOLD_MS) {
          void finishRecording(false);
        }
      }
    };

    window.addEventListener("keydown", handleKeyDown, true);
    window.addEventListener("keyup", handleKeyUp, true);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, true);
      window.removeEventListener("keyup", handleKeyUp, true);
    };
  }, [
    cancelRecording,
    finishRecording,
    shortcutEnabled,
    startRecordingInternal,
    updateState,
    voiceEnabled,
  ]);

  useEffect(() => {
    return () => {
      const current = stateRef.current;
      if (current.phase === "starting" || current.phase === "recording") {
        void cancelVoiceRecordingAction();
      }
    };
  }, [cancelVoiceRecordingAction]);

  const starterDownloadProgress =
    voiceDownloadProgress?.model === "tiny-q8" ? voiceDownloadProgress : null;

  return {
    voiceState,
    voiceEnabled,
    autoSend,
    shortcutLabel: voiceShortcutLabel(),
    levelsRef,
    elapsedMsRef,
    startedAtLocalMsRef,
    starterDownloading,
    starterDownloadProgress,
    startRecording,
    finishRecording,
    cancelRecording,
    dismissError,
    downloadStarterModel,
    cancelStarterDownload,
    openVoiceSettings,
  };
}

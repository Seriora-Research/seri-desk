import {
  AlertCircle,
  Check,
  Cpu,
  Download,
  KeyRound,
  Loader2,
  Mic,
  RefreshCw,
  Trash2,
  X,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type {
  LocalWhisperModelId,
  SaveVoiceConfigInput_Deserialize,
  VoiceProviderKind,
} from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { voiceShortcutLabel } from "../chat/useComposerVoice";

interface FeedbackState {
  tone: "success" | "error";
  message: string;
}

const PROVIDER_OPTIONS: readonly { value: VoiceProviderKind; label: string }[] = [
  { value: "local-whisper", label: "Local Whisper (Offline, zero API keys)" },
  { value: "open-ai-api", label: "OpenAI API" },
  { value: "groq-api", label: "Groq API" },
  { value: "google-gemini-api", label: "Google Gemini API" },
  { value: "custom-open-ai-compat", label: "Custom OpenAI-Compatible Endpoint" },
];

const BUILTIN_LANGUAGES: readonly { value: string; label: string }[] = [
  { value: "", label: "Auto-detect (Multilingual)" },
  { value: "es", label: "Español (es)" },
  { value: "en", label: "English (en)" },
];

function defaultModelPlaceholder(provider: VoiceProviderKind): string {
  switch (provider) {
    case "open-ai-api":
      return "gpt-4o-mini-transcribe";
    case "groq-api":
      return "whisper-large-v3-turbo";
    case "google-gemini-api":
      return "gemini-2.5-flash";
    case "custom-open-ai-compat":
      return "whisper-1";
    case "local-whisper":
      return "";
  }
}

function formatMegabytes(bytes: number): string {
  const mb = Math.max(1, Math.round(bytes / 1_000_000));
  return `~${mb} MB`;
}

function byokProviderLabel(provider: VoiceProviderKind): string {
  switch (provider) {
    case "open-ai-api":
      return "OpenAI";
    case "groq-api":
      return "Groq";
    case "google-gemini-api":
      return "Google Gemini";
    default:
      return "";
  }
}

export function VoiceSettings() {
  const voiceConfig = useAppSelector((s) => s.voiceConfig);
  const voiceConfigLoading = useAppSelector((s) => s.voiceConfigLoading);
  const audioInputDevices = useAppSelector((s) => s.audioInputDevices);
  const audioDevicesLoading = useAppSelector((s) => s.audioDevicesLoading);
  const voiceDownloadProgress = useAppSelector((s) => s.voiceDownloadProgress);
  const loadVoiceConfig = useAppSelector((s) => s.loadVoiceConfig);
  const saveVoiceConfig = useAppSelector((s) => s.saveVoiceConfig);
  const loadAudioInputDevices = useAppSelector((s) => s.loadAudioInputDevices);
  const downloadVoiceModel = useAppSelector((s) => s.downloadVoiceModel);
  const cancelVoiceDownload = useAppSelector((s) => s.cancelVoiceDownload);
  const deleteVoiceModel = useAppSelector((s) => s.deleteVoiceModel);
  const unloadVoiceModel = useAppSelector((s) => s.unloadVoiceModel);
  const handleVoiceDownloadProgress = useAppSelector((s) => s.handleVoiceDownloadProgress);
  const subscribeVoiceDownloadProgress = useAppSelector((s) => s.subscribeVoiceDownloadProgress);
  const openSettings = useAppSelector((s) => s.openSettings);

  const [enabled, setEnabled] = useState(true);
  const [provider, setProvider] = useState<VoiceProviderKind>("local-whisper");
  const [localModel, setLocalModel] = useState<LocalWhisperModelId>("tiny-q8");
  const [inputDeviceId, setInputDeviceId] = useState("");
  const [language, setLanguage] = useState("");
  const [initialPrompt, setInitialPrompt] = useState("");
  const [apiModel, setApiModel] = useState("");
  const [customBaseUrl, setCustomBaseUrl] = useState("");
  const [customApiKeyDraft, setCustomApiKeyDraft] = useState("");
  const [autoSend, setAutoSend] = useState(false);
  const [shortcutEnabled, setShortcutEnabled] = useState(true);
  const [saving, setSaving] = useState(false);
  const [busyModelId, setBusyModelId] = useState<LocalWhisperModelId | null>(null);
  const [unloading, setUnloading] = useState(false);
  const [feedback, setFeedback] = useState<FeedbackState | null>(null);

  useEffect(() => {
    void loadVoiceConfig().catch((err) => {
      setFeedback({ tone: "error", message: formatError(err) });
    });
    void loadAudioInputDevices().catch(() => {});
  }, [loadAudioInputDevices, loadVoiceConfig]);

  useEffect(() => {
    return subscribeVoiceDownloadProgress((event) => {
      handleVoiceDownloadProgress(event);
    });
  }, [handleVoiceDownloadProgress, subscribeVoiceDownloadProgress]);

  useEffect(() => {
    if (!voiceConfig) return;
    const cfg = voiceConfig.config;
    setEnabled(cfg.enabled);
    setProvider(cfg.provider);
    setLocalModel(cfg.localModel);
    setInputDeviceId(cfg.inputDeviceId ?? "");
    setLanguage(cfg.language ?? "");
    setInitialPrompt(cfg.initialPrompt ?? "");
    setApiModel(cfg.apiModel ?? "");
    setCustomBaseUrl(cfg.customBaseUrl ?? "");
    setAutoSend(cfg.autoSend);
    setShortcutEnabled(cfg.shortcutEnabled);
  }, [voiceConfig]);

  const buildPayload = useCallback(
    (overrides?: Partial<SaveVoiceConfigInput_Deserialize>): SaveVoiceConfigInput_Deserialize => ({
      enabled,
      provider,
      localModel,
      language: language.trim() || null,
      initialPrompt: initialPrompt.trim() || null,
      inputDeviceId: inputDeviceId.trim() || null,
      apiModel: apiModel.trim() || null,
      customBaseUrl: customBaseUrl.trim() || null,
      credentialId: voiceConfig?.config.credentialId ?? null,
      autoSend,
      shortcutEnabled,
      maxDurationSecs: voiceConfig?.config.maxDurationSecs ?? 120,
      customApiKey: null,
      ...overrides,
    }),
    [
      apiModel,
      autoSend,
      customBaseUrl,
      enabled,
      initialPrompt,
      inputDeviceId,
      language,
      localModel,
      provider,
      shortcutEnabled,
      voiceConfig?.config.credentialId,
      voiceConfig?.config.maxDurationSecs,
    ],
  );

  const commitSave = async (
    overrides?: Partial<SaveVoiceConfigInput_Deserialize>,
    successMessage?: string,
  ) => {
    setSaving(true);
    setFeedback(null);
    try {
      await saveVoiceConfig(buildPayload(overrides));
      if (overrides?.customApiKey !== undefined && overrides.customApiKey !== null) {
        setCustomApiKeyDraft("");
      }
      if (successMessage) {
        setFeedback({ tone: "success", message: successMessage });
      }
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setSaving(false);
    }
  };

  const handleSaveForm = async () => {
    const trimmedKey = customApiKeyDraft.trim();
    await commitSave(
      {
        customApiKey:
          provider === "custom-open-ai-compat" && trimmedKey.length > 0 ? trimmedKey : null,
      },
      "Voice settings saved.",
    );
  };

  const handleClearCustomKey = async () => {
    await commitSave({ customApiKey: "" }, "Custom STT API key cleared from OS Keychain.");
  };

  const handleSelectLocalModel = async (modelId: LocalWhisperModelId) => {
    setLocalModel(modelId);
    await commitSave({ localModel: modelId });
  };

  const handleDownloadModel = async (modelId: LocalWhisperModelId) => {
    setBusyModelId(modelId);
    setFeedback(null);
    try {
      await downloadVoiceModel(modelId);
      setFeedback({ tone: "success", message: "Local Whisper model downloaded." });
    } catch (err) {
      const msg = formatError(err);
      if (!/cancelled|canceled/i.test(msg)) {
        setFeedback({ tone: "error", message: msg });
      }
    } finally {
      setBusyModelId(null);
    }
  };

  const handleCancelDownload = async (modelId: LocalWhisperModelId) => {
    setFeedback(null);
    try {
      await cancelVoiceDownload(modelId);
      setFeedback({ tone: "success", message: "Download cancelled." });
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    }
  };

  const handleDeleteModel = async (modelId: LocalWhisperModelId) => {
    setBusyModelId(modelId);
    setFeedback(null);
    try {
      await deleteVoiceModel(modelId);
      setFeedback({ tone: "success", message: "Local Whisper model deleted." });
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setBusyModelId(null);
    }
  };

  const handleUnloadModel = async () => {
    setUnloading(true);
    setFeedback(null);
    try {
      const unloaded = await unloadVoiceModel();
      if (unloaded) {
        setFeedback({ tone: "success", message: "Unloaded local Whisper model from RAM." });
      }
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setUnloading(false);
    }
  };

  const handleRefreshDevices = async () => {
    setFeedback(null);
    try {
      await Promise.all([loadAudioInputDevices(), loadVoiceConfig()]);
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    }
  };

  const isByokCloudProvider =
    provider === "open-ai-api" || provider === "groq-api" || provider === "google-gemini-api";

  const selectedByokKeyReady =
    provider === "open-ai-api"
      ? Boolean(voiceConfig?.hasOpenaiApiKey)
      : provider === "groq-api"
        ? Boolean(voiceConfig?.hasGroqApiKey)
        : provider === "google-gemini-api"
          ? Boolean(voiceConfig?.hasGoogleApiKey)
          : false;

  const readiness = voiceConfig?.readiness ?? null;
  const shortcutLabel = voiceShortcutLabel();

  const languageOptions = BUILTIN_LANGUAGES.some((opt) => opt.value === language)
    ? BUILTIN_LANGUAGES
    : [...BUILTIN_LANGUAGES, { value: language, label: language }];

  return (
    <div data-testid="voice-settings" className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <Badge
            data-testid="voice-readiness-badge"
            variant={readiness?.ready ? "default" : "muted"}
            dotColor={readiness?.ready ? "var(--ds-status-green-mid)" : "var(--ds-status-orange)"}
          >
            {readiness?.ready ? `Ready · ${readiness.routeLabel}` : "Setup needed"}
          </Badge>
          {readiness && !readiness.ready && readiness.reason && (
            <span className="text-[11.5px] text-[var(--ds-text-muted)]">{readiness.reason}</span>
          )}
        </div>

        <Button
          variant="ghost"
          size="sm"
          disabled={audioDevicesLoading || voiceConfigLoading || saving}
          data-testid="voice-refresh-devices-btn"
          onClick={() => void handleRefreshDevices()}
        >
          <RefreshCw
            className={`h-3.5 w-3.5 ${audioDevicesLoading || voiceConfigLoading ? "animate-spin" : ""}`}
            strokeWidth={1.5}
          />
          Refresh devices
        </Button>
      </div>

      {feedback && (
        <div
          data-testid="voice-settings-feedback"
          role={feedback.tone === "error" ? "alert" : "status"}
          className={`flex items-center gap-2 rounded-[6px] px-3 py-2 text-[12px] ${
            feedback.tone === "error"
              ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
              : "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
          }`}
        >
          {feedback.tone === "error" ? (
            <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          ) : (
            <Check className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          )}
          <span className="min-w-0 flex-1">{feedback.message}</span>
        </div>
      )}

      <section className="divide-y divide-[var(--ds-border-color)] rounded-[12px] bg-[var(--ds-bg-surface)] px-4">
        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Enable Voice Dictation
            </span>
            <InfoTooltip
              label="Enable Voice Dictation"
              text="Show the microphone button in the chat composer and enable keyboard voice dictation. Audio is captured natively in Rust and never stored on disk."
            />
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={enabled}
            aria-label="Enable Voice Dictation"
            data-testid="voice-enabled-toggle"
            disabled={saving}
            onClick={() => {
              const next = !enabled;
              setEnabled(next);
              void commitSave({ enabled: next });
            }}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-50 ${
              enabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                enabled ? "translate-x-[16px]" : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Auto-send after transcription
            </span>
            <InfoTooltip
              label="Auto-send after transcription"
              text="Automatically send your dictated message once transcription finishes. Hold Shift+Enter while recording to insert into the draft instead, or dictate safely while a response is streaming."
            />
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={autoSend}
            aria-label="Auto-send after transcription"
            data-testid="voice-autosend-toggle"
            disabled={!enabled || saving}
            onClick={() => {
              const next = !autoSend;
              setAutoSend(next);
              void commitSave({ autoSend: next });
            }}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
              autoSend && enabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                autoSend && enabled ? "translate-x-[16px]" : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              {shortcutLabel} voice shortcut
            </span>
            <InfoTooltip
              label="Voice shortcut"
              text={`Tap ${shortcutLabel} to toggle recording on and off, or hold for at least 0.4s for push-to-talk.`}
            />
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={shortcutEnabled}
            aria-label="Voice keyboard shortcut"
            data-testid="voice-shortcut-toggle"
            disabled={!enabled || saving}
            onClick={() => {
              const next = !shortcutEnabled;
              setShortcutEnabled(next);
              void commitSave({ shortcutEnabled: next });
            }}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
              shortcutEnabled && enabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                shortcutEnabled && enabled ? "translate-x-[16px]" : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>
      </section>

      <section className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4">
        <div className="flex items-center gap-2 text-[11px] font-medium tracking-wider text-[var(--ds-text-muted)] uppercase">
          <Cpu className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Transcription Engine</span>
        </div>

        <label className="flex flex-col gap-1">
          <span className="text-[11px] text-[var(--ds-text-secondary)]">Engine</span>
          <select
            value={provider}
            data-testid="voice-provider-select"
            disabled={saving}
            onChange={(event) => {
              setProvider(event.target.value as VoiceProviderKind);
              setFeedback(null);
            }}
            className="ds-input h-8 px-2.5 text-xs transition-shadow disabled:opacity-50"
          >
            {PROVIDER_OPTIONS.map((opt) => (
              <option
                key={opt.value}
                value={opt.value}
                className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
              >
                {opt.label}
              </option>
            ))}
          </select>
        </label>

        {provider === "local-whisper" && (
          <div
            data-testid="voice-local-models-list"
            className="divide-y divide-[var(--ds-border-color)] rounded-[10px] bg-[var(--ds-bg-recessed)] px-3"
          >
            {(voiceConfig?.localModels ?? []).map((model) => {
              const selected = localModel === model.id;
              const activeDownload =
                voiceDownloadProgress?.model === model.id &&
                (voiceDownloadProgress.stage === "downloading" ||
                  voiceDownloadProgress.stage === "verifying")
                  ? voiceDownloadProgress
                  : null;
              const isDownloading = model.downloading || activeDownload !== null;
              const downloadPct =
                activeDownload?.stage === "downloading"
                  ? (activeDownload.percent ?? 0)
                  : activeDownload?.stage === "verifying"
                    ? 100
                    : 0;

              return (
                <div
                  key={model.id}
                  data-testid={`voice-local-model-${model.id}`}
                  className="flex flex-col gap-2 py-3"
                >
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <label
                      htmlFor={`voice-model-radio-${model.id}`}
                      data-testid={`voice-select-model-${model.id}`}
                      className="flex min-w-[200px] flex-1 cursor-pointer items-start gap-2.5 rounded-[6px] text-left"
                    >
                      <input
                        id={`voice-model-radio-${model.id}`}
                        type="radio"
                        name="voice-local-model"
                        checked={selected}
                        onChange={() => void handleSelectLocalModel(model.id)}
                        className="peer sr-only"
                      />
                      <span
                        aria-hidden="true"
                        className={`mt-0.5 flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded-full border transition-colors peer-focus-visible:shadow-[var(--ds-focus-ring)] ${
                          selected
                            ? "border-[var(--ds-text-primary)]"
                            : "border-[var(--ds-border-strong)]"
                        }`}
                      >
                        {selected && (
                          <span className="h-1.5 w-1.5 rounded-full bg-[var(--ds-text-primary)]" />
                        )}
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                            {model.displayName}
                          </span>
                          <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                            {formatMegabytes(model.totalSizeBytes)}
                          </span>
                          {model.recommended && <Badge variant="subtle">Recommended</Badge>}
                          {model.installed && (
                            <Badge variant="default" dotColor="var(--ds-status-green-mid)">
                              Installed
                            </Badge>
                          )}
                          {model.loaded && <Badge variant="muted">Loaded in RAM</Badge>}
                        </div>
                        <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-secondary)]">
                          {model.description}
                        </p>
                      </div>
                    </label>

                    <div className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
                      {isDownloading ? (
                        <Button
                          variant="ghost"
                          size="sm"
                          data-testid={`voice-cancel-download-${model.id}`}
                          onClick={() => void handleCancelDownload(model.id)}
                        >
                          <X className="h-3.5 w-3.5" strokeWidth={1.5} />
                          <span>Cancel</span>
                        </Button>
                      ) : model.installed ? (
                        <>
                          {model.loaded && (
                            <Button
                              variant="ghost"
                              size="sm"
                              disabled={unloading}
                              data-testid="voice-unload-model-btn"
                              onClick={() => void handleUnloadModel()}
                            >
                              <span>Unload from RAM</span>
                            </Button>
                          )}
                          <InlineConfirm
                            warning="Deletes downloaded model."
                            confirmLabel="Delete"
                            confirmAriaLabel={`Confirm delete ${model.displayName}`}
                            confirmTestId={`confirm-voice-delete-model-${model.id}`}
                            busy={busyModelId === model.id}
                            onConfirm={() => handleDeleteModel(model.id)}
                          >
                            {({ arm, disabled }) => (
                              <Button
                                variant="ghost"
                                size="sm"
                                disabled={disabled}
                                data-testid={`voice-delete-model-${model.id}`}
                                onClick={arm}
                              >
                                <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                                <span>Delete</span>
                              </Button>
                            )}
                          </InlineConfirm>
                        </>
                      ) : (
                        <Button
                          variant="secondary"
                          size="sm"
                          disabled={busyModelId !== null}
                          data-testid={`voice-download-model-${model.id}`}
                          onClick={() => void handleDownloadModel(model.id)}
                        >
                          <Download className="h-3.5 w-3.5" strokeWidth={1.5} />
                          <span>Download</span>
                        </Button>
                      )}
                    </div>
                  </div>

                  {isDownloading && (
                    <div
                      data-testid={`voice-download-progress-${model.id}`}
                      className="flex flex-col gap-1 pl-6"
                    >
                      <div className="flex items-center justify-between text-[11px] text-[var(--ds-text-secondary)]">
                        <span className="flex items-center gap-1.5">
                          <Loader2 className="h-3 w-3 animate-spin" strokeWidth={1.75} />
                          {activeDownload?.stage === "verifying"
                            ? "Verifying SHA-256 checksum..."
                            : "Downloading weights..."}
                        </span>
                        <span className="font-mono tabular-nums">{downloadPct}%</span>
                      </div>
                      <div
                        role="progressbar"
                        aria-valuenow={downloadPct}
                        aria-valuemin={0}
                        aria-valuemax={100}
                        className="h-1 w-full overflow-hidden rounded-full bg-[var(--ds-bg-active)]"
                      >
                        <div
                          className="h-full bg-[var(--ds-text-primary)] transition-[width] duration-150"
                          style={{ width: `${Math.max(4, Math.min(100, downloadPct))}%` }}
                        />
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}

        {isByokCloudProvider && (
          <div className="flex flex-col gap-3 rounded-[8px] bg-[var(--ds-bg-recessed)] p-3">
            <div
              data-testid="voice-byok-status"
              className="flex flex-wrap items-center justify-between gap-2"
            >
              <div className="flex items-center gap-2 text-[12px]">
                <KeyRound
                  className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.5}
                />
                <span className="text-[var(--ds-text-primary)]">
                  {selectedByokKeyReady
                    ? `${byokProviderLabel(provider)} API key configured`
                    : `No ${byokProviderLabel(provider)} API key configured`}
                </span>
                <Badge
                  variant={selectedByokKeyReady ? "default" : "muted"}
                  dotColor={
                    selectedByokKeyReady ? "var(--ds-status-green-mid)" : "var(--ds-status-orange)"
                  }
                >
                  {selectedByokKeyReady ? "Ready" : "Missing key"}
                </Badge>
              </div>
              {!selectedByokKeyReady && (
                <Button
                  variant="secondary"
                  size="sm"
                  data-testid="voice-open-models-btn"
                  onClick={() => openSettings("models", "api-keys")}
                >
                  Models &amp; Accounts
                </Button>
              )}
            </div>

            <p className="text-[11px] text-[var(--ds-text-muted)]">
              Uses your BYOK API key only. Consumer subscriptions (ChatGPT or Grok) are never used
              for cloud transcription.
            </p>

            <div className="flex flex-col gap-1">
              <label
                htmlFor="voice-byok-model-input"
                className="text-[11px] text-[var(--ds-text-secondary)]"
              >
                Model override (optional)
              </label>
              <Input
                id="voice-byok-model-input"
                value={apiModel}
                data-testid="voice-api-model-input"
                placeholder={defaultModelPlaceholder(provider)}
                disabled={saving}
                onChange={(event) => setApiModel(event.target.value)}
                className="font-mono text-xs"
              />
            </div>
          </div>
        )}

        {provider === "custom-open-ai-compat" && (
          <div className="flex flex-col gap-3 rounded-[8px] bg-[var(--ds-bg-recessed)] p-3">
            <div className="flex flex-col gap-1">
              <label
                htmlFor="voice-custom-base-url-input"
                className="text-[11px] text-[var(--ds-text-secondary)]"
              >
                Base URL
              </label>
              <Input
                id="voice-custom-base-url-input"
                value={customBaseUrl}
                data-testid="voice-custom-base-url-input"
                placeholder="http://127.0.0.1:8080/v1"
                disabled={saving}
                onChange={(event) => setCustomBaseUrl(event.target.value)}
                className="font-mono text-xs"
              />
            </div>

            <div className="flex flex-col gap-1">
              <label
                htmlFor="voice-custom-model-input"
                className="text-[11px] text-[var(--ds-text-secondary)]"
              >
                Model ID
              </label>
              <Input
                id="voice-custom-model-input"
                value={apiModel}
                data-testid="voice-api-model-input"
                placeholder={defaultModelPlaceholder(provider)}
                disabled={saving}
                onChange={(event) => setApiModel(event.target.value)}
                className="font-mono text-xs"
              />
            </div>

            <div className="flex flex-col gap-1">
              <div className="flex items-center justify-between gap-2">
                <label
                  htmlFor="voice-custom-api-key-input"
                  className="text-[11px] text-[var(--ds-text-secondary)]"
                >
                  API Key (optional)
                </label>
                {voiceConfig?.hasCustomApiKey && (
                  <Badge data-testid="voice-custom-key-saved-badge" variant="default">
                    Key saved in OS Keychain
                  </Badge>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <Input
                  id="voice-custom-api-key-input"
                  type="password"
                  autoComplete="off"
                  value={customApiKeyDraft}
                  data-testid="voice-custom-api-key-input"
                  placeholder={
                    voiceConfig?.hasCustomApiKey
                      ? "Enter a new key to replace the Keychain secret..."
                      : "Optional bearer token..."
                  }
                  disabled={saving}
                  onChange={(event) => setCustomApiKeyDraft(event.target.value)}
                  className="min-w-[180px] flex-1"
                />
                {voiceConfig?.hasCustomApiKey && (
                  <InlineConfirm
                    warning="Removes saved key."
                    confirmLabel="Clear"
                    confirmAriaLabel="Confirm clear custom STT API key"
                    confirmTestId="confirm-voice-custom-key-clear-btn"
                    busy={saving}
                    onConfirm={handleClearCustomKey}
                  >
                    {({ arm, disabled }) => (
                      <Button
                        variant="danger"
                        size="sm"
                        disabled={disabled}
                        data-testid="voice-custom-key-clear-btn"
                        onClick={arm}
                      >
                        <Trash2 className="h-3 w-3" strokeWidth={1.5} />
                        <span>Clear</span>
                      </Button>
                    )}
                  </InlineConfirm>
                )}
              </div>
            </div>
          </div>
        )}
      </section>

      <section className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4">
        <div className="flex items-center gap-2 text-[11px] font-medium tracking-wider text-[var(--ds-text-muted)] uppercase">
          <Mic className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Audio &amp; Language</span>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <label className="flex flex-col gap-1">
            <span className="text-[11px] text-[var(--ds-text-secondary)]">Microphone</span>
            <select
              value={inputDeviceId}
              data-testid="voice-device-select"
              disabled={saving}
              onChange={(event) => setInputDeviceId(event.target.value)}
              className="ds-input h-8 px-2.5 text-xs transition-shadow disabled:opacity-50"
            >
              <option value="" className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]">
                System Default
              </option>
              {audioInputDevices.map((dev) => (
                <option
                  key={dev.id}
                  value={dev.id}
                  className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                >
                  {dev.name}
                  {dev.isDefault ? " (Default)" : ""}
                </option>
              ))}
            </select>
          </label>

          <label className="flex flex-col gap-1">
            <span className="text-[11px] text-[var(--ds-text-secondary)]">Language</span>
            <select
              value={language}
              data-testid="voice-language-select"
              disabled={saving}
              onChange={(event) => setLanguage(event.target.value)}
              className="ds-input h-8 px-2.5 text-xs transition-shadow disabled:opacity-50"
            >
              {languageOptions.map((opt) => (
                <option
                  key={opt.value}
                  value={opt.value}
                  className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                >
                  {opt.label}
                </option>
              ))}
            </select>
          </label>
        </div>

        <div className="flex flex-col gap-1">
          <div className="flex items-center gap-1.5">
            <label
              htmlFor="voice-initial-prompt-input"
              className="text-[11px] text-[var(--ds-text-secondary)]"
            >
              Vocabulary hint
            </label>
            <InfoTooltip
              label="Vocabulary hint"
              text="Optional terms, project names, or technical vocabulary passed as an initial prompt to improve recognition accuracy (max 240 chars)."
            />
          </div>
          <Input
            id="voice-initial-prompt-input"
            value={initialPrompt}
            maxLength={240}
            data-testid="voice-initial-prompt-input"
            placeholder="Seri, Rust, TypeScript, Tauri, React, git, PR"
            disabled={saving}
            onChange={(event) => setInitialPrompt(event.target.value)}
          />
        </div>

        <div className="flex items-center gap-2 pt-1">
          <Button
            variant="primary"
            size="sm"
            disabled={saving}
            data-testid="voice-save-btn"
            onClick={() => void handleSaveForm()}
          >
            <Check className="h-3 w-3" strokeWidth={1.75} />
            <span>{saving ? "Saving..." : "Save Voice Settings"}</span>
          </Button>
        </div>
      </section>
    </div>
  );
}

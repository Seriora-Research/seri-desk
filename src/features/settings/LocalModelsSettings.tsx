import { Cpu, Plus, RefreshCw, RotateCcw, SlidersHorizontal, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import type {
  CatalogModel_Serialize,
  LocalEndpointDiscovery_Serialize,
  LocalModelOverrideRecord_Serialize,
  LocalPreset,
} from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

interface PresetSpec {
  preset: Exclude<LocalPreset, "custom">;
  name: string;
  baseUrl: string;
  testId: string;
}

const QUICK_PRESETS: readonly PresetSpec[] = [
  {
    preset: "ollama",
    name: "Ollama",
    baseUrl: "http://127.0.0.1:11434",
    testId: "local-preset-ollama",
  },
  {
    preset: "lm-studio",
    name: "LM Studio",
    baseUrl: "http://127.0.0.1:1234/v1",
    testId: "local-preset-lm-studio",
  },
  {
    preset: "llama-cpp",
    name: "llama.cpp",
    baseUrl: "http://127.0.0.1:8080/v1",
    testId: "local-preset-llama-cpp",
  },
];

const REASONING_WIRE_OPTIONS: readonly { value: string; label: string }[] = [
  { value: "", label: "Inherit" },
  { value: "none", label: "None" },
  { value: "openAiReasoningEffort", label: "OpenAI Reasoning Effort" },
  { value: "anthropicThinking", label: "Anthropic Thinking" },
  { value: "googleThinkingConfig", label: "Google Thinking Config" },
  { value: "openRouterReasoning", label: "OpenRouter Reasoning" },
  { value: "vercelGateway", label: "Vercel Gateway" },
];

type TriState = "inherit" | "true" | "false";

function boolToTriState(value: boolean | null | undefined): TriState {
  if (value === true) return "true";
  if (value === false) return "false";
  return "inherit";
}

function triStateToBool(value: TriState): boolean | null {
  if (value === "true") return true;
  if (value === "false") return false;
  return null;
}

function formatContextTokens(tokens: number): string {
  if (tokens >= 1_000_000) {
    const millions = tokens % 1_048_576 === 0 ? tokens / 1_048_576 : tokens / 1_000_000;
    return `${Number.isInteger(millions) ? millions : millions.toFixed(1)}M ctx`;
  }
  if (tokens >= 1_000) {
    const k = tokens % 1_024 === 0 ? tokens / 1_024 : Math.round(tokens / 1_000);
    return `${k}k ctx`;
  }
  return `${tokens} ctx`;
}

function presetLabel(preset: LocalPreset): string {
  switch (preset) {
    case "ollama":
      return "Ollama";
    case "lm-studio":
      return "LM Studio";
    case "llama-cpp":
      return "llama.cpp";
    case "custom":
      return "Custom";
  }
}

interface ModelOverrideEditorProps {
  endpointId: string;
  model: CatalogModel_Serialize;
  existingOverride: LocalModelOverrideRecord_Serialize | undefined;
  onClose: () => void;
}

function ModelOverrideEditor({
  endpointId,
  model,
  existingOverride,
  onClose,
}: ModelOverrideEditorProps) {
  const upsertLocalModelOverride = useAppSelector((s) => s.upsertLocalModelOverride);
  const deleteLocalModelOverride = useAppSelector((s) => s.deleteLocalModelOverride);

  const [contextWindow, setContextWindow] = useState(
    existingOverride?.contextWindow?.toString() ?? "",
  );
  const [maxOutputTokens, setMaxOutputTokens] = useState(
    existingOverride?.maxOutputTokens?.toString() ?? "",
  );
  const [toolCalling, setToolCalling] = useState<TriState>(
    boolToTriState(existingOverride?.supportsToolCalling),
  );
  const [vision, setVision] = useState<TriState>(boolToTriState(existingOverride?.supportsVision));
  const [reasoningWireFormat, setReasoningWireFormat] = useState(
    existingOverride?.reasoningWireFormat ?? "",
  );
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const parseOptionalPositiveInt = (raw: string, label: string): number | null => {
    const trimmed = raw.trim();
    if (trimmed.length === 0) {
      return null;
    }
    const parsed = Number.parseInt(trimmed, 10);
    if (!Number.isFinite(parsed) || parsed <= 0) {
      throw new Error(`${label} must be a positive integer.`);
    }
    return parsed;
  };

  const handleSave = async () => {
    setError(null);
    setSaving(true);
    try {
      const ctx = parseOptionalPositiveInt(contextWindow, "Context window");
      const maxOut = parseOptionalPositiveInt(maxOutputTokens, "Max output tokens");
      await upsertLocalModelOverride({
        endpointId,
        modelId: model.modelId,
        contextWindow: ctx,
        maxOutputTokens: maxOut,
        supportsToolCalling: triStateToBool(toolCalling),
        supportsVision: triStateToBool(vision),
        reasoningWireFormat: reasoningWireFormat || null,
      });
      onClose();
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const handleReset = async () => {
    setError(null);
    setSaving(true);
    try {
      await deleteLocalModelOverride(endpointId, model.modelId);
      onClose();
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const selectClass = "ds-input h-8 w-full px-2.5 text-xs transition-shadow disabled:opacity-50";

  return (
    <div
      data-testid={`local-override-editor-${endpointId}-${model.modelId}`}
      className="mt-2 flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-3"
    >
      <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
        <Input
          type="number"
          min={1}
          label="Context window"
          placeholder={`Default (${model.contextWindow})`}
          aria-label="Context window"
          value={contextWindow}
          onChange={(event) => setContextWindow(event.target.value)}
          disabled={saving}
        />
        <Input
          type="number"
          min={1}
          label="Max output tokens"
          placeholder={`Default (${model.maxOutputTokens})`}
          aria-label="Max output tokens"
          value={maxOutputTokens}
          onChange={(event) => setMaxOutputTokens(event.target.value)}
          disabled={saving}
        />

        <label className="flex flex-col gap-1.5">
          <span className="text-xs font-normal text-[var(--ds-text-secondary)]">Tool calling</span>
          <select
            aria-label="Tool calling"
            value={toolCalling}
            onChange={(event) => setToolCalling(event.target.value as TriState)}
            disabled={saving}
            className={selectClass}
          >
            <option
              value="inherit"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              Inherit ({model.supportsToolCalling ? "Yes" : "No"})
            </option>
            <option
              value="true"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              Enabled
            </option>
            <option
              value="false"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              Disabled
            </option>
          </select>
        </label>

        <label className="flex flex-col gap-1.5">
          <span className="text-xs font-normal text-[var(--ds-text-secondary)]">Vision</span>
          <select
            aria-label="Vision"
            value={vision}
            onChange={(event) => setVision(event.target.value as TriState)}
            disabled={saving}
            className={selectClass}
          >
            <option
              value="inherit"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              Inherit ({model.supportsVision ? "Yes" : "No"})
            </option>
            <option
              value="true"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              Enabled
            </option>
            <option
              value="false"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              Disabled
            </option>
          </select>
        </label>

        <label className="flex flex-col gap-1.5 sm:col-span-2">
          <span className="text-xs font-normal text-[var(--ds-text-secondary)]">
            Reasoning wire format
          </span>
          <select
            aria-label="Reasoning wire format"
            value={reasoningWireFormat}
            onChange={(event) => setReasoningWireFormat(event.target.value)}
            disabled={saving}
            className={selectClass}
          >
            {REASONING_WIRE_OPTIONS.map((opt) => (
              <option
                key={opt.value || "inherit"}
                value={opt.value}
                className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
              >
                {opt.label}
              </option>
            ))}
          </select>
        </label>
      </div>

      {error && (
        <div
          role="alert"
          className="rounded-[6px] bg-[var(--ds-danger-bg)] px-2.5 py-1.5 text-xs text-[var(--ds-danger-text)]"
        >
          {error}
        </div>
      )}

      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Button
            variant="primary"
            size="sm"
            data-testid="local-override-save"
            disabled={saving}
            onClick={() => void handleSave()}
          >
            {saving ? "Saving..." : "Save Override"}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            data-testid="local-override-reset"
            disabled={saving}
            onClick={() => void handleReset()}
          >
            <RotateCcw className="h-3 w-3" strokeWidth={1.5} />
            <span>Reset</span>
          </Button>
        </div>

        <Button variant="ghost" size="sm" disabled={saving} onClick={onClose}>
          Close
        </Button>
      </div>
    </div>
  );
}

interface EndpointCardProps {
  discovery: LocalEndpointDiscovery_Serialize;
  onError: (message: string) => void;
}

function EndpointCard({ discovery, onError }: EndpointCardProps) {
  const updateLocalEndpoint = useAppSelector((s) => s.updateLocalEndpoint);
  const deleteLocalEndpoint = useAppSelector((s) => s.deleteLocalEndpoint);

  const [busy, setBusy] = useState(false);
  const [editingModelId, setEditingModelId] = useState<string | null>(null);

  const { endpoint } = discovery;
  const overrideByModel = new Map(discovery.overrides.map((ov) => [ov.modelId, ov]));

  const handleToggleEnabled = async () => {
    setBusy(true);
    try {
      await updateLocalEndpoint(endpoint.id, { enabled: !endpoint.enabled });
    } catch (err) {
      onError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async () => {
    setBusy(true);
    try {
      await deleteLocalEndpoint(endpoint.id);
    } catch (err) {
      onError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const isOnline = endpoint.enabled && discovery.status === "online";

  return (
    <article
      data-testid={`local-endpoint-${endpoint.id}`}
      className="flex flex-col gap-2.5 px-4 py-3.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-[var(--ds-bg-recessed)]">
            <Cpu
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
              strokeWidth={1.5}
            />
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span className="truncate text-[13px] font-semibold text-[var(--ds-text-primary)]">
                {endpoint.name}
              </span>
              <Badge variant="subtle">{presetLabel(endpoint.preset)}</Badge>
              {isOnline ? (
                <Badge
                  data-testid={`local-status-${endpoint.id}`}
                  dotColor="var(--ds-status-green-mid)"
                >
                  Online{discovery.latencyMs !== null ? ` · ${discovery.latencyMs} ms` : ""}
                </Badge>
              ) : (
                <Badge variant="muted" data-testid={`local-status-${endpoint.id}`}>
                  {endpoint.enabled ? "Offline" : "Disabled"}
                </Badge>
              )}
            </div>
            <p className="mt-0.5 font-mono text-[11px] text-[var(--ds-text-muted)]">
              {endpoint.baseUrl}
            </p>
          </div>
        </div>

        <div className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
          <label className="flex cursor-pointer items-center gap-1.5 px-1.5 text-xs text-[var(--ds-text-secondary)]">
            <input
              type="checkbox"
              checked={endpoint.enabled}
              disabled={busy}
              data-testid={`local-toggle-${endpoint.id}`}
              aria-label={`Enable ${endpoint.name}`}
              onChange={() => void handleToggleEnabled()}
              className="h-3.5 w-3.5 rounded-[4px] accent-[var(--ds-accent)]"
            />
            <span>Enabled</span>
          </label>

          <InlineConfirm
            warning="Removes endpoint."
            confirmLabel="Delete"
            confirmAriaLabel={`Confirm delete ${endpoint.name}`}
            confirmTestId={`confirm-local-delete-${endpoint.id}`}
            busy={busy}
            onConfirm={handleDelete}
          >
            {({ arm, disabled }) => (
              <Button
                variant="ghost"
                size="sm"
                data-testid={`local-delete-${endpoint.id}`}
                aria-label={`Delete ${endpoint.name}`}
                disabled={disabled}
                onClick={arm}
              >
                <Trash2 className="h-3 w-3" strokeWidth={1.5} />
                <span>Delete</span>
              </Button>
            )}
          </InlineConfirm>
        </div>
      </div>

      {!isOnline && endpoint.enabled && discovery.error && (
        <p className="text-[11px] text-[var(--ds-text-muted)]">{discovery.error}</p>
      )}

      {discovery.models.length > 0 ? (
        <ul className="ml-1 divide-y divide-[var(--ds-border-color)] border-l border-[var(--ds-border-color)] pl-3">
          {discovery.models.map((model) => {
            const overrideRec = overrideByModel.get(model.modelId);
            const isEditing = editingModelId === model.modelId;
            return (
              <li
                key={model.modelId}
                data-testid={`local-model-${endpoint.id}-${model.modelId}`}
                className="py-2 first:pt-0.5 last:pb-0.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                    <span className="truncate font-mono text-xs text-[var(--ds-text-primary)]">
                      {model.modelId}
                    </span>
                    <Badge variant="subtle">Local · $0</Badge>
                    <Badge variant="default" title={`${model.contextWindow} tokens`}>
                      {formatContextTokens(model.contextWindow)}
                    </Badge>
                    {model.supportsToolCalling && <Badge variant="default">Tools</Badge>}
                    {model.supportsVision && <Badge variant="default">Vision</Badge>}
                    {model.reasoning.type !== "none" && <Badge variant="default">Reasoning</Badge>}
                    {overrideRec && <Badge variant="subtle">Overridden</Badge>}
                  </div>

                  <Button
                    variant="ghost"
                    size="sm"
                    aria-label={`Override metadata for ${model.modelId}`}
                    onClick={() => setEditingModelId(isEditing ? null : model.modelId)}
                  >
                    <SlidersHorizontal className="h-3 w-3" strokeWidth={1.5} />
                    <span>Override</span>
                  </Button>
                </div>

                {isEditing && (
                  <ModelOverrideEditor
                    endpointId={endpoint.id}
                    model={model}
                    existingOverride={overrideRec}
                    onClose={() => setEditingModelId(null)}
                  />
                )}
              </li>
            );
          })}
        </ul>
      ) : isOnline ? (
        <p className="text-xs text-[var(--ds-text-muted)]">
          Endpoint is online, but no models were returned.
        </p>
      ) : null}
    </article>
  );
}

export function LocalModelsSettings() {
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const localLoading = useAppSelector((s) => s.localLoading);
  const discoverLocalEndpoints = useAppSelector((s) => s.discoverLocalEndpoints);
  const createLocalEndpoint = useAppSelector((s) => s.createLocalEndpoint);

  const [customFormOpen, setCustomFormOpen] = useState(false);
  const [customName, setCustomName] = useState("");
  const [customUrl, setCustomUrl] = useState("http://127.0.0.1:8000/v1");
  const [customApiKey, setCustomApiKey] = useState("");
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    discoverLocalEndpoints().catch((err) => {
      if (active) {
        setError(formatError(err));
      }
    });
    return () => {
      active = false;
    };
  }, [discoverLocalEndpoints]);

  const handleAddPreset = async (spec: PresetSpec) => {
    setError(null);
    setCreating(true);
    try {
      await createLocalEndpoint({
        name: spec.name,
        preset: spec.preset,
        baseUrl: spec.baseUrl,
      });
    } catch (err) {
      setError(formatError(err));
    } finally {
      setCreating(false);
    }
  };

  const handleCreateCustom = async () => {
    setError(null);
    setCreating(true);
    try {
      await createLocalEndpoint(
        {
          name: customName,
          preset: "custom",
          baseUrl: customUrl,
        },
        customApiKey,
      );
      setCustomName("");
      setCustomUrl("http://127.0.0.1:8000/v1");
      setCustomApiKey("");
      setCustomFormOpen(false);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setCreating(false);
    }
  };

  const handleRefresh = async () => {
    setError(null);
    try {
      await discoverLocalEndpoints();
    } catch (err) {
      setError(formatError(err));
    }
  };

  return (
    <div className="flex flex-col gap-6" data-testid="local-models-settings">
      <div className="flex flex-wrap items-center gap-2">
        {QUICK_PRESETS.map((spec) => (
          <Button
            key={spec.preset}
            variant="secondary"
            size="sm"
            data-testid={spec.testId}
            disabled={creating}
            onClick={() => void handleAddPreset(spec)}
          >
            <Plus className="h-3 w-3" strokeWidth={1.5} />
            <span>{spec.name}</span>
          </Button>
        ))}

        <Button
          variant="primary"
          size="sm"
          data-testid="local-custom-toggle"
          disabled={creating}
          onClick={() => setCustomFormOpen((prev) => !prev)}
        >
          <Plus className="h-3 w-3" strokeWidth={1.75} />
          <span>Custom Endpoint</span>
        </Button>

        <InfoTooltip
          label="Local Models"
          text="Connect Ollama, LM Studio, llama.cpp, or any OpenAI-compatible server. Local models never fall back to cloud providers."
        />

        <Button
          variant="ghost"
          size="sm"
          data-testid="local-refresh-btn"
          disabled={localLoading}
          onClick={() => void handleRefresh()}
          className="ml-auto"
        >
          <RefreshCw
            className={`h-3 w-3 ${localLoading ? "animate-spin" : ""}`}
            strokeWidth={1.5}
          />
          <span>Refresh Discovery</span>
        </Button>
      </div>

      {customFormOpen && (
        <div
          data-testid="local-custom-form"
          className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4"
        >
          <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
            Add Custom OpenAI-Compatible Endpoint
          </h4>
          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
            <Input
              label="Name"
              placeholder="vLLM / LAN server"
              value={customName}
              onChange={(event) => setCustomName(event.target.value)}
              data-testid="local-custom-name"
              disabled={creating}
            />
            <Input
              label="Base URL"
              placeholder="http://127.0.0.1:8000/v1"
              value={customUrl}
              onChange={(event) => setCustomUrl(event.target.value)}
              data-testid="local-custom-url"
              className="font-mono text-[11px]"
              disabled={creating}
            />
            <div className="sm:col-span-2">
              <Input
                type="password"
                autoComplete="off"
                label="API Key (optional)"
                placeholder="Stored in OS Keychain if provided"
                value={customApiKey}
                onChange={(event) => setCustomApiKey(event.target.value)}
                data-testid="local-custom-api-key"
                disabled={creating}
              />
            </div>
          </div>

          <div className="flex items-center gap-2">
            <Button
              variant="primary"
              size="sm"
              data-testid="local-custom-submit"
              disabled={creating || customName.trim().length === 0 || customUrl.trim().length === 0}
              onClick={() => void handleCreateCustom()}
            >
              {creating ? "Adding..." : "Add Endpoint"}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              disabled={creating}
              onClick={() => setCustomFormOpen(false)}
            >
              Cancel
            </Button>
          </div>
        </div>
      )}

      {error && (
        <div
          role="alert"
          className="rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          {error}
        </div>
      )}

      <div>
        {localDiscoveries.length === 0 ? (
          <div className="rounded-[12px] bg-[var(--ds-bg-surface)] px-4 py-6 text-center text-xs text-[var(--ds-text-muted)]">
            No local or custom endpoints configured yet. Pick a preset above or add a custom
            OpenAI-compatible URL.
          </div>
        ) : (
          <div className="divide-y divide-[var(--ds-border-color)] overflow-hidden rounded-[12px] bg-[var(--ds-bg-surface)]">
            {localDiscoveries.map((discovery) => (
              <EndpointCard key={discovery.endpoint.id} discovery={discovery} onError={setError} />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

import type {
  AttachedImageView,
  CatalogModel_Serialize,
  ContextTier,
  CostReport_Serialize,
  CredentialAccountsOverview,
  CredentialKind,
  DenialKind,
  DoneReason,
  ExternalRuntimeStatus_Serialize,
  FileDiff_Serialize,
  LocalEndpointDiscovery_Serialize,
  McpAppViewSummary_Serialize,
  ModelTier,
  ProviderStatusView_Serialize,
  ReasoningEffort,
  ReasoningSupport,
  SessionSummary,
  SpeedMode,
  SpeedTier,
  SubagentStatus,
  TokenUsage,
} from "../../bindings/tauri";

export const MAX_IMAGE_BYTES = 4 * 1024 * 1024;
export const FILE_DIFF_PREVIEW_MARKER = "\n\n__SERI_FILE_DIFF__";

export type ToolActivityStatus = "running" | "ok" | "error" | "denied";

export interface ToolActivityItem {
  callId: string;
  name: string;
  argumentsJson: string;
  status: ToolActivityStatus;
  outputPreview: string | null;
  outputContent: string | null;
  diff: FileDiff_Serialize | null;
  mcpApp?: McpAppViewSummary_Serialize | null;
  denialKind: DenialKind | null;
  denialReason: string | null;
}

export interface SubagentActivityItem {
  subagentId: string;
  role: string;
  status: SubagentStatus;
  summary: string;
  usage: TokenUsage;
  cost: CostReport_Serialize;
}

export function extractFileDiffFromPreview(raw: string): {
  summary: string;
  diff: FileDiff_Serialize | null;
} {
  const idx = raw.indexOf(FILE_DIFF_PREVIEW_MARKER);
  if (idx === -1) {
    return { summary: raw, diff: null };
  }
  const summary = raw.slice(0, idx);
  const jsonPart = raw.slice(idx + FILE_DIFF_PREVIEW_MARKER.length).trim();
  if (jsonPart.length === 0) {
    return { summary, diff: null };
  }
  try {
    const parsed = JSON.parse(jsonPart) as FileDiff_Serialize;
    if (parsed && typeof parsed.path === "string" && Array.isArray(parsed.hunks)) {
      return { summary, diff: parsed };
    }
  } catch {
    return { summary, diff: null };
  }
  return { summary, diff: null };
}

export const EFFORT_ORDER: readonly ReasoningEffort[] = ["off", "low", "medium", "high", "max"];

export type RouteKind = "local" | "subscription" | "api-key";

export interface AvailableModelOption extends CatalogModel_Serialize {
  credentialId: string | null;
  accountLabel: string | null;
  routeKind: RouteKind;
}

export interface SelectedModel {
  providerId: string;
  modelId: string;
  credentialKind: CredentialKind;
  credentialId: string | null;
  accountLabel: string | null;
  displayName: string;
  contextWindow: number;
  reasoning: ReasoningSupport;
  contextTiers: ContextTier[];
  speedTiers: SpeedTier[];
  modelTier?: ModelTier;
}

export interface ModelExecutionPrefs {
  effort?: ReasoningEffort;
  contextWindow?: number | null;
  speedMode?: SpeedMode;
}

export interface TurnMetadata {
  modelId: string;
  modelDisplayName?: string;
  providerId: string;
  credentialKind: CredentialKind;
  credentialId?: string | null;
  accountLabel?: string | null;
  servedProvider: string | null;
  usage: TokenUsage | null;
  cost: CostReport_Serialize | null;
  latencyMs: number | null;
  reasoning: string;
  doneReason: DoneReason | null;
}

export interface LiveInjectedSegment {
  id: string;
  precedingAssistantText: string;
  precedingReasoning: string;
  precedingToolEvents: ToolActivityItem[];
  precedingDurationMs: number | null;
  userText: string;
  userAttachments: AttachedImageView[];
}

export interface ActiveStreamState {
  turnActive: boolean;
  startedAtMs: number | null;
  text: string;
  reasoning: string;
  warnings: string[];
  lastUsage: TokenUsage | null;
  lastCost: CostReport_Serialize | null;
  servedProvider: string | null;
  latencyMs: number | null;
  doneReason: DoneReason | null;
  errorMessage: string | null;
  optimisticUserText: string | null;
  optimisticAttachments: AttachedImageView[];
  injectedSegments: LiveInjectedSegment[];
}

export interface ModelGroup {
  id: string;
  kind: RouteKind;
  label: string;
  kindTag: string;
  models: AvailableModelOption[];
}

export function createEmptyStreamState(): ActiveStreamState {
  return {
    turnActive: false,
    startedAtMs: null,
    text: "",
    reasoning: "",
    warnings: [],
    lastUsage: null,
    lastCost: null,
    servedProvider: null,
    latencyMs: null,
    doneReason: null,
    errorMessage: null,
    optimisticUserText: null,
    optimisticAttachments: [],
    injectedSegments: [],
  };
}

export function toSelectedModel(
  model: CatalogModel_Serialize & {
    credentialId?: string | null;
    accountLabel?: string | null;
  },
): SelectedModel {
  return {
    providerId: model.providerId,
    modelId: model.modelId,
    credentialKind: model.credentialKind,
    credentialId: model.credentialId ?? null,
    accountLabel: model.accountLabel ?? null,
    displayName: model.displayName,
    contextWindow: model.contextWindow,
    reasoning: model.reasoning,
    contextTiers: [...(model.contextTiers ?? [])],
    speedTiers: [...(model.speedTiers ?? [])],
    modelTier: model.modelTier,
  };
}

export function resolveDefaultContextWindow(model: SelectedModel): number {
  const defaultTier = model.contextTiers.find((tier) => tier.isDefault);
  return defaultTier ? defaultTier.tokens : model.contextWindow;
}

export function clampContextWindow(
  model: SelectedModel | null,
  preferred: number | null | undefined,
): number | null {
  if (!model || model.contextTiers.length <= 1) {
    return null;
  }
  if (preferred !== null && preferred !== undefined) {
    const match = model.contextTiers.find((tier) => tier.tokens === preferred);
    if (match) {
      return match.tokens;
    }
  }
  const defaultTier = model.contextTiers.find((tier) => tier.isDefault);
  return defaultTier ? defaultTier.tokens : (model.contextTiers[0]?.tokens ?? model.contextWindow);
}

export function supportsFastMode(model: Pick<SelectedModel, "speedTiers"> | null): boolean {
  return Boolean(model?.speedTiers.some((tier) => tier.mode === "fast"));
}

export function clampSpeedMode(
  model: SelectedModel | null,
  preferred: SpeedMode | null | undefined,
): SpeedMode {
  if (preferred === "fast" && supportsFastMode(model)) {
    return "fast";
  }
  return "standard";
}

export function effectiveContextWindow(
  model: SelectedModel | null,
  selectedContextWindow: number | null,
): number | null {
  if (!model) {
    return null;
  }
  if (model.contextTiers.length > 1) {
    const clamped = clampContextWindow(model, selectedContextWindow);
    if (clamped !== null) {
      return clamped;
    }
  }
  return model.contextWindow;
}

const EFFORT_LABELS: Record<ReasoningEffort, string> = {
  off: "Off",
  low: "Low",
  medium: "Medium",
  high: "High",
  max: "Max",
};

export function formatEffortLabel(reasoning: ReasoningSupport, effort: ReasoningEffort): string {
  if (reasoning.type === "toggle") {
    return effort === "off" ? "Off" : "Think";
  }
  return EFFORT_LABELS[effort];
}

export function modelHasConfigurableOptions(
  model: Pick<SelectedModel, "reasoning" | "contextTiers" | "speedTiers"> | null,
): boolean {
  if (!model) {
    return false;
  }
  return (
    supportedEffortsFor(model.reasoning).length > 0 ||
    model.contextTiers.length > 1 ||
    supportsFastMode(model)
  );
}

export function resolveModelExecutionState(
  model: SelectedModel | null,
  prefsByKey: Readonly<Record<string, ModelExecutionPrefs>>,
  fallbackEffort: ReasoningEffort = "medium",
  sessionEffortOverride?: ReasoningEffort | null,
): {
  selectedEffort: ReasoningEffort;
  selectedContextWindow: number | null;
  selectedSpeedMode: SpeedMode;
} {
  if (!model) {
    return {
      selectedEffort: fallbackEffort,
      selectedContextWindow: null,
      selectedSpeedMode: "standard",
    };
  }
  const saved = prefsByKey[modelKey(model)];
  const requestedEffort =
    sessionEffortOverride ??
    saved?.effort ??
    (fallbackEffort === "off" ? "medium" : fallbackEffort);
  return {
    selectedEffort: clampReasoningEffort(model.reasoning, requestedEffort),
    selectedContextWindow: clampContextWindow(model, saved?.contextWindow),
    selectedSpeedMode: clampSpeedMode(model, saved?.speedMode),
  };
}

export function formatModelOptionSummary(
  model: Pick<SelectedModel, "reasoning" | "contextTiers" | "speedTiers">,
  effort: ReasoningEffort,
  contextWindow: number | null,
  speedMode: SpeedMode,
  options?: { includeContext?: boolean; includeFast?: boolean },
): string | null {
  const parts: string[] = [];
  if (supportedEffortsFor(model.reasoning).length > 0) {
    parts.push(formatEffortLabel(model.reasoning, clampReasoningEffort(model.reasoning, effort)));
  }
  if (options?.includeContext && model.contextTiers.length > 1) {
    const activeTier =
      model.contextTiers.find((tier) => tier.tokens === contextWindow) ??
      model.contextTiers.find((tier) => tier.isDefault) ??
      model.contextTiers[0];
    if (activeTier) {
      parts.push(activeTier.label);
    }
  }
  if (options?.includeFast && supportsFastMode(model) && speedMode === "fast") {
    parts.push("Fast");
  }
  return parts.length > 0 ? parts.join(" · ") : null;
}

function vendorFamilyKey(providerId: string): string {
  if (providerId === "codex-app-server" || providerId === "openai") return "openai";
  if (providerId === "grok-acp" || providerId === "xai") return "xai";
  if (providerId === "antigravity-acp" || providerId === "gemini-acp" || providerId === "google") {
    return "google";
  }
  if (providerId === "claude-cli" || providerId === "anthropic") return "anthropic";
  return providerId;
}

export function shouldShowTriggerAccountLabel(
  availableModels: readonly AvailableModelOption[],
  selectedModel: Pick<SelectedModel, "providerId" | "credentialKind">,
): boolean {
  const accountKeys = new Set<string>();
  const targetFamily = vendorFamilyKey(selectedModel.providerId);
  for (const model of availableModels) {
    if (selectedModel.credentialKind === "local") {
      if (model.credentialKind === "local") {
        accountKeys.add(model.providerId);
      }
    } else if (vendorFamilyKey(model.providerId) === targetFamily) {
      accountKeys.add(
        `${model.credentialKind}::${model.providerId}::${model.credentialId ?? "default"}`,
      );
    }
  }
  return accountKeys.size > 1;
}

export const AUTO_ENABLE_API_MODEL_LIMIT = 8;

export function modelKey(model: {
  providerId: string;
  modelId: string;
  credentialKind: CredentialKind;
  credentialId?: string | null;
}): string {
  return `${model.credentialKind}::${model.providerId}::${model.credentialId ?? "default"}::${model.modelId}`;
}

export function routeModelKey(model: {
  providerId: string;
  modelId: string;
  credentialKind: CredentialKind;
}): string {
  return `${model.credentialKind}::${model.providerId}::${model.modelId}`;
}

function routeBucketKey(model: { providerId: string; credentialKind: CredentialKind }): string {
  return `${model.credentialKind}::${model.providerId}`;
}

export function countDistinctModelsPerRoute(
  availableModels: readonly Pick<
    AvailableModelOption,
    "credentialKind" | "providerId" | "modelId"
  >[],
): Map<string, number> {
  const seenPerRoute = new Map<string, Set<string>>();
  for (const model of availableModels) {
    const bucket = routeBucketKey(model);
    let set = seenPerRoute.get(bucket);
    if (!set) {
      set = new Set<string>();
      seenPerRoute.set(bucket, set);
    }
    set.add(model.modelId);
  }
  const counts = new Map<string, number>();
  for (const [bucket, set] of seenPerRoute) {
    counts.set(bucket, set.size);
  }
  return counts;
}

export function isModelEnabledByDefault(
  model: Pick<AvailableModelOption, "credentialKind">,
  routeModelCount: number,
): boolean {
  if (model.credentialKind === "subscription" || model.credentialKind === "local") {
    return true;
  }
  return routeModelCount <= AUTO_ENABLE_API_MODEL_LIMIT;
}

export function isModelVisibleInSwitcher(
  model: Pick<AvailableModelOption, "credentialKind" | "providerId" | "modelId">,
  visibilityOverrides: Readonly<Record<string, boolean>>,
  routeModelCount: number,
): boolean {
  const override = visibilityOverrides[routeModelKey(model)];
  if (typeof override === "boolean") {
    return override;
  }
  return isModelEnabledByDefault(model, routeModelCount);
}

export function getVisibleCatalogModels(
  availableModels: readonly AvailableModelOption[],
  visibilityOverrides: Readonly<Record<string, boolean>>,
): AvailableModelOption[] {
  const routeCounts = countDistinctModelsPerRoute(availableModels);
  return availableModels.filter((model) =>
    isModelVisibleInSwitcher(
      model,
      visibilityOverrides,
      routeCounts.get(routeBucketKey(model)) ?? 0,
    ),
  );
}

export interface CuratableRouteModel {
  key: string;
  model: AvailableModelOption;
  enabled: boolean;
  routeModelCount: number;
  accountLabels: string[];
}

export function listCuratableRouteModels(
  availableModels: readonly AvailableModelOption[],
  visibilityOverrides: Readonly<Record<string, boolean>>,
): CuratableRouteModel[] {
  const routeCounts = countDistinctModelsPerRoute(availableModels);
  const byKey = new Map<string, CuratableRouteModel>();
  const ordered: CuratableRouteModel[] = [];
  for (const model of availableModels) {
    const key = routeModelKey(model);
    const existing = byKey.get(key);
    if (existing) {
      if (model.accountLabel && !existing.accountLabels.includes(model.accountLabel)) {
        existing.accountLabels.push(model.accountLabel);
      }
      continue;
    }
    const routeModelCount = routeCounts.get(routeBucketKey(model)) ?? 0;
    const entry: CuratableRouteModel = {
      key,
      model,
      enabled: isModelVisibleInSwitcher(model, visibilityOverrides, routeModelCount),
      routeModelCount,
      accountLabels: model.accountLabel ? [model.accountLabel] : [],
    };
    byKey.set(key, entry);
    ordered.push(entry);
  }
  return ordered;
}

export function supportedEffortsFor(reasoning: ReasoningSupport): ReasoningEffort[] {
  if (reasoning.type === "none") {
    return [];
  }
  if (reasoning.type === "toggle") {
    return ["off", "medium"];
  }
  return EFFORT_ORDER.filter((effort) => reasoning.values.includes(effort));
}

export function clampReasoningEffort(
  reasoning: ReasoningSupport,
  requested: ReasoningEffort,
): ReasoningEffort {
  const supported = supportedEffortsFor(reasoning);
  if (supported.length === 0) {
    return "off";
  }
  if (supported.includes(requested)) {
    return requested;
  }
  if (reasoning.type === "toggle") {
    return requested === "off" ? "off" : "medium";
  }
  const targetIdx = EFFORT_ORDER.indexOf(requested);
  let best = supported[0] ?? "medium";
  let bestDist = Number.POSITIVE_INFINITY;
  for (const candidate of supported) {
    const dist = Math.abs(EFFORT_ORDER.indexOf(candidate) - targetIdx);
    if (dist < bestDist) {
      best = candidate;
      bestDist = dist;
    }
  }
  return best;
}

export function effortToRequestParam(
  reasoning: ReasoningSupport,
  effort: ReasoningEffort,
): ReasoningEffort | null {
  if (reasoning.type === "none") {
    return null;
  }
  return clampReasoningEffort(reasoning, effort);
}

export const ANTIGRAVITY_ACP_PROVIDER_ID = "antigravity-acp";
export const GROK_ACP_PROVIDER_ID = "grok-acp";
export const CODEX_APP_SERVER_PROVIDER_ID = "codex-app-server";
export const GEMINI_ACP_PROVIDER_ID = "gemini-acp";
export const KIRO_ACP_PROVIDER_ID = "kiro-acp";
export const QWEN_ACP_PROVIDER_ID = "qwen-acp";
export const OPENCODE_ACP_PROVIDER_ID = "opencode-acp";
export const CLAUDE_CLI_PROVIDER_ID = "claude-cli";
export const CUSTOM_ACP_PROVIDER_PREFIX = "custom-acp:";

export function isExternalRuntimeProviderId(providerId: string): boolean {
  return (
    providerId === ANTIGRAVITY_ACP_PROVIDER_ID ||
    providerId === GROK_ACP_PROVIDER_ID ||
    providerId === CODEX_APP_SERVER_PROVIDER_ID ||
    providerId === GEMINI_ACP_PROVIDER_ID ||
    providerId === KIRO_ACP_PROVIDER_ID ||
    providerId === QWEN_ACP_PROVIDER_ID ||
    providerId === OPENCODE_ACP_PROVIDER_ID ||
    providerId === CLAUDE_CLI_PROVIDER_ID ||
    providerId.startsWith(CUSTOM_ACP_PROVIDER_PREFIX)
  );
}

export function externalRuntimeSessionBadge(providerId: string | null | undefined): {
  label: string;
  title: string;
} {
  switch (providerId) {
    case CODEX_APP_SERVER_PROVIDER_ID:
      return { label: "Codex", title: "Powered by OpenAI Codex App-Server" };
    case CLAUDE_CLI_PROVIDER_ID:
      return { label: "Claude CLI", title: "Powered by official Claude Code CLI (commercial)" };
    case GROK_ACP_PROVIDER_ID:
      return { label: "ACP", title: "Powered by Grok Build official ACP runtime" };
    case GEMINI_ACP_PROVIDER_ID:
      return { label: "ACP", title: "Powered by Google Gemini CLI official ACP runtime" };
    case KIRO_ACP_PROVIDER_ID:
      return { label: "ACP", title: "Powered by AWS Kiro CLI official ACP runtime" };
    case QWEN_ACP_PROVIDER_ID:
      return { label: "ACP", title: "Powered by Qwen Code official ACP runtime" };
    case OPENCODE_ACP_PROVIDER_ID:
      return { label: "ACP", title: "Powered by OpenCode official ACP runtime" };
    case ANTIGRAVITY_ACP_PROVIDER_ID:
      return { label: "ACP", title: "Powered by Google Antigravity official ACP runtime" };
    default:
      if (providerId?.startsWith(CUSTOM_ACP_PROVIDER_PREFIX)) {
        return { label: "ACP", title: "Powered by Custom ACP agent" };
      }
      return { label: "ACP", title: "Powered by official ACP runtime" };
  }
}

export function isExternalRuntimeModel(model: { providerId: string }): boolean {
  return isExternalRuntimeProviderId(model.providerId);
}

function buildProviderStatusMap(
  providerStatuses?: readonly ProviderStatusView_Serialize[],
): Map<string, ProviderStatusView_Serialize> {
  const map = new Map<string, ProviderStatusView_Serialize>();
  if (providerStatuses) {
    for (const status of providerStatuses) {
      map.set(status.id, status);
    }
  }
  return map;
}

function buildLocalEndpointNameMap(
  localDiscoveries?: readonly LocalEndpointDiscovery_Serialize[],
): Map<string, string> {
  const map = new Map<string, string>();
  if (localDiscoveries) {
    for (const discovery of localDiscoveries) {
      map.set(discovery.endpoint.id, discovery.endpoint.name);
    }
  }
  return map;
}

function buildExternalRuntimeByProviderMap(
  externalRuntimes?: readonly ExternalRuntimeStatus_Serialize[] | null,
): Map<string, ExternalRuntimeStatus_Serialize> {
  const map = new Map<string, ExternalRuntimeStatus_Serialize>();
  if (externalRuntimes) {
    for (const runtime of externalRuntimes) {
      map.set(runtime.providerId, runtime);
    }
  }
  return map;
}

function isModelRouteAvailableIndexed(
  model: CatalogModel_Serialize,
  providerStatusById: ReadonlyMap<string, ProviderStatusView_Serialize>,
  runtimeByProvider: ReadonlyMap<string, ExternalRuntimeStatus_Serialize>,
): boolean {
  if (model.credentialKind === "local") {
    return true;
  }
  if (model.credentialKind === "subscription" || isExternalRuntimeProviderId(model.providerId)) {
    const runtime = runtimeByProvider.get(model.providerId);
    if (!runtime) {
      return isExternalRuntimeProviderId(model.providerId);
    }
    return (
      runtime.authenticated ||
      runtime.accounts.some((acc) => acc.authenticated) ||
      (runtime.binaryFound && runtime.cachedModelCount > 0)
    );
  }
  const provider = providerStatusById.get(model.providerId);
  return Boolean(provider?.configured);
}

export function isModelRouteAvailable(
  model: CatalogModel_Serialize,
  providerStatuses: readonly ProviderStatusView_Serialize[],
  externalRuntimes: readonly ExternalRuntimeStatus_Serialize[] | null,
): boolean {
  return isModelRouteAvailableIndexed(
    model,
    buildProviderStatusMap(providerStatuses),
    buildExternalRuntimeByProviderMap(externalRuntimes),
  );
}

function shortProviderDisplayName(
  providerId: string,
  providerStatusById?: ReadonlyMap<string, ProviderStatusView_Serialize>,
): string {
  const fromStatus = providerStatusById?.get(providerId)?.displayName;
  if (fromStatus) {
    return fromStatus;
  }
  const labels: Record<string, string> = {
    anthropic: "Anthropic",
    openai: "OpenAI",
    google: "Google",
    xai: "xAI",
    groq: "Groq",
    openrouter: "OpenRouter",
    vercel: "Vercel",
  };
  return labels[providerId] ?? providerId;
}

export function subscriptionServiceName(providerId: string): string {
  if (providerId === GROK_ACP_PROVIDER_ID || providerId === "xai") return "Grok Build";
  if (providerId === CODEX_APP_SERVER_PROVIDER_ID || providerId === "openai") return "ChatGPT";
  if (providerId === ANTIGRAVITY_ACP_PROVIDER_ID) return "Google Antigravity";
  if (providerId === GEMINI_ACP_PROVIDER_ID) return "Google Gemini CLI";
  if (providerId === KIRO_ACP_PROVIDER_ID) return "AWS Kiro CLI";
  if (providerId === QWEN_ACP_PROVIDER_ID) return "Qwen Code";
  if (providerId === OPENCODE_ACP_PROVIDER_ID) return "OpenCode";
  if (providerId === CLAUDE_CLI_PROVIDER_ID) return "Claude Code (CLI)";
  if (providerId.startsWith(CUSTOM_ACP_PROVIDER_PREFIX)) {
    return providerId.slice(CUSTOM_ACP_PROVIDER_PREFIX.length);
  }
  return shortProviderDisplayName(providerId);
}

function formatExternalAccountLabel(
  runtime: ExternalRuntimeStatus_Serialize,
  accountLabel: string,
): string {
  const trimmed = accountLabel.trim();
  if (!runtime.supportsMultipleAccounts || trimmed.length === 0) {
    return runtime.displayName;
  }
  if (trimmed.toLowerCase().startsWith(runtime.displayName.toLowerCase())) {
    return trimmed;
  }
  return `${runtime.displayName} · ${trimmed}`;
}

export function getAvailableCatalogModels(
  catalogModels: readonly CatalogModel_Serialize[],
  providerStatuses: readonly ProviderStatusView_Serialize[],
  externalRuntimes: readonly ExternalRuntimeStatus_Serialize[] | null,
  credentialAccounts?: CredentialAccountsOverview | null,
  localDiscoveries?: readonly LocalEndpointDiscovery_Serialize[],
): AvailableModelOption[] {
  const seen = new Set<string>();
  const available: AvailableModelOption[] = [];
  const pushUnique = (option: AvailableModelOption) => {
    const key = modelKey(option);
    if (seen.has(key)) {
      return;
    }
    seen.add(key);
    available.push(option);
  };

  const localEndpointNameById = buildLocalEndpointNameMap(localDiscoveries);
  const runtimeByProvider = buildExternalRuntimeByProviderMap(externalRuntimes);
  const providerStatusById = buildProviderStatusMap(providerStatuses);

  const subModelsByProvider = new Map<string, CatalogModel_Serialize[]>();
  const localModels: CatalogModel_Serialize[] = [];
  const apiKeyModelsByProvider = new Map<string, CatalogModel_Serialize[]>();

  for (const model of catalogModels) {
    if (model.credentialKind === "local") {
      localModels.push(model);
    } else if (
      model.credentialKind === "subscription" ||
      isExternalRuntimeProviderId(model.providerId)
    ) {
      let bucket = subModelsByProvider.get(model.providerId);
      if (!bucket) {
        bucket = [];
        subModelsByProvider.set(model.providerId, bucket);
      }
      bucket.push(model);
    } else if (model.credentialKind === "apiKey") {
      let bucket = apiKeyModelsByProvider.get(model.providerId);
      if (!bucket) {
        bucket = [];
        apiKeyModelsByProvider.set(model.providerId, bucket);
      }
      bucket.push(model);
    }
  }

  for (const [providerId, modelsForProvider] of subModelsByProvider) {
    const runtime = runtimeByProvider.get(providerId);
    if (runtime) {
      const authenticatedAccounts = runtime.accounts.filter((acc) => acc.authenticated);
      const activeAccounts =
        authenticatedAccounts.length > 0
          ? authenticatedAccounts
          : runtime.binaryFound && runtime.cachedModelCount > 0
            ? runtime.accounts.filter((acc) => acc.isDefault).slice(0, 1)
            : [];
      const accountsToEmit =
        activeAccounts.length > 0
          ? activeAccounts
          : runtime.binaryFound && runtime.cachedModelCount > 0 && runtime.accounts.length > 0
            ? [runtime.accounts[0]]
            : [];
      for (const acc of accountsToEmit) {
        if (!acc) continue;
        const label = formatExternalAccountLabel(runtime, acc.label);
        const credentialId = runtime.supportsMultipleAccounts ? acc.id : null;
        for (const model of modelsForProvider) {
          pushUnique({
            ...model,
            credentialKind: "subscription",
            credentialId,
            accountLabel: label,
            routeKind: "subscription",
          });
        }
      }
    } else if (isExternalRuntimeProviderId(providerId)) {
      const serviceLabel = subscriptionServiceName(providerId);
      for (const model of modelsForProvider) {
        pushUnique({
          ...model,
          credentialKind: "subscription",
          credentialId: null,
          accountLabel: serviceLabel,
          routeKind: "subscription",
        });
      }
    }
  }

  for (const model of localModels) {
    const endpointName = localEndpointNameById.get(model.providerId) ?? null;
    pushUnique({
      ...model,
      credentialKind: "local",
      credentialId: null,
      accountLabel: endpointName,
      routeKind: "local",
    });
  }

  if (credentialAccounts) {
    for (const acc of credentialAccounts.apiKeys) {
      const modelsForProvider = apiKeyModelsByProvider.get(acc.providerId);
      if (!modelsForProvider) continue;
      for (const model of modelsForProvider) {
        pushUnique({
          ...model,
          credentialKind: "apiKey",
          credentialId: acc.id,
          accountLabel: acc.label,
          routeKind: "api-key",
        });
      }
    }
  } else {
    for (const [providerId, modelsForProvider] of apiKeyModelsByProvider) {
      if (!providerStatusById.get(providerId)?.configured) continue;
      for (const model of modelsForProvider) {
        pushUnique({
          ...model,
          credentialKind: "apiKey",
          credentialId: null,
          accountLabel: null,
          routeKind: "api-key",
        });
      }
    }
  }

  return available;
}

export function groupAvailableModels(
  models: readonly AvailableModelOption[],
  providerStatuses: readonly ProviderStatusView_Serialize[],
): ModelGroup[] {
  const providerStatusById = buildProviderStatusMap(providerStatuses);
  const groupsById = new Map<string, ModelGroup>();
  const orderedIds: string[] = [];

  const appendToGroup = (
    id: string,
    kind: RouteKind,
    label: string,
    kindTag: string,
    model: AvailableModelOption,
  ) => {
    let group = groupsById.get(id);
    if (!group) {
      group = { id, kind, label, kindTag, models: [] };
      groupsById.set(id, group);
      orderedIds.push(id);
    }
    group.models.push(model);
  };

  for (const model of models) {
    if (model.routeKind === "subscription") {
      const kindTag =
        model.providerId === CODEX_APP_SERVER_PROVIDER_ID
          ? "Codex"
          : model.providerId === CLAUDE_CLI_PROVIDER_ID
            ? "Claude CLI"
            : isExternalRuntimeProviderId(model.providerId)
              ? "ACP"
              : "Sub";
      const label = model.accountLabel ?? subscriptionServiceName(model.providerId);
      appendToGroup(
        `sub::${model.providerId}::${model.credentialId ?? "default"}`,
        "subscription",
        label,
        kindTag,
        model,
      );
    } else if (model.routeKind === "local") {
      const label = model.accountLabel ?? "Local Models";
      appendToGroup(
        model.accountLabel ? `local::${model.providerId}` : "local",
        "local",
        label,
        "Local",
        model,
      );
    } else {
      const label =
        model.accountLabel ?? shortProviderDisplayName(model.providerId, providerStatusById);
      appendToGroup(
        `api::${model.providerId}::${model.credentialId ?? "default"}`,
        "api-key",
        label,
        "API",
        model,
      );
    }
  }

  const kindOrder: Record<RouteKind, number> = {
    subscription: 0,
    local: 1,
    "api-key": 2,
  };

  return orderedIds
    .map((id) => groupsById.get(id))
    .filter((group): group is ModelGroup => Boolean(group))
    .sort((a, b) => kindOrder[a.kind] - kindOrder[b.kind]);
}

export function resolveSelectedModelForSession(
  availableModels: readonly AvailableModelOption[],
  current: SelectedModel | null,
  session: Pick<
    SessionSummary,
    "modelProvider" | "modelId" | "credentialKind" | "credentialId"
  > | null,
): SelectedModel | null {
  if (session?.modelProvider && session.modelId) {
    const pinnedCredentialId = session.credentialId ?? null;
    if (
      current &&
      current.providerId === session.modelProvider &&
      current.modelId === session.modelId &&
      (!session.credentialKind || current.credentialKind === session.credentialKind) &&
      (!pinnedCredentialId || current.credentialId === pinnedCredentialId)
    ) {
      const exactCurrent = availableModels.find((m) => modelKey(m) === modelKey(current));
      if (exactCurrent) {
        return toSelectedModel(exactCurrent);
      }
    }
    if (pinnedCredentialId) {
      const exactCredentialMatch = availableModels.find(
        (m) =>
          m.providerId === session.modelProvider &&
          m.modelId === session.modelId &&
          (!session.credentialKind || m.credentialKind === session.credentialKind) &&
          m.credentialId === pinnedCredentialId,
      );
      if (exactCredentialMatch) {
        return toSelectedModel(exactCredentialMatch);
      }
    }
    const match = availableModels.find(
      (m) =>
        m.providerId === session.modelProvider &&
        m.modelId === session.modelId &&
        (!session.credentialKind || m.credentialKind === session.credentialKind),
    );
    if (match) {
      return toSelectedModel(match);
    }
  }

  if (current) {
    const stillAvailable = availableModels.find((m) => modelKey(m) === modelKey(current));
    if (stillAvailable) {
      return toSelectedModel(stillAvailable);
    }
  }

  const first = availableModels[0];
  return first ? toSelectedModel(first) : null;
}

export function routePillClassName(credentialKind: CredentialKind): string {
  if (credentialKind === "subscription") {
    return "ds-border bg-[var(--ds-accent-soft)] text-[var(--ds-accent)]";
  }
  if (credentialKind === "apiKey") {
    return "ds-border bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]";
  }
  return "ds-border bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)]";
}

export function formatAccountTriggerLabel(model: {
  providerId: string;
  credentialKind: CredentialKind;
  accountLabel?: string | null;
}): string {
  if (model.accountLabel && model.accountLabel.trim().length > 0) {
    return model.accountLabel;
  }
  if (model.credentialKind === "subscription") {
    return subscriptionServiceName(model.providerId);
  }
  if (model.credentialKind === "local") {
    return "Local";
  }
  return shortProviderDisplayName(model.providerId);
}

export function formatAccountRoutePill(model: {
  providerId: string;
  credentialKind: CredentialKind;
  accountLabel?: string | null;
}): string {
  if (model.providerId === ANTIGRAVITY_ACP_PROVIDER_ID) {
    return "Antigravity · ACP";
  }
  if (model.providerId === GROK_ACP_PROVIDER_ID) {
    return model.accountLabel ? `${model.accountLabel} · ACP` : "Grok Build · ACP";
  }
  if (model.providerId === CODEX_APP_SERVER_PROVIDER_ID) {
    return model.accountLabel ? `${model.accountLabel} · Codex` : "ChatGPT · Codex";
  }
  if (model.credentialKind === "subscription") {
    return model.accountLabel
      ? `Sub · ${model.accountLabel}`
      : `Sub · ${subscriptionServiceName(model.providerId)}`;
  }
  if (model.credentialKind === "local") {
    return model.accountLabel ? `Local · ${model.accountLabel}` : "Local · $0";
  }
  return model.accountLabel
    ? `API · ${model.accountLabel}`
    : `API · ${shortProviderDisplayName(model.providerId)}`;
}

export function formatRouteLabel(
  providerId: string,
  credentialKind: CredentialKind,
  providerStatuses: readonly ProviderStatusView_Serialize[],
  localDiscoveries: readonly LocalEndpointDiscovery_Serialize[],
  accountLabel?: string | null,
): string {
  if (credentialKind === "subscription") {
    const service = subscriptionServiceName(providerId);
    if (accountLabel?.toLowerCase().startsWith(service.toLowerCase())) {
      return accountLabel;
    }
    const base = `${service} Sub`;
    return accountLabel ? `${base} · ${accountLabel}` : base;
  }
  if (credentialKind === "local") {
    const ep = localDiscoveries.find((d) => d.endpoint.id === providerId);
    const name = accountLabel ?? ep?.endpoint.name ?? null;
    return name ? `${name} · Local · $0` : "Local · $0";
  }
  const name = shortProviderDisplayName(providerId, buildProviderStatusMap(providerStatuses));
  return accountLabel ? `${name} API · ${accountLabel}` : `${name} API`;
}

export function formatShortRouteBadge(
  providerId: string,
  credentialKind: CredentialKind,
  accountLabel?: string | null,
): string {
  if (credentialKind === "subscription") {
    const service = subscriptionServiceName(providerId);
    if (accountLabel?.toLowerCase().startsWith(service.toLowerCase())) {
      return accountLabel;
    }
    const base = `${service} Sub`;
    return accountLabel ? `${base} · ${accountLabel}` : base;
  }
  if (credentialKind === "local") {
    return accountLabel ? `Local · ${accountLabel}` : "Local · $0";
  }
  const base = shortProviderDisplayName(providerId);
  return accountLabel ? `${base} · ${accountLabel}` : base;
}

export function formatTokenCount(tokens: number): string {
  if (tokens >= 1_000_000) {
    return `${(tokens / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
  }
  if (tokens >= 1_000) {
    return `${(tokens / 1_000).toFixed(1).replace(/\.0$/, "")}k`;
  }
  return String(tokens);
}

export function formatLatency(ms: number): string {
  if (ms >= 1_000) {
    return `${(ms / 1_000).toFixed(1)}s`;
  }
  return `${Math.round(ms)}ms`;
}

export function formatCostReport(cost: CostReport_Serialize | null): string | null {
  if (!cost) {
    return null;
  }
  if (cost.status === "local") {
    return "$0 · Local";
  }
  if (cost.status === "included") {
    return "Included";
  }
  if (cost.amountUsd !== null && Number.isFinite(cost.amountUsd)) {
    if (cost.amountUsd === 0) {
      return "$0.00";
    }
    const prefix = cost.status === "estimated" ? "~$" : "$";
    if (cost.amountUsd < 0.01) {
      return `${prefix}${cost.amountUsd.toFixed(4)}`;
    }
    return `${prefix}${cost.amountUsd.toFixed(3)}`;
  }
  return null;
}

export function readFileAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === "string") {
        resolve(reader.result);
      } else {
        reject(new Error("Failed to read image file."));
      }
    };
    reader.onerror = () => {
      reject(new Error("Failed to read image file."));
    };
    reader.readAsDataURL(file);
  });
}

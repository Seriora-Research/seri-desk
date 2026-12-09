import type {
  AttachedImageView,
  CatalogModel_Serialize,
  CostReport_Serialize,
  CredentialKind,
  DenialKind,
  DoneReason,
  FileDiff_Serialize,
  LocalEndpointDiscovery_Serialize,
  ProviderStatusView_Serialize,
  ReasoningEffort,
  ReasoningSupport,
  SessionSummary,
  SubagentStatus,
  SubscriptionsOverview_Serialize,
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

export interface SelectedModel {
  providerId: string;
  modelId: string;
  credentialKind: CredentialKind;
  displayName: string;
  contextWindow: number;
  reasoning: ReasoningSupport;
}

export interface TurnMetadata {
  modelId: string;
  providerId: string;
  credentialKind: CredentialKind;
  servedProvider: string | null;
  usage: TokenUsage | null;
  cost: CostReport_Serialize | null;
  latencyMs: number | null;
  reasoning: string;
  doneReason: DoneReason | null;
}

export interface ActiveStreamState {
  turnActive: boolean;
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
}

export type ModelGroupId = "subscriptions" | "local" | "byok" | "aggregators";

export interface ModelGroup {
  id: ModelGroupId;
  label: string;
  models: CatalogModel_Serialize[];
}

export function createEmptyStreamState(): ActiveStreamState {
  return {
    turnActive: false,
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
  };
}

export function toSelectedModel(model: CatalogModel_Serialize): SelectedModel {
  return {
    providerId: model.providerId,
    modelId: model.modelId,
    credentialKind: model.credentialKind,
    displayName: model.displayName,
    contextWindow: model.contextWindow,
    reasoning: model.reasoning,
  };
}

export function modelKey(model: {
  providerId: string;
  modelId: string;
  credentialKind: CredentialKind;
}): string {
  return `${model.credentialKind}::${model.providerId}::${model.modelId}`;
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

export function isModelRouteAvailable(
  model: CatalogModel_Serialize,
  providerStatuses: readonly ProviderStatusView_Serialize[],
  subscriptionsOverview: SubscriptionsOverview_Serialize | null,
): boolean {
  if (model.credentialKind === "local") {
    return true;
  }
  const provider = providerStatuses.find((p) => p.id === model.providerId);
  if (model.credentialKind === "subscription") {
    if (model.providerId === "xai") {
      return Boolean(subscriptionsOverview?.grok.connected || provider?.shadowedBySubscription);
    }
    if (model.providerId === "openai") {
      return Boolean(subscriptionsOverview?.codex.connected || provider?.shadowedBySubscription);
    }
    return Boolean(provider?.shadowedBySubscription);
  }
  return Boolean(provider?.configured);
}

export function getAvailableCatalogModels(
  catalogModels: readonly CatalogModel_Serialize[],
  providerStatuses: readonly ProviderStatusView_Serialize[],
  subscriptionsOverview: SubscriptionsOverview_Serialize | null,
): CatalogModel_Serialize[] {
  const seen = new Set<string>();
  const available: CatalogModel_Serialize[] = [];
  for (const model of catalogModels) {
    if (!isModelRouteAvailable(model, providerStatuses, subscriptionsOverview)) {
      continue;
    }
    const key = modelKey(model);
    if (seen.has(key)) {
      continue;
    }
    seen.add(key);
    available.push(model);
  }
  return available;
}

export function groupAvailableModels(
  models: readonly CatalogModel_Serialize[],
  providerStatuses: readonly ProviderStatusView_Serialize[],
): ModelGroup[] {
  const providerKindById = new Map(providerStatuses.map((p) => [p.id, p.kind]));

  const subscriptions: CatalogModel_Serialize[] = [];
  const local: CatalogModel_Serialize[] = [];
  const byok: CatalogModel_Serialize[] = [];
  const aggregators: CatalogModel_Serialize[] = [];

  for (const model of models) {
    if (model.credentialKind === "subscription") {
      subscriptions.push(model);
    } else if (model.credentialKind === "local") {
      local.push(model);
    } else {
      const kind = providerKindById.get(model.providerId);
      if (
        kind === "aggregator" ||
        model.providerId === "openrouter" ||
        model.providerId === "vercel"
      ) {
        aggregators.push(model);
      } else {
        byok.push(model);
      }
    }
  }

  const groups: ModelGroup[] = [];
  if (subscriptions.length > 0) {
    groups.push({ id: "subscriptions", label: "Subscriptions", models: subscriptions });
  }
  if (local.length > 0) {
    groups.push({ id: "local", label: "Local", models: local });
  }
  if (byok.length > 0) {
    groups.push({ id: "byok", label: "BYOK", models: byok });
  }
  if (aggregators.length > 0) {
    groups.push({ id: "aggregators", label: "Aggregators", models: aggregators });
  }
  return groups;
}

export function resolveSelectedModelForSession(
  availableModels: readonly CatalogModel_Serialize[],
  current: SelectedModel | null,
  session: SessionSummary | null,
): SelectedModel | null {
  if (session?.modelProvider && session.modelId) {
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

export function formatRouteLabel(
  providerId: string,
  credentialKind: CredentialKind,
  providerStatuses: readonly ProviderStatusView_Serialize[],
  localDiscoveries: readonly LocalEndpointDiscovery_Serialize[],
): string {
  if (credentialKind === "subscription") {
    if (providerId === "xai") return "Grok Sub";
    if (providerId === "openai") return "ChatGPT Sub";
    return `${providerId} Sub`;
  }
  if (credentialKind === "local") {
    const ep = localDiscoveries.find((d) => d.endpoint.id === providerId);
    return ep ? `${ep.endpoint.name} · Local · $0` : "Local · $0";
  }
  const provider = providerStatuses.find((p) => p.id === providerId);
  return provider?.displayName ?? providerId;
}

export function formatShortRouteBadge(providerId: string, credentialKind: CredentialKind): string {
  if (credentialKind === "subscription") {
    if (providerId === "xai") return "Grok Sub";
    if (providerId === "openai") return "ChatGPT Sub";
    return "Sub";
  }
  if (credentialKind === "local") {
    return "Local · $0";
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

import type {
  ArenaContenderSpec_Deserialize,
  ArenaDefaultsConfig_Serialize,
  CredentialKind,
} from "../../bindings/tauri";
import type { AvailableModelOption, SelectedModel } from "../chat/chatModels";

export interface ArenaModelRef {
  providerId: string;
  modelId: string;
  credentialKind: CredentialKind;
  credentialId?: string | null;
  accountLabel?: string | null;
  displayName?: string;
}

export function catalogModelKey(m: ArenaModelRef): string {
  return `${m.credentialKind}::${m.credentialId ?? "default"}::${m.providerId}::${m.modelId}`;
}

export function modelToContenderSpec(m: ArenaModelRef): ArenaContenderSpec_Deserialize {
  const baseName = m.displayName || m.modelId;
  const redundantAccount =
    !m.accountLabel ||
    m.accountLabel.toLowerCase().includes("antigravity") ||
    baseName.toLowerCase().includes(m.accountLabel.toLowerCase());
  return {
    label: redundantAccount ? baseName : `${baseName} · ${m.accountLabel}`,
    providerId: m.providerId,
    modelId: m.modelId,
    credentialKind: m.credentialKind,
    credentialId: m.credentialId ?? null,
    reasoningEffort: null,
  };
}

export function formatProviderBadge(m: AvailableModelOption): string {
  if (m.providerId === "antigravity-acp") {
    return "Antigravity";
  }
  if (m.providerId === "gemini-acp") {
    return "Gemini CLI";
  }
  if (m.providerId === "kiro-acp") {
    return "Kiro";
  }
  if (m.providerId === "qwen-acp") {
    return "Qwen Code";
  }
  if (m.providerId === "opencode-acp") {
    return "OpenCode";
  }
  if (m.providerId === "claude-cli") {
    return "Claude CLI";
  }
  if (m.accountLabel) {
    return `${m.providerId} · ${m.accountLabel}`;
  }
  return m.providerId;
}

export function formatDurationMs(ms: number): string {
  if (ms < 1_000) return `${ms}ms`;
  return `${(ms / 1_000).toFixed(1)}s`;
}

export function formatTokens(input: number, output: number): string {
  const total = input + output;
  if (total === 0) return "0 tok";
  if (total >= 1_000) return `${(total / 1_000).toFixed(1)}k tok`;
  return `${total} tok`;
}

export function buildArenaSessionTitle(prompt: string): string {
  const firstLine = prompt.trim().split(/\r?\n/)[0]?.trim() ?? "";
  const compact = firstLine.replace(/\s+/g, " ");
  if (compact.length === 0) return "Arena";
  const maxLen = 44;
  const snippet = compact.length > maxLen ? `${compact.slice(0, maxLen).trimEnd()}…` : compact;
  return `Arena · ${snippet}`;
}

export function matchSpecToAvailableModel(
  spec: ArenaModelRef,
  models: readonly AvailableModelOption[],
): AvailableModelOption | null {
  const exactKey = catalogModelKey(spec);
  const exact = models.find((m) => catalogModelKey(m) === exactKey);
  if (exact) return exact;
  return (
    models.find(
      (m) =>
        m.providerId === spec.providerId &&
        m.modelId === spec.modelId &&
        m.credentialKind === spec.credentialKind,
    ) ?? null
  );
}

export interface ResolvedArenaLineup {
  contenders: AvailableModelOption[];
  judge: AvailableModelOption;
  autoGraft: boolean;
  verifyCommand: string | null;
}

export function resolveDefaultArenaLineup(
  selectableModels: readonly AvailableModelOption[],
  selectedModel: SelectedModel | null,
  defaults: ArenaDefaultsConfig_Serialize | null,
): ResolvedArenaLineup | null {
  const first = selectableModels[0];
  if (!first) return null;

  const picked: AvailableModelOption[] = [];
  const usedKeys = new Set<string>();

  for (const saved of defaults?.contenders ?? []) {
    const matched = matchSpecToAvailableModel(saved, selectableModels);
    if (matched) {
      const key = catalogModelKey(matched);
      if (!usedKeys.has(key)) {
        picked.push(matched);
        usedKeys.add(key);
      }
    }
  }

  if (picked.length < 2) {
    const preferred = selectedModel
      ? matchSpecToAvailableModel(selectedModel, selectableModels)
      : null;
    if (preferred) {
      const key = catalogModelKey(preferred);
      if (!usedKeys.has(key)) {
        picked.push(preferred);
        usedKeys.add(key);
      }
    }
    // Prefer a contender from a distinct provider when auto-picking the second model.
    if (picked.length < 2) {
      const existingProviders = new Set(picked.map((m) => m.providerId));
      const distinctProvider = selectableModels.find(
        (m) => !usedKeys.has(catalogModelKey(m)) && !existingProviders.has(m.providerId),
      );
      if (distinctProvider) {
        picked.push(distinctProvider);
        usedKeys.add(catalogModelKey(distinctProvider));
      }
    }
    for (const candidate of selectableModels) {
      if (picked.length >= 2) break;
      const key = catalogModelKey(candidate);
      if (!usedKeys.has(key)) {
        picked.push(candidate);
        usedKeys.add(key);
      }
    }
    while (picked.length < 2) {
      picked.push(first);
    }
  }

  const resolvedJudge =
    (defaults?.judge ? matchSpecToAvailableModel(defaults.judge, selectableModels) : null) ??
    picked[0] ??
    first;

  return {
    contenders: picked.slice(0, 3),
    judge: resolvedJudge,
    autoGraft: defaults?.autoGraft ?? true,
    verifyCommand: defaults?.defaultVerifyCommand ?? null,
  };
}

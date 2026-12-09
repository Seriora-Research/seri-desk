import { open } from "@tauri-apps/plugin-dialog";
import {
  type AppInfo,
  type CatalogModel_Serialize,
  type CodexOAuthConfig,
  type CreateLocalEndpointInput,
  type CreateProjectInput,
  type CreateSessionInput_Deserialize,
  commands,
  type DeviceFlowChallenge,
  type GrokOAuthConfig,
  type KeyValidationResult_Serialize,
  type LocalEndpointDiscovery_Serialize,
  type LocalEndpointRecord,
  type LocalHealthStatus,
  type LocalModelOverrideRecord_Serialize,
  type MessageSearchHit,
  type Project,
  type ProviderKind,
  type ProviderStatusView_Serialize,
  type SessionSummary,
  type SubscriptionStatus_Serialize,
  type SubscriptionsOverview_Serialize,
  type UpdateLocalEndpointInput_Deserialize,
  type UpdateProjectInput_Deserialize,
  type UpsertLocalModelOverrideInput_Deserialize,
} from "../bindings/tauri";

export const GENERAL_PROJECT_ID = "general";

export type RuntimeMode = "desktop" | "preview";

export interface DesktopClient {
  readonly mode: RuntimeMode;
  appInfo(): Promise<AppInfo>;
  listProjects(includeArchived: boolean): Promise<Project[]>;
  createProject(input: CreateProjectInput): Promise<Project>;
  updateProject(id: string, input: UpdateProjectInput_Deserialize): Promise<Project>;
  deleteProject(id: string): Promise<void>;
  listSessions(projectId: string): Promise<SessionSummary[]>;
  createSession(input: CreateSessionInput_Deserialize): Promise<SessionSummary>;
  deleteSession(id: string): Promise<void>;
  searchMessages(
    projectId: string | null,
    query: string,
    limit?: number | null,
  ): Promise<MessageSearchHit[]>;
  pickFolders(): Promise<string[]>;
  listProviderStatuses(): Promise<ProviderStatusView_Serialize[]>;
  saveProviderApiKey(
    providerId: string,
    apiKey: string,
    skipValidation: boolean,
  ): Promise<KeyValidationResult_Serialize>;
  deleteProviderApiKey(providerId: string): Promise<void>;
  listSubscriptionsOverview(): Promise<SubscriptionsOverview_Serialize>;
  updateGrokOauthConfig(config: GrokOAuthConfig): Promise<GrokOAuthConfig>;
  updateCodexOauthConfig(config: CodexOAuthConfig): Promise<CodexOAuthConfig>;
  startGrokDeviceFlow(): Promise<DeviceFlowChallenge>;
  completeGrokDeviceFlow(
    deviceCode: string,
    intervalSecs: number,
    expiresInSecs: number,
  ): Promise<SubscriptionStatus_Serialize>;
  connectCodexSubscription(): Promise<SubscriptionStatus_Serialize>;
  importExternalCodexAuth(): Promise<SubscriptionStatus_Serialize>;
  disconnectSubscription(providerId: string): Promise<SubscriptionStatus_Serialize>;
  cancelSubscriptionConnect(providerId: string): Promise<void>;
  listLocalEndpoints(): Promise<LocalEndpointRecord[]>;
  createLocalEndpoint(input: CreateLocalEndpointInput): Promise<LocalEndpointRecord>;
  updateLocalEndpoint(
    id: string,
    input: UpdateLocalEndpointInput_Deserialize,
  ): Promise<LocalEndpointRecord>;
  deleteLocalEndpoint(id: string): Promise<void>;
  discoverLocalEndpoints(): Promise<LocalEndpointDiscovery_Serialize[]>;
  upsertLocalModelOverride(
    input: UpsertLocalModelOverrideInput_Deserialize,
  ): Promise<LocalModelOverrideRecord_Serialize>;
  deleteLocalModelOverride(endpointId: string, modelId: string): Promise<void>;
  listCatalogModels(refreshRemote: boolean): Promise<CatalogModel_Serialize[]>;
}

export interface PreviewMessageSeed {
  sessionId: string;
  projectId: string;
  seq: number;
  text: string;
  createdAtMs?: number;
}

export interface PreviewLocalDiscoverySeed {
  status: LocalHealthStatus;
  latencyMs?: number | null;
  error?: string | null;
  models?: CatalogModel_Serialize[];
}

export interface PreviewSeed {
  appInfo?: AppInfo;
  projects?: Project[];
  sessions?: SessionSummary[];
  messages?: PreviewMessageSeed[];
  pickFoldersResult?: string[];
  providerKeys?: Record<string, string>;
  grokSubscription?: Partial<SubscriptionStatus_Serialize>;
  codexSubscription?: Partial<SubscriptionStatus_Serialize>;
  grokConfig?: GrokOAuthConfig;
  codexConfig?: CodexOAuthConfig;
  externalCodexAuth?: { accountId: string; planType?: string | null } | null;
  localEndpoints?: LocalEndpointRecord[];
  localDiscoveries?: Record<string, PreviewLocalDiscoverySeed>;
  localOverrides?: LocalModelOverrideRecord_Serialize[];
  validateProviderKey?: (
    providerId: string,
    apiKey: string,
  ) => KeyValidationResult_Serialize | Promise<KeyValidationResult_Serialize>;
  grokDeviceChallenge?: DeviceFlowChallenge;
  completeGrokDeviceFlow?: (
    deviceCode: string,
  ) => SubscriptionStatus_Serialize | Promise<SubscriptionStatus_Serialize>;
  connectCodexSubscription?: () =>
    | SubscriptionStatus_Serialize
    | Promise<SubscriptionStatus_Serialize>;
}

const DEFAULT_PREVIEW_INFO: AppInfo = {
  name: "Seri",
  version: "0.1.0",
  platform: "web",
};

const DEFAULT_SESSION_TITLE = "New session";

const GROK_BORROWED_WARNING =
  "This uses Grok Build's OAuth client id, which seri does not own. Traffic from the connected account is attributed to that id. If xAI rate-limits, revokes, or rotates it, this subscription stops working, and every other harness using the same id breaks at the same moment.";

const CODEX_BORROWED_WARNING =
  "This uses Codex CLI's OAuth client id, which seri does not own. Traffic from the connected account is attributed to that id. If OpenAI rate-limits, revokes, or rotates it, this subscription stops working, and every other harness using the same id breaks at the same moment.";

const DEFAULT_GROK_CONFIG: GrokOAuthConfig = {
  issuer: "https://auth.x.ai",
  clientId: "b1a00492-073a-47ea-816f-4c329264a828",
  proxyBaseUrl: "https://cli-chat-proxy.grok.com/v1",
  clientVersion: "1.0.6",
};

const DEFAULT_CODEX_CONFIG: CodexOAuthConfig = {
  issuer: "https://auth.openai.com",
  clientId: "app_EMoamEEZ73f0CkXaXp7hrann",
  backendBaseUrl: "https://chatgpt.com/backend-api/codex",
  clientVersion: "0.148.0",
};

interface BuiltinProviderMeta {
  id: string;
  displayName: string;
  kind: ProviderKind;
  defaultBaseUrl: string;
  supportsSubscription: boolean;
}

const BUILTIN_PROVIDERS: readonly BuiltinProviderMeta[] = [
  {
    id: "anthropic",
    displayName: "Anthropic",
    kind: "nativeCloud",
    defaultBaseUrl: "https://api.anthropic.com/v1",
    supportsSubscription: false,
  },
  {
    id: "openai",
    displayName: "OpenAI",
    kind: "nativeCloud",
    defaultBaseUrl: "https://api.openai.com/v1",
    supportsSubscription: true,
  },
  {
    id: "google",
    displayName: "Google",
    kind: "nativeCloud",
    defaultBaseUrl: "https://generativelanguage.googleapis.com/v1beta",
    supportsSubscription: false,
  },
  {
    id: "xai",
    displayName: "xAI",
    kind: "nativeCloud",
    defaultBaseUrl: "https://api.x.ai/v1",
    supportsSubscription: true,
  },
  {
    id: "groq",
    displayName: "Groq",
    kind: "nativeCloud",
    defaultBaseUrl: "https://api.groq.com/openai/v1",
    supportsSubscription: false,
  },
  {
    id: "openrouter",
    displayName: "OpenRouter",
    kind: "aggregator",
    defaultBaseUrl: "https://openrouter.ai/api/v1",
    supportsSubscription: false,
  },
  {
    id: "vercel",
    displayName: "Vercel AI Gateway",
    kind: "aggregator",
    defaultBaseUrl: "https://ai-gateway.vercel.sh/v1",
    supportsSubscription: false,
  },
];

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function formatError(err: unknown): string {
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message;
  }
  if (typeof err === "string" && err.trim().length > 0) {
    return err;
  }
  return "An unexpected error occurred.";
}

export function dedupeRoots(roots: readonly string[]): string[] {
  const seen = new Set<string>();
  const normalized: string[] = [];
  for (const raw of roots) {
    const trimmed = raw.trim();
    if (trimmed.length === 0 || seen.has(trimmed)) {
      continue;
    }
    seen.add(trimmed);
    normalized.push(trimmed);
  }
  return normalized;
}

function maskPreviewSecret(value: string): string {
  const chars = Array.from(value);
  if (chars.length <= 12) {
    return "••••";
  }
  return `${chars.slice(0, 4).join("")}...${chars.slice(-4).join("")}`;
}

export function createTauriClient(): DesktopClient {
  return {
    mode: "desktop",
    appInfo: () => commands.appInfo(),
    listProjects: (includeArchived) => commands.listProjects(includeArchived),
    createProject: (input) => commands.createProject(input),
    updateProject: (id, input) => commands.updateProject(id, input),
    deleteProject: async (id) => {
      await commands.deleteProject(id);
    },
    listSessions: (projectId) => commands.listSessions(projectId),
    createSession: (input) => commands.createSession(input),
    deleteSession: async (id) => {
      await commands.deleteSession(id);
    },
    searchMessages: (projectId, query, limit = 50) =>
      commands.searchMessages(projectId, query, limit ?? null),
    pickFolders: async () => {
      const selected = await open({ directory: true, multiple: true });
      if (selected === null) {
        return [];
      }
      return Array.isArray(selected) ? selected : [selected];
    },
    listProviderStatuses: () => commands.listProviderStatuses(),
    saveProviderApiKey: (providerId, apiKey, skipValidation) =>
      commands.saveProviderApiKey(providerId, apiKey, skipValidation),
    deleteProviderApiKey: async (providerId) => {
      await commands.deleteProviderApiKey(providerId);
    },
    listSubscriptionsOverview: () => commands.listSubscriptionsOverview(),
    updateGrokOauthConfig: (config) => commands.updateGrokOauthConfig(config),
    updateCodexOauthConfig: (config) => commands.updateCodexOauthConfig(config),
    startGrokDeviceFlow: () => commands.startGrokDeviceFlow(),
    completeGrokDeviceFlow: (deviceCode, intervalSecs, expiresInSecs) =>
      commands.completeGrokDeviceFlow(deviceCode, intervalSecs, expiresInSecs),
    connectCodexSubscription: () => commands.connectCodexSubscription(),
    importExternalCodexAuth: () => commands.importExternalCodexAuth(),
    disconnectSubscription: (providerId) => commands.disconnectSubscription(providerId),
    cancelSubscriptionConnect: async (providerId) => {
      await commands.cancelSubscriptionConnect(providerId);
    },
    listLocalEndpoints: () => commands.listLocalEndpoints(),
    createLocalEndpoint: (input) => commands.createLocalEndpoint(input),
    updateLocalEndpoint: (id, input) => commands.updateLocalEndpoint(id, input),
    deleteLocalEndpoint: async (id) => {
      await commands.deleteLocalEndpoint(id);
    },
    discoverLocalEndpoints: () => commands.discoverLocalEndpoints(),
    upsertLocalModelOverride: (input) => commands.upsertLocalModelOverride(input),
    deleteLocalModelOverride: async (endpointId, modelId) => {
      await commands.deleteLocalModelOverride(endpointId, modelId);
    },
    listCatalogModels: (refreshRemote) => commands.listCatalogModels(refreshRemote),
  };
}

function makeSnippet(text: string, query: string): string {
  const lowerText = text.toLowerCase();
  const lowerQuery = query.toLowerCase();
  const matchIdx = lowerText.indexOf(lowerQuery);
  if (matchIdx === -1) {
    return text.slice(0, 120);
  }
  const start = Math.max(0, matchIdx - 32);
  const end = Math.min(text.length, matchIdx + query.length + 64);
  const prefix = start > 0 ? "..." : "";
  const suffix = end < text.length ? "..." : "";
  return `${prefix}${text.slice(start, end)}${suffix}`;
}

function applyPreviewOverride(
  model: CatalogModel_Serialize,
  overrideRec: LocalModelOverrideRecord_Serialize,
): CatalogModel_Serialize {
  const next = { ...model };
  if (overrideRec.contextWindow && overrideRec.contextWindow > 0) {
    next.contextWindow = overrideRec.contextWindow;
    if (!overrideRec.maxOutputTokens && next.maxOutputTokens > overrideRec.contextWindow) {
      next.maxOutputTokens = overrideRec.contextWindow;
    }
  }
  if (overrideRec.maxOutputTokens && overrideRec.maxOutputTokens > 0) {
    next.maxOutputTokens = overrideRec.maxOutputTokens;
  }
  if (overrideRec.supportsToolCalling !== null) {
    next.supportsToolCalling = overrideRec.supportsToolCalling;
  }
  if (overrideRec.supportsVision !== null) {
    next.supportsVision = overrideRec.supportsVision;
  }
  if (overrideRec.reasoningWireFormat) {
    if (overrideRec.reasoningWireFormat === "none") {
      next.reasoning = { type: "none" };
    } else if (next.reasoning.type === "none") {
      next.reasoning = { type: "toggle" };
    }
  }
  return next;
}

export function createPreviewClient(seed: PreviewSeed = {}): DesktopClient {
  const info: AppInfo = seed.appInfo ?? DEFAULT_PREVIEW_INFO;
  let clock = Date.now();
  const nextTimestamp = () => {
    clock += 1;
    return clock;
  };
  let counter = 0;
  const nextId = (prefix: string) => {
    counter += 1;
    return `${prefix}-${counter}`;
  };

  const baseNow = nextTimestamp();
  const projects = new Map<string, Project>();
  const generalProject: Project = {
    id: GENERAL_PROJECT_ID,
    name: "General",
    kind: "general",
    roots: [],
    archived: false,
    createdAtMs: baseNow,
    updatedAtMs: baseNow,
  };
  projects.set(generalProject.id, generalProject);
  for (const project of seed.projects ?? []) {
    projects.set(project.id, { ...project, roots: [...project.roots] });
  }

  const sessions = new Map<string, SessionSummary>();
  for (const session of seed.sessions ?? []) {
    sessions.set(session.id, { ...session });
  }

  const messages: PreviewMessageSeed[] = (seed.messages ?? []).map((msg) => ({ ...msg }));

  const providerKeys = new Map<string, string>();
  for (const [providerId, key] of Object.entries(seed.providerKeys ?? {})) {
    if (key.trim().length > 0) {
      providerKeys.set(providerId, key.trim());
    }
  }

  let grokStatus: SubscriptionStatus_Serialize = {
    providerId: "xai",
    connected: false,
    accountId: null,
    planType: null,
    expiresAtMs: null,
    borrowedClientWarning: GROK_BORROWED_WARNING,
    ...seed.grokSubscription,
  };

  let codexStatus: SubscriptionStatus_Serialize = {
    providerId: "openai",
    connected: false,
    accountId: null,
    planType: null,
    expiresAtMs: null,
    borrowedClientWarning: CODEX_BORROWED_WARNING,
    ...seed.codexSubscription,
  };

  let grokConfig: GrokOAuthConfig = {
    ...DEFAULT_GROK_CONFIG,
    ...seed.grokConfig,
  };

  let codexConfig: CodexOAuthConfig = {
    ...DEFAULT_CODEX_CONFIG,
    ...seed.codexConfig,
  };

  const localEndpoints = new Map<string, LocalEndpointRecord>();
  for (const endpoint of seed.localEndpoints ?? []) {
    localEndpoints.set(endpoint.id, { ...endpoint });
  }

  const localDiscoverySeeds = new Map<string, PreviewLocalDiscoverySeed>();
  for (const [endpointId, discovery] of Object.entries(seed.localDiscoveries ?? {})) {
    localDiscoverySeeds.set(endpointId, {
      ...discovery,
      models: discovery.models ? discovery.models.map((m) => ({ ...m })) : [],
    });
  }

  const localOverrides = new Map<string, LocalModelOverrideRecord_Serialize>();
  for (const ov of seed.localOverrides ?? []) {
    localOverrides.set(`${ov.endpointId}::${ov.modelId}`, { ...ov });
  }

  const cancelledProviders = new Set<string>();

  return {
    mode: "preview",
    async appInfo() {
      return { ...info };
    },
    async listProjects(includeArchived) {
      return Array.from(projects.values())
        .filter((project) => includeArchived || !project.archived)
        .sort((a, b) => {
          if (a.kind === "general" && b.kind !== "general") return -1;
          if (a.kind !== "general" && b.kind === "general") return 1;
          if (b.updatedAtMs !== a.updatedAtMs) return b.updatedAtMs - a.updatedAtMs;
          return b.createdAtMs - a.createdAtMs;
        })
        .map((project) => ({ ...project, roots: [...project.roots] }));
    },
    async createProject(input) {
      const name = input.name.trim();
      if (name.length === 0) {
        throw new Error("Project name cannot be empty.");
      }
      const now = nextTimestamp();
      const project: Project = {
        id: nextId("proj"),
        name,
        kind: "workspace",
        roots: dedupeRoots(input.roots),
        archived: false,
        createdAtMs: now,
        updatedAtMs: now,
      };
      projects.set(project.id, project);
      return { ...project, roots: [...project.roots] };
    },
    async updateProject(id, input) {
      const existing = projects.get(id);
      if (!existing) {
        throw new Error(`Project '${id}' not found.`);
      }
      const isGeneral = existing.id === GENERAL_PROJECT_ID || existing.kind === "general";
      if (isGeneral) {
        if (input.archived === true) {
          throw new Error("The default General project cannot be archived.");
        }
        if (input.roots && dedupeRoots(input.roots).length > 0) {
          throw new Error("The default General project cannot bind workspace roots.");
        }
      }

      const nextName =
        input.name !== undefined && input.name !== null ? input.name.trim() : existing.name;
      if (nextName.length === 0) {
        throw new Error("Project name cannot be empty.");
      }

      const updated: Project = {
        ...existing,
        name: nextName,
        roots:
          input.roots !== undefined && input.roots !== null
            ? dedupeRoots(input.roots)
            : [...existing.roots],
        archived:
          input.archived !== undefined && input.archived !== null
            ? input.archived
            : existing.archived,
        updatedAtMs: nextTimestamp(),
      };
      projects.set(id, updated);
      return { ...updated, roots: [...updated.roots] };
    },
    async deleteProject(id) {
      const existing = projects.get(id);
      if (!existing) {
        throw new Error(`Project '${id}' not found.`);
      }
      if (existing.id === GENERAL_PROJECT_ID || existing.kind === "general") {
        throw new Error("The default General project cannot be deleted.");
      }
      projects.delete(id);
      for (const [sessionId, session] of sessions.entries()) {
        if (session.projectId === id) {
          sessions.delete(sessionId);
        }
      }
      for (let idx = messages.length - 1; idx >= 0; idx -= 1) {
        if (messages[idx]?.projectId === id) {
          messages.splice(idx, 1);
        }
      }
    },
    async listSessions(projectId) {
      return Array.from(sessions.values())
        .filter((session) => session.projectId === projectId)
        .sort((a, b) => {
          if (b.updatedAtMs !== a.updatedAtMs) return b.updatedAtMs - a.updatedAtMs;
          return b.createdAtMs - a.createdAtMs;
        })
        .map((session) => ({ ...session }));
    },
    async createSession(input) {
      if (!projects.has(input.projectId)) {
        throw new Error(`Project '${input.projectId}' not found.`);
      }
      const trimmedTitle = input.title?.trim() ?? "";
      const title = trimmedTitle.length > 0 ? trimmedTitle : DEFAULT_SESSION_TITLE;
      const now = nextTimestamp();
      const session: SessionSummary = {
        id: nextId("sess"),
        projectId: input.projectId,
        parentSessionId: null,
        forkFromSeq: null,
        title,
        modelProvider: null,
        modelId: null,
        credentialKind: null,
        reasoningEffort: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(session.id, session);
      return { ...session };
    },
    async deleteSession(id) {
      sessions.delete(id);
      for (let idx = messages.length - 1; idx >= 0; idx -= 1) {
        if (messages[idx]?.sessionId === id) {
          messages.splice(idx, 1);
        }
      }
    },
    async searchMessages(projectId, query, limit = 50) {
      const trimmed = query.trim();
      if (trimmed.length === 0) {
        return [];
      }
      const needle = trimmed.toLowerCase();
      const maxHits = limit && limit > 0 ? limit : 50;
      const hits: MessageSearchHit[] = [];

      for (const msg of messages) {
        if (projectId !== null && msg.projectId !== projectId) {
          continue;
        }
        const session = sessions.get(msg.sessionId);
        if (!session) {
          continue;
        }
        if (msg.text.toLowerCase().includes(needle)) {
          hits.push({
            sessionId: msg.sessionId,
            projectId: msg.projectId,
            sessionTitle: session.title,
            seq: msg.seq,
            snippet: makeSnippet(msg.text, trimmed),
            createdAtMs: msg.createdAtMs ?? session.updatedAtMs,
          });
        }
      }

      if (hits.length === 0) {
        for (const session of sessions.values()) {
          if (projectId !== null && session.projectId !== projectId) {
            continue;
          }
          if (session.title.toLowerCase().includes(needle)) {
            hits.push({
              sessionId: session.id,
              projectId: session.projectId,
              sessionTitle: session.title,
              seq: 0,
              snippet: session.title,
              createdAtMs: session.updatedAtMs,
            });
          }
        }
      }

      hits.sort((a, b) => b.createdAtMs - a.createdAtMs);
      return hits.slice(0, maxHits);
    },
    async pickFolders() {
      return seed.pickFoldersResult ? [...seed.pickFoldersResult] : [];
    },
    async listProviderStatuses() {
      return BUILTIN_PROVIDERS.map((meta) => {
        const stored = providerKeys.get(meta.id) ?? null;
        const shadowedBySubscription =
          (meta.id === "xai" && grokStatus.connected) ||
          (meta.id === "openai" && codexStatus.connected);
        return {
          id: meta.id,
          displayName: meta.displayName,
          kind: meta.kind,
          defaultBaseUrl: meta.defaultBaseUrl,
          configured: stored !== null,
          maskedKey: stored ? maskPreviewSecret(stored) : null,
          supportsSubscription: meta.supportsSubscription,
          shadowedBySubscription,
        };
      });
    },
    async saveProviderApiKey(providerId, apiKey, skipValidation) {
      const trimmed = apiKey.trim();
      if (trimmed.length === 0) {
        return {
          ok: false,
          checked: true,
          warning: null,
          error: "API key cannot be empty.",
        };
      }
      if (!skipValidation && seed.validateProviderKey) {
        const res = await seed.validateProviderKey(providerId, trimmed);
        if (res.ok) {
          providerKeys.set(providerId, trimmed);
        }
        return res;
      }
      providerKeys.set(providerId, trimmed);
      return {
        ok: true,
        checked: !skipValidation,
        warning: null,
        error: null,
      };
    },
    async deleteProviderApiKey(providerId) {
      providerKeys.delete(providerId);
    },
    async listSubscriptionsOverview() {
      return {
        grok: { ...grokStatus },
        codex: { ...codexStatus },
        grokConfig: { ...grokConfig },
        codexConfig: { ...codexConfig },
      };
    },
    async updateGrokOauthConfig(config) {
      const normalized: GrokOAuthConfig = {
        issuer: config.issuer.trim().replace(/\/+$/, ""),
        clientId: config.clientId.trim(),
        proxyBaseUrl: config.proxyBaseUrl.trim().replace(/\/+$/, ""),
        clientVersion: config.clientVersion.trim(),
      };
      if (!/^https?:\/\//.test(normalized.issuer)) {
        throw new Error("Grok issuer URL must be an http(s) URL with a host.");
      }
      if (!/^https?:\/\//.test(normalized.proxyBaseUrl)) {
        throw new Error("Grok proxy base URL must be an http(s) URL with a host.");
      }
      if (!normalized.clientId || !normalized.clientVersion) {
        throw new Error("Grok client ID and client version cannot be empty.");
      }
      grokConfig = normalized;
      return { ...grokConfig };
    },
    async updateCodexOauthConfig(config) {
      const normalized: CodexOAuthConfig = {
        issuer: config.issuer.trim().replace(/\/+$/, ""),
        clientId: config.clientId.trim(),
        backendBaseUrl: config.backendBaseUrl.trim().replace(/\/+$/, ""),
        clientVersion: config.clientVersion.trim(),
      };
      if (!/^https?:\/\//.test(normalized.issuer)) {
        throw new Error("ChatGPT issuer URL must be an http(s) URL with a host.");
      }
      if (!/^https?:\/\//.test(normalized.backendBaseUrl)) {
        throw new Error("ChatGPT backend base URL must be an http(s) URL with a host.");
      }
      if (!normalized.clientId || !normalized.clientVersion) {
        throw new Error("ChatGPT client ID and client version cannot be empty.");
      }
      codexConfig = normalized;
      return { ...codexConfig };
    },
    async startGrokDeviceFlow() {
      cancelledProviders.delete("xai");
      return (
        seed.grokDeviceChallenge ?? {
          userCode: "GROK-7429",
          verificationUri: "https://auth.x.ai/device",
          verificationUriComplete: "https://auth.x.ai/device?user_code=GROK-7429",
          deviceCode: "dev-code-preview-1",
          intervalSecs: 1,
          expiresInSecs: 300,
        }
      );
    },
    async completeGrokDeviceFlow(deviceCode) {
      if (cancelledProviders.has("xai")) {
        cancelledProviders.delete("xai");
        throw new Error("Grok subscription sign-in was cancelled");
      }
      if (seed.completeGrokDeviceFlow) {
        grokStatus = await seed.completeGrokDeviceFlow(deviceCode);
        return { ...grokStatus };
      }
      grokStatus = {
        ...grokStatus,
        connected: true,
        accountId: "grok_user_preview",
        expiresAtMs: nextTimestamp() + 3_600_000,
      };
      return { ...grokStatus };
    },
    async connectCodexSubscription() {
      cancelledProviders.delete("openai");
      if (seed.connectCodexSubscription) {
        codexStatus = await seed.connectCodexSubscription();
        return { ...codexStatus };
      }
      codexStatus = {
        ...codexStatus,
        connected: true,
        accountId: "chatgpt_acct_preview",
        planType: "plus",
        expiresAtMs: nextTimestamp() + 3_600_000,
      };
      return { ...codexStatus };
    },
    async importExternalCodexAuth() {
      if (seed.externalCodexAuth === null) {
        throw new Error("No ChatGPT session found in ~/.codex/auth.json.");
      }
      const imported = seed.externalCodexAuth ?? {
        accountId: "chatgpt_imported_acct",
        planType: "pro",
      };
      codexStatus = {
        ...codexStatus,
        connected: true,
        accountId: imported.accountId,
        planType: imported.planType ?? null,
        expiresAtMs: nextTimestamp() + 3_600_000,
      };
      return { ...codexStatus };
    },
    async disconnectSubscription(providerId) {
      if (providerId === "xai") {
        grokStatus = {
          ...grokStatus,
          connected: false,
          accountId: null,
          planType: null,
          expiresAtMs: null,
        };
        return { ...grokStatus };
      }
      if (providerId === "openai") {
        codexStatus = {
          ...codexStatus,
          connected: false,
          accountId: null,
          planType: null,
          expiresAtMs: null,
        };
        return { ...codexStatus };
      }
      throw new Error(`Provider '${providerId}' does not support consumer subscriptions.`);
    },
    async cancelSubscriptionConnect(providerId) {
      cancelledProviders.add(providerId);
    },
    async listLocalEndpoints() {
      return Array.from(localEndpoints.values()).map((ep) => ({ ...ep }));
    },
    async createLocalEndpoint(input) {
      const name = input.name.trim();
      const baseUrl = input.baseUrl.trim();
      if (!name) {
        throw new Error("Local endpoint name cannot be empty.");
      }
      if (!/^https?:\/\//.test(baseUrl)) {
        throw new Error("Local endpoint base URL must start with http:// or https://.");
      }
      const now = nextTimestamp();
      const record: LocalEndpointRecord = {
        id: nextId(`local-${input.preset}`),
        name,
        preset: input.preset,
        baseUrl,
        enabled: true,
        createdAtMs: now,
        updatedAtMs: now,
      };
      localEndpoints.set(record.id, record);
      return { ...record };
    },
    async updateLocalEndpoint(id, input) {
      const existing = localEndpoints.get(id);
      if (!existing) {
        throw new Error(`Local endpoint '${id}' not found.`);
      }
      const updated: LocalEndpointRecord = {
        ...existing,
        name: input.name !== undefined && input.name !== null ? input.name.trim() : existing.name,
        baseUrl:
          input.baseUrl !== undefined && input.baseUrl !== null
            ? input.baseUrl.trim()
            : existing.baseUrl,
        enabled:
          input.enabled !== undefined && input.enabled !== null ? input.enabled : existing.enabled,
        updatedAtMs: nextTimestamp(),
      };
      localEndpoints.set(id, updated);
      return { ...updated };
    },
    async deleteLocalEndpoint(id) {
      localEndpoints.delete(id);
      providerKeys.delete(id);
      for (const key of Array.from(localOverrides.keys())) {
        if (key.startsWith(`${id}::`)) {
          localOverrides.delete(key);
        }
      }
    },
    async discoverLocalEndpoints() {
      return Array.from(localEndpoints.values()).map((endpoint) => {
        const overrides = Array.from(localOverrides.values())
          .filter((ov) => ov.endpointId === endpoint.id)
          .sort((a, b) => a.modelId.localeCompare(b.modelId));
        if (!endpoint.enabled) {
          return {
            endpoint: { ...endpoint },
            status: "offline" as const,
            latencyMs: null,
            error: "endpoint is disabled",
            models: [],
            overrides,
          };
        }
        const seeded =
          localDiscoverySeeds.get(endpoint.id) ?? localDiscoverySeeds.get(endpoint.preset);
        const overrideMap = new Map(overrides.map((ov) => [ov.modelId, ov]));
        const baseModels = (seeded?.models ?? []).map((model) => {
          const normalized: CatalogModel_Serialize = { ...model, providerId: endpoint.id };
          const ov = overrideMap.get(normalized.modelId);
          return ov ? applyPreviewOverride(normalized, ov) : normalized;
        });
        return {
          endpoint: { ...endpoint },
          status: seeded?.status ?? "offline",
          latencyMs: seeded?.latencyMs ?? (seeded?.status === "online" ? 12 : null),
          error:
            seeded?.error ?? (seeded?.status === "online" ? null : "Preview server not reachable"),
          models: baseModels,
          overrides,
        };
      });
    },
    async upsertLocalModelOverride(input) {
      if (!localEndpoints.has(input.endpointId)) {
        throw new Error(`Local endpoint '${input.endpointId}' not found.`);
      }
      const modelId = input.modelId.trim();
      if (!modelId) {
        throw new Error("Model ID cannot be empty.");
      }
      const record: LocalModelOverrideRecord_Serialize = {
        endpointId: input.endpointId,
        modelId,
        contextWindow: input.contextWindow ?? null,
        maxOutputTokens: input.maxOutputTokens ?? null,
        supportsToolCalling: input.supportsToolCalling ?? null,
        supportsVision: input.supportsVision ?? null,
        reasoningWireFormat: input.reasoningWireFormat?.trim() || null,
        updatedAtMs: nextTimestamp(),
      };
      localOverrides.set(`${input.endpointId}::${modelId}`, record);
      return { ...record };
    },
    async deleteLocalModelOverride(endpointId, modelId) {
      localOverrides.delete(`${endpointId}::${modelId}`);
    },
    async listCatalogModels() {
      const discoveries = await this.discoverLocalEndpoints();
      return discoveries.flatMap((d) => (d.status === "online" ? d.models : []));
    },
  };
}

export function createDesktopClient(): DesktopClient {
  return isTauriRuntime() ? createTauriClient() : createPreviewClient();
}

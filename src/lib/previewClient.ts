import type {
  ApiKeyAccountView,
  AppInfo,
  ArchivistApprovalMode,
  ArchivistConfig_Deserialize,
  ArchivistConfig_Serialize,
  ArenaDefaultsConfig_Serialize,
  ArenaRunView_Serialize,
  AttachedImageView,
  AudioInputDeviceView,
  BackgroundProcessLogsView_Serialize,
  BackgroundProcessSummary_Serialize,
  BlueprintChildSpec_Serialize,
  BrowserNavDirection,
  BrowserRuntimeStatus_Serialize,
  BrowserViewportState,
  CatalogModel_Serialize,
  ChatMessageView_Serialize,
  CheckpointRecord,
  CompiledReflexDraft_Serialize,
  ComputerPairingInvite,
  ConfigureSyncResult_Serialize,
  ConnectorAccountView_Serialize,
  ConnectorAuthProgressEvent_Deserialize,
  ConnectorAuthProgressEvent_Serialize,
  ConnectorBindingRecord,
  ConnectorDescriptor_Serialize,
  ConnectorHealthResult_Serialize,
  ConnectorStatusChangedEvent_Deserialize,
  ConnectorStatusChangedEvent_Serialize,
  ConnectorToolView,
  CredentialAccountsOverview,
  DesktopPreferences_Serialize,
  DiagnosticsReport_Serialize,
  ExecutionEnvironmentsView_Serialize,
  ExecutionTargetUpdateOutcome_Serialize,
  ExternalRuntimeStatus_Serialize,
  GenerateSessionTitleInput_Deserialize,
  HooksTrustStatusView_Serialize,
  InitSyncVaultResult,
  InstantiateTreeBlueprintResult_Serialize,
  InterruptResponse_Deserialize,
  KeyValidationResult_Serialize,
  LocalEndpointRecord,
  LocalHealthStatus,
  LocalModelOverrideRecord_Serialize,
  LocalModelStatusView,
  LocalWhisperModelId,
  LspLanguage,
  LspStatusOverview_Serialize,
  MarkReadOutcome,
  McpAppToolCallResponse_Serialize,
  McpAppViewSummary_Serialize,
  McpRegistryServerEntry,
  McpServerStatusView,
  McpToolDescriptor,
  MemoryAutoWriteRecord_Serialize,
  MemoryConsolidateOutcome,
  MeshFetchedFile,
  MeshProxyLocalModelResponse,
  MessagePartView_Serialize,
  MessageSearchHit,
  ModelTier,
  OsWatcherRuntimeStatus,
  PairedDeviceRecord_Serialize,
  PairingChallengeView_Serialize,
  PendingPairingCandidate_Serialize,
  PermissionMode,
  PermissionPolicy_Deserialize,
  PermissionPolicy_Serialize,
  PersistentDefaultsConfig_Serialize,
  PersistentRunView_Serialize,
  PlanRecord_Serialize,
  PlanStatus,
  PluginSummary_Serialize,
  PolicyEvolvePreview_Serialize,
  PolicyEvolveProgress,
  PolicyEvolveReport_Serialize,
  PolicyOverviewView_Serialize,
  PreviewTunnelView_Serialize,
  Project,
  ProviderKind,
  QueuedMessage,
  RecoveryStateSnapshot_Serialize,
  RecoveryTaskView_Serialize,
  ReflexOverlaySummary,
  ReflexRecord_Serialize,
  ReflexRunRecord_Serialize,
  ReflexSuggestion,
  RemoteAudioTranscriptionView,
  RemoteHostConfig_Serialize,
  RemoteHostStatus_Serialize,
  RemotePairingChallenge,
  RestoreOutcome,
  RestorePlan,
  ReviewProposalView_Serialize,
  RunPolicyEvolveInput_Deserialize,
  ScheduleRecord_Serialize,
  ScheduleRunRecord_Serialize,
  SecretScrubReport,
  SendChatInput_Deserialize,
  SendEarlyResult_Serialize,
  SessionMailRecord_Serialize,
  SessionSummary,
  SessionSummary_Serialize,
  SessionTranscriptView_Serialize,
  ShellProfile_Serialize,
  SkillSummaryView_Serialize,
  SshHostOption_Serialize,
  SshTunnelConnectionStatus_Serialize,
  StorageGcReport,
  SubagentRoleRoutesView,
  SwarmDefaultsConfig_Serialize,
  SwarmRunView_Serialize,
  SwitchLocalGitBranchResult_Serialize,
  SyncFolderProbe_Serialize,
  SyncRunReport,
  SyncStatusView_Serialize,
  TerminalCreateInput_Deserialize,
  TerminalMeta_Serialize,
  TerminalPeekSnapshot,
  TerminalStreamEvent_Deserialize,
  TerminalToolConfig_Deserialize,
  TerminalToolConfig_Serialize,
  TodoItem,
  TrajectoryConfig,
  TrajectoryStats_Serialize,
  TreeBlueprint_Serialize,
  TrustedPeerRecord_Serialize,
  TurnEvent_Deserialize,
  UpdateCheckResult_Serialize,
  UpdateInstallResult_Serialize,
  UpdateSessionExecutionTargetInput_Deserialize,
  VoiceConfig_Serialize,
  VoiceConfigView_Serialize,
  VoiceDownloadProgressEvent_Deserialize,
  VoiceDownloadProgressEvent_Serialize,
  VoiceProviderKind,
  VoiceProviderReadinessView_Serialize,
  VoiceSessionEvent_Deserialize,
  VoiceSessionEvent_Serialize,
  VoiceSessionState,
  VoiceTranscriptionResult_Serialize,
  WebAuthnStatusView_Serialize,
  WebSearchConfigView_Serialize,
  WolResult,
  WorkspaceFilePreview,
  WorkspaceIsolationMode,
} from "../bindings/tauri";
import {
  DEFAULT_PERMISSION_POLICY,
  type DesktopClient,
  dedupeRoots,
  GENERAL_PROJECT_ID,
} from "./ipc";

export interface PreviewMessageSeed {
  sessionId: string;
  projectId: string;
  seq: number;
  role?: string;
  text: string;
  parts?: MessagePartView_Serialize[];
  createdAtMs?: number;
}

export interface PreviewChatResponderResult {
  assistantText?: string;
  cancelled?: boolean;
}

export type PreviewChatResponder = (
  input: SendChatInput_Deserialize,
  onEvent: (event: TurnEvent_Deserialize) => void,
  signal: AbortSignal,
) => Promise<PreviewChatResponderResult | undefined> | PreviewChatResponderResult | undefined;

export interface PreviewLocalDiscoverySeed {
  status: LocalHealthStatus;
  latencyMs?: number | null;
  error?: string | null;
  models?: CatalogModel_Serialize[];
}

export interface PreviewApiKeyAccountSeed {
  id?: string;
  providerId: string;
  label: string;
  apiKey: string;
  isDefault?: boolean;
}

export interface PreviewSeed {
  appInfo?: AppInfo;
  projects?: Project[];
  sessions?: SessionSummary[];
  messages?: PreviewMessageSeed[];
  catalogModels?: CatalogModel_Serialize[];
  modelVisibility?: Record<string, boolean>;
  sendChatResponder?: PreviewChatResponder;
  pickFoldersResult?: string[];
  providerKeys?: Record<string, string>;
  apiKeyAccounts?: PreviewApiKeyAccountSeed[];
  externalRuntimes?: Partial<ExternalRuntimeStatus_Serialize>[];
  externalRuntimeModels?: Record<string, CatalogModel_Serialize[]>;
  lspStatus?: Partial<LspStatusOverview_Serialize>;
  browserStatus?: Partial<BrowserRuntimeStatus_Serialize>;
  localEndpoints?: LocalEndpointRecord[];
  localDiscoveries?: Record<string, PreviewLocalDiscoverySeed>;
  localOverrides?: LocalModelOverrideRecord_Serialize[];
  validateProviderKey?: (
    providerId: string,
    apiKey: string,
  ) => KeyValidationResult_Serialize | Promise<KeyValidationResult_Serialize>;
  globalPermissionPolicy?: PermissionPolicy_Serialize;
  projectPermissionPolicies?: Record<string, PermissionPolicy_Serialize>;
  checkpointsBySession?: Record<string, CheckpointRecord[]>;
  restorePlansByCheckpoint?: Record<string, RestorePlan>;
  onResolveInterrupt?: (
    sessionId: string,
    interruptId: string,
    response: InterruptResponse_Deserialize,
  ) => void | Promise<void>;
  onEarlySteer?: (sessionId: string, message: QueuedMessage) => void;
  onRestoreCheckpoint?: (
    sessionId: string,
    checkpointId: string,
  ) => RestoreOutcome | Promise<RestoreOutcome>;
  onUndoLastCheckpoint?: (sessionId: string) => RestoreOutcome | Promise<RestoreOutcome>;
  onOpenPathInOs?: (path: string) => void | Promise<void>;
  onOpenMcpAppLink?: (url: string) => void | Promise<void>;
  onCallMcpAppTool?: (
    viewId: string,
    toolName: string,
    argumentsJson: string,
  ) => McpAppToolCallResponse_Serialize | Promise<McpAppToolCallResponse_Serialize>;
  onUpdateMcpAppModelContext?: (viewId: string, contentText: string) => void | Promise<void>;
  onSanitizeMcpAppMessage?: (viewId: string, text: string) => string | Promise<string>;
  mcpAppViewsBySession?: Record<string, McpAppViewSummary_Serialize[]>;
  onSaveLocalFileAs?: (
    projectId: string | null,
    source: string,
    suggestedName: string | null,
  ) => string | null | Promise<string | null>;
  workspaceFiles?: Record<string, string | WorkspaceFilePreview>;
  plansBySession?: Record<string, PlanRecord_Serialize[]>;
  todosBySession?: Record<string, TodoItem[]>;
  sessionMail?: SessionMailRecord_Serialize[];
  pendingReviews?: ReviewProposalView_Serialize[];
  memoryContents?: {
    user?: string;
    global?: string;
    byProject?: Record<string, string>;
  };
  archivistConfig?: ArchivistConfig_Deserialize;
  memoryAutoWrites?: MemoryAutoWriteRecord_Serialize[];
  onConsolidateMemory?: (
    projectId: string | null,
  ) => MemoryConsolidateOutcome | Promise<MemoryConsolidateOutcome>;
  activeSkillsByProject?: Record<string, SkillSummaryView_Serialize[]>;
  plugins?: PluginSummary_Serialize[];
  mcpServersByProject?: Record<string, McpServerStatusView[]>;
  mcpRegistryEntries?: McpRegistryServerEntry[];
  onDecidePlan?: (
    planId: string,
    status: PlanStatus,
    feedback: string | null,
  ) => PlanRecord_Serialize | Promise<PlanRecord_Serialize>;
  onApproveReview?: (
    id: string,
    editedContent: string | null,
    expectedBaseSha256: string | null,
  ) => void | Promise<void>;
  onRejectReview?: (id: string) => void | Promise<void>;
  onSaveMemory?: (scope: string, projectId: string | null, content: string) => void | Promise<void>;
  onInstallPlugin?: (
    sourceDir: string,
  ) => PluginSummary_Serialize | Promise<PluginSummary_Serialize>;
  onApproveMcpStdio?: (projectId: string, serverName: string) => void | Promise<void>;
  onRefreshMcpTools?: (
    projectId: string,
    serverName: string,
  ) => McpToolDescriptor[] | Promise<McpToolDescriptor[]>;
  schedules?: ScheduleRecord_Serialize[];
  reflexes?: ReflexRecord_Serialize[];
  reflexSuggestions?: ReflexSuggestion[];
  reflexCowOverlayPreview?: ReflexOverlaySummary;
  scheduleRunsById?: Record<string, ScheduleRunRecord_Serialize[]>;
  projectHooksByProject?: Record<string, HooksTrustStatusView_Serialize[]>;
  diagnosticsReport?: DiagnosticsReport_Serialize;
  trajectoryConfig?: TrajectoryConfig;
  trajectoryStats?: TrajectoryStats_Serialize;
  trajectoryJsonl?: string;
  policyOverviews?: Partial<Record<ModelTier, PolicyOverviewView_Serialize>>;
  policyEvolvePreview?: PolicyEvolvePreview_Serialize;
  onRunPolicyEvolve?: (
    input: RunPolicyEvolveInput_Deserialize,
    onProgress?: (event: PolicyEvolveProgress) => void,
  ) => PolicyEvolveReport_Serialize | Promise<PolicyEvolveReport_Serialize>;
  desktopPreferences?: DesktopPreferences_Serialize;
  recoveryTasks?: RecoveryTaskView_Serialize[];
  backgroundProcesses?: BackgroundProcessSummary_Serialize[];
  terminals?: TerminalMeta_Serialize[];
  terminalShells?: ShellProfile_Serialize[];
  terminalConfig?: TerminalToolConfig_Serialize;
  wakeLockActive?: boolean;
  updateCheckResult?: UpdateCheckResult_Serialize;
  webSearchConfig?: WebSearchConfigView_Serialize;
  subagentRoleRoutes?: SubagentRoleRoutesView;
  onRunScheduleNow?: (
    id: string,
  ) => ScheduleRunRecord_Serialize | Promise<ScheduleRunRecord_Serialize>;
  onApproveHooksDir?: (
    projectId: string,
    dirPath: string,
  ) => HooksTrustStatusView_Serialize | Promise<HooksTrustStatusView_Serialize>;
  onRevokeHooksDir?: (projectId: string, dirPath: string) => boolean | Promise<boolean>;
  onRunStorageGc?: () => StorageGcReport | Promise<StorageGcReport>;
  onRunSecretScrub?: () => SecretScrubReport | Promise<SecretScrubReport>;
  onCheckForUpdates?: () => UpdateCheckResult_Serialize | Promise<UpdateCheckResult_Serialize>;
  onInstallAvailableUpdate?: () =>
    | UpdateInstallResult_Serialize
    | Promise<UpdateInstallResult_Serialize>;
  onRelaunchApp?: () => void | Promise<void>;
  generateSessionTitleResponder?: (
    input: GenerateSessionTitleInput_Deserialize,
  ) => string | null | Promise<string | null>;
  voiceConfig?: Partial<VoiceConfig_Serialize>;
  voiceCustomApiKey?: string | null;
  voiceInstalledModels?: LocalWhisperModelId[];
  voiceLoadedModel?: LocalWhisperModelId | null;
  audioInputDevices?: AudioInputDeviceView[];
  voiceTranscriptText?: string;
  onStartVoiceRecording?: () => VoiceSessionState | Promise<VoiceSessionState>;
  onStopVoiceRecording?: () =>
    | VoiceTranscriptionResult_Serialize
    | Promise<VoiceTranscriptionResult_Serialize>;
  onCancelVoiceRecording?: () => boolean | Promise<boolean>;
  onDownloadVoiceModel?: (
    model: LocalWhisperModelId,
    emitProgress: (event: VoiceDownloadProgressEvent_Serialize) => void,
    signal: AbortSignal,
  ) => void | Promise<void>;
  onVoiceEventBusReady?: (bus: {
    emitSessionEvent: (event: VoiceSessionEvent_Serialize) => void;
    emitDownloadProgress: (event: VoiceDownloadProgressEvent_Serialize) => void;
  }) => void;
}

const DEFAULT_PREVIEW_INFO: AppInfo = {
  name: "Seri",
  version: "0.1.0",
  platform: "web",
};

const DEFAULT_SESSION_TITLE = "New session";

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
    supportsSubscription: false,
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
    supportsSubscription: false,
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

function maskPreviewSecret(value: string): string {
  const chars = Array.from(value);
  if (chars.length <= 12) {
    return "••••";
  }
  return `${chars.slice(0, 4).join("")}...${chars.slice(-4).join("")}`;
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

const BUILTIN_PREVIEW_CATALOG_MODELS: readonly CatalogModel_Serialize[] = [
  {
    providerId: "grok-acp",
    modelId: "grok-4",
    displayName: "Grok 4",
    credentialKind: "subscription",
    contextWindow: 256_000,
    maxOutputTokens: 16_384,
    supportsToolCalling: true,
    supportsVision: true,
    reasoning: { type: "effort", values: ["low", "high"] },
    pricing: null,
    contextTiers: [],
    speedTiers: [],
    modelTier: "frontier",
  },
  {
    providerId: "codex-app-server",
    modelId: "gpt-5.3-codex",
    displayName: "GPT-5.3 Codex",
    credentialKind: "subscription",
    contextWindow: 272_000,
    maxOutputTokens: 32_768,
    supportsToolCalling: true,
    supportsVision: true,
    reasoning: { type: "effort", values: ["low", "medium", "high", "max"] },
    pricing: null,
    contextTiers: [],
    speedTiers: [],
    modelTier: "frontier",
  },
  {
    providerId: "anthropic",
    modelId: "claude-sonnet-4-5",
    displayName: "Claude Sonnet 4.5",
    credentialKind: "apiKey",
    contextWindow: 200_000,
    maxOutputTokens: 16_384,
    supportsToolCalling: true,
    supportsVision: true,
    reasoning: { type: "effort", values: ["off", "low", "medium", "high"] },
    pricing: {
      inputPerMillionUsd: 3,
      outputPerMillionUsd: 15,
      cacheReadPerMillionUsd: 0.3,
      cacheWritePerMillionUsd: 3.75,
    },
    contextTiers: [],
    speedTiers: [],
    modelTier: "frontier",
  },
  {
    providerId: "openai",
    modelId: "gpt-4.1",
    displayName: "GPT-4.1",
    credentialKind: "apiKey",
    contextWindow: 1_000_000,
    maxOutputTokens: 32_768,
    supportsToolCalling: true,
    supportsVision: true,
    reasoning: { type: "none" },
    pricing: {
      inputPerMillionUsd: 2,
      outputPerMillionUsd: 8,
      cacheReadPerMillionUsd: 0.5,
      cacheWritePerMillionUsd: null,
    },
    contextTiers: [],
    speedTiers: [],
    modelTier: "standard",
  },
  {
    providerId: "google",
    modelId: "gemini-2.5-pro",
    displayName: "Gemini 2.5 Pro",
    credentialKind: "apiKey",
    contextWindow: 1_048_576,
    maxOutputTokens: 65_536,
    supportsToolCalling: true,
    supportsVision: true,
    reasoning: { type: "effort", values: ["low", "medium", "high"] },
    pricing: {
      inputPerMillionUsd: 1.25,
      outputPerMillionUsd: 10,
      cacheReadPerMillionUsd: 0.31,
      cacheWritePerMillionUsd: null,
    },
    contextTiers: [],
    speedTiers: [],
    modelTier: "frontier",
  },
  {
    providerId: "xai",
    modelId: "grok-3",
    displayName: "Grok 3",
    credentialKind: "apiKey",
    contextWindow: 131_072,
    maxOutputTokens: 16_384,
    supportsToolCalling: true,
    supportsVision: false,
    reasoning: { type: "none" },
    pricing: {
      inputPerMillionUsd: 3,
      outputPerMillionUsd: 15,
      cacheReadPerMillionUsd: null,
      cacheWritePerMillionUsd: null,
    },
    contextTiers: [],
    speedTiers: [],
    modelTier: "frontier",
  },
  {
    providerId: "groq",
    modelId: "llama-3.3-70b-versatile",
    displayName: "Llama 3.3 70B",
    credentialKind: "apiKey",
    contextWindow: 128_000,
    maxOutputTokens: 32_768,
    supportsToolCalling: true,
    supportsVision: false,
    reasoning: { type: "none" },
    pricing: {
      inputPerMillionUsd: 0.59,
      outputPerMillionUsd: 0.79,
      cacheReadPerMillionUsd: null,
      cacheWritePerMillionUsd: null,
    },
    contextTiers: [],
    speedTiers: [],
    modelTier: "standard",
  },
  {
    providerId: "openrouter",
    modelId: "anthropic/claude-sonnet-4",
    displayName: "Claude Sonnet 4 (OpenRouter)",
    credentialKind: "apiKey",
    contextWindow: 200_000,
    maxOutputTokens: 16_384,
    supportsToolCalling: true,
    supportsVision: true,
    reasoning: { type: "toggle" },
    pricing: {
      inputPerMillionUsd: 3,
      outputPerMillionUsd: 15,
      cacheReadPerMillionUsd: null,
      cacheWritePerMillionUsd: null,
    },
    contextTiers: [],
    speedTiers: [],
    modelTier: "frontier",
  },
  {
    providerId: "vercel",
    modelId: "openai/gpt-4o",
    displayName: "GPT-4o (Vercel)",
    credentialKind: "apiKey",
    contextWindow: 128_000,
    maxOutputTokens: 16_384,
    supportsToolCalling: true,
    supportsVision: true,
    reasoning: { type: "none" },
    pricing: {
      inputPerMillionUsd: 2.5,
      outputPerMillionUsd: 10,
      cacheReadPerMillionUsd: null,
      cacheWritePerMillionUsd: null,
    },
    contextTiers: [],
    speedTiers: [],
    modelTier: "standard",
  },
];

function normalizeSessionSummary(session: SessionSummary): SessionSummary_Serialize {
  return {
    id: session.id,
    projectId: session.projectId,
    parentSessionId: session.parentSessionId ?? null,
    forkFromSeq: session.forkFromSeq ?? null,
    title: session.title,
    modelProvider: session.modelProvider ?? null,
    modelId: session.modelId ?? null,
    credentialKind: session.credentialKind ?? null,
    credentialId: session.credentialId ?? null,
    reasoningEffort: session.reasoningEffort ?? null,
    agentName: session.agentName ?? null,
    systemPromptOverride: session.systemPromptOverride ?? null,
    workspaceMode: session.workspaceMode ?? "inherit",
    worktreePath: session.worktreePath ?? null,
    worktreeBranch: session.worktreeBranch ?? null,
    executionDeviceId: session.executionDeviceId ?? null,
    executionSshHost: session.executionSshHost ?? null,
    isolationMode: session.isolationMode ?? "local-checkout",
    agentState: session.agentState ?? "idle",
    unreadMailCount: session.unreadMailCount ?? 0,
    runtimeKind: session.runtimeKind ?? "native",
    acpAgentId: session.acpAgentId ?? null,
    acpSessionId: session.acpSessionId ?? null,
    integrationThread: session.integrationThread
      ? {
          connectorId: session.integrationThread.connectorId,
          accountId: session.integrationThread.accountId ?? null,
          kind: session.integrationThread.kind,
          scopeLabel: session.integrationThread.scopeLabel,
          scopedToolsOnly: session.integrationThread.scopedToolsOnly,
          readOnly: session.integrationThread.readOnly,
          watchIntervalMins: session.integrationThread.watchIntervalMins ?? null,
          unreadCount: session.integrationThread.unreadCount,
          digestSummary: session.integrationThread.digestSummary,
          digestUpdatedAtMs: session.integrationThread.digestUpdatedAtMs,
          routeInherited: session.integrationThread.routeInherited ?? true,
          linkedExternalChatId: session.integrationThread.linkedExternalChatId ?? null,
        }
      : null,
    pinned: session.pinned ?? false,
    archived: session.archived ?? false,
    markedUnread: session.markedUnread ?? false,
    sortOrder: session.sortOrder ?? null,
    lastMessageAtMs: session.lastMessageAtMs ?? null,
    createdAtMs: session.createdAtMs,
    updatedAtMs: session.updatedAtMs,
  };
}

function estimatePreviewTokens(
  messages: readonly ChatMessageView_Serialize[],
  windowStart: number,
): number {
  let chars = 0;
  for (const msg of messages) {
    if (msg.seq < windowStart) continue;
    for (const part of msg.parts) {
      if (part.type === "text") {
        chars += part.text.length;
      } else if (part.type === "artifactImage") {
        chars += 1024;
      }
    }
  }
  return Math.ceil(chars / 4);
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
    pinned: false,
    defaultRoute: null,
    createdAtMs: baseNow,
    updatedAtMs: baseNow,
  };
  projects.set(generalProject.id, generalProject);
  for (const project of seed.projects ?? []) {
    projects.set(project.id, {
      ...project,
      pinned: Boolean(project.pinned),
      defaultRoute: project.defaultRoute ?? null,
      roots: [...project.roots],
    });
  }

  const sessions = new Map<string, SessionSummary_Serialize>();
  for (const session of seed.sessions ?? []) {
    sessions.set(session.id, normalizeSessionSummary(session));
  }

  const messages: PreviewMessageSeed[] = (seed.messages ?? []).map((msg) => ({
    ...msg,
    parts: msg.parts ? msg.parts.map((part) => ({ ...part })) : undefined,
  }));

  const compactWindowStarts = new Map<string, number>();
  const attachedImages = new Map<string, AttachedImageView>();
  const previewTunnels = new Map<string, PreviewTunnelView_Serialize>();
  const activeTurnControllers = new Map<string, AbortController>();
  const activeTurnEventForwarders = new Map<string, (event: TurnEvent_Deserialize) => void>();
  const queuedMessagesBySession = new Map<string, QueuedMessage[]>();
  let nextQueueId = 1;
  const plansBySession = new Map<string, PlanRecord_Serialize[]>();
  for (const [sid, list] of Object.entries(seed.plansBySession ?? {})) {
    plansBySession.set(
      sid,
      list.map((p) => ({ ...p })),
    );
  }
  const todosBySession = new Map<string, TodoItem[]>();
  for (const [sid, list] of Object.entries(seed.todosBySession ?? {})) {
    todosBySession.set(
      sid,
      list.map((t) => ({ ...t })),
    );
  }
  const sessionMailRecords: SessionMailRecord_Serialize[] = (seed.sessionMail ?? []).map(
    (mail) => ({
      ...mail,
      contextRefs: mail.contextRefs.map((ref) => ({ ...ref })),
    }),
  );
  let pendingReviews: ReviewProposalView_Serialize[] = (seed.pendingReviews ?? []).map((item) => ({
    ...item,
    proposal: { ...item.proposal },
    diff: {
      ...item.diff,
      hunks: item.diff.hunks.map((h) => ({ ...h, lines: h.lines.map((l) => ({ ...l })) })),
    },
  }));
  let userMemory = seed.memoryContents?.user ?? "";
  let globalMemory = seed.memoryContents?.global ?? "";
  const projectMemories = new Map<string, string>(
    Object.entries(seed.memoryContents?.byProject ?? {}),
  );
  let archivistConfig: ArchivistConfig_Serialize = {
    enabled: seed.archivistConfig?.enabled ?? true,
    approvalRequired:
      seed.archivistConfig?.approvalMode !== undefined
        ? seed.archivistConfig.approvalMode === "review-all"
        : (seed.archivistConfig?.approvalRequired ?? true),
    approvalMode:
      seed.archivistConfig?.approvalMode ??
      (seed.archivistConfig?.approvalRequired === false ? "auto-all" : "review-all"),
    toolCountThreshold: seed.archivistConfig?.toolCountThreshold ?? 10,
    curatorModel: seed.archivistConfig?.curatorModel
      ? {
          ...seed.archivistConfig.curatorModel,
          credentialId: seed.archivistConfig.curatorModel.credentialId ?? null,
        }
      : null,
    skipOnLocalSmall: seed.archivistConfig?.skipOnLocalSmall ?? true,
  };
  let memoryAutoWrites: MemoryAutoWriteRecord_Serialize[] = (seed.memoryAutoWrites ?? []).map(
    (item) => ({ ...item }),
  );
  const activeSkillsByProject = new Map<string, SkillSummaryView_Serialize[]>();
  for (const [pid, list] of Object.entries(seed.activeSkillsByProject ?? {})) {
    activeSkillsByProject.set(
      pid,
      list.map((s) => ({ ...s })),
    );
  }
  const pluginsMap = new Map<string, PluginSummary_Serialize>();
  for (const p of seed.plugins ?? []) {
    pluginsMap.set(p.id, { ...p });
  }
  const mcpServersByProject = new Map<string, McpServerStatusView[]>();
  const userMcpServers = new Map<string, McpServerStatusView>();
  for (const [pid, list] of Object.entries(seed.mcpServersByProject ?? {})) {
    mcpServersByProject.set(
      pid,
      list.map((s) => ({ ...s, tools: s.tools.map((t) => ({ ...t })) })),
    );
  }
  const schedulesMap = new Map<string, ScheduleRecord_Serialize>();
  for (const sched of seed.schedules ?? []) {
    schedulesMap.set(sched.id, { ...sched, targetSessionId: sched.targetSessionId ?? null });
  }
  const scheduleRunsById = new Map<string, ScheduleRunRecord_Serialize[]>();
  for (const [sid, list] of Object.entries(seed.scheduleRunsById ?? {})) {
    scheduleRunsById.set(
      sid,
      list.map((r) => ({ ...r })),
    );
  }
  const projectHooksByProject = new Map<string, HooksTrustStatusView_Serialize[]>();
  for (const [pid, list] of Object.entries(seed.projectHooksByProject ?? {})) {
    projectHooksByProject.set(
      pid,
      list.map((h) => ({ ...h, files: h.files.map((f) => ({ ...f })) })),
    );
  }
  let trajectoryConfig: TrajectoryConfig = seed.trajectoryConfig
    ? { ...seed.trajectoryConfig }
    : { enabled: true, retentionDays: 30 };
  let trajectoryStats: TrajectoryStats_Serialize = seed.trajectoryStats
    ? { ...seed.trajectoryStats, byTier: seed.trajectoryStats.byTier.map((t) => ({ ...t })) }
    : {
        eventCount: 0,
        sessionCount: 0,
        oldestEventMs: null,
        newestEventMs: null,
        byTier: [],
      };
  const policyByTier = new Map<ModelTier, PolicyOverviewView_Serialize>();
  for (const tier of ["frontier", "standard", "local-small"] as const) {
    const seeded = seed.policyOverviews?.[tier];
    policyByTier.set(
      tier,
      seeded
        ? { ...seeded, versions: seeded.versions.map((v) => ({ ...v })) }
        : {
            tier,
            content: "",
            charCount: 0,
            capChars: 2200,
            ruleCount: 0,
            maxRules: 12,
            activeVersion: null,
            versions: [],
            regression: null,
            verification: null,
          },
    );
  }
  let desktopPreferences: DesktopPreferences_Serialize = seed.desktopPreferences
    ? { ...seed.desktopPreferences }
    : {
        notificationsEnabled: true,
        trayEnabled: true,
        autostartEnabled: true,
        quickLauncherShortcut: null,
        autoUpdateOnStartup: true,
        autoResumeInterruptedTasks: true,
      };
  let recoveryTasks: RecoveryTaskView_Serialize[] = seed.recoveryTasks
    ? seed.recoveryTasks.map((task) => ({ ...task }))
    : [];
  let backgroundProcesses: BackgroundProcessSummary_Serialize[] = seed.backgroundProcesses
    ? seed.backgroundProcesses.map((proc) => ({ ...proc }))
    : [];
  const previewShells: ShellProfile_Serialize[] = seed.terminalShells
    ? seed.terminalShells.map((s) => ({ ...s, defaultArgs: [...s.defaultArgs] }))
    : [
        {
          id: "pwsh",
          label: "PowerShell 7",
          family: "power-shell",
          executable: "pwsh.exe",
          defaultArgs: [],
          isOsDefault: true,
          supportsOsc133: true,
          supportsCleanMode: true,
          agentEligible: true,
        },
        {
          id: "git-bash",
          label: "Git Bash",
          family: "bash",
          executable: "bash.exe",
          defaultArgs: ["--login"],
          isOsDefault: false,
          supportsOsc133: true,
          supportsCleanMode: true,
          agentEligible: true,
        },
        {
          id: "cmd",
          label: "Command Prompt",
          family: "cmd",
          executable: "cmd.exe",
          defaultArgs: [],
          isOsDefault: false,
          supportsOsc133: false,
          supportsCleanMode: false,
          agentEligible: false,
        },
      ];
  let previewTerminalConfig: TerminalToolConfig_Serialize = seed.terminalConfig
    ? {
        ...seed.terminalConfig,
        customShell: seed.terminalConfig.customShell
          ? {
              ...seed.terminalConfig.customShell,
              args: [...seed.terminalConfig.customShell.args],
            }
          : null,
      }
    : {
        enabled: true,
        defaultShellId: null,
        loadUserProfileForAgent: false,
        allowWslForAgent: false,
        osContainmentEnabled: true,
        customShell: null,
      };
  const previewTerminals = new Map<string, TerminalMeta_Serialize>();
  const previewTerminalBuffers = new Map<string, string>();
  const previewTerminalStreams = new Map<
    string,
    { seq: number; onEvent: (ev: TerminalStreamEvent_Deserialize) => void }
  >();
  for (const term of seed.terminals ?? []) {
    previewTerminals.set(term.id, { ...term, size: { ...term.size }, lease: { ...term.lease } });
    previewTerminalBuffers.set(term.id, term.tailPreview || `${term.shellLabel}> `);
  }
  const wakeLockActive = seed.wakeLockActive ?? false;
  let webSearchConfig: WebSearchConfigView_Serialize = seed.webSearchConfig
    ? { ...seed.webSearchConfig }
    : {
        provider: "duckduckgo",
        searxngUrl: null,
        hasTavilyKey: false,
        hasBraveKey: false,
      };
  let subagentRoleRoutes: SubagentRoleRoutesView = seed.subagentRoleRoutes
    ? { routes: seed.subagentRoleRoutes.routes.map((r) => ({ ...r })) }
    : { routes: [] };
  let previewStorageFootprint = seed.diagnosticsReport
    ? { ...seed.diagnosticsReport.storage }
    : {
        dbBytes: 262_144,
        artifactsBytes: 524_288,
        checkpointsBytes: 1_048_576,
        totalBytes: 1_835_008,
      };
  let previewSecretScan = seed.diagnosticsReport
    ? {
        ...seed.diagnosticsReport.secretScan,
        findingsByKind: { ...seed.diagnosticsReport.secretScan.findingsByKind },
      }
    : {
        dbMessagesAffected: 0,
        dbRecapsAffected: 0,
        memoryFilesAffected: 0,
        totalHits: 0,
        findingsByKind: {},
      };
  let previewDiagnosticsChecks = seed.diagnosticsReport
    ? seed.diagnosticsReport.checks.map((c) => ({ ...c, details: [...c.details] }))
    : null;

  const buildTranscript = (sessionId: string): SessionTranscriptView_Serialize => {
    const session = sessions.get(sessionId);
    if (!session) {
      throw new Error(`Session '${sessionId}' not found.`);
    }
    const windowStart = compactWindowStarts.get(sessionId) ?? 0;
    const sessionMessages: ChatMessageView_Serialize[] = messages
      .filter((msg) => msg.sessionId === sessionId)
      .sort((a, b) => a.seq - b.seq)
      .map((msg) => ({
        seq: msg.seq,
        role: msg.role ?? "user",
        parts:
          msg.parts && msg.parts.length > 0
            ? msg.parts.map((part) => ({ ...part }))
            : [{ type: "text", text: msg.text }],
        createdAtMs: msg.createdAtMs ?? session.updatedAtMs,
      }));
    return {
      session: { ...session },
      messages: sessionMessages,
      plans: (plansBySession.get(sessionId) ?? []).map((p) => ({ ...p })),
      todos: (todosBySession.get(sessionId) ?? []).map((t) => ({ ...t })),
      compactWindowStart: windowStart,
      estimatedWindowTokens: estimatePreviewTokens(sessionMessages, windowStart),
      permissionMode: resolveEffectiveSessionMode(sessionId),
    };
  };

  interface PreviewApiKeySlot {
    id: string;
    providerId: string;
    label: string;
    apiKey: string;
    isDefault: boolean;
    createdAtMs: number;
    updatedAtMs: number;
  }

  const providerMetaById = new Map(BUILTIN_PROVIDERS.map((meta) => [meta.id, meta]));

  const apiKeySlots = new Map<string, PreviewApiKeySlot>();
  const localEndpointKeys = new Map<string, string>();

  const nextAutoLabel = (providerId: string): string => {
    const base = providerMetaById.get(providerId)?.displayName ?? providerId;
    const existingLabels = new Set(
      Array.from(apiKeySlots.values())
        .filter((slot) => slot.providerId === providerId)
        .map((slot) => slot.label.toLowerCase()),
    );
    let idx = 1;
    while (existingLabels.has(`${base} #${idx}`.toLowerCase())) {
      idx += 1;
    }
    return `${base} #${idx}`;
  };

  const ensureDefaultApiKeyForProvider = (providerId: string) => {
    const siblings = Array.from(apiKeySlots.values())
      .filter((slot) => slot.providerId === providerId)
      .sort((a, b) => a.createdAtMs - b.createdAtMs);
    if (siblings.length === 0) {
      return;
    }
    if (!siblings.some((slot) => slot.isDefault)) {
      const first = siblings[0];
      if (first) {
        first.isDefault = true;
      }
    }
  };

  const buildApiKeyView = (slot: PreviewApiKeySlot): ApiKeyAccountView => ({
    id: slot.id,
    providerId: slot.providerId,
    providerDisplayName: providerMetaById.get(slot.providerId)?.displayName ?? slot.providerId,
    label: slot.label,
    maskedKey: maskPreviewSecret(slot.apiKey),
    isDefault: slot.isDefault,
    shadowedBySubscription: false,
    createdAtMs: slot.createdAtMs,
  });

  const sortedApiKeyViews = (): ApiKeyAccountView[] =>
    Array.from(apiKeySlots.values())
      .sort((a, b) => {
        if (a.providerId !== b.providerId) return a.providerId.localeCompare(b.providerId);
        if (a.isDefault !== b.isDefault) return a.isDefault ? -1 : 1;
        return a.createdAtMs - b.createdAtMs;
      })
      .map(buildApiKeyView);

  const buildCredentialAccountsOverview = (): CredentialAccountsOverview => ({
    apiKeys: sortedApiKeyViews(),
  });

  for (const [providerId, key] of Object.entries(seed.providerKeys ?? {})) {
    const trimmed = key.trim();
    if (trimmed.length === 0) continue;
    if (!providerMetaById.has(providerId)) {
      localEndpointKeys.set(providerId, trimmed);
      continue;
    }
    const now = nextTimestamp();
    const id = nextId(`acc-api-${providerId}`);
    apiKeySlots.set(id, {
      id,
      providerId,
      label: nextAutoLabel(providerId),
      apiKey: trimmed,
      isDefault: true,
      createdAtMs: now,
      updatedAtMs: now,
    });
  }

  for (const seeded of seed.apiKeyAccounts ?? []) {
    const trimmed = seeded.apiKey.trim();
    if (trimmed.length === 0) continue;
    const now = nextTimestamp();
    const id = seeded.id ?? nextId(`acc-api-${seeded.providerId}`);
    const hasSibling = Array.from(apiKeySlots.values()).some(
      (slot) => slot.providerId === seeded.providerId,
    );
    const isDefault = seeded.isDefault ?? !hasSibling;
    if (isDefault) {
      for (const slot of apiKeySlots.values()) {
        if (slot.providerId === seeded.providerId) {
          slot.isDefault = false;
        }
      }
    }
    apiKeySlots.set(id, {
      id,
      providerId: seeded.providerId,
      label: seeded.label.trim() || nextAutoLabel(seeded.providerId),
      apiKey: trimmed,
      isDefault,
      createdAtMs: now,
      updatedAtMs: now,
    });
  }
  for (const meta of BUILTIN_PROVIDERS) {
    ensureDefaultApiKeyForProvider(meta.id);
  }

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
  const modelVisibility: Record<string, boolean> = { ...(seed.modelVisibility ?? {}) };
  for (const ov of seed.localOverrides ?? []) {
    localOverrides.set(`${ov.endpointId}::${ov.modelId}`, { ...ov });
  }

  const clonePolicy = (policy: PermissionPolicy_Deserialize): PermissionPolicy_Serialize => ({
    mode: policy.mode,
    outsideProjectRead: policy.outsideProjectRead,
    projectWrite: policy.projectWrite,
    outsideProjectWrite: policy.outsideProjectWrite,
    shell: policy.shell,
    webFetch: policy.webFetch,
    webSearch: policy.webSearch,
    mcp: policy.mcp,
    connectorRead: policy.connectorRead ?? "ask",
    connectorWrite: policy.connectorWrite ?? "ask",
    shellPrefixAllowlist: [...(policy.shellPrefixAllowlist ?? [])],
    projectAllowedTools: [...(policy.projectAllowedTools ?? [])],
    denyRules: [...(policy.denyRules ?? [])],
  });

  const SHELL_TOOL_NAMES = new Set(["shell", "bg_start", "bash", "powershell", "pwsh", "cmd"]);
  const UNSAFE_SHELL_VERBS = new Set([
    "shell",
    "bash",
    "sh",
    "zsh",
    "fish",
    "powershell",
    "pwsh",
    "cmd",
    "cmd.exe",
    "sudo",
    "su",
    "env",
    "exec",
    "eval",
    "xargs",
    "rm",
    "rmdir",
    "unlink",
    "del",
    "erase",
    "rd",
    "ri",
    "remove-item",
    "mv",
    "move",
    "ren",
    "rename",
    "move-item",
    "rename-item",
    "robocopy",
  ]);

  const validatePreviewPolicy = (
    input: PermissionPolicy_Deserialize,
  ): PermissionPolicy_Serialize => {
    const clean = clonePolicy(input);
    clean.projectAllowedTools = Array.from(
      new Set(
        clean.projectAllowedTools
          .map((t) => t.trim())
          .filter((t) => t.length > 0 && !SHELL_TOOL_NAMES.has(t.toLowerCase())),
      ),
    );
    clean.shellPrefixAllowlist = Array.from(
      new Set(clean.shellPrefixAllowlist.map((p) => p.trim()).filter((p) => p.length > 0)),
    );
    for (const prefix of clean.shellPrefixAllowlist) {
      if (/[;\r\n|&><`]|\$\(|\$\{/.test(prefix)) {
        throw new Error(`invalid shell prefix "${prefix}": contains disallowed shell operator`);
      }
      const first = prefix.split(/\s+/)[0]?.toLowerCase() ?? "";
      if (!first || UNSAFE_SHELL_VERBS.has(first)) {
        throw new Error(`shell prefix "${prefix}" starts with a disallowed command verb`);
      }
    }
    clean.denyRules = Array.from(
      new Set(clean.denyRules.map((r) => r.trim()).filter((r) => r.length > 0)),
    );
    for (const rule of clean.denyRules) {
      const openIdx = rule.indexOf("(");
      if (openIdx <= 0 || !rule.endsWith(")") || rule.slice(openIdx + 1, -1).trim().length === 0) {
        throw new Error(`invalid deny rule "${rule}": expected tool(glob) syntax`);
      }
    }
    return clean;
  };

  let globalPermissionPolicy: PermissionPolicy_Serialize = clonePolicy(
    seed.globalPermissionPolicy ?? DEFAULT_PERMISSION_POLICY,
  );
  const projectPermissionPolicies = new Map<string, PermissionPolicy_Serialize>();
  for (const [pid, pol] of Object.entries(seed.projectPermissionPolicies ?? {})) {
    projectPermissionPolicies.set(pid, clonePolicy(pol));
  }
  const resolveEffectiveSessionMode = (sid: string): PermissionMode | null => {
    const trimmed = sid.trim();
    if (trimmed.length === 0) return null;
    const direct = sessionPermissionModes.get(trimmed);
    if (direct) return direct;
    const session = sessions.get(trimmed);
    if (session?.integrationThread?.kind === "bridge" && session.parentSessionId) {
      return sessionPermissionModes.get(session.parentSessionId) ?? null;
    }
    return null;
  };

  const sessionPermissionModes = new Map<string, PermissionMode>();

  const checkpointsBySession = new Map<string, CheckpointRecord[]>();
  for (const [sid, list] of Object.entries(seed.checkpointsBySession ?? {})) {
    checkpointsBySession.set(
      sid,
      list.map((cp) => ({ ...cp })),
    );
  }

  const restorePlansByCheckpoint = new Map<string, RestorePlan>();
  for (const [cid, plan] of Object.entries(seed.restorePlansByCheckpoint ?? {})) {
    restorePlansByCheckpoint.set(cid, {
      targetCheckpointId: plan.targetCheckpointId,
      entries: plan.entries.map((entry) => ({ ...entry })),
    });
  }

  const externalRuntimeModels = new Map<string, CatalogModel_Serialize[]>();
  for (const [runtimeId, list] of Object.entries(seed.externalRuntimeModels ?? {})) {
    externalRuntimeModels.set(
      runtimeId,
      list.map((m) => ({ ...m })),
    );
  }

  const defaultExternalRuntimes: ExternalRuntimeStatus_Serialize[] = [
    {
      runtimeId: "codex",
      providerId: "codex-app-server",
      displayName: "ChatGPT",
      vendorName: "OpenAI",
      protocol: "codex-app-server",
      protocolBadge: "App Server",
      supportsMultipleAccounts: true,
      isolationEnvVar: "CODEX_HOME",
      isCustom: false,
      customCommand: null,
      customArgs: [],
      legalNotice: null,
      binaryFound: false,
      binaryPath: null,
      customBinaryPath: null,
      version: null,
      running: false,
      authenticated: false,
      authMethods: [],
      cachedModelCount: externalRuntimeModels.get("codex")?.length ?? 0,
      lastError: null,
      installHint: "Install the official OpenAI Codex CLI (`npm i -g @openai/codex`).",
      loginCliCommand: "codex login",
      docsUrl: "https://developers.openai.com/codex/app-server",
      accounts: [
        {
          id: "default",
          runtimeId: "codex",
          label: "Personal",
          email: null,
          planType: null,
          authenticated: false,
          isDefault: true,
          usesDefaultHome: true,
          running: false,
          lastError: null,
          createdAtMs: baseNow,
        },
      ],
    },
    {
      runtimeId: "grok-build",
      providerId: "grok-acp",
      displayName: "Grok Build",
      vendorName: "xAI",
      protocol: "acp-stdio",
      protocolBadge: "ACP",
      supportsMultipleAccounts: true,
      isolationEnvVar: "GROK_HOME",
      isCustom: false,
      customCommand: null,
      customArgs: [],
      legalNotice: null,
      binaryFound: false,
      binaryPath: null,
      customBinaryPath: null,
      version: null,
      running: false,
      authenticated: false,
      authMethods: [],
      cachedModelCount: externalRuntimeModels.get("grok-build")?.length ?? 0,
      lastError: null,
      installHint: "Install the official Grok Build / Cursor Agent CLI (`grok` or `agent`).",
      loginCliCommand: "grok login",
      docsUrl: "https://cursor.com/docs/cli/acp",
      accounts: [
        {
          id: "default",
          runtimeId: "grok-build",
          label: "Personal",
          email: null,
          planType: null,
          authenticated: false,
          isDefault: true,
          usesDefaultHome: true,
          running: false,
          lastError: null,
          createdAtMs: baseNow,
        },
      ],
    },
    {
      runtimeId: "antigravity",
      providerId: "antigravity-acp",
      displayName: "Google Antigravity",
      vendorName: "Google",
      protocol: "acp-stdio",
      protocolBadge: "ACP",
      supportsMultipleAccounts: false,
      isolationEnvVar: null,
      isCustom: false,
      customCommand: null,
      customArgs: [],
      legalNotice: null,
      binaryFound: false,
      binaryPath: null,
      customBinaryPath: null,
      version: null,
      running: false,
      authenticated: false,
      authMethods: [],
      cachedModelCount: externalRuntimeModels.get("antigravity")?.length ?? 0,
      lastError: null,
      installHint:
        "Install Google Antigravity CLI (`agy`) from https://antigravity.google/docs/cli/acp/.",
      loginCliCommand: "agy acp --login",
      docsUrl: "https://antigravity.google/docs/cli/acp/",
      accounts: [
        {
          id: "default",
          runtimeId: "antigravity",
          label: "Default",
          email: null,
          planType: null,
          authenticated: false,
          isDefault: true,
          usesDefaultHome: true,
          running: false,
          lastError: null,
          createdAtMs: baseNow,
        },
      ],
    },
    {
      runtimeId: "gemini-cli",
      providerId: "gemini-acp",
      displayName: "Google Gemini CLI",
      vendorName: "Google",
      protocol: "acp-stdio",
      protocolBadge: "ACP",
      supportsMultipleAccounts: true,
      isolationEnvVar: "GEMINI_CLI_HOME",
      isCustom: false,
      customCommand: null,
      customArgs: [],
      legalNotice: null,
      binaryFound: false,
      binaryPath: null,
      customBinaryPath: null,
      version: null,
      running: false,
      authenticated: false,
      authMethods: [],
      cachedModelCount: externalRuntimeModels.get("gemini-cli")?.length ?? 0,
      lastError: null,
      installHint: "Install the official Google Gemini CLI (`npm i -g @google/gemini-cli`).",
      loginCliCommand: "gemini",
      docsUrl: "https://github.com/google-gemini/gemini-cli",
      accounts: [
        {
          id: "default",
          runtimeId: "gemini-cli",
          label: "Personal",
          email: null,
          planType: null,
          authenticated: false,
          isDefault: true,
          usesDefaultHome: true,
          running: false,
          lastError: null,
          createdAtMs: baseNow,
        },
      ],
    },
    {
      runtimeId: "kiro",
      providerId: "kiro-acp",
      displayName: "AWS Kiro CLI",
      vendorName: "AWS",
      protocol: "acp-stdio",
      protocolBadge: "ACP",
      supportsMultipleAccounts: false,
      isolationEnvVar: null,
      isCustom: false,
      customCommand: null,
      customArgs: [],
      legalNotice: null,
      binaryFound: false,
      binaryPath: null,
      customBinaryPath: null,
      version: null,
      running: false,
      authenticated: false,
      authMethods: [],
      cachedModelCount: externalRuntimeModels.get("kiro")?.length ?? 0,
      lastError: null,
      installHint:
        "Install the official AWS Kiro CLI (`kiro-cli`) and sign in with `kiro-cli login`.",
      loginCliCommand: "kiro-cli login",
      docsUrl: "https://kiro.dev/docs/cli/acp/",
      accounts: [
        {
          id: "default",
          runtimeId: "kiro",
          label: "System account",
          email: null,
          planType: null,
          authenticated: false,
          isDefault: true,
          usesDefaultHome: true,
          running: false,
          lastError: null,
          createdAtMs: baseNow,
        },
      ],
    },
    {
      runtimeId: "qwen-code",
      providerId: "qwen-acp",
      displayName: "Qwen Code",
      vendorName: "Alibaba",
      protocol: "acp-stdio",
      protocolBadge: "ACP",
      supportsMultipleAccounts: true,
      isolationEnvVar: "QWEN_HOME",
      isCustom: false,
      customCommand: null,
      customArgs: [],
      legalNotice: null,
      binaryFound: false,
      binaryPath: null,
      customBinaryPath: null,
      version: null,
      running: false,
      authenticated: false,
      authMethods: [],
      cachedModelCount: externalRuntimeModels.get("qwen-code")?.length ?? 0,
      lastError: null,
      installHint: "Install the official Qwen Code CLI (`npm i -g @qwen-code/qwen-code`).",
      loginCliCommand: "qwen",
      docsUrl: "https://github.com/QwenLM/qwen-code",
      accounts: [
        {
          id: "default",
          runtimeId: "qwen-code",
          label: "Personal",
          email: null,
          planType: null,
          authenticated: false,
          isDefault: true,
          usesDefaultHome: true,
          running: false,
          lastError: null,
          createdAtMs: baseNow,
        },
      ],
    },
    {
      runtimeId: "opencode",
      providerId: "opencode-acp",
      displayName: "OpenCode",
      vendorName: "OpenCode",
      protocol: "acp-stdio",
      protocolBadge: "ACP",
      supportsMultipleAccounts: true,
      isolationEnvVar: "OPENCODE_CONFIG_DIR",
      isCustom: false,
      customCommand: null,
      customArgs: [],
      legalNotice: null,
      binaryFound: false,
      binaryPath: null,
      customBinaryPath: null,
      version: null,
      running: false,
      authenticated: false,
      authMethods: [],
      cachedModelCount: externalRuntimeModels.get("opencode")?.length ?? 0,
      lastError: null,
      installHint: "Install the official OpenCode CLI (`opencode`).",
      loginCliCommand: "opencode auth login",
      docsUrl: "https://opencode.ai/docs/acp/",
      accounts: [
        {
          id: "default",
          runtimeId: "opencode",
          label: "Personal",
          email: null,
          planType: null,
          authenticated: false,
          isDefault: true,
          usesDefaultHome: true,
          running: false,
          lastError: null,
          createdAtMs: baseNow,
        },
      ],
    },
    {
      runtimeId: "claude-cli",
      providerId: "claude-cli",
      displayName: "Claude Code (CLI)",
      vendorName: "Anthropic",
      protocol: "claude-stream-json",
      protocolBadge: "Claude CLI",
      supportsMultipleAccounts: true,
      isolationEnvVar: "CLAUDE_CONFIG_DIR",
      isCustom: false,
      customCommand: null,
      customArgs: [],
      legalNotice:
        "Commercial / API / Bedrock / Vertex / Foundry / Enterprise only — consumer Claude Pro/Max OAuth is blocked in third-party apps per Anthropic Terms of Service.",
      binaryFound: false,
      binaryPath: null,
      customBinaryPath: null,
      version: null,
      running: false,
      authenticated: false,
      authMethods: [],
      cachedModelCount: externalRuntimeModels.get("claude-cli")?.length ?? 0,
      lastError: null,
      installHint:
        "Install the official Claude Code CLI (`claude`) and authenticate with an Anthropic API key, Bedrock, Vertex AI, Foundry, or Enterprise credentials.",
      loginCliCommand: "claude auth status",
      docsUrl: "https://code.claude.com/docs/en/legal-and-compliance",
      accounts: [
        {
          id: "default",
          runtimeId: "claude-cli",
          label: "Personal",
          email: null,
          planType: null,
          authenticated: false,
          isDefault: true,
          usesDefaultHome: true,
          running: false,
          lastError: null,
          createdAtMs: baseNow,
        },
      ],
    },
  ];

  const externalRuntimes: ExternalRuntimeStatus_Serialize[] = defaultExternalRuntimes.map(
    (base) => {
      const override = seed.externalRuntimes?.find((r) => r.runtimeId === base.runtimeId);
      if (!override) return base;
      return {
        ...base,
        ...override,
        authMethods: override.authMethods ? [...override.authMethods] : [...base.authMethods],
        accounts: override.accounts
          ? override.accounts.map((a) => ({ ...a }))
          : base.accounts.map((a) => ({ ...a })),
      };
    },
  );

  const cloneExternalRuntime = (
    rt: ExternalRuntimeStatus_Serialize,
  ): ExternalRuntimeStatus_Serialize => ({
    ...rt,
    customArgs: [...(rt.customArgs ?? [])],
    authMethods: rt.authMethods.map((m) => ({ ...m })),
    accounts: rt.accounts.map((a) => ({ ...a })),
  });

  const findExternalRuntime = (runtimeId: string): ExternalRuntimeStatus_Serialize => {
    const rt = externalRuntimes.find((r) => r.runtimeId === runtimeId);
    if (!rt) {
      throw new Error(`Unknown external runtime '${runtimeId}'.`);
    }
    return rt;
  };

  let lspStatus: LspStatusOverview_Serialize = {
    enabled: true,
    autoDiagnostics: true,
    activeServerCount: 0,
    servers: [
      {
        language: "rust",
        displayName: "Rust",
        binaryFound: true,
        binaryPath: "/usr/bin/rust-analyzer",
        customBinaryPath: null,
        version: "rust-analyzer 1.85.0",
        activeInstances: 0,
        installHint: "Install with `rustup component add rust-analyzer`.",
      },
      {
        language: "typescript",
        displayName: "TypeScript / JavaScript",
        binaryFound: true,
        binaryPath: "/usr/bin/typescript-language-server",
        customBinaryPath: null,
        version: "typescript-language-server 4.3.3",
        activeInstances: 0,
        installHint: "Install with `npm install -g typescript-language-server typescript`.",
      },
      {
        language: "python",
        displayName: "Python",
        binaryFound: false,
        binaryPath: null,
        customBinaryPath: null,
        version: null,
        activeInstances: 0,
        installHint: "Install with `pip install basedpyright` or `npm install -g pyright`.",
      },
      {
        language: "go",
        displayName: "Go",
        binaryFound: false,
        binaryPath: null,
        customBinaryPath: null,
        version: null,
        activeInstances: 0,
        installHint: "Install with `go install golang.org/x/tools/gopls@latest`.",
      },
      {
        language: "cpp",
        displayName: "C / C++",
        binaryFound: false,
        binaryPath: null,
        customBinaryPath: null,
        version: null,
        activeInstances: 0,
        installHint: "Install `clangd` via LLVM or your OS package manager.",
      },
    ],
    ...(seed.lspStatus ?? {}),
  };

  const previewReflexes: ReflexRecord_Serialize[] = (seed.reflexes ?? []).map((r) => ({
    ...r,
    params: [...r.params],
    steps: r.steps.map((s) => ({ ...s, assertions: s.assertions.map((a) => ({ ...a })) })),
  }));
  const previewReflexRuns: Record<string, ReflexRunRecord_Serialize[]> = {};
  const previewReflexSuggestions: ReflexSuggestion[] = (seed.reflexSuggestions ?? []).map((s) => ({
    ...s,
    toolNames: [...s.toolNames],
  }));
  const dismissedSuggestionsByProject = new Map<string, Set<string>>();
  const previewArenaRuns = new Map<string, ArenaRunView_Serialize>();
  let previewGlobalArenaDefaults: ArenaDefaultsConfig_Serialize = {
    contenders: [],
    judge: null,
    autoGraft: true,
    defaultVerifyCommand: null,
  };
  const previewProjectArenaDefaults = new Map<string, ArenaDefaultsConfig_Serialize>();
  const previewPersistentRuns = new Map<string, PersistentRunView_Serialize>();
  let previewGlobalPersistentDefaults: PersistentDefaultsConfig_Serialize = {
    model: null,
    deadlineSecs: 3600,
    maxCycles: 12,
    tokenBudget: null,
    costBudgetUsd: null,
    isolation: "overlay-cow",
    defaultVerifyCommand: null,
    enableSelfAudit: true,
  };
  const previewProjectPersistentDefaults = new Map<string, PersistentDefaultsConfig_Serialize>();
  const previewSwarmRuns = new Map<string, SwarmRunView_Serialize>();
  let previewGlobalSwarmDefaults: SwarmDefaultsConfig_Serialize = {
    coordinator: null,
    workerModel: null,
    useRoleRoutes: false,
    maxWorkers: 3,
    isolation: "overlay-cow",
    defaultVerifyCommand: null,
  };
  const previewProjectSwarmDefaults = new Map<string, SwarmDefaultsConfig_Serialize>();

  const appendPreviewArenaMessage = (
    sessionId: string,
    role: "user" | "assistant",
    text: string,
  ) => {
    const session = sessions.get(sessionId);
    const trimmed = text.trim();
    if (!session || trimmed.length === 0) return;
    const existingSeqs = messages.filter((m) => m.sessionId === sessionId).map((m) => m.seq);
    const nextSeq = (existingSeqs.length > 0 ? Math.max(...existingSeqs) : 0) + 1;
    const now = nextTimestamp();
    messages.push({
      sessionId,
      projectId: session.projectId,
      seq: nextSeq,
      role,
      text: trimmed,
      parts: [{ type: "text", text: trimmed }],
      createdAtMs: now,
    });
    session.updatedAtMs = now;
  };

  let browserStatus: BrowserRuntimeStatus_Serialize = {
    enabled: true,
    headless: true,
    allowLocalhost: true,
    profileMode: "persistent",
    persistentProfilePath: "/preview/seri-data/browser-profile",
    persistentProfileHasData: true,
    binaryFound: true,
    browserKind: "edge",
    binaryPath: "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
    customBinaryPath: null,
    activeSessions: [],
    installHint:
      "Install Microsoft Edge, Google Chrome, or Brave, or configure a custom Chromium binary path in Settings → Browser.",
    ...(seed.browserStatus ?? {}),
  };

  interface PreviewLocalWhisperSpec {
    id: LocalWhisperModelId;
    displayName: string;
    description: string;
    recommended: boolean;
    totalSizeBytes: number;
  }

  const PREVIEW_LOCAL_WHISPER_SPECS: Record<LocalWhisperModelId, PreviewLocalWhisperSpec> = {
    "tiny-q8": {
      id: "tiny-q8",
      displayName: "Whisper Tiny (Q8)",
      description: "Fast offline starter (~44 MB). Low memory, multilingual.",
      recommended: true,
      totalSizeBytes: 44_324_067,
    },
    base: {
      id: "base",
      displayName: "Whisper Base",
      description: "Balanced multilingual accuracy (~293 MB).",
      recommended: false,
      totalSizeBytes: 292_886_385,
    },
    "large-v3-turbo-q": {
      id: "large-v3-turbo-q",
      displayName: "Whisper Large V3 Turbo (Q)",
      description: "Top bilingual Spanish & English accuracy (~478 MB).",
      recommended: false,
      totalSizeBytes: 478_352_393,
    },
  };
  const PREVIEW_LOCAL_WHISPER_ORDER: readonly LocalWhisperModelId[] = [
    "tiny-q8",
    "base",
    "large-v3-turbo-q",
  ];

  const defaultApiModelForVoiceProvider = (provider: VoiceProviderKind): string | null => {
    switch (provider) {
      case "local-whisper":
        return null;
      case "open-ai-api":
        return "gpt-4o-mini-transcribe";
      case "groq-api":
        return "whisper-large-v3-turbo";
      case "google-gemini-api":
        return "gemini-2.5-flash";
      case "custom-open-ai-compat":
        return "whisper-1";
    }
  };

  const voiceProviderDisplayName = (provider: VoiceProviderKind): string => {
    switch (provider) {
      case "local-whisper":
        return "Local Whisper";
      case "open-ai-api":
        return "OpenAI API";
      case "groq-api":
        return "Groq API";
      case "google-gemini-api":
        return "Google Gemini API";
      case "custom-open-ai-compat":
        return "Custom OpenAI-Compatible";
    }
  };

  let voiceConfig: VoiceConfig_Serialize = {
    enabled: true,
    provider: "local-whisper",
    localModel: "tiny-q8",
    language: null,
    initialPrompt: null,
    inputDeviceId: null,
    apiModel: null,
    customBaseUrl: null,
    credentialId: null,
    autoSend: false,
    shortcutEnabled: true,
    maxDurationSecs: 120,
    ...(seed.voiceConfig ?? {}),
  };
  let voiceCustomApiKey: string | null = seed.voiceCustomApiKey?.trim() || null;
  const voiceInstalledModels = new Set<LocalWhisperModelId>(seed.voiceInstalledModels ?? []);
  let voiceLoadedModel: LocalWhisperModelId | null =
    seed.voiceLoadedModel && voiceInstalledModels.has(seed.voiceLoadedModel)
      ? seed.voiceLoadedModel
      : null;
  const voiceDownloadControllers = new Map<LocalWhisperModelId, AbortController>();
  const previewAudioDevices: AudioInputDeviceView[] = (
    seed.audioInputDevices ?? [
      {
        id: "default-mic",
        name: "System Microphone (Preview)",
        isDefault: true,
        sampleRate: 48_000,
        channels: 1,
      },
      {
        id: "usb-mic",
        name: "USB Studio Mic",
        isDefault: false,
        sampleRate: 48_000,
        channels: 2,
      },
    ]
  ).map((dev) => ({ ...dev }));
  let voiceSessionState: VoiceSessionState = { state: "idle" };
  const voiceSessionListeners = new Set<(event: VoiceSessionEvent_Deserialize) => void>();
  const voiceDownloadListeners = new Set<(event: VoiceDownloadProgressEvent_Deserialize) => void>();
  const connectorStatusListeners = new Set<
    (event: ConnectorStatusChangedEvent_Deserialize) => void
  >();
  const connectorAuthListeners = new Set<(event: ConnectorAuthProgressEvent_Deserialize) => void>();
  const remoteStatusListeners = new Set<(status: RemoteHostStatus_Serialize) => void>();
  const syncStatusListeners = new Set<(status: SyncStatusView_Serialize) => void>();
  let previewSyncStatus: SyncStatusView_Serialize = {
    configured: false,
    deviceId: "dev-preview-local",
    deviceName: "This computer",
    vaultId: null,
    transportKind: "none",
    transportLabel: null,
    lastSyncAtMs: null,
    lastError: null,
  };
  let previewSyncRecoveryCode: string | null = null;
  let previewP2pPeers: TrustedPeerRecord_Serialize[] = [];
  let previewRemoteConfig: RemoteHostConfig_Serialize = {
    enabled: false,
    bindMode: "lan",
    port: 47892,
    hostName: "This computer",
    publicBaseUrl: null,
  };
  const previewPairedDevices: PairedDeviceRecord_Serialize[] = [];
  let previewActivePairing: RemotePairingChallenge | null = null;

  const defaultConnectorToolsCaps = {
    chatChannel: false,
    tools: true,
    triggers: false,
    remoteApprovals: false,
    streamingEdits: false,
    threads: false,
    attachmentsIn: false,
    attachmentsOut: false,
    reactions: false,
  };
  const telegramCaps = {
    chatChannel: true,
    tools: true,
    triggers: false,
    remoteApprovals: true,
    streamingEdits: true,
    threads: true,
    attachmentsIn: true,
    attachmentsOut: false,
    reactions: false,
  };
  const connectorDescriptors: ConnectorDescriptor_Serialize[] = [
    {
      id: "telegram",
      displayName: "Telegram",
      tagline: "Chat with Seri from Telegram DMs, send voice notes, and approve actions remotely.",
      category: "messaging",
      backend: "native",
      iconKey: "telegram",
      docsUrl: "https://core.telegram.org/bots/tutorial",
      capabilities: telegramCaps,
      authModes: [
        {
          id: "bot-token",
          label: "Bot Token",
          badge: "Fast",
          description:
            "Create a private Telegram bot via @BotFather. Runs via outbound long-polling with zero webhooks or open ports.",
          unlockedCapabilities: telegramCaps,
          flow: {
            kind: "secret-paste",
            helperActions: [
              {
                kind: "open-url",
                label: "Open @BotFather",
                url: "https://t.me/BotFather",
              },
            ],
            numberedHints: [
              "Open @BotFather in Telegram, send /newbot, and copy the HTTP API token.",
              "Paste the bot token below. Seri validates it live and saves it in your OS Keychain.",
              "After connecting, use Pair Owner so only your Telegram account can message Seri.",
            ],
            fields: [
              {
                key: "bot_token",
                label: "Bot Token",
                description: "Issued by @BotFather (format: 123456789:AAH...).",
                fieldType: { kind: "secret" },
                required: true,
                placeholder: "123456789:AAH...",
                defaultValue: null,
                prefixHint: null,
              },
            ],
            smartPrefixRouting: false,
            requiresPairingStep: true,
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "slack",
      displayName: "Slack",
      tagline:
        "Chat with Seri via Slack Socket Mode, approve actions with Block Kit buttons, or use Slack MCP tools.",
      category: "team-chat",
      backend: "hybrid",
      iconKey: "slack",
      docsUrl: "https://api.slack.com/apis/socket-mode",
      capabilities: telegramCaps,
      authModes: [
        {
          id: "socket-mode",
          label: "Full Chat Bridge (Socket Mode)",
          badge: "Recommended",
          description:
            "1-click prefilled Slack App Manifest + Socket Mode WSS. Runs 100% outbound from your machine.",
          unlockedCapabilities: telegramCaps,
          flow: {
            kind: "secret-paste",
            helperActions: [
              {
                kind: "open-url",
                label: "Create Slack App (1-Click Manifest)",
                url: "https://api.slack.com/apps?new_app=1",
              },
              {
                kind: "copy-snippet",
                label: "Copy Manifest YAML",
                snippet: "display_information:\n  name: Seri Desktop\n",
              },
            ],
            numberedHints: [
              "Click 'Create Slack App (1-Click Manifest)', pick your workspace, and confirm Create.",
              "Install App to Workspace and copy the Bot User OAuth Token (xoxb-...).",
              "Generate an App-Level Token (xapp-...) with connections:write and paste both below.",
            ],
            fields: [
              {
                key: "bot_token",
                label: "Bot User OAuth Token",
                description: "Starts with xoxb-",
                fieldType: { kind: "secret" },
                required: true,
                placeholder: "xoxb-...",
                defaultValue: null,
                prefixHint: "xoxb-",
              },
              {
                key: "app_token",
                label: "App-Level Socket Token",
                description: "Starts with xapp-",
                fieldType: { kind: "secret" },
                required: true,
                placeholder: "xapp-...",
                defaultValue: null,
                prefixHint: "xapp-",
              },
            ],
            smartPrefixRouting: true,
            requiresPairingStep: true,
          },
        },
        {
          id: "mcp-oauth",
          label: "Quick Tools (Slack MCP)",
          badge: "1-Click OAuth",
          description: "Authorize Slack Remote MCP in your browser for search/message agent tools.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.slack.com/mcp",
            readonlyEndpointUrl: null,
            fallbackScopes: [],
            scopesSummary: ["Search Slack messages and threads via Slack MCP"],
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "discord",
      displayName: "Discord",
      tagline:
        "Chat with Seri via Discord Gateway WSS, send voice notes, and approve actions with buttons.",
      category: "team-chat",
      backend: "native",
      iconKey: "discord",
      docsUrl: "https://discord.com/developers/docs/topics/gateway",
      capabilities: telegramCaps,
      authModes: [
        {
          id: "bot-token",
          label: "Bot Token",
          badge: "Fast",
          description:
            "Connect a Discord Bot over outbound Gateway WebSocket v10 with zero webhooks or open ports.",
          unlockedCapabilities: telegramCaps,
          flow: {
            kind: "secret-paste",
            helperActions: [
              {
                kind: "open-url",
                label: "Open Discord Developer Portal",
                url: "https://discord.com/developers/applications",
              },
            ],
            numberedHints: [
              "Create an Application in Discord Developer Portal -> Bot and enable 'Message Content Intent'.",
              "Reset & copy the Bot Token, then invite the bot to a server (even a private server of your own) via OAuth2 -> URL Generator -> Guild Install -> bot scope (View Channels, Send Messages, Send Messages in Threads, Read Message History).",
              "Paste the Bot Token below (stored in OS Keychain), then use Pair Owner to bind your Discord user ID.",
            ],
            fields: [
              {
                key: "bot_token",
                label: "Discord Bot Token",
                description: "Issued under Bot -> Token in Discord Developer Portal.",
                fieldType: { kind: "secret" },
                required: true,
                placeholder: "Paste Discord bot token...",
                defaultValue: null,
                prefixHint: null,
              },
            ],
            smartPrefixRouting: false,
            requiresPairingStep: true,
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "whatsapp",
      displayName: "WhatsApp",
      tagline:
        "Chat with Seri in a private 1:1 WhatsApp Agent thread (text & voice notes) via official outbound long-polling.",
      category: "messaging",
      backend: "native",
      iconKey: "whatsapp",
      docsUrl: "https://faq.whatsapp.com",
      capabilities: {
        chatChannel: true,
        tools: true,
        triggers: false,
        remoteApprovals: true,
        streamingEdits: false,
        threads: false,
        attachmentsIn: true,
        attachmentsOut: false,
        reactions: false,
      },
      authModes: [
        {
          id: "agent-api-key",
          label: "WhatsApp Agent API Key",
          badge: "Official Beta",
          description:
            "Connect using Meta's official WhatsApp Agent Platform (Settings -> Agents in WhatsApp mobile). Dedicated 1:1 thread with zero webhooks or unofficial protocol bans.",
          unlockedCapabilities: {
            chatChannel: true,
            tools: true,
            triggers: false,
            remoteApprovals: true,
            streamingEdits: false,
            threads: false,
            attachmentsIn: true,
            attachmentsOut: false,
            reactions: false,
          },
          flow: {
            kind: "secret-paste",
            helperActions: [
              {
                kind: "open-url",
                label: "WhatsApp Agents Help",
                url: "https://faq.whatsapp.com",
              },
            ],
            numberedHints: [
              "On your phone, open WhatsApp -> Settings -> Agents -> Create an agent (rolling out gradually by Meta).",
              "Copy the Agent API key generated by WhatsApp and paste it below.",
              "Send text or voice notes in your private WhatsApp Agent chat — Seri transcribes audio using Settings -> Voice.",
            ],
            fields: [
              {
                key: "api_key",
                label: "WhatsApp Agent API Key",
                description: "Bearer token issued by WhatsApp Settings -> Agents.",
                fieldType: { kind: "secret" },
                required: true,
                placeholder: "Paste Agent API key...",
                defaultValue: null,
                prefixHint: null,
              },
            ],
            smartPrefixRouting: false,
            requiresPairingStep: false,
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "google-workspace",
      displayName: "Google Workspace",
      tagline:
        "Search Gmail & create drafts, inspect Google Calendar, read Drive docs, and manage Tasks.",
      category: "productivity",
      backend: "native",
      iconKey: "google-workspace",
      docsUrl: "https://developers.google.com/workspace",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "oauth-pkce",
          label: "Sign in with Google",
          badge: "Recommended",
          description:
            "1-click local OAuth 2.0 PKCE sign-in. Tokens travel directly from Google to your OS Keychain.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "oauth-pkce",
            authorizeUrl: "https://accounts.google.com/o/oauth2/v2/auth",
            tokenUrl: "https://oauth2.googleapis.com/token",
            clientId: null,
            scopes: ["openid", "email", "profile"],
            scopesSummary: [
              "Search and read Gmail messages, and prepare drafts (never auto-sends)",
              "List Google Calendar events and create events with Permission Gate approval",
              "Search and read Google Drive files, Docs, Sheets, and Tasks",
            ],
          },
        },
        {
          id: "local-import",
          label: "Import from gws / gcloud CLI",
          badge: "1-Click",
          description:
            "Reuse your existing local Google Workspace CLI (`gws`) or `gcloud` ADC session.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "local-import",
            sourceLabel: "Google Workspace CLI (gws / gcloud)",
            commandHint: "gws auth print-access-token",
            description: "Imports an existing local CLI access token into your OS Keychain.",
          },
        },
      ],
      mcpEndpointAliases: [
        "https://gmailmcp.googleapis.com/mcp/v1",
        "https://drivemcp.googleapis.com/mcp/v1",
        "https://calendarmcp.googleapis.com/mcp/v1",
        "https://docsmcp.googleapis.com/mcp/v1",
        "https://sheetsmcp.googleapis.com/mcp/v1",
        "https://slidesmcp.googleapis.com/mcp/v1",
        "https://tasksmcp.googleapis.com/mcp/v1",
        "https://workspacemcp.googleapis.com/mcp/v1",
      ],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "linear",
      displayName: "Linear",
      tagline: "Search, triage, create, and update issues & cycles via Linear MCP.",
      category: "issue-tracking",
      backend: "mcp-remote",
      iconKey: "linear",
      docsUrl: "https://linear.app/docs/mcp",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "mcp-oauth",
          label: "1-Click OAuth",
          badge: "Recommended",
          description: "Sign in with Linear in your browser. Tokens stay in your OS Keychain.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.linear.app/mcp",
            readonlyEndpointUrl: "https://mcp.linear.app/mcp/readonly",
            fallbackScopes: [],
            scopesSummary: [
              "Search and read issues, projects, and comments",
              "Create or update issues when approved by your Permission Gate",
            ],
          },
        },
        {
          id: "api-key",
          label: "Personal API Key",
          badge: null,
          description: "Paste a Linear personal API key (`lin_api_...`).",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "secret-paste",
            helperActions: [
              {
                kind: "open-url",
                label: "Create Linear API Key",
                url: "https://linear.app/settings/account/security",
              },
            ],
            numberedHints: [
              "Open Linear Settings -> Security & access -> Personal API keys.",
              "Create a key for Seri Desktop and paste it below.",
            ],
            fields: [
              {
                key: "token",
                label: "Linear API Key",
                description: null,
                fieldType: { kind: "secret" },
                required: true,
                placeholder: "lin_api_...",
                defaultValue: null,
                prefixHint: "lin_api_",
              },
            ],
            smartPrefixRouting: true,
            requiresPairingStep: false,
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "notion",
      displayName: "Notion",
      tagline: "Search pages, query databases, and draft docs via Notion MCP.",
      category: "knowledge",
      backend: "mcp-remote",
      iconKey: "notion",
      docsUrl: "https://developers.notion.com/docs/mcp",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "mcp-oauth",
          label: "1-Click OAuth",
          badge: "Recommended",
          description: "Choose which Notion pages Seri can access in your browser.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.notion.com/mcp",
            readonlyEndpointUrl: null,
            fallbackScopes: [],
            scopesSummary: ["Read and search only the Notion pages you grant"],
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "github",
      displayName: "GitHub",
      tagline: "Inspect pull requests, issues, CI runs, and code via GitHub MCP.",
      category: "dev-ops",
      backend: "mcp-remote",
      iconKey: "github",
      docsUrl: "https://github.com/github/github-mcp-server",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "local-import",
          label: "Import from gh CLI",
          badge: "1-Click",
          description: "Reuse your existing authenticated GitHub CLI session locally.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "local-import",
            sourceLabel: "GitHub CLI (gh)",
            commandHint: "gh auth token",
            description: "Reads your local `gh` auth token and saves it in your OS Keychain.",
          },
        },
        {
          id: "mcp-oauth",
          label: "Browser OAuth",
          badge: null,
          description: "Authorize GitHub MCP in your browser.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://api.githubcopilot.com/mcp/",
            readonlyEndpointUrl: null,
            fallbackScopes: [],
            scopesSummary: ["Read repositories, pull requests, and issues"],
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "sentry",
      displayName: "Sentry",
      tagline: "Investigate production stack traces, issues, and releases via Sentry MCP.",
      category: "dev-ops",
      backend: "mcp-remote",
      iconKey: "sentry",
      docsUrl: "https://docs.sentry.io/product/sentry-mcp/",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "mcp-oauth",
          label: "1-Click OAuth",
          badge: "Recommended",
          description: "Sign in with Sentry in your browser.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.sentry.dev/mcp",
            readonlyEndpointUrl: null,
            fallbackScopes: [],
            scopesSummary: ["Query Sentry issues, events, and stack traces"],
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "vercel",
      displayName: "Vercel",
      tagline: "Inspect deployments, runtime logs, domains, and projects via Vercel MCP.",
      category: "dev-ops",
      backend: "mcp-remote",
      iconKey: "vercel",
      docsUrl: "https://vercel.com/docs/mcp/vercel-mcp",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "mcp-oauth",
          label: "1-Click OAuth",
          badge: "Recommended",
          description: "Sign in with Vercel in your browser. Tokens stay in your OS Keychain.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.vercel.com",
            readonlyEndpointUrl: null,
            fallbackScopes: [],
            scopesSummary: ["List projects, inspect deployments, and stream build or runtime logs"],
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "cloudflare",
      displayName: "Cloudflare",
      tagline: "Query Workers, D1, R2, KV, DNS records, and observability logs via Cloudflare MCP.",
      category: "dev-ops",
      backend: "mcp-remote",
      iconKey: "cloudflare",
      docsUrl:
        "https://developers.cloudflare.com/agents/model-context-protocol/mcp-servers-for-cloudflare/",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "mcp-oauth",
          label: "1-Click OAuth",
          badge: "Recommended",
          description: "Authorize Cloudflare Remote MCP in your browser.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.cloudflare.com/mcp",
            readonlyEndpointUrl: null,
            fallbackScopes: [],
            scopesSummary: ["Inspect Workers, KV, D1, R2, DNS, and observability traces"],
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "supabase",
      displayName: "Supabase",
      tagline:
        "Inspect Postgres schemas, run queries, and view Edge Function logs via Supabase MCP.",
      category: "dev-ops",
      backend: "mcp-remote",
      iconKey: "supabase",
      docsUrl: "https://supabase.com/docs/guides/getting-started/mcp",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "mcp-oauth",
          label: "1-Click OAuth",
          badge: "Recommended",
          description: "Sign in with Supabase in your browser with optional read-only mode.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.supabase.com/mcp",
            readonlyEndpointUrl: "https://mcp.supabase.com/mcp?read_only=true",
            fallbackScopes: [],
            scopesSummary: [
              "Inspect tables, migrations, advisors, and logs",
              "Enable Read-Only to restrict queries to non-mutating SQL",
            ],
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "posthog",
      displayName: "PostHog",
      tagline: "Analyze product funnels, feature flags, experiments, and errors via PostHog MCP.",
      category: "dev-ops",
      backend: "mcp-remote",
      iconKey: "posthog",
      docsUrl: "https://posthog.com/docs/model-context-protocol",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "mcp-oauth",
          label: "1-Click OAuth",
          badge: "Recommended",
          description: "Sign in with PostHog in your browser.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.posthog.com/mcp",
            readonlyEndpointUrl: null,
            fallbackScopes: [],
            scopesSummary: ["Query insights, events, error tracking, and feature flags"],
          },
        },
      ],
      mcpEndpointAliases: ["https://mcp-eu.posthog.com/mcp"],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "figma",
      displayName: "Figma",
      tagline: "Read design frames, variables, components, and specs directly via Figma MCP.",
      category: "design",
      backend: "mcp-remote",
      iconKey: "figma",
      docsUrl:
        "https://help.figma.com/hc/en-us/articles/32132100833559-Guide-to-the-Dev-Mode-MCP-Server",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "mcp-oauth",
          label: "1-Click OAuth",
          badge: "Recommended",
          description: "Sign in with Figma in your browser to inspect frames and tokens.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.figma.com/mcp",
            readonlyEndpointUrl: null,
            fallbackScopes: [],
            scopesSummary: ["Read selected Figma frames, design tokens, and component specs"],
          },
        },
      ],
      mcpEndpointAliases: ["https://mcp.figma-gov.com/mcp"],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "atlassian",
      displayName: "Atlassian",
      tagline: "Search and manage Jira issues and Confluence pages via Atlassian Rovo MCP.",
      category: "issue-tracking",
      backend: "mcp-remote",
      iconKey: "atlassian",
      docsUrl: "https://www.atlassian.com/platform/remote-mcp-server",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "mcp-oauth",
          label: "1-Click OAuth",
          badge: "Recommended",
          description: "Sign in with Atlassian for Jira and Confluence in your browser.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "mcp-oauth",
            mcpEndpointUrl: "https://mcp.atlassian.com/v2/mcp",
            readonlyEndpointUrl: null,
            fallbackScopes: [],
            scopesSummary: ["Search and read Jira issues and Confluence pages"],
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    ...(
      [
        [
          "asana",
          "Asana",
          "Track tasks, milestones, portfolios, and project updates via Asana MCP.",
          "issue-tracking",
          "https://mcp.asana.com/v2/mcp",
          "https://developers.asana.com/docs/using-asanas-model-context-protocol-mcp-server",
          ["https://mcp.asana.com/sse"],
        ],
        [
          "clickup",
          "ClickUp",
          "Manage spaces, lists, tasks, sprints, and docs via ClickUp MCP.",
          "issue-tracking",
          "https://mcp.clickup.com/mcp",
          "https://help.clickup.com/hc/en-us/articles/33335772678423-What-is-ClickUp-MCP",
          [],
        ],
        [
          "monday",
          "monday.com",
          "Inspect boards, columns, timelines, and team workflows via monday.com MCP.",
          "productivity",
          "https://mcp.monday.com/mcp",
          "https://developer.monday.com/apps/docs/monday-mcp",
          [],
        ],
        [
          "airtable",
          "Airtable",
          "Query bases, tables, views, and structured records via Airtable MCP.",
          "productivity",
          "https://mcp.airtable.com/mcp",
          "https://support.airtable.com/docs/airtable-mcp",
          [],
        ],
        [
          "todoist",
          "Todoist",
          "Review daily tasks, projects, and due lists via Todoist MCP.",
          "productivity",
          "https://ai.todoist.net/mcp",
          "https://ai.todoist.net/",
          ["https://mcp.todoist.com/mcp"],
        ],
        [
          "granola",
          "Granola",
          "Search meeting notes, transcripts, and action items via Granola MCP.",
          "knowledge",
          "https://mcp.granola.ai/mcp",
          "https://docs.granola.ai/help-center/sharing/integrations/mcp",
          [],
        ],
        [
          "dropbox",
          "Dropbox",
          "Search folders, inspect documents, and read cloud files via Dropbox MCP.",
          "knowledge",
          "https://mcp.dropbox.com/mcp",
          "https://www.dropbox.com/",
          [],
        ],
        [
          "box",
          "Box",
          "Search enterprise files, contracts, and shared folders via Box MCP.",
          "knowledge",
          "https://mcp.box.com",
          "https://developer.box.com/guides/box-mcp/",
          ["https://mcp.box.com/mcp"],
        ],
        [
          "pandadoc",
          "PandaDoc",
          "Draft, search, and track proposals, contracts, and e-signatures via PandaDoc MCP.",
          "productivity",
          "https://mcp.pandadoc.com/v1/mcp",
          "https://developers.pandadoc.com/",
          [],
        ],
        [
          "trello",
          "Trello",
          "Inspect and organize Kanban boards, lists, cards, and checklists via Trello MCP.",
          "productivity",
          "https://mcp.trello.com/v1",
          "https://developer.atlassian.com/cloud/trello/",
          [],
        ],
        [
          "coda",
          "Coda",
          "Query and update collaborative docs, structured tables, and team hubs via Coda MCP.",
          "knowledge",
          "https://coda.io/apis/mcp",
          "https://coda.io/developers",
          [],
        ],
        [
          "tally",
          "Tally",
          "Inspect forms, collect submissions, and review response analytics via Tally MCP.",
          "productivity",
          "https://mcp.tally.so/mcp",
          "https://developers.tally.so/",
          [],
        ],
        [
          "fireflies",
          "Fireflies.ai",
          "Search meeting transcripts, summaries, speakers, and action items via Fireflies MCP.",
          "knowledge",
          "https://api.fireflies.ai/mcp",
          "https://docs.fireflies.ai/",
          [],
        ],
        [
          "jotform",
          "Jotform",
          "Search forms, administrative submissions, approvals, and reports via Jotform MCP.",
          "productivity",
          "https://mcp.jotform.com/mcp",
          "https://api.jotform.com/docs/",
          [],
        ],
        [
          "read-ai",
          "Read AI",
          "Query meeting recaps, transcripts, action items, and cross-meeting search via Read AI MCP.",
          "knowledge",
          "https://api.read.ai/mcp",
          "https://support.read.ai/",
          [],
        ],
        [
          "basecamp",
          "Basecamp",
          "Track projects, message boards, to-dos, and team schedules via Basecamp MCP.",
          "productivity",
          "https://mcp.basecamp.com/mcp",
          "https://github.com/basecamp/bc3-api",
          [],
        ],
        [
          "bamboohr",
          "BambooHR",
          "Look up employee directories, time-off balances, and people ops records via BambooHR MCP.",
          "productivity",
          "https://mcp.bamboohr.com/",
          "https://documentation.bamboohr.com/",
          ["https://mcp.bamboohr.com/mcp"],
        ],
        [
          "shortcut",
          "Shortcut",
          "Search and manage engineering stories, epics, iterations, and workflows via Shortcut MCP.",
          "issue-tracking",
          "https://mcp.shortcut.com/mcp",
          "https://developer.shortcut.com/",
          [],
        ],
        [
          "stripe",
          "Stripe",
          "Query revenue, subscriptions, invoices, customers, and disputes via Stripe MCP.",
          "finance",
          "https://mcp.stripe.com",
          "https://docs.stripe.com/mcp",
          [],
        ],
        [
          "lapyme",
          "La Pyme",
          "Manage sales, inventory, current accounts, and ARCA/AFIP e-invoicing via La Pyme MCP.",
          "finance",
          "https://mcp.lapyme.com.ar/mcp",
          "https://docs.lapyme.com.ar/",
          [],
        ],
        [
          "mercadopago",
          "Mercado Pago",
          "Inspect payments, orders, checkouts, and LATAM merchant tools via Mercado Pago MCP.",
          "finance",
          "https://mcp.mercadopago.com/mcp",
          "https://www.mercadopago.com.ar/developers",
          [],
        ],
        [
          "wise",
          "Wise",
          "Check multi-currency balances, FX rates, transfers, and recipients via Wise MCP.",
          "finance",
          "https://mcp.wise.com/mcp",
          "https://docs.wise.com/",
          [],
        ],
        [
          "paypal",
          "PayPal",
          "Query invoices, transactions, orders, and disputes via PayPal MCP.",
          "finance",
          "https://mcp.paypal.com/mcp",
          "https://developer.paypal.com/ai-tools/mcp-server",
          [],
        ],
        [
          "square",
          "Square",
          "Inspect catalog items, orders, payments, and customers via Square MCP.",
          "finance",
          "https://mcp.squareup.com/mcp",
          "https://developer.squareup.com/docs/mcp",
          [],
        ],
        [
          "holded",
          "Holded",
          "Query ERP invoices, accounting, treasury balances, contacts, and inventory via Holded MCP.",
          "finance",
          "https://mcp.holded.com/mcp",
          "https://developers.holded.com/",
          [],
        ],
        [
          "paddle",
          "Paddle",
          "Manage SaaS subscriptions, pricing, customers, and Merchant of Record billing via Paddle MCP.",
          "finance",
          "https://mcp.paddle.com/mcp",
          "https://developer.paddle.com/mcp/overview",
          ["https://mcp.paddle.com"],
        ],
        [
          "orb",
          "Orb",
          "Inspect usage-based billing plans, customer invoices, and metering via Orb MCP.",
          "finance",
          "https://mcp.withorb.com/mcp",
          "https://docs.withorb.com/",
          [],
        ],
        [
          "chartmogul",
          "ChartMogul",
          "Analyze subscription MRR, ARR, churn, LTV, and customer cohorts via ChartMogul MCP.",
          "finance",
          "https://mcp.chartmogul.com/",
          "https://dev.chartmogul.com/",
          ["https://mcp.chartmogul.com/mcp"],
        ],
        [
          "baremetrics",
          "Baremetrics",
          "Track SaaS MRR, churn, cancellations, and revenue forecasts via Baremetrics MCP.",
          "finance",
          "https://mcp.baremetrics.com/mcp",
          "https://developers.baremetrics.com/",
          [],
        ],
        [
          "remote",
          "Remote",
          "Query global EOR payroll, international team records, and time off via Remote MCP.",
          "finance",
          "https://mcp.remote.com/mcp",
          "https://remote.com/resources/api",
          ["https://gateway.remote.com/mcp"],
        ],
        [
          "plaid",
          "Plaid",
          "Inspect Plaid fintech integrations, bank link diagnostics, and API logs via Plaid MCP.",
          "finance",
          "https://api.dashboard.plaid.com/mcp",
          "https://plaid.com/docs/",
          ["https://api.dashboard.plaid.com/mcp/sse"],
        ],
        [
          "mercury",
          "Mercury",
          "Track business bank balances, cash flow, cards, budgets, and bookkeeping via Mercury MCP.",
          "finance",
          "https://mcp.mercury.com/mcp",
          "https://mercury.com/developers",
          [],
        ],
        [
          "ramp",
          "Ramp",
          "Review corporate card spend, bills, vendors, receipts, and reimbursements via Ramp MCP.",
          "finance",
          "https://ramp-mcp-remote.ramp.com/mcp",
          "https://docs.ramp.com/",
          ["https://mcp.ramp.com/mcp"],
        ],
        [
          "expensify",
          "Expensify",
          "Query expense reports, receipts, reimbursements, and invoices via Expensify MCP.",
          "finance",
          "https://www.expensify.com/mcp",
          "https://help.expensify.com/",
          ["https://www.expensify.com/mcp/"],
        ],
        [
          "polar",
          "Polar",
          "Inspect SaaS checkouts, subscriptions, orders, and revenue metrics via Polar MCP.",
          "finance",
          "https://mcp.polar.sh/mcp/polar-mcp",
          "https://polar.sh/docs/integrate/mcp",
          [],
        ],
        [
          "revenuecat",
          "RevenueCat",
          "Analyze mobile in-app subscriptions, MRR, entitlements, and paywalls via RevenueCat MCP.",
          "finance",
          "https://mcp.revenuecat.ai/mcp",
          "https://www.revenuecat.com/docs/tools/mcp",
          [],
        ],
        [
          "mollie",
          "Mollie",
          "Query European payments, payment links, refunds, and balances via Mollie MCP.",
          "finance",
          "https://mcp.mollie.com/mcp",
          "https://docs.mollie.com/",
          [],
        ],
        [
          "airwallex",
          "Airwallex",
          "Inspect global multi-currency wallets, transfers, cards, and bills via Airwallex MCP.",
          "finance",
          "https://mcp.airwallex.com/mcp",
          "https://www.airwallex.com/docs",
          [],
        ],
        [
          "gusto",
          "Gusto",
          "Inspect payroll runs, employee rosters, contractors, and benefits via Gusto MCP.",
          "finance",
          "https://mcp.api.gusto.com",
          "https://docs.gusto.com/",
          ["https://mcp.api.gusto.com/mcp"],
        ],
        [
          "hubspot",
          "HubSpot",
          "Search CRM contacts, companies, deals, and pipeline activity via HubSpot MCP.",
          "business",
          "https://mcp.hubspot.com",
          "https://developers.hubspot.com/mcp",
          [],
        ],
        [
          "intercom",
          "Intercom",
          "Review customer conversations, support tickets, and help articles via Intercom MCP.",
          "business",
          "https://mcp.intercom.com/mcp",
          "https://developers.intercom.com/docs/guides/mcp",
          ["https://mcp.eu.intercom.com/mcp", "https://mcp.au.intercom.com/mcp"],
        ],
        [
          "zapier",
          "Zapier",
          "Bridge Seri to thousands of business apps and Zaps through Zapier MCP.",
          "business",
          "https://mcp.zapier.com/api/v1/connect",
          "https://zapier.com/mcp",
          ["https://mcp.zapier.com/api/mcp/mcp"],
        ],
        [
          "tiendanube",
          "Tiendanube",
          "Manage LATAM storefront products, orders, stock, customers, and coupons via Tiendanube MCP.",
          "business",
          "https://admin-mcp.tiendanube.com/mcp",
          "https://dev.tiendanube.com/",
          ["https://admin-mcp.tiendanube.com"],
        ],
        [
          "calendly",
          "Calendly",
          "Check upcoming bookings, invitees, and scheduling availability via Calendly MCP.",
          "business",
          "https://mcp.calendly.com",
          "https://developer.calendly.com/",
          [],
        ],
        [
          "calcom",
          "Cal.com",
          "Inspect availability, event types, and bookings via Cal.com MCP.",
          "business",
          "https://mcp.cal.com/mcp",
          "https://cal.com/docs",
          [],
        ],
        [
          "klaviyo",
          "Klaviyo",
          "Analyze email campaigns, flows, segments, and profiles via Klaviyo MCP.",
          "business",
          "https://mcp.klaviyo.com/mcp",
          "https://developers.klaviyo.com/en/docs/klaviyo_mcp_server",
          [],
        ],
        [
          "mailchimp",
          "Mailchimp",
          "Inspect audiences, campaigns, reports, and segments via Mailchimp MCP.",
          "business",
          "https://mcp.mailchimp.com/mcp",
          "https://mailchimp.com/developer/mcp/",
          [],
        ],
        [
          "attio",
          "Attio",
          "Query and update modern CRM records, deals, notes, and lists via Attio MCP.",
          "business",
          "https://mcp.attio.com/mcp",
          "https://docs.attio.com/",
          [],
        ],
        [
          "clay",
          "Clay",
          "Run GTM contact enrichment, company research, and prospect lookups via Clay MCP.",
          "business",
          "https://api.clay.com/v3/mcp",
          "https://www.clay.com/university",
          [],
        ],
        [
          "helpscout",
          "Help Scout",
          "Search customer support mailboxes, conversations, and help docs via Help Scout MCP.",
          "business",
          "https://mcp.helpscout.net/mcp",
          "https://developer.helpscout.com/",
          [],
        ],
        [
          "brevo",
          "Brevo",
          "Manage email marketing campaigns, contacts, templates, and CRM deals via Brevo MCP.",
          "business",
          "https://mcp.brevo.com/v1/brevo/mcp",
          "https://developers.brevo.com/",
          [],
        ],
        [
          "customerio",
          "Customer.io",
          "Inspect lifecycle campaigns, segments, broadcasts, and customer events via Customer.io MCP.",
          "business",
          "https://mcp.customer.io/mcp",
          "https://docs.customer.io/",
          [],
        ],
        [
          "ahrefs",
          "Ahrefs",
          "Analyze SEO backlinks, keyword difficulty, organic traffic, and competitors via Ahrefs MCP.",
          "business",
          "https://api.ahrefs.com/mcp/mcp",
          "https://docs.ahrefs.com/",
          [],
        ],
        [
          "semrush",
          "Semrush",
          "Analyze SEO rankings, keyword gaps, organic traffic, and competitors via Semrush MCP.",
          "business",
          "https://mcp.semrush.com/v2/mcp",
          "https://developer.semrush.com/",
          ["https://mcp.semrush.com/claude/v1/mcp"],
        ],
        [
          "make",
          "Make",
          "Trigger and inspect no-code workflow scenarios across business apps via Make MCP.",
          "business",
          "https://mcp.make.com/mcp",
          "https://developers.make.com/",
          [],
        ],
        [
          "pipedrive",
          "Pipedrive",
          "Manage sales pipelines, deals, contacts, leads, and activities via Pipedrive MCP.",
          "business",
          "https://mcp.pipedrive.ai/mcp",
          "https://developers.pipedrive.com/",
          [],
        ],
        [
          "close",
          "Close",
          "Search inside-sales leads, opportunities, calls, and email threads via Close MCP.",
          "business",
          "https://mcp.close.com/mcp",
          "https://developer.close.com/",
          [],
        ],
        [
          "apollo",
          "Apollo.io",
          "Prospect B2B contacts, enrich companies, and track sales sequences via Apollo MCP.",
          "business",
          "https://mcp.apollo.io/mcp",
          "https://docs.apollo.io/",
          [],
        ],
        [
          "canva",
          "Canva",
          "Search brand kits, generate presentations, and manage visual designs via Canva MCP.",
          "design",
          "https://mcp.canva.com/mcp",
          "https://www.canva.dev/docs/connect/",
          [],
        ],
        [
          "miro",
          "Miro",
          "Inspect collaborative boards, diagrams, sticky notes, and roadmaps via Miro MCP.",
          "design",
          "https://mcp.miro.com/",
          "https://developers.miro.com/docs/miro-mcp",
          [],
        ],
        [
          "webflow",
          "Webflow",
          "Inspect sites, CMS collections, pages, and publishing status via Webflow MCP.",
          "design",
          "https://mcp.webflow.com/mcp",
          "https://developers.webflow.com/mcp",
          ["https://mcp.eu.webflow.com/mcp"],
        ],
        [
          "framer",
          "Framer",
          "Inspect Framer projects, pages, styles, and CMS collections via Framer MCP.",
          "design",
          "https://mcp.framer.com/mcp",
          "https://www.framer.com/mcp/",
          [],
        ],
        [
          "elevenlabs",
          "ElevenLabs",
          "Generate speech, sound effects, voices, and manage voice agents via ElevenLabs MCP.",
          "design",
          "https://api.elevenlabs.io/v1/mcp",
          "https://elevenlabs.io/docs/eleven-agents/customization/tools/mcp",
          [],
        ],
        [
          "mux",
          "Mux",
          "Inspect video assets, live streams, playback IDs, and viewer metrics via Mux MCP.",
          "design",
          "https://mcp.mux.com",
          "https://www.mux.com/docs",
          ["https://mcp.mux.com/mcp"],
        ],
        [
          "productboard",
          "Productboard",
          "Query product roadmaps, feature prioritization, and customer insights via Productboard MCP.",
          "design",
          "https://mcp.productboard.com/mcp",
          "https://developer.productboard.com/",
          [],
        ],
        [
          "lucid",
          "Lucid",
          "Inspect Lucidchart diagrams, Lucidspark boards, and architecture flows via Lucid MCP.",
          "design",
          "https://mcp.lucid.app/mcp",
          "https://developer.lucid.co/",
          [],
        ],
        [
          "whimsical",
          "Whimsical",
          "Create and inspect flowcharts, wireframes, mind maps, and product docs via Whimsical MCP.",
          "design",
          "https://mcp.whimsical.com/mcp",
          "https://whimsical.com/",
          [],
        ],
        [
          "wix",
          "Wix",
          "Manage Wix websites, stores, CMS collections, and bookings via Wix MCP.",
          "design",
          "https://mcp.wix.com/mcp",
          "https://dev.wix.com/docs/mcp",
          [],
        ],
        [
          "contentful",
          "Contentful",
          "Query headless CMS entries, content models, assets, and locales via Contentful MCP.",
          "design",
          "https://mcp.contentful.com/mcp",
          "https://www.contentful.com/developers/docs/",
          [],
        ],
        [
          "cloudinary",
          "Cloudinary",
          "Search, organize, and transform images, videos, and brand assets via Cloudinary MCP.",
          "design",
          "https://asset-management.mcp.cloudinary.com/mcp",
          "https://cloudinary.com/documentation/cloudinary_llm_mcp",
          [],
        ],
        [
          "dovetail",
          "Dovetail",
          "Search UX research notes, user interviews, highlights, and insights via Dovetail MCP.",
          "design",
          "https://dovetail.com/api/mcp",
          "https://dovetail.com/help/",
          [],
        ],
        [
          "neon",
          "Neon",
          "Inspect serverless Postgres branches, schemas, and slow queries via Neon MCP.",
          "dev-ops",
          "https://mcp.neon.tech/mcp",
          "https://neon.com/docs/ai/neon-mcp-server",
          [],
        ],
        [
          "netlify",
          "Netlify",
          "Inspect sites, deploy previews, functions, and environment settings via Netlify MCP.",
          "dev-ops",
          "https://mcp.netlify.com/mcp",
          "https://docs.netlify.com/build/build-with-ai/netlify-mcp-server/",
          [],
        ],
        [
          "render",
          "Render",
          "Check services, deploys, logs, databases, and metrics via Render MCP.",
          "dev-ops",
          "https://mcp.render.com/mcp",
          "https://render.com/docs/mcp-server",
          [],
        ],
        [
          "gitlab",
          "GitLab",
          "Inspect merge requests, CI pipelines, issues, and repositories via GitLab MCP.",
          "dev-ops",
          "https://gitlab.com/api/v4/mcp",
          "https://docs.gitlab.com/user/gitlab_duo/model_context_protocol/mcp_server/",
          [],
        ],
        [
          "datadog",
          "Datadog",
          "Search logs, monitors, APM traces, incidents, and dashboards via Datadog MCP.",
          "dev-ops",
          "https://mcp.datadoghq.com/v1/mcp",
          "https://docs.datadoghq.com/bits_ai/mcp_server/",
          [
            "https://mcp.datadoghq.eu/v1/mcp",
            "https://mcp.datadoghq.com/api/unstable/mcp-server/mcp",
          ],
        ],
        [
          "honeycomb",
          "Honeycomb",
          "Query telemetry datasets, BubbleUp anomalies, and SLOs via Honeycomb MCP.",
          "dev-ops",
          "https://mcp.honeycomb.io/mcp",
          "https://docs.honeycomb.io/troubleshoot/product-lifecycle/mcp/",
          ["https://mcp.eu1.honeycomb.io/mcp"],
        ],
        [
          "railway",
          "Railway",
          "Inspect projects, services, deployments, variables, and logs via Railway MCP.",
          "dev-ops",
          "https://mcp.railway.com/mcp",
          "https://docs.railway.com/ai/mcp-server",
          ["https://mcp.railway.com"],
        ],
        [
          "clerk",
          "Clerk",
          "Inspect applications, users, organizations, domains, and logs via Clerk MCP.",
          "dev-ops",
          "https://mcp.clerk.com/mcp",
          "https://clerk.com/docs/guides/ai/mcp/clerk-mcp-server",
          [],
        ],
        [
          "resend",
          "Resend",
          "Inspect domains, audiences, emails, and send transactional mail via Resend MCP.",
          "dev-ops",
          "https://mcp.resend.com/mcp",
          "https://resend.com/docs/mcp-server",
          [],
        ],
        [
          "upstash",
          "Upstash",
          "Inspect serverless Redis, QStash queues, and Vector indexes via Upstash MCP.",
          "dev-ops",
          "https://mcp.upstash.com/mcp",
          "https://upstash.com/docs",
          [],
        ],
        [
          "grafana",
          "Grafana",
          "Query Prometheus metrics, Loki logs, dashboards, and alerts via Grafana MCP.",
          "dev-ops",
          "https://mcp.grafana.com/mcp",
          "https://grafana.com/docs/grafana-cloud/",
          ["https://mcp.grafana.com"],
        ],
        [
          "digitalocean",
          "DigitalOcean",
          "Inspect Droplets, App Platform deploys, databases, and domains via DigitalOcean MCP.",
          "dev-ops",
          "https://mcp.digitalocean.com/mcp",
          "https://docs.digitalocean.com/reference/mcp/",
          [],
        ],
        [
          "prisma",
          "Prisma",
          "Inspect Prisma Postgres databases, schemas, and query insights via Prisma MCP.",
          "dev-ops",
          "https://mcp.prisma.io/mcp",
          "https://www.prisma.io/docs/ai/tools/mcp-server",
          [],
        ],
        [
          "turso",
          "Turso",
          "Query edge libSQL/SQLite databases, groups, and schemas via Turso MCP.",
          "dev-ops",
          "https://mcp.turso.ai/mcp",
          "https://docs.turso.tech",
          [],
        ],
        [
          "planetscale",
          "PlanetScale",
          "Inspect Vitess/Postgres databases, branches, deploy requests, and insights via PlanetScale MCP.",
          "dev-ops",
          "https://mcp.pscale.dev/mcp/planetscale",
          "https://planetscale.com/docs/mcp-server",
          ["https://mcp.pscale.dev"],
        ],
        [
          "convex",
          "Convex",
          "Inspect Convex deployments, tables, functions, and live logs via Convex MCP.",
          "dev-ops",
          "https://mcp.convex.dev/mcp",
          "https://docs.convex.dev",
          [],
        ],
        [
          "mongodb",
          "MongoDB Atlas",
          "Inspect Atlas clusters, collections, indexes, and aggregations via MongoDB MCP.",
          "dev-ops",
          "https://mcp.mongodb.com/mcp",
          "https://www.mongodb.com/docs/mcp-server/",
          [],
        ],
        [
          "sanity",
          "Sanity",
          "Query GROQ documents, inspect schemas, and manage content via Sanity MCP.",
          "dev-ops",
          "https://mcp.sanity.io",
          "https://www.sanity.io/docs/ai/mcp-server",
          ["https://mcp.sanity.io/mcp"],
        ],
        [
          "amplitude",
          "Amplitude",
          "Query product analytics charts, funnels, cohorts, and experiments via Amplitude MCP.",
          "dev-ops",
          "https://mcp.amplitude.com/mcp",
          "https://amplitude.com/docs/amplitude-ai/amplitude-mcp",
          ["https://mcp.eu.amplitude.com/mcp"],
        ],
        [
          "mixpanel",
          "Mixpanel",
          "Analyze funnels, retention, segmentation, and product events via Mixpanel MCP.",
          "dev-ops",
          "https://mcp.mixpanel.com/mcp",
          "https://docs.mixpanel.com/docs/mcp",
          ["https://mcp-eu.mixpanel.com/mcp"],
        ],
        [
          "incidentio",
          "incident.io",
          "Investigate active incidents, alerts, on-call schedules, and postmortems via incident.io MCP.",
          "dev-ops",
          "https://mcp.incident.io/mcp",
          "https://docs.incident.io/",
          [],
        ],
        [
          "launchdarkly",
          "LaunchDarkly",
          "Inspect feature flags, targeting rules, rollouts, and environments via LaunchDarkly MCP.",
          "dev-ops",
          "https://mcp.launchdarkly.com/mcp",
          "https://launchdarkly.com/docs/home/getting-started/mcp",
          [],
        ],
        [
          "snyk",
          "Snyk",
          "Audit code and dependency security vulnerabilities across projects via Snyk MCP.",
          "dev-ops",
          "https://evo.snyk.io/mcp",
          "https://docs.snyk.io/",
          [],
        ],
        [
          "axiom",
          "Axiom",
          "Run APL queries across high-volume production logs and event datasets via Axiom MCP.",
          "dev-ops",
          "https://mcp.axiom.co/mcp",
          "https://axiom.co/docs",
          [],
        ],
        [
          "betterstack",
          "Better Stack",
          "Check uptime monitors, logs, incidents, and status pages via Better Stack MCP.",
          "dev-ops",
          "https://mcp.betterstack.com",
          "https://betterstack.com/docs",
          ["https://mcp.betterstack.com/mcp"],
        ],
        [
          "newrelic",
          "New Relic",
          "Query NRQL metrics, APM traces, dashboards, and alerts via New Relic MCP.",
          "dev-ops",
          "https://mcp.newrelic.com/mcp",
          "https://docs.newrelic.com/",
          [],
        ],
        [
          "circleci",
          "CircleCI",
          "Inspect CI/CD pipelines, failing build logs, and flaky tests via CircleCI MCP.",
          "dev-ops",
          "https://mcp.circleci.com/v1/mcp",
          "https://circleci.com/docs/",
          [],
        ],
        [
          "buildkite",
          "Buildkite",
          "Query CI builds, pipeline jobs, test analytics, and agent queues via Buildkite MCP.",
          "dev-ops",
          "https://mcp.buildkite.com/mcp",
          "https://buildkite.com/docs",
          [],
        ],
        [
          "algolia",
          "Algolia",
          "Inspect search indices, query rules, synonyms, and search analytics via Algolia MCP.",
          "dev-ops",
          "https://mcp.algolia.com/mcp",
          "https://www.algolia.com/doc/",
          [],
        ],
        [
          "jam",
          "Jam",
          "Pull bug reports with console logs, network traces, and repro replays via Jam MCP.",
          "dev-ops",
          "https://mcp.jam.dev/mcp",
          "https://jam.dev/docs",
          [],
        ],
        [
          "hex",
          "Hex",
          "Explore data notebooks, SQL queries, and published analytics apps via Hex MCP.",
          "dev-ops",
          "https://app.hex.tech/mcp",
          "https://learn.hex.tech/",
          [],
        ],
        [
          "flyio",
          "Fly.io",
          "Inspect edge apps, Fly Machines, volumes, releases, and live logs via Fly.io MCP.",
          "dev-ops",
          "https://mcp.fly.io/",
          "https://fly.io/docs/",
          ["https://mcp.fly.io/mcp"],
        ],
        [
          "context7",
          "Context7",
          "Fetch up-to-date library documentation and code examples via Context7 MCP.",
          "research",
          "https://mcp.context7.com/mcp/oauth",
          "https://context7.com/docs",
          ["https://mcp.context7.com/mcp"],
        ],
        [
          "firecrawl",
          "Firecrawl",
          "Crawl websites, extract structured data, and scrape clean Markdown via Firecrawl MCP.",
          "research",
          "https://mcp.firecrawl.dev/v2/mcp-oauth",
          "https://docs.firecrawl.dev/mcp-server",
          ["https://mcp.firecrawl.dev/v2/mcp", "https://mcp.firecrawl.dev/mcp"],
        ],
        [
          "exa",
          "Exa",
          "Run deep neural web research, company lookups, and code search via Exa MCP.",
          "research",
          "https://mcp.exa.ai/mcp",
          "https://docs.exa.ai/reference/exa-mcp",
          [],
        ],
        [
          "huggingface",
          "Hugging Face",
          "Search ML models, datasets, research papers, and Spaces via Hugging Face MCP.",
          "research",
          "https://huggingface.co/mcp",
          "https://huggingface.co/docs",
          [],
        ],
        [
          "tavily",
          "Tavily",
          "Run real-time AI web search, page extraction, and site mapping via Tavily MCP.",
          "research",
          "https://mcp.tavily.com/mcp",
          "https://docs.tavily.com/documentation/mcp",
          ["https://mcp.tavily.com"],
        ],
      ] as const
    ).map(
      ([
        id,
        displayName,
        tagline,
        category,
        mcpEndpointUrl,
        docsUrl,
        aliases,
      ]): ConnectorDescriptor_Serialize => ({
        id,
        displayName,
        tagline,
        category,
        backend: "mcp-remote",
        iconKey: id,
        docsUrl,
        capabilities: defaultConnectorToolsCaps,
        authModes: [
          {
            id: "mcp-oauth",
            label: "1-Click OAuth",
            badge: "Recommended",
            description: `Sign in with ${displayName} in your browser.`,
            unlockedCapabilities: defaultConnectorToolsCaps,
            flow: {
              kind: "mcp-oauth",
              mcpEndpointUrl,
              readonlyEndpointUrl: null,
              fallbackScopes: [],
              scopesSummary: [tagline],
            },
          },
        ],
        mcpEndpointAliases: [...aliases],
        accountConfigSchema: [],
        bindingConfigSchema: [],
      }),
    ),
    {
      id: "deel",
      displayName: "Deel",
      tagline:
        "Estimate global EOR hiring costs, local salaries, and take-home pay across countries via Deel MCP.",
      category: "finance",
      backend: "mcp-remote",
      iconKey: "deel",
      docsUrl: "https://developer.deel.com/",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "public-mcp",
          label: "1-Click Connect",
          badge: "No Login",
          description:
            "Connect directly to Deel's public global hiring calculator MCP — no account or API key required.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "public-mcp",
            mcpEndpointUrl: "https://api.letsdeel.com/mcp",
            scopesSummary: [
              "Calculate employer EOR costs, statutory taxes, and take-home pay by country",
              "Compare global salary benchmarks and employment cost breakdowns",
            ],
          },
        },
      ],
      mcpEndpointAliases: [],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
    {
      id: "deepwiki",
      displayName: "DeepWiki",
      tagline:
        "Ask architecture questions and read auto-generated wikis for any public GitHub repo.",
      category: "research",
      backend: "mcp-remote",
      iconKey: "deepwiki",
      docsUrl: "https://docs.devin.ai/work-with-devin/deepwiki-mcp",
      capabilities: defaultConnectorToolsCaps,
      authModes: [
        {
          id: "public-mcp",
          label: "1-Click Connect",
          badge: "No Login",
          description:
            "Connect directly to DeepWiki's public MCP server — no account or API key required.",
          unlockedCapabilities: defaultConnectorToolsCaps,
          flow: {
            kind: "public-mcp",
            mcpEndpointUrl: "https://mcp.deepwiki.com/mcp",
            scopesSummary: [
              "Read wiki structure and architecture docs for any public GitHub repository",
              "Ask codebase questions grounded in DeepWiki's indexed documentation",
            ],
          },
        },
      ],
      mcpEndpointAliases: ["https://mcp.deepwiki.com/sse"],
      accountConfigSchema: [],
      bindingConfigSchema: [],
    },
  ];
  const connectorAccounts = new Map<string, ConnectorAccountView_Serialize>();
  const connectorBindings = new Map<string, ConnectorBindingRecord>();
  const pendingPairings = new Map<string, PendingPairingCandidate_Serialize>();
  const treeBlueprints = new Map<string, TreeBlueprint_Serialize>();
  let connectorSeq = 1;

  const emitConnectorStatus = (event: ConnectorStatusChangedEvent_Serialize) => {
    for (const listener of connectorStatusListeners) {
      listener(event);
    }
  };
  const emitConnectorAuthProgress = (event: ConnectorAuthProgressEvent_Serialize) => {
    for (const listener of connectorAuthListeners) {
      listener(event);
    }
  };

  const emitVoiceSessionEvent = (event: VoiceSessionEvent_Serialize) => {
    for (const listener of voiceSessionListeners) {
      listener(event);
    }
  };
  const emitVoiceDownloadProgress = (event: VoiceDownloadProgressEvent_Serialize) => {
    for (const listener of voiceDownloadListeners) {
      listener(event);
    }
  };

  seed.onVoiceEventBusReady?.({
    emitSessionEvent: emitVoiceSessionEvent,
    emitDownloadProgress: emitVoiceDownloadProgress,
  });

  const hasVoiceApiKey = (providerId: string): boolean =>
    Array.from(apiKeySlots.values()).some((slot) => slot.providerId === providerId);

  const validatePreviewCustomSttUrl = (rawUrl: string): string => {
    const trimmed = rawUrl.trim().replace(/\/+$/, "");
    if (!trimmed) {
      throw new Error("Enter a valid http:// or https:// base URL for Custom STT.");
    }
    let parsed: URL;
    try {
      parsed = new URL(trimmed);
    } catch {
      throw new Error("Custom STT base URL must be a valid http:// or https:// URL.");
    }
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
      throw new Error("Custom STT base URL must use http:// or https://.");
    }
    return trimmed;
  };

  const buildVoiceReadiness = (
    cfg: VoiceConfig_Serialize,
  ): VoiceProviderReadinessView_Serialize => {
    if (cfg.provider === "local-whisper") {
      const spec = PREVIEW_LOCAL_WHISPER_SPECS[cfg.localModel];
      const installed = voiceInstalledModels.has(cfg.localModel);
      const routeLabel = `Local · ${spec.displayName}`;
      if (installed) {
        return {
          provider: cfg.provider,
          ready: true,
          routeLabel,
          reason: null,
          needsModelDownload: false,
          needsApiKey: false,
          needsEndpoint: false,
        };
      }
      const mb = Math.max(1, Math.round(spec.totalSizeBytes / 1_000_000));
      return {
        provider: cfg.provider,
        ready: false,
        routeLabel,
        reason: `${spec.displayName} is not downloaded yet. Download it (~${mb} MB) to dictate offline.`,
        needsModelDownload: true,
        needsApiKey: false,
        needsEndpoint: false,
      };
    }

    if (
      cfg.provider === "open-ai-api" ||
      cfg.provider === "groq-api" ||
      cfg.provider === "google-gemini-api"
    ) {
      const pid =
        cfg.provider === "open-ai-api" ? "openai" : cfg.provider === "groq-api" ? "groq" : "google";
      const model = cfg.apiModel?.trim() || defaultApiModelForVoiceProvider(cfg.provider) || "";
      const routeLabel = `${voiceProviderDisplayName(cfg.provider)} · ${model}`;
      if (hasVoiceApiKey(pid)) {
        return {
          provider: cfg.provider,
          ready: true,
          routeLabel,
          reason: null,
          needsModelDownload: false,
          needsApiKey: false,
          needsEndpoint: false,
        };
      }
      return {
        provider: cfg.provider,
        ready: false,
        routeLabel,
        reason: `${voiceProviderDisplayName(cfg.provider)} requires an API key. Add one in Settings → Models & Accounts.`,
        needsModelDownload: false,
        needsApiKey: true,
        needsEndpoint: false,
      };
    }

    try {
      const validated = validatePreviewCustomSttUrl(cfg.customBaseUrl ?? "");
      const parsed = new URL(validated);
      const host = parsed.port ? `${parsed.hostname}:${parsed.port}` : parsed.hostname;
      return {
        provider: cfg.provider,
        ready: true,
        routeLabel: `Custom STT · ${host}`,
        reason: null,
        needsModelDownload: false,
        needsApiKey: false,
        needsEndpoint: false,
      };
    } catch (err) {
      return {
        provider: cfg.provider,
        ready: false,
        routeLabel: "Custom STT",
        reason: err instanceof Error ? err.message : String(err),
        needsModelDownload: false,
        needsApiKey: false,
        needsEndpoint: true,
      };
    }
  };

  const buildVoiceConfigView = (): VoiceConfigView_Serialize => {
    const localModels: LocalModelStatusView[] = PREVIEW_LOCAL_WHISPER_ORDER.map((id) => {
      const spec = PREVIEW_LOCAL_WHISPER_SPECS[id];
      const installed = voiceInstalledModels.has(spec.id);
      return {
        id: spec.id,
        displayName: spec.displayName,
        description: spec.description,
        recommended: spec.recommended,
        installed,
        loaded: installed && voiceLoadedModel === spec.id,
        downloading: voiceDownloadControllers.has(spec.id),
        totalSizeBytes: spec.totalSizeBytes,
        diskSizeBytes: installed ? spec.totalSizeBytes : 0,
      };
    });
    return {
      config: { ...voiceConfig },
      hasCustomApiKey: voiceCustomApiKey !== null,
      hasOpenaiApiKey: hasVoiceApiKey("openai"),
      hasGroqApiKey: hasVoiceApiKey("groq"),
      hasGoogleApiKey: hasVoiceApiKey("google"),
      readiness: buildVoiceReadiness(voiceConfig),
      localModels,
    };
  };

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
          const pinnedDiff = Number(Boolean(b.pinned)) - Number(Boolean(a.pinned));
          if (pinnedDiff !== 0) return pinnedDiff;
          if (b.updatedAtMs !== a.updatedAtMs) return b.updatedAtMs - a.updatedAtMs;
          return b.createdAtMs - a.createdAtMs;
        })
        .map((project) => ({
          ...project,
          pinned: Boolean(project.pinned),
          roots: [...project.roots],
        }));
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
        pinned: false,
        defaultRoute: null,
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
        if (input.pinned === true) {
          throw new Error("The default General project cannot be pinned.");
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
      const hasDefaultRoutePatch = Object.hasOwn(input, "defaultRoute");
      const nextDefaultRoute = hasDefaultRoutePatch
        ? input.defaultRoute
          ? {
              providerId: input.defaultRoute.providerId.trim(),
              modelId: input.defaultRoute.modelId.trim(),
              credentialKind: input.defaultRoute.credentialKind.trim(),
              credentialId: input.defaultRoute.credentialId?.trim() || null,
              reasoningEffort: input.defaultRoute.reasoningEffort?.trim() || null,
            }
          : null
        : (existing.defaultRoute ?? null);
      const touchUpdated =
        input.name !== undefined ||
        input.roots !== undefined ||
        input.archived !== undefined ||
        hasDefaultRoutePatch;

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
        pinned:
          input.pinned !== undefined && input.pinned !== null
            ? input.pinned
            : Boolean(existing.pinned),
        defaultRoute: nextDefaultRoute,
        updatedAtMs: touchUpdated ? nextTimestamp() : existing.updatedAtMs,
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
        .map((session) => {
          let lastMessageAtMs = session.lastMessageAtMs ?? null;
          for (const msg of messages) {
            if (msg.sessionId === session.id) {
              const ts = msg.createdAtMs ?? session.updatedAtMs;
              if (lastMessageAtMs === null || ts > lastMessageAtMs) {
                lastMessageAtMs = ts;
              }
            }
          }
          return { ...session, lastMessageAtMs };
        })
        .sort((a, b) => {
          const pinDiff = Number(Boolean(b.pinned)) - Number(Boolean(a.pinned));
          if (pinDiff !== 0) return pinDiff;
          if (b.updatedAtMs !== a.updatedAtMs) return b.updatedAtMs - a.updatedAtMs;
          return b.createdAtMs - a.createdAtMs;
        });
    },
    async createSession(input) {
      const project = projects.get(input.projectId);
      if (!project) {
        throw new Error(`Project '${input.projectId}' not found.`);
      }
      const trimmedTitle = input.title?.trim() ?? "";
      const title = trimmedTitle.length > 0 ? trimmedTitle : DEFAULT_SESSION_TITLE;
      const now = nextTimestamp();
      const def = project.defaultRoute ?? null;
      const session: SessionSummary_Serialize = {
        id: nextId("sess"),
        projectId: input.projectId,
        parentSessionId: null,
        forkFromSeq: null,
        title,
        modelProvider: def?.providerId ?? null,
        modelId: def?.modelId ?? null,
        credentialKind: def?.credentialKind ?? null,
        credentialId: def?.credentialId ?? null,
        reasoningEffort: def?.reasoningEffort ?? null,
        agentName: null,
        systemPromptOverride: null,
        workspaceMode: "inherit",
        worktreePath: null,
        worktreeBranch: null,
        executionDeviceId: null,
        executionSshHost: null,
        isolationMode: "local-checkout",
        agentState: "idle",
        unreadMailCount: 0,
        runtimeKind: "native",
        acpAgentId: null,
        acpSessionId: null,
        integrationThread: null,
        pinned: false,
        archived: false,
        markedUnread: false,
        sortOrder: null,
        lastMessageAtMs: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(session.id, session);
      return { ...session };
    },
    async createAgentSession(input) {
      const project = projects.get(input.projectId);
      if (!project) {
        throw new Error(`Project '${input.projectId}' not found.`);
      }
      const handle = input.agentName?.trim().replace(/^@/, "").toLowerCase() || null;
      const title = input.title?.trim() || (handle ? `@${handle}` : DEFAULT_SESSION_TITLE);
      const now = nextTimestamp();
      const id = nextId("sess");
      const isWorktree = (input.workspaceMode ?? "inherit") === "worktree";
      const hasExplicit = Boolean(input.modelProvider?.trim() && input.modelId?.trim());
      const def = !hasExplicit ? (project.defaultRoute ?? null) : null;
      const resolvedProvider = hasExplicit
        ? (input.modelProvider ?? null)
        : (def?.providerId ?? input.modelProvider ?? null);
      const resolvedModel = hasExplicit
        ? (input.modelId ?? null)
        : (def?.modelId ?? input.modelId ?? null);
      const resolvedKind = hasExplicit
        ? (input.credentialKind ?? null)
        : (def?.credentialKind ?? input.credentialKind ?? null);
      const resolvedCredId = hasExplicit
        ? (input.credentialId ?? null)
        : (def?.credentialId ?? input.credentialId ?? null);
      const resolvedEffort = input.reasoningEffort ?? def?.reasoningEffort ?? null;
      const isAcp = resolvedProvider === "antigravity-acp";
      const session: SessionSummary_Serialize = {
        id,
        projectId: input.projectId,
        parentSessionId: input.parentSessionId ?? null,
        forkFromSeq: null,
        title,
        modelProvider: resolvedProvider,
        modelId: resolvedModel,
        credentialKind: resolvedKind,
        credentialId: resolvedCredId,
        reasoningEffort: resolvedEffort,
        agentName: handle,
        systemPromptOverride: input.systemPromptOverride?.trim() || null,
        workspaceMode: input.workspaceMode ?? "inherit",
        worktreePath: isWorktree ? `/tmp/seri-worktrees/${input.projectId}/${id}` : null,
        worktreeBranch: isWorktree ? `seri/session-${id.slice(-8)}` : null,
        executionDeviceId: null,
        executionSshHost: null,
        isolationMode: isWorktree ? "git-worktree" : "local-checkout",
        agentState: "idle",
        unreadMailCount: 0,
        runtimeKind: isAcp ? "acp" : "native",
        acpAgentId: isAcp ? "antigravity" : null,
        acpSessionId: null,
        integrationThread: null,
        pinned: false,
        archived: false,
        markedUnread: false,
        sortOrder: null,
        lastMessageAtMs: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(session.id, session);
      return { ...session };
    },
    async sendSessionMail(input) {
      const handle = input.target.trim().replace(/^@/, "").toLowerCase();
      const target = Array.from(sessions.values()).find(
        (s) =>
          s.projectId === input.projectId &&
          (s.id === input.target.trim() || s.agentName?.toLowerCase() === handle),
      );
      if (!target) {
        throw new Error(`Target session '${input.target}' not found.`);
      }
      const sender = input.fromSessionId ? (sessions.get(input.fromSessionId) ?? null) : null;
      if (!target.modelProvider || !target.modelId) {
        if (input.fallbackProviderId && input.fallbackModelId && input.fallbackCredentialKind) {
          target.modelProvider = input.fallbackProviderId;
          target.modelId = input.fallbackModelId;
          target.credentialKind = input.fallbackCredentialKind;
          if (!target.credentialId && input.fallbackCredentialId) {
            target.credentialId = input.fallbackCredentialId;
          }
          if (input.fallbackReasoningEffort) {
            target.reasoningEffort = input.fallbackReasoningEffort;
          }
        } else if (sender?.modelProvider && sender?.modelId && sender?.credentialKind) {
          target.modelProvider = sender.modelProvider;
          target.modelId = sender.modelId;
          target.credentialKind = sender.credentialKind;
          if (!target.credentialId && sender.credentialId) {
            target.credentialId = sender.credentialId;
          }
          target.reasoningEffort = sender.reasoningEffort;
        }
      }
      const now = nextTimestamp();
      const mail: SessionMailRecord_Serialize = {
        id: nextId("mail"),
        projectId: input.projectId,
        fromSessionId: input.fromSessionId ?? null,
        fromAgentName: sender?.agentName ?? null,
        fromSessionTitle: sender?.title ?? null,
        toSessionId: target.id,
        toAgentName: target.agentName ?? null,
        toSessionTitle: target.title,
        kind: input.kind ?? "task",
        hopDepth: 0,
        correlationId: nextId("corr"),
        body: input.body.trim(),
        contextRefs: input.contextRefs ?? [],
        isTainted: false,
        status: "unread",
        createdAtMs: now,
        deliveredAtMs: null,
        processedAtMs: null,
      };
      sessionMailRecords.push(mail);
      target.unreadMailCount += 1;
      target.updatedAtMs = now;
      if (input.recordInSenderTranscript && sender) {
        const targetDisplay = target.agentName ? `@${target.agentName}` : target.title;
        const trimmedBody = input.body.trim();
        if (trimmedBody.length > 0) {
          appendPreviewArenaMessage(sender.id, "user", `${targetDisplay} ${trimmedBody}`);
        }
      }
      return { mail: { ...mail }, woken: Boolean(input.wake ?? true), pauseNotice: null };
    },
    async listSessionMail(sessionId, status = null, limit = 50) {
      const cap = Math.max(1, Math.min(200, limit ?? 50));
      return sessionMailRecords
        .filter((m) => m.toSessionId === sessionId && (!status || m.status === status))
        .sort((a, b) => a.createdAtMs - b.createdAtMs)
        .slice(0, cap)
        .map((m) => ({ ...m }));
    },
    async listSessionMailActivity(sessionId, limit = 50) {
      const cap = Math.max(1, Math.min(200, limit ?? 50));
      return sessionMailRecords
        .filter((m) => m.toSessionId === sessionId || m.fromSessionId === sessionId)
        .sort((a, b) => a.createdAtMs - b.createdAtMs)
        .slice(0, cap)
        .map((m) => ({ ...m }));
    },
    async updateSessionAgentConfig(input) {
      const existing = sessions.get(input.sessionId);
      if (!existing) {
        throw new Error(`Session '${input.sessionId}' not found.`);
      }
      existing.agentName = input.agentName?.trim().replace(/^@/, "").toLowerCase() || null;
      existing.systemPromptOverride = input.systemPromptOverride?.trim() || null;
      existing.credentialId = input.credentialId?.trim() || null;
      existing.updatedAtMs = nextTimestamp();
      return { ...existing };
    },
    async getSessionWorktreeStatus(sessionId) {
      const existing = sessions.get(sessionId);
      if (!existing?.worktreePath) {
        throw new Error("Session does not have an active git worktree.");
      }
      return {
        branch: existing.worktreeBranch ?? "seri/session-preview",
        worktreePath: existing.worktreePath,
        repoRoot: "/workspace",
        exists: true,
        changedFiles: [{ status: "M", path: "src/index.ts" }],
        insertions: 12,
        deletions: 3,
        aheadCommits: 1,
      };
    },
    async applySessionWorktree(sessionId) {
      const existing = sessions.get(sessionId);
      if (!existing?.worktreeBranch) {
        throw new Error("Session does not have an active git worktree.");
      }
      return {
        applied: true,
        branch: existing.worktreeBranch,
        summary: `Merged 1 commit(s) from ${existing.worktreeBranch} cleanly.`,
        conflictFiles: [],
      };
    },
    async discardSessionWorktree(sessionId) {
      const existing = sessions.get(sessionId);
      if (!existing) {
        throw new Error(`Session '${sessionId}' not found.`);
      }
      existing.workspaceMode = "inherit";
      existing.worktreePath = null;
      existing.worktreeBranch = null;
      existing.updatedAtMs = nextTimestamp();
      return { ...existing };
    },
    async pruneOrphanWorktrees() {
      return 0;
    },
    async deleteSession(id) {
      const idsToDelete = [
        ...Array.from(sessions.values())
          .filter((s) => s.integrationThread != null && s.parentSessionId === id)
          .map((s) => s.id),
        id,
      ];
      for (const sid of idsToDelete) {
        activeTurnControllers.get(sid)?.abort();
        activeTurnControllers.delete(sid);
        activeTurnEventForwarders.delete(sid);
        queuedMessagesBySession.delete(sid);
        compactWindowStarts.delete(sid);
        sessionPermissionModes.delete(sid);
        sessions.delete(sid);
        for (const key of Array.from(attachedImages.keys())) {
          if (key.startsWith(`${sid}::`)) {
            attachedImages.delete(key);
          }
        }
      }
      for (let idx = messages.length - 1; idx >= 0; idx -= 1) {
        if (messages[idx]?.sessionId === id) {
          messages.splice(idx, 1);
        }
      }
    },
    async loadSessionTranscript(sessionId) {
      return buildTranscript(sessionId);
    },
    async sendChatMessage(input, onEvent) {
      const session = sessions.get(input.sessionId);
      if (!session) {
        throw new Error(`Session '${input.sessionId}' not found.`);
      }
      const trimmedText = input.text.trim();
      if (trimmedText.length === 0 && input.attachmentShas.length === 0) {
        throw new Error("Message text or at least one image attachment is required.");
      }
      if (activeTurnControllers.has(input.sessionId)) {
        throw new Error("A turn is already active for this session.");
      }

      const controller = new AbortController();
      activeTurnControllers.set(input.sessionId, controller);

      try {
        const existingSeqs = messages
          .filter((msg) => msg.sessionId === input.sessionId)
          .map((msg) => msg.seq);
        let nextSeq = (existingSeqs.length > 0 ? Math.max(...existingSeqs) : 0) + 1;

        const userParts: MessagePartView_Serialize[] = [];
        if (trimmedText.length > 0) {
          userParts.push({ type: "text", text: trimmedText });
        }
        for (const sha of input.attachmentShas) {
          const att = attachedImages.get(`${input.sessionId}::${sha}`);
          userParts.push({
            type: "artifactImage",
            sha256: sha,
            mime: att?.mime ?? "image/png",
            url: att?.url ?? `seri-artifact://localhost/${input.sessionId}/${sha}`,
            bytes: att?.bytes ?? 0,
          });
        }

        const now = nextTimestamp();
        messages.push({
          sessionId: input.sessionId,
          projectId: session.projectId,
          seq: nextSeq,
          role: "user",
          text: trimmedText,
          parts: userParts,
          createdAtMs: now,
        });
        nextSeq += 1;

        const nextTitle =
          session.title === DEFAULT_SESSION_TITLE && trimmedText.length > 0
            ? trimmedText.slice(0, 60)
            : session.title;
        const updatedSession: SessionSummary_Serialize = {
          ...session,
          title: nextTitle,
          modelProvider: input.providerId,
          modelId: input.modelId,
          credentialKind: input.credentialKind,
          reasoningEffort: input.reasoningEffort ?? null,
          updatedAtMs: nextTimestamp(),
        };
        sessions.set(input.sessionId, updatedSession);

        let assistantText = "";
        let cancelled = false;

        const forwardEvent = (event: TurnEvent_Deserialize) => {
          if (event.type === "plan-artifact") {
            const normalized: PlanRecord_Serialize = {
              ...event.plan,
              feedback: event.plan.feedback ?? null,
            };
            const list = plansBySession.get(input.sessionId) ?? [];
            plansBySession.set(
              input.sessionId,
              list.some((p) => p.id === normalized.id)
                ? list.map((p) => (p.id === normalized.id ? normalized : p))
                : [...list, normalized],
            );
          } else if (event.type === "todo-updated") {
            todosBySession.set(
              input.sessionId,
              event.items.map((item) => ({ ...item })),
            );
          }
          onEvent(event);
        };
        activeTurnEventForwarders.set(input.sessionId, forwardEvent);

        if (seed.sendChatResponder) {
          const normalizedInput: SendChatInput_Deserialize = {
            ...input,
            credentialId: input.credentialId ?? null,
            contextWindow: input.contextWindow ?? null,
            speedMode: input.speedMode ?? null,
          };
          const result = await seed.sendChatResponder(
            normalizedInput,
            forwardEvent,
            controller.signal,
          );
          assistantText = result?.assistantText ?? "";
          cancelled = result?.cancelled ?? controller.signal.aborted;
        } else {
          const reply = `Preview response from ${input.modelId}: ${trimmedText || "Received image attachment."}`;
          onEvent({ type: "reasoning-delta", text: "Analyzing prompt in preview mode." });
          onEvent({ type: "text-delta", text: reply });
          const usage = {
            inputTokens: Math.max(12, Math.ceil(trimmedText.length / 3)),
            outputTokens: Math.max(8, Math.ceil(reply.length / 4)),
            cacheReadTokens: 0,
            cacheWriteTokens: 0,
          };
          const cost =
            input.credentialKind === "local"
              ? { amountUsd: 0, status: "local" as const, source: "local" }
              : input.credentialKind === "subscription"
                ? { amountUsd: null, status: "included" as const, source: "subscription" }
                : { amountUsd: 0.0012, status: "estimated" as const, source: "catalog" };
          onEvent({
            type: "usage",
            usage,
            cost,
            servedProvider: input.providerId,
            latencyMs: 140,
          });
          onEvent({
            type: "done",
            reason: controller.signal.aborted ? "aborted" : "no-tool-call",
            totalUsage: usage,
            totalCost: cost,
          });
          assistantText = reply;
          cancelled = controller.signal.aborted;
        }

        if (!cancelled && assistantText.length > 0) {
          messages.push({
            sessionId: input.sessionId,
            projectId: session.projectId,
            seq: nextSeq,
            role: "assistant",
            text: assistantText,
            parts: [{ type: "text", text: assistantText }],
            createdAtMs: nextTimestamp(),
          });
          updatedSession.updatedAtMs = nextTimestamp();
          sessions.set(input.sessionId, updatedSession);
        }

        return buildTranscript(input.sessionId);
      } finally {
        activeTurnControllers.delete(input.sessionId);
        activeTurnEventForwarders.delete(input.sessionId);
      }
    },
    async cancelTurn(sessionId) {
      const controller = activeTurnControllers.get(sessionId);
      if (!controller) {
        return false;
      }
      controller.abort();
      return true;
    },
    async listQueuedMessages(sessionId) {
      return (queuedMessagesBySession.get(sessionId) ?? []).map((item) => ({
        ...item,
        attachments: item.attachments.map((a) => ({ ...a })),
      }));
    },
    async enqueueChatMessage(input) {
      const sid = input.sessionId.trim();
      const text = input.text.trim();
      const attachments = (input.attachmentShas ?? []).map((sha) => {
        const found = attachedImages.get(`${sid}::${sha}`);
        return {
          sha256: sha,
          mime: found?.mime ?? "image/png",
          url: found?.url ?? `seri-artifact://localhost/${sid}/${sha}`,
          bytes: found?.bytes ?? 0,
        };
      });
      if (text.length === 0 && attachments.length === 0) {
        throw new Error("Queued message cannot be empty.");
      }
      const now = nextTimestamp();
      const msg: QueuedMessage = {
        id: `qmsg-${nextQueueId++}`,
        sessionId: sid,
        text,
        attachments,
        status: "queued",
        createdAtMs: now,
        updatedAtMs: now,
      };
      const list = [...(queuedMessagesBySession.get(sid) ?? []), msg];
      queuedMessagesBySession.set(sid, list);
      for (const [runId, run] of previewPersistentRuns.entries()) {
        if (run.sessionId === sid) {
          const note =
            list
              .filter((m) => m.status === "queued" && m.text.trim().length > 0)
              .map((m) => m.text)
              .join("\n\n") || null;
          previewPersistentRuns.set(runId, { ...run, pendingSteerNote: note });
        }
      }
      return { ...msg, attachments: msg.attachments.map((a) => ({ ...a })) };
    },
    async updateQueuedMessage(sessionId, messageId, text) {
      const trimmed = text.trim();
      const list = queuedMessagesBySession.get(sessionId) ?? [];
      const target = list.find((item) => item.id === messageId);
      if (!target) {
        throw new Error(`Queued message '${messageId}' not found.`);
      }
      if (trimmed.length === 0 && target.attachments.length === 0) {
        throw new Error("Queued message cannot be empty.");
      }
      const updated: QueuedMessage = {
        ...target,
        text: trimmed,
        updatedAtMs: nextTimestamp(),
      };
      const nextList = list.map((item) => (item.id === messageId ? updated : item));
      queuedMessagesBySession.set(sessionId, nextList);
      for (const [runId, run] of previewPersistentRuns.entries()) {
        if (run.sessionId === sessionId) {
          const note =
            nextList
              .filter((m) => m.status === "queued" && m.text.trim().length > 0)
              .map((m) => m.text)
              .join("\n\n") || null;
          previewPersistentRuns.set(runId, { ...run, pendingSteerNote: note });
        }
      }
      return { ...updated, attachments: updated.attachments.map((a) => ({ ...a })) };
    },
    async removeQueuedMessage(sessionId, messageId) {
      const list = queuedMessagesBySession.get(sessionId) ?? [];
      const nextList = list.filter((item) => item.id !== messageId);
      const removed = nextList.length !== list.length;
      queuedMessagesBySession.set(sessionId, nextList);
      for (const [runId, run] of previewPersistentRuns.entries()) {
        if (run.sessionId === sessionId) {
          const note =
            nextList
              .filter((m) => m.status === "queued" && m.text.trim().length > 0)
              .map((m) => m.text)
              .join("\n\n") || null;
          previewPersistentRuns.set(runId, { ...run, pendingSteerNote: note });
        }
      }
      return removed;
    },
    async popNextQueuedMessage(sessionId) {
      const list = queuedMessagesBySession.get(sessionId) ?? [];
      const idx = list.findIndex((item) => item.status === "queued");
      if (idx === -1) return null;
      const popped = list[idx] ?? null;
      const nextList = list.filter((_, i) => i !== idx);
      queuedMessagesBySession.set(sessionId, nextList);
      return popped ? { ...popped, attachments: popped.attachments.map((a) => ({ ...a })) } : null;
    },
    async sendQueuedMessageEarly(sessionId, messageId): Promise<SendEarlyResult_Serialize> {
      const list = queuedMessagesBySession.get(sessionId) ?? [];
      const target = list.find((item) => item.id === messageId);
      if (!target) {
        throw new Error(`Queued message '${messageId}' not found.`);
      }
      const nextList = list.filter((item) => item.id !== messageId);
      queuedMessagesBySession.set(sessionId, nextList);

      const forwarder = activeTurnEventForwarders.get(sessionId);
      if (activeTurnControllers.has(sessionId) && forwarder) {
        const session = sessions.get(sessionId);
        if (session) {
          const existingSeqs = messages
            .filter((msg) => msg.sessionId === sessionId)
            .map((msg) => msg.seq);
          const nextSeq = (existingSeqs.length > 0 ? Math.max(...existingSeqs) : 0) + 1;
          const parts: MessagePartView_Serialize[] = [];
          if (target.text.length > 0) {
            parts.push({ type: "text", text: target.text });
          }
          for (const att of target.attachments) {
            parts.push({
              type: "artifactImage",
              sha256: att.sha256,
              mime: att.mime,
              url: att.url,
              bytes: att.bytes,
            });
          }
          messages.push({
            sessionId,
            projectId: session.projectId,
            seq: nextSeq,
            role: "user",
            text: target.text,
            parts,
            createdAtMs: nextTimestamp(),
          });
        }
        forwarder({
          type: "user-message-injected",
          id: target.id,
          text: target.text,
          attachments: target.attachments,
        });
        seed.onEarlySteer?.(sessionId, target);
        return {
          outcome: "injected-mid-turn",
          message: target,
          queue: nextList,
        };
      }

      const activeSwarm = Array.from(previewSwarmRuns.values()).find(
        (r) =>
          r.sessionId === sessionId &&
          (r.status === "planning" ||
            r.status === "running" ||
            r.status === "integrating" ||
            r.status === "verifying"),
      );
      if (activeSwarm) {
        const mention = /^@([a-zA-Z0-9_-]+)\s+([\s\S]+)$/.exec(target.text.trim());
        const targetHandle = mention?.[1] ? mention[1] : "all";
        const body = mention?.[2] ? mention[2].trim() : target.text.trim();
        await this.sendSwarmMessage(activeSwarm.runId, targetHandle, body);
        seed.onEarlySteer?.(sessionId, target);
        return {
          outcome: "injected-mid-turn",
          message: target,
          queue: nextList,
        };
      }

      const activePersistent = Array.from(previewPersistentRuns.values()).find(
        (r) =>
          r.sessionId === sessionId &&
          (r.status === "planning" ||
            r.status === "working" ||
            r.status === "verifying" ||
            r.status === "auditing" ||
            r.status === "resting"),
      );
      if (activePersistent) {
        const note =
          nextList
            .filter((m) => m.status === "queued" && m.text.trim().length > 0)
            .map((m) => m.text)
            .join("\n\n") || null;
        previewPersistentRuns.set(activePersistent.runId, {
          ...activePersistent,
          pendingSteerNote: note,
        });
        seed.onEarlySteer?.(sessionId, target);
        return {
          outcome: "injected-mid-turn",
          message: target,
          queue: nextList,
        };
      }

      return {
        outcome: "ready-for-immediate-turn",
        message: target,
        queue: nextList,
      };
    },
    async compactSession(sessionId) {
      const transcript = buildTranscript(sessionId);
      const tokensBefore = transcript.estimatedWindowTokens;
      const lastSeq = transcript.messages[transcript.messages.length - 1]?.seq ?? 0;
      const nextWindowStart = Math.max(transcript.compactWindowStart, Math.max(0, lastSeq - 1));
      const compacted =
        transcript.messages.length > 2 && nextWindowStart > transcript.compactWindowStart;
      if (compacted) {
        compactWindowStarts.set(sessionId, nextWindowStart);
      }
      const after = buildTranscript(sessionId);
      return {
        compacted,
        windowStart: after.compactWindowStart,
        tokensBefore,
        tokensAfter: after.estimatedWindowTokens,
      };
    },
    async forkSession(sessionId, upToSeq, newTitle) {
      const parent = sessions.get(sessionId);
      if (!parent) {
        throw new Error(`Session '${sessionId}' not found.`);
      }
      const trimmedTitle = newTitle?.trim() ?? "";
      const title = trimmedTitle.length > 0 ? trimmedTitle : `${parent.title} (fork)`;
      const now = nextTimestamp();
      const parentMessages = messages
        .filter((msg) => msg.sessionId === sessionId && msg.seq <= upToSeq)
        .sort((a, b) => a.seq - b.seq);
      const effectiveForkSeq =
        upToSeq >= 0xffffffff ? (parentMessages[parentMessages.length - 1]?.seq ?? 0) : upToSeq;
      const child: SessionSummary_Serialize = {
        ...parent,
        id: nextId("sess"),
        parentSessionId: parent.id,
        forkFromSeq: effectiveForkSeq,
        title,
        pinned: false,
        archived: false,
        markedUnread: false,
        sortOrder: null,
        integrationThread: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(child.id, child);
      for (const msg of parentMessages) {
        messages.push({
          ...msg,
          sessionId: child.id,
          parts: msg.parts ? msg.parts.map((part) => ({ ...part })) : undefined,
        });
      }
      for (const [key, att] of Array.from(attachedImages.entries())) {
        if (key.startsWith(`${sessionId}::`)) {
          attachedImages.set(`${child.id}::${att.sha256}`, {
            ...att,
            url: `seri-artifact://localhost/${child.id}/${att.sha256}`,
          });
        }
      }
      return { ...child };
    },
    async updateSessionTitle(sessionId, title) {
      const existing = sessions.get(sessionId);
      if (!existing) {
        throw new Error(`Session '${sessionId}' not found.`);
      }
      const trimmed = title.trim();
      if (trimmed.length === 0) {
        throw new Error("Session title cannot be empty.");
      }
      const updated: SessionSummary_Serialize = {
        ...existing,
        title: trimmed,
        updatedAtMs: nextTimestamp(),
      };
      sessions.set(sessionId, updated);
      return { ...updated };
    },
    async updateSessionRoute(input) {
      const existing = sessions.get(input.sessionId);
      if (!existing) {
        throw new Error(`Session '${input.sessionId}' not found.`);
      }
      const now = nextTimestamp();
      if (input.inheritFromParent) {
        if (!existing.integrationThread) {
          throw new Error("only integration sub-threads can inherit a route from a parent");
        }
        const parent = existing.parentSessionId ? sessions.get(existing.parentSessionId) : null;
        const projDef = projects.get(existing.projectId)?.defaultRoute ?? null;
        const hasParentRoute = Boolean(
          parent?.modelProvider && parent.modelId && parent.credentialKind,
        );
        const updated: SessionSummary_Serialize = {
          ...existing,
          modelProvider: hasParentRoute
            ? (parent?.modelProvider ?? null)
            : (projDef?.providerId ?? null),
          modelId: hasParentRoute ? (parent?.modelId ?? null) : (projDef?.modelId ?? null),
          credentialKind: hasParentRoute
            ? (parent?.credentialKind ?? null)
            : (projDef?.credentialKind ?? null),
          credentialId: hasParentRoute
            ? (parent?.credentialId ?? null)
            : (projDef?.credentialId ?? null),
          reasoningEffort: hasParentRoute
            ? (parent?.reasoningEffort ?? null)
            : (projDef?.reasoningEffort ?? null),
          updatedAtMs: now,
          integrationThread: {
            ...existing.integrationThread,
            routeInherited: true,
          },
        };
        sessions.set(updated.id, updated);
        return { session: { ...updated }, cascadedChildren: [] };
      }

      const providerId = input.providerId?.trim() ?? "";
      const modelId = input.modelId?.trim() ?? "";
      const credentialKind = input.credentialKind ?? "";
      if (!providerId || !modelId || !credentialKind) {
        throw new Error("session route requires providerId, modelId, and credentialKind");
      }
      const credentialId = input.credentialId?.trim() || null;
      const reasoningEffort = input.reasoningEffort ?? null;
      const updated: SessionSummary_Serialize = {
        ...existing,
        modelProvider: providerId,
        modelId,
        credentialKind,
        credentialId,
        reasoningEffort,
        updatedAtMs: now,
        integrationThread: existing.integrationThread
          ? { ...existing.integrationThread, routeInherited: false }
          : null,
      };
      sessions.set(updated.id, updated);

      const cascadedChildren: SessionSummary_Serialize[] = [];
      if (!existing.integrationThread) {
        for (const [id, child] of sessions.entries()) {
          if (
            child.parentSessionId === existing.id &&
            child.integrationThread &&
            child.integrationThread.routeInherited !== false
          ) {
            const nextChild: SessionSummary_Serialize = {
              ...child,
              modelProvider: providerId,
              modelId,
              credentialKind,
              credentialId,
              reasoningEffort,
              updatedAtMs: now,
            };
            sessions.set(id, nextChild);
            cascadedChildren.push({ ...nextChild });
          }
        }
      }

      return { session: { ...updated }, cascadedChildren };
    },
    async updateSessionMetadata(sessionId, input) {
      const existing = sessions.get(sessionId);
      if (!existing) {
        throw new Error(`Session '${sessionId}' not found.`);
      }
      const isChild = existing.integrationThread !== null;
      if (isChild) {
        if (input.archived !== undefined && input.archived !== null) {
          throw new Error(
            "integration sub-threads cannot be archived independently; archive the parent conversation instead",
          );
        }
        if (input.pinned === true) {
          throw new Error("integration sub-threads cannot be pinned independently");
        }
      }
      const updated: SessionSummary_Serialize = {
        ...existing,
        pinned: input.pinned ?? existing.pinned,
        archived: input.archived ?? existing.archived,
        markedUnread: input.markedUnread ?? existing.markedUnread,
      };
      sessions.set(sessionId, updated);
      if (input.archived !== undefined && input.archived !== null && !isChild) {
        for (const [id, s] of sessions.entries()) {
          if (s.parentSessionId === sessionId && s.integrationThread !== null) {
            sessions.set(id, { ...s, archived: input.archived });
          }
        }
      }
      return { ...updated };
    },
    async markSessionRead(sessionId, includeChildren = true): Promise<MarkReadOutcome> {
      const existing = sessions.get(sessionId);
      if (!existing) {
        throw new Error(`Session '${sessionId}' not found.`);
      }
      let sessionsCleared = 0;
      let mailCleared = 0;
      let integrationThreadsCleared = 0;
      const clearOne = (s: SessionSummary_Serialize) => {
        const next = { ...s };
        if (next.markedUnread) {
          next.markedUnread = false;
          sessionsCleared += 1;
        }
        if (next.unreadMailCount > 0) {
          mailCleared += next.unreadMailCount;
          next.unreadMailCount = 0;
        }
        if (next.integrationThread && next.integrationThread.unreadCount > 0) {
          integrationThreadsCleared += 1;
          next.integrationThread = { ...next.integrationThread, unreadCount: 0 };
        }
        sessions.set(next.id, next);
      };
      clearOne(existing);
      if (includeChildren && existing.integrationThread === null) {
        for (const s of Array.from(sessions.values())) {
          if (s.parentSessionId === sessionId && s.integrationThread !== null) {
            clearOne(s);
          }
        }
      }
      return { sessionsCleared, mailCleared, integrationThreadsCleared };
    },
    async markProjectRead(projectId): Promise<MarkReadOutcome> {
      if (!projects.has(projectId)) {
        throw new Error(`Project '${projectId}' not found.`);
      }
      let sessionsCleared = 0;
      let mailCleared = 0;
      let integrationThreadsCleared = 0;
      for (const s of Array.from(sessions.values())) {
        if (s.projectId !== projectId) continue;
        const next = { ...s };
        if (next.markedUnread) {
          next.markedUnread = false;
          sessionsCleared += 1;
        }
        if (next.unreadMailCount > 0) {
          mailCleared += next.unreadMailCount;
          next.unreadMailCount = 0;
        }
        if (next.integrationThread && next.integrationThread.unreadCount > 0) {
          integrationThreadsCleared += 1;
          next.integrationThread = { ...next.integrationThread, unreadCount: 0 };
        }
        sessions.set(next.id, next);
      }
      return { sessionsCleared, mailCleared, integrationThreadsCleared };
    },
    async markAllSessionsRead(): Promise<MarkReadOutcome> {
      let sessionsCleared = 0;
      let mailCleared = 0;
      let integrationThreadsCleared = 0;
      for (const s of Array.from(sessions.values())) {
        const next = { ...s };
        if (next.markedUnread) {
          next.markedUnread = false;
          sessionsCleared += 1;
        }
        if (next.unreadMailCount > 0) {
          mailCleared += next.unreadMailCount;
          next.unreadMailCount = 0;
        }
        if (next.integrationThread && next.integrationThread.unreadCount > 0) {
          integrationThreadsCleared += 1;
          next.integrationThread = { ...next.integrationThread, unreadCount: 0 };
        }
        sessions.set(next.id, next);
      }
      return { sessionsCleared, mailCleared, integrationThreadsCleared };
    },
    async reorderSessions(projectId, orderedSessionIds) {
      if (!projects.has(projectId)) {
        throw new Error(`Project '${projectId}' not found.`);
      }
      orderedSessionIds.forEach((sid, idx) => {
        const existing = sessions.get(sid);
        if (existing && existing.projectId === projectId) {
          sessions.set(sid, { ...existing, sortOrder: idx });
        }
      });
      return Array.from(sessions.values())
        .filter((session) => session.projectId === projectId)
        .map((session) => ({ ...session }));
    },
    async generateSessionTitle(input) {
      const existing = sessions.get(input.sessionId);
      if (!existing) {
        throw new Error(`Session '${input.sessionId}' not found.`);
      }
      if (input.expectedCurrentTitle && existing.title !== input.expectedCurrentTitle) {
        return { ...existing };
      }
      if (!seed.generateSessionTitleResponder) {
        return { ...existing };
      }
      const generated = await seed.generateSessionTitleResponder(input);
      const trimmed = generated?.trim() ?? "";
      if (trimmed.length === 0) {
        return { ...existing };
      }
      const updated: SessionSummary_Serialize = {
        ...existing,
        title: trimmed,
        updatedAtMs: nextTimestamp(),
      };
      sessions.set(input.sessionId, updated);
      return { ...updated };
    },
    async attachSessionImage(sessionId, bytesBase64) {
      if (!sessions.has(sessionId)) {
        throw new Error(`Session '${sessionId}' not found.`);
      }
      const trimmed = bytesBase64.trim();
      if (trimmed.length === 0) {
        throw new Error("Image payload cannot be empty.");
      }
      const dataUrlMatch = /^data:(image\/[a-zA-Z0-9.+-]+);base64,(.*)$/s.exec(trimmed);
      const mime = dataUrlMatch?.[1] ?? "image/png";
      const rawB64 = dataUrlMatch?.[2] ?? trimmed;
      const bytes = Math.floor((rawB64.length * 3) / 4);
      const sha256 = nextId("sha256");
      const url = dataUrlMatch ? trimmed : `data:${mime};base64,${rawB64}`;
      const view: AttachedImageView = {
        artifactId: nextId("art"),
        sha256,
        mime,
        bytes,
        url,
      };
      attachedImages.set(`${sessionId}::${sha256}`, view);
      return { ...view };
    },
    async exportSessionMarkdown(sessionId) {
      const transcript = buildTranscript(sessionId);
      const lines: string[] = [`# ${transcript.session.title}`, ""];
      for (const msg of transcript.messages) {
        const heading =
          msg.role === "user" ? "User" : msg.role === "assistant" ? "Assistant" : msg.role;
        lines.push(`## ${heading}`, "");
        for (const part of msg.parts) {
          if (part.type === "text") {
            lines.push(part.text, "");
          } else if (part.type === "artifactImage") {
            lines.push(`![Image (${part.mime})](${part.url})`, "");
          }
        }
      }
      return lines.join("\n").trimEnd();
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
        const defaultSlot = Array.from(apiKeySlots.values())
          .filter((slot) => slot.providerId === meta.id)
          .sort((a, b) => {
            if (a.isDefault !== b.isDefault) return a.isDefault ? -1 : 1;
            return a.createdAtMs - b.createdAtMs;
          })[0];
        return {
          id: meta.id,
          displayName: meta.displayName,
          kind: meta.kind,
          defaultBaseUrl: meta.defaultBaseUrl,
          configured: Boolean(defaultSlot),
          maskedKey: defaultSlot ? maskPreviewSecret(defaultSlot.apiKey) : null,
          supportsSubscription: false,
          shadowedBySubscription: false,
        };
      });
    },
    async listCredentialAccounts() {
      return buildCredentialAccountsOverview();
    },
    async addApiKeyAccount(providerId, label, apiKey, skipValidation) {
      const normalizedProvider = providerId.trim().toLowerCase();
      const trimmedKey = apiKey.trim();
      if (trimmedKey.length === 0) {
        return {
          validation: {
            ok: false,
            checked: true,
            warning: null,
            error: "API key cannot be empty.",
          },
          account: null,
        };
      }
      if (!providerMetaById.has(normalizedProvider)) {
        if (localEndpoints.has(providerId.trim())) {
          localEndpointKeys.set(providerId.trim(), trimmedKey);
          return {
            validation: {
              ok: true,
              checked: !skipValidation,
              warning: null,
              error: null,
            },
            account: null,
          };
        }
        throw new Error(`Unknown provider '${normalizedProvider}'.`);
      }

      let validation: KeyValidationResult_Serialize = {
        ok: true,
        checked: !skipValidation,
        warning: null,
        error: null,
      };
      if (!skipValidation && seed.validateProviderKey) {
        validation = await seed.validateProviderKey(normalizedProvider, trimmedKey);
        if (!validation.ok) {
          return { validation, account: null };
        }
      }

      const now = nextTimestamp();
      const id = nextId(`acc-api-${normalizedProvider}`);
      const hasSibling = Array.from(apiKeySlots.values()).some(
        (slot) => slot.providerId === normalizedProvider,
      );
      const resolvedLabel = label?.trim() || nextAutoLabel(normalizedProvider);
      const slot: PreviewApiKeySlot = {
        id,
        providerId: normalizedProvider,
        label: resolvedLabel,
        apiKey: trimmedKey,
        isDefault: !hasSibling,
        createdAtMs: now,
        updatedAtMs: now,
      };
      apiKeySlots.set(id, slot);
      return {
        validation,
        account: buildApiKeyView(slot),
      };
    },
    async testApiKeyAccount(accountId) {
      const slot = apiKeySlots.get(accountId);
      if (!slot) {
        throw new Error(`API key account '${accountId}' not found.`);
      }
      if (seed.validateProviderKey) {
        return seed.validateProviderKey(slot.providerId, slot.apiKey);
      }
      return {
        ok: true,
        checked: true,
        warning: null,
        error: null,
      };
    },
    async renameCredentialAccount(accountId, label) {
      const trimmed = label.trim();
      if (trimmed.length === 0) {
        throw new Error("Account label cannot be empty.");
      }
      const apiSlot = apiKeySlots.get(accountId);
      if (apiSlot) {
        apiSlot.label = trimmed;
        apiSlot.updatedAtMs = nextTimestamp();
        return {
          id: apiSlot.id,
          kind: "api-key",
          providerId: apiSlot.providerId,
          label: apiSlot.label,
          secretId: `api-key:${apiSlot.providerId}:${apiSlot.id}`,
          maskedHint: maskPreviewSecret(apiSlot.apiKey),
          isDefault: apiSlot.isDefault,
          createdAtMs: apiSlot.createdAtMs,
          updatedAtMs: apiSlot.updatedAtMs,
        };
      }
      throw new Error(`Credential account '${accountId}' not found.`);
    },
    async setDefaultCredentialAccount(accountId) {
      const apiSlot = apiKeySlots.get(accountId);
      if (apiSlot) {
        for (const slot of apiKeySlots.values()) {
          if (slot.providerId === apiSlot.providerId) {
            slot.isDefault = slot.id === accountId;
            slot.updatedAtMs = nextTimestamp();
          }
        }
        return buildCredentialAccountsOverview();
      }
      throw new Error(`Credential account '${accountId}' not found.`);
    },
    async deleteCredentialAccount(accountId) {
      const apiSlot = apiKeySlots.get(accountId);
      if (apiSlot) {
        apiKeySlots.delete(accountId);
        ensureDefaultApiKeyForProvider(apiSlot.providerId);
        return buildCredentialAccountsOverview();
      }
      throw new Error(`Credential account '${accountId}' not found.`);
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
      localEndpointKeys.delete(id);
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
      const localModels = discoveries.flatMap((d) => (d.status === "online" ? d.models : []));
      const baseModels = seed.catalogModels
        ? seed.catalogModels.map((m) => ({ ...m }))
        : BUILTIN_PREVIEW_CATALOG_MODELS.map((m) => ({ ...m }));
      const runtimeModels = Array.from(externalRuntimeModels.values())
        .flat()
        .map((m) => ({ ...m }));
      return [...baseModels, ...localModels, ...runtimeModels];
    },
    async getModelVisibility() {
      return { ...modelVisibility };
    },
    async updateModelVisibility(updates) {
      for (const [key, enabled] of Object.entries(updates)) {
        const trimmed = key.trim();
        if (trimmed.length === 0) continue;
        modelVisibility[trimmed] = Boolean(enabled);
      }
      return { ...modelVisibility };
    },
    async getPermissionPolicy(projectId) {
      const pid = projectId?.trim() ?? "";
      if (pid.length > 0) {
        const override = projectPermissionPolicies.get(pid);
        if (override) {
          return clonePolicy(override);
        }
      }
      return clonePolicy(globalPermissionPolicy);
    },
    async updatePermissionPolicy(projectId, policy) {
      const validated = validatePreviewPolicy(policy);
      const pid = projectId?.trim() ?? "";
      if (pid.length > 0) {
        projectPermissionPolicies.set(pid, validated);
      } else {
        globalPermissionPolicy = validated;
      }
      return clonePolicy(validated);
    },
    async resetProjectPermissionPolicy(projectId) {
      const pid = projectId.trim();
      if (pid.length > 0) {
        projectPermissionPolicies.delete(pid);
      }
      return clonePolicy(globalPermissionPolicy);
    },
    async getSessionPermissionMode(sessionId) {
      return resolveEffectiveSessionMode(sessionId);
    },
    async setSessionPermissionMode(sessionId, mode) {
      const sid = sessionId.trim();
      if (sid.length === 0) return null;
      if (mode === null) {
        sessionPermissionModes.delete(sid);
        return null;
      }
      sessionPermissionModes.set(sid, mode);
      return mode;
    },
    async resolveInterrupt(sessionId, interruptId, response) {
      await seed.onResolveInterrupt?.(sessionId, interruptId, response);
    },
    async listCheckpoints(sessionId) {
      return (checkpointsBySession.get(sessionId) ?? []).map((cp) => ({ ...cp }));
    },
    async previewRestoreCheckpoint(sessionId, checkpointId) {
      const seeded = restorePlansByCheckpoint.get(checkpointId);
      if (seeded) {
        return {
          targetCheckpointId: seeded.targetCheckpointId,
          entries: seeded.entries.map((e) => ({ ...e })),
        };
      }
      const list = checkpointsBySession.get(sessionId) ?? [];
      if (!list.some((cp) => cp.id === checkpointId)) {
        throw new Error(`checkpoint "${checkpointId}" not found`);
      }
      return { targetCheckpointId: checkpointId, entries: [] };
    },
    async restoreCheckpoint(sessionId, checkpointId) {
      if (seed.onRestoreCheckpoint) {
        return seed.onRestoreCheckpoint(sessionId, checkpointId);
      }
      const plan = await this.previewRestoreCheckpoint(sessionId, checkpointId);
      const list = checkpointsBySession.get(sessionId) ?? [];
      const nextSeq = list.reduce((max, cp) => Math.max(max, cp.seq), 0) + 1;
      const preUndoId = nextId("cp-pre-undo");
      const session = sessions.get(sessionId);
      list.push({
        id: preUndoId,
        sessionId,
        projectId: session?.projectId ?? GENERAL_PROJECT_ID,
        seq: nextSeq,
        kind: "pre-undo",
        toolName: "restore",
        summary: `pre-undo before restoring ${checkpointId}`,
        createdAtMs: nextTimestamp(),
      });
      checkpointsBySession.set(sessionId, list);
      return {
        preUndoCheckpointId: preUndoId,
        restored: plan.entries.filter((e) => e.action === "restore").map((e) => e.path),
        deleted: plan.entries.filter((e) => e.action === "delete").map((e) => e.path),
        preserved: plan.entries.filter((e) => e.action === "preserve").map((e) => e.path),
      };
    },
    async undoLastCheckpoint(sessionId) {
      if (seed.onUndoLastCheckpoint) {
        return seed.onUndoLastCheckpoint(sessionId);
      }
      const list = checkpointsBySession.get(sessionId) ?? [];
      const target = [...list].reverse().find((cp) => cp.kind === "mutation");
      if (!target) {
        throw new Error(`no mutation checkpoints found for session "${sessionId}"`);
      }
      return this.restoreCheckpoint(sessionId, target.id);
    },
    async undoToMessage(sessionId, messageSeq) {
      const target = messages.find((m) => m.sessionId === sessionId && m.seq === messageSeq);
      if (!target) {
        throw new Error(`Message #${messageSeq} not found in session.`);
      }
      if ((target.role ?? "user") !== "user") {
        throw new Error("Undo to this point is only supported on user messages.");
      }
      const restoredPrompt = target.parts
        ? target.parts
            .filter((p): p is { type: "text"; text: string } => p.type === "text")
            .map((p) => p.text)
            .filter((t) => t.trim().length > 0)
            .join("\n\n")
        : target.text;

      const targetTime = target.createdAtMs ?? 0;
      const list = checkpointsBySession.get(sessionId) ?? [];
      const earliestMutation = list
        .filter((cp) => cp.kind === "mutation" && cp.createdAtMs >= targetTime)
        .sort((a, b) => a.createdAtMs - b.createdAtMs || a.seq - b.seq)[0];
      const fileRestore = earliestMutation
        ? await this.restoreCheckpoint(sessionId, earliestMutation.id)
        : null;

      for (let i = messages.length - 1; i >= 0; i -= 1) {
        const entry = messages[i];
        if (entry && entry.sessionId === sessionId && entry.seq >= messageSeq) {
          messages.splice(i, 1);
        }
      }
      const transcript = buildTranscript(sessionId);
      return {
        transcript,
        restoredPrompt,
        fileRestore,
      };
    },
    async openPathInOs(path) {
      await seed.onOpenPathInOs?.(path);
    },
    async saveLocalFileAs(projectId, source, suggestedName = null) {
      if (seed.onSaveLocalFileAs) {
        return seed.onSaveLocalFileAs(projectId, source, suggestedName ?? null);
      }
      return suggestedName ?? source.split(/[\\/]/).pop() ?? "download";
    },
    async readWorkspaceFilePreview(_projectId, rawPath) {
      const normalized = rawPath.replace(/\\/g, "/").replace(/^\.\//, "");
      const stripped = normalized.replace(/^\/+/, "");
      const direct =
        seed.workspaceFiles?.[rawPath] ??
        seed.workspaceFiles?.[normalized] ??
        seed.workspaceFiles?.[stripped];
      const matchedEntry =
        direct ??
        Object.entries(seed.workspaceFiles ?? {}).find(([k]) => {
          const normKey = k.replace(/\\/g, "/").replace(/^\/+/, "");
          return normKey === stripped || normKey.endsWith(`/${stripped}`);
        })?.[1];
      if (matchedEntry && typeof matchedEntry !== "string") {
        return { ...matchedEntry };
      }
      const content =
        typeof matchedEntry === "string"
          ? matchedEntry
          : `// Preview for ${normalized}\nexport function preview() {\n  return true;\n}\n`;
      const fileName = normalized.split("/").pop() ?? normalized;
      const ext = fileName.includes(".") ? (fileName.split(".").pop()?.toLowerCase() ?? "") : "";
      const language =
        ext === "rs"
          ? "rust"
          : ext === "tsx"
            ? "tsx"
            : ext === "ts"
              ? "ts"
              : ext === "py"
                ? "python"
                : ext === "json"
                  ? "json"
                  : ext === "md"
                    ? "md"
                    : "text";
      const lines = content.split("\n");
      return {
        path: normalized,
        relativePath: normalized,
        rootName: "workspace",
        fileName,
        language,
        content,
        lineCount: lines.length,
        sizeBytes: content.length,
        truncated: false,
        isBinary: false,
        imageMime: null,
        imageDataUrl: null,
      };
    },
    async listSessionPlans(sessionId) {
      return (plansBySession.get(sessionId) ?? []).map((p) => ({ ...p }));
    },
    async decidePlan(planId, status, feedback = null) {
      if (seed.onDecidePlan) {
        const updated = await seed.onDecidePlan(planId, status, feedback ?? null);
        const list = plansBySession.get(updated.sessionId) ?? [];
        plansBySession.set(
          updated.sessionId,
          list.some((p) => p.id === updated.id)
            ? list.map((p) => (p.id === updated.id ? { ...updated } : p))
            : [...list, { ...updated }],
        );
        return { ...updated };
      }
      for (const [sid, list] of plansBySession.entries()) {
        const idx = list.findIndex((p) => p.id === planId);
        if (idx >= 0) {
          const existing = list[idx];
          if (!existing) continue;
          const updated: PlanRecord_Serialize = {
            ...existing,
            status,
            feedback: feedback?.trim() ? feedback.trim() : null,
            updatedAtMs: nextTimestamp(),
          };
          const nextList = list.map((p, i) => (i === idx ? updated : p));
          plansBySession.set(sid, nextList);
          return { ...updated };
        }
      }
      throw new Error(`Plan '${planId}' not found.`);
    },
    async listPendingReviews() {
      return pendingReviews.map((item) => ({
        ...item,
        proposal: { ...item.proposal },
        diff: {
          ...item.diff,
          hunks: item.diff.hunks.map((h) => ({ ...h, lines: h.lines.map((l) => ({ ...l })) })),
        },
      }));
    },
    async approveReviewProposal(id, editedContent = null, expectedBaseSha256 = null) {
      await seed.onApproveReview?.(id, editedContent ?? null, expectedBaseSha256 ?? null);
      const target = pendingReviews.find((item) => item.proposal.id === id);
      if (!target) {
        throw new Error(`Review proposal '${id}' not found.`);
      }
      pendingReviews = pendingReviews.filter((item) => item.proposal.id !== id);
    },
    async rejectReviewProposal(id) {
      await seed.onRejectReview?.(id);
      const target = pendingReviews.find((item) => item.proposal.id === id);
      if (!target) {
        throw new Error(`Review proposal '${id}' not found.`);
      }
      pendingReviews = pendingReviews.filter((item) => item.proposal.id !== id);
    },
    async getMemoryContents(projectId) {
      const pid = projectId?.trim() || null;
      return {
        user: userMemory,
        global: globalMemory,
        project: pid ? (projectMemories.get(pid) ?? "") : null,
        userCap: 1375,
        globalCap: 2200,
        projectCap: 2200,
      };
    },
    async saveMemoryContent(scope, projectId, content) {
      await seed.onSaveMemory?.(scope, projectId, content);
      const normalized = scope.trim().toLowerCase();
      if (normalized === "user") {
        userMemory = content;
      } else if (normalized === "global" || normalized === "memory-global") {
        globalMemory = content;
      } else if (normalized === "project" || normalized === "memory-project") {
        const pid = projectId?.trim();
        if (!pid) {
          throw new Error("Project ID is required for project memory scope.");
        }
        projectMemories.set(pid, content);
      } else {
        throw new Error(`Invalid memory scope '${scope}'.`);
      }
    },
    async getArchivistConfig() {
      return {
        ...archivistConfig,
        curatorModel: archivistConfig.curatorModel ? { ...archivistConfig.curatorModel } : null,
      };
    },
    async updateArchivistConfig(config) {
      if (config.curatorModel?.providerId === "antigravity-acp") {
        throw new Error(
          "Google Antigravity (ACP) runtimes cannot be used as the background Archivist curator model.",
        );
      }
      const nextMode: ArchivistApprovalMode =
        config.approvalMode === "review-all" && config.approvalRequired === false
          ? "auto-all"
          : (config.approvalMode ??
            (config.approvalRequired === false ? "auto-all" : "review-all"));
      archivistConfig = {
        enabled: config.enabled,
        approvalRequired: nextMode === "review-all",
        approvalMode: nextMode,
        toolCountThreshold: Math.max(1, Math.min(200, config.toolCountThreshold ?? 10)),
        curatorModel: config.curatorModel
          ? {
              ...config.curatorModel,
              credentialId: config.curatorModel.credentialId ?? null,
            }
          : null,
        skipOnLocalSmall: config.skipOnLocalSmall ?? true,
      };
      return {
        ...archivistConfig,
        curatorModel: archivistConfig.curatorModel ? { ...archivistConfig.curatorModel } : null,
      };
    },
    async listMemoryAutoWrites() {
      return memoryAutoWrites.map((item) => ({ ...item }));
    },
    async undoMemoryAutoWrite(id) {
      const target = memoryAutoWrites.find((item) => item.id === id);
      if (!target) {
        throw new Error(`Memory auto-write '${id}' not found.`);
      }
      if (!target.reverted) {
        if (target.scopeKey === "user") {
          userMemory = target.previousContent;
        } else if (target.scopeKey === "memory-global") {
          globalMemory = target.previousContent;
        } else if (target.scopeKey === "memory-project" && target.projectId) {
          projectMemories.set(target.projectId, target.previousContent);
        }
        memoryAutoWrites = memoryAutoWrites.map((item) =>
          item.id === id ? { ...item, reverted: true } : item,
        );
      }
      return memoryAutoWrites.map((item) => ({ ...item }));
    },
    async consolidateMemory(projectId) {
      if (seed.onConsolidateMemory) {
        return await seed.onConsolidateMemory(projectId);
      }
      if (!archivistConfig.curatorModel) {
        throw new Error(
          "Select a Curator Model under Background Archivist first to consolidate and prune memory.",
        );
      }
      return {
        summary: "Memory is already clean and non-redundant.",
        directWrites: 0,
        stagedProposals: 0,
        curatorModel: archivistConfig.curatorModel.label,
      };
    },
    async getPolicyOverview(tier) {
      const current = policyByTier.get(tier) ?? {
        tier,
        content: "",
        charCount: 0,
        capChars: 2200,
        ruleCount: 0,
        maxRules: 12,
        activeVersion: null,
        versions: [],
        regression: null,
        verification: null,
      };
      return { ...current, versions: current.versions.map((v) => ({ ...v })) };
    },
    async savePolicyContent(tier, content, note = null) {
      const current = policyByTier.get(tier) ?? {
        tier,
        content: "",
        charCount: 0,
        capChars: 2200,
        ruleCount: 0,
        maxRules: 12,
        activeVersion: null,
        versions: [],
        regression: null,
        verification: null,
      };
      const nextVer = (current.versions[0]?.version ?? 0) + 1;
      const ruleCount = content
        .split("\n")
        .filter((l) => l.trimStart().startsWith("- ") || l.trimStart().startsWith("* ")).length;
      const versionRecord = {
        id: `pv-${tier}-${nextVer}`,
        tier,
        version: nextVer,
        sha256: `sha-${nextVer}`,
        content,
        note: note ?? null,
        active: true,
        promotedAtMs: Date.now(),
      };
      const updated: PolicyOverviewView_Serialize = {
        ...current,
        content,
        charCount: content.length,
        ruleCount,
        activeVersion: nextVer,
        versions: [versionRecord, ...current.versions.map((v) => ({ ...v, active: false }))],
      };
      policyByTier.set(tier, updated);
      return { ...updated, versions: updated.versions.map((v) => ({ ...v })) };
    },
    async rollbackPolicyVersion(tier, version) {
      const current = policyByTier.get(tier);
      if (!current) {
        throw new Error(`Policy tier '${tier}' not found.`);
      }
      const target = current.versions.find((v) => v.version === version);
      if (!target) {
        throw new Error(`Policy version v${version} not found.`);
      }
      const ruleCount = target.content
        .split("\n")
        .filter((l) => l.trimStart().startsWith("- ") || l.trimStart().startsWith("* ")).length;
      const updated: PolicyOverviewView_Serialize = {
        ...current,
        content: target.content,
        charCount: target.content.length,
        ruleCount,
        activeVersion: version,
        versions: current.versions.map((v) => ({ ...v, active: v.version === version })),
      };
      policyByTier.set(tier, updated);
      return { ...updated, versions: updated.versions.map((v) => ({ ...v })) };
    },
    async previewPolicyEvolve(input) {
      if (seed.policyEvolvePreview) {
        return { ...seed.policyEvolvePreview, targetTier: input.targetTier };
      }
      const lower = input.modelId.toLowerCase();
      const analyzerTier: ModelTier =
        input.credentialKind === "local"
          ? "local-small"
          : /mini|flash|haiku|lite|fast/.test(lower)
            ? "standard"
            : "frontier";
      return {
        targetTier: input.targetTier,
        analyzerTier,
        weakAnalyzerWarning:
          analyzerTier !== "frontier"
            ? `Selected analyzer is in the '${analyzerTier}' tier. Frontier models produce much cleaner harness policies.`
            : null,
        eligibleCompactedSessions: 3,
        pendingUncompactedSessions: 1,
        distinctProjects: 2,
        estimatedInputTokens: 4200,
        estimatedOutputTokens: 1150,
        estimatedCostUsd: 0.04,
        canRun: true,
        blockedReason: null,
      };
    },
    async runPolicyEvolve(input, onProgress) {
      if (seed.onRunPolicyEvolve) {
        return seed.onRunPolicyEvolve(input, onProgress);
      }
      onProgress?.({
        stage: "compacting",
        current: 1,
        total: 1,
        percent: 35,
        message: "Compacting session 1 of 1...",
      });
      onProgress?.({
        stage: "filtering",
        current: 4,
        total: 4,
        percent: 60,
        message: `Selecting eligible '${input.targetTier}' trajectories...`,
      });
      onProgress?.({
        stage: "analyzing",
        current: 4,
        total: 4,
        percent: 75,
        message: "Analyzing recurring harness patterns across 4 sessions...",
      });
      onProgress?.({
        stage: "validating",
        current: 4,
        total: 4,
        percent: 90,
        message: "Validating evidence, rule shape, and safety checks...",
      });
      const id = `rev-policy-${Date.now()}`;
      pendingReviews.unshift({
        proposal: {
          id,
          kind: "policy",
          scope: `policy-${input.targetTier}`,
          projectId: null,
          targetPath: `/data/policies/${input.targetTier}/POLICY.md`,
          title: `Update ${input.targetTier} policy: avoid blind edit retries`,
          proposedContent:
            "- Do not retry a failing edit blind; instead re-read the surrounding lines first. (Except: trivial typo.)\n  evidence: [s1, s2]\n  signal: 3 edit near-miss loops\n",
          baseSha256: null,
          status: "pending",
          createdAtMs: Date.now(),
          resolvedAtMs: null,
        },
        currentContent: "",
        diff: {
          path: `/data/policies/${input.targetTier}/POLICY.md`,
          added: 3,
          removed: 0,
          hunks: [
            {
              header: "@@ -0,0 +1,3 @@",
              lines: [
                {
                  kind: "add",
                  oldLine: null,
                  newLine: 1,
                  text: "- Do not retry a failing edit blind; instead re-read the surrounding lines first. (Except: trivial typo.)",
                },
              ],
            },
          ],
        },
        staleOnDisk: false,
      });
      onProgress?.({
        stage: "done",
        current: 4,
        total: 4,
        percent: 100,
        message: "Staged 1 policy update(s) in Pending Review.",
      });
      return {
        targetTier: input.targetTier,
        sessionsAnalyzed: 4,
        newlyCompactedLlm: 1,
        newlyCompactedTrivial: 0,
        operationsAccepted: 1,
        operationsDropped: 0,
        stagedProposalId: id,
        summary: "Staged 1 harness policy rule in Pending Review.",
        usage: { inputTokens: 1200, outputTokens: 250, cacheReadTokens: 0, cacheWriteTokens: 0 },
      };
    },
    async listActiveSkills(projectId) {
      return (activeSkillsByProject.get(projectId) ?? []).map((s) => ({ ...s }));
    },
    async listPlugins() {
      return Array.from(pluginsMap.values()).map((p) => ({ ...p }));
    },
    async installPluginFromFolder(sourceDir) {
      const trimmed = sourceDir.trim();
      if (!trimmed) {
        throw new Error("Plugin folder path cannot be empty.");
      }
      if (seed.onInstallPlugin) {
        const installed = await seed.onInstallPlugin(trimmed);
        pluginsMap.set(installed.id, { ...installed });
        return { ...installed };
      }
      const slug = trimmed.split(/[\\/]/).filter(Boolean).pop() ?? nextId("plugin");
      const id = slug.toLowerCase().replace(/[^a-z0-9-]/g, "-") || nextId("plugin");
      const summary: PluginSummary_Serialize = {
        id,
        name: slug,
        version: "1.0.0",
        description: `Installed from ${trimmed}`,
        installPath: trimmed,
        sourceUrl: null,
        globalEnabled: true,
        projectEnabled: null,
        skillCount: 1,
        ruleCount: 0,
        agentCount: 0,
        mcpServerCount: 0,
        hasHooks: false,
        requiresTrustReview: false,
      };
      pluginsMap.set(id, summary);
      return { ...summary };
    },
    async installPluginFromGithub(source) {
      const trimmed = source.trim();
      if (!trimmed) {
        throw new Error("GitHub plugin source cannot be empty.");
      }
      if (seed.onInstallPlugin) {
        const installed = await seed.onInstallPlugin(trimmed);
        pluginsMap.set(installed.id, { ...installed });
        return { ...installed };
      }
      const canonical = trimmed.startsWith("https://")
        ? trimmed.replace(/\.git$/i, "")
        : `https://github.com/${trimmed.replace(/@.*$/, "").replace(/\.git$/i, "")}`;
      const slug = canonical.split("/").filter(Boolean).pop() ?? nextId("plugin");
      const id = slug.toLowerCase().replace(/[^a-z0-9-]/g, "-") || nextId("plugin");
      const summary: PluginSummary_Serialize = {
        id,
        name: slug,
        version: "1.0.0",
        description: `Installed from ${canonical}`,
        installPath: `/plugins/${id}`,
        sourceUrl: canonical,
        globalEnabled: true,
        projectEnabled: null,
        skillCount: 1,
        ruleCount: 0,
        agentCount: 0,
        mcpServerCount: 0,
        hasHooks: false,
        requiresTrustReview: false,
      };
      pluginsMap.set(id, summary);
      return { ...summary };
    },
    async setPluginEnabled(pluginId, scopeKey, enabled) {
      const existing = pluginsMap.get(pluginId);
      if (!existing) {
        throw new Error(`Plugin '${pluginId}' is not installed.`);
      }
      const updated: PluginSummary_Serialize =
        scopeKey === "global"
          ? { ...existing, globalEnabled: enabled }
          : { ...existing, projectEnabled: enabled };
      pluginsMap.set(pluginId, updated);
      return { ...updated };
    },
    async uninstallPlugin(pluginId) {
      if (!pluginsMap.delete(pluginId)) {
        throw new Error(`Plugin '${pluginId}' is not installed.`);
      }
    },
    async listSessionMcpAppViews(sessionId) {
      return (seed.mcpAppViewsBySession?.[sessionId] ?? []).map((v) => ({ ...v }));
    },
    async openMcpAppLink(url) {
      await seed.onOpenMcpAppLink?.(url);
      return url;
    },
    async callMcpAppTool(viewId, toolName, argumentsJson) {
      if (seed.onCallMcpAppTool) {
        return seed.onCallMcpAppTool(viewId, toolName, argumentsJson);
      }
      return {
        content: [{ type: "text", text: `Preview tool call: ${toolName}` }],
        structuredContent: null,
        _meta: null,
        isError: false,
      };
    },
    async updateMcpAppModelContext(viewId, contentText) {
      await seed.onUpdateMcpAppModelContext?.(viewId, contentText);
    },
    async sanitizeMcpAppMessage(viewId, text) {
      if (seed.onSanitizeMcpAppMessage) {
        return seed.onSanitizeMcpAppMessage(viewId, text);
      }
      return text;
    },
    async listMcpServers(projectId) {
      const userList = Array.from(userMcpServers.values()).map((s) => ({
        ...s,
        tools: s.tools.map((t) => ({ ...t })),
      }));
      const userNames = new Set(userList.map((s) => s.name));
      const projectList = (mcpServersByProject.get(projectId) ?? [])
        .filter((s) => !userNames.has(s.name))
        .map((s) => ({
          ...s,
          tools: s.tools.map((t) => ({ ...t })),
        }));
      return [...userList, ...projectList];
    },
    async approveMcpStdioServer(projectId, serverName) {
      await seed.onApproveMcpStdio?.(projectId, serverName);
      const userEntry = userMcpServers.get(serverName);
      if (userEntry) {
        userMcpServers.set(serverName, { ...userEntry, approvedStdio: true });
      }
      const list = mcpServersByProject.get(projectId) ?? [];
      mcpServersByProject.set(
        projectId,
        list.map((s) => (s.name === serverName ? { ...s, approvedStdio: true } : s)),
      );
    },
    async refreshMcpServerTools(projectId, serverName) {
      if (seed.onRefreshMcpTools) {
        const tools = await seed.onRefreshMcpTools(projectId, serverName);
        const userEntry = userMcpServers.get(serverName);
        if (userEntry) {
          userMcpServers.set(serverName, {
            ...userEntry,
            tools: tools.map((t) => ({ ...t })),
            toolCount: tools.length,
          });
        }
        const list = mcpServersByProject.get(projectId) ?? [];
        mcpServersByProject.set(
          projectId,
          list.map((s) =>
            s.name === serverName
              ? { ...s, tools: tools.map((t) => ({ ...t })), toolCount: tools.length }
              : s,
          ),
        );
        return tools.map((t) => ({ ...t }));
      }
      const userEntry = userMcpServers.get(serverName);
      if (userEntry) {
        return userEntry.tools.map((t) => ({ ...t }));
      }
      const list = mcpServersByProject.get(projectId) ?? [];
      const found = list.find((s) => s.name === serverName);
      return found ? found.tools.map((t) => ({ ...t })) : [];
    },
    async saveUserMcpServer(input) {
      const name = input.name.trim();
      if (!name) {
        throw new Error("MCP server name cannot be empty.");
      }
      const kind = input.transportKind.trim().toLowerCase();
      const displayTarget =
        kind === "http"
          ? (input.url?.trim() ?? "")
          : [input.command?.trim() ?? "", ...(input.args ?? [])].filter(Boolean).join(" ");
      if (!displayTarget) {
        throw new Error(
          kind === "http" ? "MCP HTTP URL cannot be empty." : "MCP stdio command cannot be empty.",
        );
      }
      const existing = userMcpServers.get(name);
      const view: McpServerStatusView = {
        name,
        transportKind: kind,
        displayTarget,
        source: input.sourceLabel?.trim() || "user",
        enabled: existing?.enabled ?? true,
        removable: true,
        approvedStdio: false,
        toolCount: existing?.toolCount ?? 0,
        tools: existing?.tools ?? [],
      };
      userMcpServers.set(name, view);
      return { ...view, tools: view.tools.map((t) => ({ ...t })) };
    },
    async setUserMcpServerEnabled(projectId, serverName, enabled) {
      const existing = userMcpServers.get(serverName.trim());
      if (!existing) {
        throw new Error(`User MCP server '${serverName}' not found.`);
      }
      userMcpServers.set(existing.name, { ...existing, enabled });
      return this.listMcpServers(projectId);
    },
    async deleteUserMcpServer(projectId, serverName) {
      if (!userMcpServers.delete(serverName.trim())) {
        throw new Error(`User MCP server '${serverName}' not found.`);
      }
      return this.listMcpServers(projectId);
    },
    async searchMcpRegistry(query, limit) {
      const q = query.trim().toLowerCase();
      const source = seed.mcpRegistryEntries ?? [];
      const filtered =
        q.length === 0
          ? source
          : source.filter((entry) =>
              `${entry.title} ${entry.registryName} ${entry.description}`.toLowerCase().includes(q),
            );
      const max = limit ?? 25;
      return filtered.slice(0, max).map((e) => ({
        ...e,
        args: [...e.args],
        fields: e.fields.map((f) => ({ ...f })),
      }));
    },
    async listSchedules(projectId) {
      const pid = projectId?.trim() || null;
      return Array.from(schedulesMap.values())
        .filter((s) => !pid || s.projectId === pid)
        .sort((a, b) => b.updatedAtMs - a.updatedAtMs)
        .map((s) => ({ ...s }));
    },
    async createSchedule(input) {
      const name = input.name.trim();
      const targetKind = input.targetKind ?? "prompt";
      const prompt = (input.prompt ?? "").trim();
      const reflexId = input.reflexId?.trim() || null;
      const cadenceValue = input.cadenceValue.trim();
      if (!name) {
        throw new Error("Schedule name cannot be empty.");
      }
      if (targetKind === "prompt" && !prompt) {
        throw new Error("Schedule prompt cannot be empty.");
      }
      if (targetKind === "reflex" && !reflexId) {
        throw new Error("Select a saved Reflex for a 0-token Reflex schedule.");
      }
      if (!cadenceValue) {
        throw new Error("Cadence value cannot be empty.");
      }
      if (input.cadenceKind === "interval") {
        const secs = Number(cadenceValue);
        if (!Number.isFinite(secs) || secs <= 0) {
          throw new Error("Interval cadence must be a positive number of seconds.");
        }
      }
      const now = nextTimestamp();
      const defaultMisfirePolicy =
        input.cadenceKind === "interval" && Number(cadenceValue) < 1800
          ? ("skip-missed" as const)
          : ("catch-up-once" as const);
      const triggerKind = input.triggerKind ?? "cron";
      const record: ScheduleRecord_Serialize = {
        id: nextId("sched"),
        projectId: input.projectId,
        name,
        prompt: targetKind === "reflex" ? prompt : prompt,
        triggerKind,
        triggerConfigJson: input.triggerConfigJson ?? null,
        targetKind,
        reflexId: targetKind === "reflex" ? reflexId : null,
        targetSessionId: null,
        reflexParams: targetKind === "reflex" ? (input.reflexParams ?? {}) : {},
        cadenceKind: input.cadenceKind,
        cadenceValue,
        timezone: input.timezone?.trim() || "UTC",
        allowWebTools: targetKind === "reflex" ? false : input.allowWebTools,
        capabilityGrants: (input.capabilityGrants ?? []).map((g) => ({
          ...g,
          readOnly: g.readOnly ?? true,
        })),
        deliveryTargets: (input.deliveryTargets ?? []).map((t) =>
          t.kind === "seri-inbox"
            ? { kind: "seri-inbox" as const, desktopNotification: t.desktopNotification ?? true }
            : {
                kind: "connector-channel" as const,
                accountId: t.accountId,
                connectorId: t.connectorId,
                targetChatId: t.targetChatId ?? null,
                targetLabel: t.targetLabel ?? null,
              },
        ),
        notifyOnlyOnActionable: input.notifyOnlyOnActionable ?? false,
        retentionDays: input.retentionDays ?? 30,
        maxDurationSeconds: input.maxDurationSeconds ?? 300,
        misfirePolicy: input.misfirePolicy ?? defaultMisfirePolicy,
        misfireWindowSeconds: input.misfireWindowSeconds ?? 43_200,
        modelProvider: input.modelProvider ?? null,
        modelId: input.modelId ?? null,
        credentialKind: input.credentialKind ?? null,
        credentialId: input.credentialId ?? null,
        reasoningEffort: input.reasoningEffort ?? null,
        enabled: input.enabled ?? true,
        phase: "idle",
        nextRunAtMs: input.nextRunAtMs ?? now + 60_000,
        lastRunAtMs: null,
        consecutiveFailures: 0,
        backoffUntilMs: null,
        pauseReason: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      schedulesMap.set(record.id, record);
      return { ...record };
    },
    async updateSchedule(id, input) {
      const existing = schedulesMap.get(id);
      if (!existing) {
        throw new Error(`Schedule '${id}' not found.`);
      }
      const nextTargetKind = input.targetKind ?? existing.targetKind;
      const nextReflexId =
        nextTargetKind === "reflex"
          ? input.reflexId !== undefined
            ? input.reflexId?.trim() || null
            : existing.reflexId
          : null;
      const updated: ScheduleRecord_Serialize = {
        ...existing,
        name: input.name != null ? input.name.trim() : existing.name,
        prompt: input.prompt != null ? input.prompt.trim() : existing.prompt,
        triggerKind: input.triggerKind ?? existing.triggerKind,
        triggerConfigJson:
          input.triggerConfigJson !== undefined
            ? input.triggerConfigJson
            : existing.triggerConfigJson,
        targetKind: nextTargetKind,
        reflexId: nextReflexId,
        reflexParams:
          nextTargetKind === "reflex" ? (input.reflexParams ?? existing.reflexParams) : {},
        cadenceKind: input.cadenceKind ?? existing.cadenceKind,
        cadenceValue:
          input.cadenceValue != null ? input.cadenceValue.trim() : existing.cadenceValue,
        timezone: input.timezone != null ? input.timezone.trim() : existing.timezone,
        allowWebTools:
          nextTargetKind === "reflex" ? false : (input.allowWebTools ?? existing.allowWebTools),
        capabilityGrants: input.capabilityGrants
          ? input.capabilityGrants.map((g) => ({ ...g, readOnly: g.readOnly ?? true }))
          : existing.capabilityGrants,
        deliveryTargets: input.deliveryTargets
          ? input.deliveryTargets.map((t) =>
              t.kind === "seri-inbox"
                ? {
                    kind: "seri-inbox" as const,
                    desktopNotification: t.desktopNotification ?? true,
                  }
                : {
                    kind: "connector-channel" as const,
                    accountId: t.accountId,
                    connectorId: t.connectorId,
                    targetChatId: t.targetChatId ?? null,
                    targetLabel: t.targetLabel ?? null,
                  },
            )
          : existing.deliveryTargets,
        notifyOnlyOnActionable: input.notifyOnlyOnActionable ?? existing.notifyOnlyOnActionable,
        retentionDays: input.retentionDays ?? existing.retentionDays,
        maxDurationSeconds: input.maxDurationSeconds ?? existing.maxDurationSeconds,
        misfirePolicy: input.misfirePolicy ?? existing.misfirePolicy,
        misfireWindowSeconds: input.misfireWindowSeconds ?? existing.misfireWindowSeconds,
        modelProvider: input.clearModelRoute
          ? null
          : input.modelProvider !== undefined
            ? (input.modelProvider ?? null)
            : existing.modelProvider,
        modelId: input.clearModelRoute
          ? null
          : input.modelId !== undefined
            ? (input.modelId ?? null)
            : existing.modelId,
        credentialKind: input.clearModelRoute
          ? null
          : input.credentialKind !== undefined
            ? (input.credentialKind ?? null)
            : existing.credentialKind,
        credentialId: input.clearModelRoute
          ? null
          : input.credentialId !== undefined
            ? (input.credentialId ?? null)
            : existing.credentialId,
        reasoningEffort: input.clearModelRoute
          ? null
          : input.reasoningEffort !== undefined
            ? (input.reasoningEffort ?? null)
            : existing.reasoningEffort,
        enabled: input.enabled ?? existing.enabled,
        nextRunAtMs: input.nextRunAtMs !== undefined ? input.nextRunAtMs : existing.nextRunAtMs,
        updatedAtMs: nextTimestamp(),
      };
      schedulesMap.set(id, updated);
      return { ...updated };
    },
    async deleteSchedule(id) {
      scheduleRunsById.delete(id);
      return schedulesMap.delete(id);
    },
    async pauseSchedule(id, reason = null) {
      const existing = schedulesMap.get(id);
      if (!existing) {
        throw new Error(`Schedule '${id}' not found.`);
      }
      const updated: ScheduleRecord_Serialize = {
        ...existing,
        enabled: false,
        pauseReason: reason?.trim() ? reason.trim() : "Paused by user",
        updatedAtMs: nextTimestamp(),
      };
      schedulesMap.set(id, updated);
      return { ...updated };
    },
    async resumeSchedule(id) {
      const existing = schedulesMap.get(id);
      if (!existing) {
        throw new Error(`Schedule '${id}' not found.`);
      }
      const now = nextTimestamp();
      const updated: ScheduleRecord_Serialize = {
        ...existing,
        enabled: true,
        consecutiveFailures: 0,
        backoffUntilMs: null,
        pauseReason: null,
        nextRunAtMs: now + 60_000,
        updatedAtMs: now,
      };
      schedulesMap.set(id, updated);
      return { ...updated };
    },
    async runScheduleNow(id) {
      const existing = schedulesMap.get(id);
      if (!existing) {
        throw new Error(`Schedule '${id}' not found.`);
      }
      const targetReflex =
        existing.targetKind === "reflex" && existing.reflexId
          ? previewReflexes.find((r) => r.id === existing.reflexId)
          : undefined;
      const defaultSummary =
        existing.targetKind === "reflex"
          ? `Reflex "${targetReflex?.name ?? existing.name}" completed (${targetReflex?.steps.length ?? 1}/${targetReflex?.steps.length ?? 1} steps, 0 tokens).`
          : `Completed read-only run for "${existing.name}".`;
      const run = seed.onRunScheduleNow
        ? await seed.onRunScheduleNow(id)
        : {
            id: nextId("run"),
            scheduleId: existing.id,
            projectId: existing.projectId,
            sessionId: null,
            status: "ok" as const,
            triggerReason: "manual" as const,
            startedAtMs: nextTimestamp(),
            finishedAtMs: nextTimestamp(),
            summary: defaultSummary,
            error: null,
            inputTokens: 0,
            outputTokens: 0,
            costUsd: 0,
            slotScheduledAtMs: null,
            dedupeHash: null,
            deliveryReceipts: [
              {
                targetLabel: "Seri Inbox",
                connectorId: null,
                delivered: true,
                skippedQuiet: false,
                error: null,
              },
            ],
            wasQuiet: false,
            createdAtMs: nextTimestamp(),
          };
      const prev = scheduleRunsById.get(id) ?? [];
      scheduleRunsById.set(id, [{ ...run }, ...prev]);
      schedulesMap.set(id, {
        ...existing,
        lastRunAtMs: run.finishedAtMs ?? run.startedAtMs,
        updatedAtMs: nextTimestamp(),
      });
      return { ...run };
    },
    async runSchedulePreview(id) {
      const existing = schedulesMap.get(id);
      if (!existing) {
        throw new Error(`Schedule '${id}' not found.`);
      }
      return {
        scheduleId: existing.id,
        status: "ok",
        summary: `Preview result for "${existing.name}".`,
        error: null,
        wasQuiet: false,
        wouldDeliverTo:
          existing.deliveryTargets.length > 0
            ? existing.deliveryTargets.map((t) =>
                t.kind === "seri-inbox"
                  ? "Seri Inbox"
                  : `${t.connectorId} (${t.targetLabel ?? "Direct Message"})`,
              )
            : ["Seri Inbox"],
        sessionId: null,
      };
    },
    async listAutomationCapabilities(projectId) {
      const pid = projectId?.trim() || GENERAL_PROJECT_ID;
      const allAccounts = Array.from(connectorAccounts.values());
      const integrations = connectorDescriptors.map((desc) => {
        const accounts = allAccounts
          .filter((a) => a.connectorId === desc.id)
          .map((a) => ({
            accountId: a.id,
            label: a.label,
            status: a.status,
            enabled: a.enabled,
            pairedOwnerChatId: a.status === "connected" ? "owner-dm-preview" : null,
          }));
        return {
          connectorId: desc.id,
          displayName: desc.displayName,
          category: desc.category,
          summary: desc.tagline,
          supportsReadTools: desc.capabilities.tools,
          supportsDelivery: desc.capabilities.chatChannel,
          accounts,
        };
      });
      const userList = Array.from(userMcpServers.values());
      const userNames = new Set(userList.map((s) => s.name));
      const projectList = (mcpServersByProject.get(pid) ?? []).filter(
        (s) => !userNames.has(s.name),
      );
      const mcpServers = [...userList, ...projectList].map((s) => ({
        serverName: s.name,
        transport: s.transportKind,
        source: s.source,
        approved: s.transportKind === "http" ? true : s.approvedStdio,
        enabled: s.enabled,
      }));
      return { projectId: pid, integrations, mcpServers };
    },
    async draftAutomationFromPrompt(naturalLanguage, activeProjectId) {
      const text = naturalLanguage.trim();
      const lower = text.toLowerCase();
      const isHourly = lower.includes("hour") || lower.includes("hora");
      const isWeekdays = lower.includes("weekday") || lower.includes("lunes a viernes");
      const allowWebTools =
        lower.includes("web") ||
        lower.includes("news") ||
        lower.includes("noticias") ||
        lower.includes("search") ||
        lower.includes("busca");
      const notifyOnlyOnActionable =
        lower.includes("fail") ||
        lower.includes("error") ||
        lower.includes("alert") ||
        lower.includes("si hay");
      const deliveryTargets: ScheduleRecord_Serialize["deliveryTargets"] = [
        { kind: "seri-inbox", desktopNotification: true },
      ];
      const capabilityGrants: ScheduleRecord_Serialize["capabilityGrants"] = [];
      const missingConnections: Array<{ connectorId: string; displayName: string; role: string }> =
        [];
      const allAccounts = Array.from(connectorAccounts.values());
      for (const desc of connectorDescriptors) {
        const matched =
          lower.includes(desc.id.toLowerCase()) ||
          lower.includes(desc.displayName.toLowerCase()) ||
          (desc.id === "whatsapp" && lower.includes("wsp"));
        if (!matched) continue;
        const activeAcc = allAccounts.find((a) => a.connectorId === desc.id && a.enabled);
        if (desc.capabilities.chatChannel) {
          if (activeAcc) {
            deliveryTargets.push({
              kind: "connector-channel",
              accountId: activeAcc.id,
              connectorId: desc.id,
              targetChatId: "owner-dm-preview",
              targetLabel: activeAcc.label,
            });
          } else {
            missingConnections.push({
              connectorId: desc.id,
              displayName: desc.displayName,
              role: "delivery",
            });
          }
        } else if (desc.capabilities.tools) {
          if (activeAcc) {
            capabilityGrants.push({
              kind: "connector-account",
              accountId: activeAcc.id,
              connectorId: desc.id,
              readOnly: true,
            });
          } else {
            missingConnections.push({
              connectorId: desc.id,
              displayName: desc.displayName,
              role: "read",
            });
          }
        }
      }
      return {
        projectId: activeProjectId?.trim() || GENERAL_PROJECT_ID,
        name: text.split(/\s+/).slice(0, 6).join(" ") || "New automation",
        prompt: text,
        cadenceKind: isHourly ? "interval" : "cron",
        cadenceValue: isHourly ? "3600" : isWeekdays ? "0 9 * * 1-5" : "0 9 * * *",
        timezone: "local",
        humanSchedule: isHourly
          ? "Every hour"
          : isWeekdays
            ? "Weekdays at 9:00 AM"
            : "Every day at 9:00 AM",
        allowWebTools,
        capabilityGrants,
        deliveryTargets,
        notifyOnlyOnActionable,
        missingConnections,
      };
    },
    async cancelScheduleRun() {
      return false;
    },
    async promoteAutomationSession(sessionId) {
      const existing = sessions.get(sessionId);
      if (existing) {
        return { ...existing };
      }
      const now = nextTimestamp();
      const created: SessionSummary_Serialize = {
        id: sessionId,
        projectId: GENERAL_PROJECT_ID,
        parentSessionId: null,
        forkFromSeq: null,
        title: "Automation Run",
        modelProvider: null,
        modelId: null,
        credentialKind: null,
        reasoningEffort: null,
        agentName: null,
        systemPromptOverride: null,
        credentialId: null,
        workspaceMode: "inherit",
        worktreePath: null,
        worktreeBranch: null,
        executionDeviceId: null,
        executionSshHost: null,
        isolationMode: "local-checkout",
        agentState: "idle",
        unreadMailCount: 0,
        runtimeKind: "native",
        acpAgentId: null,
        acpSessionId: null,
        integrationThread: null,
        pinned: false,
        archived: false,
        markedUnread: false,
        sortOrder: null,
        lastMessageAtMs: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(sessionId, created);
      return { ...created };
    },
    async listScheduleRuns(scheduleId, limit = 50) {
      const list = scheduleRunsById.get(scheduleId) ?? [];
      const capped = limit && limit > 0 ? list.slice(0, limit) : list;
      return capped.map((r) => ({ ...r }));
    },
    async listProjectHooks(projectId) {
      return (projectHooksByProject.get(projectId) ?? []).map((h) => ({
        ...h,
        files: h.files.map((f) => ({ ...f })),
      }));
    },
    async approveHooksDir(projectId, dirPath) {
      if (seed.onApproveHooksDir) {
        const updated = await seed.onApproveHooksDir(projectId, dirPath);
        const list = projectHooksByProject.get(projectId) ?? [];
        projectHooksByProject.set(
          projectId,
          list.map((h) => (h.dirPath === dirPath ? { ...updated } : h)),
        );
        return { ...updated, files: updated.files.map((f) => ({ ...f })) };
      }
      const list = projectHooksByProject.get(projectId) ?? [];
      const target = list.find((h) => h.dirPath === dirPath);
      if (!target) {
        throw new Error(`Hook directory '${dirPath}' not found.`);
      }
      const approvedAt = nextTimestamp();
      const updated: HooksTrustStatusView_Serialize = {
        ...target,
        status: "trusted",
        approvedAggregateSha256: target.currentAggregateSha256,
        approvedAtMs: approvedAt,
        files: target.files
          .filter((f) => f.changeKind !== "removed")
          .map((f) => ({
            ...f,
            approvedSha256: f.sha256,
            changeKind: "unchanged",
          })),
      };
      projectHooksByProject.set(
        projectId,
        list.map((h) => (h.dirPath === dirPath ? updated : h)),
      );
      return { ...updated, files: updated.files.map((f) => ({ ...f })) };
    },
    async revokeHooksDir(projectId, dirPath) {
      if (seed.onRevokeHooksDir) {
        const revoked = await seed.onRevokeHooksDir(projectId, dirPath);
        if (revoked) {
          const list = projectHooksByProject.get(projectId) ?? [];
          projectHooksByProject.set(
            projectId,
            list.map((h) =>
              h.dirPath === dirPath
                ? { ...h, status: "untrusted", approvedAggregateSha256: null, approvedAtMs: null }
                : h,
            ),
          );
        }
        return revoked;
      }
      const list = projectHooksByProject.get(projectId) ?? [];
      const found = list.some((h) => h.dirPath === dirPath);
      if (!found) {
        return false;
      }
      projectHooksByProject.set(
        projectId,
        list.map((h) =>
          h.dirPath === dirPath
            ? {
                ...h,
                status: "untrusted",
                approvedAggregateSha256: null,
                approvedAtMs: null,
                files: h.files.map((f) => ({
                  ...f,
                  approvedSha256: null,
                  changeKind: "added",
                })),
              }
            : h,
        ),
      );
      return true;
    },
    async runDiagnostics() {
      const checks = previewDiagnosticsChecks?.map((c) => ({ ...c, details: [...c.details] })) ?? [
        {
          id: "sqlite-integrity",
          title: "SQLite & FTS5 Integrity",
          status: "ok" as const,
          summary: "Foreign keys and FTS5 index verified clean.",
          details: ["PRAGMA foreign_key_check: 0 issues", "FTS5 integrity-check: ok"],
          actionHint: null,
        },
        {
          id: "credentials",
          title: "OS Keychain & Credentials",
          status:
            apiKeySlots.size > 0 || externalRuntimes.some((r) => r.authenticated)
              ? ("ok" as const)
              : ("info" as const),
          summary:
            apiKeySlots.size > 0 || externalRuntimes.some((r) => r.authenticated)
              ? `${apiKeySlots.size} API key account(s), ${externalRuntimes.reduce((acc, r) => acc + r.accounts.filter((a) => a.authenticated).length, 0)} subscription account(s) configured.`
              : "No cloud API keys or subscriptions configured yet.",
          details: [],
          actionHint: null,
        },
        {
          id: "secret-scan",
          title: "Residual Secret Scan",
          status: previewSecretScan.totalHits > 0 ? ("warn" as const) : ("ok" as const),
          summary:
            previewSecretScan.totalHits > 0
              ? `${previewSecretScan.totalHits} potential residual secret hit(s) detected.`
              : "No residual secrets detected in SQLite or memory files.",
          details: [],
          actionHint: previewSecretScan.totalHits > 0 ? "Run Scrub & VACUUM" : null,
        },
      ];
      return {
        checkedAtMs: nextTimestamp(),
        checks,
        storage: { ...previewStorageFootprint },
        secretScan: {
          ...previewSecretScan,
          findingsByKind: { ...previewSecretScan.findingsByKind },
        },
      };
    },
    async runStorageGc() {
      if (seed.onRunStorageGc) {
        return seed.onRunStorageGc();
      }
      const before = { ...previewStorageFootprint };
      const reclaimedCheckpoints = Math.floor(before.checkpointsBytes / 2);
      const after = {
        dbBytes: before.dbBytes,
        artifactsBytes: before.artifactsBytes,
        checkpointsBytes: before.checkpointsBytes - reclaimedCheckpoints,
        totalBytes: before.totalBytes - reclaimedCheckpoints,
      };
      previewStorageFootprint = after;
      return {
        deletedBlobs: reclaimedCheckpoints > 0 ? 3 : 0,
        deletedArtifacts: 0,
        deletedScheduleRuns: 1,
        reclaimedBytes: reclaimedCheckpoints,
        footprintBefore: before,
        footprintAfter: after,
      };
    },
    async runSecretScrub() {
      if (seed.onRunSecretScrub) {
        const report = await seed.onRunSecretScrub();
        previewSecretScan = {
          dbMessagesAffected: 0,
          dbRecapsAffected: 0,
          memoryFilesAffected: 0,
          totalHits: 0,
          findingsByKind: {},
        };
        if (previewDiagnosticsChecks) {
          previewDiagnosticsChecks = previewDiagnosticsChecks.map((c) =>
            c.id === "secret-scan"
              ? {
                  ...c,
                  status: "ok",
                  summary: "No residual secrets detected in SQLite or memory files.",
                  actionHint: null,
                }
              : c,
          );
        }
        return report;
      }
      const report: SecretScrubReport = {
        messagesScrubbed: previewSecretScan.dbMessagesAffected,
        recapsScrubbed: previewSecretScan.dbRecapsAffected,
        memoryFilesScrubbed: previewSecretScan.memoryFilesAffected,
        totalHitsCleaned: previewSecretScan.totalHits,
        findingsByKind: { ...previewSecretScan.findingsByKind },
      };
      previewSecretScan = {
        dbMessagesAffected: 0,
        dbRecapsAffected: 0,
        memoryFilesAffected: 0,
        totalHits: 0,
        findingsByKind: {},
      };
      if (previewDiagnosticsChecks) {
        previewDiagnosticsChecks = previewDiagnosticsChecks.map((c) =>
          c.id === "secret-scan"
            ? {
                ...c,
                status: "ok",
                summary: "No residual secrets detected in SQLite or memory files.",
                actionHint: null,
              }
            : c,
        );
      }
      return report;
    },
    async getTrajectoryConfig() {
      return { ...trajectoryConfig };
    },
    async setTrajectoryConfig(config) {
      trajectoryConfig = {
        enabled: config.enabled,
        retentionDays: Math.min(365, Math.max(1, Math.round(config.retentionDays))),
      };
      return { ...trajectoryConfig };
    },
    async getTrajectoryStats() {
      return {
        ...trajectoryStats,
        byTier: trajectoryStats.byTier.map((t) => ({ ...t })),
      };
    },
    async exportTrajectoriesJsonl() {
      return seed.trajectoryJsonl ?? "";
    },
    async clearTrajectories() {
      const deleted = trajectoryStats.eventCount;
      trajectoryStats = {
        eventCount: 0,
        sessionCount: 0,
        oldestEventMs: null,
        newestEventMs: null,
        byTier: [],
      };
      return deleted;
    },
    async getDesktopPreferences() {
      return { ...desktopPreferences };
    },
    async updateDesktopPreferences(preferences) {
      desktopPreferences = {
        notificationsEnabled: preferences.notificationsEnabled,
        trayEnabled: preferences.trayEnabled ?? desktopPreferences.trayEnabled,
        autostartEnabled: preferences.autostartEnabled ?? desktopPreferences.autostartEnabled,
        quickLauncherShortcut: preferences.quickLauncherShortcut ?? null,
        autoUpdateOnStartup:
          preferences.autoUpdateOnStartup ?? desktopPreferences.autoUpdateOnStartup,
        autoResumeInterruptedTasks:
          preferences.autoResumeInterruptedTasks ?? desktopPreferences.autoResumeInterruptedTasks,
      };
      return { ...desktopPreferences };
    },
    async getRecoveryState(): Promise<RecoveryStateSnapshot_Serialize> {
      return {
        tasks: recoveryTasks.map((task) => ({ ...task })),
        wakeLockActive,
      };
    },
    async resumeRecoveryTask(taskId): Promise<RecoveryStateSnapshot_Serialize> {
      recoveryTasks = recoveryTasks.map((task) =>
        task.id === taskId ? { ...task, status: "resuming", reason: "Resuming task" } : task,
      );
      return {
        tasks: recoveryTasks.map((task) => ({ ...task })),
        wakeLockActive,
      };
    },
    async dismissRecoveryTask(taskId): Promise<RecoveryStateSnapshot_Serialize> {
      recoveryTasks = recoveryTasks.filter((task) => task.id !== taskId);
      return {
        tasks: recoveryTasks.map((task) => ({ ...task })),
        wakeLockActive,
      };
    },
    async listBackgroundProcesses(): Promise<BackgroundProcessSummary_Serialize[]> {
      return backgroundProcesses.map((proc) => ({ ...proc }));
    },
    async getBackgroundProcessLogs(processId): Promise<BackgroundProcessLogsView_Serialize> {
      const found = backgroundProcesses.find((p) => p.id === processId);
      if (!found) {
        throw new Error(`Background process '${processId}' not found.`);
      }
      return {
        summary: { ...found },
        logs: found.tailPreview,
        truncated: false,
      };
    },
    async stopBackgroundProcess(processId): Promise<BackgroundProcessSummary_Serialize[]> {
      backgroundProcesses = backgroundProcesses.map((proc) =>
        proc.id === processId ? { ...proc, status: "stopped", finishedAtMs: Date.now() } : proc,
      );
      return backgroundProcesses.map((proc) => ({ ...proc }));
    },
    async dismissBackgroundProcess(processId): Promise<BackgroundProcessSummary_Serialize[]> {
      backgroundProcesses = backgroundProcesses.filter((proc) => proc.id !== processId);
      return backgroundProcesses.map((proc) => ({ ...proc }));
    },
    async checkForUpdates() {
      if (seed.onCheckForUpdates) {
        return seed.onCheckForUpdates();
      }
      if (seed.updateCheckResult) {
        return { ...seed.updateCheckResult };
      }
      return {
        status: "up-to-date",
        currentVersion: info.version,
        latestVersion: info.version,
        notes: "You are running the latest version.",
      };
    },
    async installAvailableUpdate() {
      if (seed.onInstallAvailableUpdate) {
        return seed.onInstallAvailableUpdate();
      }
      if (seed.updateCheckResult?.status === "available") {
        return {
          installed: true,
          version: seed.updateCheckResult.latestVersion ?? info.version,
          restartRequired: true,
          message: null,
        };
      }
      return {
        installed: false,
        version: null,
        restartRequired: false,
        message: "Seri is already up to date.",
      };
    },
    async relaunchApp() {
      if (seed.onRelaunchApp) {
        await seed.onRelaunchApp();
      }
    },
    async finishStartup() {},
    async getWebSearchConfig() {
      return { ...webSearchConfig };
    },
    async saveWebSearchConfig(input) {
      const provider = input.provider.trim().toLowerCase();
      if (!["duckduckgo", "tavily", "brave", "searxng"].includes(provider)) {
        throw new Error(`Unsupported web search provider '${provider}'.`);
      }
      let searxngUrl = webSearchConfig.searxngUrl;
      if (input.searxngUrl !== undefined) {
        const trimmed = input.searxngUrl?.trim() ?? "";
        if (trimmed.length === 0) {
          searxngUrl = null;
        } else {
          let parsed: URL;
          try {
            parsed = new URL(trimmed);
          } catch {
            throw new Error("Invalid SearXNG URL.");
          }
          if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
            throw new Error("SearXNG URL must be an http(s) URL with a host.");
          }
          searxngUrl = trimmed.replace(/\/+$/, "");
        }
      }
      if (provider === "searxng" && !searxngUrl) {
        throw new Error("SearXNG URL is required when SearXNG is selected.");
      }

      let hasTavilyKey = webSearchConfig.hasTavilyKey;
      let hasBraveKey = webSearchConfig.hasBraveKey;
      if (provider === "tavily" && input.apiKey !== undefined && input.apiKey !== null) {
        hasTavilyKey = input.apiKey.trim().length > 0;
      }
      if (provider === "brave" && input.apiKey !== undefined && input.apiKey !== null) {
        hasBraveKey = input.apiKey.trim().length > 0;
      }

      webSearchConfig = {
        provider,
        searxngUrl,
        hasTavilyKey,
        hasBraveKey,
      };
      return { ...webSearchConfig };
    },
    async getSubagentRoleRoutes() {
      return { routes: subagentRoleRoutes.routes.map((r) => ({ ...r })) };
    },
    async saveSubagentRoleRoutes(input) {
      const byRole = new Map<string, string>();
      for (const entry of input.routes) {
        const role = entry.role.trim().toLowerCase();
        if (!role) {
          throw new Error("Subagent role cannot be empty.");
        }
        const modelSpec = entry.modelSpec.trim();
        if (!modelSpec || modelSpec.toLowerCase() === "inherit") {
          byRole.delete(role);
        } else {
          byRole.set(role, modelSpec);
        }
      }
      subagentRoleRoutes = {
        routes: Array.from(byRole.entries())
          .sort(([a], [b]) => a.localeCompare(b))
          .map(([role, modelSpec]) => ({ role, modelSpec })),
      };
      return { routes: subagentRoleRoutes.routes.map((r) => ({ ...r })) };
    },
    async listExternalRuntimes() {
      return externalRuntimes.map(cloneExternalRuntime);
    },
    async refreshExternalRuntimeModels(runtimeId, accountId = null) {
      const rt = findExternalRuntime(runtimeId);
      if (!rt.binaryFound) {
        throw new Error(`${rt.displayName} CLI was not found. ${rt.installHint}`);
      }
      const fallbackModels: Record<string, CatalogModel_Serialize[]> = {
        codex: [
          {
            providerId: "codex-app-server",
            modelId: "gpt-5.4",
            displayName: "GPT-5.4",
            credentialKind: "subscription",
            contextWindow: 272_000,
            maxOutputTokens: 128_000,
            supportsToolCalling: true,
            supportsVision: true,
            reasoning: { type: "effort", values: ["low", "medium", "high", "max"] },
            pricing: null,
            contextTiers: [],
            speedTiers: [],
            modelTier: "frontier",
          },
        ],
        "grok-build": [
          {
            providerId: "grok-acp",
            modelId: "grok-4.7",
            displayName: "Grok 4.7",
            credentialKind: "subscription",
            contextWindow: 256_000,
            maxOutputTokens: 65_536,
            supportsToolCalling: true,
            supportsVision: true,
            reasoning: { type: "toggle" },
            pricing: null,
            contextTiers: [],
            speedTiers: [],
            modelTier: "frontier",
          },
        ],
        antigravity: [
          {
            providerId: "antigravity-acp",
            modelId: "gemini-3.1-pro",
            displayName: "Gemini 3.1 Pro",
            credentialKind: "subscription",
            contextWindow: 1_000_000,
            maxOutputTokens: 65_536,
            supportsToolCalling: true,
            supportsVision: true,
            reasoning: { type: "toggle" },
            pricing: null,
            contextTiers: [],
            speedTiers: [],
            modelTier: "frontier",
          },
        ],
        "gemini-cli": [
          {
            providerId: "gemini-acp",
            modelId: "gemini-2.5-pro",
            displayName: "Gemini 2.5 Pro",
            credentialKind: "subscription",
            contextWindow: 1_000_000,
            maxOutputTokens: 65_536,
            supportsToolCalling: true,
            supportsVision: true,
            reasoning: { type: "none" },
            pricing: null,
            contextTiers: [],
            speedTiers: [],
            modelTier: "frontier",
          },
        ],
        kiro: [
          {
            providerId: "kiro-acp",
            modelId: "kiro-auto",
            displayName: "Kiro Auto",
            credentialKind: "subscription",
            contextWindow: 200_000,
            maxOutputTokens: 32_768,
            supportsToolCalling: true,
            supportsVision: true,
            reasoning: { type: "none" },
            pricing: null,
            contextTiers: [],
            speedTiers: [],
            modelTier: "standard",
          },
        ],
        "qwen-code": [
          {
            providerId: "qwen-acp",
            modelId: "qwen3-coder-plus",
            displayName: "Qwen3 Coder Plus",
            credentialKind: "subscription",
            contextWindow: 256_000,
            maxOutputTokens: 32_768,
            supportsToolCalling: true,
            supportsVision: true,
            reasoning: { type: "none" },
            pricing: null,
            contextTiers: [],
            speedTiers: [],
            modelTier: "standard",
          },
        ],
        opencode: [
          {
            providerId: "opencode-acp",
            modelId: "opencode-default",
            displayName: "OpenCode Default",
            credentialKind: "subscription",
            contextWindow: 256_000,
            maxOutputTokens: 32_768,
            supportsToolCalling: true,
            supportsVision: true,
            reasoning: { type: "none" },
            pricing: null,
            contextTiers: [],
            speedTiers: [],
            modelTier: "standard",
          },
        ],
        "claude-cli": [
          {
            providerId: "claude-cli",
            modelId: "claude-sonnet-4-6",
            displayName: "Claude Sonnet 4.6",
            credentialKind: "subscription",
            contextWindow: 200_000,
            maxOutputTokens: 32_768,
            supportsToolCalling: true,
            supportsVision: true,
            reasoning: { type: "none" },
            pricing: null,
            contextTiers: [],
            speedTiers: [],
            modelTier: "frontier",
          },
        ],
      };
      const existingSeed = seed.externalRuntimeModels?.[runtimeId];
      const nextModels =
        existingSeed && existingSeed.length > 0
          ? existingSeed.map((m) => ({ ...m }))
          : fallbackModels[runtimeId]
            ? fallbackModels[runtimeId].map((m) => ({ ...m }))
            : rt.isCustom
              ? [
                  {
                    providerId: rt.providerId,
                    modelId: "default",
                    displayName: rt.displayName,
                    credentialKind: "subscription" as const,
                    contextWindow: 200_000,
                    maxOutputTokens: 32_768,
                    supportsToolCalling: true,
                    supportsVision: true,
                    reasoning: { type: "none" as const },
                    pricing: null,
                    contextTiers: [],
                    speedTiers: [],
                    modelTier: "standard" as const,
                  },
                ]
              : [];
      externalRuntimeModels.set(runtimeId, nextModels);
      const targetAccount =
        (accountId ? rt.accounts.find((a) => a.id === accountId) : null) ??
        rt.accounts.find((a) => a.isDefault) ??
        rt.accounts[0];
      if (targetAccount) {
        targetAccount.authenticated = true;
        targetAccount.running = true;
        targetAccount.lastError = null;
      }
      rt.running = true;
      rt.authenticated = rt.accounts.some((a) => a.authenticated);
      rt.cachedModelCount = nextModels.length;
      rt.lastError = null;
      return nextModels;
    },
    async startExternalRuntimeLogin(runtimeId, accountId = null, _forceReauth = null) {
      const rt = findExternalRuntime(runtimeId);
      if (!rt.binaryFound) {
        throw new Error(`${rt.displayName} CLI was not found. ${rt.installHint}`);
      }
      const targetAccount =
        (accountId ? rt.accounts.find((a) => a.id === accountId) : null) ??
        rt.accounts.find((a) => a.isDefault) ??
        rt.accounts[0];
      if (!targetAccount) {
        throw new Error(`No account found for ${rt.displayName}.`);
      }
      const models = await this.refreshExternalRuntimeModels(runtimeId, targetAccount.id);
      if (runtimeId === "codex" && !targetAccount.email) {
        targetAccount.email = `${targetAccount.label.toLowerCase().replace(/\s+/g, ".")}@example.com`;
        targetAccount.planType = "plus";
      }
      return {
        authenticated: true,
        accountId: targetAccount.id,
        status: cloneExternalRuntime(rt),
        message: `Connected ${rt.displayName} (${targetAccount.label}). Loaded ${models.length} model(s).`,
      };
    },
    async addExternalRuntimeAccount(runtimeId, label) {
      const rt = findExternalRuntime(runtimeId);
      if (!rt.supportsMultipleAccounts) {
        throw new Error(
          `${rt.displayName} uses a single machine-wide login and does not support multiple simultaneous accounts yet.`,
        );
      }
      const trimmed = label.trim();
      if (!trimmed) {
        throw new Error("Account label cannot be empty.");
      }
      if (rt.accounts.some((a) => a.label.toLowerCase() === trimmed.toLowerCase())) {
        throw new Error(`An account labeled '${trimmed}' already exists for ${rt.displayName}.`);
      }
      rt.accounts.push({
        id: nextId(`ext-${runtimeId}`),
        runtimeId,
        label: trimmed,
        email: null,
        planType: null,
        authenticated: false,
        isDefault: rt.accounts.length === 0,
        usesDefaultHome: false,
        running: false,
        lastError: null,
        createdAtMs: nextTimestamp(),
      });
      return cloneExternalRuntime(rt);
    },
    async renameExternalRuntimeAccount(runtimeId, accountId, label) {
      const rt = findExternalRuntime(runtimeId);
      const trimmed = label.trim();
      if (!trimmed) {
        throw new Error("Account label cannot be empty.");
      }
      const acc = rt.accounts.find((a) => a.id === accountId);
      if (!acc) {
        throw new Error(`Account '${accountId}' not found for ${rt.displayName}.`);
      }
      acc.label = trimmed;
      return cloneExternalRuntime(rt);
    },
    async setDefaultExternalRuntimeAccount(runtimeId, accountId) {
      const rt = findExternalRuntime(runtimeId);
      if (!rt.accounts.some((a) => a.id === accountId)) {
        throw new Error(`Account '${accountId}' not found for ${rt.displayName}.`);
      }
      for (const acc of rt.accounts) {
        acc.isDefault = acc.id === accountId;
      }
      return cloneExternalRuntime(rt);
    },
    async removeExternalRuntimeAccount(runtimeId, accountId) {
      const rt = findExternalRuntime(runtimeId);
      const idx = rt.accounts.findIndex((a) => a.id === accountId);
      if (idx < 0) {
        throw new Error(`Account '${accountId}' not found for ${rt.displayName}.`);
      }
      rt.accounts.splice(idx, 1);
      if (rt.accounts.length === 0) {
        rt.accounts.push({
          id: "default",
          runtimeId,
          label: rt.supportsMultipleAccounts ? "Personal" : "Default",
          email: null,
          planType: null,
          authenticated: false,
          isDefault: true,
          usesDefaultHome: true,
          running: false,
          lastError: null,
          createdAtMs: nextTimestamp(),
        });
      } else if (!rt.accounts.some((a) => a.isDefault)) {
        const first = rt.accounts[0];
        if (first) {
          first.isDefault = true;
        }
      }
      rt.authenticated = rt.accounts.some((a) => a.authenticated);
      if (!rt.authenticated) {
        externalRuntimeModels.delete(runtimeId);
        rt.cachedModelCount = 0;
        rt.running = false;
      }
      return cloneExternalRuntime(rt);
    },
    async setExternalRuntimeBinaryPath(runtimeId, path) {
      const rt = findExternalRuntime(runtimeId);
      const trimmed = path?.trim() || null;
      const seeded = seed.externalRuntimes?.find((r) => r.runtimeId === runtimeId);
      rt.customBinaryPath = trimmed;
      rt.binaryFound = Boolean(trimmed || seeded?.binaryFound);
      rt.binaryPath = trimmed ?? seeded?.binaryPath ?? null;
      rt.version = trimmed ? `${runtimeId} 1.0.0` : (seeded?.version ?? null);
      rt.lastError = null;
      return cloneExternalRuntime(rt);
    },
    async testCustomAcpAgent(input) {
      const name = input.displayName.trim();
      const command = input.command.trim();
      if (name.length < 2) {
        throw new Error("Custom ACP agent name must be at least 2 characters.");
      }
      if (!command) {
        throw new Error("Custom ACP command cannot be empty.");
      }
      if (/^(sh|bash|zsh|cmd|cmd\.exe|powershell|powershell\.exe|pwsh|pwsh\.exe)$/i.test(command)) {
        throw new Error("Shell wrappers are not allowed as a Custom ACP command.");
      }
      const slug = name
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-|-$/g, "");
      const runtimeId = `custom-acp:${slug}`;
      return {
        ok: true,
        slug,
        runtimeId,
        binaryPath: command,
        protocolVersion: 1,
        agentName: name,
        agentVersion: "1.0.0",
        message: `ACP handshake succeeded with ${name} v1.0.0 (protocol v1).`,
      };
    },
    async addCustomAcpAgent(input) {
      const check = await this.testCustomAcpAgent(input);
      if (externalRuntimes.some((r) => r.runtimeId === check.runtimeId)) {
        throw new Error(`Custom ACP agent '${check.runtimeId}' already exists.`);
      }
      const envVar = input.isolationEnvVar?.trim() || null;
      const created: ExternalRuntimeStatus_Serialize = {
        runtimeId: check.runtimeId,
        providerId: check.runtimeId,
        displayName: input.displayName.trim(),
        vendorName: "Custom ACP",
        protocol: "acp-stdio",
        protocolBadge: "Custom ACP",
        supportsMultipleAccounts: Boolean(envVar),
        isolationEnvVar: envVar,
        isCustom: true,
        customCommand: input.command.trim(),
        customArgs: [...input.args],
        legalNotice: null,
        binaryFound: true,
        binaryPath: input.command.trim(),
        customBinaryPath: null,
        version: null,
        running: false,
        authenticated: false,
        authMethods: [],
        cachedModelCount: 0,
        lastError: null,
        installHint: `Ensure \`${input.command.trim()}\` is installed.`,
        loginCliCommand: [input.command.trim(), ...input.args].join(" "),
        docsUrl: "https://agentclientprotocol.com/",
        accounts: [
          {
            id: "default",
            runtimeId: check.runtimeId,
            label: envVar ? "Personal" : "System account",
            email: null,
            planType: null,
            authenticated: false,
            isDefault: true,
            usesDefaultHome: true,
            running: false,
            lastError: null,
            createdAtMs: nextTimestamp(),
          },
        ],
      };
      externalRuntimes.push(created);
      return cloneExternalRuntime(created);
    },
    async removeCustomAcpAgent(runtimeId) {
      const idx = externalRuntimes.findIndex((r) => r.runtimeId === runtimeId && r.isCustom);
      if (idx < 0) {
        throw new Error(`Custom ACP agent '${runtimeId}' not found.`);
      }
      externalRuntimes.splice(idx, 1);
      externalRuntimeModels.delete(runtimeId);
      return externalRuntimes.map(cloneExternalRuntime);
    },
    async getLspStatus() {
      return {
        ...lspStatus,
        servers: lspStatus.servers.map((s) => ({ ...s })),
      };
    },
    async updateLspConfig(config) {
      const overrides = config.binaryOverrides ?? {};
      const nextServers = lspStatus.servers.map((server) => {
        const raw = overrides[server.language as LspLanguage];
        const trimmed = typeof raw === "string" && raw.trim().length > 0 ? raw.trim() : null;
        return {
          ...server,
          customBinaryPath: trimmed,
          binaryFound: Boolean(trimmed || server.binaryPath),
          binaryPath: trimmed ?? server.binaryPath,
          activeInstances: config.enabled ? server.activeInstances : 0,
        };
      });
      lspStatus = {
        ...lspStatus,
        enabled: config.enabled,
        autoDiagnostics: config.autoDiagnostics,
        activeServerCount: config.enabled
          ? nextServers.reduce((acc, s) => acc + s.activeInstances, 0)
          : 0,
        servers: nextServers,
      };
      return {
        ...lspStatus,
        servers: lspStatus.servers.map((s) => ({ ...s })),
      };
    },
    async getBrowserRuntimeStatus() {
      return {
        ...browserStatus,
        activeSessions: browserStatus.activeSessions.map((s) => ({ ...s })),
      };
    },
    async updateBrowserConfig(config) {
      const trimmed = config.customBinaryPath?.trim() || null;
      const profileMode = config.profileMode ?? browserStatus.profileMode;
      browserStatus = {
        ...browserStatus,
        enabled: config.enabled,
        headless: config.headless,
        allowLocalhost: config.allowLocalhost,
        profileMode,
        customBinaryPath: trimmed,
        binaryFound: Boolean(trimmed || seed.browserStatus?.binaryFound !== false),
        binaryPath:
          trimmed ??
          seed.browserStatus?.binaryPath ??
          "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
        browserKind: trimmed ? "custom" : (seed.browserStatus?.browserKind ?? "edge"),
        activeSessions:
          config.enabled && profileMode === browserStatus.profileMode
            ? browserStatus.activeSessions
            : [],
      };
      return {
        ...browserStatus,
        activeSessions: browserStatus.activeSessions.map((s) => ({ ...s })),
      };
    },
    async clearBrowserProfileData() {
      browserStatus = {
        ...browserStatus,
        persistentProfileHasData: false,
        activeSessions: [],
      };
      return {
        ...browserStatus,
        activeSessions: [],
      };
    },
    async closeSessionBrowser(sessionId) {
      browserStatus = {
        ...browserStatus,
        activeSessions: browserStatus.activeSessions.filter((s) => s.sessionId !== sessionId),
      };
      return {
        ...browserStatus,
        activeSessions: browserStatus.activeSessions.map((s) => ({ ...s })),
      };
    },
    async startBrowserScreencast(sessionId, maxWidth, maxHeight): Promise<BrowserViewportState> {
      const active = browserStatus.activeSessions.find((s) => s.sessionId === sessionId);
      return {
        sessionId,
        url: active?.currentUrl ?? "https://example.com",
        title: active?.title ?? "Preview Browser",
        canGoBack: false,
        canGoForward: false,
        viewportWidth: maxWidth ?? 1280,
        viewportHeight: maxHeight ?? 800,
        streaming: true,
      };
    },
    async stopBrowserScreencast(_sessionId) {
      // No-op in preview mode.
    },
    async browserNavigateUrl(sessionId, url): Promise<BrowserViewportState> {
      browserStatus = {
        ...browserStatus,
        activeSessions: browserStatus.activeSessions.map((s) =>
          s.sessionId === sessionId ? { ...s, currentUrl: url } : s,
        ),
      };
      return {
        sessionId,
        url,
        title: url,
        canGoBack: true,
        canGoForward: false,
        viewportWidth: 1280,
        viewportHeight: 800,
        streaming: true,
      };
    },
    async browserNavigateHistory(
      sessionId,
      _direction: BrowserNavDirection,
    ): Promise<BrowserViewportState> {
      const active = browserStatus.activeSessions.find((s) => s.sessionId === sessionId);
      return {
        sessionId,
        url: active?.currentUrl ?? "https://example.com",
        title: active?.title ?? "Preview Browser",
        canGoBack: false,
        canGoForward: false,
        viewportWidth: 1280,
        viewportHeight: 800,
        streaming: true,
      };
    },
    async browserDispatchInput(_sessionId, _event) {
      // No-op in preview mode.
    },
    async browserResizeViewport(sessionId, width, height): Promise<BrowserViewportState> {
      const active = browserStatus.activeSessions.find((s) => s.sessionId === sessionId);
      return {
        sessionId,
        url: active?.currentUrl ?? "https://example.com",
        title: active?.title ?? "Preview Browser",
        canGoBack: false,
        canGoForward: false,
        viewportWidth: width,
        viewportHeight: height,
        streaming: true,
      };
    },
    async compileReflexFromSession(sessionId) {
      const session = sessions.get(sessionId);
      if (!session) {
        throw new Error(`Session '${sessionId}' not found.`);
      }
      const sessionMsgs = messages.filter((m) => m.sessionId === sessionId);
      const steps: CompiledReflexDraft_Serialize["steps"] = [];
      let idx = 0;
      for (const msg of sessionMsgs) {
        for (const part of msg.parts ?? []) {
          if (part.type === "toolCall") {
            idx += 1;
            steps.push({
              id: `step-${idx}`,
              label: `Run ${part.name}`,
              toolName: part.name,
              argumentsJson: part.argumentsJson,
              assertions: part.name === "shell" ? [{ kind: "exit-code-zero", value: null }] : [],
              continueOnError: false,
            });
          }
        }
      }
      if (steps.length === 0) {
        steps.push({
          id: "step-1",
          label: "Run workspace verification",
          toolName: "shell",
          argumentsJson: JSON.stringify({ command: "git status --short" }),
          assertions: [{ kind: "exit-code-zero", value: null }],
          continueOnError: false,
        });
      }
      return {
        projectId: session.projectId,
        sourceSessionId: session.id,
        name: session.title || "Compiled Reflex",
        description: `Compiled deterministic workflow with ${steps.length} step(s).`,
        params: [],
        steps,
        skippedSteps: 0,
        allowSelfHeal: true,
      };
    },
    async listReflexes(projectId) {
      const list = projectId
        ? previewReflexes.filter((r) => r.projectId === projectId)
        : previewReflexes;
      return list.map((r) => ({ ...r, params: [...r.params], steps: [...r.steps] }));
    },
    async saveReflex(input) {
      const now = Date.now();
      const normalizedSteps = input.steps.map((s) => ({
        ...s,
        assertions: s.assertions.map((a) => ({ kind: a.kind, value: a.value ?? null })),
      }));
      if (input.id) {
        const existing = previewReflexes.find((r) => r.id === input.id);
        if (!existing) throw new Error(`Reflex '${input.id}' not found.`);
        existing.name = input.name;
        existing.description = input.description;
        existing.params = [...input.params];
        existing.steps = normalizedSteps;
        existing.allowSelfHeal = input.allowSelfHeal;
        existing.version += 1;
        existing.updatedAtMs = now;
        return { ...existing };
      }
      const created: ReflexRecord_Serialize = {
        id: nextId("reflex"),
        projectId: input.projectId,
        name: input.name,
        description: input.description,
        sourceSessionId: input.sourceSessionId ?? null,
        params: [...input.params],
        steps: normalizedSteps,
        allowSelfHeal: input.allowSelfHeal,
        version: 1,
        runCount: 0,
        lastRunAtMs: null,
        lastStatus: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      previewReflexes.unshift(created);
      return { ...created };
    },
    async deleteReflex(id) {
      const before = previewReflexes.length;
      const idx = previewReflexes.findIndex((r) => r.id === id);
      if (idx >= 0) {
        previewReflexes.splice(idx, 1);
      }
      delete previewReflexRuns[id];
      return previewReflexes.length < before;
    },
    async runReflex(input) {
      const reflex = previewReflexes.find((r) => r.id === input.reflexId);
      if (!reflex) throw new Error(`Reflex '${input.reflexId}' not found.`);
      const now = Date.now();
      const stepResults = reflex.steps.map((step) => ({
        stepId: step.id,
        label: step.label,
        toolName: step.toolName,
        status: "passed" as const,
        durationMs: 18,
        tokensUsed: 0,
        healed: false,
        healReason: null,
        repairedArgumentsJson: null,
        assertionSummary: "Verified (exit=0)",
        outputPreview: "ok",
        error: null,
      }));
      const isCow = input.isolation === "overlay-cow";
      const overlay: ReflexOverlaySummary | null = isCow
        ? seed.reflexCowOverlayPreview
          ? {
              ...seed.reflexCowOverlayPreview,
              files: seed.reflexCowOverlayPreview.files.map((f) => ({ ...f })),
            }
          : {
              status: "pending",
              filesChanged: 1,
              additions: 2,
              deletions: 1,
              files: [
                {
                  path: "README.md",
                  additions: 2,
                  deletions: 1,
                  unifiedDiff:
                    "--- README.md\n+++ README.md\n@@ -1,1 +1,2 @@\n-# Old\n+# Updated\n+Preview change\n",
                },
              ],
            }
        : null;
      const run: ReflexRunRecord_Serialize = {
        id: nextId("reflex-run"),
        reflexId: reflex.id,
        projectId: reflex.projectId,
        status: "succeeded",
        paramValues: input.paramValues,
        stepResults,
        totalDurationMs: stepResults.length * 18,
        totalTokens: 0,
        healedSteps: 0,
        patchProposalId: null,
        overlay,
        startedAtMs: now,
        finishedAtMs: now + stepResults.length * 18,
      };
      reflex.runCount += 1;
      reflex.lastRunAtMs = now;
      reflex.lastStatus = "succeeded";
      previewReflexRuns[reflex.id] = [run, ...(previewReflexRuns[reflex.id] ?? [])];
      return run;
    },
    async cancelReflexRun() {
      return false;
    },
    async listReflexRuns(reflexId, limit) {
      const list = previewReflexRuns[reflexId] ?? [];
      return list.slice(0, limit ?? 20);
    },
    async listReflexSuggestions(projectId) {
      const dismissed = dismissedSuggestionsByProject.get(projectId) ?? new Set<string>();
      return previewReflexSuggestions
        .filter((s) => !dismissed.has(s.signature))
        .map((s) => ({ ...s, toolNames: [...s.toolNames] }));
    },
    async dismissReflexSuggestion(projectId, signature) {
      const set = dismissedSuggestionsByProject.get(projectId) ?? new Set<string>();
      const added = !set.has(signature);
      set.add(signature);
      dismissedSuggestionsByProject.set(projectId, set);
      return added;
    },
    async applyReflexOverlay(runId) {
      for (const runs of Object.values(previewReflexRuns)) {
        const idx = runs.findIndex((r) => r.id === runId);
        if (idx >= 0) {
          const target = runs[idx];
          if (!target?.overlay) {
            throw new Error(`Reflex run '${runId}' has no CoW overlay changes.`);
          }
          const updated: ReflexRunRecord_Serialize = {
            ...target,
            overlay: { ...target.overlay, status: "applied" },
          };
          runs[idx] = updated;
          return updated;
        }
      }
      throw new Error(`Reflex run '${runId}' not found.`);
    },
    async discardReflexOverlay(runId) {
      for (const runs of Object.values(previewReflexRuns)) {
        const idx = runs.findIndex((r) => r.id === runId);
        if (idx >= 0) {
          const target = runs[idx];
          if (!target?.overlay) {
            throw new Error(`Reflex run '${runId}' has no CoW overlay changes.`);
          }
          const updated: ReflexRunRecord_Serialize = {
            ...target,
            overlay: { ...target.overlay, status: "discarded" },
          };
          runs[idx] = updated;
          return updated;
        }
      }
      throw new Error(`Reflex run '${runId}' not found.`);
    },
    async getArenaDefaults(projectId) {
      if (projectId && previewProjectArenaDefaults.has(projectId)) {
        const stored = previewProjectArenaDefaults.get(projectId);
        if (stored) return { ...stored, contenders: [...stored.contenders] };
      }
      return {
        ...previewGlobalArenaDefaults,
        contenders: [...previewGlobalArenaDefaults.contenders],
      };
    },
    async saveArenaDefaults(projectId, config) {
      const normalized: ArenaDefaultsConfig_Serialize = {
        contenders: (config.contenders ?? []).slice(0, 3).map((c) => ({
          label: c.label,
          providerId: c.providerId,
          modelId: c.modelId,
          credentialKind: c.credentialKind,
          credentialId: c.credentialId ?? null,
          reasoningEffort: c.reasoningEffort ?? null,
        })),
        judge: config.judge
          ? {
              label: config.judge.label,
              providerId: config.judge.providerId,
              modelId: config.judge.modelId,
              credentialKind: config.judge.credentialKind,
              credentialId: config.judge.credentialId ?? null,
              reasoningEffort: config.judge.reasoningEffort ?? null,
            }
          : null,
        autoGraft: config.autoGraft ?? true,
        defaultVerifyCommand: config.defaultVerifyCommand?.trim() || null,
      };
      previewGlobalArenaDefaults = normalized;
      if (projectId?.trim()) {
        previewProjectArenaDefaults.set(projectId.trim(), normalized);
      }
      return { ...normalized, contenders: [...normalized.contenders] };
    },
    async runArena(input) {
      const runId = nextId("arena");
      const verifyCmd = input.verifyCommand?.trim() || null;
      appendPreviewArenaMessage(input.sessionId, "user", input.prompt);
      const lanes = input.contenders.map((contender, idx) => {
        const isFirst = idx === 0;
        const diffPath = "src/parser.ts";
        const diffs =
          input.isolation === "shared-read-only"
            ? []
            : [
                {
                  path: diffPath,
                  added: isFirst ? 6 : 4,
                  removed: 2,
                  truncated: false,
                  hunks: [
                    {
                      header: "@@ -1,3 +1,5 @@",
                      oldStart: 1,
                      oldCount: 3,
                      newStart: 1,
                      newCount: isFirst ? 7 : 5,
                      lines: [
                        {
                          kind: "context" as const,
                          oldLine: 1,
                          newLine: 1,
                          text: "export function parse(input: string) {",
                        },
                        {
                          kind: "del" as const,
                          oldLine: 2,
                          newLine: null,
                          text: "  return input.trim();",
                        },
                        {
                          kind: "add" as const,
                          oldLine: null,
                          newLine: 2,
                          text: isFirst
                            ? "  return normalizeFast(input.trim());"
                            : "  if (!input) throw new Error('empty');",
                        },
                        {
                          kind: "add" as const,
                          oldLine: null,
                          newLine: 3,
                          text: isFirst
                            ? "  // Fast-path tokenizer"
                            : "  return validateAndParse(input.trim());",
                        },
                        { kind: "context" as const, oldLine: 3, newLine: 4, text: "}" },
                      ],
                    },
                  ],
                },
              ];
        return {
          laneId: `lane-${idx + 1}`,
          label: contender.label || contender.modelId,
          providerId: contender.providerId,
          modelId: contender.modelId,
          status: "succeeded" as const,
          finalText: isFirst
            ? `Optimized implementation by ${contender.modelId} for: ${input.prompt}`
            : `Defensive implementation with validation by ${contender.modelId} for: ${input.prompt}`,
          activityLog: [
            "Reading parser.ts",
            ...(input.isolation === "shared-read-only" ? [] : ["Editing parser.ts"]),
            ...(verifyCmd ? [`Verify passed (exit 0 in ${isFirst ? 180 : 210}ms)`] : []),
          ],
          diffs,
          filesTouched: diffs.length,
          addedLines: diffs.reduce((acc, d) => acc + d.added, 0),
          removedLines: diffs.reduce((acc, d) => acc + d.removed, 0),
          verifyOutcome: verifyCmd
            ? {
                command: verifyCmd,
                exitCode: 0,
                passed: true,
                durationMs: isFirst ? 180 : 210,
                outputPreview: `ok · ${verifyCmd} passed for ${contender.modelId}`,
              }
            : null,
          elapsedMs: isFirst ? 820 : 960,
          inputTokens: 1200 + idx * 140,
          outputTokens: 320 + idx * 60,
          costUsd: contender.credentialKind === "apiKey" ? 0.0042 + idx * 0.001 : null,
          error: null,
        };
      });
      const autoGraftPreview =
        input.autoGraft && input.isolation !== "shared-read-only" && lanes.length >= 2
          ? {
              judgeLabel:
                input.judge?.label || input.judge?.modelId || lanes[0]?.label || "Semantic Graft",
              rationale:
                "Combined fast-path normalization from #1 with strict empty-input validation from #2.",
              diffs: [
                {
                  path: "src/parser.ts",
                  added: 7,
                  removed: 2,
                  truncated: false,
                  hunks: [
                    {
                      header: "@@ -1,3 +1,6 @@",
                      oldStart: 1,
                      oldCount: 3,
                      newStart: 1,
                      newCount: 8,
                      lines: [
                        {
                          kind: "context" as const,
                          oldLine: 1,
                          newLine: 1,
                          text: "export function parse(input: string) {",
                        },
                        {
                          kind: "del" as const,
                          oldLine: 2,
                          newLine: null,
                          text: "  return input.trim();",
                        },
                        {
                          kind: "add" as const,
                          oldLine: null,
                          newLine: 2,
                          text: "  if (!input) throw new Error('empty');",
                        },
                        {
                          kind: "add" as const,
                          oldLine: null,
                          newLine: 3,
                          text: "  return normalizeFast(input.trim());",
                        },
                        { kind: "context" as const, oldLine: 3, newLine: 4, text: "}" },
                      ],
                    },
                  ],
                },
              ],
              filesTouched: 1,
              addedLines: 7,
              removedLines: 2,
              verifyOutcome: verifyCmd
                ? {
                    command: verifyCmd,
                    exitCode: 0,
                    passed: true,
                    durationMs: 195,
                    outputPreview: `ok · ${verifyCmd} passed on grafted patch`,
                  }
                : null,
              applied: false,
            }
          : null;
      const view: ArenaRunView_Serialize = {
        runId,
        modeId: "arena",
        projectId: input.projectId,
        sessionId: input.sessionId,
        prompt: input.prompt,
        isolation: input.isolation === "shared-read-only" ? "shared-read-only" : "overlay-cow",
        verifyCommand: verifyCmd,
        lanes,
        consensusSummary: `${lanes.length}/${lanes.length} contenders finished${verifyCmd ? ` · ${lanes.length}/${lanes.length} passed verify` : ""}`,
        appliedLaneId: null,
        graftPreview: autoGraftPreview,
        autoGraftNote: null,
      };
      previewArenaRuns.set(runId, view);
      const modelNames = lanes.map((l) => l.label).join(", ");
      const decisionRecord = [
        "### Arena Decision Record",
        "",
        `- **Models:** ${modelNames}`,
        `- **Summary:** ${view.consensusSummary ?? "Arena completed"}`,
        ...(autoGraftPreview
          ? [
              "",
              `#### Combined Patch Ready (${autoGraftPreview.judgeLabel})`,
              "",
              autoGraftPreview.rationale,
            ]
          : []),
      ].join("\n");
      appendPreviewArenaMessage(input.sessionId, "assistant", decisionRecord);
      return view;
    },
    async getArenaRun(runId) {
      return previewArenaRuns.get(runId) ?? null;
    },
    async cancelArenaRun() {
      return false;
    },
    async discardArenaRun(runId) {
      const existing = previewArenaRuns.get(runId);
      const deleted = previewArenaRuns.delete(runId);
      if (existing && !existing.appliedLaneId) {
        appendPreviewArenaMessage(
          existing.sessionId,
          "assistant",
          "**Arena Discarded** — Isolated changes were dropped; no workspace files were modified.",
        );
      }
      return deleted;
    },
    async applyArenaLane(runId, laneId) {
      const existing = previewArenaRuns.get(runId);
      if (!existing) throw new Error(`Arena run '${runId}' not found.`);
      const lane = existing.lanes.find((l) => l.laneId === laneId);
      if (!lane) throw new Error(`Arena lane '${laneId}' not found.`);
      const updated: ArenaRunView_Serialize = {
        ...existing,
        appliedLaneId: laneId,
        graftPreview: existing.graftPreview ? { ...existing.graftPreview, applied: false } : null,
      };
      previewArenaRuns.set(runId, updated);
      const files = lane.diffs.map((d) => d.path);
      appendPreviewArenaMessage(
        existing.sessionId,
        "assistant",
        `**Arena Applied — ${lane.label}**\n\nUpdated ${files.length} file(s): ${files.map((f) => `\`${f}\``).join(", ")}\n\nUse \`/undo\` anytime to revert.`,
      );
      return { run: updated, appliedFiles: files };
    },
    async graftArenaLanes(input) {
      const existing = previewArenaRuns.get(input.runId);
      if (!existing) throw new Error(`Arena run '${input.runId}' not found.`);
      const graftDiffs = [
        {
          path: "src/parser.ts",
          added: 7,
          removed: 2,
          truncated: false,
          hunks: [
            {
              header: "@@ -1,3 +1,6 @@",
              oldStart: 1,
              oldCount: 3,
              newStart: 1,
              newCount: 8,
              lines: [
                {
                  kind: "context" as const,
                  oldLine: 1,
                  newLine: 1,
                  text: "export function parse(input: string) {",
                },
                {
                  kind: "del" as const,
                  oldLine: 2,
                  newLine: null,
                  text: "  return input.trim();",
                },
                {
                  kind: "add" as const,
                  oldLine: null,
                  newLine: 2,
                  text: "  if (!input) throw new Error('empty');",
                },
                {
                  kind: "add" as const,
                  oldLine: null,
                  newLine: 3,
                  text: "  return normalizeFast(input.trim());",
                },
                { kind: "context" as const, oldLine: 3, newLine: 4, text: "}" },
              ],
            },
          ],
        },
      ];
      const updated: ArenaRunView_Serialize = {
        ...existing,
        graftPreview: {
          judgeLabel: input.judge.label || input.judge.modelId,
          rationale: `Combined fast-path normalization with strict empty-input validation.${input.instructions ? ` (${input.instructions})` : ""}`,
          diffs: graftDiffs,
          filesTouched: 1,
          addedLines: 7,
          removedLines: 2,
          verifyOutcome: existing.verifyCommand
            ? {
                command: existing.verifyCommand,
                exitCode: 0,
                passed: true,
                durationMs: 195,
                outputPreview: `ok · ${existing.verifyCommand} passed on grafted patch`,
              }
            : null,
          applied: false,
        },
      };
      previewArenaRuns.set(input.runId, updated);
      return updated;
    },
    async applyArenaGraft(runId) {
      const existing = previewArenaRuns.get(runId);
      if (!existing?.graftPreview) {
        throw new Error("No Semantic Graft preview available to apply.");
      }
      const updated: ArenaRunView_Serialize = {
        ...existing,
        appliedLaneId: "graft",
        graftPreview: { ...existing.graftPreview, applied: true },
      };
      previewArenaRuns.set(runId, updated);
      const files = existing.graftPreview.diffs.map((d) => d.path);
      appendPreviewArenaMessage(
        existing.sessionId,
        "assistant",
        `**Arena Applied — Combined Patch (${existing.graftPreview.judgeLabel})**\n\nUpdated ${files.length} file(s): ${files.map((f) => `\`${f}\``).join(", ")}\n\nUse \`/undo\` anytime to revert.`,
      );
      return {
        run: updated,
        appliedFiles: files,
      };
    },
    async getPersistentDefaults(projectId) {
      if (projectId && previewProjectPersistentDefaults.has(projectId)) {
        const stored = previewProjectPersistentDefaults.get(projectId);
        if (stored) return { ...stored };
      }
      return { ...previewGlobalPersistentDefaults };
    },
    async savePersistentDefaults(projectId, config) {
      const normalized: PersistentDefaultsConfig_Serialize = {
        model: config.model
          ? {
              label: config.model.label,
              providerId: config.model.providerId,
              modelId: config.model.modelId,
              credentialKind: config.model.credentialKind,
              credentialId: config.model.credentialId ?? null,
              reasoningEffort: config.model.reasoningEffort ?? null,
            }
          : null,
        deadlineSecs: Math.max(60, Math.min(86400, config.deadlineSecs ?? 3600)),
        maxCycles: Math.max(1, Math.min(64, config.maxCycles ?? 12)),
        tokenBudget: config.tokenBudget && config.tokenBudget > 0 ? config.tokenBudget : null,
        costBudgetUsd:
          config.costBudgetUsd && config.costBudgetUsd > 0 ? config.costBudgetUsd : null,
        isolation: config.isolation === "shared-read-only" ? "shared-read-only" : "overlay-cow",
        defaultVerifyCommand: config.defaultVerifyCommand?.trim() || null,
        enableSelfAudit: config.enableSelfAudit ?? true,
      };
      previewGlobalPersistentDefaults = normalized;
      if (projectId?.trim()) {
        previewProjectPersistentDefaults.set(projectId.trim(), normalized);
      }
      return { ...normalized };
    },
    async startPersistentRun(input) {
      const runId = nextId("persist");
      const now = nextTimestamp();
      appendPreviewArenaMessage(input.sessionId, "user", input.goal);
      const isReadOnly = input.isolation === "shared-read-only";
      const diffs = isReadOnly
        ? []
        : [
            {
              path: "src/auth.ts",
              added: 12,
              removed: 3,
              truncated: false,
              hunks: [
                {
                  header: "@@ -1,3 +1,6 @@",
                  oldStart: 1,
                  oldCount: 3,
                  newStart: 1,
                  newCount: 6,
                  lines: [
                    {
                      kind: "context" as const,
                      oldLine: 1,
                      newLine: 1,
                      text: "export async function refresh() {",
                    },
                    {
                      kind: "del" as const,
                      oldLine: 2,
                      newLine: null,
                      text: "  return fetchToken();",
                    },
                    {
                      kind: "add" as const,
                      oldLine: null,
                      newLine: 2,
                      text: "  return singleFlightRefresh();",
                    },
                    { kind: "context" as const, oldLine: 3, newLine: 3, text: "}" },
                  ],
                },
              ],
            },
          ];
      const view: PersistentRunView_Serialize = {
        runId,
        projectId: input.projectId,
        sessionId: input.sessionId,
        goal: input.goal,
        doneCriteria: input.doneCriteria ?? [],
        status: "completed",
        isolation: input.isolation === "shared-read-only" ? "shared-read-only" : "overlay-cow",
        modelProvider: input.model.providerId,
        modelId: input.model.modelId,
        modelLabel: input.model.label || input.model.modelId,
        credentialKind: input.model.credentialKind,
        credentialId: input.model.credentialId ?? null,
        verifyCommand: input.verifyCommand ?? null,
        deadlineSecs: input.deadlineSecs ?? 3600,
        maxCycles: input.maxCycles ?? 12,
        tokenBudget: input.tokenBudget ?? null,
        costBudgetUsd: input.costBudgetUsd ?? null,
        currentCycle: 2,
        totalInputTokens: 2400,
        totalOutputTokens: 980,
        totalCostUsd: 0.018,
        stagnationCount: 0,
        workingLedger: {
          goal: input.goal,
          doneCriteria: input.doneCriteria ?? [],
          verifiedFacts: ["Added single-flight guard in src/auth.ts"],
          hypothesesTried: [
            {
              cycle: 1,
              approach: "Mapped refresh flow and reproduced race",
              outcome: "continue",
              evidence: "Initial test reproduction",
            },
            {
              cycle: 2,
              approach: "Implemented single-flight lock and verified tests",
              outcome: "done",
              evidence: "All done criteria satisfied",
            },
          ],
          lastVerifySummary: input.verifyCommand
            ? `verify \`${input.verifyCommand}\` passed (exit 0)`
            : null,
          nextPlan: null,
        },
        pendingSteerNote: null,
        applied: false,
        startedAtMs: now,
        elapsedActiveMs: 4200,
        finishedAtMs: now + 4200,
        error: null,
        cycles: [
          {
            id: nextId("pcyc"),
            runId,
            cycleIndex: 1,
            phaseSummary: "Mapped codebase & reproduced baseline behavior",
            verifyPassed: input.verifyCommand ? false : null,
            verifyExitCode: input.verifyCommand ? 1 : null,
            lspErrors: 0,
            filesTouched: isReadOnly ? 0 : 1,
            addedLines: isReadOnly ? 0 : 4,
            removedLines: isReadOnly ? 0 : 1,
            auditVerdict: "continue",
            auditReason: "Need to verify edge cases.",
            tokensUsed: 1500,
            durationMs: 2100,
            createdAtMs: now + 2100,
          },
          {
            id: nextId("pcyc"),
            runId,
            cycleIndex: 2,
            phaseSummary: "Completed fix and passed objective verification",
            verifyPassed: input.verifyCommand ? true : null,
            verifyExitCode: input.verifyCommand ? 0 : null,
            lspErrors: 0,
            filesTouched: isReadOnly ? 0 : 1,
            addedLines: isReadOnly ? 0 : 12,
            removedLines: isReadOnly ? 0 : 3,
            auditVerdict: "done",
            auditReason: "All criteria satisfied with concrete diff.",
            tokensUsed: 1880,
            durationMs: 2100,
            createdAtMs: now + 4200,
          },
        ],
        diffs,
        filesTouched: diffs.length,
        addedLines: isReadOnly ? 0 : 12,
        removedLines: isReadOnly ? 0 : 3,
        canResume: false,
        canApply: !isReadOnly && diffs.length > 0,
      };
      previewPersistentRuns.set(runId, view);
      appendPreviewArenaMessage(
        input.sessionId,
        "assistant",
        `### Persistent Goal Report\n\n- **Status:** Completed\n- **Model:** ${view.modelLabel}\n- **Progress:** 2/${view.maxCycles} cycles · 4s · 3380 tokens\n`,
      );
      return { ...view };
    },
    async resumePersistentRun(runId, steerNote) {
      const existing = previewPersistentRuns.get(runId);
      if (!existing) throw new Error(`Persistent run '${runId}' not found.`);
      const updated: PersistentRunView_Serialize = {
        ...existing,
        status: "completed",
        pendingSteerNote: steerNote?.trim() || null,
        canResume: false,
      };
      previewPersistentRuns.set(runId, updated);
      return { ...updated };
    },
    async pausePersistentRun(runId) {
      const existing = previewPersistentRuns.get(runId);
      if (!existing) throw new Error(`Persistent run '${runId}' not found.`);
      const updated: PersistentRunView_Serialize = {
        ...existing,
        status: "paused",
        canResume: true,
      };
      previewPersistentRuns.set(runId, updated);
      return { ...updated };
    },
    async steerPersistentRun(runId, message) {
      const existing = previewPersistentRuns.get(runId);
      if (!existing) throw new Error(`Persistent run '${runId}' not found.`);
      const updated: PersistentRunView_Serialize = {
        ...existing,
        pendingSteerNote: message.trim(),
      };
      previewPersistentRuns.set(runId, updated);
      return { ...updated };
    },
    async cancelPersistentRun(runId) {
      const existing = previewPersistentRuns.get(runId);
      if (!existing) throw new Error(`Persistent run '${runId}' not found.`);
      const updated: PersistentRunView_Serialize = {
        ...existing,
        status: "cancelled",
        canResume: false,
      };
      previewPersistentRuns.set(runId, updated);
      return { ...updated };
    },
    async applyPersistentRun(runId) {
      const existing = previewPersistentRuns.get(runId);
      if (!existing) throw new Error(`Persistent run '${runId}' not found.`);
      const files = existing.diffs.map((d) => d.path);
      const updated: PersistentRunView_Serialize = {
        ...existing,
        applied: true,
        canApply: false,
      };
      previewPersistentRuns.set(runId, updated);
      appendPreviewArenaMessage(
        existing.sessionId,
        "assistant",
        `**Persistent Changes Applied**\n\nUpdated ${files.length} file(s): ${files.map((f) => `\`${f}\``).join(", ")}\n\nUse \`/undo\` anytime to revert.`,
      );
      return { run: { ...updated }, appliedFiles: files };
    },
    async discardPersistentRun(runId) {
      return previewPersistentRuns.delete(runId);
    },
    async getPersistentRunBySession(sessionId) {
      let latest: PersistentRunView_Serialize | null = null;
      for (const run of previewPersistentRuns.values()) {
        if (run.sessionId === sessionId) {
          if (!latest || run.startedAtMs >= latest.startedAtMs) {
            latest = run;
          }
        }
      }
      return latest ? { ...latest } : null;
    },
    async getSwarmDefaults(projectId) {
      if (projectId && previewProjectSwarmDefaults.has(projectId)) {
        const stored = previewProjectSwarmDefaults.get(projectId);
        if (stored) return { ...stored };
      }
      return { ...previewGlobalSwarmDefaults };
    },
    async saveSwarmDefaults(projectId, config) {
      const normalized: SwarmDefaultsConfig_Serialize = {
        coordinator: config.coordinator
          ? {
              label: config.coordinator.label,
              providerId: config.coordinator.providerId,
              modelId: config.coordinator.modelId,
              credentialKind: config.coordinator.credentialKind,
              credentialId: config.coordinator.credentialId ?? null,
              reasoningEffort: config.coordinator.reasoningEffort ?? null,
            }
          : null,
        workerModel: config.workerModel
          ? {
              label: config.workerModel.label,
              providerId: config.workerModel.providerId,
              modelId: config.workerModel.modelId,
              credentialKind: config.workerModel.credentialKind,
              credentialId: config.workerModel.credentialId ?? null,
              reasoningEffort: config.workerModel.reasoningEffort ?? null,
            }
          : null,
        useRoleRoutes: config.useRoleRoutes ?? false,
        maxWorkers: Math.max(2, Math.min(5, config.maxWorkers ?? 3)),
        isolation: config.isolation === "shared-read-only" ? "shared-read-only" : "overlay-cow",
        defaultVerifyCommand: config.defaultVerifyCommand?.trim() || null,
      };
      previewGlobalSwarmDefaults = normalized;
      if (projectId?.trim()) {
        previewProjectSwarmDefaults.set(projectId.trim(), normalized);
      }
      return { ...normalized };
    },
    async runSwarm(input) {
      const runId = nextId("swarm");
      const now = nextTimestamp();
      appendPreviewArenaMessage(input.sessionId, "user", input.prompt);
      const isReadOnly = input.isolation === "shared-read-only";
      const workerSpec = input.workerModel ?? input.coordinator;
      const workerDefs = [
        {
          handle: "backend",
          role: "backend",
          brief: "Implement core API and storage bindings",
          ownedPaths: ["src-tauri/src/**"],
          dependsOn: [],
          summary: "Exported SwarmRunView and IPC endpoints.",
        },
        {
          handle: "ui",
          role: "frontend",
          brief: "Build minimalist inline panel and sidebar nesting",
          ownedPaths: ["src/features/**"],
          dependsOn: [],
          summary: "Built SwarmInlinePanel and collapsible worker group.",
        },
        {
          handle: "tests",
          role: "qa",
          brief: "Add integration tests covering mailbox handoffs and apply",
          ownedPaths: ["src/features/**/*.test.tsx"],
          dependsOn: ["backend", "ui"],
          summary: "Added full integration coverage for DAG waves and apply.",
        },
      ].slice(0, Math.max(2, Math.min(5, input.maxWorkers ?? 3)));

      const workers = workerDefs.map((w, idx) => {
        const childId = nextId("sess");
        const childSession: SessionSummary_Serialize = {
          id: childId,
          projectId: input.projectId,
          title: `@${w.handle} · ${w.role}`,
          parentSessionId: input.sessionId,
          forkFromSeq: null,
          modelProvider: workerSpec.providerId,
          modelId: workerSpec.modelId,
          credentialKind: workerSpec.credentialKind,
          credentialId: workerSpec.credentialId ?? null,
          reasoningEffort: null,
          agentName: w.handle,
          systemPromptOverride: w.brief,
          workspaceMode: "inherit",
          worktreePath: null,
          worktreeBranch: null,
          executionDeviceId: null,
          executionSshHost: null,
          isolationMode: "local-checkout",
          agentState: "idle",
          unreadMailCount: 0,
          runtimeKind: "native",
          acpAgentId: null,
          acpSessionId: null,
          integrationThread: null,
          pinned: false,
          archived: false,
          markedUnread: false,
          sortOrder: null,
          lastMessageAtMs: null,
          createdAtMs: now + idx,
          updatedAtMs: now + idx + 1000,
        };
        sessions.set(childId, childSession);
        appendPreviewArenaMessage(childId, "user", w.brief);
        appendPreviewArenaMessage(childId, "assistant", w.summary);
        return {
          id: nextId("swk"),
          runId,
          sessionId: childId,
          handle: w.handle,
          role: w.role,
          brief: w.brief,
          ownedPaths: w.ownedPaths,
          dependsOn: w.dependsOn,
          providerId: workerSpec.providerId,
          modelId: workerSpec.modelId,
          modelLabel: workerSpec.label || workerSpec.modelId,
          status: "succeeded" as const,
          filesTouched: isReadOnly ? 0 : 1,
          addedLines: isReadOnly ? 0 : 28 + idx * 10,
          removedLines: isReadOnly ? 0 : 4,
          elapsedMs: 1400 + idx * 300,
          inputTokens: 1200,
          outputTokens: 450,
          costUsd: 0.008,
          summary: w.summary,
          error: null,
        };
      });

      const mergedDiffs = isReadOnly
        ? []
        : [
            {
              path: "src/features/swarm/SwarmInlinePanel.tsx",
              added: 42,
              removed: 6,
              truncated: false,
              hunks: [
                {
                  header: "@@ -1,2 +1,4 @@",
                  oldStart: 1,
                  oldCount: 2,
                  newStart: 1,
                  newCount: 4,
                  lines: [
                    {
                      kind: "context" as const,
                      oldLine: 1,
                      newLine: 1,
                      text: "export function SwarmPanel() {",
                    },
                    {
                      kind: "add" as const,
                      oldLine: null,
                      newLine: 2,
                      text: "  return <section>Swarm ready</section>;",
                    },
                    { kind: "context" as const, oldLine: 2, newLine: 3, text: "}" },
                  ],
                },
              ],
            },
          ];

      const view: SwarmRunView_Serialize = {
        runId,
        projectId: input.projectId,
        sessionId: input.sessionId,
        prompt: input.prompt,
        status: "ready",
        isolation: input.isolation === "shared-read-only" ? "shared-read-only" : "overlay-cow",
        verifyCommand: input.verifyCommand ?? null,
        planSummary: `Split into ${workers.length} coordinated workstreams across disjoint paths.`,
        ownershipWarnings: [],
        workers,
        boardMessages: [
          {
            id: nextId("mail"),
            fromHandle: "backend",
            toHandle: workers.length >= 3 ? "tests" : "coordinator",
            kind: "handoff",
            body: "Exported SwarmRunView & IPC endpoints for downstream consumers.",
            createdAtMs: now + 900,
          },
          {
            id: nextId("mail"),
            fromHandle: "ui",
            toHandle: workers.length >= 3 ? "tests" : "coordinator",
            kind: "handoff",
            body: "Wired SwarmInlinePanel with Split View and Sidebar worker nesting.",
            createdAtMs: now + 1100,
          },
        ],
        integrationSummary: `Integrated ${mergedDiffs.length} file(s) across ${workers.length} workers with zero conflicts.`,
        verifyOutcome: input.verifyCommand
          ? {
              command: input.verifyCommand,
              exitCode: 0,
              passed: true,
              durationMs: 320,
              outputPreview: `ok · ${input.verifyCommand} passed`,
            }
          : null,
        mergedDiffs,
        filesTouched: mergedDiffs.length,
        addedLines: isReadOnly ? 0 : 42,
        removedLines: isReadOnly ? 0 : 6,
        conflictFiles: [],
        applied: false,
        canApply: !isReadOnly && mergedDiffs.length > 0,
        createdAtMs: now,
        finishedAtMs: now + 2400,
      };
      previewSwarmRuns.set(runId, view);
      appendPreviewArenaMessage(
        input.sessionId,
        "assistant",
        `### Swarm Integration Report\n\n- **Plan:** ${view.planSummary}\n- **Outcome:** ${view.integrationSummary}\n`,
      );
      return { ...view };
    },
    async cancelSwarmRun(runId) {
      const existing = previewSwarmRuns.get(runId);
      if (!existing) throw new Error(`Swarm run '${runId}' not found.`);
      const updated: SwarmRunView_Serialize = { ...existing, status: "cancelled", canApply: false };
      previewSwarmRuns.set(runId, updated);
      return { ...updated };
    },
    async cancelSwarmWorker(runId, workerId) {
      const existing = previewSwarmRuns.get(runId);
      if (!existing) throw new Error(`Swarm run '${runId}' not found.`);
      const updated: SwarmRunView_Serialize = {
        ...existing,
        workers: existing.workers.map((w) =>
          w.id === workerId ? { ...w, status: "cancelled" as const } : w,
        ),
      };
      previewSwarmRuns.set(runId, updated);
      return { ...updated };
    },
    async sendSwarmMessage(runId, targetHandle, body) {
      const existing = previewSwarmRuns.get(runId);
      if (!existing) throw new Error(`Swarm run '${runId}' not found.`);
      const cleanTarget = targetHandle.trim().replace(/^@/, "") || "all";
      const updated: SwarmRunView_Serialize = {
        ...existing,
        boardMessages: [
          ...existing.boardMessages,
          {
            id: nextId("mail"),
            fromHandle: "coordinator",
            toHandle: cleanTarget,
            kind: "note",
            body: body.trim(),
            createdAtMs: nextTimestamp(),
          },
        ],
      };
      previewSwarmRuns.set(runId, updated);
      return { ...updated };
    },
    async applySwarmRun(runId) {
      const existing = previewSwarmRuns.get(runId);
      if (!existing) throw new Error(`Swarm run '${runId}' not found.`);
      const files = existing.mergedDiffs.map((d) => d.path);
      const updated: SwarmRunView_Serialize = {
        ...existing,
        status: "applied",
        applied: true,
        canApply: false,
      };
      previewSwarmRuns.set(runId, updated);
      appendPreviewArenaMessage(
        existing.sessionId,
        "assistant",
        `**Swarm Changes Applied**\n\nUpdated ${files.length} file(s): ${files.map((f) => `\`${f}\``).join(", ")}\n\nUse \`/undo\` anytime to revert.`,
      );
      return { run: { ...updated }, appliedFiles: files };
    },
    async discardSwarmRun(runId) {
      return previewSwarmRuns.delete(runId);
    },
    async getSwarmRunBySession(sessionId) {
      let latest: SwarmRunView_Serialize | null = null;
      for (const run of previewSwarmRuns.values()) {
        if (run.sessionId === sessionId) {
          if (!latest || run.createdAtMs >= latest.createdAtMs) {
            latest = run;
          }
        }
      }
      return latest ? { ...latest } : null;
    },
    async getVoiceConfig() {
      return buildVoiceConfigView();
    },
    async saveVoiceConfig(input) {
      const rawUrl = input.customBaseUrl?.trim() || null;
      const validatedUrl = rawUrl ? validatePreviewCustomSttUrl(rawUrl) : null;
      if (input.customApiKey !== undefined && input.customApiKey !== null) {
        const trimmedKey = input.customApiKey.trim();
        voiceCustomApiKey = trimmedKey.length > 0 ? trimmedKey : null;
      }
      const rawLang = input.language?.trim() || null;
      const normalizedLang =
        rawLang && rawLang.toLowerCase() !== "auto" ? rawLang.toLowerCase() : null;
      const rawPrompt = input.initialPrompt?.trim() || null;
      voiceConfig = {
        enabled: input.enabled,
        provider: input.provider,
        localModel: input.localModel,
        language: normalizedLang,
        initialPrompt: rawPrompt ? rawPrompt.slice(0, 240) : null,
        inputDeviceId: input.inputDeviceId?.trim() || null,
        apiModel: input.apiModel?.trim() || null,
        customBaseUrl: validatedUrl,
        credentialId: input.credentialId?.trim() || null,
        autoSend: input.autoSend,
        shortcutEnabled: input.shortcutEnabled,
        maxDurationSecs: Math.max(10, Math.min(180, input.maxDurationSecs)),
      };
      return buildVoiceConfigView();
    },
    async listAudioInputDevices() {
      return previewAudioDevices.map((dev) => ({ ...dev }));
    },
    async getVoiceSessionState() {
      return { ...voiceSessionState };
    },
    async startVoiceRecording() {
      if (seed.onStartVoiceRecording) {
        const state = await seed.onStartVoiceRecording();
        voiceSessionState = state;
        emitVoiceSessionEvent({ type: "state-changed", state });
        return state;
      }
      if (!voiceConfig.enabled) {
        throw new Error("Voice dictation is disabled in Settings.");
      }
      const readiness = buildVoiceReadiness(voiceConfig);
      if (!readiness.ready) {
        const code = readiness.needsModelDownload
          ? ("model-not-installed" as const)
          : readiness.needsApiKey
            ? ("missing-api-key" as const)
            : ("invalid-endpoint" as const);
        const message = readiness.reason ?? "Voice transcription provider is not ready.";
        emitVoiceSessionEvent({ type: "error", recordingId: null, code, message });
        throw new Error(message);
      }
      if (previewAudioDevices.length === 0) {
        const message = "No audio input devices found.";
        emitVoiceSessionEvent({
          type: "error",
          recordingId: null,
          code: "no-input-device",
          message,
        });
        throw new Error(message);
      }
      if (voiceSessionState.state !== "idle") {
        throw new Error("A voice recording or transcription is already active.");
      }
      const selectedDevice =
        previewAudioDevices.find((d) => d.id === voiceConfig.inputDeviceId) ??
        previewAudioDevices.find((d) => d.isDefault) ??
        previewAudioDevices[0];
      const nextState: VoiceSessionState = {
        state: "recording",
        recordingId: nextId("voice-rec"),
        deviceName: selectedDevice?.name ?? "System Microphone",
        startedAtMs: nextTimestamp(),
      };
      voiceSessionState = nextState;
      emitVoiceSessionEvent({ type: "state-changed", state: nextState });
      return nextState;
    },
    async stopVoiceRecording() {
      if (seed.onStopVoiceRecording) {
        const result = await seed.onStopVoiceRecording();
        voiceSessionState = { state: "idle" };
        emitVoiceSessionEvent({ type: "transcribed", result });
        emitVoiceSessionEvent({ type: "state-changed", state: { state: "idle" } });
        return result;
      }
      if (voiceSessionState.state !== "recording") {
        throw new Error("No active voice recording to stop.");
      }
      const recordingId = voiceSessionState.recordingId;
      const readiness = buildVoiceReadiness(voiceConfig);
      const transcribingState: VoiceSessionState = {
        state: "transcribing",
        recordingId,
        provider: voiceConfig.provider,
        routeLabel: readiness.routeLabel,
        audioDurationMs: 1200,
      };
      voiceSessionState = transcribingState;
      emitVoiceSessionEvent({ type: "state-changed", state: transcribingState });

      if (voiceConfig.provider === "local-whisper") {
        voiceLoadedModel = voiceConfig.localModel;
      }
      const text = (seed.voiceTranscriptText ?? "Transcribed voice input from preview.").trim();
      const result: VoiceTranscriptionResult_Serialize = {
        recordingId,
        text,
        detectedLanguage: voiceConfig.language,
        provider: voiceConfig.provider,
        routeLabel: readiness.routeLabel,
        modelId:
          voiceConfig.provider === "local-whisper"
            ? voiceConfig.localModel
            : voiceConfig.apiModel?.trim() ||
              defaultApiModelForVoiceProvider(voiceConfig.provider) ||
              "whisper-1",
        audioDurationMs: 1200,
        processingMs: 120,
        wasSilence: text.length === 0,
        salvagedDisconnect: false,
      };
      voiceSessionState = { state: "idle" };
      emitVoiceSessionEvent({ type: "transcribed", result });
      emitVoiceSessionEvent({ type: "state-changed", state: { state: "idle" } });
      return result;
    },
    async cancelVoiceRecording() {
      if (seed.onCancelVoiceRecording) {
        const cancelled = await seed.onCancelVoiceRecording();
        if (cancelled) {
          voiceSessionState = { state: "idle" };
          emitVoiceSessionEvent({ type: "state-changed", state: { state: "idle" } });
        }
        return cancelled;
      }
      if (voiceSessionState.state === "idle") {
        return false;
      }
      voiceSessionState = { state: "idle" };
      emitVoiceSessionEvent({ type: "state-changed", state: { state: "idle" } });
      return true;
    },
    async downloadVoiceModel(model) {
      const spec = PREVIEW_LOCAL_WHISPER_SPECS[model];
      const controller = new AbortController();
      voiceDownloadControllers.set(model, controller);
      try {
        if (seed.onDownloadVoiceModel) {
          await seed.onDownloadVoiceModel(model, emitVoiceDownloadProgress, controller.signal);
        } else {
          emitVoiceDownloadProgress({
            stage: "downloading",
            model,
            downloadedBytes: Math.floor(spec.totalSizeBytes / 2),
            totalBytes: spec.totalSizeBytes,
            percent: 50,
          });
          emitVoiceDownloadProgress({ stage: "verifying", model });
        }
        if (controller.signal.aborted) {
          voiceDownloadControllers.delete(model);
          emitVoiceDownloadProgress({ stage: "cancelled", model });
          throw new Error("Voice operation was cancelled.");
        }
        voiceDownloadControllers.delete(model);
        voiceInstalledModels.add(model);
        emitVoiceDownloadProgress({ stage: "ready", model });
        return buildVoiceConfigView();
      } finally {
        voiceDownloadControllers.delete(model);
      }
    },
    async cancelVoiceDownload(model = null) {
      let cancelled = false;
      if (model) {
        const ctrl = voiceDownloadControllers.get(model);
        if (ctrl) {
          ctrl.abort();
          voiceDownloadControllers.delete(model);
          emitVoiceDownloadProgress({ stage: "cancelled", model });
          cancelled = true;
        }
      } else {
        for (const [id, ctrl] of voiceDownloadControllers.entries()) {
          ctrl.abort();
          voiceDownloadControllers.delete(id);
          emitVoiceDownloadProgress({ stage: "cancelled", model: id });
          cancelled = true;
        }
      }
      return cancelled;
    },
    async deleteVoiceModel(model) {
      voiceInstalledModels.delete(model);
      if (voiceLoadedModel === model) {
        voiceLoadedModel = null;
      }
      return buildVoiceConfigView();
    },
    async unloadVoiceModel() {
      if (voiceLoadedModel === null) {
        return false;
      }
      voiceLoadedModel = null;
      return true;
    },
    subscribeVoiceSessionEvents(listener) {
      voiceSessionListeners.add(listener);
      return () => {
        voiceSessionListeners.delete(listener);
      };
    },
    subscribeVoiceDownloadProgress(listener) {
      voiceDownloadListeners.add(listener);
      return () => {
        voiceDownloadListeners.delete(listener);
      };
    },
    async listConnectorsOverview() {
      return {
        descriptors: connectorDescriptors.map((d) => ({ ...d })),
        accounts: Array.from(connectorAccounts.values()).map((a) => ({ ...a })),
        bindings: Array.from(connectorBindings.values()).map((b) => ({ ...b })),
      };
    },
    async startConnectorOauth(input) {
      const desc = connectorDescriptors.find((d) => d.id === input.connectorId);
      if (!desc) throw new Error(`Unknown connector '${input.connectorId}'`);
      emitConnectorAuthProgress({
        kind: "oauth-url-ready",
        connectorId: input.connectorId,
        authorizeUrl: `https://auth.example.test/${input.connectorId}`,
      });
      const now = Date.now();
      const authKind =
        input.authModeId === "public-mcp"
          ? "public-mcp"
          : input.authModeId === "oauth-pkce"
            ? "oauth-pkce"
            : "mcp-oauth";
      const label = input.label?.trim() || desc.displayName;
      const existing = Array.from(connectorAccounts.values()).find(
        (acc) =>
          acc.connectorId === input.connectorId &&
          acc.authKind === authKind &&
          (authKind === "public-mcp" ||
            acc.label.trim().toLowerCase() === label.trim().toLowerCase()),
      );
      const id = existing ? existing.id : `conn-acc-${connectorSeq++}`;
      const account: ConnectorAccountView_Serialize = {
        id,
        connectorId: input.connectorId,
        label: existing ? existing.label : label,
        authKind,
        maskedHint:
          authKind === "public-mcp"
            ? "Public MCP"
            : authKind === "oauth-pkce"
              ? "OAuth 2.0 PKCE"
              : "OAuth 2.1 (CIMD)",
        externalIdentityJson: JSON.stringify({
          displayName: `${desc.displayName} (3 tools)`,
          workspaceName: existing ? existing.label : label,
        }),
        configJson: JSON.stringify({ readOnly: Boolean(input.readOnly) }),
        enabled: true,
        status: "connected",
        lastError: null,
        createdAtMs: existing ? existing.createdAtMs : now,
        updatedAtMs: now,
      };
      connectorAccounts.set(id, account);
      const targetProject = input.projectId?.trim() || GENERAL_PROJECT_ID;
      const hasBinding = Array.from(connectorBindings.values()).some(
        (b) => b.accountId === id && b.projectId === targetProject && b.kind === "tools",
      );
      if (!hasBinding) {
        const bindingId = `conn-bind-${connectorSeq++}`;
        connectorBindings.set(bindingId, {
          id: bindingId,
          accountId: id,
          projectId: targetProject,
          kind: "tools",
          enabled: true,
          externalScopeJson: "{}",
          routingPolicyJson: "{}",
          createdAtMs: now,
          updatedAtMs: now,
        });
      }
      emitConnectorStatus({
        accountId: id,
        connectorId: account.connectorId,
        status: "connected",
        lastError: null,
      });
      emitConnectorAuthProgress({
        kind: "completed",
        connectorId: account.connectorId,
        accountId: id,
      });
      return { ...account };
    },
    async connectConnectorSecret(input) {
      const desc = connectorDescriptors.find((d) => d.id === input.connectorId);
      if (!desc) throw new Error(`Unknown connector '${input.connectorId}'`);
      const firstSecret = Object.values(input.secrets ?? {}).find((v) => v && v.trim().length > 0);
      if (!firstSecret) throw new Error("At least one secret credential value is required.");
      const now = Date.now();
      const maskedHint = `${firstSecret.slice(0, 4)}••••${firstSecret.slice(-4)}`;
      const existing = Array.from(connectorAccounts.values()).find(
        (acc) =>
          acc.connectorId === input.connectorId &&
          acc.authKind !== "public-mcp" &&
          acc.authKind !== "mcp-oauth" &&
          acc.maskedHint === maskedHint,
      );
      const id = existing ? existing.id : `conn-acc-${connectorSeq++}`;
      const account: ConnectorAccountView_Serialize = {
        id,
        connectorId: input.connectorId,
        label: existing ? existing.label : input.label?.trim() || desc.displayName,
        authKind: existing ? existing.authKind : input.authModeId,
        maskedHint,
        externalIdentityJson: JSON.stringify({
          displayName: `${desc.displayName} (2 tools)`,
        }),
        configJson: JSON.stringify(input.config ?? {}),
        enabled: true,
        status: "connected",
        lastError: null,
        createdAtMs: existing ? existing.createdAtMs : now,
        updatedAtMs: now,
      };
      connectorAccounts.set(id, account);
      const targetProject = input.projectId?.trim() || GENERAL_PROJECT_ID;
      const hasBinding = Array.from(connectorBindings.values()).some(
        (b) => b.accountId === id && b.projectId === targetProject && b.kind === "tools",
      );
      if (!hasBinding) {
        const bindingId = `conn-bind-${connectorSeq++}`;
        connectorBindings.set(bindingId, {
          id: bindingId,
          accountId: id,
          projectId: targetProject,
          kind: "tools",
          enabled: true,
          externalScopeJson: "{}",
          routingPolicyJson: "{}",
          createdAtMs: now,
          updatedAtMs: now,
        });
      }
      emitConnectorStatus({
        accountId: id,
        connectorId: account.connectorId,
        status: "connected",
        lastError: null,
      });
      return { ...account };
    },
    async importConnectorLocal(input) {
      const desc = connectorDescriptors.find((d) => d.id === input.connectorId);
      if (!desc) throw new Error(`Unknown connector '${input.connectorId}'`);
      const now = Date.now();
      const existing = Array.from(connectorAccounts.values()).find(
        (acc) =>
          acc.connectorId === input.connectorId &&
          acc.authKind !== "public-mcp" &&
          acc.authKind !== "mcp-oauth" &&
          acc.maskedHint === "gho_••••9999",
      );
      const id = existing ? existing.id : `conn-acc-${connectorSeq++}`;
      const account: ConnectorAccountView_Serialize = {
        id,
        connectorId: input.connectorId,
        label: existing ? existing.label : input.label?.trim() || "GitHub CLI",
        authKind: existing ? existing.authKind : input.authModeId,
        maskedHint: "gho_••••9999",
        externalIdentityJson: JSON.stringify({
          externalId: "github:preview-user",
          displayName: "GitHub (4 tools)",
        }),
        configJson: "{}",
        enabled: true,
        status: "connected",
        lastError: null,
        createdAtMs: existing ? existing.createdAtMs : now,
        updatedAtMs: now,
      };
      connectorAccounts.set(id, account);
      const targetProject = input.projectId?.trim() || GENERAL_PROJECT_ID;
      const hasBinding = Array.from(connectorBindings.values()).some(
        (b) => b.accountId === id && b.projectId === targetProject && b.kind === "tools",
      );
      if (!hasBinding) {
        const bindingId = `conn-bind-${connectorSeq++}`;
        connectorBindings.set(bindingId, {
          id: bindingId,
          accountId: id,
          projectId: targetProject,
          kind: "tools",
          enabled: true,
          externalScopeJson: "{}",
          routingPolicyJson: "{}",
          createdAtMs: now,
          updatedAtMs: now,
        });
      }
      emitConnectorStatus({
        accountId: id,
        connectorId: account.connectorId,
        status: "connected",
        lastError: null,
      });
      return { ...account };
    },
    async cancelConnectorAuth() {
      return true;
    },
    async testConnectorAccount(accountId): Promise<ConnectorHealthResult_Serialize> {
      const acc = connectorAccounts.get(accountId);
      if (!acc) throw new Error(`Connector account '${accountId}' not found`);
      acc.status = "connected";
      acc.lastError = null;
      acc.updatedAtMs = Date.now();
      emitConnectorStatus({
        accountId: acc.id,
        connectorId: acc.connectorId,
        status: "connected",
        lastError: null,
      });
      return {
        accountId: acc.id,
        ok: true,
        status: "connected",
        identitySummary: acc.label,
        toolCount: 3,
        message: `Connected: ${acc.label}`,
      };
    },
    async updateConnectorAccount(input) {
      const acc = connectorAccounts.get(input.accountId);
      if (!acc) throw new Error(`Connector account '${input.accountId}' not found`);
      if (input.label != null) acc.label = input.label.trim() || acc.label;
      if (input.enabled != null) {
        acc.enabled = input.enabled;
        acc.status = input.enabled ? "connected" : "paused";
      }
      if (input.configJson != null) acc.configJson = input.configJson;
      acc.updatedAtMs = Date.now();
      emitConnectorStatus({
        accountId: acc.id,
        connectorId: acc.connectorId,
        status: acc.status,
        lastError: acc.lastError,
      });
      return { ...acc };
    },
    async deleteConnectorAccount(accountId) {
      const existed = connectorAccounts.delete(accountId);
      for (const [bid, b] of connectorBindings.entries()) {
        if (b.accountId === accountId) {
          connectorBindings.delete(bid);
        }
      }
      return existed;
    },
    async upsertConnectorBinding(input) {
      const existing = Array.from(connectorBindings.values()).find(
        (b) =>
          (input.id && b.id === input.id) ||
          (b.accountId === input.accountId &&
            b.projectId === input.projectId &&
            b.kind === input.kind),
      );
      const now = Date.now();
      const id = existing?.id ?? input.id ?? `conn-bind-${connectorSeq++}`;
      const record: ConnectorBindingRecord = {
        id,
        accountId: input.accountId,
        projectId: input.projectId,
        kind: input.kind,
        enabled: input.enabled,
        externalScopeJson: input.externalScopeJson,
        routingPolicyJson: input.routingPolicyJson,
        createdAtMs: existing?.createdAtMs ?? now,
        updatedAtMs: now,
      };
      connectorBindings.set(id, record);
      return { ...record };
    },
    async deleteConnectorBinding(bindingId) {
      return connectorBindings.delete(bindingId);
    },
    async listConnectorTools(accountId): Promise<ConnectorToolView[]> {
      const acc = connectorAccounts.get(accountId);
      if (!acc) return [];
      return [
        {
          qualifiedName: `conn_${acc.connectorId}_list_items`,
          name: "list_items",
          description: `List items from ${acc.label}`,
          readOnly: true,
          fingerprint: "abcdef012345",
        },
        {
          qualifiedName: `conn_${acc.connectorId}_create_item`,
          name: "create_item",
          description: `Create a new item in ${acc.label}`,
          readOnly: false,
          fingerprint: "6789abcdef01",
        },
      ];
    },
    async startConnectorPairing(accountId): Promise<PairingChallengeView_Serialize> {
      const acc = connectorAccounts.get(accountId);
      if (!acc) throw new Error(`Connector account '${accountId}' not found`);
      const code = "A7K3P9";
      const deepLinkUrl =
        acc.connectorId === "telegram" ? `https://t.me/seri_preview_bot?start=seri_${code}` : null;
      const isDirectMessage = acc.connectorId !== "discord";
      const candidate: PendingPairingCandidate_Serialize = {
        accountId: acc.id,
        connectorId: acc.connectorId,
        externalChatId: isDirectMessage ? "1948271" : "1494115830268952618",
        senderId: "1948271",
        senderDisplayName: "Preview Owner",
        isDirectMessage,
        receivedAtMs: Date.now(),
      };
      pendingPairings.set(acc.id, candidate);
      emitConnectorAuthProgress({
        kind: "pairing-candidate-received",
        accountId: acc.id,
        connectorId: acc.connectorId,
        senderId: candidate.senderId,
        senderDisplayName: candidate.senderDisplayName,
      });
      return {
        accountId: acc.id,
        connectorId: acc.connectorId,
        code,
        deepLinkUrl,
        expiresAtMs: Date.now() + 5 * 60 * 1_000,
      };
    },
    async listPendingPairings(): Promise<PendingPairingCandidate_Serialize[]> {
      return Array.from(pendingPairings.values()).map((c) => ({ ...c }));
    },
    async confirmConnectorPairing(accountId, senderId, projectId): Promise<ConnectorBindingRecord> {
      const cand = pendingPairings.get(accountId);
      if (!cand || cand.senderId !== senderId) {
        throw new Error("No matching pending pairing candidate found.");
      }
      pendingPairings.delete(accountId);
      const existing = Array.from(connectorBindings.values()).find(
        (b) => b.accountId === accountId && b.kind === "channel",
      );
      let prevPolicy: {
        allowedSenderIds?: string[];
        ownerDmChatId?: string | null;
        allowedChannelIds?: string[];
        implicitPrivateOwner?: boolean;
        remoteApprovalsEnabled?: boolean;
        respectChatPermissions?: boolean;
      } = {};
      if (existing) {
        try {
          prevPolicy = JSON.parse(existing.routingPolicyJson);
        } catch {
          prevPolicy = {};
        }
      }
      const nextSenders = Array.from(
        new Set([...(prevPolicy.allowedSenderIds ?? []), cand.senderId]),
      );
      const nextChannels = cand.isDirectMessage
        ? [...(prevPolicy.allowedChannelIds ?? [])]
        : Array.from(new Set([...(prevPolicy.allowedChannelIds ?? []), cand.externalChatId]));
      const nextOwnerDm = cand.isDirectMessage
        ? cand.externalChatId
        : prevPolicy.ownerDmChatId === cand.externalChatId
          ? null
          : (prevPolicy.ownerDmChatId ?? null);
      const now = Date.now();
      const id = existing?.id ?? `conn-bind-${connectorSeq++}`;
      const record: ConnectorBindingRecord = {
        id,
        accountId,
        projectId: projectId?.trim() || existing?.projectId || GENERAL_PROJECT_ID,
        kind: "channel",
        enabled: true,
        externalScopeJson: "{}",
        routingPolicyJson: JSON.stringify({
          allowedSenderIds: nextSenders,
          ownerDmChatId: nextOwnerDm,
          allowedChannelIds: nextChannels,
          implicitPrivateOwner: Boolean(prevPolicy.implicitPrivateOwner),
          remoteApprovalsEnabled: prevPolicy.remoteApprovalsEnabled !== false,
          respectChatPermissions: prevPolicy.respectChatPermissions !== false,
        }),
        createdAtMs: existing?.createdAtMs ?? now,
        updatedAtMs: now,
      };
      connectorBindings.set(id, record);
      // Mirror backend: auto-link the most recent unlinked bridge sub-thread for this connector.
      const unlinked = Array.from(sessions.values())
        .filter(
          (s) =>
            !s.archived &&
            s.integrationThread?.kind === "bridge" &&
            s.integrationThread.connectorId === cand.connectorId &&
            (s.integrationThread.accountId === accountId ||
              s.integrationThread.accountId == null) &&
            !s.integrationThread.linkedExternalChatId,
        )
        .sort((a, b) => b.updatedAtMs - a.updatedAtMs)[0];
      if (unlinked?.integrationThread) {
        sessions.set(unlinked.id, {
          ...unlinked,
          integrationThread: {
            ...unlinked.integrationThread,
            accountId,
            linkedExternalChatId: cand.externalChatId,
          },
          updatedAtMs: now,
        });
      }
      return { ...record };
    },
    async attachIntegrationThread(input): Promise<SessionSummary_Serialize> {
      const parent = sessions.get(input.parentSessionId);
      if (!parent) {
        throw new Error(`Parent session '${input.parentSessionId}' not found.`);
      }
      const rootParentId =
        parent.integrationThread != null ? (parent.parentSessionId ?? parent.id) : parent.id;
      const rootParent = sessions.get(rootParentId) ?? parent;
      const projDef = projects.get(parent.projectId)?.defaultRoute ?? null;
      const hasExplicitRoute = Boolean(input.modelProvider?.trim() && input.modelId?.trim());
      const hasParentRoute = Boolean(
        rootParent.modelProvider && rootParent.modelId && rootParent.credentialKind,
      );
      const resolvedRoute = hasExplicitRoute
        ? {
            modelProvider: input.modelProvider?.trim() ?? null,
            modelId: input.modelId?.trim() ?? null,
            credentialKind: input.credentialKind ?? null,
            credentialId: input.credentialId?.trim() || null,
            reasoningEffort: input.reasoningEffort ?? null,
          }
        : hasParentRoute
          ? {
              modelProvider: rootParent.modelProvider,
              modelId: rootParent.modelId,
              credentialKind: rootParent.credentialKind,
              credentialId: rootParent.credentialId,
              reasoningEffort: input.reasoningEffort ?? rootParent.reasoningEffort,
            }
          : projDef
            ? {
                modelProvider: projDef.providerId,
                modelId: projDef.modelId,
                credentialKind: projDef.credentialKind,
                credentialId: projDef.credentialId ?? null,
                reasoningEffort: input.reasoningEffort ?? projDef.reasoningEffort ?? null,
              }
            : {
                modelProvider: null,
                modelId: null,
                credentialKind: null,
                credentialId: null,
                reasoningEffort: input.reasoningEffort ?? null,
              };
      if (input.connectorId.startsWith("mcp:")) {
        const serverName = input.connectorId.slice(4).trim();
        const projectServers = mcpServersByProject.get(parent.projectId) ?? [];
        const matched =
          userMcpServers.get(serverName) ?? projectServers.find((s) => s.name === serverName);
        if (!matched) {
          throw new Error(`Unknown MCP server '${serverName}'.`);
        }
        const scopeLabel = input.scopeLabel?.trim() || matched.name;
        const now = nextTimestamp();
        const created: SessionSummary_Serialize = {
          id: nextId("sess"),
          projectId: parent.projectId,
          parentSessionId: rootParentId,
          forkFromSeq: null,
          title: scopeLabel,
          modelProvider: resolvedRoute.modelProvider,
          modelId: resolvedRoute.modelId,
          credentialKind: resolvedRoute.credentialKind,
          credentialId: resolvedRoute.credentialId,
          reasoningEffort: resolvedRoute.reasoningEffort,
          agentName: null,
          systemPromptOverride: null,
          workspaceMode: "inherit",
          worktreePath: null,
          worktreeBranch: null,
          executionDeviceId: null,
          executionSshHost: null,
          isolationMode: "local-checkout",
          agentState: "idle",
          unreadMailCount: 0,
          runtimeKind: "native",
          acpAgentId: null,
          acpSessionId: null,
          integrationThread: {
            connectorId: `mcp:${matched.name}`,
            accountId: null,
            kind: "mcp-thread",
            scopeLabel,
            scopedToolsOnly: input.scopedToolsOnly ?? true,
            readOnly: input.readOnly ?? false,
            watchIntervalMins: input.watchIntervalMins ?? null,
            unreadCount: 0,
            digestSummary: "",
            digestUpdatedAtMs: 0,
            routeInherited: !hasExplicitRoute,
            linkedExternalChatId: null,
          },
          pinned: false,
          archived: false,
          markedUnread: false,
          sortOrder: null,
          lastMessageAtMs: null,
          createdAtMs: now,
          updatedAtMs: now,
        };
        sessions.set(created.id, created);
        return { ...created };
      }
      const desc = connectorDescriptors.find((d) => d.id === input.connectorId);
      if (!desc) {
        throw new Error(`Unknown connector '${input.connectorId}'.`);
      }
      const resolvedAccount = input.accountId
        ? (connectorAccounts.get(input.accountId) ?? null)
        : (Array.from(connectorAccounts.values()).find(
            (acc) => acc.connectorId === input.connectorId && acc.enabled,
          ) ?? null);
      const kind = desc.capabilities.chatChannel ? "bridge" : "mcp-thread";
      const scopeLabel = input.scopeLabel?.trim() || desc.displayName;
      let linkedExternalChatId: string | null = null;
      if (kind === "bridge" && resolvedAccount) {
        const channelBinding = Array.from(connectorBindings.values()).find(
          (b) => b.accountId === resolvedAccount.id && b.kind === "channel",
        );
        let parsedPolicy: {
          ownerDmChatId?: string | null;
          allowedChannelIds?: string[];
        } = {};
        if (channelBinding) {
          try {
            parsedPolicy = JSON.parse(channelBinding.routingPolicyJson);
          } catch {
            parsedPolicy = {};
          }
        }
        linkedExternalChatId =
          input.externalChatId?.trim() ||
          parsedPolicy.allowedChannelIds?.find(
            (cid) => cid.toLowerCase() === scopeLabel.toLowerCase(),
          ) ||
          parsedPolicy.ownerDmChatId?.trim() ||
          parsedPolicy.allowedChannelIds?.find((cid) => cid.trim().length > 0)?.trim() ||
          null;
      }
      const now = nextTimestamp();
      const created: SessionSummary_Serialize = {
        id: nextId("sess"),
        projectId: parent.projectId,
        parentSessionId: rootParentId,
        forkFromSeq: null,
        title: scopeLabel,
        modelProvider: resolvedRoute.modelProvider,
        modelId: resolvedRoute.modelId,
        credentialKind: resolvedRoute.credentialKind,
        credentialId: resolvedRoute.credentialId,
        reasoningEffort: resolvedRoute.reasoningEffort,
        agentName: null,
        systemPromptOverride: null,
        workspaceMode: "inherit",
        worktreePath: null,
        worktreeBranch: null,
        executionDeviceId: null,
        executionSshHost: null,
        isolationMode: "local-checkout",
        agentState: "idle",
        unreadMailCount: 0,
        runtimeKind: "native",
        acpAgentId: null,
        acpSessionId: null,
        integrationThread: {
          connectorId: input.connectorId,
          accountId: resolvedAccount?.id ?? null,
          kind,
          scopeLabel,
          scopedToolsOnly: input.scopedToolsOnly ?? kind === "mcp-thread",
          readOnly: input.readOnly ?? false,
          watchIntervalMins: input.watchIntervalMins ?? null,
          unreadCount: 0,
          digestSummary: "",
          digestUpdatedAtMs: 0,
          routeInherited: !hasExplicitRoute,
          linkedExternalChatId,
        },
        pinned: false,
        archived: false,
        markedUnread: false,
        sortOrder: null,
        lastMessageAtMs: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(created.id, created);
      return { ...created };
    },
    async updateIntegrationThread(input): Promise<SessionSummary_Serialize> {
      const existing = sessions.get(input.sessionId);
      if (!existing?.integrationThread) {
        throw new Error(`Integration thread '${input.sessionId}' not found.`);
      }
      const nextScope =
        input.scopeLabel !== undefined && input.scopeLabel !== null
          ? input.scopeLabel.trim()
          : existing.integrationThread.scopeLabel;
      const updated: SessionSummary_Serialize = {
        ...existing,
        title: nextScope.length > 0 ? nextScope : existing.title,
        updatedAtMs: nextTimestamp(),
        integrationThread: {
          ...existing.integrationThread,
          scopeLabel: nextScope,
          scopedToolsOnly: input.scopedToolsOnly ?? existing.integrationThread.scopedToolsOnly,
          readOnly: input.readOnly ?? existing.integrationThread.readOnly,
          watchIntervalMins:
            input.watchIntervalMins !== undefined
              ? (input.watchIntervalMins ?? null)
              : existing.integrationThread.watchIntervalMins,
        },
      };
      sessions.set(updated.id, updated);
      return { ...updated };
    },
    async markIntegrationThreadRead(sessionId): Promise<SessionSummary_Serialize> {
      const existing = sessions.get(sessionId);
      if (!existing) {
        throw new Error(`Session '${sessionId}' not found.`);
      }
      if (!existing.integrationThread) {
        return { ...existing };
      }
      const updated: SessionSummary_Serialize = {
        ...existing,
        integrationThread: {
          ...existing.integrationThread,
          unreadCount: 0,
        },
      };
      sessions.set(updated.id, updated);
      return { ...updated };
    },
    async listTreeBlueprints(): Promise<TreeBlueprint_Serialize[]> {
      return Array.from(treeBlueprints.values())
        .sort((a, b) => b.updatedAtMs - a.updatedAtMs)
        .map((bp) => ({ ...bp, children: bp.children.map((ch) => ({ ...ch })) }));
    },
    async saveTreeBlueprintFromSession(input): Promise<TreeBlueprint_Serialize> {
      const target = sessions.get(input.sessionId);
      if (!target) {
        throw new Error(`Session '${input.sessionId}' not found.`);
      }
      const rootId =
        target.integrationThread != null ? (target.parentSessionId ?? target.id) : target.id;
      const root = sessions.get(rootId) ?? target;
      const name = input.name.trim();
      if (!name) {
        throw new Error("Blueprint name cannot be empty.");
      }
      const children: BlueprintChildSpec_Serialize[] = Array.from(sessions.values())
        .filter((s) => s.integrationThread != null && s.parentSessionId === root.id)
        .sort((a, b) => a.createdAtMs - b.createdAtMs)
        .map((child) => {
          const meta = child.integrationThread as NonNullable<typeof child.integrationThread>;
          return {
            connectorId: meta.connectorId,
            accountId: meta.accountId ?? null,
            scopeLabel: meta.scopeLabel || child.title,
            scopedToolsOnly: meta.scopedToolsOnly,
            readOnly: meta.readOnly,
            watchIntervalMins: meta.watchIntervalMins ?? null,
            routeInherited: meta.routeInherited,
            modelProvider: meta.routeInherited ? null : child.modelProvider,
            modelId: meta.routeInherited ? null : child.modelId,
            credentialKind: meta.routeInherited ? null : child.credentialKind,
            credentialId: meta.routeInherited ? null : child.credentialId,
            reasoningEffort: meta.routeInherited ? null : child.reasoningEffort,
          };
        });
      const now = nextTimestamp();
      const blueprint: TreeBlueprint_Serialize = {
        id: nextId("bp"),
        name,
        description: input.description?.trim() ?? "",
        agentName: root.agentName ?? null,
        systemPromptOverride: root.systemPromptOverride ?? null,
        workspaceMode: root.workspaceMode,
        modelProvider: root.modelProvider ?? null,
        modelId: root.modelId ?? null,
        credentialKind: root.credentialKind ?? null,
        credentialId: root.credentialId ?? null,
        reasoningEffort: root.reasoningEffort ?? null,
        children,
        createdAtMs: now,
        updatedAtMs: now,
      };
      treeBlueprints.set(blueprint.id, blueprint);
      return { ...blueprint, children: blueprint.children.map((ch) => ({ ...ch })) };
    },
    async instantiateTreeBlueprint(input): Promise<InstantiateTreeBlueprintResult_Serialize> {
      const blueprint = treeBlueprints.get(input.blueprintId);
      if (!blueprint) {
        throw new Error(`Tree blueprint '${input.blueprintId}' not found.`);
      }
      const project = projects.get(input.projectId);
      if (!project) {
        throw new Error(`Project '${input.projectId}' not found.`);
      }
      let agentName: string | null = null;
      if (blueprint.agentName) {
        const used = new Set(
          Array.from(sessions.values())
            .filter((s) => s.projectId === project.id && s.agentName)
            .map((s) => (s.agentName as string).toLowerCase()),
        );
        const base = blueprint.agentName.toLowerCase();
        if (!used.has(base)) {
          agentName = base;
        } else {
          let suffix = 2;
          while (used.has(`${base}-${suffix}`)) {
            suffix += 1;
          }
          agentName = `${base}-${suffix}`;
        }
      }
      const effectiveWorkspaceMode =
        blueprint.workspaceMode === "worktree" && project.roots.length === 0
          ? "inherit"
          : blueprint.workspaceMode;
      const projDef = project.defaultRoute ?? null;
      const hasBpRoute = Boolean(blueprint.modelProvider && blueprint.modelId);
      const now = nextTimestamp();
      const parent: SessionSummary_Serialize = {
        id: nextId("sess"),
        projectId: project.id,
        parentSessionId: null,
        forkFromSeq: null,
        title: input.title?.trim() || blueprint.name,
        modelProvider: hasBpRoute ? blueprint.modelProvider : (projDef?.providerId ?? null),
        modelId: hasBpRoute ? blueprint.modelId : (projDef?.modelId ?? null),
        credentialKind: hasBpRoute ? blueprint.credentialKind : (projDef?.credentialKind ?? null),
        credentialId: hasBpRoute ? blueprint.credentialId : (projDef?.credentialId ?? null),
        reasoningEffort:
          blueprint.reasoningEffort ?? (hasBpRoute ? null : (projDef?.reasoningEffort ?? null)),
        agentName,
        systemPromptOverride: blueprint.systemPromptOverride ?? null,
        workspaceMode: effectiveWorkspaceMode,
        worktreePath:
          effectiveWorkspaceMode === "worktree" && project.roots[0]
            ? `${project.roots[0]}/.seri-worktrees/${agentName ?? "agent"}`
            : null,
        worktreeBranch:
          effectiveWorkspaceMode === "worktree" ? `seri/${agentName ?? "agent"}` : null,
        executionDeviceId: null,
        executionSshHost: null,
        isolationMode: effectiveWorkspaceMode === "worktree" ? "git-worktree" : "local-checkout",
        agentState: "idle",
        unreadMailCount: 0,
        runtimeKind: "native",
        acpAgentId: null,
        acpSessionId: null,
        integrationThread: null,
        pinned: false,
        archived: false,
        markedUnread: false,
        sortOrder: null,
        lastMessageAtMs: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(parent.id, parent);

      const children: SessionSummary_Serialize[] = [];
      for (const spec of blueprint.children) {
        const desc = spec.connectorId.startsWith("mcp:")
          ? null
          : (connectorDescriptors.find((d) => d.id === spec.connectorId) ?? null);
        const kind = desc?.capabilities.chatChannel ? "bridge" : "mcp-thread";
        const usePinned = !spec.routeInherited && Boolean(spec.modelProvider && spec.modelId);
        const childNow = nextTimestamp();
        const child: SessionSummary_Serialize = {
          id: nextId("sess"),
          projectId: project.id,
          parentSessionId: parent.id,
          forkFromSeq: null,
          title: spec.scopeLabel || desc?.displayName || spec.connectorId,
          modelProvider: usePinned ? spec.modelProvider : parent.modelProvider,
          modelId: usePinned ? spec.modelId : parent.modelId,
          credentialKind: usePinned ? spec.credentialKind : parent.credentialKind,
          credentialId: usePinned ? spec.credentialId : parent.credentialId,
          reasoningEffort: usePinned ? spec.reasoningEffort : parent.reasoningEffort,
          agentName: null,
          systemPromptOverride: null,
          workspaceMode: "inherit",
          worktreePath: null,
          worktreeBranch: null,
          executionDeviceId: null,
          executionSshHost: null,
          isolationMode: "local-checkout",
          agentState: "idle",
          unreadMailCount: 0,
          runtimeKind: "native",
          acpAgentId: null,
          acpSessionId: null,
          integrationThread: {
            connectorId: spec.connectorId,
            accountId: spec.accountId ?? null,
            kind,
            scopeLabel: spec.scopeLabel,
            scopedToolsOnly: spec.scopedToolsOnly,
            readOnly: spec.readOnly,
            watchIntervalMins: spec.watchIntervalMins ?? null,
            unreadCount: 0,
            digestSummary: "",
            digestUpdatedAtMs: 0,
            routeInherited: !usePinned,
            linkedExternalChatId: null,
          },
          pinned: false,
          archived: false,
          markedUnread: false,
          sortOrder: null,
          lastMessageAtMs: null,
          createdAtMs: childNow,
          updatedAtMs: childNow,
        };
        sessions.set(child.id, child);
        children.push({ ...child });
      }
      return { parent: { ...parent }, children };
    },
    async deleteTreeBlueprint(blueprintId): Promise<boolean> {
      return treeBlueprints.delete(blueprintId);
    },
    subscribeConnectorStatusEvents(listener) {
      connectorStatusListeners.add(listener);
      return () => {
        connectorStatusListeners.delete(listener);
      };
    },
    subscribeConnectorAuthProgress(listener) {
      connectorAuthListeners.add(listener);
      return () => {
        connectorAuthListeners.delete(listener);
      };
    },
    subscribeAppEvent() {
      return () => {};
    },
    async getRemoteHostStatus(): Promise<RemoteHostStatus_Serialize> {
      return {
        config: { ...previewRemoteConfig },
        running: previewRemoteConfig.enabled,
        boundAddr: previewRemoteConfig.enabled ? `127.0.0.1:${previewRemoteConfig.port}` : null,
        connectUrls: previewRemoteConfig.enabled
          ? [
              ...(previewRemoteConfig.publicBaseUrl ? [previewRemoteConfig.publicBaseUrl] : []),
              `http://127.0.0.1:${previewRemoteConfig.port}`,
            ]
          : [],
        activeConnections: 0,
        onlineDeviceIds: [],
        pairedDevices: [...previewPairedDevices],
        pendingPairings: [],
        activePairing: previewActivePairing,
        lastError: null,
      };
    },
    async setRemoteHostEnabled(enabled): Promise<RemoteHostStatus_Serialize> {
      previewRemoteConfig = { ...previewRemoteConfig, enabled };
      if (!enabled) {
        previewActivePairing = null;
      }
      const next = await this.getRemoteHostStatus();
      for (const l of remoteStatusListeners) l(next);
      return next;
    },
    async updateRemoteHostConfig(input): Promise<RemoteHostStatus_Serialize> {
      previewRemoteConfig = {
        ...previewRemoteConfig,
        enabled: input.enabled ?? previewRemoteConfig.enabled,
        bindMode: input.bindMode ?? previewRemoteConfig.bindMode,
        port: input.port ?? previewRemoteConfig.port,
        hostName: input.hostName?.trim() || previewRemoteConfig.hostName,
        publicBaseUrl:
          input.publicBaseUrl !== undefined
            ? input.publicBaseUrl?.trim() || null
            : previewRemoteConfig.publicBaseUrl,
      };
      if (!previewRemoteConfig.enabled) {
        previewActivePairing = null;
      }
      const next = await this.getRemoteHostStatus();
      for (const l of remoteStatusListeners) l(next);
      return next;
    },
    async startRemotePairing(): Promise<RemotePairingChallenge> {
      previewRemoteConfig = { ...previewRemoteConfig, enabled: true };
      const base =
        previewRemoteConfig.publicBaseUrl || `http://127.0.0.1:${previewRemoteConfig.port}`;
      previewActivePairing = {
        pairUrl: `${base}/?pair=preview-token`,
        confirmationCode: "SER-100",
        qrSvg:
          '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><path fill="currentColor" d="M1 1h3v3H1zM5 1h3v3H5zM1 5h3v3H1zM6 6h2v2H6z"/></svg>',
        expiresAtMs: Date.now() + 300_000,
      };
      const next = await this.getRemoteHostStatus();
      for (const l of remoteStatusListeners) l(next);
      return previewActivePairing;
    },
    async cancelRemotePairing(): Promise<void> {
      previewActivePairing = null;
      const next = await this.getRemoteHostStatus();
      for (const l of remoteStatusListeners) l(next);
    },
    async confirmRemotePairing(_requestId, deviceName): Promise<PairedDeviceRecord_Serialize> {
      const now = Date.now();
      const rec: PairedDeviceRecord_Serialize = {
        id: `preview-dev-${now}`,
        name: deviceName?.trim() || "iPhone",
        platform: "iOS",
        role: "companion",
        createdAtMs: now,
        lastSeenMs: now,
        revokedAtMs: null,
      };
      previewPairedDevices.unshift(rec);
      previewActivePairing = null;
      const next = await this.getRemoteHostStatus();
      for (const l of remoteStatusListeners) l(next);
      return rec;
    },
    async rejectRemotePairing(): Promise<boolean> {
      return true;
    },
    async renamePairedDevice(deviceId, name): Promise<PairedDeviceRecord_Serialize> {
      const found = previewPairedDevices.find((d) => d.id === deviceId);
      if (!found) throw new Error("Paired device not found.");
      found.name = name.trim() || found.name;
      const next = await this.getRemoteHostStatus();
      for (const l of remoteStatusListeners) l(next);
      return { ...found };
    },
    async revokePairedDevice(deviceId): Promise<boolean> {
      const idx = previewPairedDevices.findIndex((d) => d.id === deviceId);
      if (idx === -1) return false;
      previewPairedDevices.splice(idx, 1);
      const next = await this.getRemoteHostStatus();
      for (const l of remoteStatusListeners) l(next);
      return true;
    },
    subscribeRemoteStatusEvents(listener) {
      remoteStatusListeners.add(listener);
      return () => {
        remoteStatusListeners.delete(listener);
      };
    },
    async getSyncStatus(): Promise<SyncStatusView_Serialize> {
      return { ...previewSyncStatus };
    },
    async initializeSyncVault(deviceName): Promise<InitSyncVaultResult> {
      const vaultId = `vault-preview-${Date.now()}`;
      previewSyncRecoveryCode = "SERI-AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH-JJJJ-KKKK-MMMM-NNNN";
      previewSyncStatus = {
        ...previewSyncStatus,
        configured: true,
        vaultId,
        deviceName: deviceName?.trim() || previewSyncStatus.deviceName,
      };
      for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      return {
        vaultId,
        recoveryCode: previewSyncRecoveryCode,
        deviceId: previewSyncStatus.deviceId,
      };
    },
    async joinSyncVault(vaultId, recoveryCode, deviceName): Promise<SyncStatusView_Serialize> {
      previewSyncRecoveryCode = recoveryCode.trim();
      previewSyncStatus = {
        ...previewSyncStatus,
        configured: true,
        vaultId: vaultId.trim(),
        deviceName: deviceName?.trim() || previewSyncStatus.deviceName,
      };
      for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      return { ...previewSyncStatus };
    },
    async getSyncRecoveryCode(): Promise<string> {
      if (!previewSyncRecoveryCode) {
        throw new Error("Sync vault has not been set up on this computer.");
      }
      return previewSyncRecoveryCode;
    },
    async bindProjectLocalRoots(projectId, roots): Promise<Project> {
      const proj = projects.get(projectId);
      if (!proj) {
        throw new Error(`Project '${projectId}' not found.`);
      }
      const updated: Project = {
        ...proj,
        roots: dedupeRoots(roots),
        updatedAtMs: Date.now(),
      };
      projects.set(projectId, updated);
      return { ...updated, roots: [...updated.roots] };
    },
    async claimScheduleOwnership(): Promise<boolean> {
      return true;
    },
    async claimConnectorOwnership(): Promise<boolean> {
      return true;
    },
    async probeSyncFolder(folderPath): Promise<SyncFolderProbe_Serialize> {
      const clean = folderPath.trim();
      const parts = clean.split(/[\\/]+/).filter(Boolean);
      const folderName = parts[parts.length - 1] || clean || "Sync folder";
      return {
        path: clean,
        folderName,
        existingVaultId: clean.toLowerCase().includes("existing") ? "vault-preview-existing" : null,
      };
    },
    async configureSyncFolder(input): Promise<ConfigureSyncResult_Serialize> {
      const clean = input.folderPath.trim();
      const parts = clean.split(/[\\/]+/).filter(Boolean);
      const label = parts[parts.length - 1] || clean;
      const isJoining = Boolean(input.recoveryCode?.trim());
      const now = Date.now();
      const createdCode =
        isJoining || previewSyncRecoveryCode
          ? null
          : "SERI-AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH-JJJJ-KKKK-MMMM-NNNN";
      if (createdCode) {
        previewSyncRecoveryCode = createdCode;
      } else if (input.recoveryCode?.trim()) {
        previewSyncRecoveryCode = input.recoveryCode.trim();
      }
      previewSyncStatus = {
        ...previewSyncStatus,
        configured: true,
        vaultId: previewSyncStatus.vaultId ?? `vault-preview-${now}`,
        deviceName: input.deviceName?.trim() || previewSyncStatus.deviceName,
        transportKind: "folder",
        transportLabel: label,
        lastSyncAtMs: now,
        lastError: null,
      };
      for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      return {
        status: { ...previewSyncStatus },
        createdRecoveryCode: createdCode,
        report: {
          pushedSegment: true,
          pushedOps: 2,
          pushedBlobs: 0,
          pulledSegments: isJoining ? 1 : 0,
          appliedOps: isJoining ? 2 : 0,
          pulledBlobs: 0,
          autoForkedSessions: 0,
          policyConflictsStaged: 0,
          syncedAtMs: now,
        },
      };
    },
    async configureSyncS3(input): Promise<ConfigureSyncResult_Serialize> {
      const now = Date.now();
      const createdCode = previewSyncRecoveryCode
        ? null
        : "SERI-AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH-JJJJ-KKKK-MMMM-NNNN";
      if (createdCode) previewSyncRecoveryCode = createdCode;
      previewSyncStatus = {
        ...previewSyncStatus,
        configured: true,
        vaultId: previewSyncStatus.vaultId ?? `vault-preview-${now}`,
        transportKind: "s3",
        transportLabel: `S3 · ${input.bucket.trim()}`,
        lastSyncAtMs: now,
        lastError: null,
      };
      for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      return {
        status: { ...previewSyncStatus },
        createdRecoveryCode: createdCode,
        report: {
          pushedSegment: true,
          pushedOps: 1,
          pushedBlobs: 0,
          pulledSegments: 0,
          appliedOps: 0,
          pulledBlobs: 0,
          autoForkedSessions: 0,
          policyConflictsStaged: 0,
          syncedAtMs: now,
        },
      };
    },
    async configureSyncWebdav(input): Promise<ConfigureSyncResult_Serialize> {
      const now = Date.now();
      const createdCode = previewSyncRecoveryCode
        ? null
        : "SERI-AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH-JJJJ-KKKK-MMMM-NNNN";
      if (createdCode) previewSyncRecoveryCode = createdCode;
      previewSyncStatus = {
        ...previewSyncStatus,
        configured: true,
        vaultId: previewSyncStatus.vaultId ?? `vault-preview-${now}`,
        transportKind: "web-dav",
        transportLabel: `WebDAV · ${input.baseUrl.trim()}`,
        lastSyncAtMs: now,
        lastError: null,
      };
      for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      return {
        status: { ...previewSyncStatus },
        createdRecoveryCode: createdCode,
        report: {
          pushedSegment: true,
          pushedOps: 1,
          pushedBlobs: 0,
          pulledSegments: 0,
          appliedOps: 0,
          pulledBlobs: 0,
          autoForkedSessions: 0,
          policyConflictsStaged: 0,
          syncedAtMs: now,
        },
      };
    },
    async configureSyncGoogleDrive(): Promise<ConfigureSyncResult_Serialize> {
      const now = Date.now();
      const createdCode = previewSyncRecoveryCode
        ? null
        : "SERI-AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH-JJJJ-KKKK-MMMM-NNNN";
      if (createdCode) previewSyncRecoveryCode = createdCode;
      previewSyncStatus = {
        ...previewSyncStatus,
        configured: true,
        vaultId: previewSyncStatus.vaultId ?? `vault-preview-${now}`,
        transportKind: "google-drive",
        transportLabel: "Google Drive",
        lastSyncAtMs: now,
        lastError: null,
      };
      for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      return {
        status: { ...previewSyncStatus },
        createdRecoveryCode: createdCode,
        report: {
          pushedSegment: true,
          pushedOps: 1,
          pushedBlobs: 0,
          pulledSegments: 0,
          appliedOps: 0,
          pulledBlobs: 0,
          autoForkedSessions: 0,
          policyConflictsStaged: 0,
          syncedAtMs: now,
        },
      };
    },
    async cancelSyncGoogleDriveAuth(): Promise<boolean> {
      return true;
    },
    async disableSync(): Promise<SyncStatusView_Serialize> {
      previewSyncStatus = {
        ...previewSyncStatus,
        configured: false,
        transportKind: "none",
        transportLabel: null,
        lastError: null,
      };
      for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      return { ...previewSyncStatus };
    },
    async runSyncNow(): Promise<SyncRunReport> {
      const now = Date.now();
      previewSyncStatus = { ...previewSyncStatus, lastSyncAtMs: now, lastError: null };
      for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      return {
        pushedSegment: false,
        pushedOps: 0,
        pushedBlobs: 0,
        pulledSegments: 0,
        appliedOps: 0,
        pulledBlobs: 0,
        autoForkedSessions: 0,
        policyConflictsStaged: 0,
        syncedAtMs: now,
      };
    },
    async startComputerPairing(): Promise<ComputerPairingInvite> {
      return {
        code: "seri-peer://v1/preview-pairing-code",
        qrSvg:
          '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><path fill="currentColor" d="M1 1h3v3H1zM5 1h3v3H5zM1 5h3v3H1zM6 6h2v2H6z"/></svg>',
        nodeId: "preview-node-id",
        expiresAtMs: Date.now() + 300_000,
      };
    },
    async cancelComputerPairing(): Promise<void> {},
    async pairWithComputer(inviteCode): Promise<ConfigureSyncResult_Serialize> {
      if (!inviteCode.trim().startsWith("seri-peer://v1/")) {
        throw new Error(
          "Invalid computer pairing code. Copy the full code starting with seri-peer://v1/.",
        );
      }
      const now = Date.now();
      const peer: TrustedPeerRecord_Serialize = {
        nodeId: `peer-${now}`,
        name: "MacBook Pro",
        directAddrs: [],
        relayUrl: null,
        hostUrl: null,
        addedAtMs: now,
        lastSeenMs: now,
      };
      previewP2pPeers = [...previewP2pPeers, peer];
      previewSyncStatus = {
        ...previewSyncStatus,
        configured: true,
        vaultId: previewSyncStatus.vaultId ?? `vault-preview-${now}`,
        transportKind: "iroh-peer",
        transportLabel: `Direct P2P (${previewP2pPeers.length} ${previewP2pPeers.length === 1 ? "computer" : "computers"})`,
        lastSyncAtMs: now,
        lastError: null,
      };
      for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      return {
        status: { ...previewSyncStatus },
        createdRecoveryCode: null,
        report: {
          pushedSegment: true,
          pushedOps: 1,
          pushedBlobs: 0,
          pulledSegments: 1,
          appliedOps: 2,
          pulledBlobs: 0,
          autoForkedSessions: 0,
          policyConflictsStaged: 0,
          syncedAtMs: now,
        },
      };
    },
    async listTrustedP2pPeers(): Promise<TrustedPeerRecord_Serialize[]> {
      return [...previewP2pPeers];
    },
    async removeTrustedP2pPeer(nodeId): Promise<boolean> {
      const before = previewP2pPeers.length;
      previewP2pPeers = previewP2pPeers.filter((p) => p.nodeId !== nodeId);
      if (previewSyncStatus.transportKind === "iroh-peer") {
        previewSyncStatus = {
          ...previewSyncStatus,
          configured: previewP2pPeers.length > 0,
          transportKind: previewP2pPeers.length > 0 ? "iroh-peer" : "none",
          transportLabel:
            previewP2pPeers.length > 0 ? `Direct P2P (${previewP2pPeers.length} computer)` : null,
        };
        for (const l of syncStatusListeners) l({ ...previewSyncStatus });
      }
      return previewP2pPeers.length !== before;
    },
    subscribeSyncStatusEvents(listener) {
      syncStatusListeners.add(listener);
      return () => {
        syncStatusListeners.delete(listener);
      };
    },
    async terminalListShells(): Promise<ShellProfile_Serialize[]> {
      return previewShells.map((s) => ({ ...s, defaultArgs: [...s.defaultArgs] }));
    },
    async terminalList(projectId = null): Promise<TerminalMeta_Serialize[]> {
      return Array.from(previewTerminals.values())
        .filter((t) => !projectId || t.projectId === projectId)
        .map((t) => ({ ...t, size: { ...t.size }, lease: { ...t.lease } }));
    },
    async terminalCreate(input: TerminalCreateInput_Deserialize): Promise<TerminalMeta_Serialize> {
      const id = nextId("term");
      const profile =
        previewShells.find(
          (s) => s.id === (input.shellId ?? previewTerminalConfig.defaultShellId),
        ) ?? previewShells[0];
      const project = projects.get(input.projectId);
      const cwd = input.workingDir ?? project?.roots[0] ?? "/workspace";
      const now = nextTimestamp();
      const meta: TerminalMeta_Serialize = {
        id,
        projectId: input.projectId,
        sessionId: input.sessionId ?? null,
        subagentRunId: null,
        scope: input.scope ?? (input.sessionId ? "session" : "project"),
        kind: "shell",
        label: input.label?.trim() || profile?.label || "Shell",
        title: profile?.label || "Shell",
        shellId: profile?.id ?? "pwsh",
        shellLabel: profile?.label ?? "PowerShell 7",
        shellFamily: profile?.family ?? "power-shell",
        initialCwd: cwd,
        currentCwd: cwd,
        command: null,
        workerLabel: null,
        worktreeBranch: null,
        size: { cols: input.cols ?? 100, rows: input.rows ?? 32 },
        lease: { kind: "user-owned", allowAgentObserve: false, leaseEpoch: 1 },
        activity: { kind: "prompt-ready" },
        altScreen: false,
        exitCode: null,
        startedAtMs: now,
        finishedAtMs: null,
        lastActivityAtMs: now,
        outputBytes: 0,
        unreadLines: 0,
        tailPreview: `PS ${cwd}> `,
      };
      previewTerminals.set(id, meta);
      previewTerminalBuffers.set(id, `PS ${cwd}> `);
      return { ...meta, size: { ...meta.size }, lease: { ...meta.lease } };
    },
    async terminalAttach(terminalId, cols, rows, onEvent): Promise<TerminalMeta_Serialize> {
      const existing = previewTerminals.get(terminalId);
      if (!existing) {
        throw new Error(`Terminal '${terminalId}' not found.`);
      }
      existing.size = { cols, rows };
      const buf = previewTerminalBuffers.get(terminalId) ?? "";
      previewTerminalStreams.set(terminalId, { seq: 1, onEvent });
      onEvent({
        kind: "snapshot",
        seq: 1,
        ansi: buf,
        cols,
        rows,
        dropped_bytes: 0,
      });
      return { ...existing, size: { ...existing.size }, lease: { ...existing.lease } };
    },
    async terminalDetach(terminalId): Promise<void> {
      previewTerminalStreams.delete(terminalId);
    },
    async terminalWriteUser(terminalId, data): Promise<void> {
      const existing = previewTerminals.get(terminalId);
      if (!existing) throw new Error(`Terminal '${terminalId}' not found.`);
      const prev = previewTerminalBuffers.get(terminalId) ?? "";
      const next = prev + data;
      previewTerminalBuffers.set(terminalId, next);
      existing.outputBytes += data.length;
      existing.lastActivityAtMs = nextTimestamp();
      const stream = previewTerminalStreams.get(terminalId);
      if (stream) {
        stream.seq += 1;
        stream.onEvent({
          kind: "deltaUtf8",
          seq: stream.seq,
          data,
          byte_len: data.length,
        });
      }
    },
    async terminalResize(terminalId, cols, rows): Promise<void> {
      const existing = previewTerminals.get(terminalId);
      if (existing) {
        existing.size = { cols, rows };
      }
    },
    async terminalAck(): Promise<void> {},
    async terminalTakeControl(terminalId): Promise<TerminalMeta_Serialize> {
      const existing = previewTerminals.get(terminalId);
      if (!existing) throw new Error(`Terminal '${terminalId}' not found.`);
      existing.lease = {
        kind: "user-owned",
        allowAgentObserve: false,
        leaseEpoch: existing.lease.leaseEpoch + 1,
      };
      return { ...existing, size: { ...existing.size }, lease: { ...existing.lease } };
    },
    async terminalHandBack(terminalId, sessionId): Promise<TerminalMeta_Serialize> {
      const existing = previewTerminals.get(terminalId);
      if (!existing) throw new Error(`Terminal '${terminalId}' not found.`);
      existing.lease = {
        kind: "shared-observe",
        ownerSessionId: sessionId,
        leaseEpoch: existing.lease.leaseEpoch + 1,
      };
      return { ...existing, size: { ...existing.size }, lease: { ...existing.lease } };
    },
    async terminalSetShare(terminalId, allowAgentObserve): Promise<TerminalMeta_Serialize> {
      const existing = previewTerminals.get(terminalId);
      if (!existing) throw new Error(`Terminal '${terminalId}' not found.`);
      existing.lease = {
        kind: "user-owned",
        allowAgentObserve,
        leaseEpoch: existing.lease.leaseEpoch + 1,
      };
      return { ...existing, size: { ...existing.size }, lease: { ...existing.lease } };
    },
    async terminalSignal(terminalId, action): Promise<void> {
      const existing = previewTerminals.get(terminalId);
      if (!existing) return;
      if (action === "terminate" || action === "kill") {
        existing.activity = { kind: "stopped" };
        existing.finishedAtMs = nextTimestamp();
      }
    },
    async terminalClose(terminalId): Promise<void> {
      const stream = previewTerminalStreams.get(terminalId);
      stream?.onEvent({ kind: "closed", exit_code: 0 });
      previewTerminalStreams.delete(terminalId);
      previewTerminals.delete(terminalId);
      previewTerminalBuffers.delete(terminalId);
    },
    async getTerminalConfig(): Promise<TerminalToolConfig_Serialize> {
      return {
        ...previewTerminalConfig,
        customShell: previewTerminalConfig.customShell
          ? {
              ...previewTerminalConfig.customShell,
              args: [...previewTerminalConfig.customShell.args],
            }
          : null,
      };
    },
    async updateTerminalConfig(
      config: TerminalToolConfig_Deserialize,
    ): Promise<TerminalToolConfig_Serialize> {
      previewTerminalConfig = {
        enabled: config.enabled,
        defaultShellId: config.defaultShellId ?? null,
        loadUserProfileForAgent: config.loadUserProfileForAgent,
        allowWslForAgent: config.allowWslForAgent,
        osContainmentEnabled: config.osContainmentEnabled,
        customShell: config.customShell
          ? {
              label: config.customShell.label ?? null,
              executable: config.customShell.executable,
              args: [...(config.customShell.args ?? [])],
            }
          : null,
      };
      return {
        ...previewTerminalConfig,
        customShell: previewTerminalConfig.customShell
          ? {
              ...previewTerminalConfig.customShell,
              args: [...previewTerminalConfig.customShell.args],
            }
          : null,
      };
    },
    async getExecutionEnvironments(projectId): Promise<ExecutionEnvironmentsView_Serialize> {
      const project = projects.get(projectId);
      const hasLocalRoot = Boolean(
        project && project.kind !== "general" && project.roots.length > 0,
      );
      return {
        selfDeviceId: "preview-local-device",
        selfDeviceName: "This Computer",
        syncConfigured: false,
        environments: [
          {
            deviceId: "preview-local-device",
            nodeId: null,
            name: "This Computer",
            isLocal: true,
            online: true,
            os: "windows",
            role: "workstation",
            gpuSummary: null,
            localModels: [],
            hasLocalRoot,
            gitState: {
              projectId,
              hasLocalRoot,
              isGitRepo: hasLocalRoot,
              currentBranch: hasLocalRoot ? "dev" : null,
              localBranches: hasLocalRoot ? ["dev", "main"] : [],
              remoteBranches: hasLocalRoot ? ["origin/dev", "origin/main"] : [],
              hasRemote: hasLocalRoot,
              githubConnected: false,
            },
            lastSeenMs: nextTimestamp(),
          },
        ],
      };
    },
    async refreshMeshCapabilities(projectId): Promise<ExecutionEnvironmentsView_Serialize> {
      return this.getExecutionEnvironments(projectId);
    },
    async updateSessionExecutionTarget(
      sessionId: string,
      input: UpdateSessionExecutionTargetInput_Deserialize,
    ): Promise<ExecutionTargetUpdateOutcome_Serialize> {
      const session = sessions.get(sessionId);
      if (!session) throw new Error(`Session '${sessionId}' not found.`);
      if (input.executionDeviceId !== undefined) {
        session.executionDeviceId = input.executionDeviceId ?? null;
        if (input.executionSshHost === undefined) {
          session.executionSshHost = null;
        }
      }
      if (input.executionSshHost !== undefined) {
        session.executionSshHost = input.executionSshHost ?? null;
        if (session.executionSshHost !== null) {
          session.executionDeviceId = null;
        }
      }
      if (input.isolationMode !== undefined && input.isolationMode !== null) {
        session.isolationMode = input.isolationMode;
      }
      session.updatedAtMs = nextTimestamp();
      return {
        session: { ...session },
        requiresFork: false,
        reason: null,
      };
    },
    async forkSessionToEnvironment(
      sessionId: string,
      targetDeviceId: string | null,
      isolationMode: WorkspaceIsolationMode | null,
      newTitle?: string | null,
    ): Promise<SessionSummary_Serialize> {
      const base = sessions.get(sessionId);
      if (!base) throw new Error(`Session '${sessionId}' not found.`);
      const now = nextTimestamp();
      const baseMessages = messages.filter((m) => m.sessionId === base.id);
      const forked: SessionSummary_Serialize = {
        ...base,
        id: `preview-fork-${now}`,
        parentSessionId: base.id,
        forkFromSeq: Math.max(0, baseMessages.length - 1),
        title: newTitle?.trim() || `${base.title} (fork)`,
        executionDeviceId: targetDeviceId,
        isolationMode: isolationMode ?? base.isolationMode,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(forked.id, forked);
      for (const msg of baseMessages) {
        messages.push({ ...msg, sessionId: forked.id });
      }
      return { ...forked };
    },
    async switchLocalGitBranch(
      projectId: string,
      branch: string,
    ): Promise<SwitchLocalGitBranchResult_Serialize> {
      return {
        branch,
        gitState: {
          projectId,
          hasLocalRoot: true,
          isGitRepo: true,
          currentBranch: branch,
          localBranches: [branch, "main"].filter((v, idx, arr) => arr.indexOf(v) === idx),
          remoteBranches: ["origin/dev", "origin/main"],
          hasRemote: true,
          githubConnected: false,
        },
      };
    },
    async meshFetchProjectFile(): Promise<MeshFetchedFile> {
      throw new Error("Cross-device file fetch is only available in desktop runtime.");
    },
    async meshProxyLocalModel(): Promise<MeshProxyLocalModelResponse> {
      throw new Error("Cross-device local model proxy is only available in desktop runtime.");
    },
    async listSshHosts(): Promise<SshHostOption_Serialize[]> {
      return [];
    },
    async configureSshHost(input): Promise<SshHostOption_Serialize> {
      return {
        hostAlias: input.hostAlias,
        hostname: null,
        user: null,
        sshPort: null,
        daemonPort: input.daemonPort ?? 47892,
        connected: false,
        localTunnelPort: null,
        hasDaemonToken: Boolean(input.daemonToken?.trim()),
        remoteHostName: null,
        lastUsedAtMs: nextTimestamp(),
        fromSshConfig: false,
      };
    },
    async connectSshHost(hostAlias): Promise<SshTunnelConnectionStatus_Serialize> {
      return {
        hostAlias,
        connected: true,
        localPort: 54789,
        daemonPort: 47892,
        remoteHostName: hostAlias,
        remoteVersion: "0.11.0",
      };
    },
    async disconnectSshHost(): Promise<boolean> {
      return true;
    },
    async createPreviewTunnel(input): Promise<PreviewTunnelView_Serialize> {
      if (input.targetPort < 1024) {
        throw new Error("Preview tunnels only allow non-privileged loopback ports (1024-65535).");
      }
      const host = (input.targetHost ?? "127.0.0.1").trim();
      if (host !== "127.0.0.1" && host !== "::1" && host !== "localhost") {
        throw new Error(`Refusing non-loopback preview tunnel target '${host}'.`);
      }
      const now = nextTimestamp();
      const id = nextId("preview");
      const listenPort = 54000 + (previewTunnels.size % 1000) + 1;
      const view: PreviewTunnelView_Serialize = {
        id,
        sessionId: input.sessionId ?? null,
        targetPort: input.targetPort,
        listenPort,
        label: input.label?.trim() || null,
        previewUrls: [`http://127.0.0.1:${listenPort}/_seri_auth?ticket=preview-${id}`],
        createdAtMs: now,
        expiresAtMs: now + (input.ttlSeconds ?? 3600) * 1000,
      };
      previewTunnels.set(id, view);
      return { ...view };
    },
    async listPreviewTunnels(): Promise<PreviewTunnelView_Serialize[]> {
      return Array.from(previewTunnels.values()).map((t) => ({ ...t }));
    },
    async revokePreviewTunnel(tunnelId): Promise<boolean> {
      return previewTunnels.delete(tunnelId);
    },
    async peekTerminalSnapshot(terminalId): Promise<TerminalPeekSnapshot> {
      return {
        terminalId,
        label: "dev-server",
        currentCwd: "/workspace",
        activityKind: "running",
        isSecretBlind: false,
        text: "VITE ready in 210 ms\nLocal: http://127.0.0.1:5173/",
        truncated: false,
      };
    },
    async getWebauthnStatus(): Promise<WebAuthnStatusView_Serialize> {
      return {
        eligible: false,
        rpId: null,
        reason:
          "WebAuthn biometric approval requires an HTTPS domain (for example Tailscale Serve *.ts.net).",
      };
    },
    async transcribeRemoteAudio(): Promise<RemoteAudioTranscriptionView> {
      return {
        text: "Transcribed voice note from phone",
        routeLabel: "Local · Whisper Tiny",
      };
    },
    async getOsWatcherStatus(): Promise<OsWatcherRuntimeStatus> {
      const osSchedules = Array.from(schedulesMap.values()).filter(
        (s) => s.enabled && s.triggerKind === "os-event",
      );
      return {
        activeWatcherCount: osSchedules.length,
        totalFiredEvents: 0,
        watchers: osSchedules.map((s) => ({
          scheduleId: s.id,
          name: s.name,
          triggerKind: "fs-watch",
          targetSummary: s.triggerConfigJson ?? "OS Event",
          firesLastHour: 0,
          maxFiresPerHour: 10,
          circuitOpen: false,
        })),
      };
    },
    async sendWakeOnLan(macAddress, broadcastAddr = null): Promise<WolResult> {
      return {
        macAddress: macAddress.toUpperCase(),
        broadcastAddr: `${broadcastAddr ?? "255.255.255.255"}:9`,
        bytesSent: 102,
      };
    },
    async toggleQuickOverlay(): Promise<void> {},
  };
}

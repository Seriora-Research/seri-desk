import { Channel } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import {
  type AcpLoginOutcome,
  type AcpRuntimeStatus,
  type AddApiKeyAccountResult_Serialize,
  type ApiKeyAccountView,
  type AppInfo,
  type ArchivistConfig,
  type AttachedImageView,
  type BrowserConfig_Deserialize,
  type BrowserRuntimeStatus_Serialize,
  type CatalogModel_Serialize,
  type ChatMessageView_Serialize,
  type CheckpointRecord,
  type CodexOAuthConfig,
  type CompactionOutcomeView,
  type CreateAgentSessionRequest_Deserialize,
  type CreateLocalEndpointInput,
  type CreateProjectInput,
  type CreateScheduleInput_Deserialize,
  type CreateSessionInput_Deserialize,
  type CredentialAccountRecord_Serialize,
  type CredentialAccountsOverview_Serialize,
  commands,
  type DesktopPreferences_Deserialize,
  type DesktopPreferences_Serialize,
  type DeviceFlowChallenge,
  type DiagnosticsReport_Serialize,
  type GenerateSessionTitleInput_Deserialize,
  type GrokOAuthConfig,
  type HooksTrustStatusView_Serialize,
  type InterruptResponse_Deserialize,
  type KeyValidationResult_Serialize,
  type LocalEndpointDiscovery_Serialize,
  type LocalEndpointRecord,
  type LocalHealthStatus,
  type LocalModelOverrideRecord_Serialize,
  type LspConfig_Deserialize,
  type LspLanguage,
  type LspStatusOverview_Serialize,
  type MailboxMessageStatus,
  type McpRegistryServerEntry,
  type McpServerStatusView,
  type McpToolDescriptor,
  type MemoryContentsView_Serialize,
  type MessagePartView_Serialize,
  type MessageSearchHit,
  type ModelTier,
  type PermissionPolicy_Deserialize,
  type PermissionPolicy_Serialize,
  type PlanRecord_Serialize,
  type PlanStatus,
  type PluginSummary_Serialize,
  type PolicyEvolvePreview_Serialize,
  type PolicyEvolveProgress,
  type PolicyEvolveReport_Serialize,
  type PolicyOverviewView_Serialize,
  type Project,
  type ProviderKind,
  type ProviderStatusView_Serialize,
  type RestoreOutcome,
  type RestorePlan,
  type ReviewProposalView_Serialize,
  type RunPolicyEvolveInput_Deserialize,
  type SaveSubagentRoleRoutesInput,
  type SaveUserMcpServerInput_Deserialize,
  type SaveWebSearchConfigInput_Deserialize,
  type ScheduleRecord_Serialize,
  type ScheduleRunRecord_Serialize,
  type SecretScrubReport,
  type SendChatInput_Deserialize,
  type SendSessionMailRequest_Deserialize,
  type SendSessionMailResponse_Serialize,
  type SessionMailRecord_Serialize,
  type SessionSummary,
  type SessionSummary_Serialize,
  type SessionTranscriptView_Serialize,
  type SkillSummaryView_Serialize,
  type StorageGcReport,
  type SubagentRoleRoutesView,
  type SubscriptionAccountView_Serialize,
  type SubscriptionStatus_Serialize,
  type SubscriptionsOverview_Serialize,
  type TodoItem,
  type TrajectoryConfig,
  type TrajectoryStats_Serialize,
  type TurnEvent_Deserialize,
  type UndoToMessageOutcome_Serialize,
  type UpdateCheckResult_Serialize,
  type UpdateLocalEndpointInput_Deserialize,
  type UpdateProjectInput_Deserialize,
  type UpdateScheduleInput_Deserialize,
  type UpdateSessionAgentConfigRequest_Deserialize,
  type UpsertLocalModelOverrideInput_Deserialize,
  type WebSearchConfigView_Serialize,
  type WorktreeApplyOutcome,
  type WorktreeStatusView,
} from "../bindings/tauri";

export const GENERAL_PROJECT_ID = "general";

export const DEFAULT_PERMISSION_POLICY: PermissionPolicy_Serialize = {
  mode: "ask",
  outsideProjectRead: "ask",
  projectWrite: "ask",
  outsideProjectWrite: "ask",
  shell: "ask",
  webFetch: "ask",
  webSearch: "ask",
  mcp: "ask",
  shellPrefixAllowlist: [],
  projectAllowedTools: [],
  denyRules: [],
};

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
  createAgentSession(
    input: CreateAgentSessionRequest_Deserialize,
  ): Promise<SessionSummary_Serialize>;
  sendSessionMail(
    input: SendSessionMailRequest_Deserialize,
  ): Promise<SendSessionMailResponse_Serialize>;
  listSessionMail(
    sessionId: string,
    status?: MailboxMessageStatus | null,
    limit?: number | null,
  ): Promise<SessionMailRecord_Serialize[]>;
  updateSessionAgentConfig(
    input: UpdateSessionAgentConfigRequest_Deserialize,
  ): Promise<SessionSummary_Serialize>;
  getSessionWorktreeStatus(sessionId: string): Promise<WorktreeStatusView>;
  applySessionWorktree(sessionId: string): Promise<WorktreeApplyOutcome>;
  discardSessionWorktree(sessionId: string): Promise<SessionSummary_Serialize>;
  pruneOrphanWorktrees(): Promise<number>;
  deleteSession(id: string): Promise<void>;
  loadSessionTranscript(sessionId: string): Promise<SessionTranscriptView_Serialize>;
  sendChatMessage(
    input: SendChatInput_Deserialize,
    onEvent: (event: TurnEvent_Deserialize) => void,
  ): Promise<SessionTranscriptView_Serialize>;
  cancelTurn(sessionId: string): Promise<boolean>;
  compactSession(sessionId: string, instructions?: string | null): Promise<CompactionOutcomeView>;
  forkSession(
    sessionId: string,
    upToSeq: number,
    newTitle?: string | null,
  ): Promise<SessionSummary_Serialize>;
  updateSessionTitle(sessionId: string, title: string): Promise<SessionSummary_Serialize>;
  generateSessionTitle(
    input: GenerateSessionTitleInput_Deserialize,
  ): Promise<SessionSummary_Serialize>;
  attachSessionImage(sessionId: string, bytesBase64: string): Promise<AttachedImageView>;
  exportSessionMarkdown(sessionId: string): Promise<string>;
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
  listCredentialAccounts(): Promise<CredentialAccountsOverview_Serialize>;
  addApiKeyAccount(
    providerId: string,
    label: string | null,
    apiKey: string,
    skipValidation: boolean,
  ): Promise<AddApiKeyAccountResult_Serialize>;
  testApiKeyAccount(accountId: string): Promise<KeyValidationResult_Serialize>;
  renameCredentialAccount(
    accountId: string,
    label: string,
  ): Promise<CredentialAccountRecord_Serialize>;
  setDefaultCredentialAccount(accountId: string): Promise<CredentialAccountsOverview_Serialize>;
  deleteCredentialAccount(accountId: string): Promise<CredentialAccountsOverview_Serialize>;
  completeGrokDeviceFlowAccount(
    deviceCode: string,
    intervalSecs: number,
    expiresInSecs: number,
    label: string | null,
    existingAccountId: string | null,
  ): Promise<SubscriptionAccountView_Serialize>;
  connectCodexSubscriptionAccount(
    label: string | null,
    existingAccountId: string | null,
  ): Promise<SubscriptionAccountView_Serialize>;
  importExternalCodexAuthAccount(label: string | null): Promise<SubscriptionAccountView_Serialize>;
  disconnectSubscriptionAccount(accountId: string): Promise<CredentialAccountsOverview_Serialize>;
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
  getModelVisibility(): Promise<Record<string, boolean>>;
  updateModelVisibility(updates: Record<string, boolean>): Promise<Record<string, boolean>>;
  getPermissionPolicy(projectId: string | null): Promise<PermissionPolicy_Serialize>;
  updatePermissionPolicy(
    projectId: string | null,
    policy: PermissionPolicy_Deserialize,
  ): Promise<PermissionPolicy_Serialize>;
  resetProjectPermissionPolicy(projectId: string): Promise<PermissionPolicy_Serialize>;
  resolveInterrupt(
    sessionId: string,
    interruptId: string,
    response: InterruptResponse_Deserialize,
  ): Promise<void>;
  listCheckpoints(sessionId: string): Promise<CheckpointRecord[]>;
  previewRestoreCheckpoint(sessionId: string, checkpointId: string): Promise<RestorePlan>;
  restoreCheckpoint(sessionId: string, checkpointId: string): Promise<RestoreOutcome>;
  undoLastCheckpoint(sessionId: string): Promise<RestoreOutcome>;
  undoToMessage(sessionId: string, messageSeq: number): Promise<UndoToMessageOutcome_Serialize>;
  openPathInOs(path: string): Promise<void>;
  listSessionPlans(sessionId: string): Promise<PlanRecord_Serialize[]>;
  decidePlan(
    planId: string,
    status: PlanStatus,
    feedback?: string | null,
  ): Promise<PlanRecord_Serialize>;
  listPendingReviews(): Promise<ReviewProposalView_Serialize[]>;
  approveReviewProposal(
    id: string,
    editedContent?: string | null,
    expectedBaseSha256?: string | null,
  ): Promise<void>;
  rejectReviewProposal(id: string): Promise<void>;
  getMemoryContents(projectId: string | null): Promise<MemoryContentsView_Serialize>;
  saveMemoryContent(scope: string, projectId: string | null, content: string): Promise<void>;
  getArchivistConfig(): Promise<ArchivistConfig>;
  updateArchivistConfig(config: ArchivistConfig): Promise<ArchivistConfig>;
  getPolicyOverview(tier: ModelTier): Promise<PolicyOverviewView_Serialize>;
  savePolicyContent(
    tier: ModelTier,
    content: string,
    note?: string | null,
  ): Promise<PolicyOverviewView_Serialize>;
  rollbackPolicyVersion(tier: ModelTier, version: number): Promise<PolicyOverviewView_Serialize>;
  previewPolicyEvolve(
    input: RunPolicyEvolveInput_Deserialize,
  ): Promise<PolicyEvolvePreview_Serialize>;
  runPolicyEvolve(
    input: RunPolicyEvolveInput_Deserialize,
    onProgress?: (event: PolicyEvolveProgress) => void,
  ): Promise<PolicyEvolveReport_Serialize>;
  listActiveSkills(projectId: string): Promise<SkillSummaryView_Serialize[]>;
  listPlugins(projectId: string | null): Promise<PluginSummary_Serialize[]>;
  installPluginFromFolder(sourceDir: string): Promise<PluginSummary_Serialize>;
  installPluginFromGithub(source: string): Promise<PluginSummary_Serialize>;
  setPluginEnabled(
    pluginId: string,
    scopeKey: string,
    enabled: boolean,
  ): Promise<PluginSummary_Serialize>;
  uninstallPlugin(pluginId: string): Promise<void>;
  listMcpServers(projectId: string): Promise<McpServerStatusView[]>;
  approveMcpStdioServer(projectId: string, serverName: string): Promise<void>;
  refreshMcpServerTools(projectId: string, serverName: string): Promise<McpToolDescriptor[]>;
  saveUserMcpServer(input: SaveUserMcpServerInput_Deserialize): Promise<McpServerStatusView>;
  setUserMcpServerEnabled(
    projectId: string,
    serverName: string,
    enabled: boolean,
  ): Promise<McpServerStatusView[]>;
  deleteUserMcpServer(projectId: string, serverName: string): Promise<McpServerStatusView[]>;
  searchMcpRegistry(query: string, limit?: number | null): Promise<McpRegistryServerEntry[]>;
  listSchedules(projectId: string | null): Promise<ScheduleRecord_Serialize[]>;
  createSchedule(input: CreateScheduleInput_Deserialize): Promise<ScheduleRecord_Serialize>;
  updateSchedule(
    id: string,
    input: UpdateScheduleInput_Deserialize,
  ): Promise<ScheduleRecord_Serialize>;
  deleteSchedule(id: string): Promise<boolean>;
  pauseSchedule(id: string, reason?: string | null): Promise<ScheduleRecord_Serialize>;
  resumeSchedule(id: string): Promise<ScheduleRecord_Serialize>;
  runScheduleNow(id: string): Promise<ScheduleRunRecord_Serialize>;
  listScheduleRuns(
    scheduleId: string,
    limit?: number | null,
  ): Promise<ScheduleRunRecord_Serialize[]>;
  listProjectHooks(projectId: string): Promise<HooksTrustStatusView_Serialize[]>;
  approveHooksDir(projectId: string, dirPath: string): Promise<HooksTrustStatusView_Serialize>;
  revokeHooksDir(projectId: string, dirPath: string): Promise<boolean>;
  runDiagnostics(projectId: string | null): Promise<DiagnosticsReport_Serialize>;
  runStorageGc(): Promise<StorageGcReport>;
  runSecretScrub(): Promise<SecretScrubReport>;
  getTrajectoryConfig(): Promise<TrajectoryConfig>;
  setTrajectoryConfig(config: TrajectoryConfig): Promise<TrajectoryConfig>;
  getTrajectoryStats(): Promise<TrajectoryStats_Serialize>;
  exportTrajectoriesJsonl(projectId: string | null): Promise<string>;
  clearTrajectories(): Promise<number>;
  getDesktopPreferences(): Promise<DesktopPreferences_Serialize>;
  updateDesktopPreferences(
    preferences: DesktopPreferences_Deserialize,
  ): Promise<DesktopPreferences_Serialize>;
  checkForUpdates(): Promise<UpdateCheckResult_Serialize>;
  getWebSearchConfig(): Promise<WebSearchConfigView_Serialize>;
  saveWebSearchConfig(
    input: SaveWebSearchConfigInput_Deserialize,
  ): Promise<WebSearchConfigView_Serialize>;
  getSubagentRoleRoutes(): Promise<SubagentRoleRoutesView>;
  saveSubagentRoleRoutes(input: SaveSubagentRoleRoutesInput): Promise<SubagentRoleRoutesView>;
  getAcpRuntimeStatus(): Promise<AcpRuntimeStatus>;
  refreshAcpModels(): Promise<CatalogModel_Serialize[]>;
  startAcpLogin(): Promise<AcpLoginOutcome>;
  setAcpBinaryPath(path: string | null): Promise<AcpRuntimeStatus>;
  getLspStatus(): Promise<LspStatusOverview_Serialize>;
  updateLspConfig(config: LspConfig_Deserialize): Promise<LspStatusOverview_Serialize>;
  getBrowserRuntimeStatus(): Promise<BrowserRuntimeStatus_Serialize>;
  updateBrowserConfig(config: BrowserConfig_Deserialize): Promise<BrowserRuntimeStatus_Serialize>;
  closeSessionBrowser(sessionId: string): Promise<BrowserRuntimeStatus_Serialize>;
}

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

export interface PreviewSubscriptionAccountSeed {
  id?: string;
  providerId: "openai" | "xai";
  label: string;
  connected?: boolean;
  isDefault?: boolean;
  accountId?: string | null;
  planType?: string | null;
  expiresAtMs?: number | null;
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
  subscriptionAccounts?: PreviewSubscriptionAccountSeed[];
  grokSubscription?: Partial<SubscriptionStatus_Serialize>;
  codexSubscription?: Partial<SubscriptionStatus_Serialize>;
  grokConfig?: GrokOAuthConfig;
  codexConfig?: CodexOAuthConfig;
  acpStatus?: Partial<AcpRuntimeStatus>;
  acpModels?: CatalogModel_Serialize[];
  lspStatus?: Partial<LspStatusOverview_Serialize>;
  browserStatus?: Partial<BrowserRuntimeStatus_Serialize>;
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
  globalPermissionPolicy?: PermissionPolicy_Serialize;
  projectPermissionPolicies?: Record<string, PermissionPolicy_Serialize>;
  checkpointsBySession?: Record<string, CheckpointRecord[]>;
  restorePlansByCheckpoint?: Record<string, RestorePlan>;
  onResolveInterrupt?: (
    sessionId: string,
    interruptId: string,
    response: InterruptResponse_Deserialize,
  ) => void | Promise<void>;
  onRestoreCheckpoint?: (
    sessionId: string,
    checkpointId: string,
  ) => RestoreOutcome | Promise<RestoreOutcome>;
  onUndoLastCheckpoint?: (sessionId: string) => RestoreOutcome | Promise<RestoreOutcome>;
  onOpenPathInOs?: (path: string) => void | Promise<void>;
  plansBySession?: Record<string, PlanRecord_Serialize[]>;
  todosBySession?: Record<string, TodoItem[]>;
  pendingReviews?: ReviewProposalView_Serialize[];
  memoryContents?: {
    user?: string;
    global?: string;
    byProject?: Record<string, string>;
  };
  archivistConfig?: ArchivistConfig;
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
  generateSessionTitleResponder?: (
    input: GenerateSessionTitleInput_Deserialize,
  ) => string | null | Promise<string | null>;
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
  clientVersion: "1.0.44",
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
    createAgentSession: (input) => commands.createAgentSession(input),
    sendSessionMail: (input) => commands.sendSessionMail(input),
    listSessionMail: (sessionId, status = null, limit = null) =>
      commands.listSessionMail(sessionId, status, limit),
    updateSessionAgentConfig: (input) => commands.updateSessionAgentConfig(input),
    getSessionWorktreeStatus: (sessionId) => commands.getSessionWorktreeStatus(sessionId),
    applySessionWorktree: (sessionId) => commands.applySessionWorktree(sessionId),
    discardSessionWorktree: (sessionId) => commands.discardSessionWorktree(sessionId),
    pruneOrphanWorktrees: () => commands.pruneOrphanWorktrees(),
    deleteSession: async (id) => {
      await commands.deleteSession(id);
    },
    loadSessionTranscript: (sessionId) => commands.loadSessionTranscript(sessionId),
    sendChatMessage: (input, onEvent) => {
      const channel = new Channel<TurnEvent_Deserialize>();
      channel.onmessage = onEvent;
      return commands.sendChatMessage(
        {
          ...input,
          credentialId: input.credentialId ?? null,
          contextWindow: input.contextWindow ?? null,
          speedMode: input.speedMode ?? null,
        },
        channel,
      );
    },
    cancelTurn: (sessionId) => commands.cancelTurn(sessionId),
    compactSession: (sessionId, instructions = null) =>
      commands.compactSession(sessionId, instructions ?? null),
    forkSession: (sessionId, upToSeq, newTitle = null) =>
      commands.forkSession(sessionId, upToSeq, newTitle ?? null),
    updateSessionTitle: (sessionId, title) => commands.updateSessionTitle(sessionId, title),
    generateSessionTitle: (input) => commands.generateSessionTitle(input),
    attachSessionImage: (sessionId, bytesBase64) =>
      commands.attachSessionImage(sessionId, bytesBase64),
    exportSessionMarkdown: (sessionId) => commands.exportSessionMarkdown(sessionId),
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
    listCredentialAccounts: () => commands.listCredentialAccounts(),
    addApiKeyAccount: (providerId, label, apiKey, skipValidation) =>
      commands.addApiKeyAccount(providerId, label, apiKey, skipValidation),
    testApiKeyAccount: (accountId) => commands.testApiKeyAccount(accountId),
    renameCredentialAccount: (accountId, label) =>
      commands.renameCredentialAccount(accountId, label),
    setDefaultCredentialAccount: (accountId) => commands.setDefaultCredentialAccount(accountId),
    deleteCredentialAccount: (accountId) => commands.deleteCredentialAccount(accountId),
    completeGrokDeviceFlowAccount: (
      deviceCode,
      intervalSecs,
      expiresInSecs,
      label,
      existingAccountId,
    ) =>
      commands.completeGrokDeviceFlowAccount(
        deviceCode,
        intervalSecs,
        expiresInSecs,
        label,
        existingAccountId,
      ),
    connectCodexSubscriptionAccount: (label, existingAccountId) =>
      commands.connectCodexSubscriptionAccount(label, existingAccountId),
    importExternalCodexAuthAccount: (label) => commands.importExternalCodexAuthAccount(label),
    disconnectSubscriptionAccount: (accountId) => commands.deleteCredentialAccount(accountId),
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
    getModelVisibility: () => commands.getModelVisibility(),
    updateModelVisibility: (updates) => commands.updateModelVisibility(updates),
    getPermissionPolicy: (projectId) => commands.getPermissionPolicy(projectId),
    updatePermissionPolicy: (projectId, policy) =>
      commands.updatePermissionPolicy(projectId, policy),
    resetProjectPermissionPolicy: (projectId) => commands.resetProjectPermissionPolicy(projectId),
    resolveInterrupt: async (sessionId, interruptId, response) => {
      await commands.resolveInterrupt(sessionId, interruptId, response);
    },
    listCheckpoints: (sessionId) => commands.listCheckpoints(sessionId),
    previewRestoreCheckpoint: (sessionId, checkpointId) =>
      commands.previewRestoreCheckpoint(sessionId, checkpointId),
    restoreCheckpoint: (sessionId, checkpointId) =>
      commands.restoreCheckpoint(sessionId, checkpointId),
    undoLastCheckpoint: (sessionId) => commands.undoLastCheckpoint(sessionId),
    undoToMessage: (sessionId, messageSeq) => commands.undoToMessage(sessionId, messageSeq),
    openPathInOs: async (path) => {
      await commands.openPathInOs(path);
    },
    listSessionPlans: (sessionId) => commands.listSessionPlans(sessionId),
    decidePlan: (planId, status, feedback = null) =>
      commands.decidePlan(planId, status, feedback ?? null),
    listPendingReviews: () => commands.listPendingReviews(),
    approveReviewProposal: async (id, editedContent = null, expectedBaseSha256 = null) => {
      await commands.approveReviewProposal(id, editedContent ?? null, expectedBaseSha256 ?? null);
    },
    rejectReviewProposal: async (id) => {
      await commands.rejectReviewProposal(id);
    },
    getMemoryContents: (projectId) => commands.getMemoryContents(projectId),
    saveMemoryContent: async (scope, projectId, content) => {
      await commands.saveMemoryContent(scope, projectId, content);
    },
    getArchivistConfig: () => commands.getArchivistConfig(),
    updateArchivistConfig: (config) => commands.updateArchivistConfig(config),
    getPolicyOverview: (tier) => commands.getPolicyOverview(tier),
    savePolicyContent: (tier, content, note = null) =>
      commands.savePolicyContent(tier, content, note ?? null),
    rollbackPolicyVersion: (tier, version) => commands.rollbackPolicyVersion(tier, version),
    previewPolicyEvolve: (input) => commands.previewPolicyEvolve(input),
    runPolicyEvolve: (input, onProgress) => {
      const channel = new Channel<PolicyEvolveProgress>();
      channel.onmessage = (event) => {
        onProgress?.(event);
      };
      return commands.runPolicyEvolve(input, channel);
    },
    listActiveSkills: (projectId) => commands.listActiveSkills(projectId),
    listPlugins: (projectId) => commands.listPlugins(projectId),
    installPluginFromFolder: (sourceDir) => commands.installPluginFromFolder(sourceDir),
    installPluginFromGithub: (source) => commands.installPluginFromGithub(source),
    setPluginEnabled: (pluginId, scopeKey, enabled) =>
      commands.setPluginEnabled(pluginId, scopeKey, enabled),
    uninstallPlugin: async (pluginId) => {
      await commands.uninstallPlugin(pluginId);
    },
    listMcpServers: (projectId) => commands.listMcpServers(projectId),
    approveMcpStdioServer: async (projectId, serverName) => {
      await commands.approveMcpStdioServer(projectId, serverName);
    },
    refreshMcpServerTools: (projectId, serverName) =>
      commands.refreshMcpServerTools(projectId, serverName),
    saveUserMcpServer: (input) => commands.saveUserMcpServer(input),
    setUserMcpServerEnabled: (projectId, serverName, enabled) =>
      commands.setUserMcpServerEnabled(projectId, serverName, enabled),
    deleteUserMcpServer: (projectId, serverName) =>
      commands.deleteUserMcpServer(projectId, serverName),
    searchMcpRegistry: (query, limit = null) => commands.searchMcpRegistry(query, limit),
    listSchedules: (projectId) => commands.listSchedules(projectId),
    createSchedule: (input) => commands.createSchedule(input),
    updateSchedule: (id, input) => commands.updateSchedule(id, input),
    deleteSchedule: (id) => commands.deleteSchedule(id),
    pauseSchedule: (id, reason = null) => commands.pauseSchedule(id, reason ?? null),
    resumeSchedule: (id) => commands.resumeSchedule(id),
    runScheduleNow: (id) => commands.runScheduleNow(id),
    listScheduleRuns: (scheduleId, limit = 50) =>
      commands.listScheduleRuns(scheduleId, limit ?? null),
    listProjectHooks: (projectId) => commands.listProjectHooks(projectId),
    approveHooksDir: (projectId, dirPath) => commands.approveHooksDir(projectId, dirPath),
    revokeHooksDir: (projectId, dirPath) => commands.revokeHooksDir(projectId, dirPath),
    runDiagnostics: (projectId) => commands.runDiagnostics(projectId),
    runStorageGc: () => commands.runStorageGc(),
    runSecretScrub: () => commands.runSecretScrub(),
    getTrajectoryConfig: () => commands.getTrajectoryConfig(),
    setTrajectoryConfig: (config) => commands.setTrajectoryConfig(config),
    getTrajectoryStats: () => commands.getTrajectoryStats(),
    exportTrajectoriesJsonl: (projectId) => commands.exportTrajectoriesJsonl(projectId),
    clearTrajectories: () => commands.clearTrajectories(),
    getDesktopPreferences: () => commands.getDesktopPreferences(),
    updateDesktopPreferences: (preferences) => commands.updateDesktopPreferences(preferences),
    checkForUpdates: () => commands.checkForUpdates(),
    getWebSearchConfig: () => commands.getWebSearchConfig(),
    saveWebSearchConfig: (input) => commands.saveWebSearchConfig(input),
    getSubagentRoleRoutes: () => commands.getSubagentRoleRoutes(),
    saveSubagentRoleRoutes: (input) => commands.saveSubagentRoleRoutes(input),
    getAcpRuntimeStatus: () => commands.getAcpRuntimeStatus(),
    refreshAcpModels: () => commands.refreshAcpModels(),
    startAcpLogin: () => commands.startAcpLogin(),
    setAcpBinaryPath: (path) => commands.setAcpBinaryPath(path),
    getLspStatus: () => commands.getLspStatus(),
    updateLspConfig: (config) => commands.updateLspConfig(config),
    getBrowserRuntimeStatus: () => commands.getBrowserRuntimeStatus(),
    updateBrowserConfig: (config) => commands.updateBrowserConfig(config),
    closeSessionBrowser: (sessionId) => commands.closeSessionBrowser(sessionId),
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

const BUILTIN_PREVIEW_CATALOG_MODELS: readonly CatalogModel_Serialize[] = [
  {
    providerId: "xai",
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
    providerId: "openai",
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
    agentState: session.agentState ?? "idle",
    unreadMailCount: session.unreadMailCount ?? 0,
    runtimeKind: session.runtimeKind ?? "native",
    acpAgentId: session.acpAgentId ?? null,
    acpSessionId: session.acpSessionId ?? null,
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
    createdAtMs: baseNow,
    updatedAtMs: baseNow,
  };
  projects.set(generalProject.id, generalProject);
  for (const project of seed.projects ?? []) {
    projects.set(project.id, { ...project, roots: [...project.roots] });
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
  const activeTurnControllers = new Map<string, AbortController>();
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
  let archivistConfig: ArchivistConfig = seed.archivistConfig
    ? { ...seed.archivistConfig }
    : { enabled: true, approvalRequired: true, toolCountThreshold: 10 };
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
    schedulesMap.set(sched.id, { ...sched });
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
          },
    );
  }
  let desktopPreferences: DesktopPreferences_Serialize = seed.desktopPreferences
    ? { ...seed.desktopPreferences }
    : {
        notificationsEnabled: true,
        trayEnabled: false,
        quickLauncherShortcut: null,
      };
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

  interface PreviewSubscriptionSlot {
    id: string;
    providerId: "openai" | "xai";
    label: string;
    connected: boolean;
    isDefault: boolean;
    accountId: string | null;
    planType: string | null;
    expiresAtMs: number | null;
    createdAtMs: number;
    updatedAtMs: number;
  }

  const providerMetaById = new Map(BUILTIN_PROVIDERS.map((meta) => [meta.id, meta]));
  const serviceDisplayNameFor = (providerId: string): string =>
    providerId === "openai"
      ? "ChatGPT"
      : providerId === "xai"
        ? "Grok"
        : (providerMetaById.get(providerId)?.displayName ?? providerId);

  const borrowedWarningFor = (providerId: string): string | null =>
    providerId === "xai"
      ? GROK_BORROWED_WARNING
      : providerId === "openai"
        ? CODEX_BORROWED_WARNING
        : null;

  let grokConfig: GrokOAuthConfig = {
    ...DEFAULT_GROK_CONFIG,
    ...seed.grokConfig,
  };

  let codexConfig: CodexOAuthConfig = {
    ...DEFAULT_CODEX_CONFIG,
    ...seed.codexConfig,
  };

  const apiKeySlots = new Map<string, PreviewApiKeySlot>();
  const subscriptionSlots = new Map<string, PreviewSubscriptionSlot>();
  const localEndpointKeys = new Map<string, string>();

  const nextAutoLabel = (kind: "api-key" | "oauth-sub", providerId: string): string => {
    const base =
      kind === "oauth-sub"
        ? serviceDisplayNameFor(providerId)
        : (providerMetaById.get(providerId)?.displayName ?? providerId);
    const existingLabels = new Set(
      kind === "oauth-sub"
        ? Array.from(subscriptionSlots.values())
            .filter((slot) => slot.providerId === providerId)
            .map((slot) => slot.label.toLowerCase())
        : Array.from(apiKeySlots.values())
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

  const ensureDefaultSubscriptionForProvider = (providerId: "openai" | "xai") => {
    const siblings = Array.from(subscriptionSlots.values())
      .filter((slot) => slot.providerId === providerId && slot.connected)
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

  const hasActiveSubscription = (providerId: string): boolean =>
    Array.from(subscriptionSlots.values()).some(
      (slot) => slot.providerId === providerId && slot.connected,
    );

  const buildApiKeyView = (slot: PreviewApiKeySlot): ApiKeyAccountView => ({
    id: slot.id,
    providerId: slot.providerId,
    providerDisplayName: providerMetaById.get(slot.providerId)?.displayName ?? slot.providerId,
    label: slot.label,
    maskedKey: maskPreviewSecret(slot.apiKey),
    isDefault: slot.isDefault,
    shadowedBySubscription: hasActiveSubscription(slot.providerId),
    createdAtMs: slot.createdAtMs,
  });

  const buildSubscriptionView = (
    slot: PreviewSubscriptionSlot,
  ): SubscriptionAccountView_Serialize => ({
    id: slot.id,
    providerId: slot.providerId,
    serviceDisplayName: serviceDisplayNameFor(slot.providerId),
    label: slot.label,
    connected: slot.connected,
    isDefault: slot.isDefault,
    accountId: slot.accountId,
    planType: slot.planType,
    expiresAtMs: slot.expiresAtMs,
    borrowedClientWarning: borrowedWarningFor(slot.providerId),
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

  const sortedSubscriptionViews = (): SubscriptionAccountView_Serialize[] =>
    Array.from(subscriptionSlots.values())
      .sort((a, b) => {
        if (a.providerId !== b.providerId) return a.providerId.localeCompare(b.providerId);
        if (a.isDefault !== b.isDefault) return a.isDefault ? -1 : 1;
        return a.createdAtMs - b.createdAtMs;
      })
      .map(buildSubscriptionView);

  const buildLegacySubscriptionStatus = (
    providerId: "openai" | "xai",
  ): SubscriptionStatus_Serialize => {
    const active = Array.from(subscriptionSlots.values())
      .filter((slot) => slot.providerId === providerId && slot.connected)
      .sort((a, b) => {
        if (a.isDefault !== b.isDefault) return a.isDefault ? -1 : 1;
        return a.createdAtMs - b.createdAtMs;
      })[0];
    return {
      providerId,
      connected: Boolean(active?.connected),
      accountId: active?.accountId ?? null,
      planType: active?.planType ?? null,
      expiresAtMs: active?.expiresAtMs ?? null,
      borrowedClientWarning: borrowedWarningFor(providerId),
    };
  };

  const buildCredentialAccountsOverview = (): CredentialAccountsOverview_Serialize => ({
    apiKeys: sortedApiKeyViews(),
    subscriptions: sortedSubscriptionViews(),
    grokConfig: { ...grokConfig },
    codexConfig: { ...codexConfig },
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
      label: nextAutoLabel("api-key", providerId),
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
      label: seeded.label.trim() || nextAutoLabel("api-key", seeded.providerId),
      apiKey: trimmed,
      isDefault,
      createdAtMs: now,
      updatedAtMs: now,
    });
  }
  for (const meta of BUILTIN_PROVIDERS) {
    ensureDefaultApiKeyForProvider(meta.id);
  }

  if (seed.grokSubscription?.connected) {
    const now = nextTimestamp();
    const id = nextId("acc-sub-xai");
    subscriptionSlots.set(id, {
      id,
      providerId: "xai",
      label: nextAutoLabel("oauth-sub", "xai"),
      connected: true,
      isDefault: true,
      accountId: seed.grokSubscription.accountId ?? null,
      planType: seed.grokSubscription.planType ?? null,
      expiresAtMs: seed.grokSubscription.expiresAtMs ?? null,
      createdAtMs: now,
      updatedAtMs: now,
    });
  }

  if (seed.codexSubscription?.connected) {
    const now = nextTimestamp();
    const id = nextId("acc-sub-openai");
    subscriptionSlots.set(id, {
      id,
      providerId: "openai",
      label: nextAutoLabel("oauth-sub", "openai"),
      connected: true,
      isDefault: true,
      accountId: seed.codexSubscription.accountId ?? null,
      planType: seed.codexSubscription.planType ?? null,
      expiresAtMs: seed.codexSubscription.expiresAtMs ?? null,
      createdAtMs: now,
      updatedAtMs: now,
    });
  }

  for (const seeded of seed.subscriptionAccounts ?? []) {
    const now = nextTimestamp();
    const id = seeded.id ?? nextId(`acc-sub-${seeded.providerId}`);
    const hasSibling = Array.from(subscriptionSlots.values()).some(
      (slot) => slot.providerId === seeded.providerId && slot.connected,
    );
    const connected = seeded.connected ?? true;
    const isDefault = seeded.isDefault ?? (!hasSibling && connected);
    if (isDefault) {
      for (const slot of subscriptionSlots.values()) {
        if (slot.providerId === seeded.providerId) {
          slot.isDefault = false;
        }
      }
    }
    subscriptionSlots.set(id, {
      id,
      providerId: seeded.providerId,
      label: seeded.label.trim() || nextAutoLabel("oauth-sub", seeded.providerId),
      connected,
      isDefault,
      accountId: seeded.accountId ?? null,
      planType: seeded.planType ?? null,
      expiresAtMs: seeded.expiresAtMs ?? null,
      createdAtMs: now,
      updatedAtMs: now,
    });
  }
  ensureDefaultSubscriptionForProvider("xai");
  ensureDefaultSubscriptionForProvider("openai");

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

  const cancelledProviders = new Set<string>();

  const clonePolicy = (policy: PermissionPolicy_Deserialize): PermissionPolicy_Serialize => ({
    mode: policy.mode,
    outsideProjectRead: policy.outsideProjectRead,
    projectWrite: policy.projectWrite,
    outsideProjectWrite: policy.outsideProjectWrite,
    shell: policy.shell,
    webFetch: policy.webFetch,
    webSearch: policy.webSearch,
    mcp: policy.mcp,
    shellPrefixAllowlist: [...(policy.shellPrefixAllowlist ?? [])],
    projectAllowedTools: [...(policy.projectAllowedTools ?? [])],
    denyRules: [...(policy.denyRules ?? [])],
  });

  const SHELL_TOOL_NAMES = new Set(["shell", "bash", "powershell", "pwsh", "cmd"]);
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

  let cachedAcpModels: CatalogModel_Serialize[] = (seed.acpModels ?? []).map((m) => ({ ...m }));
  let acpStatus: AcpRuntimeStatus = {
    agentId: "antigravity",
    providerId: "antigravity-acp",
    binaryFound: false,
    binaryPath: null,
    customBinaryPath: null,
    version: null,
    running: false,
    authenticated: false,
    authMethods: [],
    cachedModelCount: seed.acpModels?.length ?? 0,
    lastError: null,
    installHint:
      "Install Google Antigravity CLI (agy) from https://antigravity.google/docs/cli/acp/ and sign in with `agy acp --login`, or set a custom binary path in Settings.",
    ...(seed.acpStatus ?? {}),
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

  let browserStatus: BrowserRuntimeStatus_Serialize = {
    enabled: true,
    headless: true,
    allowLocalhost: true,
    binaryFound: true,
    browserKind: "edge",
    binaryPath: "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
    customBinaryPath: null,
    activeSessions: [],
    installHint:
      "Install Microsoft Edge, Google Chrome, or Brave, or configure a custom Chromium binary path in Settings → Browser.",
    ...(seed.browserStatus ?? {}),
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
      const session: SessionSummary_Serialize = {
        id: nextId("sess"),
        projectId: input.projectId,
        parentSessionId: null,
        forkFromSeq: null,
        title,
        modelProvider: null,
        modelId: null,
        credentialKind: null,
        credentialId: null,
        reasoningEffort: null,
        agentName: null,
        systemPromptOverride: null,
        workspaceMode: "inherit",
        worktreePath: null,
        worktreeBranch: null,
        agentState: "idle",
        unreadMailCount: 0,
        runtimeKind: "native",
        acpAgentId: null,
        acpSessionId: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(session.id, session);
      return { ...session };
    },
    async createAgentSession(input) {
      if (!projects.has(input.projectId)) {
        throw new Error(`Project '${input.projectId}' not found.`);
      }
      const handle = input.agentName?.trim().replace(/^@/, "").toLowerCase() || null;
      const title = input.title?.trim() || (handle ? `@${handle}` : DEFAULT_SESSION_TITLE);
      const now = nextTimestamp();
      const id = nextId("sess");
      const isWorktree = (input.workspaceMode ?? "inherit") === "worktree";
      const isAcp = input.modelProvider === "antigravity-acp";
      const session: SessionSummary_Serialize = {
        id,
        projectId: input.projectId,
        parentSessionId: input.parentSessionId ?? null,
        forkFromSeq: null,
        title,
        modelProvider: input.modelProvider ?? null,
        modelId: input.modelId ?? null,
        credentialKind: input.credentialKind ?? null,
        credentialId: input.credentialId ?? null,
        reasoningEffort: input.reasoningEffort ?? null,
        agentName: handle,
        systemPromptOverride: input.systemPromptOverride?.trim() || null,
        workspaceMode: input.workspaceMode ?? "inherit",
        worktreePath: isWorktree ? `/tmp/seri-worktrees/${input.projectId}/${id}` : null,
        worktreeBranch: isWorktree ? `seri/session-${id.slice(-8)}` : null,
        agentState: "idle",
        unreadMailCount: 0,
        runtimeKind: isAcp ? "acp" : "native",
        acpAgentId: isAcp ? "antigravity" : null,
        acpSessionId: null,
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
      const now = nextTimestamp();
      const mail: SessionMailRecord_Serialize = {
        id: nextId("mail"),
        projectId: input.projectId,
        fromSessionId: input.fromSessionId ?? null,
        fromAgentName: input.fromSessionId
          ? (sessions.get(input.fromSessionId)?.agentName ?? null)
          : null,
        toSessionId: target.id,
        kind: input.kind ?? "task",
        hopDepth: 0,
        correlationId: nextId("corr"),
        body: input.body.trim(),
        contextRefs: input.contextRefs ?? [],
        status: "unread",
        createdAtMs: now,
        deliveredAtMs: null,
        processedAtMs: null,
      };
      target.unreadMailCount += 1;
      target.updatedAtMs = now;
      return { mail, woken: Boolean(input.wake ?? true), pauseNotice: null };
    },
    async listSessionMail() {
      return [];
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
      activeTurnControllers.get(id)?.abort();
      activeTurnControllers.delete(id);
      compactWindowStarts.delete(id);
      sessions.delete(id);
      for (const key of Array.from(attachedImages.keys())) {
        if (key.startsWith(`${id}::`)) {
          attachedImages.delete(key);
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
      const child: SessionSummary_Serialize = {
        ...parent,
        id: nextId("sess"),
        parentSessionId: parent.id,
        forkFromSeq: upToSeq,
        title,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(child.id, child);
      const parentMessages = messages
        .filter((msg) => msg.sessionId === sessionId && msg.seq <= upToSeq)
        .sort((a, b) => a.seq - b.seq);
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
          supportsSubscription: meta.supportsSubscription,
          shadowedBySubscription: hasActiveSubscription(meta.id),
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
      if (!providerMetaById.has(providerId)) {
        localEndpointKeys.set(providerId, trimmed);
        return { ok: true, checked: !skipValidation, warning: null, error: null };
      }
      if (!skipValidation && seed.validateProviderKey) {
        const res = await seed.validateProviderKey(providerId, trimmed);
        if (!res.ok) {
          return res;
        }
        const existingDefault = Array.from(apiKeySlots.values()).find(
          (slot) => slot.providerId === providerId && slot.isDefault,
        );
        if (existingDefault) {
          existingDefault.apiKey = trimmed;
          existingDefault.updatedAtMs = nextTimestamp();
        } else {
          const now = nextTimestamp();
          const id = nextId(`acc-api-${providerId}`);
          apiKeySlots.set(id, {
            id,
            providerId,
            label: nextAutoLabel("api-key", providerId),
            apiKey: trimmed,
            isDefault: true,
            createdAtMs: now,
            updatedAtMs: now,
          });
        }
        return res;
      }
      const existingDefault = Array.from(apiKeySlots.values()).find(
        (slot) => slot.providerId === providerId && slot.isDefault,
      );
      if (existingDefault) {
        existingDefault.apiKey = trimmed;
        existingDefault.updatedAtMs = nextTimestamp();
      } else {
        const now = nextTimestamp();
        const id = nextId(`acc-api-${providerId}`);
        apiKeySlots.set(id, {
          id,
          providerId,
          label: nextAutoLabel("api-key", providerId),
          apiKey: trimmed,
          isDefault: true,
          createdAtMs: now,
          updatedAtMs: now,
        });
      }
      return {
        ok: true,
        checked: !skipValidation,
        warning: null,
        error: null,
      };
    },
    async deleteProviderApiKey(providerId) {
      localEndpointKeys.delete(providerId);
      const existingDefault = Array.from(apiKeySlots.values()).find(
        (slot) => slot.providerId === providerId && slot.isDefault,
      );
      if (existingDefault) {
        apiKeySlots.delete(existingDefault.id);
        ensureDefaultApiKeyForProvider(providerId);
      }
    },
    async listSubscriptionsOverview() {
      return {
        grok: buildLegacySubscriptionStatus("xai"),
        codex: buildLegacySubscriptionStatus("openai"),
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
    async completeGrokDeviceFlow(deviceCode, intervalSecs, expiresInSecs) {
      await this.completeGrokDeviceFlowAccount(
        deviceCode,
        intervalSecs,
        expiresInSecs,
        null,
        Array.from(subscriptionSlots.values()).find(
          (slot) => slot.providerId === "xai" && slot.isDefault,
        )?.id ?? null,
      );
      return buildLegacySubscriptionStatus("xai");
    },
    async connectCodexSubscription() {
      await this.connectCodexSubscriptionAccount(
        null,
        Array.from(subscriptionSlots.values()).find(
          (slot) => slot.providerId === "openai" && slot.isDefault,
        )?.id ?? null,
      );
      return buildLegacySubscriptionStatus("openai");
    },
    async importExternalCodexAuth() {
      await this.importExternalCodexAuthAccount(null);
      return buildLegacySubscriptionStatus("openai");
    },
    async disconnectSubscription(providerId) {
      if (providerId !== "xai" && providerId !== "openai") {
        throw new Error(`Provider '${providerId}' does not support consumer subscriptions.`);
      }
      const existingDefault = Array.from(subscriptionSlots.values()).find(
        (slot) => slot.providerId === providerId && slot.isDefault,
      );
      if (existingDefault) {
        subscriptionSlots.delete(existingDefault.id);
        ensureDefaultSubscriptionForProvider(providerId);
      }
      return buildLegacySubscriptionStatus(providerId);
    },
    async cancelSubscriptionConnect(providerId) {
      cancelledProviders.add(providerId);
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
      const resolvedLabel = label?.trim() || nextAutoLabel("api-key", normalizedProvider);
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
      const subSlot = subscriptionSlots.get(accountId);
      if (subSlot) {
        subSlot.label = trimmed;
        subSlot.updatedAtMs = nextTimestamp();
        return {
          id: subSlot.id,
          kind: "oauth-sub",
          providerId: subSlot.providerId,
          label: subSlot.label,
          secretId: `oauth-sub:${subSlot.providerId}:${subSlot.id}`,
          maskedHint: null,
          isDefault: subSlot.isDefault,
          createdAtMs: subSlot.createdAtMs,
          updatedAtMs: subSlot.updatedAtMs,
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
      const subSlot = subscriptionSlots.get(accountId);
      if (subSlot) {
        for (const slot of subscriptionSlots.values()) {
          if (slot.providerId === subSlot.providerId) {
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
      const subSlot = subscriptionSlots.get(accountId);
      if (subSlot) {
        subscriptionSlots.delete(accountId);
        ensureDefaultSubscriptionForProvider(subSlot.providerId);
        return buildCredentialAccountsOverview();
      }
      throw new Error(`Credential account '${accountId}' not found.`);
    },
    async completeGrokDeviceFlowAccount(
      deviceCode,
      _intervalSecs,
      _expiresInSecs,
      label,
      existingAccountId,
    ) {
      if (cancelledProviders.has("xai")) {
        cancelledProviders.delete("xai");
        throw new Error("Grok subscription sign-in was cancelled");
      }
      const result = seed.completeGrokDeviceFlow
        ? await seed.completeGrokDeviceFlow(deviceCode)
        : {
            providerId: "xai",
            connected: true,
            accountId: `grok_user_${counter + 1}`,
            planType: null,
            expiresAtMs: nextTimestamp() + 3_600_000,
            borrowedClientWarning: GROK_BORROWED_WARNING,
          };

      const now = nextTimestamp();
      const existing = existingAccountId ? subscriptionSlots.get(existingAccountId) : undefined;
      if (existing) {
        existing.connected = result.connected;
        existing.accountId = result.accountId ?? existing.accountId;
        existing.planType = result.planType ?? existing.planType;
        existing.expiresAtMs = result.expiresAtMs ?? now + 3_600_000;
        if (label?.trim()) {
          existing.label = label.trim();
        }
        existing.updatedAtMs = now;
        return buildSubscriptionView(existing);
      }

      const id = nextId("acc-sub-xai");
      const hasSibling = hasActiveSubscription("xai");
      const slot: PreviewSubscriptionSlot = {
        id,
        providerId: "xai",
        label: label?.trim() || nextAutoLabel("oauth-sub", "xai"),
        connected: result.connected,
        isDefault: !hasSibling,
        accountId: result.accountId ?? `grok_user_${counter}`,
        planType: result.planType ?? null,
        expiresAtMs: result.expiresAtMs ?? now + 3_600_000,
        createdAtMs: now,
        updatedAtMs: now,
      };
      subscriptionSlots.set(id, slot);
      return buildSubscriptionView(slot);
    },
    async connectCodexSubscriptionAccount(label, existingAccountId) {
      cancelledProviders.delete("openai");
      const result = seed.connectCodexSubscription
        ? await seed.connectCodexSubscription()
        : {
            providerId: "openai",
            connected: true,
            accountId: `chatgpt_acct_${counter + 1}`,
            planType: "plus",
            expiresAtMs: nextTimestamp() + 3_600_000,
            borrowedClientWarning: CODEX_BORROWED_WARNING,
          };

      const now = nextTimestamp();
      const existing = existingAccountId ? subscriptionSlots.get(existingAccountId) : undefined;
      if (existing) {
        existing.connected = result.connected;
        existing.accountId = result.accountId ?? existing.accountId;
        existing.planType = result.planType ?? existing.planType;
        existing.expiresAtMs = result.expiresAtMs ?? now + 3_600_000;
        if (label?.trim()) {
          existing.label = label.trim();
        }
        existing.updatedAtMs = now;
        return buildSubscriptionView(existing);
      }

      const id = nextId("acc-sub-openai");
      const hasSibling = hasActiveSubscription("openai");
      const slot: PreviewSubscriptionSlot = {
        id,
        providerId: "openai",
        label: label?.trim() || nextAutoLabel("oauth-sub", "openai"),
        connected: result.connected,
        isDefault: !hasSibling,
        accountId: result.accountId ?? `chatgpt_acct_${counter}`,
        planType: result.planType ?? "plus",
        expiresAtMs: result.expiresAtMs ?? now + 3_600_000,
        createdAtMs: now,
        updatedAtMs: now,
      };
      subscriptionSlots.set(id, slot);
      return buildSubscriptionView(slot);
    },
    async importExternalCodexAuthAccount(label) {
      if (seed.externalCodexAuth === null) {
        throw new Error("No ChatGPT session found in ~/.codex/auth.json.");
      }
      const imported = seed.externalCodexAuth ?? {
        accountId: "chatgpt_imported_acct",
        planType: "pro",
      };
      const now = nextTimestamp();
      const id = nextId("acc-sub-openai");
      const hasSibling = hasActiveSubscription("openai");
      const slot: PreviewSubscriptionSlot = {
        id,
        providerId: "openai",
        label: label?.trim() || nextAutoLabel("oauth-sub", "openai"),
        connected: true,
        isDefault: !hasSibling,
        accountId: imported.accountId,
        planType: imported.planType ?? null,
        expiresAtMs: now + 3_600_000,
        createdAtMs: now,
        updatedAtMs: now,
      };
      subscriptionSlots.set(id, slot);
      return buildSubscriptionView(slot);
    },
    async disconnectSubscriptionAccount(accountId) {
      return this.deleteCredentialAccount(accountId);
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
      return [...baseModels, ...localModels, ...cachedAcpModels.map((m) => ({ ...m }))];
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
      return { ...archivistConfig };
    },
    async updateArchivistConfig(config) {
      archivistConfig = {
        enabled: config.enabled,
        approvalRequired: config.approvalRequired,
        toolCountThreshold: Math.max(1, Math.min(200, config.toolCountThreshold)),
      };
      return { ...archivistConfig };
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
      const prompt = input.prompt.trim();
      const cadenceValue = input.cadenceValue.trim();
      if (!name) {
        throw new Error("Schedule name cannot be empty.");
      }
      if (!prompt) {
        throw new Error("Schedule prompt cannot be empty.");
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
      const record: ScheduleRecord_Serialize = {
        id: nextId("sched"),
        projectId: input.projectId,
        name,
        prompt,
        cadenceKind: input.cadenceKind,
        cadenceValue,
        timezone: input.timezone?.trim() || "UTC",
        allowWebTools: input.allowWebTools,
        retentionDays: input.retentionDays ?? 30,
        maxDurationSeconds: input.maxDurationSeconds ?? 300,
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
      const updated: ScheduleRecord_Serialize = {
        ...existing,
        name: input.name != null ? input.name.trim() : existing.name,
        prompt: input.prompt != null ? input.prompt.trim() : existing.prompt,
        cadenceKind: input.cadenceKind ?? existing.cadenceKind,
        cadenceValue:
          input.cadenceValue != null ? input.cadenceValue.trim() : existing.cadenceValue,
        timezone: input.timezone != null ? input.timezone.trim() : existing.timezone,
        allowWebTools: input.allowWebTools ?? existing.allowWebTools,
        retentionDays: input.retentionDays ?? existing.retentionDays,
        maxDurationSeconds: input.maxDurationSeconds ?? existing.maxDurationSeconds,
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
      const run = seed.onRunScheduleNow
        ? await seed.onRunScheduleNow(id)
        : {
            id: nextId("run"),
            scheduleId: existing.id,
            projectId: existing.projectId,
            sessionId: null,
            status: "ok" as const,
            startedAtMs: nextTimestamp(),
            finishedAtMs: nextTimestamp(),
            summary: `Completed read-only run for "${existing.name}".`,
            error: null,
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
            apiKeySlots.size > 0 || hasActiveSubscription("xai") || hasActiveSubscription("openai")
              ? ("ok" as const)
              : ("info" as const),
          summary:
            apiKeySlots.size > 0 || hasActiveSubscription("xai") || hasActiveSubscription("openai")
              ? `${apiKeySlots.size} API key account(s), ${Array.from(subscriptionSlots.values()).filter((s) => s.connected).length} subscription(s) configured.`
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
        trayEnabled: preferences.trayEnabled,
        quickLauncherShortcut: preferences.quickLauncherShortcut ?? null,
      };
      return { ...desktopPreferences };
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
    async getAcpRuntimeStatus() {
      return { ...acpStatus, authMethods: [...acpStatus.authMethods] };
    },
    async refreshAcpModels() {
      if (!acpStatus.binaryFound) {
        throw new Error(`Google Antigravity CLI (\`agy\`) was not found. ${acpStatus.installHint}`);
      }
      const nextModels: CatalogModel_Serialize[] =
        seed.acpModels && seed.acpModels.length > 0
          ? seed.acpModels.map((m) => ({ ...m }))
          : [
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
            ];
      cachedAcpModels = nextModels.map((m) => ({ ...m }));
      acpStatus = {
        ...acpStatus,
        running: true,
        authenticated: true,
        cachedModelCount: nextModels.length,
        lastError: null,
      };
      return nextModels;
    },
    async startAcpLogin() {
      if (!acpStatus.binaryFound) {
        throw new Error(`Google Antigravity CLI (\`agy\`) was not found. ${acpStatus.installHint}`);
      }
      const models = await this.refreshAcpModels();
      return {
        authenticated: true,
        status: { ...acpStatus, authMethods: [...acpStatus.authMethods] },
        message: `Connected to Google Antigravity (ACP). Loaded ${models.length} model(s).`,
      };
    },
    async setAcpBinaryPath(path) {
      const trimmed = path?.trim() || null;
      acpStatus = {
        ...acpStatus,
        customBinaryPath: trimmed,
        binaryFound: Boolean(trimmed || seed.acpStatus?.binaryFound),
        binaryPath: trimmed ?? seed.acpStatus?.binaryPath ?? null,
        version: trimmed ? "agy 0.1.0" : (seed.acpStatus?.version ?? null),
        lastError: null,
      };
      return { ...acpStatus, authMethods: [...acpStatus.authMethods] };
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
      browserStatus = {
        ...browserStatus,
        enabled: config.enabled,
        headless: config.headless,
        allowLocalhost: config.allowLocalhost,
        customBinaryPath: trimmed,
        binaryFound: Boolean(trimmed || seed.browserStatus?.binaryFound !== false),
        binaryPath:
          trimmed ??
          seed.browserStatus?.binaryPath ??
          "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
        browserKind: trimmed ? "custom" : (seed.browserStatus?.browserKind ?? "edge"),
        activeSessions: config.enabled ? browserStatus.activeSessions : [],
      };
      return {
        ...browserStatus,
        activeSessions: browserStatus.activeSessions.map((s) => ({ ...s })),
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
  };
}

export function createDesktopClient(): DesktopClient {
  return isTauriRuntime() ? createTauriClient() : createPreviewClient();
}

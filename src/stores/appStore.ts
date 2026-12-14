import { createContext, useContext } from "react";
import { create, type StoreApi, type UseBoundStore, useStore } from "zustand";
import type {
  AcpLoginOutcome,
  AcpRuntimeStatus,
  AddApiKeyAccountResult_Serialize,
  AppInfo,
  ApplyArenaOutcome_Serialize,
  ApplyPersistentOutcome_Serialize,
  ApplySwarmOutcome_Serialize,
  ArchivistConfig_Deserialize,
  ArchivistConfig_Serialize,
  ArenaContenderSpec_Deserialize,
  ArenaDefaultsConfig_Deserialize,
  ArenaDefaultsConfig_Serialize,
  ArenaRunView_Serialize,
  AttachedImageView,
  BrowserConfig_Deserialize,
  BrowserRuntimeStatus_Serialize,
  CatalogModel_Serialize,
  CheckpointRecord,
  CodexOAuthConfig,
  CompactionOutcomeView,
  CompiledReflexDraft_Serialize,
  CreateAgentSessionRequest_Deserialize,
  CreateLocalEndpointInput,
  CreateProjectInput,
  CreateScheduleInput_Deserialize,
  CredentialAccountRecord_Serialize,
  CredentialAccountsOverview_Serialize,
  DesktopPreferences_Deserialize,
  DesktopPreferences_Serialize,
  DeviceFlowChallenge,
  DiagnosticsReport_Serialize,
  DoneReason,
  ExecutionModeSpec,
  GrokOAuthConfig,
  HooksTrustStatusView_Serialize,
  InterruptRequest_Deserialize,
  InterruptResponse_Deserialize,
  IsolationLevel,
  KeyValidationResult_Serialize,
  LocalEndpointDiscovery_Serialize,
  LocalEndpointRecord,
  LocalModelOverrideRecord_Serialize,
  LspConfig_Deserialize,
  LspStatusOverview_Serialize,
  McpRegistryServerEntry,
  McpServerStatusView,
  McpToolDescriptor,
  MemoryAutoWriteRecord_Serialize,
  MemoryConsolidateOutcome,
  MemoryContentsView_Serialize,
  MessageSearchHit,
  ModelTier,
  ModeProgressEvent_Deserialize,
  PermissionMode,
  PermissionPolicy_Deserialize,
  PermissionPolicy_Serialize,
  PersistentDefaultsConfig_Deserialize,
  PersistentDefaultsConfig_Serialize,
  PersistentRunView_Serialize,
  PlanRecord_Serialize,
  PlanStatus,
  PluginSummary_Serialize,
  PolicyEvolvePreview_Serialize,
  PolicyEvolveProgress,
  PolicyEvolveReport_Serialize,
  PolicyOverviewView_Serialize,
  Project,
  ProviderStatusView_Serialize,
  ReasoningEffort,
  ReflexRecord_Serialize,
  ReflexRunEvent_Deserialize,
  ReflexRunRecord_Serialize,
  ReflexStepResult_Serialize,
  RestoreOutcome,
  RestorePlan,
  ReviewProposalView_Serialize,
  RunPolicyEvolveInput_Deserialize,
  SaveReflexInput_Deserialize,
  SaveSubagentRoleRoutesInput,
  SaveUserMcpServerInput_Deserialize,
  SaveWebSearchConfigInput_Deserialize,
  ScheduleRecord_Serialize,
  ScheduleRunRecord_Serialize,
  SecretScrubReport,
  SendSessionMailRequest_Deserialize,
  SendSessionMailResponse_Serialize,
  SessionAgentState,
  SessionSummary,
  SessionSummary_Serialize,
  SessionTranscriptView_Serialize,
  SkillSummaryView_Serialize,
  SpeedMode,
  StorageGcReport,
  SubagentRoleRoutesView,
  SubscriptionAccountView_Serialize,
  SubscriptionStatus_Serialize,
  SubscriptionsOverview_Serialize,
  SwarmDefaultsConfig_Deserialize,
  SwarmDefaultsConfig_Serialize,
  SwarmRunView_Serialize,
  TodoItem,
  TokenUsage,
  TrajectoryConfig,
  TrajectoryStats_Serialize,
  TurnEvent_Deserialize,
  UndoToMessageOutcome_Serialize,
  UpdateCheckResult_Serialize,
  UpdateInstallResult_Serialize,
  UpdateLocalEndpointInput_Deserialize,
  UpdateProgressEvent,
  UpdateProjectInput_Deserialize,
  UpdateScheduleInput_Deserialize,
  UpsertLocalModelOverrideInput_Deserialize,
  WebSearchConfigView_Serialize,
  WorktreeApplyOutcome,
  WorktreeStatusView,
} from "../bindings/tauri";
import {
  buildArenaSessionTitle,
  modelToContenderSpec,
  resolveDefaultArenaLineup,
} from "../features/arena/arenaModels";
import {
  type ActiveStreamState,
  clampContextWindow,
  clampReasoningEffort,
  clampSpeedMode,
  effortToRequestParam,
  extractFileDiffFromPreview,
  getAvailableCatalogModels,
  getVisibleCatalogModels,
  MAX_IMAGE_BYTES,
  type ModelExecutionPrefs,
  modelKey,
  readFileAsDataUrl,
  resolveModelExecutionState,
  resolveSelectedModelForSession,
  type SelectedModel,
  type SubagentActivityItem,
  supportsFastMode,
  type ToolActivityItem,
  type TurnMetadata,
} from "../features/chat/chatModels";
import {
  createDesktopClient,
  DEFAULT_PERMISSION_POLICY,
  type DesktopClient,
  formatError,
  GENERAL_PROJECT_ID,
  type RuntimeMode,
} from "../lib/ipc";
import { deriveInitialSessionTitle } from "../lib/sessionTitle";
import { createStreamBuffer } from "../lib/streamBuffer";
import {
  type ClearSessionLiveStateOptions,
  createLiveStreamStore,
  getLiveStreamStore,
  type LiveStreamStore,
  type LiveStreamStoreHook,
  registerLiveStreamStore,
  useLiveStreamStore,
} from "./liveStreamStore";

export interface ActiveModeRunningIds {
  arena: Record<string, boolean>;
  persistent: Record<string, boolean>;
  swarm: Record<string, boolean>;
}

export type SettingsSection =
  | "models"
  | "providers"
  | "subscriptions"
  | "local"
  | "permissions"
  | "lsp"
  | "browser"
  | "projects"
  | "automations"
  | "review"
  | "plugins"
  | "diagnostics";

export type SearchModalCategory = "all" | "conversations" | "projects" | "commands" | "settings";

export interface ComposerDraftRequest {
  sessionId: string;
  text: string;
  nonce: number;
}

export interface NavHistoryEntry {
  projectId: string;
  sessionId: string | null;
}

export interface SessionStateChangedEvent {
  sessionId: string;
  projectId: string;
  agentState: SessionAgentState;
  unreadMailCount: number;
  updatedAtMs?: number;
}

export interface BackgroundTurnEvent {
  sessionId: string;
  projectId: string;
  event: TurnEvent_Deserialize;
}

export interface MailboxUpdatedEvent {
  projectId: string;
  toSessionId: string;
  fromSessionId: string | null;
  unreadMailCount: number;
}

export interface SessionInterruptEvent {
  sessionId: string;
  projectId: string;
  request: InterruptRequest_Deserialize;
}

export interface BrowserStateChangedEvent {
  sessionId: string;
  active: boolean;
  currentUrl: string | null;
}

export interface MemoryUpdatedEvent {
  projectId: string | null;
  autoSavedCount: number;
  stagedCount: number;
  curatorModel: string;
  summary: string | null;
}

export interface LiveReflexStepProgress {
  stepId: string;
  label: string;
  toolName: string;
  status: "pending" | "running" | "passed" | "healing" | "healed" | "failed" | "skipped";
  durationMs: number;
  tokensUsed: number;
  healed: boolean;
  healReason: string | null;
  assertionSummary: string;
  outputPreview: string;
  error: string | null;
}

export interface LiveReflexRunState {
  runId: string | null;
  reflexId: string;
  reflexName: string;
  running: boolean;
  totalSteps: number;
  steps: LiveReflexStepProgress[];
  completedRun: ReflexRunRecord_Serialize | null;
}

export interface AppState {
  runtime: RuntimeMode;
  appInfo: AppInfo | null;
  projects: Project[];
  activeProjectId: string;
  includeArchived: boolean;
  sessionsByProject: Record<string, SessionSummary[]>;
  sessionsById: Record<string, SessionSummary>;
  activeSessionId: string | null;
  searchQuery: string;
  searchAllProjects: boolean;
  searchHits: MessageSearchHit[];
  isSearching: boolean;
  sidebarOpen: boolean;
  settingsOpen: boolean;
  activeSettingsSection: SettingsSection;
  newProjectModalOpen: boolean;
  newAgentModalOpen: boolean;
  splitSessionId: string | null;
  worktreeStatusBySession: Record<string, WorktreeStatusView | null>;
  loading: boolean;
  error: string | null;
  providerStatuses: ProviderStatusView_Serialize[];
  providersLoading: boolean;
  subscriptionsOverview: SubscriptionsOverview_Serialize | null;
  subscriptionsLoading: boolean;
  acpStatus: AcpRuntimeStatus | null;
  acpLoading: boolean;
  lspStatus: LspStatusOverview_Serialize | null;
  lspLoading: boolean;
  browserStatus: BrowserRuntimeStatus_Serialize | null;
  browserLoading: boolean;
  activeBrowserUrlBySession: Record<string, string>;
  credentialAccounts: CredentialAccountsOverview_Serialize | null;
  credentialAccountsLoading: boolean;
  localDiscoveries: LocalEndpointDiscovery_Serialize[];
  localLoading: boolean;
  transcriptsBySession: Record<string, SessionTranscriptView_Serialize>;
  transcriptLruOrder: string[];
  activeStreamingSessionIds: Record<string, boolean>;
  activePendingInterruptSessionIds: Record<string, boolean>;
  activeModeRunningIds: ActiveModeRunningIds;
  streamErrorBySession: Record<string, string | null>;
  turnMetaBySession: Record<string, Record<number, TurnMetadata>>;
  compactingBySession: Record<string, boolean>;
  selectedModel: SelectedModel | null;
  selectedEffort: ReasoningEffort;
  selectedContextWindow: number | null;
  selectedSpeedMode: SpeedMode;
  modelPrefsByKey: Record<string, ModelExecutionPrefs>;
  catalogModels: CatalogModel_Serialize[];
  modelVisibility: Record<string, boolean>;
  catalogLoading: boolean;
  pendingInterruptBySession: Record<string, InterruptRequest_Deserialize | null>;
  checkpointsBySession: Record<string, CheckpointRecord[]>;
  globalPermissionPolicy: PermissionPolicy_Serialize;
  projectPermissionPolicyByProject: Record<string, PermissionPolicy_Serialize>;
  permissionPolicyLoading: boolean;
  planMode: boolean;
  plansBySession: Record<string, PlanRecord_Serialize[]>;
  todosBySession: Record<string, TodoItem[]>;
  subagentsBySession: Record<string, SubagentActivityItem[]>;
  pendingReviews: ReviewProposalView_Serialize[];
  reviewInboxLoading: boolean;
  memoryContents: MemoryContentsView_Serialize | null;
  archivistConfig: ArchivistConfig_Serialize | null;
  memoryAutoWrites: MemoryAutoWriteRecord_Serialize[];
  activeSkills: SkillSummaryView_Serialize[];
  plugins: PluginSummary_Serialize[];
  pluginsLoading: boolean;
  mcpServers: McpServerStatusView[];
  mcpLoading: boolean;
  schedules: ScheduleRecord_Serialize[];
  schedulesLoading: boolean;
  scheduleRunsById: Record<string, ScheduleRunRecord_Serialize[]>;
  projectHooks: HooksTrustStatusView_Serialize[];
  hooksLoading: boolean;
  diagnosticsReport: DiagnosticsReport_Serialize | null;
  diagnosticsLoading: boolean;
  lastGcReport: StorageGcReport | null;
  lastScrubReport: SecretScrubReport | null;
  trajectoryConfig: TrajectoryConfig | null;
  trajectoryStats: TrajectoryStats_Serialize | null;
  policyTier: ModelTier;
  policyOverview: PolicyOverviewView_Serialize | null;
  evolveModalOpen: boolean;
  desktopPreferences: DesktopPreferences_Serialize | null;
  updateCheckResult: UpdateCheckResult_Serialize | null;
  updateProgress: UpdateProgressEvent | null;
  updateInstalling: boolean;
  updateInstalledVersion: string | null;
  updateDismissedVersion: string | null;
  updateInstallError: string | null;
  webSearchConfig: WebSearchConfigView_Serialize | null;
  subagentRoleRoutes: SubagentRoleRoutesView | null;
  commandPaletteOpen: boolean;
  commandPaletteCategory: SearchModalCategory;
  checkpointsOpen: boolean;
  composerDraftRequest: ComposerDraftRequest | null;
  navHistory: NavHistoryEntry[];
  navIndex: number;
  reflexes: ReflexRecord_Serialize[];
  reflexesLoading: boolean;
  reflexesOpen: boolean;
  reflexCompileDraft: CompiledReflexDraft_Serialize | null;
  reflexRunsById: Record<string, ReflexRunRecord_Serialize[]>;
  liveReflexRun: LiveReflexRunState | null;
  arenaOpen: boolean;
  arenaInitialPrompt: string;
  executionModes: ExecutionModeSpec[];
  arenaDefaults: ArenaDefaultsConfig_Serialize | null;
  arenaRunning: boolean;
  arenaRunningSessionId: string | null;
  arenaCancellingSessionId: string | null;
  arenaGrafting: boolean;
  arenaGraftStatus: string | null;
  arenaGraftStatusBySession: Record<string, string | null>;
  arenaApplying: boolean;
  arenaRun: ArenaRunView_Serialize | null;
  arenaRunsBySession: Record<string, ArenaRunView_Serialize>;
  arenaAppliedNotice: { label: string; files: string[] } | null;
  arenaAppliedNoticeBySession: Record<string, { label: string; files: string[] } | null>;
  arenaPanelDismissedBySession: Record<string, boolean>;
  persistentOpen: boolean;
  persistentInitialGoal: string;
  persistentDefaults: PersistentDefaultsConfig_Serialize | null;
  persistentRunsBySession: Record<string, PersistentRunView_Serialize>;
  persistentApplying: boolean;
  persistentAppliedNoticeBySession: Record<string, { files: string[] } | null>;
  swarmOpen: boolean;
  swarmInitialPrompt: string;
  swarmDefaults: SwarmDefaultsConfig_Serialize | null;
  swarmRunsBySession: Record<string, SwarmRunView_Serialize>;
  swarmApplying: boolean;
  swarmAppliedNoticeBySession: Record<string, { files: string[] } | null>;
}

export interface AppActions {
  bootstrap: () => Promise<void>;
  selectProject: (projectId: string) => Promise<void>;
  createProject: (input: CreateProjectInput) => Promise<Project | null>;
  updateProject: (id: string, input: UpdateProjectInput_Deserialize) => Promise<Project | null>;
  deleteProject: (id: string) => Promise<boolean>;
  setIncludeArchived: (include: boolean) => Promise<void>;
  selectSession: (sessionId: string | null, projectId?: string) => Promise<void>;
  goBackSession: () => Promise<void>;
  goForwardSession: () => Promise<void>;
  setCheckpointsOpen: (open: boolean) => void;
  toggleCheckpointsOpen: () => void;
  startNewConversation: (projectId?: string) => Promise<void>;
  createSession: (title?: string | null, projectId?: string) => Promise<SessionSummary | null>;
  deleteSession: (id: string) => Promise<boolean>;
  setSearchQuery: (query: string) => Promise<void>;
  setSearchAllProjects: (all: boolean) => Promise<void>;
  pickFolders: () => Promise<string[]>;
  toggleSidebar: () => void;
  openSettings: (section?: SettingsSection) => void;
  closeSettings: () => void;
  setActiveSettingsSection: (section: SettingsSection) => void;
  setNewProjectModalOpen: (open: boolean) => void;
  clearError: () => void;
  refreshProviderStatuses: () => Promise<void>;
  saveProviderApiKey: (
    providerId: string,
    apiKey: string,
    skipValidation: boolean,
  ) => Promise<KeyValidationResult_Serialize>;
  deleteProviderApiKey: (providerId: string) => Promise<void>;
  refreshSubscriptionsOverview: () => Promise<void>;
  refreshAcpStatus: () => Promise<AcpRuntimeStatus | null>;
  refreshAcpModels: () => Promise<CatalogModel_Serialize[]>;
  startAcpLogin: () => Promise<AcpLoginOutcome>;
  setAcpBinaryPath: (path: string | null) => Promise<AcpRuntimeStatus>;
  refreshLspStatus: () => Promise<LspStatusOverview_Serialize | null>;
  updateLspConfig: (config: LspConfig_Deserialize) => Promise<LspStatusOverview_Serialize>;
  refreshBrowserStatus: () => Promise<BrowserRuntimeStatus_Serialize | null>;
  updateBrowserConfig: (
    config: BrowserConfig_Deserialize,
  ) => Promise<BrowserRuntimeStatus_Serialize>;
  closeSessionBrowser: (sessionId: string) => Promise<BrowserRuntimeStatus_Serialize>;
  handleBrowserStateChanged: (event: BrowserStateChangedEvent) => void;
  updateGrokOauthConfig: (config: GrokOAuthConfig) => Promise<GrokOAuthConfig>;
  updateCodexOauthConfig: (config: CodexOAuthConfig) => Promise<CodexOAuthConfig>;
  startGrokDeviceFlow: () => Promise<DeviceFlowChallenge>;
  completeGrokDeviceFlow: (
    deviceCode: string,
    intervalSecs: number,
    expiresInSecs: number,
  ) => Promise<SubscriptionStatus_Serialize>;
  connectCodexSubscription: () => Promise<SubscriptionStatus_Serialize>;
  importExternalCodexAuth: () => Promise<SubscriptionStatus_Serialize>;
  disconnectSubscription: (providerId: string) => Promise<SubscriptionStatus_Serialize>;
  cancelSubscriptionConnect: (providerId: string) => Promise<void>;
  refreshCredentialAccounts: () => Promise<CredentialAccountsOverview_Serialize>;
  addApiKeyAccount: (
    providerId: string,
    label: string | null,
    apiKey: string,
    skipValidation: boolean,
  ) => Promise<AddApiKeyAccountResult_Serialize>;
  testApiKeyAccount: (accountId: string) => Promise<KeyValidationResult_Serialize>;
  renameCredentialAccount: (
    accountId: string,
    label: string,
  ) => Promise<CredentialAccountRecord_Serialize>;
  setDefaultCredentialAccount: (accountId: string) => Promise<CredentialAccountsOverview_Serialize>;
  deleteCredentialAccount: (accountId: string) => Promise<CredentialAccountsOverview_Serialize>;
  completeGrokDeviceFlowAccount: (
    deviceCode: string,
    intervalSecs: number,
    expiresInSecs: number,
    label: string | null,
    existingAccountId?: string | null,
  ) => Promise<SubscriptionAccountView_Serialize>;
  connectCodexSubscriptionAccount: (
    label: string | null,
    existingAccountId?: string | null,
  ) => Promise<SubscriptionAccountView_Serialize>;
  importExternalCodexAuthAccount: (
    label: string | null,
  ) => Promise<SubscriptionAccountView_Serialize>;
  disconnectSubscriptionAccount: (
    accountId: string,
  ) => Promise<CredentialAccountsOverview_Serialize>;
  discoverLocalEndpoints: () => Promise<void>;
  createLocalEndpoint: (
    input: CreateLocalEndpointInput,
    apiKey?: string,
  ) => Promise<LocalEndpointRecord>;
  updateLocalEndpoint: (
    id: string,
    input: UpdateLocalEndpointInput_Deserialize,
  ) => Promise<LocalEndpointRecord>;
  deleteLocalEndpoint: (id: string) => Promise<void>;
  upsertLocalModelOverride: (
    input: UpsertLocalModelOverrideInput_Deserialize,
  ) => Promise<LocalModelOverrideRecord_Serialize>;
  deleteLocalModelOverride: (endpointId: string, modelId: string) => Promise<void>;
  loadTranscript: (sessionId: string) => Promise<SessionTranscriptView_Serialize | null>;
  sendMessage: (
    text: string,
    attachmentShas?: string[],
    optimisticAttachments?: AttachedImageView[],
    pendingFiles?: File[],
  ) => Promise<void>;
  cancelActiveTurn: (sessionId?: string) => Promise<void>;
  compactActiveSession: (instructions?: string | null) => Promise<CompactionOutcomeView | null>;
  forkFromMessage: (
    sessionId: string,
    upToSeq: number,
    reRunWithModel?: SelectedModel | null,
  ) => Promise<SessionSummary_Serialize | null>;
  renameSession: (sessionId: string, title: string) => Promise<SessionSummary_Serialize | null>;
  attachImage: (sessionId: string, file: File) => Promise<AttachedImageView | null>;
  exportMarkdown: (sessionId: string) => Promise<string | null>;
  setSelectedModel: (model: SelectedModel | null) => void;
  selectModelWithPrefs: (model: SelectedModel, patch: ModelExecutionPrefs) => void;
  setSelectedEffort: (effort: ReasoningEffort) => void;
  setSelectedContextWindow: (tokens: number | null) => void;
  setSelectedSpeedMode: (mode: SpeedMode) => void;
  setModelVisibility: (updates: Record<string, boolean>) => Promise<void>;
  refreshCatalog: (refreshRemote?: boolean) => Promise<void>;
  handleCatalogUpdated: (payload?: unknown) => Promise<void>;
  loadPermissionPolicy: (projectId?: string | null) => Promise<PermissionPolicy_Serialize | null>;
  savePermissionPolicy: (
    projectId: string | null,
    policy: PermissionPolicy_Deserialize,
  ) => Promise<PermissionPolicy_Serialize>;
  resetProjectPermissionPolicy: (projectId: string) => Promise<PermissionPolicy_Serialize>;
  setActiveProjectPermissionMode: (
    mode: PermissionMode,
  ) => Promise<PermissionPolicy_Serialize | null>;
  resolveInterrupt: (
    sessionId: string,
    interruptId: string,
    response: InterruptResponse_Deserialize,
  ) => Promise<void>;
  loadCheckpoints: (sessionId: string) => Promise<CheckpointRecord[]>;
  previewRestore: (sessionId: string, checkpointId: string) => Promise<RestorePlan>;
  restoreCheckpoint: (sessionId: string, checkpointId: string) => Promise<RestoreOutcome>;
  undoLastCheckpoint: (sessionId: string) => Promise<RestoreOutcome>;
  undoToMessage: (
    sessionId: string,
    messageSeq: number,
  ) => Promise<UndoToMessageOutcome_Serialize | null>;
  clearComposerDraftRequest: () => void;
  openPathInOs: (path: string) => Promise<void>;
  setPlanMode: (enabled: boolean) => void;
  togglePlanMode: () => void;
  loadSessionPlans: (sessionId: string) => Promise<PlanRecord_Serialize[]>;
  decidePlan: (
    planId: string,
    status: PlanStatus,
    feedback?: string | null,
  ) => Promise<PlanRecord_Serialize>;
  approveAndExecutePlan: (plan: PlanRecord_Serialize) => Promise<void>;
  requestPlanChanges: (plan: PlanRecord_Serialize, feedback: string) => Promise<void>;
  declinePlan: (plan: PlanRecord_Serialize) => Promise<void>;
  loadPendingReviews: () => Promise<ReviewProposalView_Serialize[]>;
  approveReviewProposal: (
    id: string,
    editedContent?: string | null,
    expectedBaseSha256?: string | null,
  ) => Promise<void>;
  rejectReviewProposal: (id: string) => Promise<void>;
  loadMemoryAndSkills: (projectId?: string | null) => Promise<void>;
  saveMemoryContent: (scope: string, projectId: string | null, content: string) => Promise<void>;
  updateArchivistConfig: (
    config: ArchivistConfig_Deserialize,
  ) => Promise<ArchivistConfig_Serialize>;
  undoMemoryAutoWrite: (id: string) => Promise<MemoryAutoWriteRecord_Serialize[]>;
  consolidateMemory: (projectId?: string | null) => Promise<MemoryConsolidateOutcome>;
  handleMemoryUpdated: (payload: MemoryUpdatedEvent) => void;
  openEvolveModal: () => void;
  closeEvolveModal: () => void;
  loadPolicyOverview: (tier?: ModelTier) => Promise<PolicyOverviewView_Serialize>;
  savePolicyContent: (
    tier: ModelTier,
    content: string,
    note?: string | null,
  ) => Promise<PolicyOverviewView_Serialize>;
  rollbackPolicyVersion: (
    tier: ModelTier,
    version: number,
  ) => Promise<PolicyOverviewView_Serialize>;
  previewPolicyEvolve: (
    input: RunPolicyEvolveInput_Deserialize,
  ) => Promise<PolicyEvolvePreview_Serialize>;
  runPolicyEvolve: (
    input: RunPolicyEvolveInput_Deserialize,
    onProgress?: (event: PolicyEvolveProgress) => void,
  ) => Promise<PolicyEvolveReport_Serialize>;
  loadPluginsAndMcp: (projectId?: string | null) => Promise<void>;
  installPluginFromFolder: (sourceDir: string) => Promise<PluginSummary_Serialize>;
  installPluginFromGithub: (source: string) => Promise<PluginSummary_Serialize>;
  setPluginEnabled: (
    pluginId: string,
    scopeKey: string,
    enabled: boolean,
  ) => Promise<PluginSummary_Serialize>;
  uninstallPlugin: (pluginId: string) => Promise<void>;
  approveMcpStdioServer: (projectId: string, serverName: string) => Promise<void>;
  refreshMcpServerTools: (projectId: string, serverName: string) => Promise<McpToolDescriptor[]>;
  saveUserMcpServer: (
    projectId: string,
    input: SaveUserMcpServerInput_Deserialize,
  ) => Promise<McpServerStatusView>;
  setUserMcpServerEnabled: (
    projectId: string,
    serverName: string,
    enabled: boolean,
  ) => Promise<void>;
  deleteUserMcpServer: (projectId: string, serverName: string) => Promise<void>;
  searchMcpRegistry: (query: string, limit?: number | null) => Promise<McpRegistryServerEntry[]>;
  setCommandPaletteOpen: (open: boolean, category?: SearchModalCategory) => void;
  setCommandPaletteCategory: (category: SearchModalCategory) => void;
  toggleCommandPalette: (category?: SearchModalCategory) => void;
  searchSessions: (
    query: string,
    projectId?: string | null,
    limit?: number | null,
  ) => Promise<MessageSearchHit[]>;
  loadSchedules: (projectId?: string | null) => Promise<ScheduleRecord_Serialize[]>;
  createSchedule: (input: CreateScheduleInput_Deserialize) => Promise<ScheduleRecord_Serialize>;
  updateSchedule: (
    id: string,
    input: UpdateScheduleInput_Deserialize,
  ) => Promise<ScheduleRecord_Serialize>;
  deleteSchedule: (id: string) => Promise<boolean>;
  pauseSchedule: (id: string, reason?: string | null) => Promise<ScheduleRecord_Serialize>;
  resumeSchedule: (id: string) => Promise<ScheduleRecord_Serialize>;
  runScheduleNow: (id: string) => Promise<ScheduleRunRecord_Serialize>;
  loadScheduleRuns: (
    scheduleId: string,
    limit?: number | null,
  ) => Promise<ScheduleRunRecord_Serialize[]>;
  loadProjectHooks: (projectId?: string) => Promise<HooksTrustStatusView_Serialize[]>;
  approveHooksDir: (projectId: string, dirPath: string) => Promise<HooksTrustStatusView_Serialize>;
  revokeHooksDir: (projectId: string, dirPath: string) => Promise<boolean>;
  runDiagnostics: (projectId?: string | null) => Promise<DiagnosticsReport_Serialize>;
  runStorageGc: () => Promise<StorageGcReport>;
  runSecretScrub: () => Promise<SecretScrubReport>;
  loadTrajectoryTelemetry: () => Promise<void>;
  updateTrajectoryConfig: (config: TrajectoryConfig) => Promise<TrajectoryConfig>;
  exportTrajectoriesJsonl: (projectId?: string | null) => Promise<string>;
  clearTrajectories: () => Promise<number>;
  loadDesktopPreferences: () => Promise<DesktopPreferences_Serialize>;
  updateDesktopPreferences: (
    preferences: DesktopPreferences_Deserialize,
  ) => Promise<DesktopPreferences_Serialize>;
  checkForUpdates: () => Promise<UpdateCheckResult_Serialize>;
  checkForUpdatesSilent: () => Promise<UpdateCheckResult_Serialize | null>;
  handleUpdateProgressEvent: (event: UpdateProgressEvent) => void;
  installAvailableUpdate: () => Promise<UpdateInstallResult_Serialize | null>;
  relaunchApp: () => Promise<void>;
  finishStartup: () => Promise<void>;
  dismissUpdateBanner: (version: string) => void;
  loadWebSearchConfig: () => Promise<WebSearchConfigView_Serialize>;
  saveWebSearchConfig: (
    input: SaveWebSearchConfigInput_Deserialize,
  ) => Promise<WebSearchConfigView_Serialize>;
  loadSubagentRoleRoutes: () => Promise<SubagentRoleRoutesView>;
  saveSubagentRoleRoutes: (input: SaveSubagentRoleRoutesInput) => Promise<SubagentRoleRoutesView>;
  setNewAgentModalOpen: (open: boolean) => void;
  setSplitSessionId: (sessionId: string | null) => Promise<void>;
  createAgentSession: (
    input: CreateAgentSessionRequest_Deserialize,
    selectCreated?: boolean,
  ) => Promise<SessionSummary_Serialize | null>;
  sendSessionMail: (
    input: SendSessionMailRequest_Deserialize,
  ) => Promise<SendSessionMailResponse_Serialize | null>;
  refreshWorktreeStatus: (sessionId: string) => Promise<WorktreeStatusView | null>;
  applySessionWorktree: (sessionId: string) => Promise<WorktreeApplyOutcome | null>;
  discardSessionWorktree: (sessionId: string) => Promise<SessionSummary_Serialize | null>;
  pruneOrphanWorktrees: () => Promise<number>;
  handleSessionStateChanged: (payload: SessionStateChangedEvent) => void;
  handleBackgroundTurnEvent: (payload: BackgroundTurnEvent) => void;
  handleMailboxUpdated: (payload: MailboxUpdatedEvent) => void;
  handleSessionInterruptRequested: (payload: SessionInterruptEvent) => void;
  openReflexes: () => void;
  closeReflexes: () => void;
  loadReflexes: (projectId?: string | null) => Promise<void>;
  compileSessionToReflex: (
    sessionId?: string | null,
  ) => Promise<CompiledReflexDraft_Serialize | null>;
  dismissReflexCompileDraft: () => void;
  saveReflex: (input: SaveReflexInput_Deserialize) => Promise<ReflexRecord_Serialize | null>;
  deleteReflex: (id: string) => Promise<boolean>;
  runReflex: (
    reflexId: string,
    paramValues?: Record<string, string>,
  ) => Promise<ReflexRunRecord_Serialize | null>;
  cancelReflexRun: (runId: string) => Promise<boolean>;
  loadReflexRuns: (reflexId: string, limit?: number) => Promise<void>;
  handleReflexRunEvent: (event: ReflexRunEvent_Deserialize) => void;
  openArena: (initialPrompt?: string) => void;
  closeArena: () => void;
  loadExecutionModes: () => Promise<void>;
  loadArenaDefaults: (projectId?: string | null) => Promise<ArenaDefaultsConfig_Serialize | null>;
  saveArenaDefaults: (
    config: ArenaDefaultsConfig_Deserialize,
    projectId?: string | null,
  ) => Promise<ArenaDefaultsConfig_Serialize | null>;
  launchQuickArena: (prompt: string) => Promise<ArenaRunView_Serialize | null>;
  runArena: (input: {
    prompt: string;
    isolation: IsolationLevel;
    contenders: ArenaContenderSpec_Deserialize[];
    verifyCommand?: string | null;
    autoGraft?: boolean;
    judge?: ArenaContenderSpec_Deserialize | null;
    saveAsDefaults?: boolean;
    targetSessionId?: string;
  }) => Promise<ArenaRunView_Serialize | null>;
  cancelArenaRun: (sessionId?: string) => Promise<boolean>;
  discardArenaRun: (sessionId?: string) => Promise<void>;
  dismissInlineArenaPanel: (sessionId: string) => void;
  applyArenaLane: (
    laneId: string,
    sessionId?: string,
  ) => Promise<ApplyArenaOutcome_Serialize | null>;
  graftArenaLanes: (
    judge: ArenaContenderSpec_Deserialize,
    instructions?: string | null,
    sessionId?: string,
  ) => Promise<ArenaRunView_Serialize | null>;
  applyArenaGraft: (sessionId?: string) => Promise<ApplyArenaOutcome_Serialize | null>;
  openPersistent: (initialGoal?: string) => void;
  closePersistent: () => void;
  loadPersistentDefaults: (
    projectId?: string | null,
  ) => Promise<PersistentDefaultsConfig_Serialize | null>;
  savePersistentDefaults: (
    config: PersistentDefaultsConfig_Deserialize,
    projectId?: string | null,
  ) => Promise<PersistentDefaultsConfig_Serialize | null>;
  loadPersistentRunForSession: (sessionId: string) => Promise<PersistentRunView_Serialize | null>;
  launchQuickPersistent: (goal: string) => Promise<PersistentRunView_Serialize | null>;
  startPersistentRun: (input: {
    goal: string;
    doneCriteria?: string[];
    isolation: IsolationLevel;
    model: ArenaContenderSpec_Deserialize;
    verifyCommand?: string | null;
    deadlineSecs?: number | null;
    maxCycles?: number | null;
    tokenBudget?: number | null;
    costBudgetUsd?: number | null;
    enableSelfAudit?: boolean | null;
    enableNativeGpt63?: boolean | null;
    saveAsDefaults?: boolean;
    targetSessionId?: string;
  }) => Promise<PersistentRunView_Serialize | null>;
  pausePersistentRun: (sessionId?: string) => Promise<PersistentRunView_Serialize | null>;
  resumePersistentRun: (
    sessionId?: string,
    steerNote?: string | null,
  ) => Promise<PersistentRunView_Serialize | null>;
  steerPersistentRun: (
    message: string,
    sessionId?: string,
  ) => Promise<PersistentRunView_Serialize | null>;
  cancelPersistentRun: (sessionId?: string) => Promise<PersistentRunView_Serialize | null>;
  applyPersistentRun: (sessionId?: string) => Promise<ApplyPersistentOutcome_Serialize | null>;
  discardPersistentRun: (sessionId?: string) => Promise<void>;
  openSwarm: (initialPrompt?: string) => void;
  closeSwarm: () => void;
  loadSwarmDefaults: (projectId?: string | null) => Promise<SwarmDefaultsConfig_Serialize | null>;
  saveSwarmDefaults: (
    config: SwarmDefaultsConfig_Deserialize,
    projectId?: string | null,
  ) => Promise<SwarmDefaultsConfig_Serialize | null>;
  loadSwarmRunForSession: (sessionId: string) => Promise<SwarmRunView_Serialize | null>;
  launchQuickSwarm: (prompt: string) => Promise<SwarmRunView_Serialize | null>;
  runSwarm: (input: {
    prompt: string;
    isolation: IsolationLevel;
    coordinator: ArenaContenderSpec_Deserialize;
    workerModel?: ArenaContenderSpec_Deserialize | null;
    maxWorkers?: number | null;
    verifyCommand?: string | null;
    saveAsDefaults?: boolean;
    targetSessionId?: string;
  }) => Promise<SwarmRunView_Serialize | null>;
  cancelSwarmRun: (sessionId?: string) => Promise<SwarmRunView_Serialize | null>;
  cancelSwarmWorker: (
    workerId: string,
    sessionId?: string,
  ) => Promise<SwarmRunView_Serialize | null>;
  sendSwarmMessage: (
    targetHandle: string,
    body: string,
    sessionId?: string,
  ) => Promise<SwarmRunView_Serialize | null>;
  applySwarmRun: (sessionId?: string) => Promise<ApplySwarmOutcome_Serialize | null>;
  discardSwarmRun: (sessionId?: string) => Promise<void>;
  handleModeProgressEvent: (event: ModeProgressEvent_Deserialize) => void;
  clearSessionLiveState: (sessionId: string, options?: ClearSessionLiveStateOptions) => void;
  reset: () => void;
}

export type AppStore = AppState & AppActions;
export type AppStoreHook = UseBoundStore<StoreApi<AppStore>>;

export const MAX_CACHED_TRANSCRIPTS = 15;

function omitKey<T>(record: Record<string, T>, key: string): Record<string, T> {
  if (!(key in record)) {
    return record;
  }
  const next = { ...record };
  delete next[key];
  return next;
}

export function evictSessionData(state: AppState, sessionId: string): Partial<AppState> {
  const nextLruOrder = state.transcriptLruOrder.includes(sessionId)
    ? state.transcriptLruOrder.filter((id) => id !== sessionId)
    : state.transcriptLruOrder;

  return {
    transcriptsBySession: omitKey(state.transcriptsBySession, sessionId),
    transcriptLruOrder: nextLruOrder,
    turnMetaBySession: omitKey(state.turnMetaBySession, sessionId),
    checkpointsBySession: omitKey(state.checkpointsBySession, sessionId),
    plansBySession: omitKey(state.plansBySession, sessionId),
    todosBySession: omitKey(state.todosBySession, sessionId),
    subagentsBySession: omitKey(state.subagentsBySession, sessionId),
    activeBrowserUrlBySession: omitKey(state.activeBrowserUrlBySession, sessionId),
    worktreeStatusBySession: omitKey(state.worktreeStatusBySession, sessionId),
    compactingBySession: omitKey(state.compactingBySession, sessionId),
    pendingInterruptBySession: omitKey(state.pendingInterruptBySession, sessionId),
    streamErrorBySession: omitKey(state.streamErrorBySession, sessionId),
    arenaGraftStatusBySession: omitKey(state.arenaGraftStatusBySession, sessionId),
    arenaRunsBySession: omitKey(state.arenaRunsBySession, sessionId),
    arenaAppliedNoticeBySession: omitKey(state.arenaAppliedNoticeBySession, sessionId),
    arenaPanelDismissedBySession: omitKey(state.arenaPanelDismissedBySession, sessionId),
    persistentRunsBySession: omitKey(state.persistentRunsBySession, sessionId),
    persistentAppliedNoticeBySession: omitKey(state.persistentAppliedNoticeBySession, sessionId),
    swarmRunsBySession: omitKey(state.swarmRunsBySession, sessionId),
    swarmAppliedNoticeBySession: omitKey(state.swarmAppliedNoticeBySession, sessionId),
  };
}

function buildSessionsById(
  sessionsByProject: Record<string, SessionSummary[]>,
): Record<string, SessionSummary> {
  const byId: Record<string, SessionSummary> = {};
  for (const list of Object.values(sessionsByProject)) {
    for (const session of list) {
      byId[session.id] = session;
    }
  }
  return byId;
}

function setFlagInRecord(
  prev: Record<string, boolean>,
  key: string,
  active: boolean,
): Record<string, boolean> {
  const current = Boolean(prev[key]);
  if (current === active) {
    return prev;
  }
  if (active) {
    return { ...prev, [key]: true };
  }
  const next = { ...prev };
  delete next[key];
  return next;
}

function booleanRecordsEqual(
  a: Readonly<Record<string, boolean>>,
  b: Readonly<Record<string, boolean>>,
): boolean {
  const keysA = Object.keys(a);
  const keysB = Object.keys(b);
  if (keysA.length !== keysB.length) {
    return false;
  }
  for (const key of keysA) {
    if (a[key] !== b[key]) {
      return false;
    }
  }
  return true;
}

function isPersistentStatusActive(status: PersistentRunView_Serialize["status"]): boolean {
  return (
    status === "planning" ||
    status === "working" ||
    status === "verifying" ||
    status === "auditing" ||
    status === "resting"
  );
}

function isSwarmStatusActive(status: SwarmRunView_Serialize["status"]): boolean {
  return (
    status === "planning" ||
    status === "running" ||
    status === "integrating" ||
    status === "verifying"
  );
}

const SWARM_PROGRESS_COALESCE_MS = 300;
const SWARM_TERMINAL_PHASES = new Set<string>([
  "ready",
  "applied",
  "discarded",
  "failed",
  "cancelled",
]);

interface SwarmProgressCoalesceEntry {
  timer: ReturnType<typeof globalThis.setTimeout> | null;
  runInFlight: boolean;
  sessionsInFlight: boolean;
  pendingRun: boolean;
  pendingRunImmediate: boolean;
  pendingSessionsProjectId: string | null;
  pendingSessionsImmediate: boolean;
  lastRunId: string | null;
  lastPhase: string | null;
  disposed: boolean;
}

function syncPendingInterruptIds(
  prev: Record<string, boolean>,
  pendingBySession: Record<string, InterruptRequest_Deserialize | null>,
): Record<string, boolean> {
  const next: Record<string, boolean> = {};
  for (const [id, request] of Object.entries(pendingBySession)) {
    if (request !== null) {
      next[id] = true;
    }
  }
  return booleanRecordsEqual(prev, next) ? prev : next;
}

function syncModeRunningIds(
  prev: ActiveModeRunningIds,
  arenaRunningSessionId: string | null,
  persistentRunsBySession: Record<string, PersistentRunView_Serialize>,
  swarmRunsBySession: Record<string, SwarmRunView_Serialize>,
): ActiveModeRunningIds {
  const nextArena: Record<string, boolean> = arenaRunningSessionId
    ? { [arenaRunningSessionId]: true }
    : {};
  const nextPersistent: Record<string, boolean> = {};
  for (const [id, run] of Object.entries(persistentRunsBySession)) {
    if (isPersistentStatusActive(run.status)) {
      nextPersistent[id] = true;
    }
  }
  const nextSwarm: Record<string, boolean> = {};
  for (const [id, run] of Object.entries(swarmRunsBySession)) {
    if (isSwarmStatusActive(run.status)) {
      nextSwarm[id] = true;
    }
  }
  const arenaSame = booleanRecordsEqual(prev.arena, nextArena);
  const persistentSame = booleanRecordsEqual(prev.persistent, nextPersistent);
  const swarmSame = booleanRecordsEqual(prev.swarm, nextSwarm);
  if (arenaSame && persistentSame && swarmSame) {
    return prev;
  }
  return {
    arena: arenaSame ? prev.arena : nextArena,
    persistent: persistentSame ? prev.persistent : nextPersistent,
    swarm: swarmSame ? prev.swarm : nextSwarm,
  };
}

function enrichDerivedAppStatePatch(
  state: AppStore,
  patch: AppStore | Partial<AppStore>,
): AppStore | Partial<AppStore> {
  if (!patch || patch === state) {
    return patch;
  }
  let extra: Partial<AppState> | null = null;
  if (
    "sessionsByProject" in patch &&
    patch.sessionsByProject !== undefined &&
    !("sessionsById" in patch)
  ) {
    extra = { sessionsById: buildSessionsById(patch.sessionsByProject) };
  }
  if (
    "pendingInterruptBySession" in patch &&
    patch.pendingInterruptBySession !== undefined &&
    !("activePendingInterruptSessionIds" in patch)
  ) {
    const nextInterruptIds = syncPendingInterruptIds(
      state.activePendingInterruptSessionIds,
      patch.pendingInterruptBySession,
    );
    if (nextInterruptIds !== state.activePendingInterruptSessionIds) {
      extra = { ...(extra ?? {}), activePendingInterruptSessionIds: nextInterruptIds };
    }
  }
  if (
    ("arenaRunningSessionId" in patch ||
      "persistentRunsBySession" in patch ||
      "swarmRunsBySession" in patch) &&
    !("activeModeRunningIds" in patch)
  ) {
    const nextArenaId =
      "arenaRunningSessionId" in patch
        ? (patch.arenaRunningSessionId ?? null)
        : state.arenaRunningSessionId;
    const nextPersistent =
      "persistentRunsBySession" in patch && patch.persistentRunsBySession !== undefined
        ? patch.persistentRunsBySession
        : state.persistentRunsBySession;
    const nextSwarm =
      "swarmRunsBySession" in patch && patch.swarmRunsBySession !== undefined
        ? patch.swarmRunsBySession
        : state.swarmRunsBySession;
    const nextModeIds = syncModeRunningIds(
      state.activeModeRunningIds,
      nextArenaId,
      nextPersistent,
      nextSwarm,
    );
    if (nextModeIds !== state.activeModeRunningIds) {
      extra = { ...(extra ?? {}), activeModeRunningIds: nextModeIds };
    }
  }
  return extra ? { ...patch, ...extra } : patch;
}

function createInitialAppState(runtime: RuntimeMode): AppState {
  return {
    runtime,
    appInfo: null,
    projects: [],
    activeProjectId: GENERAL_PROJECT_ID,
    includeArchived: false,
    sessionsByProject: {},
    sessionsById: {},
    activeSessionId: null,
    searchQuery: "",
    searchAllProjects: false,
    searchHits: [],
    isSearching: false,
    sidebarOpen: true,
    settingsOpen: false,
    activeSettingsSection: "projects",
    newProjectModalOpen: false,
    newAgentModalOpen: false,
    splitSessionId: null,
    worktreeStatusBySession: {},
    loading: false,
    error: null,
    providerStatuses: [],
    providersLoading: false,
    subscriptionsOverview: null,
    subscriptionsLoading: false,
    acpStatus: null,
    acpLoading: false,
    lspStatus: null,
    lspLoading: false,
    browserStatus: null,
    browserLoading: false,
    activeBrowserUrlBySession: {},
    credentialAccounts: null,
    credentialAccountsLoading: false,
    localDiscoveries: [],
    localLoading: false,
    transcriptsBySession: {},
    transcriptLruOrder: [],
    activeStreamingSessionIds: {},
    activePendingInterruptSessionIds: {},
    activeModeRunningIds: { arena: {}, persistent: {}, swarm: {} },
    streamErrorBySession: {},
    turnMetaBySession: {},
    compactingBySession: {},
    selectedModel: null,
    selectedEffort: "medium",
    selectedContextWindow: null,
    selectedSpeedMode: "standard",
    modelPrefsByKey: {},
    catalogModels: [],
    modelVisibility: {},
    catalogLoading: false,
    pendingInterruptBySession: {},
    checkpointsBySession: {},
    globalPermissionPolicy: { ...DEFAULT_PERMISSION_POLICY },
    projectPermissionPolicyByProject: {},
    permissionPolicyLoading: false,
    planMode: false,
    plansBySession: {},
    todosBySession: {},
    subagentsBySession: {},
    pendingReviews: [],
    reviewInboxLoading: false,
    memoryContents: null,
    archivistConfig: null,
    memoryAutoWrites: [],
    activeSkills: [],
    plugins: [],
    pluginsLoading: false,
    mcpServers: [],
    mcpLoading: false,
    schedules: [],
    schedulesLoading: false,
    scheduleRunsById: {},
    projectHooks: [],
    hooksLoading: false,
    diagnosticsReport: null,
    diagnosticsLoading: false,
    lastGcReport: null,
    lastScrubReport: null,
    trajectoryConfig: null,
    trajectoryStats: null,
    policyTier: "frontier",
    policyOverview: null,
    evolveModalOpen: false,
    desktopPreferences: null,
    updateCheckResult: null,
    updateProgress: null,
    updateInstalling: false,
    updateInstalledVersion: null,
    updateDismissedVersion: null,
    updateInstallError: null,
    webSearchConfig: null,
    subagentRoleRoutes: null,
    commandPaletteOpen: false,
    commandPaletteCategory: "all",
    checkpointsOpen: false,
    composerDraftRequest: null,
    navHistory: [],
    navIndex: -1,
    reflexes: [],
    reflexesLoading: false,
    reflexesOpen: false,
    reflexCompileDraft: null,
    reflexRunsById: {},
    liveReflexRun: null,
    arenaOpen: false,
    arenaInitialPrompt: "",
    executionModes: [],
    arenaDefaults: null,
    arenaRunning: false,
    arenaRunningSessionId: null,
    arenaCancellingSessionId: null,
    arenaGrafting: false,
    arenaGraftStatus: null,
    arenaGraftStatusBySession: {},
    arenaApplying: false,
    arenaRun: null,
    arenaRunsBySession: {},
    arenaAppliedNotice: null,
    arenaAppliedNoticeBySession: {},
    arenaPanelDismissedBySession: {},
    persistentOpen: false,
    persistentInitialGoal: "",
    persistentDefaults: null,
    persistentRunsBySession: {},
    persistentApplying: false,
    persistentAppliedNoticeBySession: {},
    swarmOpen: false,
    swarmInitialPrompt: "",
    swarmDefaults: null,
    swarmRunsBySession: {},
    swarmApplying: false,
    swarmAppliedNoticeBySession: {},
  };
}

function resolveFallbackProjectId(projects: readonly Project[], preferredId: string): string {
  if (projects.some((project) => project.id === preferredId)) {
    return preferredId;
  }
  if (projects.some((project) => project.id === GENERAL_PROJECT_ID)) {
    return GENERAL_PROJECT_ID;
  }
  return projects[0]?.id ?? GENERAL_PROJECT_ID;
}

export function createAppStore(
  client: DesktopClient,
  liveStreamStore: LiveStreamStoreHook = createLiveStreamStore(),
): AppStoreHook {
  let searchSeq = 0;
  let globalPolicySeq = 0;
  let desktopPrefsSeq = 0;
  const projectPolicySeq = new Map<string, number>();

  const nextPolicySeq = (pid: string | null): number => {
    if (pid) {
      const next = (projectPolicySeq.get(pid) ?? 0) + 1;
      projectPolicySeq.set(pid, next);
      return next;
    }
    globalPolicySeq += 1;
    return globalPolicySeq;
  };

  const isPolicySeqCurrent = (pid: string | null, seq: number): boolean =>
    pid ? (projectPolicySeq.get(pid) ?? 0) === seq : globalPolicySeq === seq;
  const foregroundCompletedAt = new Map<string, number>();
  const foregroundActiveSessions = new Set<string>();
  const backgroundStreamBuffers = new Map<string, ReturnType<typeof createStreamBuffer>>();
  const swarmProgressCoalescers = new Map<string, SwarmProgressCoalesceEntry>();
  const checkedNoPersistentSessions = new Set<string>();
  const checkedNoSwarmSessions = new Set<string>();
  const inFlightCheckpoints = new Map<string, Promise<CheckpointRecord[]>>();

  const store = create<AppStore>()((rawSet, get) => {
    const set: typeof rawSet = (partial, replace) => {
      if (replace) {
        rawSet(partial as never, true);
        return;
      }
      rawSet((state) => {
        const patch = typeof partial === "function" ? partial(state) : partial;
        return enrichDerivedAppStatePatch(state, patch);
      });
    };

    const getOrCreateBackgroundStreamBuffer = (sessionId: string) => {
      const existing = backgroundStreamBuffers.get(sessionId);
      if (existing) {
        return existing;
      }
      const created = createStreamBuffer(({ text: textChunk, reasoning: reasoningChunk }) => {
        liveStreamStore.getState().appendStreamChunk(sessionId, textChunk, reasoningChunk);
      });
      backgroundStreamBuffers.set(sessionId, created);
      return created;
    };

    const disposeBackgroundStreamBuffer = (sessionId: string) => {
      const buffer = backgroundStreamBuffers.get(sessionId);
      if (!buffer) return;
      buffer.flush();
      buffer.dispose();
      backgroundStreamBuffers.delete(sessionId);
    };

    const clearSwarmProgressCoalescer = (sessionId: string) => {
      const entry = swarmProgressCoalescers.get(sessionId);
      if (!entry) return;
      entry.disposed = true;
      if (entry.timer !== null) {
        globalThis.clearTimeout(entry.timer);
        entry.timer = null;
      }
      swarmProgressCoalescers.delete(sessionId);
    };

    const clearAllSwarmProgressCoalescers = () => {
      for (const entry of swarmProgressCoalescers.values()) {
        entry.disposed = true;
        if (entry.timer !== null) {
          globalThis.clearTimeout(entry.timer);
          entry.timer = null;
        }
      }
      swarmProgressCoalescers.clear();
    };

    const cleanupSessionSideEffects = (sessionId: string) => {
      disposeBackgroundStreamBuffer(sessionId);
      foregroundCompletedAt.delete(sessionId);
      clearSwarmProgressCoalescer(sessionId);
      checkedNoPersistentSessions.delete(sessionId);
      checkedNoSwarmSessions.delete(sessionId);
      inFlightCheckpoints.delete(sessionId);
      liveStreamStore.getState().clearSessionLiveState(sessionId, { removeEntry: true });
    };

    const isSessionProtectedFromEviction = (
      state: AppState,
      sessionId: string,
      activeId: string | null,
      splitId: string | null,
    ): boolean => {
      if (sessionId === activeId || sessionId === splitId) {
        return true;
      }
      if (foregroundActiveSessions.has(sessionId)) {
        return true;
      }
      if (
        state.activeStreamingSessionIds[sessionId] ||
        state.activePendingInterruptSessionIds[sessionId] ||
        state.compactingBySession[sessionId] ||
        state.arenaRunningSessionId === sessionId ||
        state.activeModeRunningIds.arena[sessionId] ||
        state.activeModeRunningIds.persistent[sessionId] ||
        state.activeModeRunningIds.swarm[sessionId]
      ) {
        return true;
      }
      return false;
    };

    const applyTranscriptLru = (
      state: AppState,
      sessionId: string,
      transcript?: SessionTranscriptView_Serialize,
      options?: { activeSessionId?: string | null; splitSessionId?: string | null },
    ): { patch: Partial<AppState>; evictedIds: string[] } => {
      const nextTranscripts =
        transcript !== undefined
          ? { ...state.transcriptsBySession, [sessionId]: transcript }
          : state.transcriptsBySession;

      const presentIds = new Set(Object.keys(nextTranscripts));
      const baseOrder: string[] = [];
      for (const id of state.transcriptLruOrder) {
        if (id !== sessionId && presentIds.has(id)) {
          baseOrder.push(id);
        }
      }
      for (const id of presentIds) {
        if (id !== sessionId && !baseOrder.includes(id)) {
          baseOrder.push(id);
        }
      }
      if (presentIds.has(sessionId)) {
        baseOrder.push(sessionId);
      }

      let working: AppState = {
        ...state,
        transcriptsBySession: nextTranscripts,
        transcriptLruOrder: baseOrder,
      };
      const patch: Partial<AppState> = {
        transcriptsBySession: nextTranscripts,
        transcriptLruOrder: baseOrder,
      };

      const activeId =
        options?.activeSessionId !== undefined ? options.activeSessionId : state.activeSessionId;
      const splitId =
        options?.splitSessionId !== undefined ? options.splitSessionId : state.splitSessionId;

      const evictedIds: string[] = [];
      let cachedCount = presentIds.size;

      while (cachedCount > MAX_CACHED_TRANSCRIPTS) {
        const victimId = working.transcriptLruOrder.find(
          (candidate) =>
            candidate !== sessionId &&
            !isSessionProtectedFromEviction(working, candidate, activeId, splitId),
        );
        if (!victimId) {
          break;
        }
        const evictedPatch = evictSessionData(working, victimId);
        working = { ...working, ...evictedPatch };
        Object.assign(patch, evictedPatch);
        evictedIds.push(victimId);
        cachedCount -= 1;
      }

      return { patch, evictedIds };
    };

    const touchTranscriptLru = (
      sessionId: string,
      options?: { activeSessionId?: string | null; splitSessionId?: string | null },
    ) => {
      const evicted: string[] = [];
      set((state) => {
        if (!(sessionId in state.transcriptsBySession)) {
          return {};
        }
        const { patch, evictedIds } = applyTranscriptLru(state, sessionId, undefined, options);
        evicted.push(...evictedIds);
        return patch;
      });
      for (const id of evicted) {
        cleanupSessionSideEffects(id);
      }
    };

    const cleanupTerminalSwarmCoalescerIfIdle = (
      sessionId: string,
      entry: SwarmProgressCoalesceEntry,
    ) => {
      if (
        entry.disposed ||
        entry.runInFlight ||
        entry.sessionsInFlight ||
        entry.pendingRun ||
        entry.pendingSessionsProjectId !== null ||
        entry.timer !== null
      ) {
        return;
      }
      if (
        entry.lastPhase !== null &&
        SWARM_TERMINAL_PHASES.has(entry.lastPhase) &&
        swarmProgressCoalescers.get(sessionId) === entry
      ) {
        swarmProgressCoalescers.delete(sessionId);
      }
    };

    const ensureSwarmTrailingTimer = (sessionId: string, entry: SwarmProgressCoalesceEntry) => {
      if (entry.disposed || entry.timer !== null) return;
      entry.timer = globalThis.setTimeout(() => {
        entry.timer = null;
        if (entry.disposed) return;
        flushSwarmProgressSync(sessionId, entry);
      }, SWARM_PROGRESS_COALESCE_MS);
    };

    const startSwarmRunFetch = (sessionId: string, entry: SwarmProgressCoalesceEntry) => {
      if (entry.disposed || entry.runInFlight || !entry.pendingRun) return;
      entry.pendingRun = false;
      entry.pendingRunImmediate = false;
      entry.runInFlight = true;
      void get()
        .loadSwarmRunForSession(sessionId)
        .finally(() => {
          entry.runInFlight = false;
          if (entry.disposed) return;
          if (entry.pendingRun && entry.pendingRunImmediate) {
            startSwarmRunFetch(sessionId, entry);
          } else if (entry.pendingRun && entry.timer === null) {
            ensureSwarmTrailingTimer(sessionId, entry);
          }
          cleanupTerminalSwarmCoalescerIfIdle(sessionId, entry);
        });
    };

    const startSwarmSessionsFetch = (sessionId: string, entry: SwarmProgressCoalesceEntry) => {
      if (entry.disposed || entry.sessionsInFlight || entry.pendingSessionsProjectId === null) {
        return;
      }
      const pid = entry.pendingSessionsProjectId;
      entry.pendingSessionsProjectId = null;
      entry.pendingSessionsImmediate = false;
      entry.sessionsInFlight = true;
      void client
        .listSessions(pid)
        .then((list) => {
          if (entry.disposed) return;
          set((prev) => ({
            sessionsByProject: {
              ...prev.sessionsByProject,
              [pid]: list,
            },
          }));
        })
        .catch(() => {})
        .finally(() => {
          entry.sessionsInFlight = false;
          if (entry.disposed) return;
          if (entry.pendingSessionsProjectId !== null && entry.pendingSessionsImmediate) {
            startSwarmSessionsFetch(sessionId, entry);
          } else if (entry.pendingSessionsProjectId !== null && entry.timer === null) {
            ensureSwarmTrailingTimer(sessionId, entry);
          }
          cleanupTerminalSwarmCoalescerIfIdle(sessionId, entry);
        });
    };

    const flushSwarmProgressSync = (sessionId: string, entry: SwarmProgressCoalesceEntry) => {
      if (entry.disposed) return;
      if (entry.timer !== null) {
        globalThis.clearTimeout(entry.timer);
        entry.timer = null;
      }
      if (entry.pendingRun) {
        if (entry.runInFlight) {
          entry.pendingRunImmediate = true;
        } else {
          startSwarmRunFetch(sessionId, entry);
        }
      }
      if (entry.pendingSessionsProjectId !== null) {
        if (entry.sessionsInFlight) {
          entry.pendingSessionsImmediate = true;
        } else {
          startSwarmSessionsFetch(sessionId, entry);
        }
      }
      cleanupTerminalSwarmCoalescerIfIdle(sessionId, entry);
    };

    const scheduleSwarmProgressSync = (
      sessionId: string,
      event: ModeProgressEvent_Deserialize,
      projectId: string | null,
      loadedRun: SwarmRunView_Serialize | null,
    ) => {
      const existingEntry = swarmProgressCoalescers.get(sessionId);
      const isTerminal = SWARM_TERMINAL_PHASES.has(event.phase);
      const hasLoadedRun = loadedRun !== null && loadedRun.runId === event.runId;
      const hasTrackedRun = existingEntry !== undefined && existingEntry.lastRunId === event.runId;
      const isRunNotYetLoaded = !hasLoadedRun && !hasTrackedRun;
      const prevPhase = hasTrackedRun
        ? existingEntry.lastPhase
        : hasLoadedRun
          ? loadedRun.status
          : null;
      const isPhaseTransition = prevPhase !== null && prevPhase !== event.phase;
      const isImmediate = isTerminal || isPhaseTransition || isRunNotYetLoaded;

      let entry = existingEntry;
      if (!entry) {
        entry = {
          timer: null,
          runInFlight: false,
          sessionsInFlight: false,
          pendingRun: false,
          pendingRunImmediate: false,
          pendingSessionsProjectId: null,
          pendingSessionsImmediate: false,
          lastRunId: event.runId,
          lastPhase: event.phase,
          disposed: false,
        };
        swarmProgressCoalescers.set(sessionId, entry);
      } else {
        entry.lastRunId = event.runId;
        entry.lastPhase = event.phase;
      }

      entry.pendingRun = true;
      if (projectId && (event.phase === "running" || event.phase === "ready")) {
        entry.pendingSessionsProjectId = projectId;
      }

      if (isImmediate) {
        entry.pendingRunImmediate = true;
        if (entry.pendingSessionsProjectId !== null) {
          entry.pendingSessionsImmediate = true;
        }
        flushSwarmProgressSync(sessionId, entry);
      } else {
        ensureSwarmTrailingTimer(sessionId, entry);
      }
    };

    const applyNonDeltaTurnEvent = (sessionId: string, event: TurnEvent_Deserialize) => {
      if (event.type === "usage") {
        const nextCost = {
          amountUsd: event.cost.amountUsd ?? null,
          status: event.cost.status,
          source: event.cost.source,
        };
        liveStreamStore.getState().patchSessionStream(sessionId, (current) => ({
          ...current,
          lastUsage: event.usage,
          lastCost: nextCost,
          servedProvider: event.servedProvider,
          latencyMs: event.latencyMs,
        }));
      } else if (event.type === "done") {
        const nextCost = {
          amountUsd: event.totalCost.amountUsd ?? null,
          status: event.totalCost.status,
          source: event.totalCost.source,
        };
        liveStreamStore.getState().patchSessionStream(sessionId, (current) => ({
          ...current,
          lastUsage: event.totalUsage,
          lastCost: nextCost,
          doneReason: event.reason,
        }));
      } else if (event.type === "warning") {
        liveStreamStore.getState().patchSessionStream(sessionId, (current) => ({
          ...current,
          warnings: [...current.warnings, event.message],
        }));
      } else if (event.type === "error") {
        liveStreamStore.getState().patchSessionStream(sessionId, (current) => ({
          ...current,
          errorMessage: event.message,
        }));
        set((state) => ({
          streamErrorBySession: {
            ...state.streamErrorBySession,
            [sessionId]: event.message,
          },
        }));
      } else if (event.type === "interrupt-requested") {
        set((state) => ({
          pendingInterruptBySession: {
            ...state.pendingInterruptBySession,
            [sessionId]: event.request,
          },
        }));
      } else if (event.type === "interrupt-resolved") {
        set((state) => {
          const current = state.pendingInterruptBySession[sessionId];
          if (current && current.interruptId !== event.interruptId) {
            return {};
          }
          return {
            pendingInterruptBySession: {
              ...state.pendingInterruptBySession,
              [sessionId]: null,
            },
          };
        });
      } else if (event.type === "tool-call") {
        liveStreamStore.getState().updateSessionToolEvents(sessionId, (existing) => {
          const nextItem: ToolActivityItem = {
            callId: event.callId,
            name: event.name,
            argumentsJson: event.argumentsJson,
            status: "running",
            outputPreview: null,
            outputContent: null,
            diff: null,
            denialKind: null,
            denialReason: null,
          };
          const idx = existing.findIndex((item) => item.callId === event.callId);
          return idx >= 0
            ? existing.map((item, i) => (i === idx ? nextItem : item))
            : [...existing, nextItem];
        });
      } else if (event.type === "tool-result") {
        const { summary, diff } = extractFileDiffFromPreview(event.outputPreview);
        liveStreamStore.getState().updateSessionToolEvents(sessionId, (existing) => {
          const idx = existing.findIndex((item) => item.callId === event.callId);
          const nextStatus: ToolActivityItem["status"] = event.isError ? "error" : "ok";
          return idx >= 0
            ? existing.map((item, i) =>
                i === idx
                  ? {
                      ...item,
                      status: nextStatus,
                      outputPreview: summary,
                      diff: diff ?? item.diff,
                    }
                  : item,
              )
            : [
                ...existing,
                {
                  callId: event.callId,
                  name: event.name,
                  argumentsJson: "{}",
                  status: nextStatus,
                  outputPreview: summary,
                  outputContent: null,
                  diff,
                  denialKind: null,
                  denialReason: null,
                },
              ];
        });
      } else if (event.type === "permission-denied") {
        liveStreamStore.getState().updateSessionToolEvents(sessionId, (existing) => {
          const idx = existing.findIndex((item) => item.callId === event.callId);
          return idx >= 0
            ? existing.map((item, i) =>
                i === idx
                  ? {
                      ...item,
                      status: "denied" as const,
                      denialKind: event.kind,
                      denialReason: event.reason,
                      outputPreview: event.reason,
                    }
                  : item,
              )
            : [
                ...existing,
                {
                  callId: event.callId,
                  name: event.name,
                  argumentsJson: "{}",
                  status: "denied" as const,
                  outputPreview: event.reason,
                  outputContent: null,
                  diff: null,
                  denialKind: event.kind,
                  denialReason: event.reason,
                },
              ];
        });
      } else if (event.type === "plan-artifact") {
        const plan: PlanRecord_Serialize = {
          ...event.plan,
          feedback: event.plan.feedback ?? null,
        };
        set((state) => {
          const existing = state.plansBySession[sessionId] ?? [];
          const idx = existing.findIndex((item) => item.id === plan.id);
          const nextPlans =
            idx >= 0 ? existing.map((item, i) => (i === idx ? plan : item)) : [...existing, plan];
          return {
            plansBySession: {
              ...state.plansBySession,
              [sessionId]: nextPlans,
            },
          };
        });
      } else if (event.type === "todo-updated") {
        set((state) => ({
          todosBySession: {
            ...state.todosBySession,
            [sessionId]: event.items,
          },
        }));
      } else if (event.type === "subagent-event") {
        const subagentItem: SubagentActivityItem = {
          subagentId: event.subagentId,
          role: event.role,
          status: event.status,
          summary: event.summary,
          usage: event.usage,
          cost: {
            amountUsd: event.cost.amountUsd ?? null,
            status: event.cost.status,
            source: event.cost.source,
          },
        };
        set((state) => {
          const existing = state.subagentsBySession[sessionId] ?? [];
          const idx = existing.findIndex((item) => item.subagentId === subagentItem.subagentId);
          const nextList =
            idx >= 0
              ? existing.map((item, i) => (i === idx ? subagentItem : item))
              : [...existing, subagentItem];
          return {
            subagentsBySession: {
              ...state.subagentsBySession,
              [sessionId]: nextList,
            },
          };
        });
      } else if (event.type === "compacted") {
        set((state) => {
          const existing = state.transcriptsBySession[sessionId];
          if (!existing) {
            return {};
          }
          return {
            transcriptsBySession: {
              ...state.transcriptsBySession,
              [sessionId]: {
                ...existing,
                compactWindowStart: event.windowStart,
                estimatedWindowTokens: event.tokensAfter,
              },
            },
          };
        });
      }
    };
    const runSearch = async (query: string, projectId: string | null) => {
      const trimmed = query.trim();
      searchSeq += 1;
      const currentSeq = searchSeq;

      if (trimmed.length === 0) {
        set({ searchHits: [], isSearching: false });
        return;
      }

      set({ isSearching: true });
      try {
        const hits = await client.searchMessages(projectId, trimmed, 50);
        if (currentSeq === searchSeq) {
          set({ searchHits: hits, isSearching: false });
        }
      } catch (err) {
        if (currentSeq === searchSeq) {
          set({ searchHits: [], isSearching: false, error: formatError(err) });
        }
      }
    };

    const reconcileSelectedModel = () => {
      const state = get();
      const available = getAvailableCatalogModels(
        state.catalogModels,
        state.providerStatuses,
        state.subscriptionsOverview,
        state.credentialAccounts,
        state.localDiscoveries,
      );
      const visible = getVisibleCatalogModels(available, state.modelVisibility);
      const activeSessions = state.sessionsByProject[state.activeProjectId] ?? [];
      const activeSession =
        activeSessions.find((session) => session.id === state.activeSessionId) ?? null;
      const nextModel = resolveSelectedModelForSession(visible, state.selectedModel, activeSession);
      const executionState = resolveModelExecutionState(
        nextModel,
        state.modelPrefsByKey,
        state.selectedEffort,
      );
      set({
        selectedModel: nextModel,
        ...executionState,
      });
    };

    const upsertSessionInList = (session: SessionSummary_Serialize) => {
      set((state) => {
        const list = state.sessionsByProject[session.projectId] ?? [];
        const exists = list.some((s) => s.id === session.id);
        const nextList = exists
          ? list
              .map((s) => (s.id === session.id ? session : s))
              .sort((a, b) => b.updatedAtMs - a.updatedAtMs)
          : [session, ...list];
        return {
          sessionsByProject: {
            ...state.sessionsByProject,
            [session.projectId]: nextList,
          },
        };
      });
    };

    const recordNavEntry = (projectId: string, sessionId: string | null) => {
      set((state) => {
        const current = state.navIndex >= 0 ? state.navHistory[state.navIndex] : undefined;
        if (current && current.projectId === projectId && current.sessionId === sessionId) {
          return state;
        }
        const trimmed = state.navIndex >= 0 ? state.navHistory.slice(0, state.navIndex + 1) : [];
        const next = [...trimmed, { projectId, sessionId }].slice(-50);
        return { navHistory: next, navIndex: next.length - 1 };
      });
    };

    const reconcileCachedSessionModel = (session: SessionSummary) => {
      const state = get();
      const available = getAvailableCatalogModels(
        state.catalogModels,
        state.providerStatuses,
        state.subscriptionsOverview,
        state.credentialAccounts,
        state.localDiscoveries,
      );
      const visible = getVisibleCatalogModels(available, state.modelVisibility);
      const resolved = resolveSelectedModelForSession(visible, state.selectedModel, session);
      const effortFromSession = (session.reasoningEffort ?? null) as ReasoningEffort | null;
      const executionState = resolveModelExecutionState(
        resolved,
        state.modelPrefsByKey,
        state.selectedEffort,
        effortFromSession,
      );
      set({
        selectedModel: resolved,
        ...executionState,
      });
    };

    const isTranscriptFresh = (state: AppState, sessionId: string): boolean => {
      const cached = state.transcriptsBySession[sessionId];
      const summary = state.sessionsById[sessionId];
      return (
        cached !== undefined &&
        summary !== undefined &&
        cached.session.updatedAtMs === summary.updatedAtMs &&
        summary.agentState !== "working" &&
        !state.activeStreamingSessionIds[sessionId]
      );
    };

    const shouldLoadPersistentForSession = (
      state: AppState,
      sessionId: string,
      transcriptFresh: boolean,
    ): boolean => {
      if (checkedNoPersistentSessions.has(sessionId)) {
        return false;
      }
      if (sessionId in state.persistentRunsBySession) {
        return Boolean(state.activeModeRunningIds.persistent[sessionId]) || !transcriptFresh;
      }
      const summary = state.sessionsById[sessionId];
      return Boolean(
        summary?.title.startsWith("Persistent · ") ||
          state.activeModeRunningIds.persistent[sessionId],
      );
    };

    const shouldLoadSwarmForSession = (
      state: AppState,
      sessionId: string,
      transcriptFresh: boolean,
    ): boolean => {
      if (checkedNoSwarmSessions.has(sessionId)) {
        return false;
      }
      if (sessionId in state.swarmRunsBySession) {
        return Boolean(state.activeModeRunningIds.swarm[sessionId]) || !transcriptFresh;
      }
      const summary = state.sessionsById[sessionId];
      return Boolean(
        summary?.title.startsWith("Swarm · ") || state.activeModeRunningIds.swarm[sessionId],
      );
    };

    const activateSession = async (
      targetProjectId: string,
      sessionId: string | null,
      navUpdate: "record" | number,
    ) => {
      const switchingProject = targetProjectId !== get().activeProjectId;
      const navPatch = typeof navUpdate === "number" ? { navIndex: navUpdate } : {};
      set({
        ...navPatch,
        activeProjectId: targetProjectId,
        activeSessionId: sessionId,
        checkpointsOpen: false,
        error: null,
      });
      if (navUpdate === "record") {
        recordNavEntry(targetProjectId, sessionId);
      }

      try {
        if (switchingProject && !(targetProjectId in get().sessionsByProject)) {
          const sessions = await client.listSessions(targetProjectId);
          set((state) => ({
            sessionsByProject: {
              ...state.sessionsByProject,
              [targetProjectId]: sessions,
            },
          }));
        }

        if (sessionId) {
          touchTranscriptLru(sessionId, { activeSessionId: sessionId });
          const state = get();
          const transcriptFresh = isTranscriptFresh(state, sessionId);
          const tasks: Promise<unknown>[] = [];

          if (!transcriptFresh) {
            tasks.push(get().loadTranscript(sessionId));
          } else {
            const cached = state.transcriptsBySession[sessionId];
            if (cached) {
              reconcileCachedSessionModel(cached.session);
            }
          }

          if (shouldLoadPersistentForSession(state, sessionId, transcriptFresh)) {
            tasks.push(get().loadPersistentRunForSession(sessionId));
          }
          if (shouldLoadSwarmForSession(state, sessionId, transcriptFresh)) {
            tasks.push(get().loadSwarmRunForSession(sessionId));
          }

          if (tasks.length > 0) {
            await Promise.all(tasks);
          }
        }
      } catch (err) {
        set({ error: formatError(err) });
      }
    };

    const loadSessionsForProject = async (
      projectId: string,
      preferredSessionId?: string | null,
    ) => {
      const sessions = await client.listSessions(projectId);
      let nextActiveId: string | null = null;
      set((state) => {
        nextActiveId =
          preferredSessionId !== undefined
            ? preferredSessionId
            : sessions.some((session) => session.id === state.activeSessionId)
              ? state.activeSessionId
              : (sessions[0]?.id ?? null);
        return {
          sessionsByProject: {
            ...state.sessionsByProject,
            [projectId]: sessions,
          },
          activeSessionId: nextActiveId,
        };
      });
      if (nextActiveId) {
        touchTranscriptLru(nextActiveId, { activeSessionId: nextActiveId });
        const state = get();
        if (isTranscriptFresh(state, nextActiveId)) {
          const cached = state.transcriptsBySession[nextActiveId];
          if (cached) {
            reconcileCachedSessionModel(cached.session);
          }
        } else {
          await get().loadTranscript(nextActiveId);
        }
      }
    };

    const syncCatalogAndSelection = async (refreshRemote = false) => {
      const catalogModels = await client.listCatalogModels(refreshRemote);
      set({ catalogModels });
      reconcileSelectedModel();
    };

    const syncSubscriptionsAndProviders = async () => {
      const [credentialAccounts, overview, providerStatuses] = await Promise.all([
        client.listCredentialAccounts(),
        client.listSubscriptionsOverview(),
        client.listProviderStatuses(),
      ]);
      set({ credentialAccounts, subscriptionsOverview: overview, providerStatuses });
      await syncCatalogAndSelection(false);
      return credentialAccounts;
    };

    return {
      ...createInitialAppState(client.mode),

      async bootstrap() {
        set({ loading: true, error: null });
        try {
          // Launch Stage 1 (appInfo, listProjects) and all 7 project-independent global IPCs concurrently at T=0.
          const appInfoPromise = client.appInfo();
          const projectsPromise = client.listProjects(get().includeArchived);
          const globalDataPromise = Promise.all([
            client.listProviderStatuses().catch(() => get().providerStatuses),
            client.listSubscriptionsOverview().catch(() => get().subscriptionsOverview),
            client.listCredentialAccounts().catch(() => get().credentialAccounts),
            client.listCatalogModels(false).catch(() => get().catalogModels),
            client.getModelVisibility().catch(() => get().modelVisibility),
            client.getPermissionPolicy(null).catch(() => get().globalPermissionPolicy),
            client.listPendingReviews().catch(() => get().pendingReviews),
          ]).then(
            ([
              providerStatuses,
              subscriptionsOverview,
              credentialAccounts,
              catalogModels,
              modelVisibility,
              globalPolicy,
              pendingReviews,
            ]) => {
              set({
                providerStatuses,
                subscriptionsOverview,
                credentialAccounts,
                catalogModels,
                modelVisibility,
                pendingReviews,
                globalPermissionPolicy: globalPolicy,
              });
              reconcileSelectedModel();
            },
          );

          const [appInfo, projects] = await Promise.all([appInfoPromise, projectsPromise]);
          const activeProjectId = resolveFallbackProjectId(projects, get().activeProjectId);

          // Load active project's sessions first while fetching other projects' sessions and project metadata concurrently.
          const activeSessionsPromise = client.listSessions(activeProjectId).catch(() => []);
          const projectScopedPromise = Promise.all([
            client.getPermissionPolicy(activeProjectId).catch(() => null),
            client.listActiveSkills(activeProjectId).catch(() => get().activeSkills),
          ]).then(([projectPolicy, activeSkills]) => {
            set((state) => ({
              activeSkills,
              projectPermissionPolicyByProject: projectPolicy
                ? { ...state.projectPermissionPolicyByProject, [activeProjectId]: projectPolicy }
                : state.projectPermissionPolicyByProject,
            }));
          });

          const otherProjects = projects.filter((project) => project.id !== activeProjectId);
          const otherSessionsPromise =
            otherProjects.length > 0
              ? Promise.all(
                  otherProjects.map(async (project) => {
                    const list = await client.listSessions(project.id).catch(() => []);
                    return [project.id, list] as const;
                  }),
                ).then((entries) => {
                  set((state) => {
                    const nextByProject = { ...state.sessionsByProject };
                    for (const [pid, list] of entries) {
                      nextByProject[pid] = list;
                    }
                    return { sessionsByProject: nextByProject };
                  });
                })
              : Promise.resolve();

          const activeSessions = await activeSessionsPromise;
          const nextSessionId = activeSessions.some(
            (session) => session.id === get().activeSessionId,
          )
            ? get().activeSessionId
            : (activeSessions[0]?.id ?? null);

          set((state) => ({
            appInfo,
            projects,
            activeProjectId,
            sessionsByProject: {
              ...state.sessionsByProject,
              [activeProjectId]: activeSessions,
            },
            activeSessionId: nextSessionId,
            navHistory: [{ projectId: activeProjectId, sessionId: nextSessionId }],
            navIndex: 0,
            loading: false,
          }));

          // Immediately start loading the active transcript; defer checkpoints until CheckpointPanel opens.
          const transcriptPromise = nextSessionId
            ? get().loadTranscript(nextSessionId)
            : Promise.resolve(null);

          await Promise.all([
            transcriptPromise,
            globalDataPromise,
            projectScopedPromise,
            otherSessionsPromise,
          ]);
        } catch (err) {
          set({ loading: false, error: formatError(err) });
        }
      },

      async selectProject(projectId) {
        set({ activeProjectId: projectId, error: null });
        try {
          const [, , activeSkills] = await Promise.all([
            loadSessionsForProject(projectId),
            get().loadPermissionPolicy(projectId),
            client.listActiveSkills(projectId).catch(() => []),
          ]);
          set({ activeSkills });
          recordNavEntry(projectId, get().activeSessionId);
          const { searchQuery, searchAllProjects } = get();
          if (searchQuery.trim().length > 0 && !searchAllProjects) {
            await runSearch(searchQuery, projectId);
          }
        } catch (err) {
          set({ error: formatError(err) });
        }
      },

      async createProject(input) {
        set({ error: null });
        try {
          const created = await client.createProject(input);
          const projects = await client.listProjects(get().includeArchived);
          set((state) => ({
            projects,
            activeProjectId: created.id,
            sessionsByProject: {
              ...state.sessionsByProject,
              [created.id]: [],
            },
            activeSessionId: null,
            newProjectModalOpen: false,
          }));
          const { searchQuery, searchAllProjects } = get();
          if (searchQuery.trim().length > 0 && !searchAllProjects) {
            await runSearch(searchQuery, created.id);
          }
          return created;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async updateProject(id, input) {
        set({ error: null });
        try {
          const updated = await client.updateProject(id, input);
          const projects = await client.listProjects(get().includeArchived);
          const previousActiveId = get().activeProjectId;
          const nextActiveId = resolveFallbackProjectId(projects, previousActiveId);
          set({ projects, activeProjectId: nextActiveId });
          if (nextActiveId !== previousActiveId) {
            await loadSessionsForProject(nextActiveId);
          }
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async deleteProject(id) {
        set({ error: null });
        try {
          await client.deleteProject(id);
          const projects = await client.listProjects(get().includeArchived);
          const wasActive = get().activeProjectId === id;
          const nextActiveId = resolveFallbackProjectId(
            projects,
            wasActive ? GENERAL_PROJECT_ID : get().activeProjectId,
          );
          const removedSessions = get().sessionsByProject[id] ?? [];
          for (const session of removedSessions) {
            foregroundActiveSessions.delete(session.id);
            cleanupSessionSideEffects(session.id);
          }

          set((state) => {
            const { [id]: _removed, ...remainingSessions } = state.sessionsByProject;
            let working: AppState = state;
            const evictedPatch: Partial<AppState> = {};
            for (const session of removedSessions) {
              const patch = evictSessionData(working, session.id);
              working = { ...working, ...patch };
              Object.assign(evictedPatch, patch);
            }
            const removedIds = new Set(removedSessions.map((s) => s.id));
            return {
              ...evictedPatch,
              projects,
              activeProjectId: nextActiveId,
              sessionsByProject: remainingSessions,
              splitSessionId:
                state.splitSessionId && removedIds.has(state.splitSessionId)
                  ? null
                  : state.splitSessionId,
              searchHits: state.searchHits.filter((hit) => hit.projectId !== id),
            };
          });

          if (wasActive) {
            await loadSessionsForProject(nextActiveId);
          }
          return true;
        } catch (err) {
          set({ error: formatError(err) });
          return false;
        }
      },

      async setIncludeArchived(include) {
        set({ includeArchived: include, error: null });
        try {
          const projects = await client.listProjects(include);
          const previousActiveId = get().activeProjectId;
          const nextActiveId = resolveFallbackProjectId(projects, previousActiveId);
          set({ projects, activeProjectId: nextActiveId });
          if (nextActiveId !== previousActiveId) {
            await loadSessionsForProject(nextActiveId);
          }
        } catch (err) {
          set({ error: formatError(err) });
        }
      },

      async selectSession(sessionId, projectId) {
        const targetProjectId = projectId ?? get().activeProjectId;
        await activateSession(targetProjectId, sessionId, "record");
      },

      async goBackSession() {
        const { navHistory, navIndex } = get();
        if (navIndex <= 0) {
          return;
        }
        const nextIndex = navIndex - 1;
        const target = navHistory[nextIndex];
        if (!target) {
          return;
        }
        await activateSession(target.projectId, target.sessionId, nextIndex);
      },

      async goForwardSession() {
        const { navHistory, navIndex } = get();
        if (navIndex < 0 || navIndex >= navHistory.length - 1) {
          return;
        }
        const nextIndex = navIndex + 1;
        const target = navHistory[nextIndex];
        if (!target) {
          return;
        }
        await activateSession(target.projectId, target.sessionId, nextIndex);
      },

      setCheckpointsOpen(open) {
        const wasOpen = get().checkpointsOpen;
        set({ checkpointsOpen: open });
        if (open && !wasOpen) {
          const sid = get().activeSessionId;
          if (sid) {
            void get().loadCheckpoints(sid);
          }
        }
      },

      toggleCheckpointsOpen() {
        const nextOpen = !get().checkpointsOpen;
        set({ checkpointsOpen: nextOpen });
        if (nextOpen) {
          const sid = get().activeSessionId;
          if (sid) {
            void get().loadCheckpoints(sid);
          }
        }
      },

      async startNewConversation(targetProjectId) {
        const projectId = targetProjectId ?? get().activeProjectId;
        const switchingProject = projectId !== get().activeProjectId;
        set({
          activeProjectId: projectId,
          activeSessionId: null,
          checkpointsOpen: false,
          error: null,
        });
        recordNavEntry(projectId, null);
        if (switchingProject) {
          try {
            const [sessions, , activeSkills] = await Promise.all([
              client.listSessions(projectId),
              get().loadPermissionPolicy(projectId),
              client.listActiveSkills(projectId).catch(() => []),
            ]);
            set((state) => ({
              sessionsByProject: {
                ...state.sessionsByProject,
                [projectId]: sessions,
              },
              activeSkills,
            }));
          } catch (err) {
            set({ error: formatError(err) });
          }
        }
      },

      async createSession(title, targetProjectId) {
        const projectId = targetProjectId ?? get().activeProjectId;
        set({ error: null });
        try {
          const created = await client.createSession({ projectId, title: title ?? null });
          set((state) => {
            const existing = state.sessionsByProject[projectId] ?? [];
            return {
              activeProjectId: projectId,
              sessionsByProject: {
                ...state.sessionsByProject,
                [projectId]: [created, ...existing],
              },
              activeSessionId: created.id,
              checkpointsOpen: false,
            };
          });
          recordNavEntry(projectId, created.id);
          await get().loadTranscript(created.id);
          return created;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async deleteSession(id) {
        set({ error: null });
        try {
          await client.deleteSession(id);
          foregroundActiveSessions.delete(id);
          cleanupSessionSideEffects(id);
          let nextActiveId: string | null = null;
          set((state) => {
            const updatedByProject: Record<string, SessionSummary[]> = {};
            for (const [projectId, list] of Object.entries(state.sessionsByProject)) {
              updatedByProject[projectId] = list.filter((session) => session.id !== id);
            }
            const activeList = updatedByProject[state.activeProjectId] ?? [];
            nextActiveId =
              state.activeSessionId === id ? (activeList[0]?.id ?? null) : state.activeSessionId;

            const evicted = evictSessionData(state, id);

            return {
              ...evicted,
              sessionsByProject: updatedByProject,
              activeSessionId: nextActiveId,
              splitSessionId: state.splitSessionId === id ? null : state.splitSessionId,
              activeStreamingSessionIds: setFlagInRecord(
                state.activeStreamingSessionIds,
                id,
                false,
              ),
              arenaRunningSessionId:
                state.arenaRunningSessionId === id ? null : state.arenaRunningSessionId,
              arenaCancellingSessionId:
                state.arenaCancellingSessionId === id ? null : state.arenaCancellingSessionId,
              arenaRun: state.arenaRun?.sessionId === id ? null : state.arenaRun,
              composerDraftRequest:
                state.composerDraftRequest?.sessionId === id ? null : state.composerDraftRequest,
              searchHits: state.searchHits.filter((hit) => hit.sessionId !== id),
            };
          });
          if (nextActiveId) {
            const state = get();
            if (isTranscriptFresh(state, nextActiveId)) {
              touchTranscriptLru(nextActiveId, { activeSessionId: nextActiveId });
              const cached = state.transcriptsBySession[nextActiveId];
              if (cached) {
                reconcileCachedSessionModel(cached.session);
              }
            } else {
              await get().loadTranscript(nextActiveId);
            }
          }
          return true;
        } catch (err) {
          set({ error: formatError(err) });
          return false;
        }
      },

      async setSearchQuery(query) {
        set({ searchQuery: query });
        const { searchAllProjects, activeProjectId } = get();
        await runSearch(query, searchAllProjects ? null : activeProjectId);
      },

      async setSearchAllProjects(all) {
        set({ searchAllProjects: all });
        const { searchQuery, activeProjectId } = get();
        if (searchQuery.trim().length > 0) {
          await runSearch(searchQuery, all ? null : activeProjectId);
        }
      },

      async pickFolders() {
        try {
          return await client.pickFolders();
        } catch (err) {
          set({ error: formatError(err) });
          return [];
        }
      },

      toggleSidebar() {
        set((state) => ({ sidebarOpen: !state.sidebarOpen }));
      },

      openSettings(section) {
        set((state) => ({
          settingsOpen: true,
          activeSettingsSection: section ?? state.activeSettingsSection,
        }));
      },

      closeSettings() {
        set({ settingsOpen: false });
      },

      setActiveSettingsSection(section) {
        set({ activeSettingsSection: section });
      },

      setNewProjectModalOpen(open) {
        set({ newProjectModalOpen: open });
      },

      clearError() {
        set({ error: null });
      },

      async refreshProviderStatuses() {
        set({ providersLoading: true, credentialAccountsLoading: true });
        try {
          const [providerStatuses, credentialAccounts] = await Promise.all([
            client.listProviderStatuses(),
            client.listCredentialAccounts(),
          ]);
          set({
            providerStatuses,
            credentialAccounts,
            providersLoading: false,
            credentialAccountsLoading: false,
          });
        } catch (err) {
          set({ providersLoading: false, credentialAccountsLoading: false });
          throw err;
        }
      },

      async saveProviderApiKey(providerId, apiKey, skipValidation) {
        const result = await client.saveProviderApiKey(providerId, apiKey, skipValidation);
        if (result.ok) {
          await syncSubscriptionsAndProviders();
        }
        return result;
      },

      async deleteProviderApiKey(providerId) {
        await client.deleteProviderApiKey(providerId);
        await syncSubscriptionsAndProviders();
      },

      async refreshSubscriptionsOverview() {
        set({ subscriptionsLoading: true, credentialAccountsLoading: true });
        try {
          const [subscriptionsOverview, credentialAccounts] = await Promise.all([
            client.listSubscriptionsOverview(),
            client.listCredentialAccounts(),
          ]);
          set({
            subscriptionsOverview,
            credentialAccounts,
            subscriptionsLoading: false,
            credentialAccountsLoading: false,
          });
        } catch (err) {
          set({ subscriptionsLoading: false, credentialAccountsLoading: false });
          throw err;
        }
      },

      async refreshAcpStatus() {
        set({ acpLoading: true });
        try {
          const acpStatus = await client.getAcpRuntimeStatus();
          set({ acpStatus, acpLoading: false });
          return acpStatus;
        } catch (err) {
          set({ acpLoading: false });
          throw err;
        }
      },

      async refreshAcpModels() {
        set({ acpLoading: true });
        try {
          const models = await client.refreshAcpModels();
          const acpStatus = await client.getAcpRuntimeStatus();
          set({ acpStatus, acpLoading: false });
          await syncCatalogAndSelection(false);
          return models;
        } catch (err) {
          set({ acpLoading: false });
          throw err;
        }
      },

      async startAcpLogin() {
        set({ acpLoading: true });
        try {
          const outcome = await client.startAcpLogin();
          set({ acpStatus: outcome.status, acpLoading: false });
          await syncCatalogAndSelection(false);
          return outcome;
        } catch (err) {
          set({ acpLoading: false });
          throw err;
        }
      },

      async setAcpBinaryPath(path) {
        set({ acpLoading: true });
        try {
          const acpStatus = await client.setAcpBinaryPath(path);
          set({ acpStatus, acpLoading: false });
          return acpStatus;
        } catch (err) {
          set({ acpLoading: false });
          throw err;
        }
      },

      async refreshLspStatus() {
        set({ lspLoading: true });
        try {
          const lspStatus = await client.getLspStatus();
          set({ lspStatus, lspLoading: false });
          return lspStatus;
        } catch (err) {
          set({ lspLoading: false });
          throw err;
        }
      },

      async updateLspConfig(config) {
        set({ lspLoading: true });
        try {
          const lspStatus = await client.updateLspConfig(config);
          set({ lspStatus, lspLoading: false });
          return lspStatus;
        } catch (err) {
          set({ lspLoading: false });
          throw err;
        }
      },

      async refreshBrowserStatus() {
        set({ browserLoading: true });
        try {
          const browserStatus = await client.getBrowserRuntimeStatus();
          const activeBrowserUrlBySession: Record<string, string> = {};
          for (const entry of browserStatus.activeSessions) {
            activeBrowserUrlBySession[entry.sessionId] = entry.currentUrl || "about:blank";
          }
          set({ browserStatus, browserLoading: false, activeBrowserUrlBySession });
          return browserStatus;
        } catch (err) {
          set({ browserLoading: false });
          throw err;
        }
      },

      async updateBrowserConfig(config) {
        set({ browserLoading: true });
        try {
          const browserStatus = await client.updateBrowserConfig(config);
          const activeBrowserUrlBySession: Record<string, string> = {};
          for (const entry of browserStatus.activeSessions) {
            activeBrowserUrlBySession[entry.sessionId] = entry.currentUrl || "about:blank";
          }
          set({ browserStatus, browserLoading: false, activeBrowserUrlBySession });
          return browserStatus;
        } catch (err) {
          set({ browserLoading: false });
          throw err;
        }
      },

      async closeSessionBrowser(sessionId) {
        const browserStatus = await client.closeSessionBrowser(sessionId);
        const activeBrowserUrlBySession: Record<string, string> = {};
        for (const entry of browserStatus.activeSessions) {
          activeBrowserUrlBySession[entry.sessionId] = entry.currentUrl || "about:blank";
        }
        set({ browserStatus, activeBrowserUrlBySession });
        return browserStatus;
      },

      handleBrowserStateChanged(event) {
        set((state) => {
          const next = { ...state.activeBrowserUrlBySession };
          if (event.active) {
            next[event.sessionId] = event.currentUrl || "about:blank";
          } else {
            delete next[event.sessionId];
          }
          return { activeBrowserUrlBySession: next };
        });
      },

      async updateGrokOauthConfig(config) {
        const updated = await client.updateGrokOauthConfig(config);
        set((state) => ({
          subscriptionsOverview: state.subscriptionsOverview
            ? { ...state.subscriptionsOverview, grokConfig: updated }
            : state.subscriptionsOverview,
          credentialAccounts: state.credentialAccounts
            ? { ...state.credentialAccounts, grokConfig: updated }
            : state.credentialAccounts,
        }));
        return updated;
      },

      async updateCodexOauthConfig(config) {
        const updated = await client.updateCodexOauthConfig(config);
        set((state) => ({
          subscriptionsOverview: state.subscriptionsOverview
            ? { ...state.subscriptionsOverview, codexConfig: updated }
            : state.subscriptionsOverview,
          credentialAccounts: state.credentialAccounts
            ? { ...state.credentialAccounts, codexConfig: updated }
            : state.credentialAccounts,
        }));
        return updated;
      },

      async startGrokDeviceFlow() {
        return client.startGrokDeviceFlow();
      },

      async completeGrokDeviceFlow(deviceCode, intervalSecs, expiresInSecs) {
        const status = await client.completeGrokDeviceFlow(deviceCode, intervalSecs, expiresInSecs);
        await syncSubscriptionsAndProviders();
        return status;
      },

      async connectCodexSubscription() {
        const status = await client.connectCodexSubscription();
        await syncSubscriptionsAndProviders();
        return status;
      },

      async importExternalCodexAuth() {
        const status = await client.importExternalCodexAuth();
        await syncSubscriptionsAndProviders();
        return status;
      },

      async disconnectSubscription(providerId) {
        const status = await client.disconnectSubscription(providerId);
        await syncSubscriptionsAndProviders();
        return status;
      },

      async cancelSubscriptionConnect(providerId) {
        await client.cancelSubscriptionConnect(providerId);
      },

      async refreshCredentialAccounts() {
        set({ credentialAccountsLoading: true });
        try {
          const [credentialAccounts, providerStatuses, subscriptionsOverview] = await Promise.all([
            client.listCredentialAccounts(),
            client.listProviderStatuses(),
            client.listSubscriptionsOverview(),
          ]);
          set({
            credentialAccounts,
            providerStatuses,
            subscriptionsOverview,
            credentialAccountsLoading: false,
          });
          reconcileSelectedModel();
          return credentialAccounts;
        } catch (err) {
          set({ credentialAccountsLoading: false });
          throw err;
        }
      },

      async addApiKeyAccount(providerId, label, apiKey, skipValidation) {
        const result = await client.addApiKeyAccount(providerId, label, apiKey, skipValidation);
        if (result.validation.ok) {
          await syncSubscriptionsAndProviders();
        }
        return result;
      },

      async testApiKeyAccount(accountId) {
        return client.testApiKeyAccount(accountId);
      },

      async renameCredentialAccount(accountId, label) {
        const updated = await client.renameCredentialAccount(accountId, label);
        await syncSubscriptionsAndProviders();
        return updated;
      },

      async setDefaultCredentialAccount(accountId) {
        await client.setDefaultCredentialAccount(accountId);
        return syncSubscriptionsAndProviders();
      },

      async deleteCredentialAccount(accountId) {
        await client.deleteCredentialAccount(accountId);
        return syncSubscriptionsAndProviders();
      },

      async completeGrokDeviceFlowAccount(
        deviceCode,
        intervalSecs,
        expiresInSecs,
        label,
        existingAccountId = null,
      ) {
        const account = await client.completeGrokDeviceFlowAccount(
          deviceCode,
          intervalSecs,
          expiresInSecs,
          label,
          existingAccountId ?? null,
        );
        await syncSubscriptionsAndProviders();
        return account;
      },

      async connectCodexSubscriptionAccount(label, existingAccountId = null) {
        const account = await client.connectCodexSubscriptionAccount(
          label,
          existingAccountId ?? null,
        );
        await syncSubscriptionsAndProviders();
        return account;
      },

      async importExternalCodexAuthAccount(label) {
        const account = await client.importExternalCodexAuthAccount(label);
        await syncSubscriptionsAndProviders();
        return account;
      },

      async disconnectSubscriptionAccount(accountId) {
        await client.disconnectSubscriptionAccount(accountId);
        return syncSubscriptionsAndProviders();
      },

      async discoverLocalEndpoints() {
        set({ localLoading: true });
        try {
          const localDiscoveries = await client.discoverLocalEndpoints();
          set({ localDiscoveries, localLoading: false });
          await syncCatalogAndSelection(false);
        } catch (err) {
          set({ localLoading: false });
          throw err;
        }
      },

      async createLocalEndpoint(input, apiKey) {
        const created = await client.createLocalEndpoint(input);
        const trimmedKey = apiKey?.trim() ?? "";
        if (trimmedKey.length > 0) {
          await client.saveProviderApiKey(created.id, trimmedKey, true);
        }
        const localDiscoveries = await client.discoverLocalEndpoints();
        set({ localDiscoveries });
        await syncCatalogAndSelection(false);
        return created;
      },

      async updateLocalEndpoint(id, input) {
        const updated = await client.updateLocalEndpoint(id, input);
        const localDiscoveries = await client.discoverLocalEndpoints();
        set({ localDiscoveries });
        await syncCatalogAndSelection(false);
        return updated;
      },

      async deleteLocalEndpoint(id) {
        await client.deleteLocalEndpoint(id);
        const localDiscoveries = await client.discoverLocalEndpoints();
        set({ localDiscoveries });
        await syncCatalogAndSelection(false);
      },

      async upsertLocalModelOverride(input) {
        const saved = await client.upsertLocalModelOverride(input);
        const localDiscoveries = await client.discoverLocalEndpoints();
        set({ localDiscoveries });
        await syncCatalogAndSelection(false);
        return saved;
      },

      async deleteLocalModelOverride(endpointId, modelId) {
        await client.deleteLocalModelOverride(endpointId, modelId);
        const localDiscoveries = await client.discoverLocalEndpoints();
        set({ localDiscoveries });
        await syncCatalogAndSelection(false);
      },

      async loadTranscript(sessionId) {
        try {
          const transcript = await client.loadSessionTranscript(sessionId);
          const evicted: string[] = [];
          set((state) => {
            const { patch, evictedIds } = applyTranscriptLru(state, sessionId, transcript);
            evicted.push(...evictedIds);
            return {
              ...patch,
              plansBySession: {
                ...(patch.plansBySession ?? state.plansBySession),
                [sessionId]: transcript.plans ?? [],
              },
              todosBySession: {
                ...(patch.todosBySession ?? state.todosBySession),
                [sessionId]: transcript.todos ?? [],
              },
            };
          });
          for (const id of evicted) {
            cleanupSessionSideEffects(id);
          }
          upsertSessionInList(transcript.session);
          if (get().activeSessionId === sessionId) {
            reconcileCachedSessionModel(transcript.session);
          }
          return transcript;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async sendMessage(text, attachmentShas = [], optimisticAttachments = [], pendingFiles = []) {
        const trimmed = text.trim();
        if (trimmed.length === 0 && attachmentShas.length === 0 && pendingFiles.length === 0) {
          return;
        }

        const model = get().selectedModel;
        if (!model) {
          set({
            error:
              "No model route is configured. Add a provider, subscription, or local model in Settings.",
          });
          return;
        }

        let sessionId = get().activeSessionId;
        let createdLazily = false;
        const resolvedShas = [...attachmentShas];
        const resolvedOptimisticAttachments = [...optimisticAttachments];

        if (!sessionId) {
          const initialTitle = deriveInitialSessionTitle(
            trimmed,
            resolvedShas.length + pendingFiles.length,
          );
          const created = await get().createSession(initialTitle);
          if (!created) {
            return;
          }
          sessionId = created.id;
          createdLazily = true;
        }

        if (pendingFiles.length > 0) {
          for (const file of pendingFiles) {
            const attached = await get().attachImage(sessionId, file);
            if (attached && !resolvedShas.includes(attached.sha256)) {
              resolvedShas.push(attached.sha256);
              resolvedOptimisticAttachments.push(attached);
            }
          }
          if (trimmed.length === 0 && resolvedShas.length === 0) {
            return;
          }
        }

        if (liveStreamStore.getState().streamingBySession[sessionId]?.turnActive) {
          return;
        }

        const existingTranscript = get().transcriptsBySession[sessionId];
        const prevMaxSeq =
          existingTranscript?.messages[existingTranscript.messages.length - 1]?.seq ?? 0;
        const isFirstMessageInSession = createdLazily || prevMaxSeq === 0;

        liveStreamStore.getState().startSessionStream(sessionId, {
          optimisticUserText: trimmed,
          optimisticAttachments: resolvedOptimisticAttachments,
        });

        set((state) => ({
          error: null,
          pendingInterruptBySession: {
            ...state.pendingInterruptBySession,
            [sessionId]: null,
          },
          subagentsBySession: {
            ...state.subagentsBySession,
            [sessionId]: [],
          },
          activeStreamingSessionIds: setFlagInRecord(
            state.activeStreamingSessionIds,
            sessionId,
            true,
          ),
          ...(state.streamErrorBySession[sessionId]
            ? {
                streamErrorBySession: {
                  ...state.streamErrorBySession,
                  [sessionId]: null,
                },
              }
            : {}),
        }));

        let accumulatedReasoning = "";
        let lastUsage: TokenUsage | null = null;
        let lastCost: ActiveStreamState["lastCost"] = null;
        let servedProvider: string | null = null;
        let latencyMs: number | null = null;
        let doneReason: DoneReason | null = null;

        const streamBuffer = createStreamBuffer(
          ({ text: textChunk, reasoning: reasoningChunk }) => {
            liveStreamStore.getState().appendStreamChunk(sessionId, textChunk, reasoningChunk);
          },
        );

        foregroundActiveSessions.add(sessionId);
        disposeBackgroundStreamBuffer(sessionId);

        try {
          const effortParam = effortToRequestParam(model.reasoning, get().selectedEffort);
          const contextWindowParam =
            model.contextTiers.length > 1
              ? clampContextWindow(model, get().selectedContextWindow)
              : null;
          const speedModeParam = supportsFastMode(model)
            ? clampSpeedMode(model, get().selectedSpeedMode)
            : null;
          const transcript = await client.sendChatMessage(
            {
              sessionId,
              text: trimmed,
              attachmentShas: resolvedShas,
              providerId: model.providerId,
              modelId: model.modelId,
              credentialKind: model.credentialKind,
              credentialId: model.credentialId ?? null,
              reasoningEffort: effortParam,
              maxDurationSecs: null,
              planMode: get().planMode,
              contextWindow: contextWindowParam,
              speedMode: speedModeParam,
            },
            (event) => {
              if (event.type === "text-delta") {
                streamBuffer.pushText(event.text);
                return;
              }
              if (event.type === "reasoning-delta") {
                accumulatedReasoning += event.text;
                streamBuffer.pushReasoning(event.text);
                return;
              }

              streamBuffer.flush();

              if (event.type === "usage") {
                lastUsage = event.usage;
                lastCost = {
                  amountUsd: event.cost.amountUsd ?? null,
                  status: event.cost.status,
                  source: event.cost.source,
                };
                servedProvider = event.servedProvider;
                latencyMs = event.latencyMs;
              } else if (event.type === "done") {
                lastUsage = event.totalUsage;
                lastCost = {
                  amountUsd: event.totalCost.amountUsd ?? null,
                  status: event.totalCost.status,
                  source: event.totalCost.source,
                };
                doneReason = event.reason;
              }

              applyNonDeltaTurnEvent(sessionId, event);
            },
          );

          streamBuffer.flush();
          streamBuffer.dispose();
          foregroundActiveSessions.delete(sessionId);
          foregroundCompletedAt.set(sessionId, Date.now());

          const assistantMsg = [...transcript.messages]
            .reverse()
            .find((msg) => msg.role === "assistant" && msg.seq > prevMaxSeq);

          // Atomically clear ephemeral live buffers BEFORE committing the persisted transcript
          // so the live bubble and committed assistant message never render simultaneously.
          liveStreamStore.getState().clearSessionLiveState(sessionId);

          const evictedAfterSend: string[] = [];
          set((state) => {
            const { patch, evictedIds } = applyTranscriptLru(state, sessionId, transcript);
            evictedAfterSend.push(...evictedIds);
            const baseTurnMeta = patch.turnMetaBySession ?? state.turnMetaBySession;
            const existingSessionMeta = baseTurnMeta[sessionId] ?? {};
            const nextTurnMeta = assistantMsg
              ? {
                  ...baseTurnMeta,
                  [sessionId]: {
                    ...existingSessionMeta,
                    [assistantMsg.seq]: {
                      modelId: model.modelId,
                      modelDisplayName: model.displayName,
                      providerId: model.providerId,
                      credentialKind: model.credentialKind,
                      credentialId: model.credentialId,
                      accountLabel: model.accountLabel,
                      servedProvider,
                      usage: lastUsage,
                      cost: lastCost,
                      latencyMs,
                      reasoning: accumulatedReasoning,
                      doneReason,
                    },
                  },
                }
              : baseTurnMeta;

            const basePlans = patch.plansBySession ?? state.plansBySession;
            const baseTodos = patch.todosBySession ?? state.todosBySession;
            const baseInterrupts =
              patch.pendingInterruptBySession ?? state.pendingInterruptBySession;
            const baseStreamErrors = patch.streamErrorBySession ?? state.streamErrorBySession;

            return {
              ...patch,
              plansBySession: {
                ...basePlans,
                [sessionId]: transcript.plans ?? basePlans[sessionId] ?? [],
              },
              todosBySession: {
                ...baseTodos,
                [sessionId]: transcript.todos ?? baseTodos[sessionId] ?? [],
              },
              turnMetaBySession: nextTurnMeta,
              pendingInterruptBySession: {
                ...baseInterrupts,
                [sessionId]: null,
              },
              activeStreamingSessionIds: setFlagInRecord(
                state.activeStreamingSessionIds,
                sessionId,
                false,
              ),
              ...(baseStreamErrors[sessionId]
                ? {
                    streamErrorBySession: {
                      ...baseStreamErrors,
                      [sessionId]: null,
                    },
                  }
                : {}),
            };
          });
          for (const id of evictedAfterSend) {
            cleanupSessionSideEffects(id);
          }
          upsertSessionInList(transcript.session);
          void get().loadCheckpoints(sessionId);
          void get().loadPermissionPolicy(transcript.session.projectId);

          if (isFirstMessageInSession && doneReason !== "cancelled") {
            const expectedTitle = transcript.session.title;
            void client
              .generateSessionTitle({
                sessionId,
                providerId: model.providerId,
                modelId: model.modelId,
                credentialKind: model.credentialKind,
                credentialId: model.credentialId ?? null,
                expectedCurrentTitle: expectedTitle,
              })
              .then((updated) => {
                if (updated.title !== expectedTitle) {
                  upsertSessionInList(updated);
                  set((state) => {
                    const existing = state.transcriptsBySession[sessionId];
                    if (!existing) return {};
                    return {
                      transcriptsBySession: {
                        ...state.transcriptsBySession,
                        [sessionId]: {
                          ...existing,
                          session: updated,
                        },
                      },
                    };
                  });
                }
              })
              .catch(() => {
                // Keep the heuristic title derived from the first message.
              });
          }
        } catch (err) {
          streamBuffer.flush();
          streamBuffer.dispose();
          foregroundActiveSessions.delete(sessionId);
          foregroundCompletedAt.set(sessionId, Date.now());
          const message = formatError(err);
          liveStreamStore.getState().clearSessionLiveState(sessionId, {
            preserveErrorMessage: message,
          });
          set((state) => ({
            error: message,
            pendingInterruptBySession: {
              ...state.pendingInterruptBySession,
              [sessionId]: null,
            },
            activeStreamingSessionIds: setFlagInRecord(
              state.activeStreamingSessionIds,
              sessionId,
              false,
            ),
            streamErrorBySession: {
              ...state.streamErrorBySession,
              [sessionId]: message,
            },
          }));
          await Promise.all([get().loadTranscript(sessionId), get().loadCheckpoints(sessionId)]);
        }
      },

      async cancelActiveTurn(sessionId) {
        const targetId = sessionId ?? get().activeSessionId;
        if (!targetId) {
          return;
        }
        try {
          await client.cancelTurn(targetId);
        } catch (err) {
          set({ error: formatError(err) });
        }
      },

      async compactActiveSession(instructions = null) {
        const sessionId = get().activeSessionId;
        if (!sessionId) {
          return null;
        }
        set((state) => ({
          error: null,
          compactingBySession: { ...state.compactingBySession, [sessionId]: true },
        }));
        try {
          const outcome = await client.compactSession(sessionId, instructions ?? null);
          await get().loadTranscript(sessionId);
          set((state) => ({
            compactingBySession: { ...state.compactingBySession, [sessionId]: false },
          }));
          return outcome;
        } catch (err) {
          set((state) => ({
            error: formatError(err),
            compactingBySession: { ...state.compactingBySession, [sessionId]: false },
          }));
          return null;
        }
      },

      async forkFromMessage(sessionId, upToSeq, reRunWithModel = null) {
        set({ error: null });
        try {
          const sourceTranscript =
            get().transcriptsBySession[sessionId] ?? (await get().loadTranscript(sessionId));
          const targetMsg = sourceTranscript?.messages.find((msg) => msg.seq === upToSeq);

          const forkSeq = reRunWithModel ? Math.max(0, upToSeq - 1) : upToSeq;
          const child = await client.forkSession(sessionId, forkSeq, null);
          upsertSessionInList(child);
          set({ activeProjectId: child.projectId, activeSessionId: child.id });
          await get().loadTranscript(child.id);

          if (reRunWithModel && targetMsg) {
            get().setSelectedModel(reRunWithModel);
            const promptText = targetMsg.parts
              .filter((p): p is { type: "text"; text: string } => p.type === "text")
              .map((p) => p.text)
              .join("\n")
              .trim();
            const attachmentShas = targetMsg.parts
              .filter(
                (
                  p,
                ): p is {
                  type: "artifactImage";
                  sha256: string;
                  mime: string;
                  url: string;
                  bytes: number;
                } => p.type === "artifactImage",
              )
              .map((p) => p.sha256);
            if (promptText.length > 0 || attachmentShas.length > 0) {
              void get().sendMessage(promptText, attachmentShas);
            }
          }

          return child;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async renameSession(sessionId, title) {
        const trimmed = title.trim();
        if (trimmed.length === 0) {
          return null;
        }
        set({ error: null });
        try {
          const updated = await client.updateSessionTitle(sessionId, trimmed);
          upsertSessionInList(updated);
          set((state) => {
            const existing = state.transcriptsBySession[sessionId];
            if (!existing) {
              return {};
            }
            return {
              transcriptsBySession: {
                ...state.transcriptsBySession,
                [sessionId]: { ...existing, session: updated },
              },
            };
          });
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async attachImage(sessionId, file) {
        if (file.size > MAX_IMAGE_BYTES) {
          set({ error: "Image exceeds the 4 MiB attachment limit." });
          return null;
        }
        set({ error: null });
        try {
          const dataUrl = await readFileAsDataUrl(file);
          return await client.attachSessionImage(sessionId, dataUrl);
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async exportMarkdown(sessionId) {
        set({ error: null });
        try {
          return await client.exportSessionMarkdown(sessionId);
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      setSelectedModel(model) {
        set((state) => ({
          selectedModel: model,
          ...resolveModelExecutionState(model, state.modelPrefsByKey, state.selectedEffort),
        }));
      },

      selectModelWithPrefs(model, patch) {
        set((state) => {
          const key = modelKey(model);
          const nextPrefs: ModelExecutionPrefs = { ...state.modelPrefsByKey[key] };
          if (patch.effort !== undefined) {
            nextPrefs.effort = clampReasoningEffort(model.reasoning, patch.effort);
          }
          if (patch.contextWindow !== undefined) {
            nextPrefs.contextWindow = clampContextWindow(model, patch.contextWindow);
          }
          if (patch.speedMode !== undefined) {
            nextPrefs.speedMode = clampSpeedMode(model, patch.speedMode);
          }
          const nextPrefsByKey = {
            ...state.modelPrefsByKey,
            [key]: nextPrefs,
          };
          return {
            selectedModel: model,
            modelPrefsByKey: nextPrefsByKey,
            ...resolveModelExecutionState(model, nextPrefsByKey, state.selectedEffort),
          };
        });
      },

      setSelectedEffort(effort) {
        set((state) => {
          const model = state.selectedModel;
          const clamped = model ? clampReasoningEffort(model.reasoning, effort) : effort;
          if (!model) {
            return { selectedEffort: clamped };
          }
          const key = modelKey(model);
          return {
            selectedEffort: clamped,
            modelPrefsByKey: {
              ...state.modelPrefsByKey,
              [key]: {
                ...state.modelPrefsByKey[key],
                effort: clamped,
              },
            },
          };
        });
      },

      setSelectedContextWindow(tokens) {
        set((state) => {
          const model = state.selectedModel;
          if (!model) {
            return { selectedContextWindow: null };
          }
          const clamped = clampContextWindow(model, tokens);
          const key = modelKey(model);
          return {
            selectedContextWindow: clamped,
            modelPrefsByKey: {
              ...state.modelPrefsByKey,
              [key]: {
                ...state.modelPrefsByKey[key],
                contextWindow: clamped,
              },
            },
          };
        });
      },

      setSelectedSpeedMode(mode) {
        set((state) => {
          const model = state.selectedModel;
          const clamped = clampSpeedMode(model, mode);
          if (!model) {
            return { selectedSpeedMode: clamped };
          }
          const key = modelKey(model);
          return {
            selectedSpeedMode: clamped,
            modelPrefsByKey: {
              ...state.modelPrefsByKey,
              [key]: {
                ...state.modelPrefsByKey[key],
                speedMode: clamped,
              },
            },
          };
        });
      },

      async setModelVisibility(updates) {
        const prev = get().modelVisibility;
        const optimistic = { ...prev, ...updates };
        set({ modelVisibility: optimistic });
        reconcileSelectedModel();
        try {
          const persisted = await client.updateModelVisibility(updates);
          set({ modelVisibility: persisted });
          reconcileSelectedModel();
        } catch (err) {
          set({ modelVisibility: prev, error: formatError(err) });
          reconcileSelectedModel();
        }
      },

      async refreshCatalog(refreshRemote = false) {
        set({ catalogLoading: true });
        try {
          const [
            providerStatuses,
            subscriptionsOverview,
            credentialAccounts,
            catalogModels,
            modelVisibility,
          ] = await Promise.all([
            client.listProviderStatuses(),
            client.listSubscriptionsOverview(),
            client.listCredentialAccounts(),
            client.listCatalogModels(refreshRemote),
            client.getModelVisibility().catch(() => get().modelVisibility),
          ]);
          set({
            providerStatuses,
            subscriptionsOverview,
            credentialAccounts,
            catalogModels,
            modelVisibility,
            catalogLoading: false,
          });
          reconcileSelectedModel();
        } catch (err) {
          set({ catalogLoading: false, error: formatError(err) });
        }
      },

      async handleCatalogUpdated(payload) {
        try {
          if (Array.isArray(payload)) {
            set({ catalogModels: payload as CatalogModel_Serialize[] });
            reconcileSelectedModel();
            return;
          }
          if (
            payload &&
            typeof payload === "object" &&
            "models" in payload &&
            Array.isArray((payload as { models?: unknown }).models)
          ) {
            set({
              catalogModels: (payload as { models: CatalogModel_Serialize[] }).models,
            });
            reconcileSelectedModel();
            return;
          }
          const catalogModels = await client.listCatalogModels(false);
          set({ catalogModels });
          reconcileSelectedModel();
        } catch {
          // Background SWR catalog refresh is best-effort; keep current catalog on transient errors.
        }
      },

      async loadPermissionPolicy(projectId = null) {
        const pid = projectId?.trim() || null;
        const seq = nextPolicySeq(pid);
        set({ permissionPolicyLoading: true });
        try {
          const policy = await client.getPermissionPolicy(pid);
          if (!isPolicySeqCurrent(pid, seq)) {
            set({ permissionPolicyLoading: false });
            return pid
              ? (get().projectPermissionPolicyByProject[pid] ?? get().globalPermissionPolicy)
              : get().globalPermissionPolicy;
          }
          set((state) =>
            pid
              ? {
                  projectPermissionPolicyByProject: {
                    ...state.projectPermissionPolicyByProject,
                    [pid]: policy,
                  },
                  permissionPolicyLoading: false,
                }
              : {
                  globalPermissionPolicy: policy,
                  permissionPolicyLoading: false,
                },
          );
          return policy;
        } catch (err) {
          set({ permissionPolicyLoading: false, error: formatError(err) });
          return null;
        }
      },

      async savePermissionPolicy(projectId, policy) {
        const pid = projectId?.trim() || null;
        const seq = nextPolicySeq(pid);
        set({ error: null });
        const saved = await client.updatePermissionPolicy(pid, policy);
        if (isPolicySeqCurrent(pid, seq)) {
          set((state) => {
            if (pid) {
              return {
                projectPermissionPolicyByProject: {
                  ...state.projectPermissionPolicyByProject,
                  [pid]: saved,
                },
              };
            }
            return { globalPermissionPolicy: saved };
          });
        }
        if (!pid) {
          const activePid = get().activeProjectId;
          if (activePid) {
            void get().loadPermissionPolicy(activePid);
          }
        }
        return saved;
      },

      async resetProjectPermissionPolicy(projectId) {
        const pid = projectId.trim();
        const seq = nextPolicySeq(pid);
        set({ error: null });
        const reset = await client.resetProjectPermissionPolicy(pid);
        if (isPolicySeqCurrent(pid, seq)) {
          set((state) => ({
            projectPermissionPolicyByProject: {
              ...state.projectPermissionPolicyByProject,
              [pid]: reset,
            },
          }));
        }
        return reset;
      },

      async setActiveProjectPermissionMode(mode) {
        const projectId = get().activeProjectId;
        const current =
          get().projectPermissionPolicyByProject[projectId] ?? get().globalPermissionPolicy;
        try {
          return await get().savePermissionPolicy(projectId, {
            ...current,
            mode,
          });
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async resolveInterrupt(sessionId, interruptId, response) {
        set({ error: null });
        try {
          await client.resolveInterrupt(sessionId, interruptId, response);
          set((state) => {
            const current = state.pendingInterruptBySession[sessionId];
            if (current && current.interruptId !== interruptId) {
              return {};
            }
            return {
              pendingInterruptBySession: {
                ...state.pendingInterruptBySession,
                [sessionId]: null,
              },
            };
          });
        } catch (err) {
          set({ error: formatError(err) });
          throw err;
        }
      },

      async loadCheckpoints(sessionId) {
        const existing = inFlightCheckpoints.get(sessionId);
        if (existing) {
          return existing;
        }
        const promise = client
          .listCheckpoints(sessionId)
          .then((checkpoints) => {
            set((state) => ({
              checkpointsBySession: {
                ...state.checkpointsBySession,
                [sessionId]: checkpoints,
              },
            }));
            return checkpoints;
          })
          .catch(() => get().checkpointsBySession[sessionId] ?? [])
          .finally(() => {
            if (inFlightCheckpoints.get(sessionId) === promise) {
              inFlightCheckpoints.delete(sessionId);
            }
          });
        inFlightCheckpoints.set(sessionId, promise);
        return promise;
      },

      async previewRestore(sessionId, checkpointId) {
        set({ error: null });
        return client.previewRestoreCheckpoint(sessionId, checkpointId);
      },

      async restoreCheckpoint(sessionId, checkpointId) {
        set({ error: null });
        const outcome = await client.restoreCheckpoint(sessionId, checkpointId);
        await get().loadCheckpoints(sessionId);
        return outcome;
      },

      async undoLastCheckpoint(sessionId) {
        set({ error: null });
        const outcome = await client.undoLastCheckpoint(sessionId);
        await get().loadCheckpoints(sessionId);
        return outcome;
      },

      async undoToMessage(sessionId, messageSeq) {
        set({ error: null });
        try {
          const outcome = await client.undoToMessage(sessionId, messageSeq);
          const evictedAfterUndo: string[] = [];
          set((state) => {
            const { patch, evictedIds } = applyTranscriptLru(state, sessionId, outcome.transcript);
            evictedAfterUndo.push(...evictedIds);
            return {
              ...patch,
              plansBySession: {
                ...(patch.plansBySession ?? state.plansBySession),
                [sessionId]: outcome.transcript.plans ?? [],
              },
              todosBySession: {
                ...(patch.todosBySession ?? state.todosBySession),
                [sessionId]: outcome.transcript.todos ?? [],
              },
              composerDraftRequest: {
                sessionId,
                text: outcome.restoredPrompt,
                nonce: Date.now(),
              },
            };
          });
          for (const id of evictedAfterUndo) {
            cleanupSessionSideEffects(id);
          }
          upsertSessionInList(outcome.transcript.session);
          await get().loadCheckpoints(sessionId);
          return outcome;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      clearComposerDraftRequest() {
        set({ composerDraftRequest: null });
      },

      async openPathInOs(path) {
        try {
          await client.openPathInOs(path);
        } catch (err) {
          set({ error: formatError(err) });
        }
      },

      setPlanMode(enabled) {
        set({ planMode: enabled });
      },

      togglePlanMode() {
        set((state) => ({ planMode: !state.planMode }));
      },

      async loadSessionPlans(sessionId) {
        try {
          const plans = await client.listSessionPlans(sessionId);
          set((state) => ({
            plansBySession: {
              ...state.plansBySession,
              [sessionId]: plans,
            },
          }));
          return plans;
        } catch {
          return get().plansBySession[sessionId] ?? [];
        }
      },

      async decidePlan(planId, status, feedback = null) {
        set({ error: null });
        const updated = await client.decidePlan(planId, status, feedback ?? null);
        set((state) => {
          const sid = updated.sessionId;
          const existing = state.plansBySession[sid] ?? [];
          const nextPlans = existing.some((p) => p.id === updated.id)
            ? existing.map((p) => (p.id === updated.id ? updated : p))
            : [...existing, updated];
          return {
            plansBySession: {
              ...state.plansBySession,
              [sid]: nextPlans,
            },
          };
        });
        return updated;
      },

      async approveAndExecutePlan(plan) {
        try {
          await get().decidePlan(plan.id, "approved", null);
          set({ planMode: false });
          const prompt = `Approved plan: "${plan.title}"\n\nPlease implement the approved plan below:\n\n${plan.markdown}`;
          await get().sendMessage(prompt);
        } catch (err) {
          set({ error: formatError(err) });
        }
      },

      async requestPlanChanges(plan, feedback) {
        const trimmed = feedback.trim();
        if (trimmed.length === 0) {
          return;
        }
        try {
          await get().decidePlan(plan.id, "superseded", trimmed);
          set({ planMode: true });
          const prompt = `Please revise the plan "${plan.title}" based on this feedback and submit an updated plan:\n\n${trimmed}`;
          await get().sendMessage(prompt);
        } catch (err) {
          set({ error: formatError(err) });
        }
      },

      async declinePlan(plan) {
        try {
          await get().decidePlan(plan.id, "declined", null);
        } catch (err) {
          set({ error: formatError(err) });
        }
      },

      async loadPendingReviews() {
        set({ reviewInboxLoading: true });
        try {
          const pendingReviews = await client.listPendingReviews();
          set({ pendingReviews, reviewInboxLoading: false });
          return pendingReviews;
        } catch (err) {
          set({ reviewInboxLoading: false, error: formatError(err) });
          return get().pendingReviews;
        }
      },

      async approveReviewProposal(id, editedContent = null, expectedBaseSha256 = null) {
        set({ error: null });
        await client.approveReviewProposal(id, editedContent ?? null, expectedBaseSha256 ?? null);
        await get().loadPendingReviews();
        void get().loadMemoryAndSkills(get().activeProjectId);
      },

      async rejectReviewProposal(id) {
        set({ error: null });
        await client.rejectReviewProposal(id);
        await get().loadPendingReviews();
      },

      async loadMemoryAndSkills(projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        try {
          const [memoryContents, archivistConfig, memoryAutoWrites, activeSkills] =
            await Promise.all([
              client.getMemoryContents(pid),
              client.getArchivistConfig(),
              client.listMemoryAutoWrites(),
              pid ? client.listActiveSkills(pid) : Promise.resolve([]),
            ]);
          set({ memoryContents, archivistConfig, memoryAutoWrites, activeSkills });
        } catch (err) {
          set({ error: formatError(err) });
        }
      },

      async saveMemoryContent(scope, projectId, content) {
        set({ error: null });
        await client.saveMemoryContent(scope, projectId, content);
        const memoryContents = await client.getMemoryContents(projectId ?? get().activeProjectId);
        set({ memoryContents });
      },

      async updateArchivistConfig(config) {
        set({ error: null });
        const updated = await client.updateArchivistConfig(config);
        set({ archivistConfig: updated });
        return updated;
      },

      async undoMemoryAutoWrite(id) {
        set({ error: null });
        const updated = await client.undoMemoryAutoWrite(id);
        const memoryContents = await client.getMemoryContents(get().activeProjectId);
        set({ memoryAutoWrites: updated, memoryContents });
        return updated;
      },

      async consolidateMemory(projectId) {
        set({ error: null });
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        const outcome = await client.consolidateMemory(pid);
        await Promise.all([get().loadMemoryAndSkills(pid), get().loadPendingReviews()]);
        return outcome;
      },

      handleMemoryUpdated(payload) {
        void get().loadMemoryAndSkills(payload.projectId ?? get().activeProjectId);
        if (payload.stagedCount > 0) {
          void get().loadPendingReviews();
        }
      },

      openEvolveModal() {
        set({ evolveModalOpen: true });
      },

      closeEvolveModal() {
        set({ evolveModalOpen: false });
      },

      async loadPolicyOverview(tier) {
        const targetTier = tier ?? get().policyTier;
        const overview = await client.getPolicyOverview(targetTier);
        set({ policyTier: targetTier, policyOverview: overview });
        return overview;
      },

      async savePolicyContent(tier, content, note = null) {
        set({ error: null });
        const overview = await client.savePolicyContent(tier, content, note);
        set({ policyTier: tier, policyOverview: overview });
        return overview;
      },

      async rollbackPolicyVersion(tier, version) {
        set({ error: null });
        const overview = await client.rollbackPolicyVersion(tier, version);
        set({ policyTier: tier, policyOverview: overview });
        return overview;
      },

      async previewPolicyEvolve(input) {
        return client.previewPolicyEvolve(input);
      },

      async runPolicyEvolve(input, onProgress) {
        set({ error: null });
        const report = await client.runPolicyEvolve(input, onProgress);
        await get().loadPendingReviews();
        return report;
      },

      async loadPluginsAndMcp(projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        set({ pluginsLoading: true, mcpLoading: true });
        try {
          const [plugins, mcpServers] = await Promise.all([
            client.listPlugins(pid),
            pid ? client.listMcpServers(pid) : Promise.resolve([]),
          ]);
          set({ plugins, mcpServers, pluginsLoading: false, mcpLoading: false });
        } catch (err) {
          set({ pluginsLoading: false, mcpLoading: false, error: formatError(err) });
        }
      },

      async installPluginFromFolder(sourceDir) {
        set({ error: null });
        const installed = await client.installPluginFromFolder(sourceDir);
        await get().loadPluginsAndMcp(get().activeProjectId);
        return installed;
      },

      async installPluginFromGithub(source) {
        set({ error: null });
        const installed = await client.installPluginFromGithub(source);
        await get().loadPluginsAndMcp(get().activeProjectId);
        return installed;
      },

      async setPluginEnabled(pluginId, scopeKey, enabled) {
        set({ error: null });
        const updated = await client.setPluginEnabled(pluginId, scopeKey, enabled);
        await get().loadPluginsAndMcp(get().activeProjectId);
        return updated;
      },

      async uninstallPlugin(pluginId) {
        set({ error: null });
        await client.uninstallPlugin(pluginId);
        await get().loadPluginsAndMcp(get().activeProjectId);
      },

      async approveMcpStdioServer(projectId, serverName) {
        set({ error: null });
        await client.approveMcpStdioServer(projectId, serverName);
        await get().loadPluginsAndMcp(projectId);
      },

      async refreshMcpServerTools(projectId, serverName) {
        set({ error: null });
        const tools = await client.refreshMcpServerTools(projectId, serverName);
        await get().loadPluginsAndMcp(projectId);
        return tools;
      },

      async saveUserMcpServer(projectId, input) {
        set({ error: null });
        const saved = await client.saveUserMcpServer(input);
        await get().loadPluginsAndMcp(projectId);
        return saved;
      },

      async setUserMcpServerEnabled(projectId, serverName, enabled) {
        set({ error: null });
        const updated = await client.setUserMcpServerEnabled(projectId, serverName, enabled);
        set({ mcpServers: updated });
      },

      async deleteUserMcpServer(projectId, serverName) {
        set({ error: null });
        const updated = await client.deleteUserMcpServer(projectId, serverName);
        set({ mcpServers: updated });
      },

      async searchMcpRegistry(query, limit = null) {
        return client.searchMcpRegistry(query, limit);
      },

      setCommandPaletteOpen(open, category) {
        set((state) => ({
          commandPaletteOpen: open,
          commandPaletteCategory: category ?? (open ? state.commandPaletteCategory : "all"),
        }));
        if (open) {
          const state = get();
          if (state.activeSessionId && !(state.activeSessionId in state.checkpointsBySession)) {
            void get().loadCheckpoints(state.activeSessionId);
          }
        }
      },

      setCommandPaletteCategory(category) {
        set({ commandPaletteCategory: category });
      },

      toggleCommandPalette(category) {
        let opened = false;
        set((state) => {
          const nextOpen = !state.commandPaletteOpen;
          opened = nextOpen;
          return {
            commandPaletteOpen: nextOpen,
            commandPaletteCategory: nextOpen ? (category ?? "all") : "all",
          };
        });
        if (opened) {
          const state = get();
          if (state.activeSessionId && !(state.activeSessionId in state.checkpointsBySession)) {
            void get().loadCheckpoints(state.activeSessionId);
          }
        }
      },

      async searchSessions(query, projectId = null, limit = 15) {
        const trimmed = query.trim();
        if (trimmed.length === 0) {
          return [];
        }
        return client.searchMessages(projectId ?? null, trimmed, limit ?? 15);
      },

      async loadSchedules(projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        set({ schedulesLoading: true });
        try {
          const schedules = await client.listSchedules(pid);
          set({ schedules, schedulesLoading: false });
          return schedules;
        } catch (err) {
          set({ schedulesLoading: false, error: formatError(err) });
          return get().schedules;
        }
      },

      async createSchedule(input) {
        set({ error: null });
        const created = await client.createSchedule(input);
        set((state) => ({
          schedules: [created, ...state.schedules.filter((s) => s.id !== created.id)],
        }));
        return created;
      },

      async updateSchedule(id, input) {
        set({ error: null });
        const updated = await client.updateSchedule(id, input);
        set((state) => ({
          schedules: state.schedules.map((s) => (s.id === id ? updated : s)),
        }));
        return updated;
      },

      async deleteSchedule(id) {
        set({ error: null });
        const deleted = await client.deleteSchedule(id);
        if (deleted) {
          set((state) => {
            const { [id]: _removed, ...restRuns } = state.scheduleRunsById;
            return {
              schedules: state.schedules.filter((s) => s.id !== id),
              scheduleRunsById: restRuns,
            };
          });
        }
        return deleted;
      },

      async pauseSchedule(id, reason = null) {
        set({ error: null });
        const updated = await client.pauseSchedule(id, reason ?? null);
        set((state) => ({
          schedules: state.schedules.map((s) => (s.id === id ? updated : s)),
        }));
        return updated;
      },

      async resumeSchedule(id) {
        set({ error: null });
        const updated = await client.resumeSchedule(id);
        set((state) => ({
          schedules: state.schedules.map((s) => (s.id === id ? updated : s)),
        }));
        return updated;
      },

      async runScheduleNow(id) {
        set({ error: null });
        const run = await client.runScheduleNow(id);
        set((state) => {
          const prev = state.scheduleRunsById[id] ?? [];
          return {
            scheduleRunsById: {
              ...state.scheduleRunsById,
              [id]: [run, ...prev.filter((r) => r.id !== run.id)],
            },
          };
        });
        await get().loadSchedules(get().activeProjectId);
        return run;
      },

      async loadScheduleRuns(scheduleId, limit = 50) {
        try {
          const runs = await client.listScheduleRuns(scheduleId, limit ?? 50);
          set((state) => ({
            scheduleRunsById: {
              ...state.scheduleRunsById,
              [scheduleId]: runs,
            },
          }));
          return runs;
        } catch (err) {
          set({ error: formatError(err) });
          return get().scheduleRunsById[scheduleId] ?? [];
        }
      },

      async loadProjectHooks(projectId) {
        const pid = projectId ?? get().activeProjectId;
        set({ hooksLoading: true });
        try {
          const projectHooks = await client.listProjectHooks(pid);
          set({ projectHooks, hooksLoading: false });
          return projectHooks;
        } catch (err) {
          set({ hooksLoading: false, error: formatError(err) });
          return get().projectHooks;
        }
      },

      async approveHooksDir(projectId, dirPath) {
        set({ error: null });
        const updated = await client.approveHooksDir(projectId, dirPath);
        set((state) => ({
          projectHooks: state.projectHooks.map((h) => (h.dirPath === dirPath ? updated : h)),
        }));
        return updated;
      },

      async revokeHooksDir(projectId, dirPath) {
        set({ error: null });
        const revoked = await client.revokeHooksDir(projectId, dirPath);
        await get().loadProjectHooks(projectId);
        return revoked;
      },

      async runDiagnostics(projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        set({ diagnosticsLoading: true, error: null });
        try {
          const diagnosticsReport = await client.runDiagnostics(pid);
          set({ diagnosticsReport, diagnosticsLoading: false });
          return diagnosticsReport;
        } catch (err) {
          set({ diagnosticsLoading: false, error: formatError(err) });
          throw err;
        }
      },

      async runStorageGc() {
        set({ error: null });
        const report = await client.runStorageGc();
        set({ lastGcReport: report });
        await get().runDiagnostics(get().activeProjectId);
        return report;
      },

      async runSecretScrub() {
        set({ error: null });
        const report = await client.runSecretScrub();
        set({ lastScrubReport: report });
        await get().runDiagnostics(get().activeProjectId);
        return report;
      },

      async loadTrajectoryTelemetry() {
        const [trajectoryConfig, trajectoryStats] = await Promise.all([
          client.getTrajectoryConfig(),
          client.getTrajectoryStats(),
        ]);
        set({ trajectoryConfig, trajectoryStats });
      },

      async updateTrajectoryConfig(config) {
        const updated = await client.setTrajectoryConfig(config);
        set({ trajectoryConfig: updated });
        return updated;
      },

      async exportTrajectoriesJsonl(projectId = null) {
        return client.exportTrajectoriesJsonl(projectId);
      },

      async clearTrajectories() {
        const deleted = await client.clearTrajectories();
        const trajectoryStats = await client.getTrajectoryStats();
        set({ trajectoryStats });
        return deleted;
      },

      async loadDesktopPreferences() {
        const seq = ++desktopPrefsSeq;
        const desktopPreferences = await client.getDesktopPreferences();
        if (seq === desktopPrefsSeq) {
          set({ desktopPreferences });
        }
        return desktopPreferences;
      },

      async updateDesktopPreferences(preferences) {
        const seq = ++desktopPrefsSeq;
        set({
          error: null,
          desktopPreferences: {
            notificationsEnabled: preferences.notificationsEnabled,
            trayEnabled: preferences.trayEnabled,
            quickLauncherShortcut: preferences.quickLauncherShortcut ?? null,
          },
        });
        const updated = await client.updateDesktopPreferences(preferences);
        if (seq === desktopPrefsSeq) {
          set({ desktopPreferences: updated });
        }
        return updated;
      },

      async checkForUpdates() {
        set({ error: null, updateInstallError: null });
        const result = await client.checkForUpdates();
        set({ updateCheckResult: result });
        return result;
      },

      async checkForUpdatesSilent() {
        try {
          const result = await client.checkForUpdates();
          if (result.status === "available") {
            set({ updateCheckResult: result });
          }
          return result;
        } catch {
          return null;
        }
      },

      handleUpdateProgressEvent(event) {
        if (event.stage === "downloading" || event.stage === "installing") {
          set({
            updateProgress: event,
            updateInstalling: true,
            updateInstallError: null,
          });
          return;
        }
        if (event.stage === "installed") {
          set({
            updateProgress: event,
            updateInstalling: false,
            updateInstalledVersion: event.version,
            updateInstallError: null,
          });
          return;
        }
        if (event.stage === "error") {
          set({
            updateProgress: event,
            updateInstalling: false,
            updateInstallError: event.message,
          });
        }
      },

      async installAvailableUpdate() {
        if (get().updateInstalling) {
          return null;
        }
        set({
          updateInstalling: true,
          updateInstallError: null,
          updateProgress: {
            stage: "downloading",
            downloadedBytes: 0,
            totalBytes: null,
            percent: null,
          },
        });
        try {
          const result = await client.installAvailableUpdate();
          if (result.installed) {
            const installedVersion =
              result.version ?? get().updateCheckResult?.latestVersion ?? null;
            set({
              updateInstalling: false,
              updateInstalledVersion: installedVersion,
              updateInstallError: null,
              updateProgress: installedVersion
                ? {
                    stage: "installed",
                    version: installedVersion,
                    restartRequired: result.restartRequired,
                  }
                : null,
            });
          } else {
            set({
              updateInstalling: false,
              updateProgress: null,
              updateInstallError: result.message ?? null,
            });
          }
          return result;
        } catch (err) {
          const message = formatError(err);
          set({
            updateInstalling: false,
            updateInstallError: message,
            updateProgress: { stage: "error", message },
          });
          return null;
        }
      },

      async relaunchApp() {
        try {
          await client.relaunchApp();
        } catch (err) {
          set({ updateInstallError: formatError(err) });
        }
      },

      async finishStartup() {
        try {
          await client.finishStartup();
        } catch {
          // Startup reveal also has a Rust-side fallback timer.
        }
      },

      dismissUpdateBanner(version) {
        set({ updateDismissedVersion: version });
      },

      async loadWebSearchConfig() {
        const webSearchConfig = await client.getWebSearchConfig();
        set({ webSearchConfig });
        return webSearchConfig;
      },

      async saveWebSearchConfig(input) {
        set({ error: null });
        const webSearchConfig = await client.saveWebSearchConfig(input);
        set({ webSearchConfig });
        return webSearchConfig;
      },

      async loadSubagentRoleRoutes() {
        const subagentRoleRoutes = await client.getSubagentRoleRoutes();
        set({ subagentRoleRoutes });
        return subagentRoleRoutes;
      },

      async saveSubagentRoleRoutes(input) {
        set({ error: null });
        const subagentRoleRoutes = await client.saveSubagentRoleRoutes(input);
        set({ subagentRoleRoutes });
        return subagentRoleRoutes;
      },

      setNewAgentModalOpen(open) {
        set({ newAgentModalOpen: open });
      },

      async setSplitSessionId(sessionId) {
        if (!sessionId || sessionId === get().activeSessionId) {
          set({ splitSessionId: null });
          return;
        }
        set({ splitSessionId: sessionId });
        if (!get().transcriptsBySession[sessionId]) {
          try {
            const transcript = await client.loadSessionTranscript(sessionId);
            const evicted: string[] = [];
            set((state) => {
              const { patch, evictedIds } = applyTranscriptLru(state, sessionId, transcript, {
                splitSessionId: sessionId,
              });
              evicted.push(...evictedIds);
              return {
                ...patch,
                plansBySession: {
                  ...(patch.plansBySession ?? state.plansBySession),
                  [sessionId]: transcript.plans,
                },
                todosBySession: {
                  ...(patch.todosBySession ?? state.todosBySession),
                  [sessionId]: transcript.todos,
                },
              };
            });
            for (const id of evicted) {
              cleanupSessionSideEffects(id);
            }
          } catch {
            // Keep split pane resilient if transcript load fails transiently.
          }
        } else {
          touchTranscriptLru(sessionId, { splitSessionId: sessionId });
        }
      },

      async createAgentSession(input, selectCreated = true) {
        set({ error: null });
        try {
          const created = await client.createAgentSession(input);
          const list = await client.listSessions(created.projectId);
          set((state) => ({
            sessionsByProject: {
              ...state.sessionsByProject,
              [created.projectId]: list,
            },
            newAgentModalOpen: false,
          }));
          if (created.workspaceMode === "worktree") {
            void get().refreshWorktreeStatus(created.id);
          }
          if (selectCreated) {
            await get().selectSession(created.id, created.projectId);
          }
          return created;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async sendSessionMail(input) {
        set({ error: null });
        try {
          const response = await client.sendSessionMail(input);
          const list = await client.listSessions(input.projectId).catch(() => null);
          if (list) {
            set((state) => ({
              sessionsByProject: {
                ...state.sessionsByProject,
                [input.projectId]: list,
              },
            }));
          }
          return response;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async refreshWorktreeStatus(sessionId) {
        try {
          const status = await client.getSessionWorktreeStatus(sessionId);
          set((state) => ({
            worktreeStatusBySession: {
              ...state.worktreeStatusBySession,
              [sessionId]: status,
            },
          }));
          return status;
        } catch {
          set((state) => ({
            worktreeStatusBySession: {
              ...state.worktreeStatusBySession,
              [sessionId]: null,
            },
          }));
          return null;
        }
      },

      async applySessionWorktree(sessionId) {
        set({ error: null });
        try {
          const outcome = await client.applySessionWorktree(sessionId);
          void get().refreshWorktreeStatus(sessionId);
          return outcome;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async discardSessionWorktree(sessionId) {
        set({ error: null });
        try {
          const updated = await client.discardSessionWorktree(sessionId);
          set((state) => {
            const list = state.sessionsByProject[updated.projectId] ?? [];
            return {
              sessionsByProject: {
                ...state.sessionsByProject,
                [updated.projectId]: list.map((s) => (s.id === updated.id ? updated : s)),
              },
              worktreeStatusBySession: {
                ...state.worktreeStatusBySession,
                [sessionId]: null,
              },
            };
          });
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async pruneOrphanWorktrees() {
        set({ error: null });
        const removed = await client.pruneOrphanWorktrees();
        await get().runDiagnostics(get().activeProjectId);
        return removed;
      },

      handleBackgroundTurnEvent(payload) {
        const { sessionId, event } = payload;
        if (foregroundActiveSessions.has(sessionId)) {
          return;
        }

        if (!liveStreamStore.getState().streamingBySession[sessionId]?.turnActive) {
          liveStreamStore.getState().patchSessionStream(sessionId, (current) => ({
            ...current,
            turnActive: true,
            startedAtMs: current.startedAtMs ?? Date.now(),
            errorMessage: null,
          }));
          set((state) => {
            const nextActive = setFlagInRecord(state.activeStreamingSessionIds, sessionId, true);
            const hasErr = Boolean(state.streamErrorBySession[sessionId]);
            if (nextActive === state.activeStreamingSessionIds && !hasErr) {
              return {};
            }
            return {
              activeStreamingSessionIds: nextActive,
              ...(hasErr
                ? {
                    streamErrorBySession: {
                      ...state.streamErrorBySession,
                      [sessionId]: null,
                    },
                  }
                : {}),
            };
          });
        }

        if (event.type === "text-delta") {
          getOrCreateBackgroundStreamBuffer(sessionId).pushText(event.text);
          return;
        }
        if (event.type === "reasoning-delta") {
          getOrCreateBackgroundStreamBuffer(sessionId).pushReasoning(event.text);
          return;
        }

        backgroundStreamBuffers.get(sessionId)?.flush();
        applyNonDeltaTurnEvent(sessionId, event);
      },

      handleSessionStateChanged(payload) {
        const { sessionId, projectId, agentState, unreadMailCount, updatedAtMs } = payload;
        const isForeground = foregroundActiveSessions.has(sessionId);
        const list = get().sessionsByProject[projectId] ?? [];
        const existingSession = list.find((s) => s.id === sessionId);

        if (!existingSession) {
          void client
            .listSessions(projectId)
            .then((fresh) => {
              set((state) => ({
                sessionsByProject: {
                  ...state.sessionsByProject,
                  [projectId]: fresh,
                },
              }));
            })
            .catch(() => {});
        } else {
          set((state) => ({
            sessionsByProject: {
              ...state.sessionsByProject,
              [projectId]: (state.sessionsByProject[projectId] ?? []).map((s) =>
                s.id === sessionId
                  ? {
                      ...s,
                      agentState,
                      unreadMailCount,
                      ...(updatedAtMs !== undefined ? { updatedAtMs } : {}),
                    }
                  : s,
              ),
            },
            pendingInterruptBySession:
              agentState !== "waiting-human" && state.pendingInterruptBySession[sessionId]
                ? { ...state.pendingInterruptBySession, [sessionId]: null }
                : state.pendingInterruptBySession,
          }));
        }

        if (isForeground) {
          return;
        }

        if (agentState === "working") {
          const alreadyStreaming = Boolean(
            liveStreamStore.getState().streamingBySession[sessionId]?.turnActive,
          );
          if (!alreadyStreaming) {
            liveStreamStore.getState().startSessionStream(sessionId);
            set((state) => ({
              subagentsBySession: {
                ...state.subagentsBySession,
                [sessionId]: [],
              },
              activeStreamingSessionIds: setFlagInRecord(
                state.activeStreamingSessionIds,
                sessionId,
                true,
              ),
              ...(state.streamErrorBySession[sessionId]
                ? {
                    streamErrorBySession: {
                      ...state.streamErrorBySession,
                      [sessionId]: null,
                    },
                  }
                : {}),
            }));
          }
          return;
        }

        if (agentState === "idle" || agentState === "error") {
          disposeBackgroundStreamBuffer(sessionId);
          const recentlyCompletedForeground =
            Date.now() - (foregroundCompletedAt.get(sessionId) ?? 0) < 2_000;
          const isVisible =
            get().activeSessionId === sessionId || get().splitSessionId === sessionId;

          if (isVisible && !recentlyCompletedForeground) {
            void client
              .loadSessionTranscript(sessionId)
              .then((transcript) => {
                const prevError =
                  agentState === "error"
                    ? (liveStreamStore.getState().streamingBySession[sessionId]?.errorMessage ??
                      null)
                    : null;
                liveStreamStore.getState().clearSessionLiveState(sessionId, {
                  preserveErrorMessage: prevError,
                });
                const evictedAfterBg: string[] = [];
                set((state) => {
                  const { patch, evictedIds } = applyTranscriptLru(state, sessionId, transcript);
                  evictedAfterBg.push(...evictedIds);
                  const baseErrors = patch.streamErrorBySession ?? state.streamErrorBySession;
                  return {
                    ...patch,
                    plansBySession: {
                      ...(patch.plansBySession ?? state.plansBySession),
                      [sessionId]: transcript.plans,
                    },
                    todosBySession: {
                      ...(patch.todosBySession ?? state.todosBySession),
                      [sessionId]: transcript.todos,
                    },
                    activeStreamingSessionIds: setFlagInRecord(
                      state.activeStreamingSessionIds,
                      sessionId,
                      false,
                    ),
                    ...(prevError !== (baseErrors[sessionId] ?? null)
                      ? {
                          streamErrorBySession: {
                            ...baseErrors,
                            [sessionId]: prevError,
                          },
                        }
                      : {}),
                  };
                });
                for (const id of evictedAfterBg) {
                  cleanupSessionSideEffects(id);
                }
              })
              .catch(() => {
                liveStreamStore.getState().patchSessionStream(sessionId, (current) => ({
                  ...current,
                  turnActive: false,
                  startedAtMs: null,
                }));
                set((state) => ({
                  activeStreamingSessionIds: setFlagInRecord(
                    state.activeStreamingSessionIds,
                    sessionId,
                    false,
                  ),
                }));
              });
          } else if (!recentlyCompletedForeground) {
            const prevError =
              agentState === "error"
                ? (liveStreamStore.getState().streamingBySession[sessionId]?.errorMessage ?? null)
                : null;
            liveStreamStore.getState().clearSessionLiveState(sessionId, {
              preserveErrorMessage: prevError,
            });
            set((state) => {
              const nextTranscripts = { ...state.transcriptsBySession };
              delete nextTranscripts[sessionId];
              return {
                transcriptsBySession: nextTranscripts,
                transcriptLruOrder: state.transcriptLruOrder.filter((id) => id !== sessionId),
                activeStreamingSessionIds: setFlagInRecord(
                  state.activeStreamingSessionIds,
                  sessionId,
                  false,
                ),
                ...(prevError !== (state.streamErrorBySession[sessionId] ?? null)
                  ? {
                      streamErrorBySession: {
                        ...state.streamErrorBySession,
                        [sessionId]: prevError,
                      },
                    }
                  : {}),
              };
            });
          }
        }
      },

      handleMailboxUpdated(payload) {
        const { projectId, toSessionId, unreadMailCount } = payload;
        set((state) => ({
          sessionsByProject: {
            ...state.sessionsByProject,
            [projectId]: (state.sessionsByProject[projectId] ?? []).map((s) =>
              s.id === toSessionId ? { ...s, unreadMailCount } : s,
            ),
          },
        }));
      },

      handleSessionInterruptRequested(payload) {
        const { sessionId, projectId, request } = payload;
        set((state) => ({
          pendingInterruptBySession: {
            ...state.pendingInterruptBySession,
            [sessionId]: request,
          },
          sessionsByProject: {
            ...state.sessionsByProject,
            [projectId]: (state.sessionsByProject[projectId] ?? []).map((s) =>
              s.id === sessionId ? { ...s, agentState: "waiting-human" } : s,
            ),
          },
        }));
      },

      openReflexes() {
        set({ reflexesOpen: true });
        void get().loadReflexes(get().activeProjectId);
      },

      closeReflexes() {
        set({ reflexesOpen: false, reflexCompileDraft: null });
      },

      async loadReflexes(projectId) {
        const targetProject = projectId === undefined ? get().activeProjectId : projectId;
        set({ reflexesLoading: true });
        try {
          const list = await client.listReflexes(targetProject);
          set({ reflexes: list, reflexesLoading: false });
        } catch (err) {
          set({ reflexesLoading: false, error: formatError(err) });
        }
      },

      async compileSessionToReflex(sessionId) {
        const targetId = sessionId ?? get().activeSessionId;
        if (!targetId) {
          set({ error: "Open a conversation with executed steps to compile a Reflex." });
          return null;
        }
        set({ error: null });
        try {
          const draft = await client.compileReflexFromSession(targetId);
          set({ reflexCompileDraft: draft, reflexesOpen: true });
          void get().loadReflexes(draft.projectId);
          return draft;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      dismissReflexCompileDraft() {
        set({ reflexCompileDraft: null });
      },

      async saveReflex(input) {
        set({ error: null });
        try {
          const saved = await client.saveReflex(input);
          set((state) => {
            const filtered = state.reflexes.filter((r) => r.id !== saved.id);
            return {
              reflexes: [saved, ...filtered],
              reflexCompileDraft: null,
            };
          });
          return saved;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async deleteReflex(id) {
        set({ error: null });
        try {
          const removed = await client.deleteReflex(id);
          if (removed) {
            set((state) => {
              const nextRuns = { ...state.reflexRunsById };
              delete nextRuns[id];
              return {
                reflexes: state.reflexes.filter((r) => r.id !== id),
                reflexRunsById: nextRuns,
                liveReflexRun: state.liveReflexRun?.reflexId === id ? null : state.liveReflexRun,
              };
            });
          }
          return removed;
        } catch (err) {
          set({ error: formatError(err) });
          return false;
        }
      },

      async runReflex(reflexId, paramValues = {}) {
        const reflex = get().reflexes.find((r) => r.id === reflexId);
        const model = get().selectedModel;
        const initialSteps: LiveReflexStepProgress[] = (reflex?.steps ?? []).map((step) => ({
          stepId: step.id,
          label: step.label,
          toolName: step.toolName,
          status: "pending",
          durationMs: 0,
          tokensUsed: 0,
          healed: false,
          healReason: null,
          assertionSummary: "",
          outputPreview: "",
          error: null,
        }));
        set({
          error: null,
          liveReflexRun: {
            runId: null,
            reflexId,
            reflexName: reflex?.name ?? "Reflex",
            running: true,
            totalSteps: initialSteps.length,
            steps: initialSteps,
            completedRun: null,
          },
        });
        try {
          const run = await client.runReflex({
            reflexId,
            paramValues,
            healRoute: model
              ? {
                  providerId: model.providerId,
                  modelId: model.modelId,
                  credentialKind: model.credentialKind,
                  credentialId: model.credentialId ?? null,
                }
              : null,
          });
          const mappedSteps: LiveReflexStepProgress[] = run.stepResults.map(
            (res: ReflexStepResult_Serialize) => ({
              stepId: res.stepId,
              label: res.label,
              toolName: res.toolName,
              status: res.status,
              durationMs: res.durationMs,
              tokensUsed: res.tokensUsed,
              healed: res.healed,
              healReason: res.healReason ?? null,
              assertionSummary: res.assertionSummary,
              outputPreview: res.outputPreview,
              error: res.error ?? null,
            }),
          );
          set((state) => ({
            liveReflexRun: {
              runId: run.id,
              reflexId: run.reflexId,
              reflexName: reflex?.name ?? state.liveReflexRun?.reflexName ?? "Reflex",
              running: false,
              totalSteps: mappedSteps.length,
              steps: mappedSteps,
              completedRun: run,
            },
            reflexRunsById: {
              ...state.reflexRunsById,
              [reflexId]: [
                run,
                ...(state.reflexRunsById[reflexId] ?? []).filter((r) => r.id !== run.id),
              ],
            },
          }));
          void get().loadReflexes(get().activeProjectId);
          if (run.patchProposalId) {
            void get().loadPendingReviews();
          }
          return run;
        } catch (err) {
          const msg = formatError(err);
          set((state) => ({
            error: msg,
            liveReflexRun: state.liveReflexRun ? { ...state.liveReflexRun, running: false } : null,
          }));
          return null;
        }
      },

      async cancelReflexRun(runId) {
        try {
          return await client.cancelReflexRun(runId);
        } catch {
          return false;
        }
      },

      async loadReflexRuns(reflexId, limit = 20) {
        try {
          const runs = await client.listReflexRuns(reflexId, limit);
          set((state) => ({
            reflexRunsById: {
              ...state.reflexRunsById,
              [reflexId]: runs,
            },
          }));
        } catch {
          // Non-fatal history refresh.
        }
      },

      handleReflexRunEvent(event) {
        set((state) => {
          const prev = state.liveReflexRun;
          if (event.type === "run-started") {
            const reflex = state.reflexes.find((r) => r.id === event.reflexId);
            const steps: LiveReflexStepProgress[] = (reflex?.steps ?? []).map((step) => ({
              stepId: step.id,
              label: step.label,
              toolName: step.toolName,
              status: "pending",
              durationMs: 0,
              tokensUsed: 0,
              healed: false,
              healReason: null,
              assertionSummary: "",
              outputPreview: "",
              error: null,
            }));
            return {
              liveReflexRun: {
                runId: event.runId,
                reflexId: event.reflexId,
                reflexName: event.reflexName,
                running: true,
                totalSteps: event.totalSteps,
                steps,
                completedRun: null,
              },
            };
          }
          if (!prev) {
            return {};
          }
          if (event.type !== "run-completed" && prev.runId && prev.runId !== event.runId) {
            return {};
          }
          if (event.type === "step-started") {
            const nextSteps = [...prev.steps];
            const idx = event.stepIndex;
            const entry: LiveReflexStepProgress = nextSteps[idx]
              ? { ...nextSteps[idx], status: "running" }
              : {
                  stepId: event.stepId,
                  label: event.label,
                  toolName: event.toolName,
                  status: "running",
                  durationMs: 0,
                  tokensUsed: 0,
                  healed: false,
                  healReason: null,
                  assertionSummary: "",
                  outputPreview: "",
                  error: null,
                };
            nextSteps[idx] = entry;
            return { liveReflexRun: { ...prev, runId: event.runId, steps: nextSteps } };
          }
          if (event.type === "healing-started") {
            const nextSteps = [...prev.steps];
            const idx = event.stepIndex;
            if (nextSteps[idx]) {
              nextSteps[idx] = {
                ...nextSteps[idx],
                status: "healing",
                error: event.failureReason,
              };
            }
            return { liveReflexRun: { ...prev, runId: event.runId, steps: nextSteps } };
          }
          if (event.type === "healing-finished") {
            const nextSteps = [...prev.steps];
            const idx = event.stepIndex;
            if (nextSteps[idx]) {
              nextSteps[idx] = {
                ...nextSteps[idx],
                status: event.succeeded ? "healed" : "failed",
                healed: event.succeeded,
                healReason: event.healReason,
                tokensUsed: event.tokensUsed,
              };
            }
            return { liveReflexRun: { ...prev, runId: event.runId, steps: nextSteps } };
          }
          if (event.type === "step-finished") {
            const nextSteps = [...prev.steps];
            const res = event.result;
            nextSteps[event.stepIndex] = {
              stepId: res.stepId,
              label: res.label,
              toolName: res.toolName,
              status: res.status,
              durationMs: res.durationMs,
              tokensUsed: res.tokensUsed,
              healed: res.healed,
              healReason: res.healReason ?? null,
              assertionSummary: res.assertionSummary,
              outputPreview: res.outputPreview,
              error: res.error ?? null,
            };
            return { liveReflexRun: { ...prev, runId: event.runId, steps: nextSteps } };
          }
          if (event.type === "run-completed") {
            const run = event.run;
            const mapped: LiveReflexStepProgress[] = run.stepResults.map((res) => ({
              stepId: res.stepId,
              label: res.label,
              toolName: res.toolName,
              status: res.status,
              durationMs: res.durationMs,
              tokensUsed: res.tokensUsed,
              healed: res.healed,
              healReason: res.healReason ?? null,
              assertionSummary: res.assertionSummary,
              outputPreview: res.outputPreview,
              error: res.error ?? null,
            }));
            return {
              liveReflexRun: {
                runId: run.id,
                reflexId: run.reflexId,
                reflexName: prev.reflexName,
                running: false,
                totalSteps: mapped.length,
                steps: mapped,
                completedRun: {
                  ...run,
                  patchProposalId: run.patchProposalId ?? null,
                  finishedAtMs: run.finishedAtMs ?? null,
                  paramValues: Object.fromEntries(
                    Object.entries(run.paramValues).map(([k, v]) => [k, v ?? ""]),
                  ),
                  stepResults: run.stepResults.map((r) => ({
                    ...r,
                    healReason: r.healReason ?? null,
                    repairedArgumentsJson: r.repairedArgumentsJson ?? null,
                    error: r.error ?? null,
                  })),
                },
              },
            };
          }
          return {};
        });
      },

      openArena(initialPrompt) {
        set((state) => ({
          arenaOpen: true,
          arenaInitialPrompt:
            initialPrompt !== undefined ? initialPrompt : state.arenaInitialPrompt,
        }));
        if (get().executionModes.length === 0) {
          void get().loadExecutionModes();
        }
        void get().loadArenaDefaults(get().activeProjectId);
      },

      closeArena() {
        set({ arenaOpen: false });
      },

      async loadExecutionModes() {
        try {
          const modes = await client.listExecutionModes();
          set({ executionModes: modes });
        } catch (err) {
          set({ error: formatError(err) });
        }
      },

      async loadArenaDefaults(projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        try {
          const defaults = await client.getArenaDefaults(pid);
          set({ arenaDefaults: defaults });
          return defaults;
        } catch {
          return null;
        }
      },

      async saveArenaDefaults(config, projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        try {
          const saved = await client.saveArenaDefaults(pid ?? null, config);
          set({ arenaDefaults: saved });
          return saved;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async launchQuickArena(prompt) {
        const trimmed = prompt.trim();
        if (!trimmed) {
          get().openArena("");
          return null;
        }
        const state = get();
        const available = getAvailableCatalogModels(
          state.catalogModels,
          state.providerStatuses,
          state.subscriptionsOverview,
          state.credentialAccounts,
          state.localDiscoveries,
        );
        const visible = getVisibleCatalogModels(available, state.modelVisibility);
        const selectable = visible.length > 0 ? visible : available;
        if (selectable.length === 0) {
          get().openArena(trimmed);
          return null;
        }
        const defaults =
          state.arenaDefaults ?? (await get().loadArenaDefaults(state.activeProjectId));
        const lineup = resolveDefaultArenaLineup(selectable, state.selectedModel, defaults);
        if (!lineup || lineup.contenders.length < 2) {
          get().openArena(trimmed);
          return null;
        }
        const activeProject = state.projects.find((p) => p.id === state.activeProjectId) ?? null;
        const isolation: IsolationLevel =
          (activeProject?.roots.length ?? 0) > 0 ? "overlay-cow" : "shared-read-only";
        return get().runArena({
          prompt: trimmed,
          isolation,
          contenders: lineup.contenders.map(modelToContenderSpec),
          verifyCommand: isolation === "overlay-cow" ? lineup.verifyCommand : null,
          autoGraft: isolation === "overlay-cow" ? lineup.autoGraft : false,
          judge: modelToContenderSpec(lineup.judge),
          saveAsDefaults: false,
        });
      },

      async runArena(input) {
        const projectId = get().activeProjectId;
        let sessionId = input.targetSessionId ?? null;
        if (!sessionId) {
          const title = buildArenaSessionTitle(input.prompt);
          const created = await get().createSession(title, projectId);
          if (!created) {
            return null;
          }
          sessionId = created.id;
          set({ arenaOpen: false });
        } else {
          set({ arenaOpen: false });
        }

        if (input.saveAsDefaults) {
          void get().saveArenaDefaults(
            {
              contenders: input.contenders,
              judge: input.judge ?? input.contenders[0] ?? null,
              autoGraft: input.autoGraft ?? true,
              defaultVerifyCommand: input.verifyCommand ?? null,
            },
            projectId,
          );
        }

        const initialProgress: ModeProgressEvent_Deserialize = {
          modeId: "arena",
          runId: "",
          phase: "racing",
          isolation: input.isolation,
          lanes: input.contenders.map((c, idx) => ({
            laneId: `lane-${idx + 1}`,
            label: c.label || c.modelId,
            providerId: c.providerId,
            modelId: c.modelId,
            status: "pending",
            currentActivity: "Starting…",
            filesTouched: 0,
            addedLines: 0,
            removedLines: 0,
            verifyPassed: null,
            lspErrors: null,
            elapsedMs: 0,
            inputTokens: 0,
            outputTokens: 0,
            costUsd: null,
            previewText: "",
            error: null,
          })),
          summary: null,
        };

        liveStreamStore.getState().setArenaLiveProgress(sessionId, initialProgress);
        set((state) => ({
          arenaRunning: true,
          arenaRunningSessionId: sessionId,
          arenaCancellingSessionId: null,
          arenaRun: null,
          arenaAppliedNotice: null,
          arenaGraftStatus: null,
          error: null,
          arenaGraftStatusBySession: {
            ...state.arenaGraftStatusBySession,
            [sessionId]: null,
          },
          arenaAppliedNoticeBySession: {
            ...state.arenaAppliedNoticeBySession,
            [sessionId]: null,
          },
          arenaPanelDismissedBySession: {
            ...state.arenaPanelDismissedBySession,
            [sessionId]: false,
          },
        }));

        try {
          const run = await client.runArena({
            projectId,
            sessionId,
            prompt: input.prompt,
            isolation: input.isolation,
            contenders: input.contenders,
            verifyCommand: input.verifyCommand ?? null,
            autoGraft: input.autoGraft ?? false,
            judge: input.judge ?? null,
          });
          set((state) => ({
            arenaRunning: false,
            arenaRunningSessionId:
              state.arenaRunningSessionId === sessionId ? null : state.arenaRunningSessionId,
            arenaCancellingSessionId:
              state.arenaCancellingSessionId === sessionId ? null : state.arenaCancellingSessionId,
            arenaGraftStatus: null,
            arenaGraftStatusBySession: {
              ...state.arenaGraftStatusBySession,
              [sessionId]: null,
            },
            arenaRun: run,
            arenaRunsBySession: {
              ...state.arenaRunsBySession,
              [sessionId]: run,
            },
          }));
          await get().loadTranscript(sessionId);
          return run;
        } catch (err) {
          set((state) => ({
            arenaRunning: false,
            arenaRunningSessionId:
              state.arenaRunningSessionId === sessionId ? null : state.arenaRunningSessionId,
            arenaCancellingSessionId:
              state.arenaCancellingSessionId === sessionId ? null : state.arenaCancellingSessionId,
            arenaGraftStatus: null,
            arenaGraftStatusBySession: {
              ...state.arenaGraftStatusBySession,
              [sessionId]: null,
            },
            error: formatError(err),
          }));
          return null;
        }
      },

      async cancelArenaRun(sessionId) {
        const targetSid = sessionId ?? get().arenaRunningSessionId ?? get().activeSessionId;
        const liveState = liveStreamStore.getState();
        const runId =
          (targetSid ? liveState.arenaLiveProgressBySession[targetSid]?.runId : undefined) ||
          (targetSid ? get().arenaRunsBySession[targetSid]?.runId : undefined) ||
          liveState.arenaLiveProgress?.runId ||
          get().arenaRun?.runId;
        if (!runId) return false;
        // Keep arenaRunningSessionId active until runArena resolves so the empty chat state never flashes.
        if (targetSid) {
          set({ arenaCancellingSessionId: targetSid });
        }
        try {
          return await client.cancelArenaRun(runId);
        } catch {
          set((state) => ({
            arenaCancellingSessionId:
              state.arenaCancellingSessionId === targetSid ? null : state.arenaCancellingSessionId,
          }));
          return false;
        }
      },

      async discardArenaRun(sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const targetRun =
          (targetSid ? get().arenaRunsBySession[targetSid] : undefined) ?? get().arenaRun;
        const liveState = liveStreamStore.getState();
        const runId =
          targetRun?.runId ||
          (targetSid ? liveState.arenaLiveProgressBySession[targetSid]?.runId : undefined) ||
          liveState.arenaLiveProgress?.runId;
        if (runId) {
          await client.discardArenaRun(runId).catch(() => false);
        }
        liveStreamStore.getState().clearArenaLiveProgress(targetSid);
        set((state) => {
          const nextRuns = { ...state.arenaRunsBySession };
          const nextGraft = { ...state.arenaGraftStatusBySession };
          const nextApplied = { ...state.arenaAppliedNoticeBySession };
          if (targetSid) {
            delete nextRuns[targetSid];
            delete nextGraft[targetSid];
            delete nextApplied[targetSid];
          }
          return {
            arenaRunning:
              targetSid && state.arenaRunningSessionId !== targetSid ? state.arenaRunning : false,
            arenaRunningSessionId:
              targetSid && state.arenaRunningSessionId === targetSid
                ? null
                : state.arenaRunningSessionId,
            arenaGrafting: false,
            arenaGraftStatus: null,
            arenaApplying: false,
            arenaRun: null,
            arenaAppliedNotice: null,
            arenaRunsBySession: nextRuns,
            arenaGraftStatusBySession: nextGraft,
            arenaAppliedNoticeBySession: nextApplied,
          };
        });
        if (targetSid) {
          await get().loadTranscript(targetSid);
        }
      },

      dismissInlineArenaPanel(sessionId) {
        set((state) => ({
          arenaPanelDismissedBySession: {
            ...state.arenaPanelDismissedBySession,
            [sessionId]: true,
          },
        }));
      },

      async applyArenaLane(laneId, sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = (targetSid ? get().arenaRunsBySession[targetSid] : undefined) ?? get().arenaRun;
        if (!run) return null;
        set({ arenaApplying: true, error: null });
        try {
          const outcome = await client.applyArenaLane(run.runId, laneId);
          const lane = outcome.run.lanes.find((l) => l.laneId === laneId);
          const notice = {
            label: lane?.label ?? laneId,
            files: outcome.appliedFiles,
          };
          set((state) => ({
            arenaApplying: false,
            arenaRun: outcome.run,
            arenaAppliedNotice: notice,
            arenaRunsBySession: {
              ...state.arenaRunsBySession,
              [run.sessionId]: outcome.run,
            },
            arenaAppliedNoticeBySession: {
              ...state.arenaAppliedNoticeBySession,
              [run.sessionId]: notice,
            },
          }));
          await Promise.all([
            get().loadTranscript(run.sessionId),
            get().loadCheckpoints(run.sessionId),
          ]);
          return outcome;
        } catch (err) {
          set({ arenaApplying: false, error: formatError(err) });
          return null;
        }
      },

      async graftArenaLanes(judge, instructions, sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = (targetSid ? get().arenaRunsBySession[targetSid] : undefined) ?? get().arenaRun;
        if (!run) return null;
        const statusMsg = `Preparing diffs for ${judge.label || judge.modelId}…`;
        set((state) => ({
          arenaGrafting: true,
          arenaGraftStatus: statusMsg,
          arenaGraftStatusBySession: {
            ...state.arenaGraftStatusBySession,
            [run.sessionId]: statusMsg,
          },
          error: null,
        }));
        try {
          const updated = await client.graftArenaLanes({
            runId: run.runId,
            judge,
            instructions: instructions?.trim() ? instructions.trim() : null,
          });
          set((state) => ({
            arenaGrafting: false,
            arenaGraftStatus: null,
            arenaRun: updated,
            arenaRunsBySession: {
              ...state.arenaRunsBySession,
              [run.sessionId]: updated,
            },
            arenaGraftStatusBySession: {
              ...state.arenaGraftStatusBySession,
              [run.sessionId]: null,
            },
          }));
          return updated;
        } catch (err) {
          set((state) => ({
            arenaGrafting: false,
            arenaGraftStatus: null,
            arenaGraftStatusBySession: {
              ...state.arenaGraftStatusBySession,
              [run.sessionId]: null,
            },
            error: formatError(err),
          }));
          return null;
        }
      },

      async applyArenaGraft(sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = (targetSid ? get().arenaRunsBySession[targetSid] : undefined) ?? get().arenaRun;
        if (!run) return null;
        set({ arenaApplying: true, error: null });
        try {
          const outcome = await client.applyArenaGraft(run.runId);
          const notice = {
            label: `Semantic Graft (${outcome.run.graftPreview?.judgeLabel ?? "Judge"})`,
            files: outcome.appliedFiles,
          };
          set((state) => ({
            arenaApplying: false,
            arenaRun: outcome.run,
            arenaAppliedNotice: notice,
            arenaRunsBySession: {
              ...state.arenaRunsBySession,
              [run.sessionId]: outcome.run,
            },
            arenaAppliedNoticeBySession: {
              ...state.arenaAppliedNoticeBySession,
              [run.sessionId]: notice,
            },
          }));
          await Promise.all([
            get().loadTranscript(run.sessionId),
            get().loadCheckpoints(run.sessionId),
          ]);
          return outcome;
        } catch (err) {
          set({ arenaApplying: false, error: formatError(err) });
          return null;
        }
      },

      openPersistent(initialGoal = "") {
        set({ persistentOpen: true, persistentInitialGoal: initialGoal, error: null });
        void get().loadPersistentDefaults();
      },

      closePersistent() {
        set({ persistentOpen: false });
      },

      async loadPersistentDefaults(projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        try {
          const defaults = await client.getPersistentDefaults(pid ?? null);
          set({ persistentDefaults: defaults });
          return defaults;
        } catch {
          return get().persistentDefaults;
        }
      },

      async savePersistentDefaults(config, projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        try {
          const saved = await client.savePersistentDefaults(pid ?? null, config);
          set({ persistentDefaults: saved });
          return saved;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async loadPersistentRunForSession(sessionId) {
        try {
          const run = await client.getPersistentRunBySession(sessionId);
          if (!run) {
            checkedNoPersistentSessions.add(sessionId);
          } else {
            checkedNoPersistentSessions.delete(sessionId);
          }
          set((state) => {
            if (!run) {
              if (!(sessionId in state.persistentRunsBySession)) return {};
              const next = { ...state.persistentRunsBySession };
              delete next[sessionId];
              return { persistentRunsBySession: next };
            }
            return {
              persistentRunsBySession: {
                ...state.persistentRunsBySession,
                [sessionId]: run,
              },
            };
          });
          return run;
        } catch {
          return get().persistentRunsBySession[sessionId] ?? null;
        }
      },

      async launchQuickPersistent(goal) {
        const trimmed = goal.trim();
        if (!trimmed) {
          get().openPersistent("");
          return null;
        }
        const state = get();
        const projectId = state.activeProjectId || GENERAL_PROJECT_ID;
        const defaults =
          (await get().loadPersistentDefaults(projectId)) ?? state.persistentDefaults;
        const activeProject = state.projects.find((p) => p.id === projectId);
        const hasWorkspace = Boolean(activeProject && activeProject.roots.length > 0);

        let modelSpec: ArenaContenderSpec_Deserialize | null = defaults?.model
          ? {
              label: defaults.model.label,
              providerId: defaults.model.providerId,
              modelId: defaults.model.modelId,
              credentialKind: defaults.model.credentialKind,
              credentialId: defaults.model.credentialId ?? null,
              reasoningEffort: defaults.model.reasoningEffort ?? null,
            }
          : null;

        if (!modelSpec) {
          const available = getAvailableCatalogModels(
            state.catalogModels,
            state.providerStatuses,
            state.subscriptionsOverview,
            state.credentialAccounts,
            state.localDiscoveries,
          );
          const visible = getVisibleCatalogModels(available, state.modelVisibility);
          const pool = visible.length > 0 ? visible : available;
          const chosen =
            (state.selectedModel &&
              pool.find(
                (m) =>
                  m.providerId === state.selectedModel?.providerId &&
                  m.modelId === state.selectedModel?.modelId &&
                  m.credentialKind === state.selectedModel?.credentialKind &&
                  (m.credentialId ?? null) === (state.selectedModel?.credentialId ?? null),
              )) ??
            pool[0];
          if (!chosen) {
            get().openPersistent(trimmed);
            set({ error: "Configure a model in Settings before launching Persistent mode." });
            return null;
          }
          modelSpec = {
            label: chosen.accountLabel
              ? `${chosen.displayName} · ${chosen.accountLabel}`
              : chosen.displayName,
            providerId: chosen.providerId,
            modelId: chosen.modelId,
            credentialKind: chosen.credentialKind,
            credentialId: chosen.credentialId ?? null,
            reasoningEffort: null,
          };
        }

        const shortTitle = `Persistent · ${trimmed.length > 42 ? `${trimmed.slice(0, 42).trim()}…` : trimmed}`;
        const dedicated = await get().createSession(shortTitle, projectId);
        if (!dedicated) return null;

        return get().startPersistentRun({
          goal: trimmed,
          doneCriteria: [],
          isolation: hasWorkspace ? (defaults?.isolation ?? "overlay-cow") : "shared-read-only",
          model: modelSpec,
          verifyCommand: defaults?.defaultVerifyCommand ?? null,
          deadlineSecs: defaults?.deadlineSecs ?? 3600,
          maxCycles: defaults?.maxCycles ?? 12,
          tokenBudget: defaults?.tokenBudget ?? null,
          costBudgetUsd: defaults?.costBudgetUsd ?? null,
          enableSelfAudit: defaults?.enableSelfAudit ?? true,
          enableNativeGpt63: defaults?.enableNativeGpt63 ?? true,
          saveAsDefaults: false,
          targetSessionId: dedicated.id,
        });
      },

      async startPersistentRun(input) {
        const projectId = get().activeProjectId || GENERAL_PROJECT_ID;
        let sessionId = input.targetSessionId ?? get().activeSessionId;
        if (!sessionId) {
          const shortTitle = `Persistent · ${input.goal.length > 42 ? `${input.goal.slice(0, 42).trim()}…` : input.goal}`;
          const created = await get().createSession(shortTitle, projectId);
          sessionId = created?.id ?? null;
        }
        if (!sessionId) {
          set({ error: "Unable to create a Persistent session." });
          return null;
        }
        if (input.saveAsDefaults) {
          void get().savePersistentDefaults(
            {
              model: input.model,
              deadlineSecs: input.deadlineSecs ?? 3600,
              maxCycles: input.maxCycles ?? 12,
              tokenBudget: input.tokenBudget ?? null,
              costBudgetUsd: input.costBudgetUsd ?? null,
              isolation: input.isolation,
              defaultVerifyCommand: input.verifyCommand ?? null,
              enableSelfAudit: input.enableSelfAudit ?? true,
              enableNativeGpt63: input.enableNativeGpt63 ?? true,
            },
            projectId,
          );
        }
        set({ persistentOpen: false, error: null });
        checkedNoPersistentSessions.delete(sessionId);
        try {
          const run = await client.startPersistentRun({
            projectId,
            sessionId,
            goal: input.goal,
            doneCriteria: input.doneCriteria ?? [],
            isolation: input.isolation,
            model: input.model,
            verifyCommand: input.verifyCommand ?? null,
            deadlineSecs: input.deadlineSecs ?? null,
            maxCycles: input.maxCycles ?? null,
            tokenBudget: input.tokenBudget ?? null,
            costBudgetUsd: input.costBudgetUsd ?? null,
            enableSelfAudit: input.enableSelfAudit ?? null,
            enableNativeGpt63: input.enableNativeGpt63 ?? null,
          });
          set((state) => ({
            persistentRunsBySession: {
              ...state.persistentRunsBySession,
              [sessionId]: run,
            },
            persistentAppliedNoticeBySession: {
              ...state.persistentAppliedNoticeBySession,
              [sessionId]: null,
            },
          }));
          await get().loadTranscript(sessionId);
          return run;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async pausePersistentRun(sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
        if (!run) return null;
        try {
          const updated = await client.pausePersistentRun(run.runId);
          set((state) => ({
            persistentRunsBySession: {
              ...state.persistentRunsBySession,
              [updated.sessionId]: updated,
            },
          }));
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async resumePersistentRun(sessionId, steerNote) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
        if (!run) return null;
        try {
          const updated = await client.resumePersistentRun(run.runId, steerNote ?? null);
          set((state) => ({
            persistentRunsBySession: {
              ...state.persistentRunsBySession,
              [updated.sessionId]: updated,
            },
          }));
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async steerPersistentRun(message, sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
        if (!run) return null;
        try {
          const updated = await client.steerPersistentRun(run.runId, message);
          set((state) => ({
            persistentRunsBySession: {
              ...state.persistentRunsBySession,
              [updated.sessionId]: updated,
            },
          }));
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async cancelPersistentRun(sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
        if (!run) return null;
        try {
          const updated = await client.cancelPersistentRun(run.runId);
          set((state) => ({
            persistentRunsBySession: {
              ...state.persistentRunsBySession,
              [updated.sessionId]: updated,
            },
          }));
          await get().loadTranscript(updated.sessionId);
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async applyPersistentRun(sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
        if (!run) return null;
        set({ persistentApplying: true, error: null });
        try {
          const outcome = await client.applyPersistentRun(run.runId);
          set((state) => ({
            persistentApplying: false,
            persistentRunsBySession: {
              ...state.persistentRunsBySession,
              [outcome.run.sessionId]: outcome.run,
            },
            persistentAppliedNoticeBySession: {
              ...state.persistentAppliedNoticeBySession,
              [outcome.run.sessionId]: { files: outcome.appliedFiles },
            },
          }));
          await Promise.all([
            get().loadTranscript(outcome.run.sessionId),
            get().loadCheckpoints(outcome.run.sessionId),
          ]);
          return outcome;
        } catch (err) {
          set({ persistentApplying: false, error: formatError(err) });
          return null;
        }
      },

      async discardPersistentRun(sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
        if (run) {
          await client.discardPersistentRun(run.runId).catch(() => false);
        }
        if (targetSid) {
          liveStreamStore.getState().clearPersistentLive(targetSid);
          set((state) => {
            const nextRuns = { ...state.persistentRunsBySession };
            const nextApplied = { ...state.persistentAppliedNoticeBySession };
            delete nextRuns[targetSid];
            delete nextApplied[targetSid];
            return {
              persistentRunsBySession: nextRuns,
              persistentAppliedNoticeBySession: nextApplied,
            };
          });
          await get().loadTranscript(targetSid);
        }
      },

      openSwarm(initialPrompt = "") {
        set({ swarmOpen: true, swarmInitialPrompt: initialPrompt, error: null });
        void get().loadSwarmDefaults();
      },

      closeSwarm() {
        set({ swarmOpen: false });
      },

      async loadSwarmDefaults(projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        try {
          const defaults = await client.getSwarmDefaults(pid ?? null);
          set({ swarmDefaults: defaults });
          return defaults;
        } catch {
          return get().swarmDefaults;
        }
      },

      async saveSwarmDefaults(config, projectId) {
        const pid = projectId !== undefined ? projectId : get().activeProjectId;
        try {
          const saved = await client.saveSwarmDefaults(pid ?? null, config);
          set({ swarmDefaults: saved });
          return saved;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async loadSwarmRunForSession(sessionId) {
        try {
          const run = await client.getSwarmRunBySession(sessionId);
          if (!run) {
            checkedNoSwarmSessions.add(sessionId);
          } else {
            checkedNoSwarmSessions.delete(sessionId);
          }
          set((state) => {
            if (!run) {
              if (!(sessionId in state.swarmRunsBySession)) return {};
              const next = { ...state.swarmRunsBySession };
              delete next[sessionId];
              return { swarmRunsBySession: next };
            }
            return {
              swarmRunsBySession: {
                ...state.swarmRunsBySession,
                [sessionId]: run,
              },
            };
          });
          return run;
        } catch {
          return get().swarmRunsBySession[sessionId] ?? null;
        }
      },

      async launchQuickSwarm(prompt) {
        const trimmed = prompt.trim();
        if (!trimmed) {
          get().openSwarm("");
          return null;
        }
        const state = get();
        const projectId = state.activeProjectId || GENERAL_PROJECT_ID;
        const defaults = (await get().loadSwarmDefaults(projectId)) ?? state.swarmDefaults;
        const activeProject = state.projects.find((p) => p.id === projectId);
        const hasWorkspace = Boolean(activeProject && activeProject.roots.length > 0);

        let coordinator: ArenaContenderSpec_Deserialize | null = defaults?.coordinator
          ? {
              label: defaults.coordinator.label,
              providerId: defaults.coordinator.providerId,
              modelId: defaults.coordinator.modelId,
              credentialKind: defaults.coordinator.credentialKind,
              credentialId: defaults.coordinator.credentialId ?? null,
              reasoningEffort: defaults.coordinator.reasoningEffort ?? null,
            }
          : null;

        if (!coordinator) {
          const available = getAvailableCatalogModels(
            state.catalogModels,
            state.providerStatuses,
            state.subscriptionsOverview,
            state.credentialAccounts,
            state.localDiscoveries,
          );
          const visible = getVisibleCatalogModels(available, state.modelVisibility);
          const pool = visible.length > 0 ? visible : available;
          const chosen =
            (state.selectedModel &&
              pool.find(
                (m) =>
                  m.providerId === state.selectedModel?.providerId &&
                  m.modelId === state.selectedModel?.modelId &&
                  m.credentialKind === state.selectedModel?.credentialKind &&
                  (m.credentialId ?? null) === (state.selectedModel?.credentialId ?? null),
              )) ??
            pool[0];
          if (!chosen) {
            get().openSwarm(trimmed);
            set({ error: "Configure a model in Settings before launching Swarm mode." });
            return null;
          }
          coordinator = {
            label: chosen.accountLabel
              ? `${chosen.displayName} · ${chosen.accountLabel}`
              : chosen.displayName,
            providerId: chosen.providerId,
            modelId: chosen.modelId,
            credentialKind: chosen.credentialKind,
            credentialId: chosen.credentialId ?? null,
            reasoningEffort: null,
          };
        }

        const shortTitle = `Swarm · ${trimmed.length > 44 ? `${trimmed.slice(0, 44).trim()}…` : trimmed}`;
        const dedicated = await get().createSession(shortTitle, projectId);
        if (!dedicated) return null;

        return get().runSwarm({
          prompt: trimmed,
          isolation: hasWorkspace ? (defaults?.isolation ?? "overlay-cow") : "shared-read-only",
          coordinator,
          workerModel: defaults?.workerModel
            ? {
                label: defaults.workerModel.label,
                providerId: defaults.workerModel.providerId,
                modelId: defaults.workerModel.modelId,
                credentialKind: defaults.workerModel.credentialKind,
                credentialId: defaults.workerModel.credentialId ?? null,
                reasoningEffort: defaults.workerModel.reasoningEffort ?? null,
              }
            : null,
          maxWorkers: defaults?.maxWorkers ?? 3,
          verifyCommand: defaults?.defaultVerifyCommand ?? null,
          saveAsDefaults: false,
          targetSessionId: dedicated.id,
        });
      },

      async runSwarm(input) {
        const projectId = get().activeProjectId || GENERAL_PROJECT_ID;
        let sessionId = input.targetSessionId ?? get().activeSessionId;
        if (!sessionId) {
          const shortTitle = `Swarm · ${input.prompt.length > 44 ? `${input.prompt.slice(0, 44).trim()}…` : input.prompt}`;
          const created = await get().createSession(shortTitle, projectId);
          sessionId = created?.id ?? null;
        }
        if (!sessionId) {
          set({ error: "Unable to create a Swarm session." });
          return null;
        }
        if (input.saveAsDefaults) {
          void get().saveSwarmDefaults(
            {
              coordinator: input.coordinator,
              workerModel: input.workerModel ?? null,
              useRoleRoutes: false,
              maxWorkers: input.maxWorkers ?? 3,
              isolation: input.isolation,
              defaultVerifyCommand: input.verifyCommand ?? null,
            },
            projectId,
          );
        }
        set({ swarmOpen: false, error: null });
        checkedNoSwarmSessions.delete(sessionId);
        try {
          const run = await client.runSwarm({
            projectId,
            sessionId,
            prompt: input.prompt,
            isolation: input.isolation,
            coordinator: input.coordinator,
            workerModel: input.workerModel ?? null,
            maxWorkers: input.maxWorkers ?? null,
            verifyCommand: input.verifyCommand ?? null,
          });
          const refreshedSessions = await client.listSessions(projectId).catch(() => null);
          set((state) => ({
            swarmRunsBySession: {
              ...state.swarmRunsBySession,
              [sessionId]: run,
            },
            swarmAppliedNoticeBySession: {
              ...state.swarmAppliedNoticeBySession,
              [sessionId]: null,
            },
            ...(refreshedSessions
              ? {
                  sessionsByProject: {
                    ...state.sessionsByProject,
                    [projectId]: refreshedSessions,
                  },
                }
              : {}),
          }));
          await get().loadTranscript(sessionId);
          return run;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async cancelSwarmRun(sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
        if (!run) return null;
        try {
          const updated = await client.cancelSwarmRun(run.runId);
          set((state) => ({
            swarmRunsBySession: {
              ...state.swarmRunsBySession,
              [updated.sessionId]: updated,
            },
          }));
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async cancelSwarmWorker(workerId, sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
        if (!run) return null;
        try {
          const updated = await client.cancelSwarmWorker(run.runId, workerId);
          set((state) => ({
            swarmRunsBySession: {
              ...state.swarmRunsBySession,
              [updated.sessionId]: updated,
            },
          }));
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async sendSwarmMessage(targetHandle, body, sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
        if (!run) return null;
        try {
          const updated = await client.sendSwarmMessage(run.runId, targetHandle, body);
          set((state) => ({
            swarmRunsBySession: {
              ...state.swarmRunsBySession,
              [updated.sessionId]: updated,
            },
          }));
          return updated;
        } catch (err) {
          set({ error: formatError(err) });
          return null;
        }
      },

      async applySwarmRun(sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
        if (!run) return null;
        set({ swarmApplying: true, error: null });
        try {
          const outcome = await client.applySwarmRun(run.runId);
          set((state) => ({
            swarmApplying: false,
            swarmRunsBySession: {
              ...state.swarmRunsBySession,
              [outcome.run.sessionId]: outcome.run,
            },
            swarmAppliedNoticeBySession: {
              ...state.swarmAppliedNoticeBySession,
              [outcome.run.sessionId]: { files: outcome.appliedFiles },
            },
          }));
          await Promise.all([
            get().loadTranscript(outcome.run.sessionId),
            get().loadCheckpoints(outcome.run.sessionId),
          ]);
          return outcome;
        } catch (err) {
          set({ swarmApplying: false, error: formatError(err) });
          return null;
        }
      },

      async discardSwarmRun(sessionId) {
        const targetSid = sessionId ?? get().activeSessionId;
        const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
        if (run) {
          await client.discardSwarmRun(run.runId).catch(() => false);
        }
        if (targetSid) {
          clearSwarmProgressCoalescer(targetSid);
          liveStreamStore.getState().clearSwarmLive(targetSid);
          set((state) => {
            const nextRuns = { ...state.swarmRunsBySession };
            const nextApplied = { ...state.swarmAppliedNoticeBySession };
            delete nextRuns[targetSid];
            delete nextApplied[targetSid];
            return {
              swarmRunsBySession: nextRuns,
              swarmAppliedNoticeBySession: nextApplied,
            };
          });
          await get().loadTranscript(targetSid);
        }
      },

      handleModeProgressEvent(event) {
        if (event.modeId === "swarm") {
          const state = get();
          const matchedRun = Object.values(state.swarmRunsBySession).find(
            (r) => r.runId === event.runId,
          );
          const targetSid = matchedRun?.sessionId ?? state.activeSessionId;
          if (!targetSid) return;
          checkedNoSwarmSessions.delete(targetSid);
          liveStreamStore.getState().setSwarmLive(targetSid, event);
          const pid = matchedRun?.projectId ?? state.activeProjectId ?? null;
          scheduleSwarmProgressSync(
            targetSid,
            event,
            pid,
            state.swarmRunsBySession[targetSid] ?? null,
          );
          if (event.phase === "ready" || event.phase === "failed" || event.phase === "cancelled") {
            void get().loadTranscript(targetSid);
          }
          return;
        }
        if (event.modeId === "persistent") {
          const state = get();
          const matchedRun = Object.values(state.persistentRunsBySession).find(
            (r) => r.runId === event.runId,
          );
          const targetSid = matchedRun?.sessionId ?? state.activeSessionId;
          if (!targetSid) return;
          checkedNoPersistentSessions.delete(targetSid);
          liveStreamStore.getState().setPersistentLive(targetSid, event);
          const refreshPhases = new Set([
            "verifying",
            "auditing",
            "resting",
            "paused",
            "waiting-human",
            "completed",
            "budget-reached",
            "failed",
            "cancelled",
          ]);
          if (refreshPhases.has(event.phase)) {
            void get().loadPersistentRunForSession(targetSid);
          }
          if (
            event.phase === "completed" ||
            event.phase === "budget-reached" ||
            event.phase === "waiting-human" ||
            event.phase === "failed" ||
            event.phase === "cancelled"
          ) {
            void get().loadTranscript(targetSid);
          }
          return;
        }
        if (event.modeId !== "arena") return;
        const state = get();
        const targetSid =
          state.arenaRunningSessionId ??
          Object.values(state.arenaRunsBySession).find((r) => r.runId === event.runId)?.sessionId ??
          state.activeSessionId;

        if (event.phase === "grafting") {
          const statusMsg = event.summary ?? "Combining best parts…";
          liveStreamStore.getState().setArenaLiveProgress(targetSid, {
            ...event,
            phase: "grafting",
          });
          if (
            state.arenaGraftStatus !== statusMsg ||
            (targetSid && state.arenaGraftStatusBySession[targetSid] !== statusMsg)
          ) {
            set((prev) => ({
              arenaGraftStatus: statusMsg,
              ...(targetSid
                ? {
                    arenaGraftStatusBySession: {
                      ...prev.arenaGraftStatusBySession,
                      [targetSid]: statusMsg,
                    },
                  }
                : {}),
            }));
          }
          return;
        }

        liveStreamStore.getState().setArenaLiveProgress(targetSid, event);
        const nextArenaRunning = event.phase !== "completed";
        if (state.arenaRunning !== nextArenaRunning) {
          set({ arenaRunning: nextArenaRunning });
        }
      },

      clearSessionLiveState(sessionId, options) {
        disposeBackgroundStreamBuffer(sessionId);
        liveStreamStore.getState().clearSessionLiveState(sessionId, options);
        const preserveError = options?.removeEntry ? null : (options?.preserveErrorMessage ?? null);
        set((state) => {
          const nextActive = setFlagInRecord(state.activeStreamingSessionIds, sessionId, false);
          if (options?.removeEntry) {
            const { [sessionId]: _err, ...remainingErrors } = state.streamErrorBySession;
            return {
              activeStreamingSessionIds: nextActive,
              streamErrorBySession: remainingErrors,
            };
          }
          const prevErr = state.streamErrorBySession[sessionId] ?? null;
          if (nextActive === state.activeStreamingSessionIds && prevErr === preserveError) {
            return {};
          }
          return {
            activeStreamingSessionIds: nextActive,
            ...(prevErr !== preserveError
              ? {
                  streamErrorBySession: {
                    ...state.streamErrorBySession,
                    [sessionId]: preserveError,
                  },
                }
              : {}),
          };
        });
      },

      reset() {
        for (const buffer of backgroundStreamBuffers.values()) {
          buffer.dispose();
        }
        backgroundStreamBuffers.clear();
        clearAllSwarmProgressCoalescers();
        foregroundActiveSessions.clear();
        foregroundCompletedAt.clear();
        checkedNoPersistentSessions.clear();
        checkedNoSwarmSessions.clear();
        inFlightCheckpoints.clear();
        liveStreamStore.getState().reset();
        set(createInitialAppState(client.mode));
      },
    };
  });

  const baseSetState = store.setState;
  store.setState = ((partial, replace) => {
    if (replace) {
      baseSetState(partial as never, true);
      return;
    }
    baseSetState((state) => {
      const patch = typeof partial === "function" ? partial(state) : partial;
      return enrichDerivedAppStatePatch(state, patch);
    });
  }) as typeof store.setState;

  registerLiveStreamStore(store, liveStreamStore);
  return store;
}

export const useAppStore = createAppStore(createDesktopClient(), useLiveStreamStore);

export const AppStoreContext = createContext<AppStoreHook>(useAppStore);

export function useAppSelector<T>(selector: (state: AppStore) => T): T {
  const store = useContext(AppStoreContext);
  return useStore(store, selector);
}

export function useLiveStreamSelector<T>(selector: (state: LiveStreamStore) => T): T {
  const store = useContext(AppStoreContext);
  const liveStore = getLiveStreamStore(store);
  return useStore(liveStore, selector);
}

export function useActiveLiveStreamStore(): LiveStreamStoreHook {
  const store = useContext(AppStoreContext);
  return getLiveStreamStore(store);
}

export { getLiveStreamStore, useLiveStreamStore };

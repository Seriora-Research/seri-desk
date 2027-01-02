import type { StoreApi, UseBoundStore } from "zustand";
import type {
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
  AttachIntegrationThreadInput_Deserialize,
  AudioInputDeviceView,
  AutomationCapabilitiesCatalog_Serialize,
  AutomationDraft_Serialize,
  AutomationPreviewResult_Serialize,
  BackgroundProcessLogsView_Serialize,
  BackgroundProcessSummary_Serialize,
  BrowserConfig_Deserialize,
  BrowserInputEvent_Deserialize,
  BrowserNavDirection,
  BrowserRuntimeStatus_Serialize,
  BrowserViewportState,
  CatalogModel_Serialize,
  CheckpointRecord,
  CompactionOutcomeView,
  CompiledReflexDraft_Serialize,
  ComputerPairingInvite,
  ConfigureSshHostInput_Deserialize,
  ConfigureSyncFolderInput_Deserialize,
  ConfigureSyncGoogleDriveInput_Deserialize,
  ConfigureSyncResult_Serialize,
  ConfigureSyncS3Input_Deserialize,
  ConfigureSyncWebDavInput_Deserialize,
  ConnectConnectorSecretInput_Deserialize,
  ConnectorAccountView_Serialize,
  ConnectorAuthProgressEvent_Deserialize,
  ConnectorBindingRecord,
  ConnectorDescriptor_Serialize,
  ConnectorHealthResult_Serialize,
  ConnectorOverview_Serialize,
  ConnectorStatusChangedEvent_Deserialize,
  ConnectorToolView,
  CreateAgentSessionRequest_Deserialize,
  CreateLocalEndpointInput,
  CreatePreviewTunnelInput_Deserialize,
  CreateProjectInput,
  CreateScheduleInput_Deserialize,
  CredentialAccountRecord_Serialize,
  CredentialAccountsOverview,
  CustomAcpAgentInput_Deserialize,
  CustomAcpHandshakeResult_Serialize,
  DesktopPreferences_Deserialize,
  DesktopPreferences_Serialize,
  DiagnosticsReport_Serialize,
  ExecutionEnvironmentsView_Serialize,
  ExecutionTargetUpdateOutcome_Serialize,
  ExternalRuntimeLoginOutcome_Serialize,
  ExternalRuntimeStatus_Serialize,
  HooksTrustStatusView_Serialize,
  ImportConnectorLocalInput_Deserialize,
  InstantiateTreeBlueprintInput_Deserialize,
  InstantiateTreeBlueprintResult_Serialize,
  InterruptRequest_Deserialize,
  InterruptResponse_Deserialize,
  IsolationLevel,
  KeyValidationResult_Serialize,
  LocalEndpointDiscovery_Serialize,
  LocalEndpointRecord,
  LocalModelOverrideRecord_Serialize,
  LocalWhisperModelId,
  LspConfig_Deserialize,
  LspStatusOverview_Serialize,
  MarkReadOutcome,
  McpAppToolCallResponse_Serialize,
  McpAppViewSummary_Serialize,
  McpRegistryServerEntry,
  McpServerStatusView,
  McpToolDescriptor,
  MemoryAutoWriteRecord_Serialize,
  MemoryConsolidateOutcome,
  MemoryContentsView_Serialize,
  MessageSearchHit,
  ModelTier,
  ModeProgressEvent_Deserialize,
  OsWatcherRuntimeStatus,
  PairedDeviceRecord_Serialize,
  PairingChallengeView_Serialize,
  PendingPairingCandidate_Serialize,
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
  PreviewTunnelView_Serialize,
  Project,
  ProviderStatusView_Serialize,
  QueuedMessage,
  ReasoningEffort,
  RecoveryStateSnapshot_Serialize,
  RecoveryTaskView_Serialize,
  ReflexIsolationMode,
  ReflexRecord_Serialize,
  ReflexRunEvent_Deserialize,
  ReflexRunRecord_Serialize,
  ReflexSuggestion,
  RemoteAudioTranscriptionView,
  RemoteHostStatus_Serialize,
  RemotePairingChallenge,
  RestoreOutcome,
  RestorePlan,
  ReviewProposalView_Serialize,
  RunPolicyEvolveInput_Deserialize,
  SaveReflexInput_Deserialize,
  SaveSubagentRoleRoutesInput,
  SaveTreeBlueprintInput_Deserialize,
  SaveUserMcpServerInput_Deserialize,
  SaveVoiceConfigInput_Deserialize,
  SaveWebSearchConfigInput_Deserialize,
  ScheduleRecord_Serialize,
  ScheduleRunRecord_Serialize,
  SecretScrubReport,
  SendEarlyResult_Serialize,
  SendSessionMailRequest_Deserialize,
  SendSessionMailResponse_Serialize,
  SessionAgentState,
  SessionMailRecord_Serialize,
  SessionQueueChangedPayload,
  SessionSummary,
  SessionSummary_Serialize,
  SessionTranscriptView_Serialize,
  ShellProfile_Serialize,
  SkillSummaryView_Serialize,
  SpeedMode,
  SshHostOption_Serialize,
  SshTunnelConnectionStatus_Serialize,
  StartConnectorOAuthInput_Deserialize,
  StorageGcReport,
  SubagentRoleRoutesView,
  SwarmDefaultsConfig_Deserialize,
  SwarmDefaultsConfig_Serialize,
  SwarmRunView_Serialize,
  SyncFolderProbe_Serialize,
  SyncRunReport,
  SyncStatusView_Serialize,
  TerminalMeta_Serialize,
  TerminalPeekSnapshot,
  TerminalScope,
  TerminalStreamEvent_Deserialize,
  TerminalToolConfig_Deserialize,
  TerminalToolConfig_Serialize,
  TodoItem,
  TrajectoryConfig,
  TrajectoryStats_Serialize,
  TreeBlueprint_Serialize,
  TrustedPeerRecord_Serialize,
  TurnEvent_Deserialize,
  UndoToMessageOutcome_Serialize,
  UpdateCheckResult_Serialize,
  UpdateConnectorAccountCmdInput_Deserialize,
  UpdateInstallResult_Serialize,
  UpdateIntegrationThreadCmdInput_Deserialize,
  UpdateLocalEndpointInput_Deserialize,
  UpdateProgressEvent,
  UpdateProjectInput_Deserialize,
  UpdateRemoteConfigInput_Deserialize,
  UpdateScheduleInput_Deserialize,
  UpdateSessionAgentConfigRequest_Deserialize,
  UpdateSessionMetadataInput_Deserialize,
  UpsertConnectorBindingInput_Deserialize,
  UpsertLocalModelOverrideInput_Deserialize,
  VoiceConfigView_Serialize,
  VoiceDownloadProgressEvent_Deserialize,
  VoiceDownloadProgressEvent_Serialize,
  VoiceSessionEvent_Deserialize,
  VoiceSessionState,
  VoiceTranscriptionResult_Serialize,
  WakeLockChangedPayload,
  WebAuthnStatusView_Serialize,
  WebSearchConfigView_Serialize,
  WolResult,
  WorkspaceFilePreview,
  WorkspaceIsolationMode,
  WorktreeApplyOutcome,
  WorktreeStatusView,
} from "../../bindings/tauri";
import type {
  ModelExecutionPrefs,
  SelectedModel,
  SubagentActivityItem,
  TurnMetadata,
} from "../../features/chat/chatModels";
import {
  DEFAULT_PERMISSION_POLICY,
  type DesktopClient,
  GENERAL_PROJECT_ID,
  type RuntimeMode,
} from "../../lib/ipc";
import type { createStreamBuffer } from "../../lib/streamBuffer";
import type { ClearSessionLiveStateOptions, LiveStreamStoreHook } from "../liveStreamStore";

export interface CodeViewerTab {
  path: string;
  startLine?: number;
  endLine?: number;
}

export interface ActiveModeRunningIds {
  arena: Record<string, boolean>;
  persistent: Record<string, boolean>;
  swarm: Record<string, boolean>;
}

export type MainView = "chat" | "integrations" | "automations";

export type IntegrationsTab = "catalog" | "installed";

export interface OpenIntegrationsOptions {
  tab?: IntegrationsTab;
  connectorId?: string | null;
  accountId?: string | null;
  openAddMcp?: boolean;
}

export type SettingsSection =
  | "general"
  | "devices"
  | "projects"
  | "models"
  | "permissions"
  | "review"
  | "automations"
  | "extensions"
  | "diagnostics";

export type SettingsSubTab =
  | "accounts"
  | "subscriptions"
  | "api-keys"
  | "local"
  | "catalog"
  | "hooks"
  | "lsp"
  | "browser"
  | "terminal"
  | "search-routing"
  | "voice";

export interface CreateUserTerminalOptions {
  projectId?: string;
  sessionId?: string | null;
  scope?: TerminalScope;
  label?: string | null;
  workingDir?: string | null;
  shellId?: string | null;
  cols?: number;
  rows?: number;
}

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

export interface BrowserScreencastFrameEvent {
  sessionId: string;
  dataBase64: string;
  mime: string;
  deviceWidth: number;
  deviceHeight: number;
  pageScaleFactor: number;
  scrollOffsetX: number;
  scrollOffsetY: number;
  timestampMs: number;
  url: string;
  title: string;
}

export interface BrowserActionPulseEvent {
  sessionId: string;
  kind: string;
  x: number | null;
  y: number | null;
  label: string | null;
  timestampMs: number;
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
  activeMainView: MainView;
  integrationsTab: IntegrationsTab;
  integrationsFocusConnectorId: string | null;
  integrationsFocusAccountId: string | null;
  integrationsOpenAddMcpNonce: number;
  selectedAutomationId: string | null;
  automationsCreateModalOpen: boolean;
  automationsCreateModalInitialPrompt: string;
  automationsEditingId: string | null;
  automationCapabilities: AutomationCapabilitiesCatalog_Serialize | null;
  automationCapabilitiesLoading: boolean;
  seenAutomationRunAtById: Record<string, number>;
  sidebarOpen: boolean;
  settingsOpen: boolean;
  activeSettingsSection: SettingsSection;
  activeSettingsSubTab: SettingsSubTab | null;
  newProjectModalOpen: boolean;
  newAgentModalOpen: boolean;
  splitSessionId: string | null;
  openCodeFiles: CodeViewerTab[];
  activeCodeFilePath: string | null;
  codeFileReloadNonce: number;
  worktreeStatusBySession: Record<string, WorktreeStatusView | null>;
  loading: boolean;
  error: string | null;
  providerStatuses: ProviderStatusView_Serialize[];
  providersLoading: boolean;
  externalRuntimes: ExternalRuntimeStatus_Serialize[];
  externalRuntimesLoading: boolean;
  lspStatus: LspStatusOverview_Serialize | null;
  lspLoading: boolean;
  browserStatus: BrowserRuntimeStatus_Serialize | null;
  browserLoading: boolean;
  voiceConfig: VoiceConfigView_Serialize | null;
  voiceConfigLoading: boolean;
  audioInputDevices: AudioInputDeviceView[];
  audioDevicesLoading: boolean;
  voiceDownloadProgress: VoiceDownloadProgressEvent_Serialize | null;
  activeBrowserUrlBySession: Record<string, string>;
  browserSplitOpen: boolean;
  browserSplitDismissedBySession: Record<string, boolean>;
  activeMcpAppView: McpAppViewSummary_Serialize | null;
  terminals: TerminalMeta_Serialize[];
  terminalShells: ShellProfile_Serialize[];
  terminalShellsLoading: boolean;
  terminalConfig: TerminalToolConfig_Serialize | null;
  terminalConfigLoading: boolean;
  terminalSplitOpen: boolean;
  activeTerminalId: string | null;
  terminalScopeFilter: "session" | "project";
  credentialAccounts: CredentialAccountsOverview | null;
  credentialAccountsLoading: boolean;
  localDiscoveries: LocalEndpointDiscovery_Serialize[];
  localLoading: boolean;
  transcriptsBySession: Record<string, SessionTranscriptView_Serialize>;
  transcriptLruOrder: string[];
  activeStreamingSessionIds: Record<string, boolean>;
  activePendingInterruptSessionIds: Record<string, boolean>;
  activeModeRunningIds: ActiveModeRunningIds;
  queuedMessagesBySession: Record<string, QueuedMessage[]>;
  queuePausedBySession: Record<string, boolean>;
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
  sessionPermissionModeBySession: Record<string, PermissionMode | null>;
  draftPermissionMode: PermissionMode | null;
  executionEnvironmentsByProject: Record<string, ExecutionEnvironmentsView_Serialize>;
  executionEnvironmentsLoading: boolean;
  sshHosts: SshHostOption_Serialize[];
  sshHostsLoading: boolean;
  previewTunnels: PreviewTunnelView_Serialize[];
  previewTunnelsLoading: boolean;
  webauthnStatus: WebAuthnStatusView_Serialize | null;
  osWatcherStatus: OsWatcherRuntimeStatus | null;
  quickOverlayOpen: boolean;
  draftExecutionDeviceId: string | null;
  draftExecutionSshHost: string | null;
  draftIsolationMode: WorkspaceIsolationMode;
  pendingEnvironmentFork: {
    sessionId: string;
    targetDeviceId: string | null;
    targetName: string;
    isolationMode: WorkspaceIsolationMode | null;
    reason: string;
  } | null;
  permissionPolicyLoading: boolean;
  planMode: boolean;
  plansBySession: Record<string, PlanRecord_Serialize[]>;
  todosBySession: Record<string, TodoItem[]>;
  subagentsBySession: Record<string, SubagentActivityItem[]>;
  sessionMailBySession: Record<string, SessionMailRecord_Serialize[]>;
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
  remoteHostStatus: RemoteHostStatus_Serialize | null;
  remoteHostLoading: boolean;
  syncStatus: SyncStatusView_Serialize | null;
  syncLoading: boolean;
  trustedP2pPeers: TrustedPeerRecord_Serialize[];
  computerPairingInvite: ComputerPairingInvite | null;
  updateCheckResult: UpdateCheckResult_Serialize | null;
  updateProgress: UpdateProgressEvent | null;
  updateInstalling: boolean;
  updateInstalledVersion: string | null;
  updateDismissedVersion: string | null;
  updateInstallError: string | null;
  recoveryTasks: RecoveryTaskView_Serialize[];
  backgroundProcesses: BackgroundProcessSummary_Serialize[];
  wakeLockActive: boolean;
  webSearchConfig: WebSearchConfigView_Serialize | null;
  subagentRoleRoutes: SubagentRoleRoutesView | null;
  commandPaletteOpen: boolean;
  commandPaletteCategory: SearchModalCategory;
  checkpointsOpen: boolean;
  composerDraftRequest: ComposerDraftRequest | null;
  hasDraftBySessionId: Record<string, boolean>;
  navHistory: NavHistoryEntry[];
  navIndex: number;
  reflexes: ReflexRecord_Serialize[];
  reflexesLoading: boolean;
  reflexesOpen: boolean;
  reflexCompileDraft: CompiledReflexDraft_Serialize | null;
  reflexRunsById: Record<string, ReflexRunRecord_Serialize[]>;
  liveReflexRun: LiveReflexRunState | null;
  reflexSuggestions: ReflexSuggestion[];
  reflexSuggestionsLoading: boolean;
  reflexOverlayBusy: boolean;
  arenaOpen: boolean;
  arenaDefaultsOnly: boolean;
  arenaInitialPrompt: string;
  arenaDefaults: ArenaDefaultsConfig_Serialize | null;
  arenaRunning: boolean;
  arenaRunningSessionId: string | null;
  arenaCancellingSessionId: string | null;
  arenaGrafting: boolean;
  arenaGraftStatusBySession: Record<string, string | null>;
  arenaApplying: boolean;
  arenaRunsBySession: Record<string, ArenaRunView_Serialize>;
  arenaAppliedNoticeBySession: Record<string, { label: string; files: string[] } | null>;
  arenaPanelDismissedBySession: Record<string, boolean>;
  persistentOpen: boolean;
  persistentDefaultsOnly: boolean;
  persistentInitialGoal: string;
  persistentDefaults: PersistentDefaultsConfig_Serialize | null;
  persistentRunsBySession: Record<string, PersistentRunView_Serialize>;
  persistentApplying: boolean;
  persistentAppliedNoticeBySession: Record<string, { files: string[] } | null>;
  swarmOpen: boolean;
  swarmDefaultsOnly: boolean;
  swarmInitialPrompt: string;
  swarmDefaults: SwarmDefaultsConfig_Serialize | null;
  swarmRunsBySession: Record<string, SwarmRunView_Serialize>;
  swarmApplying: boolean;
  swarmAppliedNoticeBySession: Record<string, { files: string[] } | null>;
  connectorDescriptors: ConnectorDescriptor_Serialize[];
  connectorAccounts: ConnectorAccountView_Serialize[];
  connectorBindings: ConnectorBindingRecord[];
  connectorsLoading: boolean;
  connectorAuthProgress: ConnectorAuthProgressEvent_Deserialize | null;
  attachIntegrationModalParentId: string | null;
  treeBlueprints: TreeBlueprint_Serialize[];
  treeBlueprintsLoading: boolean;
}

export interface BootstrapOptions {
  onShellReady?: () => void;
}

export interface AppActions {
  bootstrap: (options?: BootstrapOptions) => Promise<void>;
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
  updateSessionMetadata: (
    sessionId: string,
    input: UpdateSessionMetadataInput_Deserialize,
  ) => Promise<SessionSummary | null>;
  markSessionRead: (
    sessionId: string,
    includeChildren?: boolean,
  ) => Promise<MarkReadOutcome | null>;
  markProjectRead: (projectId: string) => Promise<MarkReadOutcome | null>;
  markAllSessionsRead: () => Promise<MarkReadOutcome | null>;
  reorderSessions: (projectId: string, orderedSessionIds: string[]) => Promise<void>;
  forkSessionLatest: (sessionId: string) => Promise<SessionSummary | null>;
  getComposerDraft: (scopeKey: string) => string;
  setComposerDraft: (scopeKey: string, text: string) => void;
  pickFolders: () => Promise<string[]>;
  toggleSidebar: () => void;
  openIntegrations: (options?: OpenIntegrationsOptions) => void;
  closeIntegrations: () => void;
  setIntegrationsTab: (tab: IntegrationsTab) => void;
  clearIntegrationsFocus: () => void;
  openSettings: (section?: SettingsSection, subTab?: SettingsSubTab | null) => void;
  closeSettings: () => void;
  setActiveSettingsSection: (section: SettingsSection, subTab?: SettingsSubTab | null) => void;
  setNewProjectModalOpen: (open: boolean) => void;
  clearError: () => void;
  refreshProviderStatuses: () => Promise<void>;
  refreshExternalRuntimes: () => Promise<ExternalRuntimeStatus_Serialize[]>;
  refreshExternalRuntimeModels: (
    runtimeId: string,
    accountId?: string | null,
  ) => Promise<CatalogModel_Serialize[]>;
  startExternalRuntimeLogin: (
    runtimeId: string,
    accountId?: string | null,
    forceReauth?: boolean | null,
  ) => Promise<ExternalRuntimeLoginOutcome_Serialize>;
  addExternalRuntimeAccount: (
    runtimeId: string,
    label: string,
  ) => Promise<ExternalRuntimeStatus_Serialize>;
  renameExternalRuntimeAccount: (
    runtimeId: string,
    accountId: string,
    label: string,
  ) => Promise<ExternalRuntimeStatus_Serialize>;
  setDefaultExternalRuntimeAccount: (
    runtimeId: string,
    accountId: string,
  ) => Promise<ExternalRuntimeStatus_Serialize>;
  removeExternalRuntimeAccount: (
    runtimeId: string,
    accountId: string,
  ) => Promise<ExternalRuntimeStatus_Serialize>;
  setExternalRuntimeBinaryPath: (
    runtimeId: string,
    path: string | null,
  ) => Promise<ExternalRuntimeStatus_Serialize>;
  testCustomAcpAgent: (
    input: CustomAcpAgentInput_Deserialize,
  ) => Promise<CustomAcpHandshakeResult_Serialize>;
  addCustomAcpAgent: (
    input: CustomAcpAgentInput_Deserialize,
  ) => Promise<ExternalRuntimeStatus_Serialize>;
  removeCustomAcpAgent: (runtimeId: string) => Promise<ExternalRuntimeStatus_Serialize[]>;
  refreshLspStatus: () => Promise<LspStatusOverview_Serialize | null>;
  updateLspConfig: (config: LspConfig_Deserialize) => Promise<LspStatusOverview_Serialize>;
  refreshBrowserStatus: () => Promise<BrowserRuntimeStatus_Serialize | null>;
  updateBrowserConfig: (
    config: BrowserConfig_Deserialize,
  ) => Promise<BrowserRuntimeStatus_Serialize>;
  clearBrowserProfileData: () => Promise<BrowserRuntimeStatus_Serialize>;
  closeSessionBrowser: (sessionId: string) => Promise<BrowserRuntimeStatus_Serialize>;
  handleBrowserStateChanged: (event: BrowserStateChangedEvent) => void;
  openBrowserSplit: () => void;
  closeBrowserSplit: () => void;
  toggleBrowserSplit: () => void;
  startBrowserScreencast: (
    sessionId: string,
    maxWidth?: number | null,
    maxHeight?: number | null,
  ) => Promise<BrowserViewportState>;
  stopBrowserScreencast: (sessionId: string) => Promise<void>;
  browserNavigateUrl: (sessionId: string, url: string) => Promise<BrowserViewportState>;
  browserNavigateHistory: (
    sessionId: string,
    direction: BrowserNavDirection,
  ) => Promise<BrowserViewportState>;
  browserDispatchInput: (sessionId: string, event: BrowserInputEvent_Deserialize) => Promise<void>;
  browserResizeViewport: (
    sessionId: string,
    width: number,
    height: number,
  ) => Promise<BrowserViewportState>;
  loadVoiceConfig: () => Promise<VoiceConfigView_Serialize | null>;
  saveVoiceConfig: (input: SaveVoiceConfigInput_Deserialize) => Promise<VoiceConfigView_Serialize>;
  loadAudioInputDevices: () => Promise<AudioInputDeviceView[]>;
  getVoiceSessionState: () => Promise<VoiceSessionState>;
  startVoiceRecording: () => Promise<VoiceSessionState>;
  stopVoiceRecording: () => Promise<VoiceTranscriptionResult_Serialize>;
  cancelVoiceRecording: () => Promise<boolean>;
  downloadVoiceModel: (model: LocalWhisperModelId) => Promise<VoiceConfigView_Serialize>;
  cancelVoiceDownload: (model?: LocalWhisperModelId | null) => Promise<boolean>;
  deleteVoiceModel: (model: LocalWhisperModelId) => Promise<VoiceConfigView_Serialize>;
  unloadVoiceModel: () => Promise<boolean>;
  handleVoiceDownloadProgress: (event: VoiceDownloadProgressEvent_Deserialize) => void;
  subscribeVoiceSessionEvents: (
    listener: (event: VoiceSessionEvent_Deserialize) => void,
  ) => () => void;
  subscribeVoiceDownloadProgress: (
    listener: (event: VoiceDownloadProgressEvent_Deserialize) => void,
  ) => () => void;
  refreshCredentialAccounts: () => Promise<CredentialAccountsOverview>;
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
  setDefaultCredentialAccount: (accountId: string) => Promise<CredentialAccountsOverview>;
  deleteCredentialAccount: (accountId: string) => Promise<CredentialAccountsOverview>;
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
    options?: { targetSessionId?: string | null },
  ) => Promise<void>;
  loadQueuedMessages: (sessionId: string) => Promise<QueuedMessage[]>;
  enqueueMessage: (
    text: string,
    attachmentShas?: string[],
    optimisticAttachments?: AttachedImageView[],
    pendingFiles?: File[],
    sessionId?: string | null,
  ) => Promise<QueuedMessage | null>;
  updateQueuedMessage: (
    sessionId: string,
    messageId: string,
    text: string,
  ) => Promise<QueuedMessage | null>;
  removeQueuedMessage: (sessionId: string, messageId: string) => Promise<boolean>;
  sendQueuedMessageEarly: (
    sessionId: string,
    messageId: string,
  ) => Promise<SendEarlyResult_Serialize | null>;
  handleSessionQueueChanged: (payload: SessionQueueChangedPayload) => void;
  drainNextQueuedMessage: (sessionId: string) => Promise<void>;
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
  inheritParentSessionRoute: (sessionId: string) => Promise<SessionSummary_Serialize | null>;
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
  setConversationPermissionMode: (mode: PermissionMode | null) => Promise<PermissionMode | null>;
  loadExecutionEnvironments: (
    projectId?: string,
    refreshMesh?: boolean,
  ) => Promise<ExecutionEnvironmentsView_Serialize | null>;
  setConversationExecutionTarget: (
    deviceId: string | null,
    targetName?: string,
  ) => Promise<ExecutionTargetUpdateOutcome_Serialize | null>;
  loadSshHosts: () => Promise<SshHostOption_Serialize[]>;
  setConversationSshHost: (
    hostAlias: string | null,
  ) => Promise<ExecutionTargetUpdateOutcome_Serialize | null>;
  configureSshHost: (
    input: ConfigureSshHostInput_Deserialize,
  ) => Promise<SshHostOption_Serialize | null>;
  connectSshHost: (hostAlias: string) => Promise<SshTunnelConnectionStatus_Serialize | null>;
  disconnectSshHost: (hostAlias: string) => Promise<boolean>;
  loadPreviewTunnels: () => Promise<PreviewTunnelView_Serialize[]>;
  createPreviewTunnel: (
    input: CreatePreviewTunnelInput_Deserialize,
  ) => Promise<PreviewTunnelView_Serialize | null>;
  revokePreviewTunnel: (tunnelId: string) => Promise<boolean>;
  peekTerminalSnapshot: (
    terminalId: string,
    tailLines?: number | null,
  ) => Promise<TerminalPeekSnapshot | null>;
  loadWebauthnStatus: () => Promise<WebAuthnStatusView_Serialize | null>;
  transcribeRemoteAudio: (
    audioB64: string,
    mimeType?: string | null,
    filename?: string | null,
  ) => Promise<RemoteAudioTranscriptionView>;
  queueComposerDraftText: (text: string) => void;
  loadOsWatcherStatus: () => Promise<OsWatcherRuntimeStatus | null>;
  sendWakeOnLan: (macAddress: string, broadcastAddr?: string | null) => Promise<WolResult | null>;
  setQuickOverlayOpen: (open: boolean) => void;
  toggleQuickOverlayOpen: () => void;
  setConversationIsolationMode: (mode: WorkspaceIsolationMode) => Promise<void>;
  confirmPendingEnvironmentFork: () => Promise<SessionSummary | null>;
  dismissPendingEnvironmentFork: () => void;
  switchLocalGitBranch: (branch: string) => Promise<boolean>;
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
  loadSessionMail: (sessionId: string) => Promise<SessionMailRecord_Serialize[]>;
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
  openMcpAppLink: (url: string) => Promise<string>;
  openMcpAppSplit: (view: McpAppViewSummary_Serialize) => void;
  closeMcpAppSplit: () => void;
  callMcpAppTool: (
    viewId: string,
    toolName: string,
    argumentsJson: string,
  ) => Promise<McpAppToolCallResponse_Serialize>;
  updateMcpAppModelContext: (viewId: string, contentText: string) => Promise<void>;
  sanitizeMcpAppMessage: (viewId: string, text: string) => Promise<string>;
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
  runSchedulePreview: (id: string) => Promise<AutomationPreviewResult_Serialize>;
  cancelScheduleRun: (scheduleId: string) => Promise<boolean>;
  promoteAutomationSession: (sessionId: string) => Promise<SessionSummary | null>;
  loadAutomationCapabilities: (
    projectId?: string | null,
  ) => Promise<AutomationCapabilitiesCatalog_Serialize | null>;
  draftAutomationFromPrompt: (
    naturalLanguage: string,
    activeProjectId?: string | null,
  ) => Promise<AutomationDraft_Serialize>;
  setActiveMainView: (view: MainView) => void;
  openAutomationsHub: (scheduleId?: string | null) => void;
  selectAutomation: (scheduleId: string | null) => void;
  openCreateAutomationModal: (options?: {
    initialPrompt?: string;
    editScheduleId?: string | null;
  }) => void;
  closeCreateAutomationModal: () => void;
  handleScheduleUpdated: (
    payload: ScheduleRecord_Serialize | { id: string; deleted: true },
  ) => void;
  handleScheduleRunUpdated: (payload: {
    scheduleId: string;
    run: ScheduleRunRecord_Serialize;
  }) => void;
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
  loadRecoveryState: () => Promise<RecoveryStateSnapshot_Serialize | null>;
  resumeRecoveryTask: (taskId: string) => Promise<RecoveryStateSnapshot_Serialize | null>;
  dismissRecoveryTask: (taskId: string) => Promise<RecoveryStateSnapshot_Serialize | null>;
  handleRecoveryUpdated: (snapshot: RecoveryStateSnapshot_Serialize) => void;
  handleWakeLockChanged: (payload: WakeLockChangedPayload) => void;
  loadBackgroundProcesses: () => Promise<BackgroundProcessSummary_Serialize[]>;
  getBackgroundProcessLogs: (
    processId: string,
    tailLines?: number,
  ) => Promise<BackgroundProcessLogsView_Serialize | null>;
  stopBackgroundProcess: (processId: string) => Promise<BackgroundProcessSummary_Serialize[]>;
  dismissBackgroundProcess: (processId: string) => Promise<BackgroundProcessSummary_Serialize[]>;
  handleBackgroundProcessesUpdated: (processes: BackgroundProcessSummary_Serialize[]) => void;
  loadWebSearchConfig: () => Promise<WebSearchConfigView_Serialize>;
  saveWebSearchConfig: (
    input: SaveWebSearchConfigInput_Deserialize,
  ) => Promise<WebSearchConfigView_Serialize>;
  loadSubagentRoleRoutes: () => Promise<SubagentRoleRoutesView>;
  saveSubagentRoleRoutes: (input: SaveSubagentRoleRoutesInput) => Promise<SubagentRoleRoutesView>;
  setNewAgentModalOpen: (open: boolean) => void;
  setSplitSessionId: (sessionId: string | null) => Promise<void>;
  openCodeFile: (path: string, startLine?: number, endLine?: number) => void;
  selectCodeFileTab: (path: string) => void;
  closeCodeFileTab: (path: string) => void;
  closeCodeSplit: () => void;
  readWorkspaceFilePreview: (
    projectId: string | null,
    path: string,
  ) => Promise<WorkspaceFilePreview>;
  saveLocalFileAs: (
    projectId: string | null,
    source: string,
    suggestedName?: string | null,
  ) => Promise<string | null>;
  createAgentSession: (
    input: CreateAgentSessionRequest_Deserialize,
    selectCreated?: boolean,
  ) => Promise<SessionSummary_Serialize | null>;
  updateSessionAgentConfig: (
    input: UpdateSessionAgentConfigRequest_Deserialize,
  ) => Promise<SessionSummary_Serialize | null>;
  sendSessionMail: (
    input: SendSessionMailRequest_Deserialize,
  ) => Promise<SendSessionMailResponse_Serialize | null>;
  refreshWorktreeStatus: (sessionId: string) => Promise<WorktreeStatusView | null>;
  applySessionWorktree: (sessionId: string) => Promise<WorktreeApplyOutcome | null>;
  discardSessionWorktree: (sessionId: string) => Promise<SessionSummary_Serialize | null>;
  pruneOrphanWorktrees: () => Promise<number>;
  handleSessionStateChanged: (payload: SessionStateChangedEvent) => void;
  handleSessionUpserted: (session: SessionSummary_Serialize) => void;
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
    isolation?: ReflexIsolationMode,
  ) => Promise<ReflexRunRecord_Serialize | null>;
  cancelReflexRun: (runId: string) => Promise<boolean>;
  loadReflexRuns: (reflexId: string, limit?: number) => Promise<void>;
  loadReflexSuggestions: (projectId?: string | null) => Promise<void>;
  dismissReflexSuggestion: (signature: string, projectId?: string | null) => Promise<boolean>;
  applyReflexOverlay: (runId: string) => Promise<ReflexRunRecord_Serialize | null>;
  discardReflexOverlay: (runId: string) => Promise<ReflexRunRecord_Serialize | null>;
  handleReflexRunEvent: (event: ReflexRunEvent_Deserialize) => void;
  openArena: (initialPrompt?: string, options?: { defaultsOnly?: boolean }) => void;
  closeArena: () => void;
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
  openPersistent: (initialGoal?: string, options?: { defaultsOnly?: boolean }) => void;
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
  openSwarm: (initialPrompt?: string, options?: { defaultsOnly?: boolean }) => void;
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
  loadConnectorsOverview: () => Promise<ConnectorOverview_Serialize | null>;
  startConnectorOauth: (
    input: StartConnectorOAuthInput_Deserialize,
  ) => Promise<ConnectorAccountView_Serialize>;
  connectConnectorSecret: (
    input: ConnectConnectorSecretInput_Deserialize,
  ) => Promise<ConnectorAccountView_Serialize>;
  importConnectorLocal: (
    input: ImportConnectorLocalInput_Deserialize,
  ) => Promise<ConnectorAccountView_Serialize>;
  cancelConnectorAuth: (connectorId: string) => Promise<boolean>;
  testConnectorAccount: (accountId: string) => Promise<ConnectorHealthResult_Serialize>;
  updateConnectorAccount: (
    input: UpdateConnectorAccountCmdInput_Deserialize,
  ) => Promise<ConnectorAccountView_Serialize>;
  deleteConnectorAccount: (accountId: string) => Promise<boolean>;
  upsertConnectorBinding: (
    input: UpsertConnectorBindingInput_Deserialize,
  ) => Promise<ConnectorBindingRecord>;
  deleteConnectorBinding: (bindingId: string) => Promise<boolean>;
  listConnectorTools: (accountId: string) => Promise<ConnectorToolView[]>;
  startConnectorPairing: (accountId: string) => Promise<PairingChallengeView_Serialize>;
  listPendingPairings: () => Promise<PendingPairingCandidate_Serialize[]>;
  confirmConnectorPairing: (
    accountId: string,
    senderId: string,
    projectId: string | null,
  ) => Promise<ConnectorBindingRecord>;
  openAttachIntegrationModal: (parentSessionId: string) => void;
  closeAttachIntegrationModal: () => void;
  attachIntegrationThread: (
    input: AttachIntegrationThreadInput_Deserialize,
  ) => Promise<SessionSummary_Serialize | null>;
  updateIntegrationThread: (
    input: UpdateIntegrationThreadCmdInput_Deserialize,
  ) => Promise<SessionSummary_Serialize | null>;
  markIntegrationThreadRead: (sessionId: string) => Promise<SessionSummary_Serialize | null>;
  loadTreeBlueprints: () => Promise<TreeBlueprint_Serialize[]>;
  saveTreeBlueprintFromSession: (
    input: SaveTreeBlueprintInput_Deserialize,
  ) => Promise<TreeBlueprint_Serialize | null>;
  instantiateTreeBlueprint: (
    input: InstantiateTreeBlueprintInput_Deserialize,
  ) => Promise<InstantiateTreeBlueprintResult_Serialize | null>;
  deleteTreeBlueprint: (blueprintId: string) => Promise<boolean>;
  handleConnectorStatusChanged: (event: ConnectorStatusChangedEvent_Deserialize) => void;
  handleConnectorAuthProgress: (event: ConnectorAuthProgressEvent_Deserialize) => void;
  clearConnectorAuthProgress: () => void;
  subscribeConnectorStatusEvents: (
    listener: (event: ConnectorStatusChangedEvent_Deserialize) => void,
  ) => () => void;
  subscribeConnectorAuthProgress: (
    listener: (event: ConnectorAuthProgressEvent_Deserialize) => void,
  ) => () => void;
  loadTerminals: (projectId?: string | null) => Promise<TerminalMeta_Serialize[]>;
  loadTerminalShells: (refresh?: boolean) => Promise<ShellProfile_Serialize[]>;
  loadTerminalConfig: () => Promise<TerminalToolConfig_Serialize | null>;
  updateTerminalConfig: (
    config: TerminalToolConfig_Deserialize,
  ) => Promise<TerminalToolConfig_Serialize>;
  handleTerminalsUpdated: (terminals: TerminalMeta_Serialize[]) => void;
  openTerminalSplit: (terminalId?: string | null) => void;
  closeTerminalSplit: () => void;
  toggleTerminalSplit: () => void;
  selectTerminalTab: (terminalId: string | null) => void;
  setTerminalScopeFilter: (scope: "session" | "project") => void;
  createUserTerminal: (
    options?: CreateUserTerminalOptions,
  ) => Promise<TerminalMeta_Serialize | null>;
  attachTerminalStream: (
    terminalId: string,
    cols: number,
    rows: number,
    onEvent: (event: TerminalStreamEvent_Deserialize) => void,
  ) => Promise<TerminalMeta_Serialize>;
  detachTerminalStream: (terminalId: string) => Promise<void>;
  writeUserTerminal: (
    terminalId: string,
    data: string,
    expectedEpoch?: number | null,
  ) => Promise<void>;
  resizeTerminal: (terminalId: string, cols: number, rows: number) => Promise<void>;
  ackTerminalStream: (terminalId: string, seq: number, ackedBytes: number) => Promise<void>;
  takeTerminalControl: (terminalId: string) => Promise<TerminalMeta_Serialize | null>;
  handBackTerminal: (
    terminalId: string,
    sessionId: string,
  ) => Promise<TerminalMeta_Serialize | null>;
  setTerminalShare: (
    terminalId: string,
    allowAgentObserve: boolean,
  ) => Promise<TerminalMeta_Serialize | null>;
  signalTerminal: (terminalId: string, action: string) => Promise<void>;
  closeTerminal: (terminalId: string) => Promise<void>;
  clearSessionLiveState: (sessionId: string, options?: ClearSessionLiveStateOptions) => void;
  loadRemoteHostStatus: () => Promise<RemoteHostStatus_Serialize>;
  setRemoteHostEnabled: (enabled: boolean) => Promise<RemoteHostStatus_Serialize>;
  updateRemoteHostConfig: (
    input: UpdateRemoteConfigInput_Deserialize,
  ) => Promise<RemoteHostStatus_Serialize>;
  startRemotePairing: () => Promise<RemotePairingChallenge>;
  cancelRemotePairing: () => Promise<void>;
  confirmRemotePairing: (
    requestId: string,
    deviceName?: string | null,
  ) => Promise<PairedDeviceRecord_Serialize>;
  rejectRemotePairing: (requestId: string) => Promise<boolean>;
  renamePairedDevice: (deviceId: string, name: string) => Promise<PairedDeviceRecord_Serialize>;
  revokePairedDevice: (deviceId: string) => Promise<boolean>;
  handleRemoteHostStatusChanged: (status: RemoteHostStatus_Serialize) => void;
  subscribeRemoteStatusEvents: (
    listener: (status: RemoteHostStatus_Serialize) => void,
  ) => () => void;
  loadSyncStatus: () => Promise<SyncStatusView_Serialize>;
  probeSyncFolder: (folderPath: string) => Promise<SyncFolderProbe_Serialize>;
  configureSyncFolder: (
    input: ConfigureSyncFolderInput_Deserialize,
  ) => Promise<ConfigureSyncResult_Serialize>;
  configureSyncS3: (
    input: ConfigureSyncS3Input_Deserialize,
  ) => Promise<ConfigureSyncResult_Serialize>;
  configureSyncWebdav: (
    input: ConfigureSyncWebDavInput_Deserialize,
  ) => Promise<ConfigureSyncResult_Serialize>;
  configureSyncGoogleDrive: (
    input: ConfigureSyncGoogleDriveInput_Deserialize,
  ) => Promise<ConfigureSyncResult_Serialize>;
  cancelSyncGoogleDriveAuth: () => Promise<boolean>;
  disableSync: () => Promise<SyncStatusView_Serialize>;
  runSyncNow: () => Promise<SyncRunReport>;
  getSyncRecoveryCode: () => Promise<string>;
  startComputerPairing: () => Promise<ComputerPairingInvite>;
  cancelComputerPairing: () => Promise<void>;
  pairWithComputer: (inviteCode: string) => Promise<ConfigureSyncResult_Serialize>;
  loadTrustedP2pPeers: () => Promise<TrustedPeerRecord_Serialize[]>;
  removeTrustedP2pPeer: (nodeId: string) => Promise<boolean>;
  bindProjectLocalRoots: (projectId: string, roots: string[]) => Promise<Project>;
  refreshSyncedWorkspaceData: () => Promise<void>;
  handleSyncStatusChanged: (status: SyncStatusView_Serialize) => void;
  subscribeSyncStatusEvents: (listener: (status: SyncStatusView_Serialize) => void) => () => void;
  subscribeAppEvent: <T>(eventName: string, listener: (payload: T) => void) => () => void;
  reset: () => void;
}

export type AppStore = AppState & AppActions;
export type AppStoreHook = UseBoundStore<StoreApi<AppStore>>;

export const MAX_CACHED_TRANSCRIPTS = 15;

export function omitKey<T>(record: Record<string, T>, key: string): Record<string, T> {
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
    sessionMailBySession: omitKey(state.sessionMailBySession, sessionId),
    activeBrowserUrlBySession: omitKey(state.activeBrowserUrlBySession, sessionId),
    browserSplitDismissedBySession: omitKey(state.browserSplitDismissedBySession, sessionId),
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

export function buildSessionsById(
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

export function setFlagInRecord(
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

export function booleanRecordsEqual(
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

export function isPersistentStatusActive(status: PersistentRunView_Serialize["status"]): boolean {
  return (
    status === "planning" ||
    status === "working" ||
    status === "verifying" ||
    status === "auditing" ||
    status === "resting"
  );
}

export function isSwarmStatusActive(status: SwarmRunView_Serialize["status"]): boolean {
  return (
    status === "planning" ||
    status === "running" ||
    status === "integrating" ||
    status === "verifying"
  );
}

export const SWARM_PROGRESS_COALESCE_MS = 300;
export const SWARM_TERMINAL_PHASES = new Set<string>([
  "ready",
  "applied",
  "discarded",
  "failed",
  "cancelled",
]);

export interface SwarmProgressCoalesceEntry {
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

export function syncPendingInterruptIds(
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

export function syncModeRunningIds(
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

export function syncSessionsById(
  prevByProject: Record<string, SessionSummary[]>,
  prevById: Record<string, SessionSummary>,
  nextByProject: Record<string, SessionSummary[]>,
): Record<string, SessionSummary> {
  if (prevByProject === nextByProject) {
    return prevById;
  }
  let nextById: Record<string, SessionSummary> | null = null;
  const ensureCloned = () => {
    if (!nextById) {
      nextById = { ...prevById };
    }
    return nextById;
  };

  for (const pid of Object.keys(prevByProject)) {
    if (!(pid in nextByProject)) {
      const removedList = prevByProject[pid];
      if (removedList && removedList.length > 0) {
        const target = ensureCloned();
        for (const session of removedList) {
          delete target[session.id];
        }
      }
    }
  }

  for (const [pid, nextList] of Object.entries(nextByProject)) {
    const prevList = prevByProject[pid];
    if (prevList === nextList) {
      continue;
    }
    const target = ensureCloned();
    if (prevList && prevList.length > 0) {
      const nextIds = new Set<string>();
      for (const session of nextList) {
        nextIds.add(session.id);
      }
      for (const session of prevList) {
        if (!nextIds.has(session.id)) {
          delete target[session.id];
        }
      }
    }
    for (const session of nextList) {
      target[session.id] = session;
    }
  }

  return nextById ?? prevById;
}

export function enrichDerivedAppStatePatch(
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
    const nextSessionsById = syncSessionsById(
      state.sessionsByProject,
      state.sessionsById,
      patch.sessionsByProject,
    );
    if (nextSessionsById !== state.sessionsById) {
      extra = { sessionsById: nextSessionsById };
    }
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

export function createInitialAppState(runtime: RuntimeMode): AppState {
  return {
    runtime,
    appInfo: null,
    projects: [],
    activeProjectId: GENERAL_PROJECT_ID,
    includeArchived: false,
    sessionsByProject: {},
    sessionsById: {},
    activeSessionId: null,
    activeMainView: "chat",
    integrationsTab: "catalog",
    integrationsFocusConnectorId: null,
    integrationsFocusAccountId: null,
    integrationsOpenAddMcpNonce: 0,
    selectedAutomationId: null,
    automationsCreateModalOpen: false,
    automationsCreateModalInitialPrompt: "",
    automationsEditingId: null,
    automationCapabilities: null,
    automationCapabilitiesLoading: false,
    seenAutomationRunAtById: {},
    sidebarOpen: true,
    settingsOpen: false,
    activeSettingsSection: "general",
    activeSettingsSubTab: null,
    newProjectModalOpen: false,
    newAgentModalOpen: false,
    splitSessionId: null,
    openCodeFiles: [],
    activeCodeFilePath: null,
    codeFileReloadNonce: 0,
    worktreeStatusBySession: {},
    loading: false,
    error: null,
    providerStatuses: [],
    providersLoading: false,
    externalRuntimes: [],
    externalRuntimesLoading: false,
    lspStatus: null,
    lspLoading: false,
    browserStatus: null,
    browserLoading: false,
    voiceConfig: null,
    voiceConfigLoading: false,
    audioInputDevices: [],
    audioDevicesLoading: false,
    voiceDownloadProgress: null,
    activeBrowserUrlBySession: {},
    browserSplitOpen: false,
    browserSplitDismissedBySession: {},
    activeMcpAppView: null,
    terminals: [],
    terminalShells: [],
    terminalShellsLoading: false,
    terminalConfig: null,
    terminalConfigLoading: false,
    terminalSplitOpen: false,
    activeTerminalId: null,
    terminalScopeFilter: "session",
    credentialAccounts: null,
    credentialAccountsLoading: false,
    localDiscoveries: [],
    localLoading: false,
    transcriptsBySession: {},
    transcriptLruOrder: [],
    activeStreamingSessionIds: {},
    activePendingInterruptSessionIds: {},
    activeModeRunningIds: { arena: {}, persistent: {}, swarm: {} },
    queuedMessagesBySession: {},
    queuePausedBySession: {},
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
    sessionPermissionModeBySession: {},
    draftPermissionMode: null,
    executionEnvironmentsByProject: {},
    executionEnvironmentsLoading: false,
    sshHosts: [],
    sshHostsLoading: false,
    previewTunnels: [],
    previewTunnelsLoading: false,
    webauthnStatus: null,
    osWatcherStatus: null,
    quickOverlayOpen: false,
    draftExecutionDeviceId: null,
    draftExecutionSshHost: null,
    draftIsolationMode: "local-checkout",
    pendingEnvironmentFork: null,
    permissionPolicyLoading: false,
    planMode: false,
    plansBySession: {},
    todosBySession: {},
    subagentsBySession: {},
    sessionMailBySession: {},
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
    remoteHostStatus: null,
    remoteHostLoading: false,
    syncStatus: null,
    syncLoading: false,
    trustedP2pPeers: [],
    computerPairingInvite: null,
    updateCheckResult: null,
    updateProgress: null,
    updateInstalling: false,
    updateInstalledVersion: null,
    updateDismissedVersion: null,
    updateInstallError: null,
    recoveryTasks: [],
    backgroundProcesses: [],
    wakeLockActive: false,
    webSearchConfig: null,
    subagentRoleRoutes: null,
    commandPaletteOpen: false,
    commandPaletteCategory: "all",
    checkpointsOpen: false,
    composerDraftRequest: null,
    hasDraftBySessionId: {},
    navHistory: [],
    navIndex: -1,
    reflexes: [],
    reflexesLoading: false,
    reflexesOpen: false,
    reflexCompileDraft: null,
    reflexRunsById: {},
    liveReflexRun: null,
    reflexSuggestions: [],
    reflexSuggestionsLoading: false,
    reflexOverlayBusy: false,
    arenaOpen: false,
    arenaDefaultsOnly: false,
    arenaInitialPrompt: "",
    arenaDefaults: null,
    arenaRunning: false,
    arenaRunningSessionId: null,
    arenaCancellingSessionId: null,
    arenaGrafting: false,
    arenaGraftStatusBySession: {},
    arenaApplying: false,
    arenaRunsBySession: {},
    arenaAppliedNoticeBySession: {},
    arenaPanelDismissedBySession: {},
    persistentOpen: false,
    persistentDefaultsOnly: false,
    persistentInitialGoal: "",
    persistentDefaults: null,
    persistentRunsBySession: {},
    persistentApplying: false,
    persistentAppliedNoticeBySession: {},
    swarmOpen: false,
    swarmDefaultsOnly: false,
    swarmInitialPrompt: "",
    swarmDefaults: null,
    swarmRunsBySession: {},
    swarmApplying: false,
    swarmAppliedNoticeBySession: {},
    connectorDescriptors: [],
    connectorAccounts: [],
    connectorBindings: [],
    connectorsLoading: false,
    connectorAuthProgress: null,
    attachIntegrationModalParentId: null,
    treeBlueprints: [],
    treeBlueprintsLoading: false,
  };
}

export function resolveFallbackProjectId(
  projects: readonly Project[],
  preferredId: string,
): string {
  if (projects.some((project) => project.id === preferredId)) {
    return preferredId;
  }
  if (projects.some((project) => project.id === GENERAL_PROJECT_ID)) {
    return GENERAL_PROJECT_ID;
  }
  return projects[0]?.id ?? GENERAL_PROJECT_ID;
}

export type StoreSet = StoreApi<AppStore>["setState"];
export type StoreGet = StoreApi<AppStore>["getState"];

export interface StoreSliceContext {
  client: DesktopClient;
  liveStreamStore: LiveStreamStoreHook;
  set: StoreSet;
  get: StoreGet;
  nextPolicySeq: (pid: string | null) => number;
  isPolicySeqCurrent: (pid: string | null, seq: number) => boolean;
  nextDesktopPrefsSeq: () => number;
  isDesktopPrefsSeqCurrent: (seq: number) => boolean;
  foregroundCompletedAt: Map<string, number>;
  foregroundActiveSessions: Set<string>;
  backgroundStreamBuffers: Map<string, ReturnType<typeof createStreamBuffer>>;
  checkedNoPersistentSessions: Set<string>;
  checkedNoSwarmSessions: Set<string>;
  inFlightCheckpoints: Map<string, Promise<CheckpointRecord[]>>;
  inFlightTranscripts: Map<string, Promise<SessionTranscriptView_Serialize | null>>;
  inFlightMail: Map<string, Promise<SessionMailRecord_Serialize[]>>;
  getOrCreateBackgroundStreamBuffer: (sessionId: string) => ReturnType<typeof createStreamBuffer>;
  disposeBackgroundStreamBuffer: (sessionId: string) => void;
  clearSwarmProgressCoalescer: (sessionId: string) => void;
  clearAllSwarmProgressCoalescers: () => void;
  cleanupSessionSideEffects: (sessionId: string) => void;
  applyTranscriptLru: (
    state: AppState,
    sessionId: string,
    transcript?: SessionTranscriptView_Serialize,
    options?: { activeSessionId?: string | null; splitSessionId?: string | null },
  ) => { patch: Partial<AppState>; evictedIds: string[] };
  touchTranscriptLru: (
    sessionId: string,
    options?: { activeSessionId?: string | null; splitSessionId?: string | null },
  ) => void;
  scheduleSwarmProgressSync: (
    sessionId: string,
    event: ModeProgressEvent_Deserialize,
    projectId: string | null,
    loadedRun: SwarmRunView_Serialize | null,
  ) => void;
  applyNonDeltaTurnEvent: (sessionId: string, event: TurnEvent_Deserialize) => void;
  reconcileSelectedModel: () => void;
  upsertSessionInList: (session: SessionSummary_Serialize) => void;
  recordNavEntry: (projectId: string, sessionId: string | null) => void;
  reconcileCachedSessionModel: (session: SessionSummary) => void;
  isTranscriptFresh: (state: AppState, sessionId: string) => boolean;
  shouldLoadPersistentForSession: (
    state: AppState,
    sessionId: string,
    transcriptFresh: boolean,
  ) => boolean;
  shouldLoadSwarmForSession: (
    state: AppState,
    sessionId: string,
    transcriptFresh: boolean,
  ) => boolean;
  activateSession: (
    targetProjectId: string,
    sessionId: string | null,
    navUpdate: "record" | number,
  ) => Promise<void>;
  loadSessionsForProject: (projectId: string, preferredSessionId?: string | null) => Promise<void>;
  syncCatalogAndSelection: (refreshRemote?: boolean) => Promise<void>;
  syncSubscriptionsAndProviders: () => Promise<CredentialAccountsOverview>;
}

export type SliceCreator<TSlice> = (ctx: StoreSliceContext) => TSlice;

export type WorkspaceSlice = Pick<
  AppActions,
  | "bootstrap"
  | "selectProject"
  | "createProject"
  | "updateProject"
  | "deleteProject"
  | "setIncludeArchived"
  | "selectSession"
  | "goBackSession"
  | "goForwardSession"
  | "setCheckpointsOpen"
  | "toggleCheckpointsOpen"
  | "startNewConversation"
  | "createSession"
  | "deleteSession"
  | "updateSessionMetadata"
  | "markSessionRead"
  | "markProjectRead"
  | "markAllSessionsRead"
  | "reorderSessions"
  | "forkSessionLatest"
  | "getComposerDraft"
  | "setComposerDraft"
  | "pickFolders"
  | "toggleSidebar"
  | "openIntegrations"
  | "closeIntegrations"
  | "setIntegrationsTab"
  | "clearIntegrationsFocus"
  | "openSettings"
  | "closeSettings"
  | "setActiveSettingsSection"
  | "setNewProjectModalOpen"
  | "clearError"
  | "renameSession"
  | "openPathInOs"
  | "setCommandPaletteOpen"
  | "setCommandPaletteCategory"
  | "toggleCommandPalette"
  | "searchSessions"
  | "setNewAgentModalOpen"
  | "setSplitSessionId"
  | "openCodeFile"
  | "selectCodeFileTab"
  | "closeCodeFileTab"
  | "closeCodeSplit"
  | "readWorkspaceFilePreview"
  | "saveLocalFileAs"
  | "createAgentSession"
  | "updateSessionAgentConfig"
  | "sendSessionMail"
  | "refreshWorktreeStatus"
  | "applySessionWorktree"
  | "discardSessionWorktree"
  | "pruneOrphanWorktrees"
  | "handleBackgroundTurnEvent"
  | "handleSessionStateChanged"
  | "handleSessionUpserted"
  | "handleMailboxUpdated"
  | "handleSessionInterruptRequested"
  | "clearSessionLiveState"
  | "loadRemoteHostStatus"
  | "setRemoteHostEnabled"
  | "updateRemoteHostConfig"
  | "startRemotePairing"
  | "cancelRemotePairing"
  | "confirmRemotePairing"
  | "rejectRemotePairing"
  | "renamePairedDevice"
  | "revokePairedDevice"
  | "handleRemoteHostStatusChanged"
  | "subscribeRemoteStatusEvents"
  | "loadSyncStatus"
  | "probeSyncFolder"
  | "configureSyncFolder"
  | "configureSyncS3"
  | "configureSyncWebdav"
  | "configureSyncGoogleDrive"
  | "cancelSyncGoogleDriveAuth"
  | "disableSync"
  | "runSyncNow"
  | "getSyncRecoveryCode"
  | "startComputerPairing"
  | "cancelComputerPairing"
  | "pairWithComputer"
  | "loadTrustedP2pPeers"
  | "removeTrustedP2pPeer"
  | "bindProjectLocalRoots"
  | "loadExecutionEnvironments"
  | "setConversationExecutionTarget"
  | "loadSshHosts"
  | "setConversationSshHost"
  | "configureSshHost"
  | "connectSshHost"
  | "disconnectSshHost"
  | "loadPreviewTunnels"
  | "createPreviewTunnel"
  | "revokePreviewTunnel"
  | "peekTerminalSnapshot"
  | "loadWebauthnStatus"
  | "transcribeRemoteAudio"
  | "queueComposerDraftText"
  | "loadOsWatcherStatus"
  | "sendWakeOnLan"
  | "setQuickOverlayOpen"
  | "toggleQuickOverlayOpen"
  | "setConversationIsolationMode"
  | "confirmPendingEnvironmentFork"
  | "dismissPendingEnvironmentFork"
  | "switchLocalGitBranch"
  | "refreshSyncedWorkspaceData"
  | "handleSyncStatusChanged"
  | "subscribeSyncStatusEvents"
  | "subscribeAppEvent"
  | "reset"
>;

export type ChatSlice = Pick<
  AppActions,
  | "loadTranscript"
  | "sendMessage"
  | "loadQueuedMessages"
  | "enqueueMessage"
  | "updateQueuedMessage"
  | "removeQueuedMessage"
  | "sendQueuedMessageEarly"
  | "handleSessionQueueChanged"
  | "drainNextQueuedMessage"
  | "cancelActiveTurn"
  | "compactActiveSession"
  | "forkFromMessage"
  | "attachImage"
  | "exportMarkdown"
  | "resolveInterrupt"
  | "loadCheckpoints"
  | "previewRestore"
  | "restoreCheckpoint"
  | "undoLastCheckpoint"
  | "undoToMessage"
  | "clearComposerDraftRequest"
  | "setPlanMode"
  | "togglePlanMode"
  | "loadSessionPlans"
  | "loadSessionMail"
  | "decidePlan"
  | "approveAndExecutePlan"
  | "requestPlanChanges"
  | "declinePlan"
>;

export type ModelsSlice = Pick<
  AppActions,
  | "refreshProviderStatuses"
  | "refreshExternalRuntimes"
  | "refreshExternalRuntimeModels"
  | "startExternalRuntimeLogin"
  | "addExternalRuntimeAccount"
  | "renameExternalRuntimeAccount"
  | "setDefaultExternalRuntimeAccount"
  | "removeExternalRuntimeAccount"
  | "setExternalRuntimeBinaryPath"
  | "testCustomAcpAgent"
  | "addCustomAcpAgent"
  | "removeCustomAcpAgent"
  | "refreshCredentialAccounts"
  | "addApiKeyAccount"
  | "testApiKeyAccount"
  | "renameCredentialAccount"
  | "setDefaultCredentialAccount"
  | "deleteCredentialAccount"
  | "discoverLocalEndpoints"
  | "createLocalEndpoint"
  | "updateLocalEndpoint"
  | "deleteLocalEndpoint"
  | "upsertLocalModelOverride"
  | "deleteLocalModelOverride"
  | "setSelectedModel"
  | "selectModelWithPrefs"
  | "inheritParentSessionRoute"
  | "setSelectedEffort"
  | "setSelectedContextWindow"
  | "setSelectedSpeedMode"
  | "setModelVisibility"
  | "refreshCatalog"
  | "handleCatalogUpdated"
  | "loadWebSearchConfig"
  | "saveWebSearchConfig"
  | "loadSubagentRoleRoutes"
  | "saveSubagentRoleRoutes"
>;

export type ExtensionsSlice = Pick<
  AppActions,
  | "refreshLspStatus"
  | "updateLspConfig"
  | "refreshBrowserStatus"
  | "updateBrowserConfig"
  | "clearBrowserProfileData"
  | "closeSessionBrowser"
  | "handleBrowserStateChanged"
  | "openBrowserSplit"
  | "closeBrowserSplit"
  | "toggleBrowserSplit"
  | "startBrowserScreencast"
  | "stopBrowserScreencast"
  | "browserNavigateUrl"
  | "browserNavigateHistory"
  | "browserDispatchInput"
  | "browserResizeViewport"
  | "loadVoiceConfig"
  | "saveVoiceConfig"
  | "loadAudioInputDevices"
  | "getVoiceSessionState"
  | "startVoiceRecording"
  | "stopVoiceRecording"
  | "cancelVoiceRecording"
  | "downloadVoiceModel"
  | "cancelVoiceDownload"
  | "deleteVoiceModel"
  | "unloadVoiceModel"
  | "handleVoiceDownloadProgress"
  | "subscribeVoiceSessionEvents"
  | "subscribeVoiceDownloadProgress"
  | "loadPermissionPolicy"
  | "savePermissionPolicy"
  | "resetProjectPermissionPolicy"
  | "setActiveProjectPermissionMode"
  | "setConversationPermissionMode"
  | "loadPendingReviews"
  | "approveReviewProposal"
  | "rejectReviewProposal"
  | "loadMemoryAndSkills"
  | "saveMemoryContent"
  | "updateArchivistConfig"
  | "undoMemoryAutoWrite"
  | "consolidateMemory"
  | "handleMemoryUpdated"
  | "openEvolveModal"
  | "closeEvolveModal"
  | "loadPolicyOverview"
  | "savePolicyContent"
  | "rollbackPolicyVersion"
  | "previewPolicyEvolve"
  | "runPolicyEvolve"
  | "loadPluginsAndMcp"
  | "installPluginFromFolder"
  | "installPluginFromGithub"
  | "setPluginEnabled"
  | "uninstallPlugin"
  | "approveMcpStdioServer"
  | "refreshMcpServerTools"
  | "openMcpAppLink"
  | "openMcpAppSplit"
  | "closeMcpAppSplit"
  | "callMcpAppTool"
  | "updateMcpAppModelContext"
  | "sanitizeMcpAppMessage"
  | "saveUserMcpServer"
  | "setUserMcpServerEnabled"
  | "deleteUserMcpServer"
  | "searchMcpRegistry"
  | "loadSchedules"
  | "createSchedule"
  | "updateSchedule"
  | "deleteSchedule"
  | "pauseSchedule"
  | "resumeSchedule"
  | "runScheduleNow"
  | "runSchedulePreview"
  | "cancelScheduleRun"
  | "promoteAutomationSession"
  | "loadAutomationCapabilities"
  | "draftAutomationFromPrompt"
  | "setActiveMainView"
  | "openAutomationsHub"
  | "selectAutomation"
  | "openCreateAutomationModal"
  | "closeCreateAutomationModal"
  | "handleScheduleUpdated"
  | "handleScheduleRunUpdated"
  | "loadScheduleRuns"
  | "loadProjectHooks"
  | "approveHooksDir"
  | "revokeHooksDir"
  | "runDiagnostics"
  | "runStorageGc"
  | "runSecretScrub"
  | "loadTrajectoryTelemetry"
  | "updateTrajectoryConfig"
  | "exportTrajectoriesJsonl"
  | "clearTrajectories"
  | "loadDesktopPreferences"
  | "updateDesktopPreferences"
  | "checkForUpdates"
  | "checkForUpdatesSilent"
  | "handleUpdateProgressEvent"
  | "installAvailableUpdate"
  | "relaunchApp"
  | "finishStartup"
  | "dismissUpdateBanner"
  | "loadRecoveryState"
  | "resumeRecoveryTask"
  | "dismissRecoveryTask"
  | "handleRecoveryUpdated"
  | "handleWakeLockChanged"
  | "loadBackgroundProcesses"
  | "getBackgroundProcessLogs"
  | "stopBackgroundProcess"
  | "dismissBackgroundProcess"
  | "handleBackgroundProcessesUpdated"
>;

export type ModesSlice = Pick<
  AppActions,
  | "openReflexes"
  | "closeReflexes"
  | "loadReflexes"
  | "compileSessionToReflex"
  | "dismissReflexCompileDraft"
  | "saveReflex"
  | "deleteReflex"
  | "runReflex"
  | "cancelReflexRun"
  | "loadReflexRuns"
  | "loadReflexSuggestions"
  | "dismissReflexSuggestion"
  | "applyReflexOverlay"
  | "discardReflexOverlay"
  | "handleReflexRunEvent"
  | "openArena"
  | "closeArena"
  | "loadArenaDefaults"
  | "saveArenaDefaults"
  | "launchQuickArena"
  | "runArena"
  | "cancelArenaRun"
  | "discardArenaRun"
  | "dismissInlineArenaPanel"
  | "applyArenaLane"
  | "graftArenaLanes"
  | "applyArenaGraft"
  | "openPersistent"
  | "closePersistent"
  | "loadPersistentDefaults"
  | "savePersistentDefaults"
  | "loadPersistentRunForSession"
  | "launchQuickPersistent"
  | "startPersistentRun"
  | "pausePersistentRun"
  | "resumePersistentRun"
  | "steerPersistentRun"
  | "cancelPersistentRun"
  | "applyPersistentRun"
  | "discardPersistentRun"
  | "openSwarm"
  | "closeSwarm"
  | "loadSwarmDefaults"
  | "saveSwarmDefaults"
  | "loadSwarmRunForSession"
  | "launchQuickSwarm"
  | "runSwarm"
  | "cancelSwarmRun"
  | "cancelSwarmWorker"
  | "sendSwarmMessage"
  | "applySwarmRun"
  | "discardSwarmRun"
  | "handleModeProgressEvent"
>;

export type ConnectorsSlice = Pick<
  AppActions,
  | "loadConnectorsOverview"
  | "startConnectorOauth"
  | "connectConnectorSecret"
  | "importConnectorLocal"
  | "cancelConnectorAuth"
  | "testConnectorAccount"
  | "updateConnectorAccount"
  | "deleteConnectorAccount"
  | "upsertConnectorBinding"
  | "deleteConnectorBinding"
  | "listConnectorTools"
  | "startConnectorPairing"
  | "listPendingPairings"
  | "confirmConnectorPairing"
  | "openAttachIntegrationModal"
  | "closeAttachIntegrationModal"
  | "attachIntegrationThread"
  | "updateIntegrationThread"
  | "markIntegrationThreadRead"
  | "loadTreeBlueprints"
  | "saveTreeBlueprintFromSession"
  | "instantiateTreeBlueprint"
  | "deleteTreeBlueprint"
  | "handleConnectorStatusChanged"
  | "handleConnectorAuthProgress"
  | "clearConnectorAuthProgress"
  | "subscribeConnectorStatusEvents"
  | "subscribeConnectorAuthProgress"
>;

export type TerminalSlice = Pick<
  AppActions,
  | "loadTerminals"
  | "loadTerminalShells"
  | "loadTerminalConfig"
  | "updateTerminalConfig"
  | "handleTerminalsUpdated"
  | "openTerminalSplit"
  | "closeTerminalSplit"
  | "toggleTerminalSplit"
  | "selectTerminalTab"
  | "setTerminalScopeFilter"
  | "createUserTerminal"
  | "attachTerminalStream"
  | "detachTerminalStream"
  | "writeUserTerminal"
  | "resizeTerminal"
  | "ackTerminalStream"
  | "takeTerminalControl"
  | "handBackTerminal"
  | "setTerminalShare"
  | "signalTerminal"
  | "closeTerminal"
>;

import { Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  type AddApiKeyAccountResult_Serialize,
  type AppInfo,
  type ApplyArenaOutcome_Serialize,
  type ApplyPersistentOutcome_Serialize,
  type ApplySwarmOutcome_Serialize,
  type ArchivistConfig_Deserialize,
  type ArchivistConfig_Serialize,
  type ArenaDefaultsConfig_Deserialize,
  type ArenaDefaultsConfig_Serialize,
  type ArenaRunView_Serialize,
  type AttachedImageView,
  type AttachIntegrationThreadInput_Deserialize,
  type AudioInputDeviceView,
  type AutomationCapabilitiesCatalog_Serialize,
  type AutomationDraft_Serialize,
  type AutomationPreviewResult,
  type BackgroundProcessLogsView_Serialize,
  type BackgroundProcessSummary_Serialize,
  type BrowserConfig_Deserialize,
  type BrowserInputEvent_Deserialize,
  type BrowserNavDirection,
  type BrowserRuntimeStatus_Serialize,
  type BrowserViewportState,
  type CatalogModel_Serialize,
  type CheckpointRecord,
  type CompactionOutcomeView,
  type CompiledReflexDraft_Serialize,
  type ComputerPairingInvite,
  type ConfigureSshHostInput_Deserialize,
  type ConfigureSyncFolderInput_Deserialize,
  type ConfigureSyncGoogleDriveInput_Deserialize,
  type ConfigureSyncResult_Serialize,
  type ConfigureSyncS3Input_Deserialize,
  type ConfigureSyncWebDavInput_Deserialize,
  type ConnectConnectorSecretInput_Deserialize,
  type ConnectorAccountView_Serialize,
  type ConnectorAuthProgressEvent_Deserialize,
  type ConnectorBindingRecord,
  type ConnectorHealthResult_Serialize,
  type ConnectorOverview_Serialize,
  type ConnectorStatusChangedEvent_Deserialize,
  type ConnectorToolView,
  type CreateAgentSessionRequest_Deserialize,
  type CreateLocalEndpointInput,
  type CreatePreviewTunnelInput_Deserialize,
  type CreateProjectInput,
  type CreateScheduleInput_Deserialize,
  type CreateSessionInput_Deserialize,
  type CredentialAccountRecord_Serialize,
  type CredentialAccountsOverview,
  type CustomAcpAgentInput_Deserialize,
  type CustomAcpHandshakeResult_Serialize,
  commands,
  type DesktopPreferences_Deserialize,
  type DesktopPreferences_Serialize,
  type DiagnosticsReport_Serialize,
  type EnqueueChatMessageInput_Deserialize,
  type ExecutionEnvironmentsView_Serialize,
  type ExecutionTargetUpdateOutcome_Serialize,
  type ExternalRuntimeLoginOutcome_Serialize,
  type ExternalRuntimeStatus_Serialize,
  type GenerateSessionTitleInput_Deserialize,
  type GraftArenaInput_Deserialize,
  type HooksTrustStatusView_Serialize,
  type ImportConnectorLocalInput_Deserialize,
  type InitSyncVaultResult,
  type InstantiateTreeBlueprintInput_Deserialize,
  type InstantiateTreeBlueprintResult_Serialize,
  type InterruptResponse_Deserialize,
  type KeyValidationResult_Serialize,
  type LocalEndpointDiscovery_Serialize,
  type LocalEndpointRecord,
  type LocalModelOverrideRecord_Serialize,
  type LocalWhisperModelId,
  type LspConfig_Deserialize,
  type LspStatusOverview_Serialize,
  type MailboxMessageStatus,
  type MarkReadOutcome,
  type McpAppToolCallResponse_Serialize,
  type McpAppViewSummary_Serialize,
  type McpRegistryServerEntry,
  type McpServerStatusView,
  type McpToolDescriptor,
  type MemoryAutoWriteRecord_Serialize,
  type MemoryConsolidateOutcome,
  type MemoryContentsView_Serialize,
  type MeshFetchedFile,
  type MeshProxyLocalModelResponse,
  type MessageSearchHit,
  type ModelTier,
  type OsWatcherRuntimeStatus,
  type PairedDeviceRecord_Serialize,
  type PairingChallengeView_Serialize,
  type PendingPairingCandidate_Serialize,
  type PermissionMode,
  type PermissionPolicy_Deserialize,
  type PermissionPolicy_Serialize,
  type PersistentDefaultsConfig_Deserialize,
  type PersistentDefaultsConfig_Serialize,
  type PersistentRunView_Serialize,
  type PlanRecord_Serialize,
  type PlanStatus,
  type PluginSummary_Serialize,
  type PolicyEvolvePreview_Serialize,
  type PolicyEvolveProgress,
  type PolicyEvolveReport_Serialize,
  type PolicyOverviewView_Serialize,
  type PreviewTunnelView_Serialize,
  type Project,
  type ProviderStatusView_Serialize,
  type QueuedMessage,
  type RecoveryStateSnapshot_Serialize,
  type ReflexRecord_Serialize,
  type ReflexRunRecord_Serialize,
  type ReflexSuggestion,
  type RemoteAudioTranscriptionView,
  type RemoteHostStatus_Serialize,
  type RemotePairingChallenge,
  type RestoreOutcome,
  type RestorePlan,
  type ReviewProposalView_Serialize,
  type RunArenaInput_Deserialize,
  type RunPolicyEvolveInput_Deserialize,
  type RunReflexInput_Deserialize,
  type RunSwarmInput_Deserialize,
  type SaveReflexInput_Deserialize,
  type SaveSubagentRoleRoutesInput,
  type SaveTreeBlueprintInput_Deserialize,
  type SaveUserMcpServerInput_Deserialize,
  type SaveVoiceConfigInput_Deserialize,
  type SaveWebSearchConfigInput_Deserialize,
  type ScheduleRecord_Serialize,
  type ScheduleRunRecord_Serialize,
  type SecretScrubReport,
  type SendChatInput_Deserialize,
  type SendEarlyResult_Serialize,
  type SendSessionMailRequest_Deserialize,
  type SendSessionMailResponse_Serialize,
  type SessionMailRecord_Serialize,
  type SessionSummary,
  type SessionSummary_Serialize,
  type SessionTranscriptView_Serialize,
  type ShellProfile_Serialize,
  type SkillSummaryView_Serialize,
  type SshHostOption_Serialize,
  type SshTunnelConnectionStatus_Serialize,
  type StartConnectorOAuthInput_Deserialize,
  type StartPersistentRunInput_Deserialize,
  type StorageGcReport,
  type SubagentRoleRoutesView,
  type SwarmDefaultsConfig_Deserialize,
  type SwarmDefaultsConfig_Serialize,
  type SwarmRunView_Serialize,
  type SwitchLocalGitBranchResult_Serialize,
  type SyncFolderProbe_Serialize,
  type SyncRunReport,
  type SyncStatusView_Serialize,
  type TerminalCreateInput_Deserialize,
  type TerminalMeta_Serialize,
  type TerminalPeekSnapshot,
  type TerminalStreamEvent_Deserialize,
  type TerminalToolConfig_Deserialize,
  type TerminalToolConfig_Serialize,
  type TrajectoryConfig,
  type TrajectoryStats_Serialize,
  type TreeBlueprint_Serialize,
  type TrustedPeerRecord_Serialize,
  type TurnEvent_Deserialize,
  type UndoToMessageOutcome_Serialize,
  type UpdateCheckResult_Serialize,
  type UpdateConnectorAccountCmdInput_Deserialize,
  type UpdateInstallResult_Serialize,
  type UpdateIntegrationThreadCmdInput_Deserialize,
  type UpdateLocalEndpointInput_Deserialize,
  type UpdateProjectInput_Deserialize,
  type UpdateRemoteConfigInput_Deserialize,
  type UpdateScheduleInput_Deserialize,
  type UpdateSessionAgentConfigRequest_Deserialize,
  type UpdateSessionExecutionTargetInput_Deserialize,
  type UpdateSessionMetadataInput_Deserialize,
  type UpdateSessionRouteInput_Deserialize,
  type UpdateSessionRouteResult_Serialize,
  type UpsertConnectorBindingInput_Deserialize,
  type UpsertLocalModelOverrideInput_Deserialize,
  type VoiceConfigView_Serialize,
  type VoiceDownloadProgressEvent_Deserialize,
  type VoiceSessionEvent_Deserialize,
  type VoiceSessionState,
  type VoiceTranscriptionResult_Serialize,
  type WebAuthnStatusView_Serialize,
  type WebSearchConfigView_Serialize,
  type WolResult,
  type WorkspaceFilePreview,
  type WorkspaceIsolationMode,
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
  connectorRead: "ask",
  connectorWrite: "ask",
  shellPrefixAllowlist: [],
  projectAllowedTools: [],
  denyRules: [],
};

export type RuntimeMode = "desktop" | "remote" | "preview";

export interface DesktopClient {
  readonly mode: RuntimeMode;
  subscribeAppEvent<T>(eventName: string, listener: (payload: T) => void): () => void;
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
  listSessionMailActivity(
    sessionId: string,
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
  listQueuedMessages(sessionId: string): Promise<QueuedMessage[]>;
  enqueueChatMessage(input: EnqueueChatMessageInput_Deserialize): Promise<QueuedMessage>;
  updateQueuedMessage(sessionId: string, messageId: string, text: string): Promise<QueuedMessage>;
  removeQueuedMessage(sessionId: string, messageId: string): Promise<boolean>;
  popNextQueuedMessage(sessionId: string): Promise<QueuedMessage | null>;
  sendQueuedMessageEarly(sessionId: string, messageId: string): Promise<SendEarlyResult_Serialize>;
  compactSession(sessionId: string, instructions?: string | null): Promise<CompactionOutcomeView>;
  forkSession(
    sessionId: string,
    upToSeq: number,
    newTitle?: string | null,
  ): Promise<SessionSummary_Serialize>;
  updateSessionTitle(sessionId: string, title: string): Promise<SessionSummary_Serialize>;
  updateSessionRoute(
    input: UpdateSessionRouteInput_Deserialize,
  ): Promise<UpdateSessionRouteResult_Serialize>;
  updateSessionMetadata(
    sessionId: string,
    input: UpdateSessionMetadataInput_Deserialize,
  ): Promise<SessionSummary_Serialize>;
  markSessionRead(sessionId: string, includeChildren?: boolean): Promise<MarkReadOutcome>;
  markProjectRead(projectId: string): Promise<MarkReadOutcome>;
  markAllSessionsRead(): Promise<MarkReadOutcome>;
  reorderSessions(
    projectId: string,
    orderedSessionIds: string[],
  ): Promise<SessionSummary_Serialize[]>;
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
  listCredentialAccounts(): Promise<CredentialAccountsOverview>;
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
  setDefaultCredentialAccount(accountId: string): Promise<CredentialAccountsOverview>;
  deleteCredentialAccount(accountId: string): Promise<CredentialAccountsOverview>;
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
  getSessionPermissionMode(sessionId: string): Promise<PermissionMode | null>;
  setSessionPermissionMode(
    sessionId: string,
    mode: PermissionMode | null,
  ): Promise<PermissionMode | null>;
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
  readWorkspaceFilePreview(projectId: string | null, path: string): Promise<WorkspaceFilePreview>;
  saveLocalFileAs(
    projectId: string | null,
    source: string,
    suggestedName?: string | null,
  ): Promise<string | null>;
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
  getArchivistConfig(): Promise<ArchivistConfig_Serialize>;
  updateArchivistConfig(config: ArchivistConfig_Deserialize): Promise<ArchivistConfig_Serialize>;
  listMemoryAutoWrites(): Promise<MemoryAutoWriteRecord_Serialize[]>;
  undoMemoryAutoWrite(id: string): Promise<MemoryAutoWriteRecord_Serialize[]>;
  consolidateMemory(projectId: string | null): Promise<MemoryConsolidateOutcome>;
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
  listSessionMcpAppViews(sessionId: string): Promise<McpAppViewSummary_Serialize[]>;
  openMcpAppLink(url: string): Promise<string>;
  callMcpAppTool(
    viewId: string,
    toolName: string,
    argumentsJson: string,
  ): Promise<McpAppToolCallResponse_Serialize>;
  updateMcpAppModelContext(viewId: string, contentText: string): Promise<void>;
  sanitizeMcpAppMessage(viewId: string, text: string): Promise<string>;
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
  runSchedulePreview(id: string): Promise<AutomationPreviewResult>;
  cancelScheduleRun(id: string): Promise<boolean>;
  promoteAutomationSession(sessionId: string): Promise<SessionSummary>;
  listAutomationCapabilities(
    projectId: string | null,
  ): Promise<AutomationCapabilitiesCatalog_Serialize>;
  draftAutomationFromPrompt(
    naturalLanguage: string,
    activeProjectId: string | null,
  ): Promise<AutomationDraft_Serialize>;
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
  installAvailableUpdate(): Promise<UpdateInstallResult_Serialize>;
  relaunchApp(): Promise<void>;
  finishStartup(): Promise<void>;
  getRecoveryState(): Promise<RecoveryStateSnapshot_Serialize>;
  resumeRecoveryTask(taskId: string): Promise<RecoveryStateSnapshot_Serialize>;
  dismissRecoveryTask(taskId: string): Promise<RecoveryStateSnapshot_Serialize>;
  listBackgroundProcesses(): Promise<BackgroundProcessSummary_Serialize[]>;
  getBackgroundProcessLogs(
    processId: string,
    tailLines?: number | null,
  ): Promise<BackgroundProcessLogsView_Serialize>;
  stopBackgroundProcess(processId: string): Promise<BackgroundProcessSummary_Serialize[]>;
  dismissBackgroundProcess(processId: string): Promise<BackgroundProcessSummary_Serialize[]>;
  getWebSearchConfig(): Promise<WebSearchConfigView_Serialize>;
  saveWebSearchConfig(
    input: SaveWebSearchConfigInput_Deserialize,
  ): Promise<WebSearchConfigView_Serialize>;
  getSubagentRoleRoutes(): Promise<SubagentRoleRoutesView>;
  saveSubagentRoleRoutes(input: SaveSubagentRoleRoutesInput): Promise<SubagentRoleRoutesView>;
  listExternalRuntimes(): Promise<ExternalRuntimeStatus_Serialize[]>;
  refreshExternalRuntimeModels(
    runtimeId: string,
    accountId?: string | null,
  ): Promise<CatalogModel_Serialize[]>;
  startExternalRuntimeLogin(
    runtimeId: string,
    accountId?: string | null,
    forceReauth?: boolean | null,
  ): Promise<ExternalRuntimeLoginOutcome_Serialize>;
  addExternalRuntimeAccount(
    runtimeId: string,
    label: string,
  ): Promise<ExternalRuntimeStatus_Serialize>;
  renameExternalRuntimeAccount(
    runtimeId: string,
    accountId: string,
    label: string,
  ): Promise<ExternalRuntimeStatus_Serialize>;
  setDefaultExternalRuntimeAccount(
    runtimeId: string,
    accountId: string,
  ): Promise<ExternalRuntimeStatus_Serialize>;
  removeExternalRuntimeAccount(
    runtimeId: string,
    accountId: string,
  ): Promise<ExternalRuntimeStatus_Serialize>;
  setExternalRuntimeBinaryPath(
    runtimeId: string,
    path: string | null,
  ): Promise<ExternalRuntimeStatus_Serialize>;
  testCustomAcpAgent(
    input: CustomAcpAgentInput_Deserialize,
  ): Promise<CustomAcpHandshakeResult_Serialize>;
  addCustomAcpAgent(
    input: CustomAcpAgentInput_Deserialize,
  ): Promise<ExternalRuntimeStatus_Serialize>;
  removeCustomAcpAgent(runtimeId: string): Promise<ExternalRuntimeStatus_Serialize[]>;
  getLspStatus(): Promise<LspStatusOverview_Serialize>;
  updateLspConfig(config: LspConfig_Deserialize): Promise<LspStatusOverview_Serialize>;
  getBrowserRuntimeStatus(): Promise<BrowserRuntimeStatus_Serialize>;
  updateBrowserConfig(config: BrowserConfig_Deserialize): Promise<BrowserRuntimeStatus_Serialize>;
  clearBrowserProfileData(): Promise<BrowserRuntimeStatus_Serialize>;
  closeSessionBrowser(sessionId: string): Promise<BrowserRuntimeStatus_Serialize>;
  startBrowserScreencast(
    sessionId: string,
    maxWidth?: number | null,
    maxHeight?: number | null,
  ): Promise<BrowserViewportState>;
  stopBrowserScreencast(sessionId: string): Promise<void>;
  browserNavigateUrl(sessionId: string, url: string): Promise<BrowserViewportState>;
  browserNavigateHistory(
    sessionId: string,
    direction: BrowserNavDirection,
  ): Promise<BrowserViewportState>;
  browserDispatchInput(sessionId: string, event: BrowserInputEvent_Deserialize): Promise<void>;
  browserResizeViewport(
    sessionId: string,
    width: number,
    height: number,
  ): Promise<BrowserViewportState>;
  compileReflexFromSession(sessionId: string): Promise<CompiledReflexDraft_Serialize>;
  listReflexes(projectId?: string | null): Promise<ReflexRecord_Serialize[]>;
  saveReflex(input: SaveReflexInput_Deserialize): Promise<ReflexRecord_Serialize>;
  deleteReflex(id: string): Promise<boolean>;
  runReflex(input: RunReflexInput_Deserialize): Promise<ReflexRunRecord_Serialize>;
  cancelReflexRun(runId: string): Promise<boolean>;
  listReflexRuns(reflexId: string, limit?: number | null): Promise<ReflexRunRecord_Serialize[]>;
  listReflexSuggestions(projectId: string): Promise<ReflexSuggestion[]>;
  dismissReflexSuggestion(projectId: string, signature: string): Promise<boolean>;
  applyReflexOverlay(runId: string): Promise<ReflexRunRecord_Serialize>;
  discardReflexOverlay(runId: string): Promise<ReflexRunRecord_Serialize>;
  getArenaDefaults(projectId?: string | null): Promise<ArenaDefaultsConfig_Serialize>;
  saveArenaDefaults(
    projectId: string | null,
    config: ArenaDefaultsConfig_Deserialize,
  ): Promise<ArenaDefaultsConfig_Serialize>;
  runArena(input: RunArenaInput_Deserialize): Promise<ArenaRunView_Serialize>;
  getArenaRun(runId: string): Promise<ArenaRunView_Serialize | null>;
  cancelArenaRun(runId: string): Promise<boolean>;
  discardArenaRun(runId: string): Promise<boolean>;
  applyArenaLane(runId: string, laneId: string): Promise<ApplyArenaOutcome_Serialize>;
  graftArenaLanes(input: GraftArenaInput_Deserialize): Promise<ArenaRunView_Serialize>;
  applyArenaGraft(runId: string): Promise<ApplyArenaOutcome_Serialize>;
  getPersistentDefaults(projectId?: string | null): Promise<PersistentDefaultsConfig_Serialize>;
  savePersistentDefaults(
    projectId: string | null,
    config: PersistentDefaultsConfig_Deserialize,
  ): Promise<PersistentDefaultsConfig_Serialize>;
  startPersistentRun(
    input: StartPersistentRunInput_Deserialize,
  ): Promise<PersistentRunView_Serialize>;
  resumePersistentRun(
    runId: string,
    steerNote?: string | null,
  ): Promise<PersistentRunView_Serialize>;
  pausePersistentRun(runId: string): Promise<PersistentRunView_Serialize>;
  steerPersistentRun(runId: string, message: string): Promise<PersistentRunView_Serialize>;
  cancelPersistentRun(runId: string): Promise<PersistentRunView_Serialize>;
  applyPersistentRun(runId: string): Promise<ApplyPersistentOutcome_Serialize>;
  discardPersistentRun(runId: string): Promise<boolean>;
  getPersistentRunBySession(sessionId: string): Promise<PersistentRunView_Serialize | null>;
  getSwarmDefaults(projectId?: string | null): Promise<SwarmDefaultsConfig_Serialize>;
  saveSwarmDefaults(
    projectId: string | null,
    config: SwarmDefaultsConfig_Deserialize,
  ): Promise<SwarmDefaultsConfig_Serialize>;
  runSwarm(input: RunSwarmInput_Deserialize): Promise<SwarmRunView_Serialize>;
  cancelSwarmRun(runId: string): Promise<SwarmRunView_Serialize>;
  cancelSwarmWorker(runId: string, workerId: string): Promise<SwarmRunView_Serialize>;
  sendSwarmMessage(
    runId: string,
    targetHandle: string,
    body: string,
  ): Promise<SwarmRunView_Serialize>;
  applySwarmRun(runId: string): Promise<ApplySwarmOutcome_Serialize>;
  discardSwarmRun(runId: string): Promise<boolean>;
  getSwarmRunBySession(sessionId: string): Promise<SwarmRunView_Serialize | null>;
  getVoiceConfig(): Promise<VoiceConfigView_Serialize>;
  saveVoiceConfig(input: SaveVoiceConfigInput_Deserialize): Promise<VoiceConfigView_Serialize>;
  listAudioInputDevices(): Promise<AudioInputDeviceView[]>;
  getVoiceSessionState(): Promise<VoiceSessionState>;
  startVoiceRecording(): Promise<VoiceSessionState>;
  stopVoiceRecording(): Promise<VoiceTranscriptionResult_Serialize>;
  cancelVoiceRecording(): Promise<boolean>;
  downloadVoiceModel(model: LocalWhisperModelId): Promise<VoiceConfigView_Serialize>;
  cancelVoiceDownload(model?: LocalWhisperModelId | null): Promise<boolean>;
  deleteVoiceModel(model: LocalWhisperModelId): Promise<VoiceConfigView_Serialize>;
  unloadVoiceModel(): Promise<boolean>;
  subscribeVoiceSessionEvents(listener: (event: VoiceSessionEvent_Deserialize) => void): () => void;
  subscribeVoiceDownloadProgress(
    listener: (event: VoiceDownloadProgressEvent_Deserialize) => void,
  ): () => void;
  listConnectorsOverview(): Promise<ConnectorOverview_Serialize>;
  startConnectorOauth(
    input: StartConnectorOAuthInput_Deserialize,
  ): Promise<ConnectorAccountView_Serialize>;
  connectConnectorSecret(
    input: ConnectConnectorSecretInput_Deserialize,
  ): Promise<ConnectorAccountView_Serialize>;
  importConnectorLocal(
    input: ImportConnectorLocalInput_Deserialize,
  ): Promise<ConnectorAccountView_Serialize>;
  cancelConnectorAuth(connectorId: string): Promise<boolean>;
  testConnectorAccount(accountId: string): Promise<ConnectorHealthResult_Serialize>;
  updateConnectorAccount(
    input: UpdateConnectorAccountCmdInput_Deserialize,
  ): Promise<ConnectorAccountView_Serialize>;
  deleteConnectorAccount(accountId: string): Promise<boolean>;
  upsertConnectorBinding(
    input: UpsertConnectorBindingInput_Deserialize,
  ): Promise<ConnectorBindingRecord>;
  deleteConnectorBinding(bindingId: string): Promise<boolean>;
  listConnectorTools(accountId: string): Promise<ConnectorToolView[]>;
  startConnectorPairing(accountId: string): Promise<PairingChallengeView_Serialize>;
  listPendingPairings(): Promise<PendingPairingCandidate_Serialize[]>;
  confirmConnectorPairing(
    accountId: string,
    senderId: string,
    projectId: string | null,
  ): Promise<ConnectorBindingRecord>;
  attachIntegrationThread(
    input: AttachIntegrationThreadInput_Deserialize,
  ): Promise<SessionSummary_Serialize>;
  updateIntegrationThread(
    input: UpdateIntegrationThreadCmdInput_Deserialize,
  ): Promise<SessionSummary_Serialize>;
  markIntegrationThreadRead(sessionId: string): Promise<SessionSummary_Serialize>;
  listTreeBlueprints(): Promise<TreeBlueprint_Serialize[]>;
  saveTreeBlueprintFromSession(
    input: SaveTreeBlueprintInput_Deserialize,
  ): Promise<TreeBlueprint_Serialize>;
  instantiateTreeBlueprint(
    input: InstantiateTreeBlueprintInput_Deserialize,
  ): Promise<InstantiateTreeBlueprintResult_Serialize>;
  deleteTreeBlueprint(blueprintId: string): Promise<boolean>;
  subscribeConnectorStatusEvents(
    listener: (event: ConnectorStatusChangedEvent_Deserialize) => void,
  ): () => void;
  subscribeConnectorAuthProgress(
    listener: (event: ConnectorAuthProgressEvent_Deserialize) => void,
  ): () => void;
  getRemoteHostStatus(): Promise<RemoteHostStatus_Serialize>;
  setRemoteHostEnabled(enabled: boolean): Promise<RemoteHostStatus_Serialize>;
  updateRemoteHostConfig(
    input: UpdateRemoteConfigInput_Deserialize,
  ): Promise<RemoteHostStatus_Serialize>;
  startRemotePairing(): Promise<RemotePairingChallenge>;
  cancelRemotePairing(): Promise<void>;
  confirmRemotePairing(
    requestId: string,
    deviceName?: string | null,
  ): Promise<PairedDeviceRecord_Serialize>;
  rejectRemotePairing(requestId: string): Promise<boolean>;
  renamePairedDevice(deviceId: string, name: string): Promise<PairedDeviceRecord_Serialize>;
  revokePairedDevice(deviceId: string): Promise<boolean>;
  subscribeRemoteStatusEvents(listener: (status: RemoteHostStatus_Serialize) => void): () => void;
  getSyncStatus(): Promise<SyncStatusView_Serialize>;
  initializeSyncVault(deviceName?: string | null): Promise<InitSyncVaultResult>;
  joinSyncVault(
    vaultId: string,
    recoveryCode: string,
    deviceName?: string | null,
  ): Promise<SyncStatusView_Serialize>;
  getSyncRecoveryCode(): Promise<string>;
  bindProjectLocalRoots(projectId: string, roots: string[]): Promise<Project>;
  claimScheduleOwnership(scheduleId: string): Promise<boolean>;
  claimConnectorOwnership(accountId: string): Promise<boolean>;
  probeSyncFolder(folderPath: string): Promise<SyncFolderProbe_Serialize>;
  configureSyncFolder(
    input: ConfigureSyncFolderInput_Deserialize,
  ): Promise<ConfigureSyncResult_Serialize>;
  configureSyncS3(input: ConfigureSyncS3Input_Deserialize): Promise<ConfigureSyncResult_Serialize>;
  configureSyncWebdav(
    input: ConfigureSyncWebDavInput_Deserialize,
  ): Promise<ConfigureSyncResult_Serialize>;
  configureSyncGoogleDrive(
    input: ConfigureSyncGoogleDriveInput_Deserialize,
  ): Promise<ConfigureSyncResult_Serialize>;
  cancelSyncGoogleDriveAuth(): Promise<boolean>;
  disableSync(): Promise<SyncStatusView_Serialize>;
  runSyncNow(): Promise<SyncRunReport>;
  startComputerPairing(): Promise<ComputerPairingInvite>;
  cancelComputerPairing(): Promise<void>;
  pairWithComputer(inviteCode: string): Promise<ConfigureSyncResult_Serialize>;
  listTrustedP2pPeers(): Promise<TrustedPeerRecord_Serialize[]>;
  removeTrustedP2pPeer(nodeId: string): Promise<boolean>;
  subscribeSyncStatusEvents(listener: (status: SyncStatusView_Serialize) => void): () => void;
  terminalListShells(refresh?: boolean | null): Promise<ShellProfile_Serialize[]>;
  terminalList(projectId?: string | null): Promise<TerminalMeta_Serialize[]>;
  terminalCreate(input: TerminalCreateInput_Deserialize): Promise<TerminalMeta_Serialize>;
  terminalAttach(
    terminalId: string,
    cols: number,
    rows: number,
    onEvent: (event: TerminalStreamEvent_Deserialize) => void,
  ): Promise<TerminalMeta_Serialize>;
  terminalDetach(terminalId: string): Promise<void>;
  terminalWriteUser(terminalId: string, data: string, expectedEpoch?: number | null): Promise<void>;
  terminalResize(terminalId: string, cols: number, rows: number): Promise<void>;
  terminalAck(terminalId: string, seq: number, ackedBytes: number): Promise<void>;
  terminalTakeControl(terminalId: string): Promise<TerminalMeta_Serialize>;
  terminalHandBack(terminalId: string, sessionId: string): Promise<TerminalMeta_Serialize>;
  terminalSetShare(terminalId: string, allowAgentObserve: boolean): Promise<TerminalMeta_Serialize>;
  terminalSignal(terminalId: string, action: string): Promise<void>;
  terminalClose(terminalId: string): Promise<void>;
  getTerminalConfig(): Promise<TerminalToolConfig_Serialize>;
  updateTerminalConfig(
    config: TerminalToolConfig_Deserialize,
  ): Promise<TerminalToolConfig_Serialize>;
  getExecutionEnvironments(projectId: string): Promise<ExecutionEnvironmentsView_Serialize>;
  refreshMeshCapabilities(projectId: string): Promise<ExecutionEnvironmentsView_Serialize>;
  updateSessionExecutionTarget(
    sessionId: string,
    input: UpdateSessionExecutionTargetInput_Deserialize,
  ): Promise<ExecutionTargetUpdateOutcome_Serialize>;
  forkSessionToEnvironment(
    sessionId: string,
    targetDeviceId: string | null,
    isolationMode: WorkspaceIsolationMode | null,
    newTitle?: string | null,
  ): Promise<SessionSummary_Serialize>;
  switchLocalGitBranch(
    projectId: string,
    branch: string,
  ): Promise<SwitchLocalGitBranchResult_Serialize>;
  meshFetchProjectFile(
    deviceId: string,
    projectId: string,
    relativePath: string,
    maxBytes?: number | null,
  ): Promise<MeshFetchedFile>;
  meshProxyLocalModel(
    deviceId: string,
    endpointId: string | null,
    path: string,
    bodyJson: string,
  ): Promise<MeshProxyLocalModelResponse>;
  listSshHosts(): Promise<SshHostOption_Serialize[]>;
  configureSshHost(input: ConfigureSshHostInput_Deserialize): Promise<SshHostOption_Serialize>;
  connectSshHost(hostAlias: string): Promise<SshTunnelConnectionStatus_Serialize>;
  disconnectSshHost(hostAlias: string): Promise<boolean>;
  createPreviewTunnel(
    input: CreatePreviewTunnelInput_Deserialize,
  ): Promise<PreviewTunnelView_Serialize>;
  listPreviewTunnels(): Promise<PreviewTunnelView_Serialize[]>;
  revokePreviewTunnel(tunnelId: string): Promise<boolean>;
  peekTerminalSnapshot(
    terminalId: string,
    tailLines?: number | null,
  ): Promise<TerminalPeekSnapshot>;
  getWebauthnStatus(): Promise<WebAuthnStatusView_Serialize>;
  transcribeRemoteAudio(
    audioB64: string,
    mimeType?: string | null,
    filename?: string | null,
  ): Promise<RemoteAudioTranscriptionView>;
  getOsWatcherStatus(): Promise<OsWatcherRuntimeStatus>;
  sendWakeOnLan(macAddress: string, broadcastAddr?: string | null): Promise<WolResult>;
  toggleQuickOverlay(): Promise<void>;
}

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

export function createTauriClient(): DesktopClient {
  return {
    mode: "desktop",
    subscribeAppEvent: <T>(eventName: string, listener: (payload: T) => void) =>
      subscribeTauriEvent<T>(eventName, listener),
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
    listSessionMailActivity: (sessionId, limit = null) =>
      commands.listSessionMailActivity(sessionId, limit),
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
    listQueuedMessages: (sessionId) => commands.listQueuedMessages(sessionId),
    enqueueChatMessage: (input) => commands.enqueueChatMessage(input),
    updateQueuedMessage: (sessionId, messageId, text) =>
      commands.updateQueuedMessage(sessionId, messageId, text),
    removeQueuedMessage: (sessionId, messageId) =>
      commands.removeQueuedMessage(sessionId, messageId),
    popNextQueuedMessage: (sessionId) => commands.popNextQueuedMessage(sessionId),
    sendQueuedMessageEarly: (sessionId, messageId) =>
      commands.sendQueuedMessageEarly(sessionId, messageId),
    compactSession: (sessionId, instructions = null) =>
      commands.compactSession(sessionId, instructions ?? null),
    forkSession: (sessionId, upToSeq, newTitle = null) =>
      commands.forkSession(sessionId, upToSeq, newTitle ?? null),
    updateSessionTitle: (sessionId, title) => commands.updateSessionTitle(sessionId, title),
    updateSessionRoute: (input) => commands.updateSessionRoute(input),
    updateSessionMetadata: (sessionId, input) => commands.updateSessionMetadata(sessionId, input),
    markSessionRead: (sessionId, includeChildren = true) =>
      commands.markSessionRead(sessionId, includeChildren),
    markProjectRead: (projectId) => commands.markProjectRead(projectId),
    markAllSessionsRead: () => commands.markAllSessionsRead(),
    reorderSessions: (projectId, orderedSessionIds) =>
      commands.reorderSessions(projectId, orderedSessionIds),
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
    listCredentialAccounts: () => commands.listCredentialAccounts(),
    addApiKeyAccount: (providerId, label, apiKey, skipValidation) =>
      commands.addApiKeyAccount(providerId, label, apiKey, skipValidation),
    testApiKeyAccount: (accountId) => commands.testApiKeyAccount(accountId),
    renameCredentialAccount: (accountId, label) =>
      commands.renameCredentialAccount(accountId, label),
    setDefaultCredentialAccount: (accountId) => commands.setDefaultCredentialAccount(accountId),
    deleteCredentialAccount: (accountId) => commands.deleteCredentialAccount(accountId),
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
    getSessionPermissionMode: (sessionId) => commands.getSessionPermissionMode(sessionId),
    setSessionPermissionMode: (sessionId, mode) =>
      commands.setSessionPermissionMode(sessionId, mode),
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
    readWorkspaceFilePreview: (projectId, path) =>
      commands.readWorkspaceFilePreview(projectId, path),
    saveLocalFileAs: (projectId, source, suggestedName = null) =>
      commands.saveLocalFileAs(projectId, source, suggestedName ?? null),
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
    listMemoryAutoWrites: () => commands.listMemoryAutoWrites(),
    undoMemoryAutoWrite: (id) => commands.undoMemoryAutoWrite(id),
    consolidateMemory: (projectId) => commands.consolidateMemory(projectId),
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
    listSessionMcpAppViews: (sessionId) => commands.listSessionMcpAppViews(sessionId),
    openMcpAppLink: (url) => commands.openMcpAppLink(url),
    callMcpAppTool: (viewId, toolName, argumentsJson) =>
      commands.callMcpAppTool(viewId, toolName, argumentsJson),
    updateMcpAppModelContext: async (viewId, contentText) => {
      await commands.updateMcpAppModelContext(viewId, contentText);
    },
    sanitizeMcpAppMessage: (viewId, text) => commands.sanitizeMcpAppMessage(viewId, text),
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
    runSchedulePreview: (id) => commands.runSchedulePreview(id),
    cancelScheduleRun: (id) => commands.cancelScheduleRun(id),
    promoteAutomationSession: (sessionId) => commands.promoteAutomationSession(sessionId),
    listAutomationCapabilities: (projectId) => commands.listAutomationCapabilities(projectId),
    draftAutomationFromPrompt: (naturalLanguage, activeProjectId) =>
      commands.draftAutomationFromPrompt(naturalLanguage, activeProjectId),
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
    installAvailableUpdate: () => commands.installAvailableUpdate(),
    relaunchApp: async () => {
      await commands.relaunchApp();
    },
    finishStartup: async () => {
      await commands.finishStartup();
    },
    getRecoveryState: () => commands.getRecoveryState(),
    resumeRecoveryTask: (taskId) => commands.resumeRecoveryTask(taskId),
    dismissRecoveryTask: (taskId) => commands.dismissRecoveryTask(taskId),
    listBackgroundProcesses: () => commands.listBackgroundProcesses(),
    getBackgroundProcessLogs: (processId, tailLines = null) =>
      commands.getBackgroundProcessLogs(processId, tailLines),
    stopBackgroundProcess: (processId) => commands.stopBackgroundProcess(processId),
    dismissBackgroundProcess: (processId) => commands.dismissBackgroundProcess(processId),
    getWebSearchConfig: () => commands.getWebSearchConfig(),
    saveWebSearchConfig: (input) => commands.saveWebSearchConfig(input),
    getSubagentRoleRoutes: () => commands.getSubagentRoleRoutes(),
    saveSubagentRoleRoutes: (input) => commands.saveSubagentRoleRoutes(input),
    listExternalRuntimes: () => commands.listExternalRuntimes(),
    refreshExternalRuntimeModels: (runtimeId, accountId = null) =>
      commands.refreshExternalRuntimeModels(runtimeId, accountId ?? null),
    startExternalRuntimeLogin: (runtimeId, accountId = null, forceReauth = null) =>
      commands.startExternalRuntimeLogin(runtimeId, accountId ?? null, forceReauth ?? null),
    addExternalRuntimeAccount: (runtimeId, label) =>
      commands.addExternalRuntimeAccount(runtimeId, label),
    renameExternalRuntimeAccount: (runtimeId, accountId, label) =>
      commands.renameExternalRuntimeAccount(runtimeId, accountId, label),
    setDefaultExternalRuntimeAccount: (runtimeId, accountId) =>
      commands.setDefaultExternalRuntimeAccount(runtimeId, accountId),
    removeExternalRuntimeAccount: (runtimeId, accountId) =>
      commands.removeExternalRuntimeAccount(runtimeId, accountId),
    setExternalRuntimeBinaryPath: (runtimeId, path) =>
      commands.setExternalRuntimeBinaryPath(runtimeId, path),
    testCustomAcpAgent: (input) => commands.testCustomAcpAgent(input),
    addCustomAcpAgent: (input) => commands.addCustomAcpAgent(input),
    removeCustomAcpAgent: (runtimeId) => commands.removeCustomAcpAgent(runtimeId),
    getLspStatus: () => commands.getLspStatus(),
    updateLspConfig: (config) => commands.updateLspConfig(config),
    getBrowserRuntimeStatus: () => commands.getBrowserRuntimeStatus(),
    updateBrowserConfig: (config) => commands.updateBrowserConfig(config),
    clearBrowserProfileData: () => commands.clearBrowserProfileData(),
    closeSessionBrowser: (sessionId) => commands.closeSessionBrowser(sessionId),
    startBrowserScreencast: (sessionId, maxWidth, maxHeight) =>
      commands.startBrowserScreencast(sessionId, maxWidth ?? null, maxHeight ?? null),
    stopBrowserScreencast: async (sessionId) => {
      await commands.stopBrowserScreencast(sessionId);
    },
    browserNavigateUrl: (sessionId, url) => commands.browserNavigateUrl(sessionId, url),
    browserNavigateHistory: (sessionId, direction) =>
      commands.browserNavigateHistory(sessionId, direction),
    browserDispatchInput: async (sessionId, event) => {
      await commands.browserDispatchInput(sessionId, event);
    },
    browserResizeViewport: (sessionId, width, height) =>
      commands.browserResizeViewport(sessionId, width, height),
    compileReflexFromSession: (sessionId) => commands.compileReflexFromSession(sessionId),
    listReflexes: (projectId) => commands.listReflexes(projectId ?? null),
    saveReflex: (input) => commands.saveReflex(input),
    deleteReflex: (id) => commands.deleteReflex(id),
    runReflex: (input) => commands.runReflex(input),
    cancelReflexRun: (runId) => commands.cancelReflexRun(runId),
    listReflexRuns: (reflexId, limit) => commands.listReflexRuns(reflexId, limit ?? null),
    listReflexSuggestions: (projectId) => commands.listReflexSuggestions(projectId),
    dismissReflexSuggestion: (projectId, signature) =>
      commands.dismissReflexSuggestion(projectId, signature),
    applyReflexOverlay: (runId) => commands.applyReflexOverlay(runId),
    discardReflexOverlay: (runId) => commands.discardReflexOverlay(runId),
    getArenaDefaults: (projectId) => commands.getArenaDefaults(projectId ?? null),
    saveArenaDefaults: (projectId, config) => commands.saveArenaDefaults(projectId, config),
    runArena: (input) => commands.runArena(input),
    getArenaRun: (runId) => commands.getArenaRun(runId),
    cancelArenaRun: (runId) => commands.cancelArenaRun(runId),
    discardArenaRun: (runId) => commands.discardArenaRun(runId),
    applyArenaLane: (runId, laneId) => commands.applyArenaLane(runId, laneId),
    graftArenaLanes: (input) => commands.graftArenaLanes(input),
    applyArenaGraft: (runId) => commands.applyArenaGraft(runId),
    getPersistentDefaults: (projectId) => commands.getPersistentDefaults(projectId ?? null),
    savePersistentDefaults: (projectId, config) =>
      commands.savePersistentDefaults(projectId, config),
    startPersistentRun: (input) => commands.startPersistentRun(input),
    resumePersistentRun: (runId, steerNote) =>
      commands.resumePersistentRun(runId, steerNote ?? null),
    pausePersistentRun: (runId) => commands.pausePersistentRun(runId),
    steerPersistentRun: (runId, message) => commands.steerPersistentRun(runId, message),
    cancelPersistentRun: (runId) => commands.cancelPersistentRun(runId),
    applyPersistentRun: (runId) => commands.applyPersistentRun(runId),
    discardPersistentRun: (runId) => commands.discardPersistentRun(runId),
    getPersistentRunBySession: (sessionId) => commands.getPersistentRunBySession(sessionId),
    getSwarmDefaults: (projectId) => commands.getSwarmDefaults(projectId ?? null),
    saveSwarmDefaults: (projectId, config) => commands.saveSwarmDefaults(projectId, config),
    runSwarm: (input) => commands.runSwarm(input),
    cancelSwarmRun: (runId) => commands.cancelSwarmRun(runId),
    cancelSwarmWorker: (runId, workerId) => commands.cancelSwarmWorker(runId, workerId),
    sendSwarmMessage: (runId, targetHandle, body) =>
      commands.sendSwarmMessage(runId, targetHandle, body),
    applySwarmRun: (runId) => commands.applySwarmRun(runId),
    discardSwarmRun: (runId) => commands.discardSwarmRun(runId),
    getSwarmRunBySession: (sessionId) => commands.getSwarmRunBySession(sessionId),
    getVoiceConfig: () => commands.getVoiceConfig(),
    saveVoiceConfig: (input) => commands.saveVoiceConfig(input),
    listAudioInputDevices: () => commands.listAudioInputDevices(),
    getVoiceSessionState: () => commands.getVoiceSessionState(),
    startVoiceRecording: () => commands.startVoiceRecording(),
    stopVoiceRecording: () => commands.stopVoiceRecording(),
    cancelVoiceRecording: () => commands.cancelVoiceRecording(),
    downloadVoiceModel: (model) => commands.downloadVoiceModel(model),
    cancelVoiceDownload: (model = null) => commands.cancelVoiceDownload(model),
    deleteVoiceModel: (model) => commands.deleteVoiceModel(model),
    unloadVoiceModel: () => commands.unloadVoiceModel(),
    subscribeVoiceSessionEvents: (listener) =>
      subscribeTauriEvent<VoiceSessionEvent_Deserialize>("seri:voice-session-event", listener),
    subscribeVoiceDownloadProgress: (listener) =>
      subscribeTauriEvent<VoiceDownloadProgressEvent_Deserialize>(
        "seri:voice-download-progress",
        listener,
      ),
    listConnectorsOverview: () => commands.listConnectorsOverview(),
    startConnectorOauth: (input) => commands.startConnectorOauth(input),
    connectConnectorSecret: (input) => commands.connectConnectorSecret(input),
    importConnectorLocal: (input) => commands.importConnectorLocal(input),
    cancelConnectorAuth: (connectorId) => commands.cancelConnectorAuth(connectorId),
    testConnectorAccount: (accountId) => commands.testConnectorAccount(accountId),
    updateConnectorAccount: (input) => commands.updateConnectorAccount(input),
    deleteConnectorAccount: (accountId) => commands.deleteConnectorAccount(accountId),
    upsertConnectorBinding: (input) => commands.upsertConnectorBinding(input),
    deleteConnectorBinding: (bindingId) => commands.deleteConnectorBinding(bindingId),
    listConnectorTools: (accountId) => commands.listConnectorTools(accountId),
    startConnectorPairing: (accountId) => commands.startConnectorPairing(accountId),
    listPendingPairings: () => commands.listPendingPairings(),
    confirmConnectorPairing: (accountId, senderId, projectId) =>
      commands.confirmConnectorPairing(accountId, senderId, projectId),
    attachIntegrationThread: (input) => commands.attachIntegrationThread(input),
    updateIntegrationThread: (input) => commands.updateIntegrationThread(input),
    markIntegrationThreadRead: (sessionId) => commands.markIntegrationThreadRead(sessionId),
    listTreeBlueprints: () => commands.listTreeBlueprints(),
    saveTreeBlueprintFromSession: (input) => commands.saveTreeBlueprintFromSession(input),
    instantiateTreeBlueprint: (input) => commands.instantiateTreeBlueprint(input),
    deleteTreeBlueprint: (blueprintId) => commands.deleteTreeBlueprint(blueprintId),
    subscribeConnectorStatusEvents: (listener) =>
      subscribeTauriEvent<ConnectorStatusChangedEvent_Deserialize>(
        "seri:connector-status-changed",
        listener,
      ),
    subscribeConnectorAuthProgress: (listener) =>
      subscribeTauriEvent<ConnectorAuthProgressEvent_Deserialize>(
        "seri:connector-auth-progress",
        listener,
      ),
    getRemoteHostStatus: () => commands.getRemoteHostStatus(),
    setRemoteHostEnabled: (enabled) => commands.setRemoteHostEnabled(enabled),
    updateRemoteHostConfig: (input) => commands.updateRemoteHostConfig(input),
    startRemotePairing: () => commands.startRemotePairing(),
    cancelRemotePairing: async () => {
      await commands.cancelRemotePairing();
    },
    confirmRemotePairing: (requestId, deviceName = null) =>
      commands.confirmRemotePairing(requestId, deviceName),
    rejectRemotePairing: (requestId) => commands.rejectRemotePairing(requestId),
    renamePairedDevice: (deviceId, name) => commands.renamePairedDevice(deviceId, name),
    revokePairedDevice: (deviceId) => commands.revokePairedDevice(deviceId),
    subscribeRemoteStatusEvents: (listener) =>
      subscribeTauriEvent<RemoteHostStatus_Serialize>("seri:remote-status-changed", listener),
    getSyncStatus: () => commands.getSyncStatus(),
    initializeSyncVault: (deviceName = null) => commands.initializeSyncVault(deviceName),
    joinSyncVault: (vaultId, recoveryCode, deviceName = null) =>
      commands.joinSyncVault(vaultId, recoveryCode, deviceName),
    getSyncRecoveryCode: () => commands.getSyncRecoveryCode(),
    bindProjectLocalRoots: (projectId, roots) => commands.bindProjectLocalRoots(projectId, roots),
    claimScheduleOwnership: (scheduleId) => commands.claimScheduleOwnership(scheduleId),
    claimConnectorOwnership: (accountId) => commands.claimConnectorOwnership(accountId),
    probeSyncFolder: (folderPath) => commands.probeSyncFolder(folderPath),
    configureSyncFolder: (input) => commands.configureSyncFolder(input),
    configureSyncS3: (input) => commands.configureSyncS3(input),
    configureSyncWebdav: (input) => commands.configureSyncWebdav(input),
    configureSyncGoogleDrive: (input) => commands.configureSyncGoogleDrive(input),
    cancelSyncGoogleDriveAuth: () => commands.cancelSyncGoogleDriveAuth(),
    disableSync: () => commands.disableSync(),
    runSyncNow: () => commands.runSyncNow(),
    startComputerPairing: () => commands.startComputerPairing(),
    cancelComputerPairing: async () => {
      await commands.cancelComputerPairing();
    },
    pairWithComputer: (inviteCode) => commands.pairWithComputer(inviteCode),
    listTrustedP2pPeers: () => commands.listTrustedP2pPeers(),
    removeTrustedP2pPeer: (nodeId) => commands.removeTrustedP2pPeer(nodeId),
    subscribeSyncStatusEvents: (listener) =>
      subscribeTauriEvent<SyncStatusView_Serialize>("seri:sync-status-changed", listener),
    terminalListShells: (refresh = null) => commands.terminalListShells(refresh),
    terminalList: (projectId = null) => commands.terminalList(projectId),
    terminalCreate: (input) => commands.terminalCreate(input),
    terminalAttach: (terminalId, cols, rows, onEvent) => {
      const channel = new Channel<TerminalStreamEvent_Deserialize>();
      channel.onmessage = (event) => {
        onEvent(event);
      };
      return commands.terminalAttach(terminalId, cols, rows, channel);
    },
    terminalDetach: async (terminalId) => {
      await commands.terminalDetach(terminalId);
    },
    terminalWriteUser: async (terminalId, data, expectedEpoch = null) => {
      await commands.terminalWriteUser(terminalId, data, expectedEpoch);
    },
    terminalResize: async (terminalId, cols, rows) => {
      await commands.terminalResize(terminalId, cols, rows);
    },
    terminalAck: async (terminalId, seq, ackedBytes) => {
      await commands.terminalAck(terminalId, seq, ackedBytes);
    },
    terminalTakeControl: (terminalId) => commands.terminalTakeControl(terminalId),
    terminalHandBack: (terminalId, sessionId) => commands.terminalHandBack(terminalId, sessionId),
    terminalSetShare: (terminalId, allowAgentObserve) =>
      commands.terminalSetShare(terminalId, allowAgentObserve),
    terminalSignal: async (terminalId, action) => {
      await commands.terminalSignal(terminalId, action);
    },
    terminalClose: async (terminalId) => {
      await commands.terminalClose(terminalId);
    },
    getTerminalConfig: () => commands.getTerminalConfig(),
    updateTerminalConfig: (config) => commands.updateTerminalConfig(config),
    getExecutionEnvironments: (projectId) => commands.getExecutionEnvironments(projectId),
    refreshMeshCapabilities: (projectId) => commands.refreshMeshCapabilities(projectId),
    updateSessionExecutionTarget: (sessionId, input) =>
      commands.updateSessionExecutionTarget(sessionId, input),
    forkSessionToEnvironment: (sessionId, targetDeviceId, isolationMode, newTitle = null) =>
      commands.forkSessionToEnvironment(sessionId, targetDeviceId, isolationMode, newTitle),
    switchLocalGitBranch: (projectId, branch) => commands.switchLocalGitBranch(projectId, branch),
    meshFetchProjectFile: (deviceId, projectId, relativePath, maxBytes = null) =>
      commands.meshFetchProjectFile(deviceId, projectId, relativePath, maxBytes),
    meshProxyLocalModel: (deviceId, endpointId, path, bodyJson) =>
      commands.meshProxyLocalModel(deviceId, endpointId, path, bodyJson),
    listSshHosts: () => commands.listSshHosts(),
    configureSshHost: (input) => commands.configureSshHost(input),
    connectSshHost: (hostAlias) => commands.connectSshHost(hostAlias),
    disconnectSshHost: (hostAlias) => commands.disconnectSshHost(hostAlias),
    createPreviewTunnel: (input) => commands.createPreviewTunnel(input),
    listPreviewTunnels: () => commands.listPreviewTunnels(),
    revokePreviewTunnel: (tunnelId) => commands.revokePreviewTunnel(tunnelId),
    peekTerminalSnapshot: (terminalId, tailLines = null) =>
      commands.peekTerminalSnapshot(terminalId, tailLines),
    getWebauthnStatus: () => commands.getWebauthnStatus(),
    transcribeRemoteAudio: (audioB64, mimeType = null, filename = null) =>
      commands.transcribeRemoteAudio(audioB64, mimeType, filename),
    getOsWatcherStatus: () => commands.getOsWatcherStatus(),
    sendWakeOnLan: (macAddress, broadcastAddr = null) =>
      commands.sendWakeOnLan(macAddress, broadcastAddr),
    toggleQuickOverlay: async () => {
      await commands.toggleQuickOverlay();
    },
  };
}

function subscribeTauriEvent<T>(eventName: string, listener: (payload: T) => void): () => void {
  let disposed = false;
  let unlisten: (() => void) | null = null;
  void listen<T>(eventName, (event) => {
    if (!disposed) {
      listener(event.payload);
    }
  })
    .then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    })
    .catch(() => {});
  return () => {
    disposed = true;
    unlisten?.();
  };
}

function createLazyPreviewClient(): DesktopClient {
  let resolved: Promise<DesktopClient> | null = null;
  const load = () => {
    if (!resolved) {
      resolved = import("./previewClient").then((mod) => mod.createPreviewClient());
    }
    return resolved;
  };
  return new Proxy({ mode: "preview" } as DesktopClient, {
    get(target, prop, receiver) {
      if (prop === "mode") {
        return target.mode;
      }
      if (typeof prop === "symbol" || prop === "then") {
        return Reflect.get(target, prop, receiver);
      }
      if (
        prop === "subscribeVoiceSessionEvents" ||
        prop === "subscribeVoiceDownloadProgress" ||
        prop === "subscribeConnectorStatusEvents" ||
        prop === "subscribeConnectorAuthProgress" ||
        prop === "subscribeRemoteStatusEvents" ||
        prop === "subscribeSyncStatusEvents" ||
        prop === "subscribeAppEvent"
      ) {
        return (...subArgs: unknown[]) => {
          let disposed = false;
          let unsub: (() => void) | null = null;
          void load().then((preview) => {
            if (disposed) return;
            const subscribe = preview[prop] as (...a: unknown[]) => () => void;
            unsub = subscribe(...subArgs);
          });
          return () => {
            disposed = true;
            unsub?.();
          };
        };
      }
      return async (...args: unknown[]) => {
        const preview = await load();
        const fn = preview[prop as keyof DesktopClient];
        if (typeof fn === "function") {
          return Reflect.apply(fn as (...a: unknown[]) => unknown, preview, args);
        }
        return fn;
      };
    },
  });
}

export function createDesktopClient(): DesktopClient {
  return isTauriRuntime() ? createTauriClient() : createLazyPreviewClient();
}

import type {
  AppInfo,
  AttachedImageView,
  BackgroundProcessLogsView_Serialize,
  BackgroundProcessSummary_Serialize,
  BrowserRuntimeStatus_Serialize,
  CatalogModel_Serialize,
  CheckpointRecord,
  CompactionOutcomeView,
  ConnectorOverview_Serialize,
  CreateAgentSessionRequest_Deserialize,
  CreatePreviewTunnelInput_Deserialize,
  CreateProjectInput,
  CreateSessionInput_Deserialize,
  CredentialAccountsOverview,
  DesktopPreferences_Serialize,
  EnqueueChatMessageInput_Deserialize,
  ExecutionEnvironmentsView_Serialize,
  ExecutionTargetUpdateOutcome_Serialize,
  ExternalRuntimeStatus_Serialize,
  GenerateSessionTitleInput_Deserialize,
  InterruptResponse_Deserialize,
  LocalEndpointRecord,
  LspStatusOverview_Serialize,
  MailboxMessageStatus,
  MarkReadOutcome,
  McpServerStatusView,
  MemoryAutoWriteRecord_Serialize,
  MemoryContentsView_Serialize,
  MeshFetchedFile,
  MeshProxyLocalModelResponse,
  MessageSearchHit,
  ModelTier,
  OsWatcherRuntimeStatus,
  PermissionMode,
  PermissionPolicy_Serialize,
  PersistentRunView_Serialize,
  PlanRecord_Serialize,
  PlanStatus,
  PluginSummary_Serialize,
  PolicyOverviewView_Serialize,
  PreviewTunnelView_Serialize,
  Project,
  ProviderStatusView_Serialize,
  QueuedMessage,
  RecoveryStateSnapshot_Serialize,
  ReflexRecord_Serialize,
  ReflexRunRecord_Serialize,
  RemoteAudioTranscriptionView,
  ReviewProposalView_Serialize,
  ScheduleRecord_Serialize,
  ScheduleRunRecord_Serialize,
  SendChatInput_Deserialize,
  SendEarlyResult_Serialize,
  SendSessionMailRequest_Deserialize,
  SendSessionMailResponse_Serialize,
  SessionMailRecord_Serialize,
  SessionSummary,
  SessionSummary_Serialize,
  SessionTranscriptView_Serialize,
  SkillSummaryView_Serialize,
  SubagentRoleRoutesView,
  SwarmRunView_Serialize,
  TerminalPeekSnapshot,
  TrajectoryConfig,
  TrajectoryStats_Serialize,
  TreeBlueprint_Serialize,
  TurnEvent_Deserialize,
  UpdateSessionMetadataInput_Deserialize,
  UpdateSessionRouteInput_Deserialize,
  UpdateSessionRouteResult_Serialize,
  VoiceConfigView_Serialize,
  VoiceSessionState,
  WebAuthnStatusView_Serialize,
  WebSearchConfigView_Serialize,
  WolResult,
} from "../bindings/tauri";
import type { DesktopClient } from "./ipc";

const REMOTE_TOKEN_KEY = "seri.remote.token";
const REMOTE_HOST_NAME_KEY = "seri.remote.hostName";
const REMOTE_DEVICE_ID_KEY = "seri.remote.deviceId";
const REMOTE_DEVICE_NAME_KEY = "seri.remote.deviceName";

export interface StoredRemoteSession {
  token: string;
  hostName: string;
  deviceId: string | null;
  deviceName: string | null;
}

export interface HostHealthInfo {
  ok: boolean;
  hostName: string;
  version: string;
  protocolVersion: number;
}

export interface PairRequestResult {
  requestId: string;
  confirmationCode: string;
  expiresAtMs: number;
}

export type PairPollResult =
  | { status: "pending" }
  | {
      status: "approved";
      deviceId: string;
      deviceName: string;
      deviceToken: string;
      hostName: string;
    }
  | { status: "rejected" }
  | { status: "expired" };

export function readStoredRemoteSession(): StoredRemoteSession | null {
  if (typeof window === "undefined") return null;
  try {
    const token = window.localStorage.getItem(REMOTE_TOKEN_KEY)?.trim() ?? "";
    if (!token) return null;
    return {
      token,
      hostName: window.localStorage.getItem(REMOTE_HOST_NAME_KEY) || "Seri Host",
      deviceId: window.localStorage.getItem(REMOTE_DEVICE_ID_KEY),
      deviceName: window.localStorage.getItem(REMOTE_DEVICE_NAME_KEY),
    };
  } catch {
    return null;
  }
}

export function saveStoredRemoteSession(session: StoredRemoteSession): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(REMOTE_TOKEN_KEY, session.token);
    window.localStorage.setItem(REMOTE_HOST_NAME_KEY, session.hostName);
    if (session.deviceId) {
      window.localStorage.setItem(REMOTE_DEVICE_ID_KEY, session.deviceId);
    }
    if (session.deviceName) {
      window.localStorage.setItem(REMOTE_DEVICE_NAME_KEY, session.deviceName);
    }
  } catch {
    // Ignore storage quota / private-mode restrictions.
  }
}

export function clearStoredRemoteSession(): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.removeItem(REMOTE_TOKEN_KEY);
    window.localStorage.removeItem(REMOTE_HOST_NAME_KEY);
    window.localStorage.removeItem(REMOTE_DEVICE_ID_KEY);
    window.localStorage.removeItem(REMOTE_DEVICE_NAME_KEY);
  } catch {
    // Ignore storage errors.
  }
}

export function consumePairingTokenFromUrl(
  search?: string,
  replaceUrl?: (cleanedPath: string) => void,
): string | null {
  if (typeof window === "undefined" && search === undefined) {
    return null;
  }
  const rawSearch = search ?? window.location.search;
  const params = new URLSearchParams(rawSearch);
  const token = params.get("pair")?.trim() ?? "";
  if (!token) {
    return null;
  }
  params.delete("pair");
  const nextQuery = params.toString();
  const pathname = typeof window !== "undefined" ? window.location.pathname : "/";
  const nextUrl = nextQuery ? `${pathname}?${nextQuery}` : pathname;
  if (replaceUrl) {
    replaceUrl(nextUrl);
  } else if (typeof window !== "undefined" && window.history?.replaceState) {
    window.history.replaceState(null, "", nextUrl);
  }
  return token;
}

export function detectDevicePlatformAndName(userAgent?: string): {
  deviceName: string;
  platform: string;
} {
  const ua = (
    userAgent ?? (typeof navigator !== "undefined" ? navigator.userAgent : "")
  ).toLowerCase();
  if (ua.includes("iphone")) {
    return { deviceName: "iPhone", platform: "iOS" };
  }
  if (ua.includes("ipad")) {
    return { deviceName: "iPad", platform: "iPadOS" };
  }
  if (ua.includes("android")) {
    return { deviceName: "Android phone", platform: "Android" };
  }
  if (ua.includes("mac os") || ua.includes("macintosh")) {
    return { deviceName: "Mac", platform: "macOS" };
  }
  if (ua.includes("windows")) {
    return { deviceName: "Windows PC", platform: "Windows" };
  }
  if (ua.includes("linux")) {
    return { deviceName: "Linux device", platform: "Linux" };
  }
  return { deviceName: "Mobile device", platform: "Web" };
}

const ARTIFACT_URI_PATTERN =
  /^(?:seri-artifact:\/\/(?:localhost\/)?|https?:\/\/seri-artifact\.localhost\/)([^/?#]+)\/([^/?#]+)/i;

export function rewriteArtifactUrlForRemote(raw: string, baseUrl = ""): string {
  const match = ARTIFACT_URI_PATTERN.exec(raw.trim());
  if (!match?.[1] || !match[2]) {
    return raw;
  }
  const sessionId = encodeURIComponent(match[1]);
  const sha256 = encodeURIComponent(match[2]);
  const prefix = baseUrl.replace(/\/+$/, "");
  return `${prefix}/api/artifacts/${sessionId}/${sha256}`;
}

export function rewriteArtifactUrlsDeep<T>(value: T, baseUrl = ""): T {
  if (typeof value === "string") {
    return rewriteArtifactUrlForRemote(value, baseUrl) as T;
  }
  if (Array.isArray(value)) {
    return value.map((item) => rewriteArtifactUrlsDeep(item, baseUrl)) as T;
  }
  if (value && typeof value === "object") {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
      out[k] = rewriteArtifactUrlsDeep(v, baseUrl);
    }
    return out as T;
  }
  return value;
}

export async function checkRemoteHostHealth(baseUrl = ""): Promise<HostHealthInfo | null> {
  const prefix = baseUrl.replace(/\/+$/, "");
  try {
    const resp = await fetch(`${prefix}/api/health`, {
      method: "GET",
      headers: { Accept: "application/json" },
    });
    if (!resp.ok) {
      return null;
    }
    const contentType = resp.headers.get("content-type") ?? "";
    if (!contentType.includes("application/json")) {
      return null;
    }
    const data = (await resp.json()) as Partial<HostHealthInfo>;
    if (data.ok === true && typeof data.protocolVersion === "number") {
      return {
        ok: true,
        hostName: typeof data.hostName === "string" ? data.hostName : "Seri Host",
        version: typeof data.version === "string" ? data.version : "",
        protocolVersion: data.protocolVersion,
      };
    }
    return null;
  } catch {
    return null;
  }
}

export async function requestRemotePairing(
  pairToken: string,
  deviceName: string,
  platform: string,
  baseUrl = "",
): Promise<PairRequestResult> {
  const prefix = baseUrl.replace(/\/+$/, "");
  const resp = await fetch(`${prefix}/api/pair/request`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ pairToken, deviceName, platform }),
  });
  const data = (await resp.json().catch(() => ({}))) as Partial<PairRequestResult> & {
    error?: string;
  };
  if (!resp.ok || !data.requestId || !data.confirmationCode) {
    throw new Error(data.error || "Could not start pairing. Scan a fresh QR code.");
  }
  return {
    requestId: data.requestId,
    confirmationCode: data.confirmationCode,
    expiresAtMs: data.expiresAtMs ?? Date.now() + 300_000,
  };
}

export async function pollRemotePairing(
  requestId: string,
  pairToken: string,
  baseUrl = "",
): Promise<PairPollResult> {
  const prefix = baseUrl.replace(/\/+$/, "");
  const resp = await fetch(`${prefix}/api/pair/poll`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ requestId, pairToken }),
  });
  if (!resp.ok) {
    return { status: "expired" };
  }
  return (await resp.json()) as PairPollResult;
}

export function registerServiceWorkerIfRemote(): void {
  if (typeof window === "undefined" || !("serviceWorker" in navigator)) {
    return;
  }
  if ("__TAURI_INTERNALS__" in window) {
    return;
  }
  void navigator.serviceWorker.register("/sw.js").catch(() => {
    // Non-HTTPS LAN origins skip SW silently while still working in Safari/Chrome.
  });
}

function desktopOnlyError(actionLabel: string): Promise<never> {
  return Promise.reject(
    new Error(`${actionLabel} can only be changed directly on your host computer.`),
  );
}

interface PendingStream {
  onEvent: (event: TurnEvent_Deserialize) => void;
  resolve: (value: SessionTranscriptView_Serialize) => void;
  reject: (err: Error) => void;
}

export interface RemoteClientOptions {
  baseUrl?: string;
  onUnauthorized?: () => void;
  onConnectionChange?: (connected: boolean) => void;
}

export function createRemoteClient(
  token: string,
  options: RemoteClientOptions = {},
): DesktopClient & { dispose: () => void } {
  const baseUrl = (options.baseUrl ?? "").replace(/\/+$/, "");
  const eventListeners = new Map<string, Set<(payload: unknown) => void>>();
  const pendingStreams = new Map<string, PendingStream>();
  const queuedOutgoingFrames: string[] = [];

  let disposed = false;
  let ws: WebSocket | null = null;
  let wsAuthed = false;
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  let heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  let reconnectDelayMs = 1_000;
  let streamCounter = 0;

  const emitEvent = (eventName: string, payload: unknown) => {
    const rewritten = rewriteArtifactUrlsDeep(payload, baseUrl);
    const set = eventListeners.get(eventName);
    if (!set) return;
    for (const listener of set) {
      try {
        listener(rewritten);
      } catch {
        // Isolate listener errors.
      }
    }
  };

  const refreshArtifactCookie = async () => {
    try {
      await fetch(`${baseUrl}/api/session-cookie`, {
        method: "POST",
        headers: { Authorization: `Bearer ${token}` },
        credentials: "same-origin",
      });
    } catch {
      // Cookie refresh will retry on next reconnect.
    }
  };

  const buildWsUrl = (): string => {
    if (baseUrl.startsWith("https://")) {
      return `${baseUrl.replace(/^https:/, "wss:")}/api/ws`;
    }
    if (baseUrl.startsWith("http://")) {
      return `${baseUrl.replace(/^http:/, "ws:")}/api/ws`;
    }
    if (typeof window !== "undefined") {
      const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
      return `${proto}//${window.location.host}/api/ws`;
    }
    return "ws://127.0.0.1/api/ws";
  };

  const clearTimers = () => {
    if (reconnectTimer !== null) {
      globalThis.clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    if (heartbeatTimer !== null) {
      globalThis.clearInterval(heartbeatTimer);
      heartbeatTimer = null;
    }
  };

  const scheduleReconnect = () => {
    if (disposed || reconnectTimer !== null) return;
    reconnectTimer = globalThis.setTimeout(() => {
      reconnectTimer = null;
      connectWs();
    }, reconnectDelayMs);
    reconnectDelayMs = Math.min(reconnectDelayMs * 2, 15_000);
  };

  const connectWs = () => {
    if (disposed || typeof WebSocket === "undefined") return;
    try {
      ws = new WebSocket(buildWsUrl());
    } catch {
      scheduleReconnect();
      return;
    }

    ws.onopen = () => {
      wsAuthed = false;
      ws?.send(JSON.stringify({ type: "auth", token }));
    };

    ws.onmessage = (msg) => {
      if (typeof msg.data !== "string") return;
      let frame: Record<string, unknown>;
      try {
        frame = JSON.parse(msg.data) as Record<string, unknown>;
      } catch {
        return;
      }

      const kind = frame.type;
      if (kind === "auth-ok") {
        wsAuthed = true;
        reconnectDelayMs = 1_000;
        options.onConnectionChange?.(true);
        void refreshArtifactCookie();
        while (queuedOutgoingFrames.length > 0 && ws?.readyState === WebSocket.OPEN) {
          const next = queuedOutgoingFrames.shift();
          if (next) ws.send(next);
        }
        if (heartbeatTimer === null) {
          heartbeatTimer = globalThis.setInterval(() => {
            if (ws?.readyState === WebSocket.OPEN && wsAuthed) {
              ws.send(JSON.stringify({ type: "ping" }));
            }
          }, 25_000);
        }
        return;
      }

      if (kind === "auth-error") {
        disposed = true;
        clearTimers();
        options.onConnectionChange?.(false);
        options.onUnauthorized?.();
        return;
      }

      if (kind === "event" && typeof frame.event === "string") {
        emitEvent(frame.event, frame.payload);
        return;
      }

      if (kind === "stream-event" && typeof frame.id === "string") {
        const stream = pendingStreams.get(frame.id);
        if (stream) {
          stream.onEvent(rewriteArtifactUrlsDeep(frame.event as TurnEvent_Deserialize, baseUrl));
        }
        return;
      }

      if (kind === "stream-end" && typeof frame.id === "string") {
        const stream = pendingStreams.get(frame.id);
        if (!stream) return;
        pendingStreams.delete(frame.id);
        if (frame.ok) {
          stream.resolve(
            rewriteArtifactUrlsDeep(frame.result as SessionTranscriptView_Serialize, baseUrl),
          );
        } else {
          stream.reject(
            new Error(typeof frame.error === "string" ? frame.error : "Turn failed on host."),
          );
        }
      }
    };

    ws.onclose = () => {
      wsAuthed = false;
      options.onConnectionChange?.(false);
      if (heartbeatTimer !== null) {
        globalThis.clearInterval(heartbeatTimer);
        heartbeatTimer = null;
      }
      for (const [id, stream] of pendingStreams.entries()) {
        pendingStreams.delete(id);
        stream.reject(new Error("Connection to host interrupted."));
      }
      scheduleReconnect();
    };

    ws.onerror = () => {
      // onclose handles reconnect.
    };
  };

  connectWs();
  void refreshArtifactCookie();

  const rpc = async <T>(method: string, params: Record<string, unknown> = {}): Promise<T> => {
    const resp = await fetch(`${baseUrl}/api/rpc`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${token}`,
      },
      body: JSON.stringify({ method, params }),
    });

    if (resp.status === 401) {
      options.onUnauthorized?.();
      throw new Error("This device was disconnected from the host computer.");
    }

    const data = (await resp.json().catch(() => ({}))) as {
      ok?: boolean;
      result?: T;
      error?: string;
    };

    if (!resp.ok || data.ok === false) {
      throw new Error(data.error || `Request failed (${resp.status}).`);
    }

    return rewriteArtifactUrlsDeep(data.result as T, baseUrl);
  };

  const subscribeAppEvent = <T>(
    eventName: string,
    listener: (payload: T) => void,
  ): (() => void) => {
    let set = eventListeners.get(eventName);
    if (!set) {
      set = new Set();
      eventListeners.set(eventName, set);
    }
    const wrapped = listener as (payload: unknown) => void;
    set.add(wrapped);
    return () => {
      set?.delete(wrapped);
      if (set && set.size === 0) {
        eventListeners.delete(eventName);
      }
    };
  };

  const client: DesktopClient & { dispose: () => void } = {
    mode: "remote",
    dispose() {
      disposed = true;
      clearTimers();
      ws?.close();
      ws = null;
      eventListeners.clear();
    },
    subscribeAppEvent,
    appInfo: () => rpc<AppInfo>("app_info"),
    listProjects: (includeArchived) => rpc<Project[]>("list_projects", { includeArchived }),
    createProject: (input: CreateProjectInput) =>
      rpc<Project>("create_project", { input: { name: input.name, roots: [] } }),
    updateProject: () => desktopOnlyError("Editing project folders"),
    deleteProject: () => desktopOnlyError("Deleting projects"),
    listSessions: (projectId) => rpc<SessionSummary[]>("list_sessions", { projectId }),
    createSession: (input: CreateSessionInput_Deserialize) =>
      rpc<SessionSummary>("create_session", { input }),
    createAgentSession: (input: CreateAgentSessionRequest_Deserialize) =>
      rpc<SessionSummary_Serialize>("create_agent_session", { input }),
    sendSessionMail: (input: SendSessionMailRequest_Deserialize) =>
      rpc<SendSessionMailResponse_Serialize>("send_session_mail", { input }),
    listSessionMail: (sessionId, status?: MailboxMessageStatus | null, limit?: number | null) =>
      rpc<SessionMailRecord_Serialize[]>("list_session_mail", {
        sessionId,
        status: status ?? null,
        limit: limit ?? null,
      }),
    listSessionMailActivity: (sessionId, limit?: number | null) =>
      rpc<SessionMailRecord_Serialize[]>("list_session_mail_activity", {
        sessionId,
        limit: limit ?? null,
      }),
    updateSessionAgentConfig: () => desktopOnlyError("Changing agent workspace configuration"),
    getSessionWorktreeStatus: () => desktopOnlyError("Worktree operations"),
    applySessionWorktree: () => desktopOnlyError("Applying worktrees"),
    discardSessionWorktree: () => desktopOnlyError("Discarding worktrees"),
    pruneOrphanWorktrees: () => desktopOnlyError("Pruning worktrees"),
    deleteSession: async (id) => {
      await rpc<null>("delete_session", { id });
    },
    loadSessionTranscript: (sessionId) =>
      rpc<SessionTranscriptView_Serialize>("load_session_transcript", { sessionId }),
    sendChatMessage(input: SendChatInput_Deserialize, onEvent) {
      return new Promise<SessionTranscriptView_Serialize>((resolve, reject) => {
        streamCounter += 1;
        const id = `stream-${Date.now()}-${streamCounter}`;
        pendingStreams.set(id, { onEvent, resolve, reject });
        const payload = JSON.stringify({
          type: "stream-start",
          id,
          method: "send_chat_message",
          params: { input },
        });
        if (ws?.readyState === WebSocket.OPEN && wsAuthed) {
          ws.send(payload);
        } else {
          queuedOutgoingFrames.push(payload);
          if (!ws || ws.readyState === WebSocket.CLOSED) {
            connectWs();
          }
        }
      });
    },
    cancelTurn: (sessionId) => rpc<boolean>("cancel_turn", { sessionId }),
    listQueuedMessages: (sessionId) => rpc<QueuedMessage[]>("list_queued_messages", { sessionId }),
    enqueueChatMessage: (input: EnqueueChatMessageInput_Deserialize) =>
      rpc<QueuedMessage>("enqueue_chat_message", { input }),
    updateQueuedMessage: (sessionId, messageId, text) =>
      rpc<QueuedMessage>("update_queued_message", { sessionId, messageId, text }),
    removeQueuedMessage: (sessionId, messageId) =>
      rpc<boolean>("remove_queued_message", { sessionId, messageId }),
    popNextQueuedMessage: (sessionId) =>
      rpc<QueuedMessage | null>("pop_next_queued_message", { sessionId }),
    sendQueuedMessageEarly: (sessionId, messageId) =>
      rpc<SendEarlyResult_Serialize>("send_queued_message_early", { sessionId, messageId }),
    compactSession: (sessionId, instructions) =>
      rpc<CompactionOutcomeView>("compact_session", {
        sessionId,
        instructions: instructions ?? null,
      }),
    forkSession: (sessionId, upToSeq, newTitle) =>
      rpc<SessionSummary_Serialize>("fork_session", {
        sessionId,
        upToSeq,
        newTitle: newTitle ?? null,
      }),
    updateSessionTitle: (sessionId, title) =>
      rpc<SessionSummary_Serialize>("update_session_title", { sessionId, title }),
    updateSessionRoute: (input: UpdateSessionRouteInput_Deserialize) =>
      rpc<UpdateSessionRouteResult_Serialize>("update_session_route", { input }),
    updateSessionMetadata: (sessionId, input: UpdateSessionMetadataInput_Deserialize) =>
      rpc<SessionSummary_Serialize>("update_session_metadata", { sessionId, input }),
    markSessionRead: (sessionId, includeChildren = false) =>
      rpc<MarkReadOutcome>("mark_session_read", { sessionId, includeChildren }),
    markProjectRead: (projectId) => rpc<MarkReadOutcome>("mark_project_read", { projectId }),
    markAllSessionsRead: () => rpc<MarkReadOutcome>("mark_all_sessions_read"),
    reorderSessions: (projectId, orderedSessionIds) =>
      rpc<SessionSummary_Serialize[]>("reorder_sessions", { projectId, orderedSessionIds }),
    generateSessionTitle: (input: GenerateSessionTitleInput_Deserialize) =>
      rpc<SessionSummary_Serialize>("generate_session_title", { input }),
    attachSessionImage: (sessionId, bytesBase64) =>
      rpc<AttachedImageView>("attach_session_image", { sessionId, bytesBase64 }),
    exportSessionMarkdown: () => desktopOnlyError("Exporting files to disk"),
    searchMessages: (projectId, query, limit) =>
      rpc<MessageSearchHit[]>("search_messages", {
        projectId: projectId ?? null,
        query,
        limit: limit ?? null,
      }),
    pickFolders: async () => [],
    listProviderStatuses: () => rpc<ProviderStatusView_Serialize[]>("list_provider_statuses"),
    listCredentialAccounts: () => rpc<CredentialAccountsOverview>("list_credential_accounts"),
    addApiKeyAccount: () => desktopOnlyError("Managing API keys"),
    testApiKeyAccount: () => desktopOnlyError("Testing API keys"),
    renameCredentialAccount: () => desktopOnlyError("Managing accounts"),
    setDefaultCredentialAccount: () => desktopOnlyError("Managing accounts"),
    deleteCredentialAccount: () => desktopOnlyError("Managing accounts"),
    listLocalEndpoints: () => rpc<LocalEndpointRecord[]>("list_local_endpoints"),
    createLocalEndpoint: () => desktopOnlyError("Managing local endpoints"),
    updateLocalEndpoint: () => desktopOnlyError("Managing local endpoints"),
    deleteLocalEndpoint: () => desktopOnlyError("Managing local endpoints"),
    discoverLocalEndpoints: async () => [],
    upsertLocalModelOverride: () => desktopOnlyError("Managing local models"),
    deleteLocalModelOverride: () => desktopOnlyError("Managing local models"),
    listCatalogModels: (refreshRemote) =>
      rpc<CatalogModel_Serialize[]>("list_catalog_models", { refreshRemote }),
    getModelVisibility: () => rpc<Record<string, boolean>>("get_model_visibility"),
    updateModelVisibility: () => desktopOnlyError("Changing model visibility"),
    getPermissionPolicy: (projectId) =>
      rpc<PermissionPolicy_Serialize>("get_permission_policy", { projectId: projectId ?? null }),
    updatePermissionPolicy: () => desktopOnlyError("Changing permission policies"),
    resetProjectPermissionPolicy: () => desktopOnlyError("Resetting permission policies"),
    getSessionPermissionMode: (sessionId) =>
      rpc<PermissionMode | null>("get_session_permission_mode", { sessionId }),
    setSessionPermissionMode: () => desktopOnlyError("Changing permission modes"),
    resolveInterrupt: async (sessionId, interruptId, response: InterruptResponse_Deserialize) => {
      await rpc<null>("resolve_interrupt", { sessionId, interruptId, response });
    },
    listCheckpoints: (sessionId) => rpc<CheckpointRecord[]>("list_checkpoints", { sessionId }),
    previewRestoreCheckpoint: () => desktopOnlyError("Restoring checkpoints"),
    restoreCheckpoint: () => desktopOnlyError("Restoring checkpoints"),
    undoLastCheckpoint: () => desktopOnlyError("Undo checkpoints"),
    undoToMessage: () => desktopOnlyError("Undo checkpoints"),
    openPathInOs: () => desktopOnlyError("Opening local files"),
    readWorkspaceFilePreview: () => desktopOnlyError("Reading host workspace files"),
    saveLocalFileAs: () => desktopOnlyError("Saving host files"),
    listSessionPlans: (sessionId) =>
      rpc<PlanRecord_Serialize[]>("list_session_plans", { sessionId }),
    decidePlan: (planId, status: PlanStatus, feedback) =>
      rpc<PlanRecord_Serialize>("decide_plan", { planId, status, feedback: feedback ?? null }),
    listPendingReviews: () => rpc<ReviewProposalView_Serialize[]>("list_pending_reviews"),
    approveReviewProposal: async (id, editedContent, expectedBaseSha256) => {
      await rpc<null>("approve_review_proposal", {
        id,
        editedContent: editedContent ?? null,
        expectedBaseSha256: expectedBaseSha256 ?? null,
      });
    },
    rejectReviewProposal: async (id) => {
      await rpc<null>("reject_review_proposal", { id });
    },
    getMemoryContents: (projectId) =>
      rpc<MemoryContentsView_Serialize>("get_memory_contents", { projectId: projectId ?? null }),
    saveMemoryContent: async (scope, projectId, content) => {
      await rpc<null>("save_memory_content", {
        scope,
        projectId: projectId ?? null,
        content,
      });
    },
    getArchivistConfig: () => rpc("get_archivist_config"),
    updateArchivistConfig: () => desktopOnlyError("Updating archivist settings"),
    listMemoryAutoWrites: () => rpc<MemoryAutoWriteRecord_Serialize[]>("list_memory_auto_writes"),
    undoMemoryAutoWrite: () => desktopOnlyError("Undoing memory writes"),
    consolidateMemory: () => desktopOnlyError("Consolidating memory"),
    getPolicyOverview: (tier: ModelTier) =>
      rpc<PolicyOverviewView_Serialize>("get_policy_overview", { tier }),
    savePolicyContent: () => desktopOnlyError("Editing policies"),
    rollbackPolicyVersion: () => desktopOnlyError("Rolling back policies"),
    previewPolicyEvolve: () => desktopOnlyError("Policy evolution"),
    runPolicyEvolve: () => desktopOnlyError("Policy evolution"),
    listActiveSkills: (projectId) =>
      rpc<SkillSummaryView_Serialize[]>("list_active_skills", { projectId }),
    listPlugins: (projectId) =>
      rpc<PluginSummary_Serialize[]>("list_plugins", { projectId: projectId ?? null }),
    installPluginFromFolder: () => desktopOnlyError("Installing plugins"),
    installPluginFromGithub: () => desktopOnlyError("Installing plugins"),
    setPluginEnabled: () => desktopOnlyError("Managing plugins"),
    uninstallPlugin: () => desktopOnlyError("Uninstalling plugins"),
    listMcpServers: (projectId) => rpc<McpServerStatusView[]>("list_mcp_servers", { projectId }),
    listSessionMcpAppViews: (sessionId) => rpc("list_session_mcp_app_views", { sessionId }),
    openMcpAppLink: () => desktopOnlyError("Opening MCP App external links"),
    callMcpAppTool: () => desktopOnlyError("Calling MCP App tools"),
    updateMcpAppModelContext: () => desktopOnlyError("Updating MCP App model context"),
    sanitizeMcpAppMessage: () => desktopOnlyError("Sending MCP App messages"),
    approveMcpStdioServer: () => desktopOnlyError("Approving local MCP servers"),
    refreshMcpServerTools: () => desktopOnlyError("Refreshing MCP servers"),
    saveUserMcpServer: () => desktopOnlyError("Managing MCP servers"),
    setUserMcpServerEnabled: () => desktopOnlyError("Managing MCP servers"),
    deleteUserMcpServer: () => desktopOnlyError("Managing MCP servers"),
    searchMcpRegistry: async () => [],
    listSchedules: (projectId) =>
      rpc<ScheduleRecord_Serialize[]>("list_schedules", { projectId: projectId ?? null }),
    createSchedule: () => desktopOnlyError("Creating automations"),
    updateSchedule: () => desktopOnlyError("Updating automations"),
    deleteSchedule: () => desktopOnlyError("Deleting automations"),
    pauseSchedule: () => desktopOnlyError("Pausing automations"),
    resumeSchedule: () => desktopOnlyError("Resuming automations"),
    runScheduleNow: () => desktopOnlyError("Running automations"),
    runSchedulePreview: () => desktopOnlyError("Previewing automations"),
    cancelScheduleRun: () => desktopOnlyError("Canceling automations"),
    promoteAutomationSession: () => desktopOnlyError("Promoting automations"),
    listAutomationCapabilities: () => desktopOnlyError("Automation capabilities"),
    draftAutomationFromPrompt: () => desktopOnlyError("Drafting automations"),
    listScheduleRuns: (scheduleId, limit) =>
      rpc<ScheduleRunRecord_Serialize[]>("list_schedule_runs", {
        scheduleId,
        limit: limit ?? null,
      }),
    listProjectHooks: () => desktopOnlyError("Managing hooks"),
    approveHooksDir: () => desktopOnlyError("Approving hooks"),
    revokeHooksDir: () => desktopOnlyError("Revoking hooks"),
    runDiagnostics: () => desktopOnlyError("Running host diagnostics"),
    runStorageGc: () => desktopOnlyError("Running storage GC"),
    runSecretScrub: () => desktopOnlyError("Running secret scrub"),
    getTrajectoryConfig: () => rpc<TrajectoryConfig>("get_trajectory_config"),
    setTrajectoryConfig: () => desktopOnlyError("Updating trajectory settings"),
    getTrajectoryStats: () => rpc<TrajectoryStats_Serialize>("get_trajectory_stats"),
    exportTrajectoriesJsonl: () => desktopOnlyError("Exporting trajectories"),
    clearTrajectories: () => desktopOnlyError("Clearing trajectories"),
    getDesktopPreferences: () => rpc<DesktopPreferences_Serialize>("get_desktop_preferences"),
    updateDesktopPreferences: () => desktopOnlyError("Updating desktop preferences"),
    checkForUpdates: () => desktopOnlyError("Checking app updates"),
    installAvailableUpdate: () => desktopOnlyError("Installing updates"),
    relaunchApp: async () => {},
    finishStartup: async () => {},
    getRecoveryState: () => rpc<RecoveryStateSnapshot_Serialize>("get_recovery_state"),
    resumeRecoveryTask: () => desktopOnlyError("Resuming recovery tasks"),
    dismissRecoveryTask: () => desktopOnlyError("Dismissing recovery tasks"),
    listBackgroundProcesses: () =>
      rpc<BackgroundProcessSummary_Serialize[]>("list_background_processes", {
        sessionId: null,
      }),
    getBackgroundProcessLogs: (processId, tailLines) =>
      rpc<BackgroundProcessLogsView_Serialize>("get_background_process_logs", {
        processId,
        tailLines: tailLines ?? null,
      }),
    stopBackgroundProcess: () => desktopOnlyError("Stopping host processes"),
    dismissBackgroundProcess: () => desktopOnlyError("Dismissing host processes"),
    getWebSearchConfig: () => rpc<WebSearchConfigView_Serialize>("get_web_search_config"),
    saveWebSearchConfig: () => desktopOnlyError("Updating web search settings"),
    getSubagentRoleRoutes: () => rpc<SubagentRoleRoutesView>("get_subagent_role_routes"),
    saveSubagentRoleRoutes: () => desktopOnlyError("Updating subagent routing"),
    listExternalRuntimes: () => rpc<ExternalRuntimeStatus_Serialize[]>("list_external_runtimes"),
    refreshExternalRuntimeModels: () => desktopOnlyError("Refreshing subscription runtime models"),
    startExternalRuntimeLogin: () => desktopOnlyError("Signing into subscription runtime"),
    addExternalRuntimeAccount: () => desktopOnlyError("Adding subscription account"),
    renameExternalRuntimeAccount: () => desktopOnlyError("Renaming subscription account"),
    setDefaultExternalRuntimeAccount: () =>
      desktopOnlyError("Setting default subscription account"),
    removeExternalRuntimeAccount: () => desktopOnlyError("Removing subscription account"),
    setExternalRuntimeBinaryPath: () => desktopOnlyError("Configuring runtime binary"),
    testCustomAcpAgent: () => desktopOnlyError("Testing Custom ACP agent"),
    addCustomAcpAgent: () => desktopOnlyError("Adding Custom ACP agent"),
    removeCustomAcpAgent: () => desktopOnlyError("Removing Custom ACP agent"),
    getLspStatus: () => rpc<LspStatusOverview_Serialize>("get_lsp_status"),
    updateLspConfig: () => desktopOnlyError("Updating LSP settings"),
    getBrowserRuntimeStatus: () =>
      rpc<BrowserRuntimeStatus_Serialize>("get_browser_runtime_status"),
    updateBrowserConfig: () => desktopOnlyError("Updating browser settings"),
    clearBrowserProfileData: () => desktopOnlyError("Clearing browser profile"),
    closeSessionBrowser: () => desktopOnlyError("Closing host browser"),
    startBrowserScreencast: () => desktopOnlyError("Browser screencast"),
    stopBrowserScreencast: async () => {},
    browserNavigateUrl: () => desktopOnlyError("Browser navigation"),
    browserNavigateHistory: () => desktopOnlyError("Browser navigation"),
    browserDispatchInput: async () => {},
    browserResizeViewport: () => desktopOnlyError("Browser viewport"),
    compileReflexFromSession: () => desktopOnlyError("Compiling reflexes"),
    listReflexes: (projectId) =>
      rpc<ReflexRecord_Serialize[]>("list_reflexes", { projectId: projectId ?? null }),
    saveReflex: () => desktopOnlyError("Saving reflexes"),
    deleteReflex: () => desktopOnlyError("Deleting reflexes"),
    runReflex: () => desktopOnlyError("Running reflexes"),
    cancelReflexRun: () => desktopOnlyError("Canceling reflexes"),
    listReflexRuns: (reflexId, limit) =>
      rpc<ReflexRunRecord_Serialize[]>("list_reflex_runs", { reflexId, limit: limit ?? null }),
    listReflexSuggestions: async () => [],
    dismissReflexSuggestion: async () => false,
    applyReflexOverlay: () => desktopOnlyError("Applying reflex changes"),
    discardReflexOverlay: () => desktopOnlyError("Discarding reflex changes"),
    getArenaDefaults: () => desktopOnlyError("Arena settings"),
    saveArenaDefaults: () => desktopOnlyError("Arena settings"),
    runArena: () => desktopOnlyError("Running Arena"),
    getArenaRun: (runId) => rpc("get_arena_run", { runId }),
    cancelArenaRun: () => desktopOnlyError("Canceling Arena"),
    discardArenaRun: () => desktopOnlyError("Discarding Arena"),
    applyArenaLane: () => desktopOnlyError("Applying Arena results"),
    graftArenaLanes: () => desktopOnlyError("Grafting Arena results"),
    applyArenaGraft: () => desktopOnlyError("Applying Arena graft"),
    getPersistentDefaults: () => desktopOnlyError("Persistent mode settings"),
    savePersistentDefaults: () => desktopOnlyError("Persistent mode settings"),
    startPersistentRun: (input) =>
      rpc<PersistentRunView_Serialize>("start_persistent_run", { input }),
    resumePersistentRun: () => desktopOnlyError("Resuming Persistent mode"),
    pausePersistentRun: () => desktopOnlyError("Pausing Persistent mode"),
    steerPersistentRun: () => desktopOnlyError("Steering Persistent mode"),
    cancelPersistentRun: () => desktopOnlyError("Canceling Persistent mode"),
    applyPersistentRun: () => desktopOnlyError("Applying Persistent run"),
    discardPersistentRun: () => desktopOnlyError("Discarding Persistent run"),
    getPersistentRunBySession: (sessionId) =>
      rpc<PersistentRunView_Serialize | null>("get_persistent_run_by_session", { sessionId }),
    getSwarmDefaults: () => desktopOnlyError("Swarm mode settings"),
    saveSwarmDefaults: () => desktopOnlyError("Swarm mode settings"),
    runSwarm: (input) => rpc<SwarmRunView_Serialize>("run_swarm", { input }),
    cancelSwarmRun: () => desktopOnlyError("Canceling Swarm mode"),
    cancelSwarmWorker: () => desktopOnlyError("Canceling Swarm worker"),
    sendSwarmMessage: () => desktopOnlyError("Messaging Swarm worker"),
    applySwarmRun: () => desktopOnlyError("Applying Swarm run"),
    discardSwarmRun: () => desktopOnlyError("Discarding Swarm run"),
    getSwarmRunBySession: (sessionId) =>
      rpc<SwarmRunView_Serialize | null>("get_swarm_run_by_session", { sessionId }),
    getVoiceConfig: () => rpc<VoiceConfigView_Serialize>("get_voice_config"),
    saveVoiceConfig: () => desktopOnlyError("Voice settings"),
    listAudioInputDevices: async () => [],
    getVoiceSessionState: () => rpc<VoiceSessionState>("get_voice_session_state"),
    startVoiceRecording: () => desktopOnlyError("Host microphone recording"),
    stopVoiceRecording: () => desktopOnlyError("Host microphone recording"),
    cancelVoiceRecording: async () => false,
    downloadVoiceModel: () => desktopOnlyError("Downloading voice models"),
    cancelVoiceDownload: async () => false,
    deleteVoiceModel: () => desktopOnlyError("Deleting voice models"),
    unloadVoiceModel: async () => false,
    subscribeVoiceSessionEvents: (listener) =>
      subscribeAppEvent("seri:voice-session-event", listener),
    subscribeVoiceDownloadProgress: (listener) =>
      subscribeAppEvent("seri:voice-download-progress", listener),
    listConnectorsOverview: () => rpc<ConnectorOverview_Serialize>("list_connectors_overview"),
    startConnectorOauth: () => desktopOnlyError("Connecting integrations"),
    connectConnectorSecret: () => desktopOnlyError("Connecting integrations"),
    importConnectorLocal: () => desktopOnlyError("Importing credentials"),
    cancelConnectorAuth: async () => false,
    testConnectorAccount: () => desktopOnlyError("Testing integrations"),
    updateConnectorAccount: () => desktopOnlyError("Updating integrations"),
    deleteConnectorAccount: () => desktopOnlyError("Deleting integrations"),
    upsertConnectorBinding: () => desktopOnlyError("Managing integration bindings"),
    deleteConnectorBinding: () => desktopOnlyError("Managing integration bindings"),
    listConnectorTools: () => desktopOnlyError("Listing integration tools"),
    startConnectorPairing: () => desktopOnlyError("Pairing chat bridges"),
    listPendingPairings: async () => [],
    confirmConnectorPairing: () => desktopOnlyError("Pairing chat bridges"),
    attachIntegrationThread: () => desktopOnlyError("Attaching integration threads"),
    updateIntegrationThread: () => desktopOnlyError("Updating integration threads"),
    markIntegrationThreadRead: () => desktopOnlyError("Updating integration threads"),
    listTreeBlueprints: () => rpc<TreeBlueprint_Serialize[]>("list_tree_blueprints"),
    saveTreeBlueprintFromSession: () => desktopOnlyError("Saving blueprints"),
    instantiateTreeBlueprint: () => desktopOnlyError("Instantiating blueprints"),
    deleteTreeBlueprint: () => desktopOnlyError("Deleting blueprints"),
    subscribeConnectorStatusEvents: (listener) =>
      subscribeAppEvent("seri:connector-status-changed", listener),
    subscribeConnectorAuthProgress: (listener) =>
      subscribeAppEvent("seri:connector-auth-progress", listener),
    getRemoteHostStatus: () => desktopOnlyError("Managing linked devices"),
    setRemoteHostEnabled: () => desktopOnlyError("Managing linked devices"),
    updateRemoteHostConfig: () => desktopOnlyError("Managing linked devices"),
    startRemotePairing: () => desktopOnlyError("Linking devices"),
    cancelRemotePairing: async () => {},
    confirmRemotePairing: () => desktopOnlyError("Linking devices"),
    rejectRemotePairing: async () => false,
    renamePairedDevice: () => desktopOnlyError("Managing linked devices"),
    revokePairedDevice: () => desktopOnlyError("Managing linked devices"),
    subscribeRemoteStatusEvents: () => () => {},
    getSyncStatus: () => desktopOnlyError("Sync settings"),
    initializeSyncVault: () => desktopOnlyError("Sync settings"),
    joinSyncVault: () => desktopOnlyError("Sync settings"),
    getSyncRecoveryCode: () => desktopOnlyError("Sync recovery key"),
    bindProjectLocalRoots: () => desktopOnlyError("Binding local folders"),
    claimScheduleOwnership: () => desktopOnlyError("Schedule ownership"),
    claimConnectorOwnership: () => desktopOnlyError("Bridge ownership"),
    probeSyncFolder: () => desktopOnlyError("Sync settings"),
    configureSyncFolder: () => desktopOnlyError("Sync settings"),
    configureSyncS3: () => desktopOnlyError("Sync settings"),
    configureSyncWebdav: () => desktopOnlyError("Sync settings"),
    configureSyncGoogleDrive: () => desktopOnlyError("Sync settings"),
    cancelSyncGoogleDriveAuth: async () => false,
    disableSync: () => desktopOnlyError("Sync settings"),
    runSyncNow: () => desktopOnlyError("Sync settings"),
    startComputerPairing: () => desktopOnlyError("Linking computers"),
    cancelComputerPairing: async () => {},
    pairWithComputer: () => desktopOnlyError("Linking computers"),
    listTrustedP2pPeers: async () => [],
    removeTrustedP2pPeer: async () => false,
    subscribeSyncStatusEvents: () => () => {},
    terminalListShells: async () => [],
    terminalList: async () => [],
    terminalCreate: () => desktopOnlyError("Opening a local terminal"),
    terminalAttach: () => desktopOnlyError("Attaching to a local terminal"),
    terminalDetach: async () => {},
    terminalWriteUser: () => desktopOnlyError("Writing to a local terminal"),
    terminalResize: async () => {},
    terminalAck: async () => {},
    terminalTakeControl: () => desktopOnlyError("Terminal control"),
    terminalHandBack: () => desktopOnlyError("Terminal control"),
    terminalSetShare: () => desktopOnlyError("Terminal sharing"),
    terminalSignal: () => desktopOnlyError("Terminal signals"),
    terminalClose: async () => {},
    getTerminalConfig: () => desktopOnlyError("Terminal settings"),
    updateTerminalConfig: () => desktopOnlyError("Terminal settings"),
    getExecutionEnvironments: (projectId) =>
      rpc<ExecutionEnvironmentsView_Serialize>("get_execution_environments", { projectId }),
    refreshMeshCapabilities: (projectId) =>
      rpc<ExecutionEnvironmentsView_Serialize>("refresh_mesh_capabilities", { projectId }),
    updateSessionExecutionTarget: (sessionId, input) =>
      rpc<ExecutionTargetUpdateOutcome_Serialize>("update_session_execution_target", {
        sessionId,
        input,
      }),
    forkSessionToEnvironment: (sessionId, targetDeviceId, isolationMode, newTitle = null) =>
      rpc<SessionSummary_Serialize>("fork_session_to_environment", {
        sessionId,
        targetDeviceId,
        isolationMode,
        newTitle,
      }),
    switchLocalGitBranch: () => desktopOnlyError("Switching local git branches"),
    meshFetchProjectFile: (deviceId, projectId, relativePath, maxBytes = null) =>
      rpc<MeshFetchedFile>("mesh_fetch_project_file", {
        deviceId,
        projectId,
        relativePath,
        maxBytes,
      }),
    meshProxyLocalModel: (deviceId, endpointId, path, bodyJson) =>
      rpc<MeshProxyLocalModelResponse>("mesh_proxy_local_model", {
        deviceId,
        endpointId,
        path,
        bodyJson,
      }),
    listSshHosts: async () => [],
    configureSshHost: () => desktopOnlyError("Configuring SSH host tunnels"),
    connectSshHost: () => desktopOnlyError("Opening SSH host tunnels"),
    disconnectSshHost: async () => false,
    createPreviewTunnel: (input: CreatePreviewTunnelInput_Deserialize) =>
      rpc<PreviewTunnelView_Serialize>("create_preview_tunnel", { input }),
    listPreviewTunnels: () => rpc<PreviewTunnelView_Serialize[]>("list_preview_tunnels"),
    revokePreviewTunnel: (tunnelId) => rpc<boolean>("revoke_preview_tunnel", { tunnelId }),
    peekTerminalSnapshot: (terminalId, tailLines = null) =>
      rpc<TerminalPeekSnapshot>("peek_terminal_snapshot", { terminalId, tailLines }),
    getWebauthnStatus: () => rpc<WebAuthnStatusView_Serialize>("get_webauthn_status"),
    transcribeRemoteAudio: (audioB64, mimeType = null, filename = null) =>
      rpc<RemoteAudioTranscriptionView>("transcribe_remote_audio", {
        audioB64,
        mimeType,
        filename,
      }),
    getOsWatcherStatus: () => rpc<OsWatcherRuntimeStatus>("get_os_watcher_status"),
    sendWakeOnLan: (macAddress, broadcastAddr = null) =>
      rpc<WolResult>("send_wake_on_lan", { macAddress, broadcastAddr }),
    toggleQuickOverlay: async () => {},
  };

  return client;
}

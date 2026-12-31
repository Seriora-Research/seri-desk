import type {
  CheckpointRecord,
  ModeProgressEvent_Deserialize,
  PlanRecord_Serialize,
  ReasoningEffort,
  SessionMailRecord_Serialize,
  SessionSummary,
  SessionSummary_Serialize,
  SessionTranscriptView_Serialize,
  SwarmRunView_Serialize,
  TurnEvent_Deserialize,
} from "../../bindings/tauri";
import {
  extractFileDiffFromPreview,
  getAvailableCatalogModels,
  getVisibleCatalogModels,
  resolveModelExecutionState,
  resolveSelectedModelForSession,
  type SelectedModel,
  type SubagentActivityItem,
  type ToolActivityItem,
} from "../../features/chat/chatModels";
import { type DesktopClient, formatError } from "../../lib/ipc";
import { createStreamBuffer } from "../../lib/streamBuffer";
import type { LiveStreamStoreHook } from "../liveStreamStore";
import {
  type AppState,
  enrichDerivedAppStatePatch,
  evictSessionData,
  MAX_CACHED_TRANSCRIPTS,
  type StoreGet,
  type StoreSet,
  type StoreSliceContext,
  SWARM_PROGRESS_COALESCE_MS,
  SWARM_TERMINAL_PHASES,
  type SwarmProgressCoalesceEntry,
} from "./types";

export function createStoreSliceContext(
  client: DesktopClient,
  liveStreamStore: LiveStreamStoreHook,
  rawSet: StoreSet,
  get: StoreGet,
): StoreSliceContext {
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
  const inFlightTranscripts = new Map<string, Promise<SessionTranscriptView_Serialize | null>>();
  const inFlightMail = new Map<string, Promise<SessionMailRecord_Serialize[]>>();

  const nextDesktopPrefsSeq = (): number => {
    desktopPrefsSeq += 1;
    return desktopPrefsSeq;
  };
  const isDesktopPrefsSeqCurrent = (seq: number): boolean => seq === desktopPrefsSeq;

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
    inFlightTranscripts.delete(sessionId);
    inFlightMail.delete(sessionId);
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
      state.activeModeRunningIds.swarm[sessionId] ||
      (state.queuedMessagesBySession[sessionId]?.length ?? 0) > 0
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
    } else if (event.type === "user-message-injected") {
      liveStreamStore.getState().recordInjectedUserMessage(sessionId, {
        id: event.id,
        text: event.text,
        attachments: event.attachments.map((att) => ({
          artifactId: att.sha256,
          sha256: att.sha256,
          mime: att.mime,
          url: att.url,
          bytes: att.bytes,
        })),
      });
      set((state) => {
        const current = state.queuedMessagesBySession[sessionId];
        if (!current?.some((item) => item.id === event.id)) {
          return {};
        }
        return {
          queuedMessagesBySession: {
            ...state.queuedMessagesBySession,
            [sessionId]: current.filter((item) => item.id !== event.id),
          },
        };
      });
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
      set((state) => {
        const nextPending = {
          ...state.pendingInterruptBySession,
          [sessionId]: event.request,
        };
        if (event.request.kind === "browser-handoff") {
          const nextUrls = event.request.currentUrl
            ? {
                ...state.activeBrowserUrlBySession,
                [sessionId]: event.request.currentUrl,
              }
            : state.activeBrowserUrlBySession;
          const nextDismissed = { ...state.browserSplitDismissedBySession };
          delete nextDismissed[sessionId];
          const isActiveSession = state.activeSessionId === sessionId;
          return {
            pendingInterruptBySession: nextPending,
            activeBrowserUrlBySession: nextUrls,
            browserSplitDismissedBySession: nextDismissed,
            browserSplitOpen: isActiveSession ? true : state.browserSplitOpen,
            splitSessionId: isActiveSession ? null : state.splitSessionId,
            activeCodeFilePath: isActiveSession ? null : state.activeCodeFilePath,
            activeMcpAppView: isActiveSession ? null : state.activeMcpAppView,
          };
        }
        return {
          pendingInterruptBySession: nextPending,
        };
      });
    } else if (event.type === "interrupt-resolved") {
      const resolvedInterrupt = get().pendingInterruptBySession[sessionId];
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
      if (
        resolvedInterrupt?.kind === "permission-approval" &&
        resolvedInterrupt.interruptId === event.interruptId
      ) {
        const state = get();
        const sessionProjectId =
          Object.entries(state.sessionsByProject).find(([, list]) =>
            list.some((s) => s.id === sessionId),
          )?.[0] ?? state.activeProjectId;
        if (sessionProjectId) {
          void state.loadPermissionPolicy(sessionProjectId);
        }
      }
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

  const selectedModelsEqual = (a: SelectedModel | null, b: SelectedModel | null): boolean => {
    if (a === b) return true;
    if (!a || !b) return false;
    return (
      a.providerId === b.providerId &&
      a.modelId === b.modelId &&
      a.credentialKind === b.credentialKind &&
      a.credentialId === b.credentialId &&
      a.accountLabel === b.accountLabel &&
      a.displayName === b.displayName &&
      a.contextWindow === b.contextWindow &&
      a.reasoning.type === b.reasoning.type &&
      a.contextTiers.length === b.contextTiers.length &&
      a.speedTiers.length === b.speedTiers.length &&
      a.modelTier === b.modelTier
    );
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
    const activeSession = state.activeSessionId
      ? (state.sessionsById[state.activeSessionId] ?? null)
      : null;
    const activeProject = state.projects.find((p) => p.id === state.activeProjectId) ?? null;
    const routeHint =
      activeSession?.modelProvider && activeSession.modelId
        ? activeSession
        : activeProject?.defaultRoute
          ? {
              modelProvider: activeProject.defaultRoute.providerId,
              modelId: activeProject.defaultRoute.modelId,
              credentialKind: activeProject.defaultRoute.credentialKind,
              credentialId: activeProject.defaultRoute.credentialId ?? null,
            }
          : activeSession;
    const resolved = resolveSelectedModelForSession(visible, state.selectedModel, routeHint);
    const nextModel = selectedModelsEqual(state.selectedModel, resolved)
      ? state.selectedModel
      : resolved;
    const effortHint = (activeSession?.reasoningEffort ??
      activeProject?.defaultRoute?.reasoningEffort ??
      null) as ReasoningEffort | null;
    const executionState = resolveModelExecutionState(
      nextModel,
      state.modelPrefsByKey,
      state.selectedEffort,
      effortHint,
    );
    if (
      nextModel === state.selectedModel &&
      executionState.selectedEffort === state.selectedEffort &&
      executionState.selectedContextWindow === state.selectedContextWindow &&
      executionState.selectedSpeedMode === state.selectedSpeedMode
    ) {
      return;
    }
    set({
      selectedModel: nextModel,
      ...executionState,
    });
  };

  const upsertSessionInList = (session: SessionSummary_Serialize) => {
    set((state) => {
      const list = state.sessionsByProject[session.projectId] ?? [];
      const idx = list.findIndex((s) => s.id === session.id);
      let nextList: SessionSummary[];
      if (idx < 0) {
        if (list.length === 0 || session.updatedAtMs >= (list[0]?.updatedAtMs ?? 0)) {
          nextList = [session, ...list];
        } else {
          nextList = [session, ...list].sort((a, b) => b.updatedAtMs - a.updatedAtMs);
        }
      } else {
        const existing = list[idx];
        if (existing === session) {
          return state;
        }
        nextList = list.slice();
        nextList[idx] = session;
        const prevOk =
          idx === 0 ||
          (nextList[idx - 1]?.updatedAtMs ?? Number.POSITIVE_INFINITY) >= session.updatedAtMs;
        const nextOk =
          idx === nextList.length - 1 ||
          session.updatedAtMs >= (nextList[idx + 1]?.updatedAtMs ?? Number.NEGATIVE_INFINITY);
        if (!prevOk || !nextOk) {
          nextList.sort((a, b) => b.updatedAtMs - a.updatedAtMs);
        }
      }
      return {
        sessionsByProject: {
          ...state.sessionsByProject,
          [session.projectId]: nextList,
        },
        sessionsById: {
          ...state.sessionsById,
          [session.id]: session,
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
    const nextModel = selectedModelsEqual(state.selectedModel, resolved)
      ? state.selectedModel
      : resolved;
    const effortFromSession = (session.reasoningEffort ?? null) as ReasoningEffort | null;
    const executionState = resolveModelExecutionState(
      nextModel,
      state.modelPrefsByKey,
      state.selectedEffort,
      effortFromSession,
    );
    if (
      nextModel === state.selectedModel &&
      executionState.selectedEffort === state.selectedEffort &&
      executionState.selectedContextWindow === state.selectedContextWindow &&
      executionState.selectedSpeedMode === state.selectedSpeedMode
    ) {
      return;
    }
    set({
      selectedModel: nextModel,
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
    const initialState = get();
    if (
      navUpdate === "record" &&
      initialState.activeMainView === "chat" &&
      initialState.activeProjectId === targetProjectId &&
      initialState.activeSessionId === sessionId &&
      !initialState.checkpointsOpen &&
      initialState.error === null &&
      (!sessionId || isTranscriptFresh(initialState, sessionId))
    ) {
      return;
    }

    const switchingProject = targetProjectId !== initialState.activeProjectId;
    const evictedOnTouch: string[] = [];
    set((state) => {
      let navPatch: Partial<AppState> = {};
      if (typeof navUpdate === "number") {
        navPatch = { navIndex: navUpdate };
      } else {
        const current = state.navIndex >= 0 ? state.navHistory[state.navIndex] : undefined;
        if (!current || current.projectId !== targetProjectId || current.sessionId !== sessionId) {
          const trimmed = state.navIndex >= 0 ? state.navHistory.slice(0, state.navIndex + 1) : [];
          const nextHistory = [...trimmed, { projectId: targetProjectId, sessionId }].slice(-50);
          navPatch = { navHistory: nextHistory, navIndex: nextHistory.length - 1 };
        }
      }

      let lruPatch: Partial<AppState> = {};
      if (sessionId && sessionId in state.transcriptsBySession) {
        const { patch, evictedIds } = applyTranscriptLru(state, sessionId, undefined, {
          activeSessionId: sessionId,
        });
        evictedOnTouch.push(...evictedIds);
        lruPatch = patch;
      }

      return {
        ...lruPatch,
        ...navPatch,
        activeMainView: "chat",
        activeProjectId: targetProjectId,
        activeSessionId: sessionId,
        activeMcpAppView:
          state.activeMcpAppView && state.activeMcpAppView.sessionId === sessionId
            ? state.activeMcpAppView
            : null,
        checkpointsOpen: false,
        error: null,
      };
    });
    for (const id of evictedOnTouch) {
      cleanupSessionSideEffects(id);
    }

    try {
      if (sessionId) {
        const currentSummary = get().sessionsById[sessionId];
        if ((currentSummary?.integrationThread?.unreadCount ?? 0) > 0) {
          await get().markIntegrationThreadRead(sessionId);
        }
        if (currentSummary?.markedUnread) {
          await get().updateSessionMetadata(sessionId, { markedUnread: false });
        }
      }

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

        const summary = state.sessionsById[sessionId];
        const mailAlreadyFresh =
          transcriptFresh &&
          sessionId in state.sessionMailBySession &&
          (summary?.unreadMailCount ?? 0) === 0;
        if (!mailAlreadyFresh) {
          tasks.push(get().loadSessionMail(sessionId));
        }

        if (shouldLoadPersistentForSession(state, sessionId, transcriptFresh)) {
          tasks.push(get().loadPersistentRunForSession(sessionId));
        }
        if (shouldLoadSwarmForSession(state, sessionId, transcriptFresh)) {
          tasks.push(get().loadSwarmRunForSession(sessionId));
        }
        tasks.push(get().loadQueuedMessages(sessionId));

        if (tasks.length > 0) {
          await Promise.all(tasks);
        }
      }
    } catch (err) {
      set({ error: formatError(err) });
    }
  };

  const loadSessionsForProject = async (projectId: string, preferredSessionId?: string | null) => {
    const sessions = await client.listSessions(projectId);
    let nextActiveId: string | null = null;
    set((state) => {
      const firstActive = sessions.find((session) => !session.archived) ?? sessions[0] ?? null;
      nextActiveId =
        preferredSessionId !== undefined
          ? preferredSessionId
          : sessions.some((session) => session.id === state.activeSessionId)
            ? state.activeSessionId
            : (firstActive?.id ?? null);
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
    client,
    liveStreamStore,
    set,
    get,
    nextPolicySeq,
    isPolicySeqCurrent,
    nextDesktopPrefsSeq,
    isDesktopPrefsSeqCurrent,
    foregroundCompletedAt,
    foregroundActiveSessions,
    backgroundStreamBuffers,
    checkedNoPersistentSessions,
    checkedNoSwarmSessions,
    inFlightCheckpoints,
    inFlightTranscripts,
    inFlightMail,
    getOrCreateBackgroundStreamBuffer,
    disposeBackgroundStreamBuffer,
    clearSwarmProgressCoalescer,
    clearAllSwarmProgressCoalescers,
    cleanupSessionSideEffects,
    applyTranscriptLru,
    touchTranscriptLru,
    scheduleSwarmProgressSync,
    applyNonDeltaTurnEvent,
    reconcileSelectedModel,
    upsertSessionInList,
    recordNavEntry,
    reconcileCachedSessionModel,
    isTranscriptFresh,
    shouldLoadPersistentForSession,
    shouldLoadSwarmForSession,
    activateSession,
    loadSessionsForProject,
    syncCatalogAndSelection,
    syncSubscriptionsAndProviders,
  };
}

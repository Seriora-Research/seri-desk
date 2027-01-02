import type { SessionSummary } from "../../bindings/tauri";
import { formatError, GENERAL_PROJECT_ID } from "../../lib/ipc";
import { deriveInitialSessionTitle } from "../../lib/sessionTitle";
import {
  type AppState,
  buildSessionsById,
  createInitialAppState,
  evictSessionData,
  resolveFallbackProjectId,
  type SliceCreator,
  setFlagInRecord,
  type WorkspaceSlice,
} from "./types";

const COMPOSER_DRAFTS_STORAGE_KEY = "seri.composer.drafts.v1";
const SESSION_DRAFT_PREFIX = "session:";
const DRAFT_PERSIST_DEBOUNCE_MS = 180;

export function draftScopeKey(projectId: string, sessionId: string | null): string {
  return sessionId ? `${SESSION_DRAFT_PREFIX}${sessionId}` : `new:${projectId}`;
}

export const createWorkspaceSlice: SliceCreator<WorkspaceSlice> = (ctx) => {
  const {
    client,
    liveStreamStore,
    set,
    get,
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
    clearAllSwarmProgressCoalescers,
    cleanupSessionSideEffects,
    applyTranscriptLru,
    touchTranscriptLru,
    applyNonDeltaTurnEvent,
    reconcileSelectedModel,
    upsertSessionInList,
    recordNavEntry,
    reconcileCachedSessionModel,
    isTranscriptFresh,
    activateSession,
    loadSessionsForProject,
  } = ctx;

  const persistDraftsToStorage = client.mode === "desktop";
  const draftsByScope = new Map<string, string>();
  let draftPersistTimer: ReturnType<typeof setTimeout> | null = null;
  let draftsHydrated = false;

  const hydrateDraftsIfNeeded = () => {
    if (draftsHydrated) return;
    draftsHydrated = true;
    if (!persistDraftsToStorage || typeof window === "undefined" || !window.sessionStorage) {
      return;
    }
    try {
      const raw = window.sessionStorage.getItem(COMPOSER_DRAFTS_STORAGE_KEY);
      if (!raw) return;
      const parsed = JSON.parse(raw) as Record<string, unknown>;
      const indicators: Record<string, boolean> = {};
      for (const [key, value] of Object.entries(parsed)) {
        if (typeof value === "string" && value.length > 0) {
          draftsByScope.set(key, value);
          if (key.startsWith(SESSION_DRAFT_PREFIX) && value.trim().length > 0) {
            indicators[key.slice(SESSION_DRAFT_PREFIX.length)] = true;
          }
        }
      }
      if (Object.keys(indicators).length > 0) {
        set({ hasDraftBySessionId: indicators });
      }
    } catch {
      // Ignore storage read errors in restricted environments.
    }
  };

  const flushDraftsToStorage = () => {
    if (!persistDraftsToStorage || typeof window === "undefined" || !window.sessionStorage) {
      return;
    }
    try {
      if (draftsByScope.size === 0) {
        window.sessionStorage.removeItem(COMPOSER_DRAFTS_STORAGE_KEY);
        return;
      }
      const obj: Record<string, string> = {};
      for (const [key, value] of draftsByScope.entries()) {
        obj[key] = value;
      }
      window.sessionStorage.setItem(COMPOSER_DRAFTS_STORAGE_KEY, JSON.stringify(obj));
    } catch {
      // Ignore storage quota errors.
    }
  };

  const scheduleDraftPersist = () => {
    if (!persistDraftsToStorage || typeof window === "undefined" || !window.sessionStorage) {
      return;
    }
    if (draftPersistTimer !== null) {
      globalThis.clearTimeout(draftPersistTimer);
    }
    draftPersistTimer = globalThis.setTimeout(() => {
      draftPersistTimer = null;
      flushDraftsToStorage();
    }, DRAFT_PERSIST_DEBOUNCE_MS);
  };

  const setScopeDraftInternal = (scopeKey: string, text: string) => {
    hydrateDraftsIfNeeded();
    if (text.length === 0) {
      draftsByScope.delete(scopeKey);
    } else {
      draftsByScope.set(scopeKey, text);
    }
    scheduleDraftPersist();

    if (scopeKey.startsWith(SESSION_DRAFT_PREFIX)) {
      const sessionId = scopeKey.slice(SESSION_DRAFT_PREFIX.length);
      const nextHasDraft = text.trim().length > 0;
      const current = Boolean(get().hasDraftBySessionId[sessionId]);
      if (current !== nextHasDraft) {
        set((state) => {
          if (nextHasDraft) {
            return {
              hasDraftBySessionId: {
                ...state.hasDraftBySessionId,
                [sessionId]: true,
              },
            };
          }
          const nextMap = { ...state.hasDraftBySessionId };
          delete nextMap[sessionId];
          return { hasDraftBySessionId: nextMap };
        });
      }
    }
  };

  const clearSessionDraftInternal = (sessionId: string) => {
    setScopeDraftInternal(`${SESSION_DRAFT_PREFIX}${sessionId}`, "");
  };

  const clearAllDraftsInternal = () => {
    draftsByScope.clear();
    if (draftPersistTimer !== null) {
      globalThis.clearTimeout(draftPersistTimer);
      draftPersistTimer = null;
    }
    flushDraftsToStorage();
  };

  return {
    async bootstrap(options) {
      let shellReadyNotified = false;
      const notifyShellReady = () => {
        if (!shellReadyNotified) {
          shellReadyNotified = true;
          options?.onShellReady?.();
        }
      };

      set({ loading: true, error: null });
      try {
        // Launch Stage 1 (appInfo, listProjects, initial active project's sessions) and global IPCs concurrently at T=0.
        const initialProjectId = get().activeProjectId;
        const appInfoPromise = client.appInfo();
        const projectsPromise = client.listProjects(get().includeArchived);
        const initialSessionsPromise = client.listSessions(initialProjectId).catch(() => []);
        const globalDataPromise = Promise.all([
          client.listProviderStatuses().catch(() => get().providerStatuses),
          client.listExternalRuntimes().catch(() => get().externalRuntimes),
          client.listCredentialAccounts().catch(() => get().credentialAccounts),
          client.listCatalogModels(false).catch(() => get().catalogModels),
          client.getModelVisibility().catch(() => get().modelVisibility),
          client.getPermissionPolicy(null).catch(() => get().globalPermissionPolicy),
          client.listPendingReviews().catch(() => get().pendingReviews),
          client.getVoiceConfig().catch(() => get().voiceConfig),
        ]).then(
          ([
            providerStatuses,
            externalRuntimes,
            credentialAccounts,
            catalogModels,
            modelVisibility,
            globalPolicy,
            pendingReviews,
            voiceConfig,
          ]) => {
            set((state) => ({
              providerStatuses,
              externalRuntimes,
              credentialAccounts,
              catalogModels,
              modelVisibility,
              pendingReviews,
              globalPermissionPolicy: globalPolicy,
              voiceConfig: state.voiceConfig ?? voiceConfig,
            }));
            reconcileSelectedModel();
          },
        );

        const [appInfo, projects] = await Promise.all([appInfoPromise, projectsPromise]);
        const activeProjectId = resolveFallbackProjectId(projects, initialProjectId);

        // Reuse the T=0 sessions fetch when activeProjectId matches; otherwise fetch the resolved fallback project.
        const activeSessionsPromise =
          activeProjectId === initialProjectId
            ? initialSessionsPromise
            : client.listSessions(activeProjectId).catch(() => []);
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
        const firstActiveSession =
          activeSessions.find((session) => !session.archived) ?? activeSessions[0] ?? null;
        const nextSessionId = activeSessions.some((session) => session.id === get().activeSessionId)
          ? get().activeSessionId
          : (firstActiveSession?.id ?? null);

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
        const mailPromise = nextSessionId
          ? get().loadSessionMail(nextSessionId)
          : Promise.resolve([]);

        await transcriptPromise;
        notifyShellReady();

        await Promise.all([
          mailPromise,
          globalDataPromise,
          projectScopedPromise,
          otherSessionsPromise,
        ]);
      } catch (err) {
        set({ loading: false, error: formatError(err) });
        notifyShellReady();
      }
    },

    async selectProject(projectId) {
      set({ activeMainView: "chat", activeProjectId: projectId, error: null });
      try {
        const [, , activeSkills] = await Promise.all([
          loadSessionsForProject(projectId),
          get().loadPermissionPolicy(projectId),
          client.listActiveSkills(projectId).catch(() => []),
        ]);
        set({ activeSkills });
        if (!get().activeSessionId) {
          reconcileSelectedModel();
        }
        recordNavEntry(projectId, get().activeSessionId);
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
          activeMainView: "chat",
          activeProjectId: created.id,
          sessionsByProject: {
            ...state.sessionsByProject,
            [created.id]: [],
          },
          activeSessionId: null,
          newProjectModalOpen: false,
        }));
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
        } else if (id === nextActiveId && !get().activeSessionId) {
          reconcileSelectedModel();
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
          clearSessionDraftInternal(session.id);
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
      set({ activeMainView: "chat" });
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
      set({ activeMainView: "chat" });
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
      set({ activeMainView: "chat" });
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
        activeMainView: "chat",
        activeProjectId: projectId,
        activeSessionId: null,
        draftPermissionMode: null,
        draftExecutionDeviceId: null,
        draftExecutionSshHost: null,
        draftIsolationMode: "local-checkout",
        pendingEnvironmentFork: null,
        checkpointsOpen: false,
        error: null,
      });
      reconcileSelectedModel();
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
      const draftMode = get().draftPermissionMode;
      const draftDeviceId = get().draftExecutionDeviceId;
      const draftSshHost = get().draftExecutionSshHost;
      const draftIsolation = get().draftIsolationMode;
      set({ error: null });
      try {
        let created = await client.createSession({ projectId, title: title ?? null });
        if (draftMode !== null) {
          await client.setSessionPermissionMode(created.id, draftMode).catch(() => null);
        }
        if (
          draftDeviceId !== null ||
          draftSshHost !== null ||
          draftIsolation !== "local-checkout"
        ) {
          const outcome = await client
            .updateSessionExecutionTarget(created.id, {
              executionDeviceId: draftSshHost ? null : draftDeviceId,
              executionSshHost: draftSshHost,
              isolationMode: draftIsolation,
            })
            .catch(() => null);
          if (outcome && !outcome.requiresFork) {
            created = outcome.session;
          }
        }
        set((state) => {
          const existing = state.sessionsByProject[projectId] ?? [];
          return {
            activeMainView: "chat",
            activeProjectId: projectId,
            sessionsByProject: {
              ...state.sessionsByProject,
              [projectId]: [created, ...existing],
            },
            activeSessionId: created.id,
            draftPermissionMode: null,
            draftExecutionDeviceId: null,
            draftExecutionSshHost: null,
            draftIsolationMode: "local-checkout",
            pendingEnvironmentFork: null,
            sessionPermissionModeBySession:
              draftMode !== null
                ? {
                    ...state.sessionPermissionModeBySession,
                    [created.id]: draftMode,
                  }
                : state.sessionPermissionModeBySession,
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
        const childIntegrationIds = Object.values(get().sessionsByProject)
          .flat()
          .filter((session) => session.integrationThread != null && session.parentSessionId === id)
          .map((session) => session.id);
        const removedIds = new Set<string>([id, ...childIntegrationIds]);
        for (const removedId of removedIds) {
          foregroundActiveSessions.delete(removedId);
          cleanupSessionSideEffects(removedId);
          clearSessionDraftInternal(removedId);
        }
        let nextActiveId: string | null = null;
        set((state) => {
          const updatedByProject: Record<string, SessionSummary[]> = {};
          for (const [projectId, list] of Object.entries(state.sessionsByProject)) {
            updatedByProject[projectId] = list.filter((session) => !removedIds.has(session.id));
          }
          const activeList = updatedByProject[state.activeProjectId] ?? [];
          nextActiveId =
            state.activeSessionId && removedIds.has(state.activeSessionId)
              ? (activeList[0]?.id ?? null)
              : state.activeSessionId;

          let evictedState: AppState = state;
          let evictedPatch: Partial<AppState> = {};
          const nextSessionModes = { ...state.sessionPermissionModeBySession };
          let nextStreaming = state.activeStreamingSessionIds;
          for (const removedId of removedIds) {
            const patch = evictSessionData(evictedState, removedId);
            evictedState = { ...evictedState, ...patch };
            evictedPatch = { ...evictedPatch, ...patch };
            delete nextSessionModes[removedId];
            nextStreaming = setFlagInRecord(nextStreaming, removedId, false);
          }

          return {
            ...evictedPatch,
            sessionPermissionModeBySession: nextSessionModes,
            sessionsByProject: updatedByProject,
            sessionsById: buildSessionsById(updatedByProject),
            activeSessionId: nextActiveId,
            splitSessionId:
              state.splitSessionId && removedIds.has(state.splitSessionId)
                ? null
                : state.splitSessionId,
            activeStreamingSessionIds: nextStreaming,
            arenaRunningSessionId:
              state.arenaRunningSessionId && removedIds.has(state.arenaRunningSessionId)
                ? null
                : state.arenaRunningSessionId,
            arenaCancellingSessionId:
              state.arenaCancellingSessionId && removedIds.has(state.arenaCancellingSessionId)
                ? null
                : state.arenaCancellingSessionId,
            composerDraftRequest:
              state.composerDraftRequest && removedIds.has(state.composerDraftRequest.sessionId)
                ? null
                : state.composerDraftRequest,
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

    async pickFolders() {
      try {
        return await client.pickFolders();
      } catch (err) {
        set({ error: formatError(err) });
        return [];
      }
    },

    async updateSessionMetadata(sessionId, input) {
      set({ error: null });
      try {
        const updated = await client.updateSessionMetadata(sessionId, input);
        const refreshed = await client.listSessions(updated.projectId);
        let nextActiveId: string | null | undefined;
        set((state) => {
          const nextByProject = {
            ...state.sessionsByProject,
            [updated.projectId]: refreshed,
          };
          const archivingActive =
            input.archived === true &&
            (state.activeSessionId === sessionId ||
              refreshed.some(
                (s) => s.id === state.activeSessionId && s.parentSessionId === sessionId,
              ));
          let nextSplit = state.splitSessionId;
          if (
            input.archived === true &&
            nextSplit &&
            (nextSplit === sessionId ||
              refreshed.some((s) => s.id === nextSplit && s.parentSessionId === sessionId))
          ) {
            nextSplit = null;
          }
          if (archivingActive) {
            nextActiveId = refreshed.find((s) => !s.archived)?.id ?? null;
          }
          const existingTranscript = state.transcriptsBySession[sessionId];
          return {
            sessionsByProject: nextByProject,
            ...(nextActiveId !== undefined ? { activeSessionId: nextActiveId } : {}),
            splitSessionId: nextSplit,
            ...(existingTranscript
              ? {
                  transcriptsBySession: {
                    ...state.transcriptsBySession,
                    [sessionId]: { ...existingTranscript, session: updated },
                  },
                }
              : {}),
          };
        });
        if (nextActiveId) {
          await get().loadTranscript(nextActiveId);
        }
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async markSessionRead(sessionId, includeChildren = true) {
      set({ error: null });
      try {
        const outcome = await client.markSessionRead(sessionId, includeChildren);
        const target = get().sessionsById[sessionId];
        if (target) {
          const refreshed = await client.listSessions(target.projectId);
          set((state) => ({
            sessionsByProject: {
              ...state.sessionsByProject,
              [target.projectId]: refreshed,
            },
          }));
        }
        return outcome;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async markProjectRead(projectId) {
      set({ error: null });
      try {
        const outcome = await client.markProjectRead(projectId);
        const refreshed = await client.listSessions(projectId);
        set((state) => ({
          sessionsByProject: {
            ...state.sessionsByProject,
            [projectId]: refreshed,
          },
        }));
        return outcome;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async markAllSessionsRead() {
      set({ error: null });
      try {
        const outcome = await client.markAllSessionsRead();
        const projectIds = Object.keys(get().sessionsByProject);
        const entries = await Promise.all(
          projectIds.map(async (pid) => [pid, await client.listSessions(pid)] as const),
        );
        set((state) => {
          const nextByProject = { ...state.sessionsByProject };
          for (const [pid, list] of entries) {
            nextByProject[pid] = list;
          }
          return { sessionsByProject: nextByProject };
        });
        return outcome;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async reorderSessions(projectId, orderedSessionIds) {
      set({ error: null });
      set((state) => {
        const existing = state.sessionsByProject[projectId];
        if (!existing) return {};
        const orderIndex = new Map(orderedSessionIds.map((id, idx) => [id, idx]));
        return {
          sessionsByProject: {
            ...state.sessionsByProject,
            [projectId]: existing.map((s) =>
              orderIndex.has(s.id) ? { ...s, sortOrder: orderIndex.get(s.id) ?? null } : s,
            ),
          },
        };
      });
      try {
        const refreshed = await client.reorderSessions(projectId, orderedSessionIds);
        set((state) => ({
          sessionsByProject: {
            ...state.sessionsByProject,
            [projectId]: refreshed,
          },
        }));
      } catch (err) {
        set({ error: formatError(err) });
      }
    },

    async forkSessionLatest(sessionId) {
      set({ error: null });
      try {
        const forked = await client.forkSession(sessionId, 0xffffffff, null);
        upsertSessionInList(forked);
        await activateSession(forked.projectId, forked.id, "record");
        return forked;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    getComposerDraft(scopeKey) {
      hydrateDraftsIfNeeded();
      return draftsByScope.get(scopeKey) ?? "";
    },

    setComposerDraft(scopeKey, text) {
      setScopeDraftInternal(scopeKey, text);
    },

    toggleSidebar() {
      set((state) => ({ sidebarOpen: !state.sidebarOpen }));
    },

    openIntegrations(options) {
      set((state) => ({
        activeMainView: "integrations",
        settingsOpen: false,
        integrationsTab: options?.tab ?? "catalog",
        integrationsFocusConnectorId: options?.connectorId ?? null,
        integrationsFocusAccountId: options?.accountId ?? null,
        integrationsOpenAddMcpNonce: options?.openAddMcp
          ? state.integrationsOpenAddMcpNonce + 1
          : state.integrationsOpenAddMcpNonce,
      }));
    },

    closeIntegrations() {
      set({
        activeMainView: "chat",
        integrationsFocusConnectorId: null,
        integrationsFocusAccountId: null,
      });
    },

    setIntegrationsTab(tab) {
      set({
        integrationsTab: tab,
        integrationsFocusConnectorId: null,
        integrationsFocusAccountId: null,
      });
    },

    clearIntegrationsFocus() {
      set({
        integrationsFocusConnectorId: null,
        integrationsFocusAccountId: null,
      });
    },

    openSettings(section, subTab) {
      set((state) => {
        const nextSection = section ?? state.activeSettingsSection;
        const nextSubTab =
          subTab !== undefined
            ? subTab
            : section && section !== state.activeSettingsSection
              ? null
              : state.activeSettingsSubTab;
        return {
          settingsOpen: true,
          activeSettingsSection: nextSection,
          activeSettingsSubTab: nextSubTab,
        };
      });
    },

    closeSettings() {
      set({ settingsOpen: false });
    },

    setActiveSettingsSection(section, subTab) {
      set({ activeSettingsSection: section, activeSettingsSubTab: subTab ?? null });
    },

    setNewProjectModalOpen(open) {
      set({ newProjectModalOpen: open });
    },

    clearError() {
      set({ error: null });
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

    async openPathInOs(path) {
      try {
        await client.openPathInOs(path);
      } catch (err) {
        set({ error: formatError(err) });
      }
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

    setNewAgentModalOpen(open) {
      set({ newAgentModalOpen: open });
    },

    async setSplitSessionId(sessionId) {
      if (!sessionId || sessionId === get().activeSessionId) {
        set({ splitSessionId: null });
        return;
      }
      set({
        activeMainView: "chat",
        splitSessionId: sessionId,
        browserSplitOpen: false,
        activeCodeFilePath: null,
        terminalSplitOpen: false,
        activeMcpAppView: null,
      });
      void get().loadSessionMail(sessionId);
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
              sessionPermissionModeBySession: {
                ...state.sessionPermissionModeBySession,
                [sessionId]: transcript.permissionMode ?? null,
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

    openCodeFile(rawPath, startLine, endLine) {
      const trimmed = rawPath.trim();
      if (!trimmed) return;
      set((state) => {
        const existingIdx = state.openCodeFiles.findIndex((t) => t.path === trimmed);
        const nextTab = {
          path: trimmed,
          startLine: startLine && startLine > 0 ? startLine : undefined,
          endLine: endLine && endLine > 0 ? endLine : undefined,
        };
        let nextTabs: typeof state.openCodeFiles;
        if (existingIdx >= 0) {
          nextTabs = state.openCodeFiles.map((t, idx) => (idx === existingIdx ? nextTab : t));
        } else {
          // Keep tab bar tidy (cap at 12 open tabs, evicting oldest inactive tab).
          const base =
            state.openCodeFiles.length >= 12
              ? state.openCodeFiles.slice(state.openCodeFiles.length - 11)
              : state.openCodeFiles;
          nextTabs = [...base, nextTab];
        }
        return {
          openCodeFiles: nextTabs,
          activeCodeFilePath: trimmed,
          codeFileReloadNonce: state.codeFileReloadNonce + 1,
          browserSplitOpen: false,
          splitSessionId: null,
          terminalSplitOpen: false,
          activeMcpAppView: null,
        };
      });
    },

    selectCodeFileTab(path) {
      set((state) => {
        if (!state.openCodeFiles.some((t) => t.path === path)) {
          return state;
        }
        return {
          activeCodeFilePath: path,
          browserSplitOpen: false,
          splitSessionId: null,
          terminalSplitOpen: false,
          activeMcpAppView: null,
        };
      });
    },

    closeCodeFileTab(path) {
      set((state) => {
        const idx = state.openCodeFiles.findIndex((t) => t.path === path);
        if (idx < 0) return state;
        const nextTabs = state.openCodeFiles.filter((t) => t.path !== path);
        let nextActive = state.activeCodeFilePath;
        if (state.activeCodeFilePath === path) {
          const fallback = nextTabs[Math.min(idx, nextTabs.length - 1)] ?? null;
          nextActive = fallback ? fallback.path : null;
        }
        return {
          openCodeFiles: nextTabs,
          activeCodeFilePath: nextActive,
        };
      });
    },

    closeCodeSplit() {
      set({ activeCodeFilePath: null });
    },

    async readWorkspaceFilePreview(projectId, path) {
      return client.readWorkspaceFilePreview(projectId, path);
    },

    async saveLocalFileAs(projectId, source, suggestedName = null) {
      return client.saveLocalFileAs(projectId, source, suggestedName ?? null);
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

    async updateSessionAgentConfig(input) {
      set({ error: null });
      try {
        const updated = await client.updateSessionAgentConfig(input);
        set((state) => {
          const existing = state.sessionsByProject[updated.projectId] ?? [];
          const nextList = existing.some((s) => s.id === updated.id)
            ? existing.map((s) => (s.id === updated.id ? updated : s))
            : [updated, ...existing];
          return {
            sessionsByProject: {
              ...state.sessionsByProject,
              [updated.projectId]: nextList,
            },
            sessionsById: {
              ...state.sessionsById,
              [updated.id]: updated,
            },
          };
        });
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async sendSessionMail(input) {
      set({ error: null });
      try {
        let resolvedFromSessionId = input.fromSessionId ?? null;
        if (
          !resolvedFromSessionId &&
          !get().activeSessionId &&
          input.projectId === get().activeProjectId
        ) {
          const initialTitle = deriveInitialSessionTitle(input.body, 0);
          const created = await get().createSession(initialTitle);
          if (created) {
            resolvedFromSessionId = created.id;
          }
        }
        const payload =
          resolvedFromSessionId !== (input.fromSessionId ?? null)
            ? { ...input, fromSessionId: resolvedFromSessionId }
            : input;
        const response = await client.sendSessionMail(payload);
        const list = await client.listSessions(input.projectId).catch(() => null);
        if (list) {
          set((state) => {
            const nextByProject = {
              ...state.sessionsByProject,
              [input.projectId]: list,
            };
            return {
              sessionsByProject: nextByProject,
              sessionsById: buildSessionsById(nextByProject),
            };
          });
        }
        const refreshTargets = new Set<string>([response.mail.toSessionId]);
        if (resolvedFromSessionId) {
          refreshTargets.add(resolvedFromSessionId);
        }
        const refreshTasks: Promise<unknown>[] = Array.from(refreshTargets, (sid) =>
          get().loadSessionMail(sid),
        );
        if (resolvedFromSessionId && payload.recordInSenderTranscript) {
          refreshTasks.push(get().loadTranscript(resolvedFromSessionId));
        }
        await Promise.all(refreshTasks);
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

      if (
        event.type !== "error" &&
        !liveStreamStore.getState().streamingBySession[sessionId]?.turnActive
      ) {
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

    handleSessionUpserted(session) {
      set((state) => {
        const existing = state.sessionsByProject[session.projectId] ?? [];
        const nextList = existing.some((s) => s.id === session.id)
          ? existing.map((s) => (s.id === session.id ? session : s))
          : [session, ...existing];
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
    },

    handleSessionStateChanged(payload) {
      const { sessionId, projectId, agentState, unreadMailCount, updatedAtMs } = payload;
      const isForeground = foregroundActiveSessions.has(sessionId);
      const stateBefore = get();
      const existingSession =
        stateBefore.sessionsById[sessionId] ??
        (stateBefore.sessionsByProject[projectId] ?? []).find((s) => s.id === sessionId);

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
      }

      const nextUpdatedAtMs =
        existingSession !== undefined
          ? updatedAtMs !== undefined
            ? updatedAtMs
            : existingSession.updatedAtMs
          : updatedAtMs;
      const summaryChanged =
        existingSession !== undefined &&
        (existingSession.agentState !== agentState ||
          (existingSession.unreadMailCount ?? 0) !== unreadMailCount ||
          existingSession.updatedAtMs !== nextUpdatedAtMs);
      const needsInterruptClear =
        agentState !== "waiting-human" && Boolean(stateBefore.pendingInterruptBySession[sessionId]);

      const buildSummaryPatch = (state: AppState): Partial<AppState> => {
        const patch: Partial<AppState> = {};
        if (summaryChanged) {
          const list = state.sessionsByProject[projectId] ?? [];
          const idx = list.findIndex((s) => s.id === sessionId);
          const current = idx >= 0 ? list[idx] : undefined;
          if (current) {
            const updatedSession: SessionSummary = {
              ...current,
              agentState,
              unreadMailCount,
              ...(updatedAtMs !== undefined ? { updatedAtMs } : {}),
            };
            const nextList = list.slice();
            nextList[idx] = updatedSession;
            patch.sessionsByProject = {
              ...state.sessionsByProject,
              [projectId]: nextList,
            };
            patch.sessionsById = {
              ...state.sessionsById,
              [sessionId]: updatedSession,
            };
          }
        }
        if (needsInterruptClear && state.pendingInterruptBySession[sessionId]) {
          patch.pendingInterruptBySession = {
            ...state.pendingInterruptBySession,
            [sessionId]: null,
          };
        }
        return patch;
      };

      if (isForeground) {
        if (summaryChanged || needsInterruptClear) {
          set(buildSummaryPatch);
        }
        return;
      }

      if (agentState === "working") {
        const alreadyStreaming = Boolean(
          liveStreamStore.getState().streamingBySession[sessionId]?.turnActive,
        );
        if (!alreadyStreaming) {
          liveStreamStore.getState().startSessionStream(sessionId);
          set((state) => ({
            ...buildSummaryPatch(state),
            ...(state.subagentsBySession[sessionId]?.length
              ? {
                  subagentsBySession: {
                    ...state.subagentsBySession,
                    [sessionId]: [],
                  },
                }
              : {}),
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
        } else if (summaryChanged || needsInterruptClear) {
          set(buildSummaryPatch);
        }
        return;
      }

      if (agentState === "idle" || agentState === "error") {
        const hasBuffer = backgroundStreamBuffers.has(sessionId);
        if (hasBuffer) {
          disposeBackgroundStreamBuffer(sessionId);
        }
        const recentlyCompletedForeground =
          Date.now() - (foregroundCompletedAt.get(sessionId) ?? 0) < 2_000;
        const isVisible =
          stateBefore.activeSessionId === sessionId || stateBefore.splitSessionId === sessionId;
        const liveEntry = liveStreamStore.getState().streamingBySession[sessionId];

        if (isVisible && !recentlyCompletedForeground) {
          const isNoopVisible =
            existingSession !== undefined &&
            !summaryChanged &&
            !needsInterruptClear &&
            !hasBuffer &&
            !liveEntry?.turnActive &&
            !stateBefore.activeStreamingSessionIds[sessionId];
          if (isNoopVisible) {
            return;
          }
          if (summaryChanged || needsInterruptClear) {
            set(buildSummaryPatch);
          }
          void client
            .loadSessionTranscript(sessionId)
            .then((transcript) => {
              const prevError =
                agentState === "error"
                  ? (liveStreamStore.getState().streamingBySession[sessionId]?.errorMessage ?? null)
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
          const prevError = agentState === "error" ? (liveEntry?.errorMessage ?? null) : null;
          if (liveEntry !== undefined || prevError !== null) {
            liveStreamStore.getState().clearSessionLiveState(sessionId, {
              preserveErrorMessage: prevError,
            });
          }
          const hasTranscript = sessionId in stateBefore.transcriptsBySession;
          const inLru = stateBefore.transcriptLruOrder.includes(sessionId);
          const wasStreaming = Boolean(stateBefore.activeStreamingSessionIds[sessionId]);
          const errorChanged = prevError !== (stateBefore.streamErrorBySession[sessionId] ?? null);

          if (
            !summaryChanged &&
            !needsInterruptClear &&
            !hasTranscript &&
            !inLru &&
            !wasStreaming &&
            !errorChanged
          ) {
            return;
          }

          set((state) => {
            const patch = buildSummaryPatch(state);
            if (sessionId in state.transcriptsBySession) {
              const nextTranscripts = { ...state.transcriptsBySession };
              delete nextTranscripts[sessionId];
              patch.transcriptsBySession = nextTranscripts;
            }
            if (state.transcriptLruOrder.includes(sessionId)) {
              patch.transcriptLruOrder = state.transcriptLruOrder.filter((id) => id !== sessionId);
            }
            const nextStreaming = setFlagInRecord(
              state.activeStreamingSessionIds,
              sessionId,
              false,
            );
            if (nextStreaming !== state.activeStreamingSessionIds) {
              patch.activeStreamingSessionIds = nextStreaming;
            }
            if (prevError !== (state.streamErrorBySession[sessionId] ?? null)) {
              patch.streamErrorBySession = {
                ...state.streamErrorBySession,
                [sessionId]: prevError,
              };
            }
            return patch;
          });
        } else if (summaryChanged || needsInterruptClear) {
          set(buildSummaryPatch);
        }
        return;
      }

      if (summaryChanged || needsInterruptClear) {
        set(buildSummaryPatch);
      }
    },

    handleMailboxUpdated(payload) {
      const { projectId, toSessionId, fromSessionId, unreadMailCount } = payload;
      const stateBefore = get();
      const { activeSessionId, splitSessionId } = stateBefore;
      const affectedIds = new Set<string>([toSessionId]);
      if (fromSessionId && fromSessionId !== toSessionId) {
        affectedIds.add(fromSessionId);
      }

      const visibleIds: string[] = [];
      const staleNonVisibleIds: string[] = [];
      for (const sid of affectedIds) {
        if (activeSessionId === sid || splitSessionId === sid) {
          visibleIds.push(sid);
        } else {
          staleNonVisibleIds.push(sid);
        }
      }

      const existingTarget =
        stateBefore.sessionsById[toSessionId] ??
        stateBefore.sessionsByProject[projectId]?.find((s) => s.id === toSessionId);
      const unreadChanged =
        existingTarget !== undefined && (existingTarget.unreadMailCount ?? 0) !== unreadMailCount;
      const hasStaleCached = staleNonVisibleIds.some(
        (sid) => sid in stateBefore.transcriptsBySession,
      );

      if (unreadChanged || hasStaleCached) {
        set((state) => {
          const patch: Partial<AppState> = {};
          if (unreadChanged) {
            const existingList = state.sessionsByProject[projectId];
            if (existingList) {
              const idx = existingList.findIndex((s) => s.id === toSessionId);
              const targetSession = idx >= 0 ? existingList[idx] : undefined;
              if (targetSession) {
                const updatedSession: SessionSummary = {
                  ...targetSession,
                  unreadMailCount,
                };
                const nextList = existingList.slice();
                nextList[idx] = updatedSession;
                patch.sessionsByProject = {
                  ...state.sessionsByProject,
                  [projectId]: nextList,
                };
                patch.sessionsById = {
                  ...state.sessionsById,
                  [toSessionId]: updatedSession,
                };
              }
            } else {
              const targetById = state.sessionsById[toSessionId];
              if (targetById) {
                patch.sessionsById = {
                  ...state.sessionsById,
                  [toSessionId]: { ...targetById, unreadMailCount },
                };
              }
            }
          }

          let nextTranscripts = state.transcriptsBySession;
          let transcriptsChanged = false;
          for (const sid of staleNonVisibleIds) {
            if (sid in nextTranscripts) {
              if (!transcriptsChanged) {
                nextTranscripts = { ...nextTranscripts };
                transcriptsChanged = true;
              }
              delete nextTranscripts[sid];
            }
          }
          if (transcriptsChanged) {
            const staleSet = new Set(staleNonVisibleIds);
            patch.transcriptsBySession = nextTranscripts;
            patch.transcriptLruOrder = state.transcriptLruOrder.filter((id) => !staleSet.has(id));
          }

          return patch;
        });
      }

      for (const sid of visibleIds) {
        void get().loadSessionMail(sid);
        void get().loadTranscript(sid);
      }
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

    async loadRemoteHostStatus() {
      set({ remoteHostLoading: true });
      try {
        const status = await client.getRemoteHostStatus();
        set({ remoteHostStatus: status, remoteHostLoading: false });
        return status;
      } catch (err) {
        set({ remoteHostLoading: false });
        throw err;
      }
    },

    async setRemoteHostEnabled(enabled) {
      const status = await client.setRemoteHostEnabled(enabled);
      set({ remoteHostStatus: status });
      return status;
    },

    async updateRemoteHostConfig(input) {
      const status = await client.updateRemoteHostConfig(input);
      set({ remoteHostStatus: status });
      return status;
    },

    async startRemotePairing() {
      const challenge = await client.startRemotePairing();
      const status = await client.getRemoteHostStatus();
      set({ remoteHostStatus: status });
      return challenge;
    },

    async cancelRemotePairing() {
      await client.cancelRemotePairing();
      const status = await client.getRemoteHostStatus();
      set({ remoteHostStatus: status });
    },

    async confirmRemotePairing(requestId, deviceName = null) {
      const device = await client.confirmRemotePairing(requestId, deviceName);
      const status = await client.getRemoteHostStatus();
      set({ remoteHostStatus: status });
      return device;
    },

    async rejectRemotePairing(requestId) {
      const rejected = await client.rejectRemotePairing(requestId);
      const status = await client.getRemoteHostStatus();
      set({ remoteHostStatus: status });
      return rejected;
    },

    async renamePairedDevice(deviceId, name) {
      const updated = await client.renamePairedDevice(deviceId, name);
      const status = await client.getRemoteHostStatus();
      set({ remoteHostStatus: status });
      return updated;
    },

    async revokePairedDevice(deviceId) {
      const revoked = await client.revokePairedDevice(deviceId);
      const status = await client.getRemoteHostStatus();
      set({ remoteHostStatus: status });
      return revoked;
    },

    handleRemoteHostStatusChanged(status) {
      set({ remoteHostStatus: status });
    },

    subscribeRemoteStatusEvents(listener) {
      return client.subscribeRemoteStatusEvents(listener);
    },

    async loadSyncStatus() {
      set({ syncLoading: true });
      try {
        const status = await client.getSyncStatus();
        set({ syncStatus: status, syncLoading: false });
        return status;
      } catch (err) {
        set({ syncLoading: false });
        throw err;
      }
    },

    async probeSyncFolder(folderPath) {
      return client.probeSyncFolder(folderPath);
    },

    async configureSyncFolder(input) {
      const result = await client.configureSyncFolder(input);
      set({ syncStatus: result.status });
      if (result.report.pulledSegments > 0) {
        void get().refreshSyncedWorkspaceData();
      }
      return result;
    },

    async configureSyncS3(input) {
      const result = await client.configureSyncS3(input);
      set({ syncStatus: result.status });
      if (result.report.pulledSegments > 0) {
        void get().refreshSyncedWorkspaceData();
      }
      return result;
    },

    async configureSyncWebdav(input) {
      const result = await client.configureSyncWebdav(input);
      set({ syncStatus: result.status });
      if (result.report.pulledSegments > 0) {
        void get().refreshSyncedWorkspaceData();
      }
      return result;
    },

    async configureSyncGoogleDrive(input) {
      const result = await client.configureSyncGoogleDrive(input);
      set({ syncStatus: result.status });
      if (result.report.pulledSegments > 0) {
        void get().refreshSyncedWorkspaceData();
      }
      return result;
    },

    async cancelSyncGoogleDriveAuth() {
      return client.cancelSyncGoogleDriveAuth();
    },

    async disableSync() {
      const status = await client.disableSync();
      set({ syncStatus: status });
      return status;
    },

    async runSyncNow() {
      const report = await client.runSyncNow();
      const status = await client.getSyncStatus();
      set({ syncStatus: status });
      if (report.pulledSegments > 0) {
        void get().refreshSyncedWorkspaceData();
      }
      return report;
    },

    async getSyncRecoveryCode() {
      return client.getSyncRecoveryCode();
    },

    async startComputerPairing() {
      const invite = await client.startComputerPairing();
      set({ computerPairingInvite: invite });
      return invite;
    },

    async cancelComputerPairing() {
      await client.cancelComputerPairing();
      set({ computerPairingInvite: null });
    },

    async pairWithComputer(inviteCode) {
      const result = await client.pairWithComputer(inviteCode);
      const peers = await client.listTrustedP2pPeers().catch(() => get().trustedP2pPeers);
      set({ syncStatus: result.status, trustedP2pPeers: peers, computerPairingInvite: null });
      if (result.report.pulledSegments > 0) {
        void get().refreshSyncedWorkspaceData();
      }
      return result;
    },

    async loadTrustedP2pPeers() {
      const peers = await client.listTrustedP2pPeers();
      set({ trustedP2pPeers: peers });
      return peers;
    },

    async removeTrustedP2pPeer(nodeId) {
      const removed = await client.removeTrustedP2pPeer(nodeId);
      const [peers, status] = await Promise.all([
        client.listTrustedP2pPeers().catch(() => get().trustedP2pPeers),
        client.getSyncStatus().catch(() => get().syncStatus),
      ]);
      set({ trustedP2pPeers: peers, syncStatus: status });
      return removed;
    },

    async bindProjectLocalRoots(projectId, roots) {
      const updated = await client.bindProjectLocalRoots(projectId, roots);
      set((state) => ({
        projects: state.projects.map((p) => (p.id === updated.id ? updated : p)),
      }));
      return updated;
    },

    async refreshSyncedWorkspaceData() {
      try {
        const projects = await client.listProjects(get().includeArchived);
        const sessionEntries = await Promise.all(
          projects.map(async (project) => {
            const list = await client.listSessions(project.id).catch(() => []);
            return [project.id, list] as const;
          }),
        );
        const sessionsByProject: Record<string, SessionSummary[]> = {};
        for (const [projectId, list] of sessionEntries) {
          sessionsByProject[projectId] = list;
        }
        const pendingReviews = await client.listPendingReviews().catch(() => get().pendingReviews);
        set({ projects, sessionsByProject, pendingReviews });
        const activeSessionId = get().activeSessionId;
        if (activeSessionId && !get().activeStreamingSessionIds[activeSessionId]) {
          await get().loadTranscript(activeSessionId);
        }
      } catch {
        // Best-effort UI refresh after background sync pull.
      }
    },

    async loadExecutionEnvironments(projectId, refreshMesh = false) {
      const resolvedProjectId = projectId ?? get().activeProjectId;
      if (!resolvedProjectId) return null;
      set({ executionEnvironmentsLoading: true });
      try {
        const view = refreshMesh
          ? await client.refreshMeshCapabilities(resolvedProjectId)
          : await client.getExecutionEnvironments(resolvedProjectId);
        set((state) => ({
          executionEnvironmentsByProject: {
            ...state.executionEnvironmentsByProject,
            [resolvedProjectId]: view,
          },
          executionEnvironmentsLoading: false,
        }));
        return view;
      } catch {
        set({ executionEnvironmentsLoading: false });
        return null;
      }
    },

    async setConversationExecutionTarget(deviceId, targetName) {
      const activeSessionId = get().activeSessionId;
      const activeProjectId = get().activeProjectId;
      const envView = get().executionEnvironmentsByProject[activeProjectId];
      const normalized = deviceId && envView && deviceId === envView.selfDeviceId ? null : deviceId;

      if (!activeSessionId) {
        set({
          draftExecutionDeviceId: normalized,
          draftExecutionSshHost: null,
          pendingEnvironmentFork: null,
        });
        return null;
      }

      try {
        const outcome = await client.updateSessionExecutionTarget(activeSessionId, {
          executionDeviceId: normalized,
          executionSshHost: null,
          isolationMode: null,
        });
        if (outcome.requiresFork) {
          set({
            pendingEnvironmentFork: {
              sessionId: activeSessionId,
              targetDeviceId: normalized,
              targetName: targetName ?? "target device",
              isolationMode: null,
              reason:
                outcome.reason ??
                "Fork into a sub-thread on the target device to preserve local history and /undo.",
            },
          });
          return outcome;
        }
        upsertSessionInList(outcome.session);
        set({ pendingEnvironmentFork: null });
        return outcome;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async loadSshHosts() {
      set({ sshHostsLoading: true });
      try {
        const hosts = await client.listSshHosts();
        set({ sshHosts: hosts, sshHostsLoading: false });
        return hosts;
      } catch {
        set({ sshHostsLoading: false });
        return [];
      }
    },

    async setConversationSshHost(hostAlias) {
      const normalized = hostAlias?.trim() || null;
      const activeSessionId = get().activeSessionId;
      if (!activeSessionId) {
        set({
          draftExecutionSshHost: normalized,
          draftExecutionDeviceId: null,
          pendingEnvironmentFork: null,
        });
        return null;
      }
      try {
        const outcome = await client.updateSessionExecutionTarget(activeSessionId, {
          executionDeviceId: null,
          executionSshHost: normalized,
          isolationMode: null,
        });
        if (outcome.requiresFork) {
          set({
            pendingEnvironmentFork: {
              sessionId: activeSessionId,
              targetDeviceId: null,
              targetName: normalized ?? "SSH Host",
              isolationMode: null,
              reason:
                outcome.reason ??
                "Fork into a sub-thread to switch this active conversation to an SSH Host.",
            },
          });
          return outcome;
        }
        upsertSessionInList(outcome.session);
        set({ pendingEnvironmentFork: null });
        return outcome;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async configureSshHost(input) {
      try {
        const updated = await client.configureSshHost(input);
        await get().loadSshHosts();
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async connectSshHost(hostAlias) {
      try {
        const status = await client.connectSshHost(hostAlias);
        await get().loadSshHosts();
        return status;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async disconnectSshHost(hostAlias) {
      try {
        const ok = await client.disconnectSshHost(hostAlias);
        await get().loadSshHosts();
        return ok;
      } catch (err) {
        set({ error: formatError(err) });
        return false;
      }
    },

    async loadPreviewTunnels() {
      set({ previewTunnelsLoading: true });
      try {
        const list = await client.listPreviewTunnels();
        set({ previewTunnels: list, previewTunnelsLoading: false });
        return list;
      } catch {
        set({ previewTunnelsLoading: false });
        return [];
      }
    },

    async createPreviewTunnel(input) {
      try {
        const created = await client.createPreviewTunnel(input);
        set((state) => ({
          previewTunnels: [created, ...state.previewTunnels.filter((t) => t.id !== created.id)],
        }));
        return created;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async revokePreviewTunnel(tunnelId) {
      try {
        const ok = await client.revokePreviewTunnel(tunnelId);
        if (ok) {
          set((state) => ({
            previewTunnels: state.previewTunnels.filter((t) => t.id !== tunnelId),
          }));
        }
        return ok;
      } catch (err) {
        set({ error: formatError(err) });
        return false;
      }
    },

    async peekTerminalSnapshot(terminalId, tailLines = 120) {
      try {
        return await client.peekTerminalSnapshot(terminalId, tailLines);
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async loadWebauthnStatus() {
      try {
        const status = await client.getWebauthnStatus();
        set({ webauthnStatus: status });
        return status;
      } catch {
        return null;
      }
    },

    async transcribeRemoteAudio(audioB64, mimeType = null, filename = null) {
      return client.transcribeRemoteAudio(audioB64, mimeType, filename);
    },

    queueComposerDraftText(text) {
      const trimmed = text.trim();
      if (!trimmed) return;
      const scopeKey = draftScopeKey(get().activeProjectId, get().activeSessionId);
      draftsByScope.set(scopeKey, trimmed);
      set({
        composerDraftRequest: {
          sessionId: get().activeSessionId ?? "",
          text: trimmed,
          nonce: Date.now(),
        },
      });
    },

    async loadOsWatcherStatus() {
      try {
        const status = await client.getOsWatcherStatus();
        set({ osWatcherStatus: status });
        return status;
      } catch {
        return null;
      }
    },

    async sendWakeOnLan(macAddress, broadcastAddr = null) {
      try {
        return await client.sendWakeOnLan(macAddress, broadcastAddr);
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    setQuickOverlayOpen(open) {
      set({ quickOverlayOpen: open });
    },

    toggleQuickOverlayOpen() {
      set((state) => ({ quickOverlayOpen: !state.quickOverlayOpen }));
    },

    async setConversationIsolationMode(mode) {
      const activeSessionId = get().activeSessionId;
      if (!activeSessionId) {
        set({ draftIsolationMode: mode });
        return;
      }
      try {
        const outcome = await client.updateSessionExecutionTarget(activeSessionId, {
          executionDeviceId: undefined,
          isolationMode: mode,
        });
        if (!outcome.requiresFork) {
          upsertSessionInList(outcome.session);
        }
      } catch (err) {
        set({ error: formatError(err) });
      }
    },

    async confirmPendingEnvironmentFork() {
      const pending = get().pendingEnvironmentFork;
      if (!pending) return null;
      try {
        const forked = await client.forkSessionToEnvironment(
          pending.sessionId,
          pending.targetDeviceId,
          pending.isolationMode,
          null,
        );
        upsertSessionInList(forked);
        set({ pendingEnvironmentFork: null });
        await activateSession(forked.projectId, forked.id, "record");
        return forked;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    dismissPendingEnvironmentFork() {
      set({ pendingEnvironmentFork: null });
    },

    async switchLocalGitBranch(branch) {
      const projectId = get().activeProjectId;
      if (!projectId) return false;
      try {
        const res = await client.switchLocalGitBranch(projectId, branch);
        set((state) => {
          const existing = state.executionEnvironmentsByProject[projectId];
          if (!existing) return {};
          return {
            executionEnvironmentsByProject: {
              ...state.executionEnvironmentsByProject,
              [projectId]: {
                ...existing,
                environments: existing.environments.map((env) =>
                  env.isLocal ? { ...env, gitState: res.gitState } : env,
                ),
              },
            },
          };
        });
        return true;
      } catch (err) {
        set({ error: formatError(err) });
        return false;
      }
    },

    handleSyncStatusChanged(status) {
      set({ syncStatus: status });
    },

    subscribeSyncStatusEvents(listener) {
      return client.subscribeSyncStatusEvents(listener);
    },

    subscribeAppEvent(eventName, listener) {
      return client.subscribeAppEvent(eventName, listener);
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
      inFlightTranscripts.clear();
      inFlightMail.clear();
      clearAllDraftsInternal();
      liveStreamStore.getState().reset();
      set(createInitialAppState(client.mode));
    },
  };
};

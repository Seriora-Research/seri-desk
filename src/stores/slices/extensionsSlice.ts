import type {
  ScheduleRecord_Serialize,
  VoiceDownloadProgressEvent_Serialize,
} from "../../bindings/tauri";
import { formatError } from "../../lib/ipc";
import type { ExtensionsSlice, SliceCreator } from "./types";

export const createExtensionsSlice: SliceCreator<ExtensionsSlice> = (ctx) => {
  const {
    client,
    set,
    get,
    nextPolicySeq,
    isPolicySeqCurrent,
    nextDesktopPrefsSeq,
    isDesktopPrefsSeqCurrent,
  } = ctx;

  let voiceConfigSeq = 0;

  return {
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

    async clearBrowserProfileData() {
      set({ browserLoading: true });
      try {
        const browserStatus = await client.clearBrowserProfileData();
        set({
          browserStatus,
          browserLoading: false,
          activeBrowserUrlBySession: {},
          browserSplitOpen: false,
          browserSplitDismissedBySession: {},
        });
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
      set((state) => {
        const nextDismissed = { ...state.browserSplitDismissedBySession };
        delete nextDismissed[sessionId];
        return {
          browserStatus,
          activeBrowserUrlBySession,
          browserSplitDismissedBySession: nextDismissed,
          browserSplitOpen: state.activeSessionId === sessionId ? false : state.browserSplitOpen,
        };
      });
      return browserStatus;
    },

    handleBrowserStateChanged(event) {
      set((state) => {
        const nextUrls = { ...state.activeBrowserUrlBySession };
        const nextDismissed = { ...state.browserSplitDismissedBySession };
        let browserSplitOpen = state.browserSplitOpen;
        let splitSessionId = state.splitSessionId;
        let activeCodeFilePath = state.activeCodeFilePath;
        let terminalSplitOpen = state.terminalSplitOpen;

        if (event.active) {
          nextUrls[event.sessionId] = event.currentUrl || "about:blank";
          if (
            event.sessionId === state.activeSessionId &&
            !state.browserSplitDismissedBySession[event.sessionId]
          ) {
            browserSplitOpen = true;
            splitSessionId = null;
            activeCodeFilePath = null;
            terminalSplitOpen = false;
          }
        } else {
          delete nextUrls[event.sessionId];
          delete nextDismissed[event.sessionId];
          if (event.sessionId === state.activeSessionId) {
            browserSplitOpen = false;
          }
        }

        return {
          activeBrowserUrlBySession: nextUrls,
          browserSplitDismissedBySession: nextDismissed,
          browserSplitOpen,
          splitSessionId,
          activeCodeFilePath,
          terminalSplitOpen,
        };
      });
    },

    openBrowserSplit() {
      set((state) => {
        const sid = state.activeSessionId;
        if (!sid || !(sid in state.activeBrowserUrlBySession)) {
          return state;
        }
        const nextDismissed = { ...state.browserSplitDismissedBySession };
        delete nextDismissed[sid];
        return {
          browserSplitOpen: true,
          splitSessionId: null,
          activeCodeFilePath: null,
          terminalSplitOpen: false,
          activeMcpAppView: null,
          browserSplitDismissedBySession: nextDismissed,
        };
      });
    },

    closeBrowserSplit() {
      set((state) => {
        const sid = state.activeSessionId;
        const nextDismissed = sid
          ? { ...state.browserSplitDismissedBySession, [sid]: true }
          : state.browserSplitDismissedBySession;
        return {
          browserSplitOpen: false,
          browserSplitDismissedBySession: nextDismissed,
        };
      });
    },

    toggleBrowserSplit() {
      const state = get();
      const sid = state.activeSessionId;
      if (!sid || !(sid in state.activeBrowserUrlBySession)) {
        set({ browserSplitOpen: false });
        return;
      }
      if (state.browserSplitOpen) {
        get().closeBrowserSplit();
      } else {
        get().openBrowserSplit();
      }
    },

    async startBrowserScreencast(sessionId, maxWidth = 1280, maxHeight = 800) {
      return client.startBrowserScreencast(sessionId, maxWidth, maxHeight);
    },

    async stopBrowserScreencast(sessionId) {
      await client.stopBrowserScreencast(sessionId);
    },

    async browserNavigateUrl(sessionId, url) {
      const viewport = await client.browserNavigateUrl(sessionId, url);
      set((state) => ({
        activeBrowserUrlBySession: {
          ...state.activeBrowserUrlBySession,
          [sessionId]: viewport.url || url,
        },
      }));
      return viewport;
    },

    async browserNavigateHistory(sessionId, direction) {
      const viewport = await client.browserNavigateHistory(sessionId, direction);
      set((state) => ({
        activeBrowserUrlBySession: {
          ...state.activeBrowserUrlBySession,
          [sessionId]: viewport.url || state.activeBrowserUrlBySession[sessionId] || "about:blank",
        },
      }));
      return viewport;
    },

    async browserDispatchInput(sessionId, event) {
      await client.browserDispatchInput(sessionId, event);
    },

    async browserResizeViewport(sessionId, width, height) {
      return client.browserResizeViewport(sessionId, width, height);
    },

    async loadVoiceConfig() {
      const seq = ++voiceConfigSeq;
      set({ voiceConfigLoading: true });
      try {
        const voiceConfig = await client.getVoiceConfig();
        if (seq === voiceConfigSeq) {
          set({ voiceConfig, voiceConfigLoading: false });
        } else {
          set({ voiceConfigLoading: false });
        }
        return get().voiceConfig ?? voiceConfig;
      } catch (err) {
        set({ voiceConfigLoading: false });
        throw err;
      }
    },

    async saveVoiceConfig(input) {
      const seq = ++voiceConfigSeq;
      set({ voiceConfigLoading: true });
      try {
        const voiceConfig = await client.saveVoiceConfig(input);
        if (seq === voiceConfigSeq) {
          set({ voiceConfig, voiceConfigLoading: false });
        } else {
          set({ voiceConfigLoading: false });
        }
        return voiceConfig;
      } catch (err) {
        set({ voiceConfigLoading: false });
        throw err;
      }
    },

    async loadAudioInputDevices() {
      set({ audioDevicesLoading: true });
      try {
        const audioInputDevices = await client.listAudioInputDevices();
        set({ audioInputDevices, audioDevicesLoading: false });
        return audioInputDevices;
      } catch (err) {
        set({ audioDevicesLoading: false });
        throw err;
      }
    },

    async getVoiceSessionState() {
      return client.getVoiceSessionState();
    },

    async startVoiceRecording() {
      return client.startVoiceRecording();
    },

    async stopVoiceRecording() {
      const result = await client.stopVoiceRecording();
      const seq = ++voiceConfigSeq;
      void client
        .getVoiceConfig()
        .then((voiceConfig) => {
          if (seq === voiceConfigSeq) {
            set({ voiceConfig });
          }
        })
        .catch(() => {});
      return result;
    },

    async cancelVoiceRecording() {
      return client.cancelVoiceRecording();
    },

    async downloadVoiceModel(model) {
      voiceConfigSeq += 1;
      set((state) => ({
        voiceDownloadProgress: {
          stage: "downloading",
          model,
          downloadedBytes: 0,
          totalBytes:
            state.voiceConfig?.localModels.find((m) => m.id === model)?.totalSizeBytes ?? null,
          percent: 0,
        },
        voiceConfig: state.voiceConfig
          ? {
              ...state.voiceConfig,
              localModels: state.voiceConfig.localModels.map((m) =>
                m.id === model ? { ...m, downloading: true } : m,
              ),
            }
          : state.voiceConfig,
      }));
      try {
        const voiceConfig = await client.downloadVoiceModel(model);
        voiceConfigSeq += 1;
        set((state) => ({
          voiceConfig,
          voiceDownloadProgress:
            state.voiceDownloadProgress?.model === model ? null : state.voiceDownloadProgress,
        }));
        return voiceConfig;
      } catch (err) {
        set((state) => ({
          voiceConfig: state.voiceConfig
            ? {
                ...state.voiceConfig,
                localModels: state.voiceConfig.localModels.map((m) =>
                  m.id === model ? { ...m, downloading: false } : m,
                ),
              }
            : state.voiceConfig,
          voiceDownloadProgress:
            state.voiceDownloadProgress?.model === model &&
            state.voiceDownloadProgress.stage !== "error"
              ? null
              : state.voiceDownloadProgress,
        }));
        throw err;
      }
    },

    async cancelVoiceDownload(model = null) {
      const cancelled = await client.cancelVoiceDownload(model);
      if (cancelled) {
        voiceConfigSeq += 1;
        set((state) => ({
          voiceDownloadProgress:
            model === null || state.voiceDownloadProgress?.model === model
              ? null
              : state.voiceDownloadProgress,
          voiceConfig: state.voiceConfig
            ? {
                ...state.voiceConfig,
                localModels: state.voiceConfig.localModels.map((m) =>
                  model === null || m.id === model ? { ...m, downloading: false } : m,
                ),
              }
            : state.voiceConfig,
        }));
      }
      return cancelled;
    },

    async deleteVoiceModel(model) {
      const seq = ++voiceConfigSeq;
      const voiceConfig = await client.deleteVoiceModel(model);
      if (seq === voiceConfigSeq) {
        set({ voiceConfig });
      }
      return voiceConfig;
    },

    async unloadVoiceModel() {
      const unloaded = await client.unloadVoiceModel();
      if (unloaded) {
        voiceConfigSeq += 1;
        set((state) => ({
          voiceConfig: state.voiceConfig
            ? {
                ...state.voiceConfig,
                localModels: state.voiceConfig.localModels.map((m) => ({
                  ...m,
                  loaded: false,
                })),
              }
            : state.voiceConfig,
        }));
      }
      return unloaded;
    },

    handleVoiceDownloadProgress(event) {
      const normalized: VoiceDownloadProgressEvent_Serialize =
        event.stage === "downloading"
          ? {
              stage: "downloading",
              model: event.model,
              downloadedBytes: event.downloadedBytes,
              totalBytes: event.totalBytes ?? null,
              percent: event.percent ?? null,
            }
          : event;

      set((state) => {
        const nextConfig = state.voiceConfig
          ? {
              ...state.voiceConfig,
              localModels: state.voiceConfig.localModels.map((m) => {
                if (m.id !== normalized.model) return m;
                if (normalized.stage === "downloading" || normalized.stage === "verifying") {
                  return { ...m, downloading: true };
                }
                if (normalized.stage === "ready") {
                  return {
                    ...m,
                    downloading: false,
                    installed: true,
                    diskSizeBytes: m.totalSizeBytes,
                  };
                }
                return { ...m, downloading: false };
              }),
            }
          : state.voiceConfig;

        return {
          voiceConfig: nextConfig,
          voiceDownloadProgress:
            normalized.stage === "ready" || normalized.stage === "cancelled"
              ? state.voiceDownloadProgress?.model === normalized.model
                ? null
                : state.voiceDownloadProgress
              : normalized,
        };
      });
    },

    subscribeVoiceSessionEvents(listener) {
      return client.subscribeVoiceSessionEvents(listener);
    },

    subscribeVoiceDownloadProgress(listener) {
      return client.subscribeVoiceDownloadProgress(listener);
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

    async setConversationPermissionMode(mode) {
      const state = get();
      const settingsMode = (
        state.projectPermissionPolicyByProject[state.activeProjectId] ??
        state.globalPermissionPolicy
      ).mode;
      const sessionId = state.activeSessionId;
      const activeSession = sessionId ? (state.sessionsById[sessionId] ?? null) : null;
      const bridgeParentId =
        activeSession?.integrationThread?.kind === "bridge"
          ? (activeSession.parentSessionId ?? null)
          : null;
      const inheritedMode =
        (bridgeParentId ? state.sessionPermissionModeBySession[bridgeParentId] : null) ??
        settingsMode;
      const override = mode === null || (!bridgeParentId && mode === inheritedMode) ? null : mode;

      if (!sessionId) {
        set({ draftPermissionMode: override });
        return override ?? settingsMode;
      }

      const previous = state.sessionPermissionModeBySession[sessionId] ?? null;
      set((curr) => ({
        error: null,
        sessionPermissionModeBySession: {
          ...curr.sessionPermissionModeBySession,
          [sessionId]: override,
        },
      }));
      try {
        const saved = await client.setSessionPermissionMode(sessionId, override);
        const childBridgeIds = Object.values(get().sessionsById)
          .filter((s) => s.parentSessionId === sessionId && s.integrationThread?.kind === "bridge")
          .map((s) => s.id);
        const childUpdates = await Promise.all(
          childBridgeIds.map(async (childId) => {
            try {
              const childMode = await client.getSessionPermissionMode(childId);
              return [childId, childMode] as const;
            } catch {
              return null;
            }
          }),
        );
        set((curr) => {
          const nextMap = {
            ...curr.sessionPermissionModeBySession,
            [sessionId]: saved,
          };
          for (const entry of childUpdates) {
            if (entry) {
              nextMap[entry[0]] = entry[1];
            }
          }
          return {
            sessionPermissionModeBySession: nextMap,
          };
        });
        return saved ?? settingsMode;
      } catch (err) {
        set((curr) => ({
          error: formatError(err),
          sessionPermissionModeBySession: {
            ...curr.sessionPermissionModeBySession,
            [sessionId]: previous,
          },
        }));
        return null;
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
        const [memoryContents, archivistConfig, memoryAutoWrites, activeSkills] = await Promise.all(
          [
            client.getMemoryContents(pid),
            client.getArchivistConfig(),
            client.listMemoryAutoWrites(),
            pid ? client.listActiveSkills(pid) : Promise.resolve([]),
          ],
        );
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

    async openMcpAppLink(url) {
      return client.openMcpAppLink(url);
    },

    openMcpAppSplit(view) {
      set({
        activeMainView: "chat",
        activeMcpAppView: view,
        browserSplitOpen: false,
        activeCodeFilePath: null,
        terminalSplitOpen: false,
        splitSessionId: null,
      });
    },

    closeMcpAppSplit() {
      set({ activeMcpAppView: null });
    },

    async callMcpAppTool(viewId, toolName, argumentsJson) {
      return client.callMcpAppTool(viewId, toolName, argumentsJson);
    },

    async updateMcpAppModelContext(viewId, contentText) {
      await client.updateMcpAppModelContext(viewId, contentText);
    },

    async sanitizeMcpAppMessage(viewId, text) {
      return client.sanitizeMcpAppMessage(viewId, text);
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

    async loadSchedules(projectId) {
      const pid = projectId !== undefined ? projectId : null;
      set({ schedulesLoading: true });
      try {
        const schedules = await client.listSchedules(pid);
        set((state) => {
          const nextSelected =
            state.selectedAutomationId && schedules.some((s) => s.id === state.selectedAutomationId)
              ? state.selectedAutomationId
              : (schedules[0]?.id ?? null);
          return {
            schedules,
            schedulesLoading: false,
            selectedAutomationId: nextSelected,
          };
        });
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
        selectedAutomationId: created.id,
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
          const nextSchedules = state.schedules.filter((s) => s.id !== id);
          const nextSelected =
            state.selectedAutomationId === id
              ? (nextSchedules[0]?.id ?? null)
              : state.selectedAutomationId;
          return {
            schedules: nextSchedules,
            scheduleRunsById: restRuns,
            selectedAutomationId: nextSelected,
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
        const runTs = run.finishedAtMs ?? run.startedAtMs;
        return {
          scheduleRunsById: {
            ...state.scheduleRunsById,
            [id]: [run, ...prev.filter((r) => r.id !== run.id)],
          },
          seenAutomationRunAtById: {
            ...state.seenAutomationRunAtById,
            [id]: runTs,
          },
        };
      });
      await get().loadSchedules(null);
      return run;
    },

    async runSchedulePreview(id) {
      set({ error: null });
      const res = await client.runSchedulePreview(id);
      return {
        scheduleId: res.scheduleId,
        status: res.status,
        summary: res.summary,
        error: res.error ?? null,
        wasQuiet: res.wasQuiet,
        wouldDeliverTo: res.wouldDeliverTo,
        sessionId: res.sessionId ?? null,
      };
    },

    async cancelScheduleRun(scheduleId) {
      set({ error: null });
      const cancelled = await client.cancelScheduleRun(scheduleId);
      if (cancelled) {
        void get().loadSchedules(null);
      }
      return cancelled;
    },

    async promoteAutomationSession(sessionId) {
      set({ error: null });
      try {
        const promoted = await client.promoteAutomationSession(sessionId);
        const sessions = await client.listSessions(promoted.projectId).catch(() => null);
        set((state) => ({
          activeMainView: "chat",
          activeProjectId: promoted.projectId,
          sessionsByProject: sessions
            ? { ...state.sessionsByProject, [promoted.projectId]: sessions }
            : {
                ...state.sessionsByProject,
                [promoted.projectId]: [
                  promoted,
                  ...(state.sessionsByProject[promoted.projectId] ?? []).filter(
                    (s) => s.id !== promoted.id,
                  ),
                ],
              },
        }));
        await get().selectSession(promoted.id, promoted.projectId);
        return promoted;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async loadAutomationCapabilities(projectId) {
      const pid = projectId !== undefined ? projectId : get().activeProjectId;
      set({ automationCapabilitiesLoading: true });
      try {
        const automationCapabilities = await client.listAutomationCapabilities(pid);
        set({ automationCapabilities, automationCapabilitiesLoading: false });
        return automationCapabilities;
      } catch (err) {
        set({ automationCapabilitiesLoading: false, error: formatError(err) });
        return get().automationCapabilities;
      }
    },

    async draftAutomationFromPrompt(naturalLanguage, activeProjectId) {
      set({ error: null });
      const pid = activeProjectId !== undefined ? activeProjectId : get().activeProjectId;
      return client.draftAutomationFromPrompt(naturalLanguage, pid);
    },

    setActiveMainView(view) {
      set({ activeMainView: view });
    },

    openAutomationsHub(scheduleId) {
      set((state) => {
        const targetId =
          scheduleId !== undefined
            ? scheduleId
            : (state.selectedAutomationId ?? state.schedules[0]?.id ?? null);
        const targetSchedule = targetId
          ? state.schedules.find((s) => s.id === targetId)
          : undefined;
        const nextSeen =
          targetSchedule?.lastRunAtMs != null
            ? {
                ...state.seenAutomationRunAtById,
                [targetSchedule.id]: targetSchedule.lastRunAtMs,
              }
            : state.seenAutomationRunAtById;
        return {
          activeMainView: "automations",
          settingsOpen: false,
          selectedAutomationId: targetId,
          seenAutomationRunAtById: nextSeen,
        };
      });
      void get().loadSchedules(null);
      void get().loadAutomationCapabilities(get().activeProjectId);
      void get()
        .loadDesktopPreferences()
        .catch(() => {});
    },

    selectAutomation(scheduleId) {
      set((state) => {
        const target = scheduleId ? state.schedules.find((s) => s.id === scheduleId) : undefined;
        const nextSeen =
          target?.lastRunAtMs != null
            ? { ...state.seenAutomationRunAtById, [target.id]: target.lastRunAtMs }
            : state.seenAutomationRunAtById;
        return {
          selectedAutomationId: scheduleId,
          seenAutomationRunAtById: nextSeen,
        };
      });
      if (scheduleId) {
        void get().loadScheduleRuns(scheduleId, 30);
      }
    },

    openCreateAutomationModal(options) {
      set({
        automationsCreateModalOpen: true,
        automationsCreateModalInitialPrompt: options?.initialPrompt ?? "",
        automationsEditingId: options?.editScheduleId ?? null,
      });
      void get().loadAutomationCapabilities(get().activeProjectId);
      void get().loadReflexes(get().activeProjectId);
    },

    closeCreateAutomationModal() {
      set({
        automationsCreateModalOpen: false,
        automationsCreateModalInitialPrompt: "",
        automationsEditingId: null,
      });
    },

    handleScheduleUpdated(payload) {
      if ("deleted" in payload && payload.deleted) {
        set((state) => {
          const nextSchedules = state.schedules.filter((s) => s.id !== payload.id);
          const { [payload.id]: _removed, ...restRuns } = state.scheduleRunsById;
          return {
            schedules: nextSchedules,
            scheduleRunsById: restRuns,
            selectedAutomationId:
              state.selectedAutomationId === payload.id
                ? (nextSchedules[0]?.id ?? null)
                : state.selectedAutomationId,
          };
        });
        return;
      }
      const schedule = payload as ScheduleRecord_Serialize;
      set((state) => {
        const exists = state.schedules.some((s) => s.id === schedule.id);
        const nextSchedules = exists
          ? state.schedules.map((s) => (s.id === schedule.id ? schedule : s))
          : [schedule, ...state.schedules];
        const viewingThis =
          state.activeMainView === "automations" && state.selectedAutomationId === schedule.id;
        const nextSeen =
          viewingThis && schedule.lastRunAtMs != null
            ? { ...state.seenAutomationRunAtById, [schedule.id]: schedule.lastRunAtMs }
            : state.seenAutomationRunAtById;
        return {
          schedules: nextSchedules,
          selectedAutomationId: state.selectedAutomationId ?? schedule.id,
          seenAutomationRunAtById: nextSeen,
        };
      });
    },

    handleScheduleRunUpdated(payload) {
      const { scheduleId, run } = payload;
      set((state) => {
        const prev = state.scheduleRunsById[scheduleId] ?? [];
        const viewingThis =
          state.activeMainView === "automations" && state.selectedAutomationId === scheduleId;
        const runTs = run.finishedAtMs ?? run.startedAtMs;
        const nextSeen = viewingThis
          ? { ...state.seenAutomationRunAtById, [scheduleId]: runTs }
          : state.seenAutomationRunAtById;
        return {
          scheduleRunsById: {
            ...state.scheduleRunsById,
            [scheduleId]: [run, ...prev.filter((r) => r.id !== run.id)],
          },
          seenAutomationRunAtById: nextSeen,
        };
      });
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
      const seq = nextDesktopPrefsSeq();
      const desktopPreferences = await client.getDesktopPreferences();
      if (isDesktopPrefsSeqCurrent(seq)) {
        set({ desktopPreferences });
      }
      return desktopPreferences;
    },

    async updateDesktopPreferences(preferences) {
      const seq = nextDesktopPrefsSeq();
      set({
        error: null,
        desktopPreferences: {
          notificationsEnabled: preferences.notificationsEnabled,
          trayEnabled: preferences.trayEnabled ?? get().desktopPreferences?.trayEnabled ?? true,
          autostartEnabled:
            preferences.autostartEnabled ?? get().desktopPreferences?.autostartEnabled ?? true,
          quickLauncherShortcut: preferences.quickLauncherShortcut ?? null,
          autoUpdateOnStartup:
            preferences.autoUpdateOnStartup ??
            get().desktopPreferences?.autoUpdateOnStartup ??
            true,
          autoResumeInterruptedTasks:
            preferences.autoResumeInterruptedTasks ??
            get().desktopPreferences?.autoResumeInterruptedTasks ??
            true,
        },
      });
      const updated = await client.updateDesktopPreferences(preferences);
      if (isDesktopPrefsSeqCurrent(seq)) {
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
          const installedVersion = result.version ?? get().updateCheckResult?.latestVersion ?? null;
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

    async loadRecoveryState() {
      try {
        const snapshot = await client.getRecoveryState();
        set({
          recoveryTasks: snapshot.tasks,
          wakeLockActive: snapshot.wakeLockActive,
        });
        return snapshot;
      } catch {
        return null;
      }
    },

    async resumeRecoveryTask(taskId) {
      try {
        const snapshot = await client.resumeRecoveryTask(taskId);
        set({
          recoveryTasks: snapshot.tasks,
          wakeLockActive: snapshot.wakeLockActive,
        });
        return snapshot;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async dismissRecoveryTask(taskId) {
      try {
        const snapshot = await client.dismissRecoveryTask(taskId);
        set({
          recoveryTasks: snapshot.tasks,
          wakeLockActive: snapshot.wakeLockActive,
        });
        return snapshot;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    handleRecoveryUpdated(snapshot) {
      set({
        recoveryTasks: snapshot.tasks,
        wakeLockActive: snapshot.wakeLockActive,
      });
    },

    handleWakeLockChanged(payload) {
      set({ wakeLockActive: payload.active });
    },

    async loadBackgroundProcesses() {
      try {
        const backgroundProcesses = await client.listBackgroundProcesses();
        set({ backgroundProcesses });
        return backgroundProcesses;
      } catch {
        return [];
      }
    },

    async getBackgroundProcessLogs(processId, tailLines) {
      try {
        return await client.getBackgroundProcessLogs(processId, tailLines ?? null);
      } catch {
        return null;
      }
    },

    async stopBackgroundProcess(processId) {
      const backgroundProcesses = await client.stopBackgroundProcess(processId);
      set({ backgroundProcesses });
      return backgroundProcesses;
    },

    async dismissBackgroundProcess(processId) {
      const backgroundProcesses = await client.dismissBackgroundProcess(processId);
      set({ backgroundProcesses });
      return backgroundProcesses;
    },

    handleBackgroundProcessesUpdated(backgroundProcesses) {
      set({ backgroundProcesses });
    },
  };
};

import { createContext, useContext } from "react";
import { create, type StoreApi, type UseBoundStore, useStore } from "zustand";
import type {
  AppInfo,
  CodexOAuthConfig,
  CreateLocalEndpointInput,
  CreateProjectInput,
  DeviceFlowChallenge,
  GrokOAuthConfig,
  KeyValidationResult_Serialize,
  LocalEndpointDiscovery_Serialize,
  LocalEndpointRecord,
  LocalModelOverrideRecord_Serialize,
  MessageSearchHit,
  Project,
  ProviderStatusView_Serialize,
  SessionSummary,
  SubscriptionStatus_Serialize,
  SubscriptionsOverview_Serialize,
  UpdateLocalEndpointInput_Deserialize,
  UpdateProjectInput_Deserialize,
  UpsertLocalModelOverrideInput_Deserialize,
} from "../bindings/tauri";
import {
  createDesktopClient,
  type DesktopClient,
  formatError,
  GENERAL_PROJECT_ID,
  type RuntimeMode,
} from "../lib/ipc";

export type SettingsSection =
  | "providers"
  | "subscriptions"
  | "local"
  | "permissions"
  | "projects"
  | "review"
  | "plugins"
  | "diagnostics";

export interface AppState {
  runtime: RuntimeMode;
  appInfo: AppInfo | null;
  projects: Project[];
  activeProjectId: string;
  includeArchived: boolean;
  sessionsByProject: Record<string, SessionSummary[]>;
  activeSessionId: string | null;
  searchQuery: string;
  searchAllProjects: boolean;
  searchHits: MessageSearchHit[];
  isSearching: boolean;
  sidebarOpen: boolean;
  settingsOpen: boolean;
  activeSettingsSection: SettingsSection;
  newProjectModalOpen: boolean;
  loading: boolean;
  error: string | null;
  providerStatuses: ProviderStatusView_Serialize[];
  providersLoading: boolean;
  subscriptionsOverview: SubscriptionsOverview_Serialize | null;
  subscriptionsLoading: boolean;
  localDiscoveries: LocalEndpointDiscovery_Serialize[];
  localLoading: boolean;
}

export interface AppActions {
  bootstrap: () => Promise<void>;
  selectProject: (projectId: string) => Promise<void>;
  createProject: (input: CreateProjectInput) => Promise<Project | null>;
  updateProject: (id: string, input: UpdateProjectInput_Deserialize) => Promise<Project | null>;
  deleteProject: (id: string) => Promise<boolean>;
  setIncludeArchived: (include: boolean) => Promise<void>;
  selectSession: (sessionId: string | null, projectId?: string) => Promise<void>;
  createSession: (title?: string | null) => Promise<SessionSummary | null>;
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
}

export type AppStore = AppState & AppActions;
export type AppStoreHook = UseBoundStore<StoreApi<AppStore>>;

function resolveFallbackProjectId(projects: readonly Project[], preferredId: string): string {
  if (projects.some((project) => project.id === preferredId)) {
    return preferredId;
  }
  if (projects.some((project) => project.id === GENERAL_PROJECT_ID)) {
    return GENERAL_PROJECT_ID;
  }
  return projects[0]?.id ?? GENERAL_PROJECT_ID;
}

export function createAppStore(client: DesktopClient): AppStoreHook {
  let searchSeq = 0;

  return create<AppStore>()((set, get) => {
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

    const loadSessionsForProject = async (
      projectId: string,
      preferredSessionId?: string | null,
    ) => {
      const sessions = await client.listSessions(projectId);
      set((state) => {
        const nextSessionId =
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
          activeSessionId: nextSessionId,
        };
      });
    };

    const syncSubscriptionsAndProviders = async () => {
      const [overview, providerStatuses] = await Promise.all([
        client.listSubscriptionsOverview(),
        client.listProviderStatuses(),
      ]);
      set({ subscriptionsOverview: overview, providerStatuses });
    };

    return {
      runtime: client.mode,
      appInfo: null,
      projects: [],
      activeProjectId: GENERAL_PROJECT_ID,
      includeArchived: false,
      sessionsByProject: {},
      activeSessionId: null,
      searchQuery: "",
      searchAllProjects: false,
      searchHits: [],
      isSearching: false,
      sidebarOpen: true,
      settingsOpen: false,
      activeSettingsSection: "projects",
      newProjectModalOpen: false,
      loading: false,
      error: null,
      providerStatuses: [],
      providersLoading: false,
      subscriptionsOverview: null,
      subscriptionsLoading: false,
      localDiscoveries: [],
      localLoading: false,

      async bootstrap() {
        set({ loading: true, error: null });
        try {
          const [appInfo, projects] = await Promise.all([
            client.appInfo(),
            client.listProjects(get().includeArchived),
          ]);
          const activeProjectId = resolveFallbackProjectId(projects, get().activeProjectId);
          const sessions = await client.listSessions(activeProjectId);
          set((state) => ({
            appInfo,
            projects,
            activeProjectId,
            sessionsByProject: {
              ...state.sessionsByProject,
              [activeProjectId]: sessions,
            },
            activeSessionId: sessions.some((session) => session.id === state.activeSessionId)
              ? state.activeSessionId
              : (sessions[0]?.id ?? null),
            loading: false,
          }));
        } catch (err) {
          set({ loading: false, error: formatError(err) });
        }
      },

      async selectProject(projectId) {
        set({ activeProjectId: projectId, error: null });
        try {
          await loadSessionsForProject(projectId);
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

          set((state) => {
            const { [id]: _removed, ...remainingSessions } = state.sessionsByProject;
            return {
              projects,
              activeProjectId: nextActiveId,
              sessionsByProject: remainingSessions,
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
        if (targetProjectId !== get().activeProjectId) {
          set({ activeProjectId: targetProjectId, activeSessionId: sessionId, error: null });
          try {
            await loadSessionsForProject(targetProjectId, sessionId);
          } catch (err) {
            set({ error: formatError(err) });
          }
          return;
        }
        set({ activeSessionId: sessionId });
      },

      async createSession(title) {
        const projectId = get().activeProjectId;
        set({ error: null });
        try {
          const created = await client.createSession({ projectId, title: title ?? null });
          set((state) => {
            const existing = state.sessionsByProject[projectId] ?? [];
            return {
              sessionsByProject: {
                ...state.sessionsByProject,
                [projectId]: [created, ...existing],
              },
              activeSessionId: created.id,
            };
          });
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
          set((state) => {
            const updatedByProject: Record<string, SessionSummary[]> = {};
            for (const [projectId, list] of Object.entries(state.sessionsByProject)) {
              updatedByProject[projectId] = list.filter((session) => session.id !== id);
            }
            const activeList = updatedByProject[state.activeProjectId] ?? [];
            const nextActiveSessionId =
              state.activeSessionId === id ? (activeList[0]?.id ?? null) : state.activeSessionId;

            return {
              sessionsByProject: updatedByProject,
              activeSessionId: nextActiveSessionId,
              searchHits: state.searchHits.filter((hit) => hit.sessionId !== id),
            };
          });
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
        set({ providersLoading: true });
        try {
          const providerStatuses = await client.listProviderStatuses();
          set({ providerStatuses, providersLoading: false });
        } catch (err) {
          set({ providersLoading: false });
          throw err;
        }
      },

      async saveProviderApiKey(providerId, apiKey, skipValidation) {
        const result = await client.saveProviderApiKey(providerId, apiKey, skipValidation);
        if (result.ok) {
          const providerStatuses = await client.listProviderStatuses();
          set({ providerStatuses });
        }
        return result;
      },

      async deleteProviderApiKey(providerId) {
        await client.deleteProviderApiKey(providerId);
        const providerStatuses = await client.listProviderStatuses();
        set({ providerStatuses });
      },

      async refreshSubscriptionsOverview() {
        set({ subscriptionsLoading: true });
        try {
          const subscriptionsOverview = await client.listSubscriptionsOverview();
          set({ subscriptionsOverview, subscriptionsLoading: false });
        } catch (err) {
          set({ subscriptionsLoading: false });
          throw err;
        }
      },

      async updateGrokOauthConfig(config) {
        const updated = await client.updateGrokOauthConfig(config);
        set((state) => ({
          subscriptionsOverview: state.subscriptionsOverview
            ? { ...state.subscriptionsOverview, grokConfig: updated }
            : state.subscriptionsOverview,
        }));
        return updated;
      },

      async updateCodexOauthConfig(config) {
        const updated = await client.updateCodexOauthConfig(config);
        set((state) => ({
          subscriptionsOverview: state.subscriptionsOverview
            ? { ...state.subscriptionsOverview, codexConfig: updated }
            : state.subscriptionsOverview,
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

      async discoverLocalEndpoints() {
        set({ localLoading: true });
        try {
          const localDiscoveries = await client.discoverLocalEndpoints();
          set({ localDiscoveries, localLoading: false });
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
        return created;
      },

      async updateLocalEndpoint(id, input) {
        const updated = await client.updateLocalEndpoint(id, input);
        const localDiscoveries = await client.discoverLocalEndpoints();
        set({ localDiscoveries });
        return updated;
      },

      async deleteLocalEndpoint(id) {
        await client.deleteLocalEndpoint(id);
        const localDiscoveries = await client.discoverLocalEndpoints();
        set({ localDiscoveries });
      },

      async upsertLocalModelOverride(input) {
        const saved = await client.upsertLocalModelOverride(input);
        const localDiscoveries = await client.discoverLocalEndpoints();
        set({ localDiscoveries });
        return saved;
      },

      async deleteLocalModelOverride(endpointId, modelId) {
        await client.deleteLocalModelOverride(endpointId, modelId);
        const localDiscoveries = await client.discoverLocalEndpoints();
        set({ localDiscoveries });
      },
    };
  });
}

export const useAppStore = createAppStore(createDesktopClient());

export const AppStoreContext = createContext<AppStoreHook>(useAppStore);

export function useAppSelector<T>(selector: (state: AppStore) => T): T {
  const store = useContext(AppStoreContext);
  return useStore(store, selector);
}

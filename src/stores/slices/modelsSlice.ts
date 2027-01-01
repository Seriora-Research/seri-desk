import type {
  CatalogModel_Serialize,
  ReasoningEffort,
  UpdateSessionRouteResult_Serialize,
} from "../../bindings/tauri";
import {
  clampContextWindow,
  clampReasoningEffort,
  clampSpeedMode,
  type ModelExecutionPrefs,
  modelKey,
  resolveModelExecutionState,
  type SelectedModel,
} from "../../features/chat/chatModels";
import { formatError } from "../../lib/ipc";
import type { ModelsSlice, SliceCreator } from "./types";

export const createModelsSlice: SliceCreator<ModelsSlice> = (ctx) => {
  const {
    client,
    set,
    get,
    reconcileSelectedModel,
    reconcileCachedSessionModel,
    upsertSessionInList,
    syncCatalogAndSelection,
    syncSubscriptionsAndProviders,
  } = ctx;

  const applySessionRouteResult = (result: UpdateSessionRouteResult_Serialize) => {
    const allUpdated = [result.session, ...result.cascadedChildren];
    for (const updated of allUpdated) {
      upsertSessionInList(updated);
    }
    set((state) => {
      let nextTranscripts = state.transcriptsBySession;
      let changed = false;
      for (const updated of allUpdated) {
        const cached = nextTranscripts[updated.id];
        if (cached) {
          if (!changed) {
            nextTranscripts = { ...nextTranscripts };
            changed = true;
          }
          nextTranscripts[updated.id] = { ...cached, session: updated };
        }
      }
      return changed ? { transcriptsBySession: nextTranscripts } : {};
    });
  };

  const persistActiveSessionRoute = (
    model: SelectedModel | null,
    effort: ReasoningEffort | null,
  ) => {
    const sessionId = get().activeSessionId;
    if (!sessionId || !model) {
      return;
    }
    if (!get().sessionsById[sessionId]) {
      return;
    }
    void client
      .updateSessionRoute({
        sessionId,
        providerId: model.providerId,
        modelId: model.modelId,
        credentialKind: model.credentialKind,
        credentialId: model.credentialId ?? null,
        reasoningEffort: effort ?? null,
        inheritFromParent: false,
      })
      .then((result) => {
        applySessionRouteResult(result);
      })
      .catch(() => {
        // Ignore stale session updates if the session was deleted concurrently.
      });
  };

  return {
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

    async refreshExternalRuntimes() {
      set({ externalRuntimesLoading: true });
      try {
        const externalRuntimes = await client.listExternalRuntimes();
        set({ externalRuntimes, externalRuntimesLoading: false });
        reconcileSelectedModel();
        return externalRuntimes;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async refreshExternalRuntimeModels(runtimeId, accountId = null) {
      set({ externalRuntimesLoading: true });
      try {
        const models = await client.refreshExternalRuntimeModels(runtimeId, accountId ?? null);
        const externalRuntimes = await client.listExternalRuntimes();
        set({ externalRuntimes, externalRuntimesLoading: false });
        await syncCatalogAndSelection(false);
        return models;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async startExternalRuntimeLogin(runtimeId, accountId = null, forceReauth = null) {
      set({ externalRuntimesLoading: true });
      try {
        const outcome = await client.startExternalRuntimeLogin(
          runtimeId,
          accountId ?? null,
          forceReauth ?? null,
        );
        const externalRuntimes = await client.listExternalRuntimes();
        set({ externalRuntimes, externalRuntimesLoading: false });
        await syncCatalogAndSelection(false);
        return outcome;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async addExternalRuntimeAccount(runtimeId, label) {
      set({ externalRuntimesLoading: true });
      try {
        const updated = await client.addExternalRuntimeAccount(runtimeId, label);
        const externalRuntimes = await client.listExternalRuntimes();
        set({ externalRuntimes, externalRuntimesLoading: false });
        reconcileSelectedModel();
        return updated;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async renameExternalRuntimeAccount(runtimeId, accountId, label) {
      set({ externalRuntimesLoading: true });
      try {
        const updated = await client.renameExternalRuntimeAccount(runtimeId, accountId, label);
        const externalRuntimes = await client.listExternalRuntimes();
        set({ externalRuntimes, externalRuntimesLoading: false });
        reconcileSelectedModel();
        return updated;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async setDefaultExternalRuntimeAccount(runtimeId, accountId) {
      set({ externalRuntimesLoading: true });
      try {
        const updated = await client.setDefaultExternalRuntimeAccount(runtimeId, accountId);
        const externalRuntimes = await client.listExternalRuntimes();
        set({ externalRuntimes, externalRuntimesLoading: false });
        reconcileSelectedModel();
        return updated;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async removeExternalRuntimeAccount(runtimeId, accountId) {
      set({ externalRuntimesLoading: true });
      try {
        const updated = await client.removeExternalRuntimeAccount(runtimeId, accountId);
        const externalRuntimes = await client.listExternalRuntimes();
        set({ externalRuntimes, externalRuntimesLoading: false });
        await syncCatalogAndSelection(false);
        return updated;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async setExternalRuntimeBinaryPath(runtimeId, path) {
      set({ externalRuntimesLoading: true });
      try {
        const updated = await client.setExternalRuntimeBinaryPath(runtimeId, path);
        const externalRuntimes = await client.listExternalRuntimes();
        set({ externalRuntimes, externalRuntimesLoading: false });
        reconcileSelectedModel();
        return updated;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async testCustomAcpAgent(input) {
      return client.testCustomAcpAgent(input);
    },

    async addCustomAcpAgent(input) {
      set({ externalRuntimesLoading: true });
      try {
        const added = await client.addCustomAcpAgent(input);
        const externalRuntimes = await client.listExternalRuntimes();
        set({ externalRuntimes, externalRuntimesLoading: false });
        await syncCatalogAndSelection(false);
        return added;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async removeCustomAcpAgent(runtimeId) {
      set({ externalRuntimesLoading: true });
      try {
        const externalRuntimes = await client.removeCustomAcpAgent(runtimeId);
        set({ externalRuntimes, externalRuntimesLoading: false });
        await syncCatalogAndSelection(false);
        return externalRuntimes;
      } catch (err) {
        set({ externalRuntimesLoading: false });
        throw err;
      }
    },

    async refreshCredentialAccounts() {
      set({ credentialAccountsLoading: true });
      try {
        const [credentialAccounts, providerStatuses, externalRuntimes] = await Promise.all([
          client.listCredentialAccounts(),
          client.listProviderStatuses(),
          client.listExternalRuntimes(),
        ]);
        set({
          credentialAccounts,
          providerStatuses,
          externalRuntimes,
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
        await client.addApiKeyAccount(created.id, null, trimmedKey, true);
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

    setSelectedModel(model) {
      let nextEffort: ReasoningEffort | null = null;
      set((state) => {
        const execution = resolveModelExecutionState(
          model,
          state.modelPrefsByKey,
          state.selectedEffort,
        );
        nextEffort = execution.selectedEffort;
        return {
          selectedModel: model,
          ...execution,
        };
      });
      persistActiveSessionRoute(model, nextEffort);
    },

    selectModelWithPrefs(model, patch) {
      let nextEffort: ReasoningEffort | null = null;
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
        const execution = resolveModelExecutionState(model, nextPrefsByKey, state.selectedEffort);
        nextEffort = execution.selectedEffort;
        return {
          selectedModel: model,
          modelPrefsByKey: nextPrefsByKey,
          ...execution,
        };
      });
      persistActiveSessionRoute(model, nextEffort);
    },

    async inheritParentSessionRoute(sessionId) {
      try {
        const result = await client.updateSessionRoute({
          sessionId,
          inheritFromParent: true,
        });
        applySessionRouteResult(result);
        if (get().activeSessionId === sessionId) {
          reconcileCachedSessionModel(result.session);
        }
        return result.session;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    setSelectedEffort(effort) {
      let nextModel: SelectedModel | null = null;
      let nextEffort: ReasoningEffort = effort;
      set((state) => {
        const model = state.selectedModel;
        nextModel = model;
        const clamped = model ? clampReasoningEffort(model.reasoning, effort) : effort;
        nextEffort = clamped;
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
      persistActiveSessionRoute(nextModel, nextEffort);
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
          externalRuntimes,
          credentialAccounts,
          catalogModels,
          modelVisibility,
        ] = await Promise.all([
          client.listProviderStatuses(),
          client.listExternalRuntimes(),
          client.listCredentialAccounts(),
          client.listCatalogModels(refreshRemote),
          client.getModelVisibility().catch(() => get().modelVisibility),
        ]);
        set({
          providerStatuses,
          externalRuntimes,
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
  };
};

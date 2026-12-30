import { formatError } from "../../lib/ipc";
import type { ConnectorsSlice, SliceCreator } from "./types";

export const NEW_CONVERSATION_PARENT_SENTINEL = "__new__";

export const createConnectorsSlice: SliceCreator<ConnectorsSlice> = ({
  client,
  set,
  get,
  upsertSessionInList,
}) => ({
  async loadConnectorsOverview() {
    set({ connectorsLoading: true });
    try {
      const overview = await client.listConnectorsOverview();
      set({
        connectorDescriptors: overview.descriptors,
        connectorAccounts: overview.accounts,
        connectorBindings: overview.bindings,
        connectorsLoading: false,
      });
      return overview;
    } catch {
      set({ connectorsLoading: false });
      return null;
    }
  },

  async startConnectorOauth(input) {
    set({ connectorAuthProgress: null });
    const account = await client.startConnectorOauth(input);
    await get().loadConnectorsOverview();
    return account;
  },

  async connectConnectorSecret(input) {
    const account = await client.connectConnectorSecret(input);
    await get().loadConnectorsOverview();
    return account;
  },

  async importConnectorLocal(input) {
    const account = await client.importConnectorLocal(input);
    await get().loadConnectorsOverview();
    return account;
  },

  async cancelConnectorAuth(connectorId) {
    const ok = await client.cancelConnectorAuth(connectorId);
    set({ connectorAuthProgress: null });
    return ok;
  },

  async testConnectorAccount(accountId) {
    const result = await client.testConnectorAccount(accountId);
    await get().loadConnectorsOverview();
    return result;
  },

  async updateConnectorAccount(input) {
    const updated = await client.updateConnectorAccount(input);
    set((state) => ({
      connectorAccounts: state.connectorAccounts.map((acc) =>
        acc.id === updated.id ? updated : acc,
      ),
    }));
    return updated;
  },

  async deleteConnectorAccount(accountId) {
    const deleted = await client.deleteConnectorAccount(accountId);
    if (deleted) {
      set((state) => ({
        connectorAccounts: state.connectorAccounts.filter((acc) => acc.id !== accountId),
        connectorBindings: state.connectorBindings.filter((b) => b.accountId !== accountId),
      }));
    }
    return deleted;
  },

  async upsertConnectorBinding(input) {
    const saved = await client.upsertConnectorBinding(input);
    set((state) => {
      const exists = state.connectorBindings.some((b) => b.id === saved.id);
      return {
        connectorBindings: exists
          ? state.connectorBindings.map((b) => (b.id === saved.id ? saved : b))
          : [...state.connectorBindings, saved],
      };
    });
    return saved;
  },

  async deleteConnectorBinding(bindingId) {
    const deleted = await client.deleteConnectorBinding(bindingId);
    if (deleted) {
      set((state) => ({
        connectorBindings: state.connectorBindings.filter((b) => b.id !== bindingId),
      }));
    }
    return deleted;
  },

  async listConnectorTools(accountId) {
    return client.listConnectorTools(accountId);
  },

  async startConnectorPairing(accountId) {
    return client.startConnectorPairing(accountId);
  },

  async listPendingPairings() {
    return client.listPendingPairings();
  },

  async confirmConnectorPairing(accountId, senderId, projectId) {
    const saved = await client.confirmConnectorPairing(accountId, senderId, projectId);
    set((state) => {
      const exists = state.connectorBindings.some((b) => b.id === saved.id);
      return {
        connectorBindings: exists
          ? state.connectorBindings.map((b) => (b.id === saved.id ? saved : b))
          : [...state.connectorBindings, saved],
      };
    });
    const refreshProjectIds = new Set<string>();
    const activePid = get().activeProjectId;
    if (activePid) refreshProjectIds.add(activePid);
    if (saved.projectId) refreshProjectIds.add(saved.projectId);
    for (const pid of refreshProjectIds) {
      void client
        .listSessions(pid)
        .then((list) => {
          set((state) => ({
            sessionsByProject: {
              ...state.sessionsByProject,
              [pid]: list,
            },
          }));
        })
        .catch(() => {});
    }
    return saved;
  },

  openAttachIntegrationModal(parentSessionId) {
    set({ attachIntegrationModalParentId: parentSessionId });
    if (get().connectorDescriptors.length === 0 && !get().connectorsLoading) {
      void get().loadConnectorsOverview();
    }
    if (!get().mcpLoading) {
      void get().loadPluginsAndMcp(get().activeProjectId);
    }
  },

  closeAttachIntegrationModal() {
    set({ attachIntegrationModalParentId: null });
  },

  async attachIntegrationThread(input) {
    set({ error: null });
    try {
      let resolvedParentId = input.parentSessionId;
      if (resolvedParentId === NEW_CONVERSATION_PARENT_SENTINEL) {
        const parent = await get().createSession(null, get().activeProjectId);
        if (!parent) {
          return null;
        }
        resolvedParentId = parent.id;
      }
      const created = await client.attachIntegrationThread({
        ...input,
        parentSessionId: resolvedParentId,
      });
      upsertSessionInList(created);
      set({ attachIntegrationModalParentId: null });
      await get().selectSession(created.id, created.projectId);
      void get().loadConnectorsOverview();
      return created;
    } catch (err) {
      set({ error: formatError(err) });
      return null;
    }
  },

  async updateIntegrationThread(input) {
    set({ error: null });
    try {
      const updated = await client.updateIntegrationThread(input);
      upsertSessionInList(updated);
      return updated;
    } catch (err) {
      set({ error: formatError(err) });
      return null;
    }
  },

  async markIntegrationThreadRead(sessionId) {
    try {
      const updated = await client.markIntegrationThreadRead(sessionId);
      upsertSessionInList(updated);
      return updated;
    } catch {
      return null;
    }
  },

  async loadTreeBlueprints() {
    set({ treeBlueprintsLoading: true });
    try {
      const treeBlueprints = await client.listTreeBlueprints();
      set({ treeBlueprints, treeBlueprintsLoading: false });
      return treeBlueprints;
    } catch {
      set({ treeBlueprintsLoading: false });
      return get().treeBlueprints;
    }
  },

  async saveTreeBlueprintFromSession(input) {
    set({ error: null });
    try {
      const created = await client.saveTreeBlueprintFromSession(input);
      set((state) => ({
        treeBlueprints: [created, ...state.treeBlueprints.filter((b) => b.id !== created.id)],
      }));
      return created;
    } catch (err) {
      set({ error: formatError(err) });
      return null;
    }
  },

  async instantiateTreeBlueprint(input) {
    set({ error: null });
    try {
      const result = await client.instantiateTreeBlueprint(input);
      upsertSessionInList(result.parent);
      for (const child of result.children) {
        upsertSessionInList(child);
      }
      await get().selectSession(result.parent.id, result.parent.projectId);
      return result;
    } catch (err) {
      set({ error: formatError(err) });
      return null;
    }
  },

  async deleteTreeBlueprint(blueprintId) {
    try {
      const deleted = await client.deleteTreeBlueprint(blueprintId);
      if (deleted) {
        set((state) => ({
          treeBlueprints: state.treeBlueprints.filter((b) => b.id !== blueprintId),
        }));
      }
      return deleted;
    } catch {
      return false;
    }
  },

  handleConnectorStatusChanged(event) {
    set((state) => ({
      connectorAccounts: state.connectorAccounts.map((acc) =>
        acc.id === event.accountId
          ? {
              ...acc,
              status: event.status,
              lastError: event.lastError ?? null,
            }
          : acc,
      ),
    }));
  },

  handleConnectorAuthProgress(event) {
    set({ connectorAuthProgress: event });
  },

  clearConnectorAuthProgress() {
    set({ connectorAuthProgress: null });
  },

  subscribeConnectorStatusEvents(listener) {
    return client.subscribeConnectorStatusEvents(listener);
  },

  subscribeConnectorAuthProgress(listener) {
    return client.subscribeConnectorAuthProgress(listener);
  },
});

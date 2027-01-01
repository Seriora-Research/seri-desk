import type { TerminalMeta_Serialize } from "../../bindings/tauri";
import { formatError } from "../../lib/ipc";
import type { SliceCreator, TerminalSlice } from "./types";

function upsertTerminal(
  list: readonly TerminalMeta_Serialize[],
  meta: TerminalMeta_Serialize,
): TerminalMeta_Serialize[] {
  const exists = list.some((t) => t.id === meta.id);
  if (!exists) {
    return [...list, meta];
  }
  return list.map((t) => (t.id === meta.id ? meta : t));
}

export const createTerminalSlice: SliceCreator<TerminalSlice> = ({ client, set, get }) => {
  return {
    async loadTerminals(projectId = null) {
      try {
        const terminals = await client.terminalList(projectId);
        set((state) => {
          const activeStillExists =
            state.activeTerminalId !== null &&
            terminals.some((t) => t.id === state.activeTerminalId);
          return {
            terminals,
            activeTerminalId: activeStillExists
              ? state.activeTerminalId
              : (terminals[0]?.id ?? null),
          };
        });
        return terminals;
      } catch {
        return get().terminals;
      }
    },

    async loadTerminalShells(refresh = false) {
      set({ terminalShellsLoading: true });
      try {
        const terminalShells = await client.terminalListShells(refresh);
        set({ terminalShells, terminalShellsLoading: false });
        return terminalShells;
      } catch (err) {
        set({ terminalShellsLoading: false, error: formatError(err) });
        return get().terminalShells;
      }
    },

    async loadTerminalConfig() {
      set({ terminalConfigLoading: true });
      try {
        const terminalConfig = await client.getTerminalConfig();
        set({ terminalConfig, terminalConfigLoading: false });
        return terminalConfig;
      } catch (err) {
        set({ terminalConfigLoading: false, error: formatError(err) });
        return get().terminalConfig;
      }
    },

    async updateTerminalConfig(config) {
      set({ error: null });
      const updated = await client.updateTerminalConfig(config);
      set({ terminalConfig: updated });
      return updated;
    },

    handleTerminalsUpdated(terminals) {
      // Strictly metadata-only update: NEVER auto-opens terminalSplitOpen.
      set((state) => {
        const activeStillExists =
          state.activeTerminalId !== null && terminals.some((t) => t.id === state.activeTerminalId);
        let nextActive = activeStillExists ? state.activeTerminalId : null;
        if (!nextActive && state.terminalSplitOpen) {
          const sessionMatch = state.activeSessionId
            ? terminals.find((t) => t.sessionId === state.activeSessionId)
            : undefined;
          nextActive = sessionMatch?.id ?? terminals[0]?.id ?? null;
        }
        return {
          terminals,
          activeTerminalId: nextActive,
        };
      });
    },

    openTerminalSplit(terminalId) {
      set((state) => {
        const sessionMatchId = state.activeSessionId
          ? state.terminals.find((t) => t.sessionId === state.activeSessionId)?.id
          : undefined;
        const target =
          terminalId !== undefined
            ? terminalId
            : (state.activeTerminalId ?? sessionMatchId ?? state.terminals[0]?.id ?? null);
        const targetMeta = target ? state.terminals.find((t) => t.id === target) : null;
        const needsProjectScope = Boolean(
          targetMeta &&
            state.activeSessionId &&
            targetMeta.sessionId !== state.activeSessionId &&
            state.terminalScopeFilter === "session",
        );
        return {
          activeMainView: "chat",
          terminalSplitOpen: true,
          activeTerminalId: target,
          terminalScopeFilter: needsProjectScope ? "project" : state.terminalScopeFilter,
          browserSplitOpen: false,
          activeCodeFilePath: null,
          splitSessionId: null,
          activeMcpAppView: null,
        };
      });
    },

    closeTerminalSplit() {
      set({ terminalSplitOpen: false });
    },

    toggleTerminalSplit() {
      const state = get();
      if (state.terminalSplitOpen) {
        get().closeTerminalSplit();
      } else {
        get().openTerminalSplit();
      }
    },

    selectTerminalTab(terminalId) {
      set({ activeTerminalId: terminalId });
    },

    setTerminalScopeFilter(scope) {
      set({ terminalScopeFilter: scope });
    },

    async createUserTerminal(options) {
      const state = get();
      const projectId = options?.projectId ?? state.activeProjectId;
      const sessionId =
        options?.sessionId !== undefined ? options.sessionId : state.activeSessionId;
      set({ error: null });
      try {
        const created = await client.terminalCreate({
          projectId,
          sessionId,
          scope: options?.scope ?? (sessionId ? "session" : "project"),
          label: options?.label ?? null,
          workingDir: options?.workingDir ?? null,
          shellId: options?.shellId ?? null,
          cols: options?.cols ?? 100,
          rows: options?.rows ?? 32,
        });
        set((prev) => ({
          activeMainView: "chat",
          terminals: upsertTerminal(prev.terminals, created),
          activeTerminalId: created.id,
          terminalSplitOpen: true,
          browserSplitOpen: false,
          activeCodeFilePath: null,
          splitSessionId: null,
          activeMcpAppView: null,
        }));
        return created;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async attachTerminalStream(terminalId, cols, rows, onEvent) {
      const meta = await client.terminalAttach(terminalId, cols, rows, onEvent);
      set((state) => ({
        terminals: upsertTerminal(state.terminals, meta),
      }));
      return meta;
    },

    async detachTerminalStream(terminalId) {
      await client.terminalDetach(terminalId);
    },

    async writeUserTerminal(terminalId, data, expectedEpoch = null) {
      await client.terminalWriteUser(terminalId, data, expectedEpoch);
    },

    async resizeTerminal(terminalId, cols, rows) {
      await client.terminalResize(terminalId, cols, rows);
    },

    async ackTerminalStream(terminalId, seq, ackedBytes) {
      await client.terminalAck(terminalId, seq, ackedBytes);
    },

    async takeTerminalControl(terminalId) {
      set({ error: null });
      try {
        const updated = await client.terminalTakeControl(terminalId);
        set((state) => ({
          terminals: upsertTerminal(state.terminals, updated),
        }));
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async handBackTerminal(terminalId, sessionId) {
      set({ error: null });
      try {
        const updated = await client.terminalHandBack(terminalId, sessionId);
        set((state) => ({
          terminals: upsertTerminal(state.terminals, updated),
        }));
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async setTerminalShare(terminalId, allowAgentObserve) {
      set({ error: null });
      try {
        const updated = await client.terminalSetShare(terminalId, allowAgentObserve);
        set((state) => ({
          terminals: upsertTerminal(state.terminals, updated),
        }));
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async signalTerminal(terminalId, action) {
      try {
        await client.terminalSignal(terminalId, action);
      } catch (err) {
        set({ error: formatError(err) });
      }
    },

    async closeTerminal(terminalId) {
      set({ error: null });
      try {
        await client.terminalClose(terminalId);
        set((state) => {
          const nextTerminals = state.terminals.filter((t) => t.id !== terminalId);
          const nextActive =
            state.activeTerminalId === terminalId
              ? (nextTerminals[0]?.id ?? null)
              : state.activeTerminalId;
          return {
            terminals: nextTerminals,
            activeTerminalId: nextActive,
          };
        });
      } catch (err) {
        set({ error: formatError(err) });
      }
    },
  };
};

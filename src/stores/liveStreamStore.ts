import { create, type StoreApi, type UseBoundStore } from "zustand";
import type {
  AttachedImageView,
  McpAppViewSummary_Serialize,
  ModeProgressEvent_Deserialize,
} from "../bindings/tauri";
import {
  type ActiveStreamState,
  createEmptyStreamState,
  type ToolActivityItem,
} from "../features/chat/chatModels";

export interface LiveStreamState {
  streamingBySession: Record<string, ActiveStreamState>;
  toolEventsBySession: Record<string, ToolActivityItem[]>;
  liveMcpAppsBySession: Record<string, McpAppViewSummary_Serialize[]>;
  arenaLiveProgress: ModeProgressEvent_Deserialize | null;
  arenaLiveProgressBySession: Record<string, ModeProgressEvent_Deserialize>;
  persistentLiveBySession: Record<string, ModeProgressEvent_Deserialize>;
  swarmLiveBySession: Record<string, ModeProgressEvent_Deserialize>;
}

export interface ClearSessionLiveStateOptions {
  preserveErrorMessage?: string | null;
  removeEntry?: boolean;
}

export interface LiveStreamActions {
  startSessionStream: (sessionId: string, patch?: Partial<ActiveStreamState>) => void;
  appendStreamChunk: (sessionId: string, textChunk: string, reasoningChunk: string) => void;
  patchSessionStream: (
    sessionId: string,
    updater: (current: ActiveStreamState) => ActiveStreamState,
  ) => void;
  updateSessionToolEvents: (
    sessionId: string,
    updater: (existing: ToolActivityItem[]) => ToolActivityItem[],
  ) => void;
  recordLiveMcpAppView: (view: McpAppViewSummary_Serialize) => void;
  recordInjectedUserMessage: (
    sessionId: string,
    payload: { id: string; text: string; attachments: AttachedImageView[] },
  ) => void;
  setArenaLiveProgress: (
    sessionId: string | null,
    progress: ModeProgressEvent_Deserialize | null,
  ) => void;
  clearArenaLiveProgress: (sessionId: string | null) => void;
  setPersistentLive: (sessionId: string, progress: ModeProgressEvent_Deserialize) => void;
  clearPersistentLive: (sessionId: string) => void;
  setSwarmLive: (sessionId: string, progress: ModeProgressEvent_Deserialize) => void;
  clearSwarmLive: (sessionId: string) => void;
  clearSessionLiveState: (sessionId: string, options?: ClearSessionLiveStateOptions) => void;
  reset: () => void;
}

export type LiveStreamStore = LiveStreamState & LiveStreamActions;
export type LiveStreamStoreHook = UseBoundStore<StoreApi<LiveStreamStore>>;

const INITIAL_LIVE_STREAM_STATE: LiveStreamState = {
  streamingBySession: {},
  toolEventsBySession: {},
  liveMcpAppsBySession: {},
  arenaLiveProgress: null,
  arenaLiveProgressBySession: {},
  persistentLiveBySession: {},
  swarmLiveBySession: {},
};

export function createLiveStreamStore(): LiveStreamStoreHook {
  return create<LiveStreamStore>()((set) => ({
    ...INITIAL_LIVE_STREAM_STATE,

    startSessionStream(sessionId, patch) {
      set((state) => ({
        toolEventsBySession: {
          ...state.toolEventsBySession,
          [sessionId]: [],
        },
        liveMcpAppsBySession: {
          ...state.liveMcpAppsBySession,
          [sessionId]: [],
        },
        streamingBySession: {
          ...state.streamingBySession,
          [sessionId]: {
            ...createEmptyStreamState(),
            turnActive: true,
            startedAtMs: Date.now(),
            ...patch,
          },
        },
      }));
    },

    appendStreamChunk(sessionId, textChunk, reasoningChunk) {
      if (textChunk.length === 0 && reasoningChunk.length === 0) {
        return;
      }
      set((state) => {
        const current = state.streamingBySession[sessionId] ?? createEmptyStreamState();
        return {
          streamingBySession: {
            ...state.streamingBySession,
            [sessionId]: {
              ...current,
              turnActive: true,
              startedAtMs: current.startedAtMs ?? Date.now(),
              text: textChunk.length > 0 ? current.text + textChunk : current.text,
              reasoning:
                reasoningChunk.length > 0 ? current.reasoning + reasoningChunk : current.reasoning,
            },
          },
        };
      });
    },

    patchSessionStream(sessionId, updater) {
      set((state) => {
        const current = state.streamingBySession[sessionId] ?? createEmptyStreamState();
        const next = updater(current);
        if (next === current && sessionId in state.streamingBySession) {
          return {};
        }
        return {
          streamingBySession: {
            ...state.streamingBySession,
            [sessionId]: next,
          },
        };
      });
    },

    updateSessionToolEvents(sessionId, updater) {
      set((state) => {
        const existing = state.toolEventsBySession[sessionId] ?? [];
        const next = updater(existing);
        if (next === existing && sessionId in state.toolEventsBySession) {
          return {};
        }
        return {
          toolEventsBySession: {
            ...state.toolEventsBySession,
            [sessionId]: next,
          },
        };
      });
    },

    recordInjectedUserMessage(sessionId, payload) {
      set((state) => {
        const current = state.streamingBySession[sessionId] ?? createEmptyStreamState();
        const currentTools = state.toolEventsBySession[sessionId] ?? [];
        const now = Date.now();
        const durationMs =
          current.startedAtMs !== null ? Math.max(0, now - current.startedAtMs) : null;
        return {
          toolEventsBySession: {
            ...state.toolEventsBySession,
            [sessionId]: [],
          },
          streamingBySession: {
            ...state.streamingBySession,
            [sessionId]: {
              ...current,
              turnActive: true,
              startedAtMs: now,
              text: "",
              reasoning: "",
              injectedSegments: [
                ...current.injectedSegments,
                {
                  id: payload.id,
                  precedingAssistantText: current.text,
                  precedingReasoning: current.reasoning,
                  precedingToolEvents: currentTools,
                  precedingDurationMs: durationMs,
                  userText: payload.text,
                  userAttachments: payload.attachments,
                },
              ],
            },
          },
        };
      });
    },

    setArenaLiveProgress(sessionId, progress) {
      set((state) => {
        if (!sessionId) {
          return { arenaLiveProgress: progress };
        }
        if (progress === null) {
          const nextBySession = { ...state.arenaLiveProgressBySession };
          delete nextBySession[sessionId];
          return {
            arenaLiveProgress: null,
            arenaLiveProgressBySession: nextBySession,
          };
        }
        return {
          arenaLiveProgress: progress,
          arenaLiveProgressBySession: {
            ...state.arenaLiveProgressBySession,
            [sessionId]: progress,
          },
        };
      });
    },

    clearArenaLiveProgress(sessionId) {
      set((state) => {
        const nextBySession = { ...state.arenaLiveProgressBySession };
        if (sessionId) {
          delete nextBySession[sessionId];
        }
        return {
          arenaLiveProgress: null,
          arenaLiveProgressBySession: nextBySession,
        };
      });
    },

    setPersistentLive(sessionId, progress) {
      set((state) => ({
        persistentLiveBySession: {
          ...state.persistentLiveBySession,
          [sessionId]: progress,
        },
      }));
    },

    clearPersistentLive(sessionId) {
      set((state) => {
        if (!(sessionId in state.persistentLiveBySession)) {
          return {};
        }
        const next = { ...state.persistentLiveBySession };
        delete next[sessionId];
        return { persistentLiveBySession: next };
      });
    },

    setSwarmLive(sessionId, progress) {
      set((state) => ({
        swarmLiveBySession: {
          ...state.swarmLiveBySession,
          [sessionId]: progress,
        },
      }));
    },

    clearSwarmLive(sessionId) {
      set((state) => {
        if (!(sessionId in state.swarmLiveBySession)) {
          return {};
        }
        const next = { ...state.swarmLiveBySession };
        delete next[sessionId];
        return { swarmLiveBySession: next };
      });
    },

    recordLiveMcpAppView(view) {
      set((state) => {
        const existing = state.liveMcpAppsBySession[view.sessionId] ?? [];
        const idx = existing.findIndex((item) => item.toolCallId === view.toolCallId);
        const next =
          idx >= 0 ? existing.map((item, i) => (i === idx ? view : item)) : [...existing, view];
        return {
          liveMcpAppsBySession: {
            ...state.liveMcpAppsBySession,
            [view.sessionId]: next,
          },
        };
      });
    },

    clearSessionLiveState(sessionId, options) {
      const removeEntry = options?.removeEntry ?? false;
      const preserveErrorMessage = options?.preserveErrorMessage ?? null;
      set((state) => {
        if (removeEntry) {
          const { [sessionId]: _s, ...remainingStreams } = state.streamingBySession;
          const { [sessionId]: _te, ...remainingToolEvents } = state.toolEventsBySession;
          const { [sessionId]: _ma, ...remainingMcpApps } = state.liveMcpAppsBySession;
          const { [sessionId]: removedArena, ...remainingArenaLive } =
            state.arenaLiveProgressBySession;
          const { [sessionId]: _p, ...remainingPersistentLive } = state.persistentLiveBySession;
          const { [sessionId]: _sw, ...remainingSwarmLive } = state.swarmLiveBySession;
          const clearGlobalArena =
            removedArena !== undefined &&
            state.arenaLiveProgress !== null &&
            state.arenaLiveProgress.runId === removedArena.runId;
          return {
            streamingBySession: remainingStreams,
            toolEventsBySession: remainingToolEvents,
            liveMcpAppsBySession: remainingMcpApps,
            arenaLiveProgress: clearGlobalArena ? null : state.arenaLiveProgress,
            arenaLiveProgressBySession: remainingArenaLive,
            persistentLiveBySession: remainingPersistentLive,
            swarmLiveBySession: remainingSwarmLive,
          };
        }

        const prevStream = state.streamingBySession[sessionId];
        return {
          toolEventsBySession: {
            ...state.toolEventsBySession,
            [sessionId]: [],
          },
          liveMcpAppsBySession: {
            ...state.liveMcpAppsBySession,
            [sessionId]: [],
          },
          streamingBySession: {
            ...state.streamingBySession,
            [sessionId]: {
              ...(prevStream ?? createEmptyStreamState()),
              turnActive: false,
              startedAtMs: null,
              text: "",
              reasoning: "",
              optimisticUserText: null,
              optimisticAttachments: [],
              injectedSegments: [],
              errorMessage: preserveErrorMessage,
            },
          },
        };
      });
    },

    reset() {
      set({
        streamingBySession: {},
        toolEventsBySession: {},
        liveMcpAppsBySession: {},
        arenaLiveProgress: null,
        arenaLiveProgressBySession: {},
        persistentLiveBySession: {},
        swarmLiveBySession: {},
      });
    },
  }));
}

export const useLiveStreamStore = createLiveStreamStore();

const liveStoreByOwner = new WeakMap<object, LiveStreamStoreHook>();

export function registerLiveStreamStore(owner: object, liveStore: LiveStreamStoreHook): void {
  liveStoreByOwner.set(owner, liveStore);
}

export function getLiveStreamStore(owner: object): LiveStreamStoreHook {
  return liveStoreByOwner.get(owner) ?? useLiveStreamStore;
}

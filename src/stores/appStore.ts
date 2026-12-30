import { createContext, useContext } from "react";
import { create, useStore } from "zustand";
import { createDesktopClient, type DesktopClient } from "../lib/ipc";
import {
  createLiveStreamStore,
  getLiveStreamStore,
  type LiveStreamStore,
  type LiveStreamStoreHook,
  registerLiveStreamStore,
  useLiveStreamStore,
} from "./liveStreamStore";
import { createChatSlice } from "./slices/chatSlice";
import { createConnectorsSlice } from "./slices/connectorsSlice";
import { createExtensionsSlice } from "./slices/extensionsSlice";
import { createModelsSlice } from "./slices/modelsSlice";
import { createModesSlice } from "./slices/modesSlice";
import { createStoreSliceContext } from "./slices/runtime";
import { createTerminalSlice } from "./slices/terminalSlice";
import {
  type AppStore,
  type AppStoreHook,
  createInitialAppState,
  enrichDerivedAppStatePatch,
} from "./slices/types";
import { createWorkspaceSlice } from "./slices/workspaceSlice";

export type {
  ActiveModeRunningIds,
  AppActions,
  AppState,
  AppStore,
  AppStoreHook,
  BackgroundTurnEvent,
  BrowserActionPulseEvent,
  BrowserScreencastFrameEvent,
  BrowserStateChangedEvent,
  ChatSlice,
  ComposerDraftRequest,
  ConnectorsSlice,
  ExtensionsSlice,
  IntegrationsTab,
  LiveReflexRunState,
  LiveReflexStepProgress,
  MailboxUpdatedEvent,
  MainView,
  MemoryUpdatedEvent,
  ModelsSlice,
  ModesSlice,
  NavHistoryEntry,
  OpenIntegrationsOptions,
  SearchModalCategory,
  SessionInterruptEvent,
  SessionStateChangedEvent,
  SettingsSection,
  SettingsSubTab,
  SliceCreator,
  StoreSliceContext,
  TerminalSlice,
  WorkspaceSlice,
} from "./slices/types";
export { evictSessionData, MAX_CACHED_TRANSCRIPTS } from "./slices/types";

export function createAppStore(
  client: DesktopClient,
  liveStreamStore: LiveStreamStoreHook = createLiveStreamStore(),
): AppStoreHook {
  const store = create<AppStore>()((rawSet, get) => {
    const ctx = createStoreSliceContext(client, liveStreamStore, rawSet, get);
    return {
      ...createInitialAppState(client.mode),
      ...createWorkspaceSlice(ctx),
      ...createChatSlice(ctx),
      ...createModelsSlice(ctx),
      ...createExtensionsSlice(ctx),
      ...createModesSlice(ctx),
      ...createConnectorsSlice(ctx),
      ...createTerminalSlice(ctx),
    };
  });

  const baseSetState = store.setState;
  store.setState = ((partial, replace) => {
    if (replace) {
      baseSetState(partial as never, true);
      return;
    }
    baseSetState((state) => {
      const patch = typeof partial === "function" ? partial(state) : partial;
      return enrichDerivedAppStatePatch(state, patch);
    });
  }) as typeof store.setState;

  registerLiveStreamStore(store, liveStreamStore);
  return store;
}

export const useAppStore = createAppStore(createDesktopClient(), useLiveStreamStore);

export const AppStoreContext = createContext<AppStoreHook>(useAppStore);

export function useAppSelector<T>(selector: (state: AppStore) => T): T {
  const store = useContext(AppStoreContext);
  return useStore(store, selector);
}

export function useLiveStreamSelector<T>(selector: (state: LiveStreamStore) => T): T {
  const store = useContext(AppStoreContext);
  const liveStore = getLiveStreamStore(store);
  return useStore(liveStore, selector);
}

export function useActiveLiveStreamStore(): LiveStreamStoreHook {
  const store = useContext(AppStoreContext);
  return getLiveStreamStore(store);
}

export { getLiveStreamStore, useLiveStreamStore };

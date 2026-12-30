import { listen } from "@tauri-apps/api/event";
import { AlertCircle, X } from "lucide-react";
import { lazy, Suspense, useEffect } from "react";
import type {
  BackgroundProcessSummary_Serialize,
  ModeProgressEvent_Deserialize,
  RecoveryStateSnapshot_Serialize,
  ReflexRunEvent_Deserialize,
  ScheduleRecord_Serialize,
  ScheduleRunRecord_Serialize,
  SessionQueueChangedPayload,
  TerminalMeta_Serialize,
  UpdateProgressEvent,
  WakeLockChangedPayload,
} from "./bindings/tauri";
import { ChatHeader } from "./features/chat/ChatHeader";
import { ChatView } from "./features/chat/ChatView";
import { Sidebar } from "./features/projects/Sidebar";
import { isTauriRuntime } from "./lib/ipc";
import { applyThemeToDocument, readThemePreference } from "./lib/theme";
import {
  AppStoreContext,
  type AppStoreHook,
  type BackgroundTurnEvent,
  type BrowserStateChangedEvent,
  type MailboxUpdatedEvent,
  type MemoryUpdatedEvent,
  type SessionInterruptEvent,
  type SessionStateChangedEvent,
  useAppSelector,
  useAppStore,
} from "./stores/appStore";

const CommandPalette = lazy(() =>
  import("./features/palette/CommandPalette").then((m) => ({ default: m.CommandPalette })),
);
const NewProjectModal = lazy(() =>
  import("./features/projects/NewProjectModal").then((m) => ({ default: m.NewProjectModal })),
);
const NewAgentSessionModal = lazy(() =>
  import("./features/projects/NewAgentSessionModal").then((m) => ({
    default: m.NewAgentSessionModal,
  })),
);
const SplitSessionPane = lazy(() =>
  import("./features/chat/SplitSessionPane").then((m) => ({ default: m.SplitSessionPane })),
);
const BrowserSplitPane = lazy(() =>
  import("./features/chat/BrowserSplitPane").then((m) => ({ default: m.BrowserSplitPane })),
);
const CodeSplitPane = lazy(() =>
  import("./features/chat/CodeSplitPane").then((m) => ({ default: m.CodeSplitPane })),
);
const TerminalSplitPane = lazy(() =>
  import("./features/terminal/TerminalSplitPane").then((m) => ({ default: m.TerminalSplitPane })),
);
const EvolveModal = lazy(() =>
  import("./features/settings/EvolveModal").then((m) => ({ default: m.EvolveModal })),
);
const SettingsModal = lazy(() =>
  import("./features/settings/SettingsModal").then((m) => ({ default: m.SettingsModal })),
);
const ReflexModal = lazy(() =>
  import("./features/reflex/ReflexModal").then((m) => ({ default: m.ReflexModal })),
);
const ArenaModal = lazy(() =>
  import("./features/arena/ArenaModal").then((m) => ({ default: m.ArenaModal })),
);
const PersistentModal = lazy(() =>
  import("./features/persistent/PersistentModal").then((m) => ({ default: m.PersistentModal })),
);
const SwarmModal = lazy(() =>
  import("./features/swarm/SwarmModal").then((m) => ({ default: m.SwarmModal })),
);
const AttachIntegrationModal = lazy(() =>
  import("./features/connectors/AttachIntegrationModal").then((m) => ({
    default: m.AttachIntegrationModal,
  })),
);
const AutomationsView = lazy(() =>
  import("./features/automations/AutomationsView").then((m) => ({
    default: m.AutomationsView,
  })),
);
const AutomationCreateModal = lazy(() =>
  import("./features/automations/AutomationCreateModal").then((m) => ({
    default: m.AutomationCreateModal,
  })),
);
const IntegrationsView = lazy(() =>
  import("./features/integrations/IntegrationsView").then((m) => ({
    default: m.IntegrationsView,
  })),
);

function ErrorBanner() {
  const error = useAppSelector((s) => s.error);
  const clearError = useAppSelector((s) => s.clearError);

  if (!error) {
    return null;
  }

  return (
    <div
      role="alert"
      className="flex shrink-0 items-center justify-between gap-3 bg-[var(--ds-danger-bg)] px-4 py-2 text-xs text-[var(--ds-danger-text)] ds-header-shadow"
    >
      <div className="flex min-w-0 items-center gap-2">
        <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
        <span className="truncate">{error}</span>
      </div>
      <button
        type="button"
        aria-label="Dismiss error"
        onClick={clearError}
        className="ds-focus-ring shrink-0 rounded-[6px] p-0.5 text-[var(--ds-danger-text)] opacity-75 transition-colors hover:opacity-100"
      >
        <X className="h-3.5 w-3.5" strokeWidth={1.5} />
      </button>
    </div>
  );
}

function DesktopShell() {
  const toggleSidebar = useAppSelector((s) => s.toggleSidebar);
  const openSettings = useAppSelector((s) => s.openSettings);
  const togglePlanMode = useAppSelector((s) => s.togglePlanMode);
  const toggleCommandPalette = useAppSelector((s) => s.toggleCommandPalette);
  const startNewConversation = useAppSelector((s) => s.startNewConversation);
  const toggleTerminalSplit = useAppSelector((s) => s.toggleTerminalSplit);
  const createUserTerminal = useAppSelector((s) => s.createUserTerminal);
  const activeMainView = useAppSelector((s) => s.activeMainView);
  const newProjectModalOpen = useAppSelector((s) => s.newProjectModalOpen);
  const newAgentModalOpen = useAppSelector((s) => s.newAgentModalOpen);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const automationsCreateModalOpen = useAppSelector((s) => s.automationsCreateModalOpen);
  const splitSessionId = useAppSelector((s) => s.splitSessionId);
  const activeCodeFilePath = useAppSelector((s) => s.activeCodeFilePath);
  const browserSplitOpen = useAppSelector((s) => s.browserSplitOpen);
  const terminalSplitOpen = useAppSelector((s) => s.terminalSplitOpen);
  const activeBrowserUrl = useAppSelector((s) =>
    s.activeSessionId ? (s.activeBrowserUrlBySession[s.activeSessionId] ?? null) : null,
  );
  const showBrowserSplit = Boolean(
    activeSessionId && browserSplitOpen && activeBrowserUrl !== null,
  );
  const settingsOpen = useAppSelector((s) => s.settingsOpen);
  const reflexesOpen = useAppSelector((s) => s.reflexesOpen);
  const arenaOpen = useAppSelector((s) => s.arenaOpen);
  const persistentOpen = useAppSelector((s) => s.persistentOpen);
  const swarmOpen = useAppSelector((s) => s.swarmOpen);
  const attachIntegrationModalParentId = useAppSelector((s) => s.attachIntegrationModalParentId);
  const evolveModalOpen = useAppSelector((s) => s.evolveModalOpen);
  const commandPaletteOpen = useAppSelector((s) => s.commandPaletteOpen);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.isComposing || event.keyCode === 229) {
        return;
      }
      if (!(event.metaKey || event.ctrlKey) || event.altKey) {
        return;
      }
      if (!event.shiftKey && event.key.toLowerCase() === "k") {
        event.preventDefault();
        toggleCommandPalette();
      } else if (event.shiftKey && event.key.toLowerCase() === "p") {
        event.preventDefault();
        togglePlanMode();
      } else if (event.key === ",") {
        event.preventDefault();
        openSettings();
      } else if (!event.shiftKey && event.key.toLowerCase() === "b") {
        event.preventDefault();
        toggleSidebar();
      } else if (!event.shiftKey && event.key.toLowerCase() === "n") {
        event.preventDefault();
        void startNewConversation();
      } else if (event.ctrlKey && !event.metaKey && event.shiftKey && event.key === "`") {
        event.preventDefault();
        void createUserTerminal();
      } else if (
        (event.ctrlKey && !event.metaKey && !event.shiftKey && event.key === "`") ||
        (event.metaKey && !event.ctrlKey && !event.shiftKey && event.key.toLowerCase() === "j")
      ) {
        event.preventDefault();
        toggleTerminalSplit();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [
    createUserTerminal,
    openSettings,
    startNewConversation,
    toggleCommandPalette,
    togglePlanMode,
    toggleSidebar,
    toggleTerminalSplit,
  ]);

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[var(--ds-bg-canvas)] text-[var(--ds-text-primary)]">
      <ChatHeader />
      <ErrorBanner />
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <Sidebar />
        {activeMainView === "integrations" ? (
          <Suspense fallback={null}>
            <IntegrationsView />
          </Suspense>
        ) : activeMainView === "automations" ? (
          <Suspense fallback={null}>
            <AutomationsView />
          </Suspense>
        ) : (
          <>
            <ChatView />
            {showBrowserSplit && activeSessionId ? (
              <Suspense fallback={null}>
                <BrowserSplitPane sessionId={activeSessionId} />
              </Suspense>
            ) : terminalSplitOpen ? (
              <Suspense fallback={null}>
                <TerminalSplitPane />
              </Suspense>
            ) : activeCodeFilePath ? (
              <Suspense fallback={null}>
                <CodeSplitPane />
              </Suspense>
            ) : (
              splitSessionId && (
                <Suspense fallback={null}>
                  <SplitSessionPane sessionId={splitSessionId} />
                </Suspense>
              )
            )}
          </>
        )}
      </div>
      <Suspense fallback={null}>
        {newProjectModalOpen && <NewProjectModal />}
        {newAgentModalOpen && <NewAgentSessionModal />}
        {settingsOpen && <SettingsModal />}
        {reflexesOpen && <ReflexModal />}
        {arenaOpen && <ArenaModal />}
        {persistentOpen && <PersistentModal />}
        {swarmOpen && <SwarmModal />}
        {attachIntegrationModalParentId && <AttachIntegrationModal />}
        {automationsCreateModalOpen && <AutomationCreateModal />}
        {evolveModalOpen && <EvolveModal />}
        {commandPaletteOpen && <CommandPalette />}
      </Suspense>
    </div>
  );
}

export function handleTrayCheckForUpdates(store: AppStoreHook): void {
  const state = store.getState();
  state.openSettings("general");
  void state.checkForUpdates();
}

export interface AppProps {
  store?: AppStoreHook;
}

export function App({ store = useAppStore }: AppProps) {
  useEffect(() => {
    let cancelled = false;
    let startupFinished = false;
    const notifyStartupReady = () => {
      if (cancelled || startupFinished) {
        return;
      }
      startupFinished = true;
      window.requestAnimationFrame(() => {
        if (!cancelled) {
          void store.getState().finishStartup();
        }
      });
    };

    applyThemeToDocument(readThemePreference());
    void store
      .getState()
      .bootstrap({ onShellReady: notifyStartupReady })
      .finally(notifyStartupReady);
    return () => {
      cancelled = true;
    };
  }, [store]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    void Promise.all([
      listen<SessionStateChangedEvent>("session-state-changed", (event) => {
        store.getState().handleSessionStateChanged(event.payload);
      }),
      listen<BackgroundTurnEvent>("background-turn-event", (event) => {
        store.getState().handleBackgroundTurnEvent(event.payload);
      }),
      listen<MailboxUpdatedEvent>("mailbox-updated", (event) => {
        store.getState().handleMailboxUpdated(event.payload);
      }),
      listen<SessionInterruptEvent>("session-interrupt-requested", (event) => {
        store.getState().handleSessionInterruptRequested(event.payload);
      }),
      listen<BrowserStateChangedEvent>("browser-state-changed", (event) => {
        store.getState().handleBrowserStateChanged(event.payload);
      }),
      listen<ReflexRunEvent_Deserialize>("reflex-run-event", (event) => {
        store.getState().handleReflexRunEvent(event.payload);
      }),
      listen<ModeProgressEvent_Deserialize>("mode-progress-event", (event) => {
        store.getState().handleModeProgressEvent(event.payload);
      }),
      listen<MemoryUpdatedEvent>("memory-updated", (event) => {
        store.getState().handleMemoryUpdated(event.payload);
      }),
      listen<unknown>("seri:catalog-updated", (event) => {
        void store.getState().handleCatalogUpdated(event.payload);
      }),
      listen<UpdateProgressEvent>("seri:update-progress", (event) => {
        store.getState().handleUpdateProgressEvent(event.payload);
      }),
      listen<unknown>("seri:tray-check-updates", () => {
        handleTrayCheckForUpdates(store);
      }),
      listen<RecoveryStateSnapshot_Serialize>("seri:recovery-updated", (event) => {
        store.getState().handleRecoveryUpdated(event.payload);
      }),
      listen<WakeLockChangedPayload>("seri:wake-lock-changed", (event) => {
        store.getState().handleWakeLockChanged(event.payload);
      }),
      listen<BackgroundProcessSummary_Serialize[]>("seri:bg-processes-updated", (event) => {
        store.getState().handleBackgroundProcessesUpdated(event.payload);
      }),
      listen<TerminalMeta_Serialize[]>("seri:terminals-updated", (event) => {
        store.getState().handleTerminalsUpdated(event.payload);
      }),
      listen<SessionQueueChangedPayload>("seri:session-queue-changed", (event) => {
        store.getState().handleSessionQueueChanged(event.payload);
      }),
      listen<ScheduleRecord_Serialize | { id: string; deleted: true }>(
        "seri:schedule-updated",
        (event) => {
          store.getState().handleScheduleUpdated(event.payload);
        },
      ),
      listen<{ scheduleId: string; run: ScheduleRunRecord_Serialize }>(
        "seri:schedule-run-updated",
        (event) => {
          store.getState().handleScheduleRunUpdated(event.payload);
        },
      ),
    ])
      .then((fns) => {
        if (disposed) {
          for (const unlisten of fns) unlisten();
        } else {
          unlisteners.push(...fns);
        }
      })
      .catch(() => {});

    return () => {
      disposed = true;
      for (const unlisten of unlisteners) unlisten();
    };
  }, [store]);

  useEffect(() => {
    return store.getState().subscribeVoiceDownloadProgress((event) => {
      store.getState().handleVoiceDownloadProgress(event);
    });
  }, [store]);

  useEffect(() => {
    const unsubStatus = store.getState().subscribeConnectorStatusEvents((event) => {
      store.getState().handleConnectorStatusChanged(event);
    });
    const unsubAuth = store.getState().subscribeConnectorAuthProgress((event) => {
      store.getState().handleConnectorAuthProgress(event);
    });
    return () => {
      unsubStatus();
      unsubAuth();
    };
  }, [store]);

  useEffect(() => {
    void store.getState().loadRecoveryState();
    void store.getState().loadBackgroundProcesses();
    void store.getState().loadTerminals();
    void store.getState().loadConnectorsOverview();
    void store.getState().loadSchedules(null);
    void store
      .getState()
      .loadDesktopPreferences()
      .catch(() => {});
  }, [store]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    const timer = window.setTimeout(() => {
      void store.getState().checkForUpdatesSilent();
    }, 5_000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [store]);

  return (
    <AppStoreContext.Provider value={store}>
      <DesktopShell />
    </AppStoreContext.Provider>
  );
}

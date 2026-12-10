import { AlertCircle, X } from "lucide-react";
import { lazy, Suspense, useEffect } from "react";
import { ChatHeader } from "./features/chat/ChatHeader";
import { ChatView } from "./features/chat/ChatView";
import { Sidebar } from "./features/projects/Sidebar";
import { AppStoreContext, type AppStoreHook, useAppSelector, useAppStore } from "./stores/appStore";

const CommandPalette = lazy(() =>
  import("./features/palette/CommandPalette").then((m) => ({ default: m.CommandPalette })),
);
const NewProjectModal = lazy(() =>
  import("./features/projects/NewProjectModal").then((m) => ({ default: m.NewProjectModal })),
);
const EvolveModal = lazy(() =>
  import("./features/settings/EvolveModal").then((m) => ({ default: m.EvolveModal })),
);
const SettingsModal = lazy(() =>
  import("./features/settings/SettingsModal").then((m) => ({ default: m.SettingsModal })),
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
      className="flex shrink-0 items-center justify-between gap-3 border-b border-[#3f2226] bg-[#1a1113] px-4 py-2 text-xs text-[#fca5a5]"
    >
      <div className="flex min-w-0 items-center gap-2">
        <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
        <span className="truncate">{error}</span>
      </div>
      <button
        type="button"
        aria-label="Dismiss error"
        onClick={clearError}
        className="shrink-0 rounded p-0.5 text-[#fca5a5]/70 transition-colors hover:text-[#fca5a5]"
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
  const newProjectModalOpen = useAppSelector((s) => s.newProjectModalOpen);
  const settingsOpen = useAppSelector((s) => s.settingsOpen);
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
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [openSettings, startNewConversation, toggleCommandPalette, togglePlanMode, toggleSidebar]);

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[var(--bg-surface)] text-[var(--text-primary)]">
      <ChatHeader />
      <ErrorBanner />
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <Sidebar />
        <ChatView />
      </div>
      <Suspense fallback={null}>
        {newProjectModalOpen && <NewProjectModal />}
        {settingsOpen && <SettingsModal />}
        {evolveModalOpen && <EvolveModal />}
        {commandPaletteOpen && <CommandPalette />}
      </Suspense>
    </div>
  );
}

export interface AppProps {
  store?: AppStoreHook;
}

export function App({ store = useAppStore }: AppProps) {
  useEffect(() => {
    void store.getState().bootstrap();
  }, [store]);

  return (
    <AppStoreContext.Provider value={store}>
      <DesktopShell />
    </AppStoreContext.Provider>
  );
}

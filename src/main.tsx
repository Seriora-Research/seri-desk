import { lazy, StrictMode, Suspense, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/inter";
import { App } from "./App";
import { isTauriRuntime } from "./lib/ipc";
import { checkRemoteHostHealth, type HostHealthInfo } from "./lib/remoteClient";
import {
  getAttachedRemoteHost,
  type SavedRemoteHost,
  subscribeAttachedRemoteHost,
} from "./lib/remoteHosts";
import "./styles/global.css";

const RemoteCompanionGate = lazy(() =>
  import("./features/remote/RemoteCompanionGate").then((m) => ({
    default: m.RemoteCompanionGate,
  })),
);

const AttachedHostView = lazy(() =>
  import("./features/remote/AttachedHostView").then((m) => ({
    default: m.AttachedHostView,
  })),
);

function RootEntry() {
  const [probeDone, setProbeDone] = useState(() => isTauriRuntime());
  const [remoteHealth, setRemoteHealth] = useState<HostHealthInfo | null>(null);
  const [attachedHost, setAttachedHost] = useState<SavedRemoteHost | null>(() =>
    isTauriRuntime() ? getAttachedRemoteHost() : null,
  );

  useEffect(() => {
    if (isTauriRuntime()) {
      return subscribeAttachedRemoteHost(setAttachedHost);
    }
    let cancelled = false;
    void checkRemoteHostHealth().then((health) => {
      if (cancelled) return;
      setRemoteHealth(health);
      setProbeDone(true);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  if (!probeDone) {
    return <div className="h-[100dvh] w-screen bg-[var(--ds-bg-canvas)]" />;
  }

  if (remoteHealth) {
    return (
      <Suspense fallback={<div className="h-[100dvh] w-screen bg-[var(--ds-bg-canvas)]" />}>
        <RemoteCompanionGate health={remoteHealth} />
      </Suspense>
    );
  }

  if (attachedHost) {
    return (
      <Suspense fallback={<div className="h-[100dvh] w-screen bg-[var(--ds-bg-canvas)]" />}>
        <AttachedHostView host={attachedHost} />
      </Suspense>
    );
  }

  return <App />;
}

const rootElement = document.getElementById("root");
if (!rootElement) {
  throw new Error("Root element #root not found");
}

createRoot(rootElement).render(
  <StrictMode>
    <RootEntry />
  </StrictMode>,
);

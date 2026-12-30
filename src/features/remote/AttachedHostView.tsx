import { ArrowLeft, Wifi, WifiOff } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { App } from "../../App";
import { createRemoteClient } from "../../lib/remoteClient";
import { detachRemoteHost, type SavedRemoteHost } from "../../lib/remoteHosts";
import { createAppStore } from "../../stores/appStore";
import { createLiveStreamStore } from "../../stores/liveStreamStore";

export function AttachedHostView({ host }: { host: SavedRemoteHost }) {
  const [connected, setConnected] = useState(true);
  const [revoked, setRevoked] = useState(false);

  const { client, store } = useMemo(() => {
    const remoteClient = createRemoteClient(host.token, {
      baseUrl: host.baseUrl,
      onConnectionChange: setConnected,
      onUnauthorized: () => setRevoked(true),
    });
    const appStore = createAppStore(remoteClient, createLiveStreamStore());
    return { client: remoteClient, store: appStore };
  }, [host.baseUrl, host.token]);

  useEffect(() => {
    return () => {
      client.dispose();
    };
  }, [client]);

  useEffect(() => {
    if (revoked) {
      detachRemoteHost();
    }
  }, [revoked]);

  return (
    <div className="flex h-[100dvh] w-screen flex-col overflow-hidden bg-[var(--ds-bg-canvas)]">
      <div
        data-testid="attached-host-banner"
        className="flex shrink-0 items-center justify-between gap-3 bg-[var(--ds-bg-surface)] px-3 py-1.5 text-[11.5px] text-[var(--ds-text-secondary)]"
      >
        <div className="flex min-w-0 items-center gap-2">
          {connected ? (
            <Wifi className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]" />
          ) : (
            <WifiOff className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" />
          )}
          <span className="truncate">
            {connected
              ? `Connected live to ${host.hostName}`
              : `${host.hostName} is offline — reconnecting…`}
          </span>
        </div>

        <button
          type="button"
          data-testid="detach-remote-host-btn"
          onClick={() => detachRemoteHost()}
          className="ds-focus-ring inline-flex shrink-0 items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
        >
          <ArrowLeft className="h-3 w-3" strokeWidth={1.7} />
          <span>Switch to this computer</span>
        </button>
      </div>

      <div className="min-h-0 flex-1">
        <App store={store} />
      </div>
    </div>
  );
}

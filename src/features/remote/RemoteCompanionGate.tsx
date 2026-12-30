import { CheckCircle2, Loader2, RefreshCw, Smartphone } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { App } from "../../App";
import { SeriLogo } from "../../components/SeriLogo";
import { Button, Input } from "../../components/ui";
import {
  clearStoredRemoteSession,
  consumePairingTokenFromUrl,
  createRemoteClient,
  detectDevicePlatformAndName,
  type HostHealthInfo,
  pollRemotePairing,
  readStoredRemoteSession,
  registerServiceWorkerIfRemote,
  requestRemotePairing,
  saveStoredRemoteSession,
} from "../../lib/remoteClient";
import { applyThemeToDocument, readThemePreference } from "../../lib/theme";
import { createAppStore } from "../../stores/appStore";
import { createLiveStreamStore } from "../../stores/liveStreamStore";

type GateStage =
  | { kind: "connected"; hostName: string }
  | { kind: "ready-to-pair"; pairToken: string; hostName: string }
  | {
      kind: "awaiting-approval";
      pairToken: string;
      requestId: string;
      confirmationCode: string;
      hostName: string;
    }
  | { kind: "needs-qr"; hostName: string; reason?: string };

export interface RemoteCompanionGateProps {
  health: HostHealthInfo;
}

export function RemoteCompanionGate({ health }: RemoteCompanionGateProps) {
  const initialPairTokenRef = useRef<string | null>(consumePairingTokenFromUrl());
  const detectedRef = useRef(detectDevicePlatformAndName());
  const [deviceName, setDeviceName] = useState(detectedRef.current.deviceName);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [reconnecting, setReconnecting] = useState(false);

  const clientRef = useRef<ReturnType<typeof createRemoteClient> | null>(null);
  const storeRef = useRef<ReturnType<typeof createAppStore> | null>(null);

  const [stage, setStage] = useState<GateStage>(() => {
    const pairToken = initialPairTokenRef.current;
    if (pairToken) {
      return { kind: "ready-to-pair", pairToken, hostName: health.hostName };
    }
    const saved = readStoredRemoteSession();
    if (saved) {
      return { kind: "connected", hostName: saved.hostName || health.hostName };
    }
    return { kind: "needs-qr", hostName: health.hostName };
  });

  useEffect(() => {
    applyThemeToDocument(readThemePreference());
    registerServiceWorkerIfRemote();
  }, []);

  const mountRemoteSession = useCallback((token: string, hostName: string) => {
    clientRef.current?.dispose();
    const client = createRemoteClient(token, {
      onUnauthorized: () => {
        clearStoredRemoteSession();
        clientRef.current?.dispose();
        clientRef.current = null;
        storeRef.current = null;
        setStage({
          kind: "needs-qr",
          hostName,
          reason:
            "This device was disconnected from your computer. Scan a fresh QR code to reconnect.",
        });
      },
      onConnectionChange: (connected) => {
        setReconnecting(!connected);
      },
    });
    clientRef.current = client;
    storeRef.current = createAppStore(client, createLiveStreamStore());
    setStage({ kind: "connected", hostName });
  }, []);

  // Hydrate existing paired session once on mount.
  useEffect(() => {
    if (stage.kind === "connected" && !storeRef.current) {
      const saved = readStoredRemoteSession();
      if (saved) {
        mountRemoteSession(saved.token, saved.hostName || health.hostName);
      } else {
        setStage({ kind: "needs-qr", hostName: health.hostName });
      }
    }
    return () => {
      // Disposing only when component unmounts handled below.
    };
  }, [health.hostName, mountRemoteSession, stage.kind]);

  useEffect(() => {
    return () => {
      clientRef.current?.dispose();
    };
  }, []);

  // Poll desktop approval while awaiting confirmation.
  useEffect(() => {
    if (stage.kind !== "awaiting-approval") return;
    let cancelled = false;

    const tick = async () => {
      try {
        const result = await pollRemotePairing(stage.requestId, stage.pairToken);
        if (cancelled) return;
        if (result.status === "approved") {
          saveStoredRemoteSession({
            token: result.deviceToken,
            hostName: result.hostName,
            deviceId: result.deviceId,
            deviceName: result.deviceName,
          });
          mountRemoteSession(result.deviceToken, result.hostName);
          return;
        }
        if (result.status === "rejected") {
          setStage({
            kind: "needs-qr",
            hostName: stage.hostName,
            reason: "Connection was declined on your computer.",
          });
          return;
        }
        if (result.status === "expired") {
          setStage({
            kind: "needs-qr",
            hostName: stage.hostName,
            reason: "This pairing link expired. Scan a fresh QR code from your computer.",
          });
        }
      } catch {
        // Retry on next interval.
      }
    };

    const timer = window.setInterval(() => {
      void tick();
    }, 1_200);
    void tick();

    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [mountRemoteSession, stage]);

  const handleRequestPair = async () => {
    if (stage.kind !== "ready-to-pair" || busy) return;
    setBusy(true);
    setError(null);
    try {
      const res = await requestRemotePairing(
        stage.pairToken,
        deviceName.trim() || detectedRef.current.deviceName,
        detectedRef.current.platform,
      );
      setStage({
        kind: "awaiting-approval",
        pairToken: stage.pairToken,
        requestId: res.requestId,
        confirmationCode: res.confirmationCode,
        hostName: stage.hostName,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : "Could not connect to host.");
    } finally {
      setBusy(false);
    }
  };

  if (stage.kind === "connected" && storeRef.current) {
    return (
      <div className="relative h-[100dvh] w-screen overflow-hidden">
        {reconnecting && (
          <div
            role="status"
            data-testid="remote-reconnecting-pill"
            className="fixed top-2 right-2 z-50 inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-1 text-[11px] font-medium text-[var(--ds-text-secondary)] ds-border-medium"
          >
            <RefreshCw
              className="h-3 w-3 animate-spin text-[var(--ds-accent)]"
              strokeWidth={1.75}
            />
            <span>Reconnecting…</span>
          </div>
        )}
        <App store={storeRef.current} />
      </div>
    );
  }

  return (
    <main
      data-testid="remote-pairing-screen"
      className="flex min-h-[100dvh] w-screen flex-col items-center justify-center bg-[var(--ds-bg-canvas)] px-5 py-8 text-[var(--ds-text-primary)]"
    >
      <div className="flex w-full max-w-[360px] flex-col items-center rounded-[16px] bg-[var(--ds-bg-elevated)] p-6 text-center ds-modal">
        <div className="mb-4 flex h-11 w-11 items-center justify-center rounded-full bg-[var(--ds-bg-surface)]">
          <SeriLogo className="h-5 w-5 text-[var(--ds-text-primary)]" />
        </div>

        {stage.kind === "ready-to-pair" && (
          <>
            <h1 className="text-[17px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
              Connect to {stage.hostName}
            </h1>
            <p className="mt-1.5 text-[12.5px] leading-relaxed text-[var(--ds-text-secondary)]">
              Access your conversations and projects from this device.
            </p>

            <div className="mt-5 flex w-full flex-col gap-1.5 text-left">
              <label
                htmlFor="remote-pair-device-name"
                className="text-[11px] font-medium text-[var(--ds-text-muted)]"
              >
                Device name
              </label>
              <Input
                id="remote-pair-device-name"
                value={deviceName}
                data-testid="remote-pair-device-name"
                onChange={(e) => setDeviceName(e.target.value)}
                placeholder="My phone"
                className="h-9 text-[13px]"
              />
            </div>

            {error && (
              <p className="mt-3 text-[12px] text-[var(--ds-danger-text)]" role="alert">
                {error}
              </p>
            )}

            <Button
              variant="primary"
              size="md"
              data-testid="remote-pair-connect-btn"
              disabled={busy}
              onClick={() => void handleRequestPair()}
              className="mt-5 w-full justify-center"
            >
              {busy ? (
                <>
                  <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
                  <span>Requesting…</span>
                </>
              ) : (
                <span>Connect</span>
              )}
            </Button>
          </>
        )}

        {stage.kind === "awaiting-approval" && (
          <>
            <div className="mb-2 inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-accent-soft)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--ds-accent)]">
              <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-current" />
              <span>Waiting for confirmation</span>
            </div>
            <h1 className="text-[17px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
              Confirm on {stage.hostName}
            </h1>
            <p className="mt-1.5 text-[12.5px] leading-relaxed text-[var(--ds-text-secondary)]">
              Check that this code matches your computer, then click Allow.
            </p>

            <div
              data-testid="remote-pair-match-code"
              className="mt-5 w-full rounded-[12px] bg-[var(--ds-bg-surface)] py-3.5 font-mono text-[22px] font-semibold tracking-[0.18em] text-[var(--ds-text-primary)]"
            >
              {stage.confirmationCode}
            </div>

            <div className="mt-4 flex items-center gap-1.5 text-[11.5px] text-[var(--ds-text-muted)]">
              <CheckCircle2 className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>You will enter automatically once approved</span>
            </div>
          </>
        )}

        {stage.kind === "needs-qr" && (
          <>
            <h1 className="text-[17px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
              {stage.hostName}
            </h1>
            <p className="mt-2 text-[12.5px] leading-relaxed text-[var(--ds-text-secondary)]">
              {stage.reason ??
                "Open Settings → Devices on your computer and scan the QR code to connect this device."}
            </p>
            <div className="mt-5 flex items-center gap-2 rounded-[10px] bg-[var(--ds-bg-surface)] px-3.5 py-2.5 text-[12px] text-[var(--ds-text-muted)]">
              <Smartphone className="h-4 w-4 shrink-0" strokeWidth={1.5} />
              <span>No account or password needed</span>
            </div>
          </>
        )}
      </div>
    </main>
  );
}

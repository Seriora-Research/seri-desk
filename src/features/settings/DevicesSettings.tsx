import {
  AlertCircle,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Laptop,
  Loader2,
  Pencil,
  QrCode,
  Smartphone,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import type { PairedDeviceRecord_Serialize, RemoteBindMode } from "../../bindings/tauri";
import { Button, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { RelativeTime } from "../../lib/relativeTime";
import { useAppSelector } from "../../stores/appStore";
import { SyncSettingsCard } from "./SyncSettingsCard";

function DeviceIcon({ platform }: { platform: string }) {
  const lower = platform.toLowerCase();
  if (lower.includes("mac") || lower.includes("win") || lower.includes("linux")) {
    return <Laptop className="h-4 w-4 text-[var(--ds-text-muted)]" strokeWidth={1.5} />;
  }
  return <Smartphone className="h-4 w-4 text-[var(--ds-text-muted)]" strokeWidth={1.5} />;
}

function PairedDeviceRow({
  device,
  online,
  onRename,
  onRevoke,
}: {
  device: PairedDeviceRecord_Serialize;
  online: boolean;
  onRename: (deviceId: string, name: string) => Promise<void>;
  onRevoke: (deviceId: string) => Promise<void>;
}) {
  const [editing, setEditing] = useState(false);
  const [nameDraft, setNameDraft] = useState(device.name);
  const [busy, setBusy] = useState(false);

  const commitRename = async () => {
    const trimmed = nameDraft.trim();
    if (!trimmed || trimmed === device.name) {
      setEditing(false);
      setNameDraft(device.name);
      return;
    }
    setBusy(true);
    try {
      await onRename(device.id, trimmed);
      setEditing(false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      data-testid={`paired-device-row-${device.id}`}
      className="flex items-center justify-between gap-3 rounded-[10px] bg-[var(--ds-bg-surface)] px-3.5 py-2.5"
    >
      <div className="flex min-w-0 flex-1 items-center gap-3">
        <div className="relative flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-[var(--ds-bg-recessed)]">
          <DeviceIcon platform={device.platform} />
          <span
            title={online ? "Online" : "Offline"}
            className={`absolute right-0 bottom-0 h-2 w-2 rounded-full ring-2 ring-[var(--ds-bg-surface)] ${
              online ? "bg-[var(--ds-status-green-mid)]" : "bg-[var(--ds-text-muted)]/40"
            }`}
          />
        </div>

        <div className="min-w-0 flex-1">
          {editing ? (
            <div className="flex items-center gap-1.5">
              <Input
                value={nameDraft}
                data-testid={`paired-device-rename-input-${device.id}`}
                onChange={(e) => setNameDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void commitRename();
                  } else if (e.key === "Escape") {
                    setEditing(false);
                    setNameDraft(device.name);
                  }
                }}
                className="h-7 max-w-[200px] text-xs"
                autoFocus
              />
              <button
                type="button"
                aria-label="Save device name"
                disabled={busy}
                onClick={() => void commitRename()}
                className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <Check className="h-3.5 w-3.5" strokeWidth={1.75} />
              </button>
              <button
                type="button"
                aria-label="Cancel rename"
                onClick={() => {
                  setEditing(false);
                  setNameDraft(device.name);
                }}
                className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.75} />
              </button>
            </div>
          ) : (
            <div className="flex items-center gap-1.5">
              <span className="truncate text-[13px] font-medium text-[var(--ds-text-primary)]">
                {device.name}
              </span>
              <button
                type="button"
                aria-label={`Rename ${device.name}`}
                data-testid={`paired-device-rename-btn-${device.id}`}
                onClick={() => {
                  setNameDraft(device.name);
                  setEditing(true);
                }}
                className="ds-focus-ring inline-flex h-5 w-5 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] opacity-65 transition-opacity hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] hover:opacity-100"
              >
                <Pencil className="h-3 w-3" strokeWidth={1.5} />
              </button>
            </div>
          )}

          <div className="mt-0.5 flex items-center gap-1.5 text-[11.5px] text-[var(--ds-text-muted)]">
            <span>{device.platform}</span>
            <span>·</span>
            {online ? (
              <span className="text-[var(--ds-status-green-mid)]">Connected now</span>
            ) : device.lastSeenMs ? (
              <span>
                Last active <RelativeTime timestampMs={device.lastSeenMs} />
              </span>
            ) : (
              <span>Linked</span>
            )}
          </div>
        </div>
      </div>

      <InlineConfirm
        confirmLabel="Disconnect"
        cancelLabel="Keep"
        confirmTestId={`confirm-disconnect-device-${device.id}`}
        onConfirm={() => onRevoke(device.id)}
      >
        {({ arm, disabled }) => (
          <Button
            variant="ghost"
            size="sm"
            data-testid={`disconnect-device-${device.id}`}
            disabled={disabled}
            onClick={arm}
          >
            Disconnect
          </Button>
        )}
      </InlineConfirm>
    </div>
  );
}

export function DevicesSettings() {
  const status = useAppSelector((s) => s.remoteHostStatus);
  const loadRemoteHostStatus = useAppSelector((s) => s.loadRemoteHostStatus);
  const setRemoteHostEnabled = useAppSelector((s) => s.setRemoteHostEnabled);
  const updateRemoteHostConfig = useAppSelector((s) => s.updateRemoteHostConfig);
  const startRemotePairing = useAppSelector((s) => s.startRemotePairing);
  const cancelRemotePairing = useAppSelector((s) => s.cancelRemotePairing);
  const confirmRemotePairing = useAppSelector((s) => s.confirmRemotePairing);
  const rejectRemotePairing = useAppSelector((s) => s.rejectRemotePairing);
  const renamePairedDevice = useAppSelector((s) => s.renamePairedDevice);
  const revokePairedDevice = useAppSelector((s) => s.revokePairedDevice);

  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const [copiedLink, setCopiedLink] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);

  const [hostNameDraft, setHostNameDraft] = useState("");
  const [bindModeDraft, setBindModeDraft] = useState<RemoteBindMode>("lan");
  const [portDraft, setPortDraft] = useState("47892");
  const [publicUrlDraft, setPublicUrlDraft] = useState("");

  useEffect(() => {
    void loadRemoteHostStatus().catch((err) => {
      setLocalError(formatError(err));
    });
  }, [loadRemoteHostStatus]);

  useEffect(() => {
    if (!status) return;
    setHostNameDraft(status.config.hostName);
    setBindModeDraft(status.config.bindMode);
    setPortDraft(String(status.config.port));
    setPublicUrlDraft(status.config.publicBaseUrl ?? "");
  }, [status]);

  const handleLinkPhone = async () => {
    setBusyKey("pair");
    setLocalError(null);
    try {
      await startRemotePairing();
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleCancelPairing = async () => {
    setBusyKey("cancel-pair");
    setLocalError(null);
    try {
      await cancelRemotePairing();
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleApprovePending = async (requestId: string) => {
    setBusyKey(`approve:${requestId}`);
    setLocalError(null);
    try {
      await confirmRemotePairing(requestId);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleDeclinePending = async (requestId: string) => {
    setBusyKey(`decline:${requestId}`);
    setLocalError(null);
    try {
      await rejectRemotePairing(requestId);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleCopyPairUrl = async (url: string) => {
    try {
      await navigator.clipboard.writeText(url);
      setCopiedLink(true);
      window.setTimeout(() => setCopiedLink(false), 1_800);
    } catch {
      setLocalError("Could not copy link to clipboard.");
    }
  };

  const handleToggleEnabled = async () => {
    if (!status) return;
    setBusyKey("toggle");
    setLocalError(null);
    try {
      await setRemoteHostEnabled(!status.config.enabled);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleSaveAdvanced = async () => {
    const parsedPort = Number.parseInt(portDraft.trim(), 10);
    if (!Number.isFinite(parsedPort) || parsedPort < 1024 || parsedPort > 65535) {
      setLocalError("Port must be a number between 1024 and 65535.");
      return;
    }
    setBusyKey("save-advanced");
    setLocalError(null);
    try {
      await updateRemoteHostConfig({
        hostName: hostNameDraft.trim(),
        bindMode: bindModeDraft,
        port: parsedPort,
        publicBaseUrl: publicUrlDraft.trim(),
      });
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const activePairing = status?.activePairing ?? null;
  const pendingPairings = status?.pendingPairings ?? [];
  const pairedDevices = status?.pairedDevices ?? [];
  const onlineSet = new Set(status?.onlineDeviceIds ?? []);
  const isRunning = Boolean(status?.running);

  return (
    <section data-testid="devices-settings" className="flex flex-col gap-6">
      {(localError || status?.lastError) && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[8px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError ?? status?.lastError}</span>
        </div>
      )}

      {/* Clean single-action hero row */}
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-[12px] bg-[var(--ds-bg-surface)] px-4 py-4">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span
              data-testid="remote-host-status-dot"
              className={`h-2 w-2 rounded-full ${
                isRunning ? "bg-[var(--ds-status-green-mid)]" : "bg-[var(--ds-text-muted)]/45"
              }`}
            />
            <h4 className="text-[13.5px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              {status?.config.hostName ?? "This computer"}
            </h4>
            <span className="text-[11.5px] text-[var(--ds-text-muted)]">
              {isRunning ? "Ready for mobile" : "Off"}
            </span>
          </div>
          <p className="mt-1 text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
            Use Seri from your phone over Wi-Fi or Tailscale. Everything stays on this computer.
          </p>
        </div>

        {!activePairing && (
          <Button
            variant="primary"
            size="sm"
            data-testid="link-phone-btn"
            disabled={busyKey === "pair"}
            onClick={() => void handleLinkPhone()}
          >
            {busyKey === "pair" ? (
              <>
                <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
                <span>Preparing…</span>
              </>
            ) : (
              <>
                <QrCode className="h-3.5 w-3.5" strokeWidth={1.6} />
                <span>Link a phone</span>
              </>
            )}
          </Button>
        )}
      </div>

      {/* Live pending confirmation banners */}
      {pendingPairings.length > 0 && (
        <div className="flex flex-col gap-2">
          {pendingPairings.map((pending) => (
            <div
              key={pending.requestId}
              data-testid={`pending-pairing-${pending.requestId}`}
              className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] bg-[var(--ds-accent-soft)] px-4 py-3"
            >
              <div className="min-w-0">
                <div className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                  {pending.deviceName} wants to connect
                </div>
                <div className="mt-0.5 flex items-center gap-2 text-[11.5px] text-[var(--ds-text-secondary)]">
                  <span>{pending.platform}</span>
                  <span>·</span>
                  <span>
                    Code{" "}
                    <strong className="font-mono text-[var(--ds-text-primary)]">
                      {pending.confirmationCode}
                    </strong>
                  </span>
                </div>
              </div>
              <div className="flex items-center gap-2">
                <Button
                  variant="ghost"
                  size="sm"
                  data-testid={`decline-pairing-${pending.requestId}`}
                  disabled={busyKey !== null}
                  onClick={() => void handleDeclinePending(pending.requestId)}
                >
                  Decline
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  data-testid={`approve-pairing-${pending.requestId}`}
                  disabled={busyKey !== null}
                  onClick={() => void handleApprovePending(pending.requestId)}
                >
                  Allow
                </Button>
              </div>
            </div>
          ))}
        </div>
      )}

      {/* Active QR pairing card */}
      {activePairing && (
        <div
          data-testid="remote-pairing-qr-card"
          className="flex flex-col items-center gap-4 rounded-[12px] bg-[var(--ds-bg-surface)] px-5 py-5 text-center"
        >
          <div
            data-testid="remote-pairing-qr-svg"
            className="h-44 w-44 rounded-[14px] bg-white p-3 text-[#181715] ds-border-small [&>svg]:h-full [&>svg]:w-full"
            // QR SVG is generated locally in Rust from a sanitized pairing URL.
            // biome-ignore lint/security/noDangerouslySetInnerHtml: local Rust-generated SVG
            dangerouslySetInnerHTML={{ __html: activePairing.qrSvg }}
          />

          <div className="flex flex-col items-center gap-1">
            <p className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Scan with your phone&rsquo;s camera
            </p>
            <p className="text-[12px] text-[var(--ds-text-secondary)]">
              Confirmation code:{" "}
              <span
                data-testid="remote-pairing-code"
                className="font-mono font-semibold tracking-[0.12em] text-[var(--ds-text-primary)]"
              >
                {activePairing.confirmationCode}
              </span>
            </p>
            {activePairing.pairUrl.startsWith("http://") && (
              <p
                data-testid="remote-pairing-lan-hint"
                className="mt-1 max-w-[340px] text-[11px] leading-relaxed text-[var(--ds-text-muted)]"
              >
                Works on the same Wi-Fi. For 4G/5G and installing Seri as an app, add an HTTPS URL
                (e.g. Tailscale Serve) in Advanced.
              </p>
            )}
          </div>

          <div className="flex items-center gap-2">
            <Button
              variant="secondary"
              size="sm"
              data-testid="copy-pair-link-btn"
              onClick={() => void handleCopyPairUrl(activePairing.pairUrl)}
            >
              {copiedLink ? (
                <>
                  <Check className="h-3.5 w-3.5" strokeWidth={1.75} />
                  <span>Copied</span>
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5" strokeWidth={1.5} />
                  <span>Copy link</span>
                </>
              )}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              data-testid="cancel-pairing-btn"
              disabled={busyKey === "cancel-pair"}
              onClick={() => void handleCancelPairing()}
            >
              Cancel
            </Button>
          </div>
        </div>
      )}

      {/* Linked devices list */}
      <div className="flex flex-col gap-2.5">
        <div className="flex items-center justify-between">
          <h4 className="text-[12px] font-medium text-[var(--ds-text-muted)]">
            Linked devices {pairedDevices.length > 0 ? `(${pairedDevices.length})` : ""}
          </h4>
        </div>

        {pairedDevices.length === 0 ? (
          <div
            data-testid="no-paired-devices"
            className="rounded-[10px] bg-[var(--ds-bg-surface)] px-4 py-5 text-center text-[12px] text-[var(--ds-text-muted)]"
          >
            No devices linked yet. Click{" "}
            <span className="text-[var(--ds-text-primary)]">Link a phone</span> to connect your
            phone in one step.
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            {pairedDevices.map((device) => (
              <PairedDeviceRow
                key={device.id}
                device={device}
                online={onlineSet.has(device.id)}
                onRename={async (id, name) => {
                  setLocalError(null);
                  try {
                    await renamePairedDevice(id, name);
                  } catch (err) {
                    setLocalError(formatError(err));
                  }
                }}
                onRevoke={async (id) => {
                  setLocalError(null);
                  try {
                    await revokePairedDevice(id);
                  } catch (err) {
                    setLocalError(formatError(err));
                  }
                }}
              />
            ))}
          </div>
        )}
      </div>

      {/* Sync across computers */}
      <SyncSettingsCard />

      {/* Quiet collapsed Advanced disclosure */}
      <div className="pt-1">
        <button
          type="button"
          data-testid="devices-advanced-toggle"
          aria-expanded={advancedOpen}
          onClick={() => setAdvancedOpen((prev) => !prev)}
          className="ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] px-1 py-1 text-[12px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
        >
          {advancedOpen ? (
            <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.6} />
          ) : (
            <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
          )}
          <span>Advanced</span>
        </button>

        {advancedOpen && status && (
          <div
            data-testid="devices-advanced-panel"
            className="mt-2.5 flex flex-col gap-4 rounded-[12px] bg-[var(--ds-bg-surface)] p-4"
          >
            <div className="flex items-center justify-between gap-3">
              <div>
                <div className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                  Remote access
                </div>
                <div className="text-[11.5px] text-[var(--ds-text-muted)]">
                  Turn off completely to stop accepting connections from linked devices.
                </div>
              </div>
              <Button
                variant="secondary"
                size="sm"
                data-testid="toggle-remote-host-btn"
                disabled={busyKey === "toggle"}
                onClick={() => void handleToggleEnabled()}
              >
                {status.config.enabled ? "Turn off" : "Turn on"}
              </Button>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div className="flex flex-col gap-1">
                <label
                  htmlFor="remote-host-name-input"
                  className="text-[11.5px] text-[var(--ds-text-secondary)]"
                >
                  Computer name
                </label>
                <Input
                  id="remote-host-name-input"
                  value={hostNameDraft}
                  data-testid="remote-host-name-input"
                  onChange={(e) => setHostNameDraft(e.target.value)}
                  className="h-8 text-xs"
                />
              </div>

              <div className="flex flex-col gap-1">
                <label
                  htmlFor="remote-host-port-input"
                  className="text-[11.5px] text-[var(--ds-text-secondary)]"
                >
                  Port
                </label>
                <Input
                  id="remote-host-port-input"
                  value={portDraft}
                  data-testid="remote-host-port-input"
                  onChange={(e) => setPortDraft(e.target.value)}
                  className="h-8 font-mono text-xs"
                />
              </div>
            </div>

            <div className="flex flex-col gap-1.5">
              <span className="text-[11.5px] text-[var(--ds-text-secondary)]">Network</span>
              <div className="inline-flex w-fit rounded-[8px] bg-[var(--ds-bg-recessed)] p-0.5">
                <button
                  type="button"
                  onClick={() => setBindModeDraft("lan")}
                  className={`rounded-[6px] px-3 py-1 text-[12px] transition-colors ${
                    bindModeDraft === "lan"
                      ? "bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                      : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                  }`}
                >
                  Wi-Fi &amp; Tailscale
                </button>
                <button
                  type="button"
                  onClick={() => setBindModeDraft("loopback")}
                  className={`rounded-[6px] px-3 py-1 text-[12px] transition-colors ${
                    bindModeDraft === "loopback"
                      ? "bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                      : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                  }`}
                >
                  This computer only
                </button>
              </div>
            </div>

            <div className="flex flex-col gap-1">
              <label
                htmlFor="remote-host-public-url-input"
                className="text-[11.5px] text-[var(--ds-text-secondary)]"
              >
                Custom address (optional, e.g. Tailscale HTTPS URL)
              </label>
              <Input
                id="remote-host-public-url-input"
                value={publicUrlDraft}
                data-testid="remote-host-public-url-input"
                placeholder="https://my-mac.tail123.ts.net"
                onChange={(e) => setPublicUrlDraft(e.target.value)}
                className="h-8 text-xs"
              />
            </div>

            <div className="flex items-center justify-end">
              <Button
                variant="secondary"
                size="sm"
                data-testid="save-remote-advanced-btn"
                disabled={busyKey === "save-advanced"}
                onClick={() => void handleSaveAdvanced()}
              >
                {busyKey === "save-advanced" ? "Saving…" : "Save changes"}
              </Button>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}

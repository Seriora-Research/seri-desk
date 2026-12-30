import {
  AlertCircle,
  Check,
  ChevronDown,
  ChevronRight,
  Cloud,
  Copy,
  FolderOpen,
  KeyRound,
  Laptop,
  Link2,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { useEffect, useState } from "react";
import { Button, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { RelativeTime } from "../../lib/relativeTime";
import {
  attachRemoteHost,
  listSavedRemoteHosts,
  removeSavedRemoteHost,
  type SavedRemoteHost,
  startHostLinkFromPairUrl,
} from "../../lib/remoteHosts";
import { useAppSelector } from "../../stores/appStore";

interface PendingJoinTarget {
  kind: "folder" | "google-drive" | "s3" | "web-dav";
  label: string;
  folderPath?: string;
}

function parseExistingVaultError(message: string): { isExisting: boolean; cleanMessage: string } {
  if (message.startsWith("EXISTING_VAULT:")) {
    const parts = message.split(":");
    return {
      isExisting: true,
      cleanMessage: parts.slice(2).join(":").trim() || "Enter your recovery key to connect.",
    };
  }
  return { isExisting: false, cleanMessage: message };
}

export function SyncSettingsCard() {
  const syncStatus = useAppSelector((s) => s.syncStatus);
  const loadSyncStatus = useAppSelector((s) => s.loadSyncStatus);
  const pickFolders = useAppSelector((s) => s.pickFolders);
  const probeSyncFolder = useAppSelector((s) => s.probeSyncFolder);
  const configureSyncFolder = useAppSelector((s) => s.configureSyncFolder);
  const configureSyncGoogleDrive = useAppSelector((s) => s.configureSyncGoogleDrive);
  const cancelSyncGoogleDriveAuth = useAppSelector((s) => s.cancelSyncGoogleDriveAuth);
  const configureSyncS3 = useAppSelector((s) => s.configureSyncS3);
  const configureSyncWebdav = useAppSelector((s) => s.configureSyncWebdav);
  const disableSync = useAppSelector((s) => s.disableSync);
  const runSyncNow = useAppSelector((s) => s.runSyncNow);
  const getSyncRecoveryCode = useAppSelector((s) => s.getSyncRecoveryCode);
  const trustedP2pPeers = useAppSelector((s) => s.trustedP2pPeers);
  const computerPairingInvite = useAppSelector((s) => s.computerPairingInvite);
  const startComputerPairing = useAppSelector((s) => s.startComputerPairing);
  const cancelComputerPairing = useAppSelector((s) => s.cancelComputerPairing);
  const pairWithComputer = useAppSelector((s) => s.pairWithComputer);
  const loadTrustedP2pPeers = useAppSelector((s) => s.loadTrustedP2pPeers);
  const removeTrustedP2pPeer = useAppSelector((s) => s.removeTrustedP2pPeer);

  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [freshRecoveryCode, setFreshRecoveryCode] = useState<string | null>(null);
  const [revealedKey, setRevealedKey] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState(false);

  const [p2pPanelOpen, setP2pPanelOpen] = useState(false);
  const [p2pTab, setP2pTab] = useState<"share" | "enter">("share");
  const [p2pCodeDraft, setP2pCodeDraft] = useState("");
  const [copiedPeerCode, setCopiedPeerCode] = useState(false);

  const [savedHosts, setSavedHosts] = useState<SavedRemoteHost[]>(() => listSavedRemoteHosts());
  const [hostPairUrlDraft, setHostPairUrlDraft] = useState("");
  const [hostPendingCode, setHostPendingCode] = useState<string | null>(null);

  const [pendingJoin, setPendingJoin] = useState<PendingJoinTarget | null>(null);
  const [recoveryKeyDraft, setRecoveryKeyDraft] = useState("");

  const [moreOpen, setMoreOpen] = useState(false);
  const [manageOpen, setManageOpen] = useState(false);
  const [customTab, setCustomTab] = useState<"s3" | "web-dav" | "host">("s3");

  const [s3Endpoint, setS3Endpoint] = useState("");
  const [s3Bucket, setS3Bucket] = useState("");
  const [s3Region, setS3Region] = useState("auto");
  const [s3AccessKey, setS3AccessKey] = useState("");
  const [s3SecretKey, setS3SecretKey] = useState("");

  const [davUrl, setDavUrl] = useState("");
  const [davUsername, setDavUsername] = useState("");
  const [davPassword, setDavPassword] = useState("");

  useEffect(() => {
    void loadSyncStatus().catch((err) => {
      setError(formatError(err));
    });
    void loadTrustedP2pPeers().catch(() => {});
  }, [loadSyncStatus, loadTrustedP2pPeers]);

  const handleOpenComputerLink = async () => {
    setError(null);
    setNotice(null);
    setP2pPanelOpen(true);
    setP2pTab("share");
    if (!computerPairingInvite) {
      setBusyKey("p2p-start");
      try {
        await startComputerPairing();
      } catch (err) {
        setError(formatError(err));
      } finally {
        setBusyKey(null);
      }
    }
  };

  const handleCloseComputerLink = async () => {
    setP2pPanelOpen(false);
    setP2pCodeDraft("");
    if (computerPairingInvite) {
      await cancelComputerPairing().catch(() => {});
    }
  };

  const handleCopyPeerCode = async (code: string) => {
    try {
      await navigator.clipboard.writeText(code);
      setCopiedPeerCode(true);
      window.setTimeout(() => setCopiedPeerCode(false), 1_800);
    } catch {
      setError("Could not copy pairing code.");
    }
  };

  const handlePairWithComputer = async () => {
    const trimmed = p2pCodeDraft.trim();
    if (!trimmed) return;
    setBusyKey("p2p-join");
    setError(null);
    setNotice(null);
    try {
      await pairWithComputer(trimmed);
      setP2pPanelOpen(false);
      setP2pCodeDraft("");
      setNotice("Computer linked and synced.");
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleLinkRemoteHost = async () => {
    const raw = hostPairUrlDraft.trim();
    if (!raw) return;
    setBusyKey("link-host");
    setError(null);
    setNotice(null);
    setHostPendingCode(null);
    try {
      const host = await startHostLinkFromPairUrl(raw, syncStatus?.deviceName || "Laptop", (code) =>
        setHostPendingCode(code),
      );
      setSavedHosts(listSavedRemoteHosts());
      setHostPairUrlDraft("");
      setHostPendingCode(null);
      setNotice(`Linked live host ${host.hostName}.`);
    } catch (err) {
      setError(formatError(err));
      setHostPendingCode(null);
    } finally {
      setBusyKey(null);
    }
  };

  const handleCopyKey = async (value: string) => {
    try {
      await navigator.clipboard.writeText(value);
      setCopiedKey(true);
      window.setTimeout(() => setCopiedKey(false), 1_800);
    } catch {
      setError("Could not copy recovery key to clipboard.");
    }
  };

  const handleChooseSyncedFolder = async () => {
    setError(null);
    setNotice(null);
    const picked = await pickFolders();
    const chosen = picked[0];
    if (!chosen) return;

    setBusyKey("folder");
    try {
      const probe = await probeSyncFolder(chosen);
      if (probe.existingVaultId && syncStatus?.vaultId !== probe.existingVaultId) {
        setPendingJoin({
          kind: "folder",
          label: probe.folderName,
          folderPath: probe.path,
        });
        setRecoveryKeyDraft("");
        return;
      }
      const res = await configureSyncFolder({ folderPath: probe.path });
      setPendingJoin(null);
      setManageOpen(false);
      if (res.createdRecoveryCode) {
        setFreshRecoveryCode(res.createdRecoveryCode);
      } else {
        setNotice(`Synced with ${probe.folderName}.`);
      }
    } catch (err) {
      const parsed = parseExistingVaultError(formatError(err));
      if (parsed.isExisting) {
        setPendingJoin({
          kind: "folder",
          label: chosen.split(/[\\/]+/).pop() || chosen,
          folderPath: chosen,
        });
        setRecoveryKeyDraft("");
      } else {
        setError(parsed.cleanMessage);
      }
    } finally {
      setBusyKey(null);
    }
  };

  const handleGoogleDrive = async (recoveryCode?: string) => {
    setError(null);
    setNotice(null);
    setBusyKey("google-drive");
    try {
      const res = await configureSyncGoogleDrive({
        recoveryCode: recoveryCode ?? null,
      });
      setPendingJoin(null);
      setRecoveryKeyDraft("");
      if (res.createdRecoveryCode) {
        setFreshRecoveryCode(res.createdRecoveryCode);
      } else {
        setNotice("Connected to Google Drive.");
      }
    } catch (err) {
      const parsed = parseExistingVaultError(formatError(err));
      if (parsed.isExisting) {
        setPendingJoin({ kind: "google-drive", label: "Google Drive" });
        setRecoveryKeyDraft("");
      } else {
        setError(parsed.cleanMessage);
      }
    } finally {
      setBusyKey(null);
    }
  };

  const handleConnectS3 = async (recoveryCode?: string) => {
    setError(null);
    setNotice(null);
    setBusyKey("s3");
    try {
      const res = await configureSyncS3({
        endpoint: s3Endpoint.trim(),
        bucket: s3Bucket.trim(),
        region: s3Region.trim() || "auto",
        accessKeyId: s3AccessKey.trim(),
        secretAccessKey: s3SecretKey.trim(),
        recoveryCode: recoveryCode ?? null,
      });
      setPendingJoin(null);
      setRecoveryKeyDraft("");
      setMoreOpen(false);
      if (res.createdRecoveryCode) {
        setFreshRecoveryCode(res.createdRecoveryCode);
      } else {
        setNotice(`Connected to S3 · ${s3Bucket.trim()}.`);
      }
    } catch (err) {
      const parsed = parseExistingVaultError(formatError(err));
      if (parsed.isExisting) {
        setPendingJoin({ kind: "s3", label: `S3 · ${s3Bucket.trim()}` });
        setRecoveryKeyDraft("");
      } else {
        setError(parsed.cleanMessage);
      }
    } finally {
      setBusyKey(null);
    }
  };

  const handleConnectWebDav = async (recoveryCode?: string) => {
    setError(null);
    setNotice(null);
    setBusyKey("web-dav");
    try {
      const res = await configureSyncWebdav({
        baseUrl: davUrl.trim(),
        username: davUsername.trim(),
        password: davPassword,
        recoveryCode: recoveryCode ?? null,
      });
      setPendingJoin(null);
      setRecoveryKeyDraft("");
      setMoreOpen(false);
      if (res.createdRecoveryCode) {
        setFreshRecoveryCode(res.createdRecoveryCode);
      } else {
        setNotice("Connected to WebDAV.");
      }
    } catch (err) {
      const parsed = parseExistingVaultError(formatError(err));
      if (parsed.isExisting) {
        setPendingJoin({ kind: "web-dav", label: "WebDAV" });
        setRecoveryKeyDraft("");
      } else {
        setError(parsed.cleanMessage);
      }
    } finally {
      setBusyKey(null);
    }
  };

  const handleConfirmPendingJoin = async () => {
    if (!pendingJoin) return;
    const code = recoveryKeyDraft.trim();
    if (!code) {
      setError("Paste the recovery key from your first computer.");
      return;
    }
    if (pendingJoin.kind === "folder" && pendingJoin.folderPath) {
      setBusyKey("join");
      setError(null);
      try {
        await configureSyncFolder({
          folderPath: pendingJoin.folderPath,
          recoveryCode: code,
        });
        setPendingJoin(null);
        setRecoveryKeyDraft("");
        setNotice(`Connected to ${pendingJoin.label}.`);
      } catch (err) {
        setError(formatError(err));
      } finally {
        setBusyKey(null);
      }
      return;
    }
    if (pendingJoin.kind === "google-drive") {
      await handleGoogleDrive(code);
    } else if (pendingJoin.kind === "s3") {
      await handleConnectS3(code);
    } else if (pendingJoin.kind === "web-dav") {
      await handleConnectWebDav(code);
    }
  };

  const handleSyncNow = async () => {
    setBusyKey("sync-now");
    setError(null);
    setNotice(null);
    try {
      const report = await runSyncNow();
      if (report.pulledSegments > 0 || report.pushedSegment) {
        setNotice("Everything is up to date.");
      } else {
        setNotice("Already up to date.");
      }
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleRevealRecoveryKey = async () => {
    if (revealedKey) {
      setRevealedKey(null);
      return;
    }
    setBusyKey("reveal");
    setError(null);
    try {
      const code = await getSyncRecoveryCode();
      setRevealedKey(code);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleDisableSync = async () => {
    setBusyKey("disable");
    setError(null);
    setNotice(null);
    try {
      await disableSync();
      setFreshRecoveryCode(null);
      setRevealedKey(null);
      setManageOpen(false);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const isConfigured = Boolean(syncStatus?.configured);

  return (
    <div data-testid="sync-settings-section" className="flex flex-col gap-3">
      <h4 className="text-[12px] font-medium text-[var(--ds-text-muted)]">Sync across computers</h4>

      {(error || syncStatus?.lastError) && (
        <div
          role="alert"
          data-testid="sync-error-banner"
          className="flex items-center gap-2 rounded-[8px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{error ?? syncStatus?.lastError}</span>
        </div>
      )}

      {notice && !error && (
        <div
          data-testid="sync-notice-banner"
          className="flex items-center gap-2 rounded-[8px] bg-[var(--ds-bg-surface)] px-3 py-2 text-xs text-[var(--ds-text-secondary)]"
        >
          <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]" />
          <span>{notice}</span>
        </div>
      )}

      {/* Newly created recovery key card */}
      {freshRecoveryCode && (
        <div
          data-testid="sync-recovery-key-card"
          className="flex flex-col gap-2.5 rounded-[12px] bg-[var(--ds-accent-soft)] px-4 py-3.5"
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-[var(--ds-text-primary)]">
              <KeyRound className="h-3.5 w-3.5" strokeWidth={1.6} />
              <span>Save your recovery key</span>
            </div>
            <button
              type="button"
              onClick={() => setFreshRecoveryCode(null)}
              className="text-[11px] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
            >
              Done
            </button>
          </div>
          <p className="text-[11.5px] leading-relaxed text-[var(--ds-text-secondary)]">
            Your chats and memory are encrypted before leaving this computer. You&rsquo;ll need this
            key once when linking your laptop or Mac Mini.
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <code
              data-testid="sync-recovery-key-value"
              className="min-w-0 flex-1 break-all rounded-[8px] bg-[var(--ds-bg-surface)] px-2.5 py-1.5 font-mono text-[11px] text-[var(--ds-text-primary)]"
            >
              {freshRecoveryCode}
            </code>
            <Button
              variant="secondary"
              size="sm"
              data-testid="copy-sync-recovery-key-btn"
              onClick={() => void handleCopyKey(freshRecoveryCode)}
            >
              {copiedKey ? (
                <>
                  <Check className="h-3.5 w-3.5" strokeWidth={1.75} />
                  <span>Copied</span>
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5" strokeWidth={1.5} />
                  <span>Copy key</span>
                </>
              )}
            </Button>
          </div>
        </div>
      )}

      {/* Existing vault join prompt (1 field, zero Vault ID friction) */}
      {pendingJoin && (
        <div
          data-testid="sync-join-vault-card"
          className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4"
        >
          <div>
            <div className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Connect to existing sync in {pendingJoin.label}
            </div>
            <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-secondary)]">
              Enter the recovery key from your first computer to decrypt your chats and memory here.
            </p>
          </div>
          <div className="flex flex-col gap-1">
            <label
              htmlFor="sync-join-recovery-key"
              className="text-[11.5px] text-[var(--ds-text-secondary)]"
            >
              Recovery key
            </label>
            <Input
              id="sync-join-recovery-key"
              data-testid="sync-join-recovery-key-input"
              value={recoveryKeyDraft}
              onChange={(e) => setRecoveryKeyDraft(e.target.value)}
              placeholder="SERI-XXXX-XXXX-..."
              className="h-8 font-mono text-xs"
              autoFocus
            />
          </div>
          <div className="flex items-center justify-end gap-2">
            <Button
              variant="ghost"
              size="sm"
              onClick={() => {
                setPendingJoin(null);
                setRecoveryKeyDraft("");
              }}
            >
              Cancel
            </Button>
            <Button
              variant="primary"
              size="sm"
              data-testid="sync-join-connect-btn"
              disabled={busyKey !== null || recoveryKeyDraft.trim().length === 0}
              onClick={() => void handleConfirmPendingJoin()}
            >
              {busyKey ? (
                <>
                  <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
                  <span>Connecting…</span>
                </>
              ) : (
                <span>Connect</span>
              )}
            </Button>
          </div>
        </div>
      )}

      {isConfigured && syncStatus ? (
        <div
          data-testid="sync-active-card"
          className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] px-4 py-4"
        >
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <span className="h-2 w-2 rounded-full bg-[var(--ds-status-green-mid)]" />
                <span className="truncate text-[13px] font-medium text-[var(--ds-text-primary)]">
                  {syncStatus.transportLabel ?? "Encrypted sync"}
                </span>
              </div>
              <div className="mt-0.5 text-[11.5px] text-[var(--ds-text-muted)]">
                {syncStatus.lastSyncAtMs ? (
                  <>
                    Encrypted · Last synced <RelativeTime timestampMs={syncStatus.lastSyncAtMs} />
                  </>
                ) : (
                  "Encrypted end-to-end"
                )}
              </div>
            </div>

            <div className="flex items-center gap-2">
              <Button
                variant="ghost"
                size="sm"
                data-testid="link-another-computer-active-btn"
                disabled={busyKey !== null}
                onClick={() => void handleOpenComputerLink()}
              >
                <Laptop className="h-3.5 w-3.5" strokeWidth={1.6} />
                <span>Link computer</span>
              </Button>
              <Button
                variant="secondary"
                size="sm"
                data-testid="sync-now-btn"
                disabled={busyKey === "sync-now"}
                onClick={() => void handleSyncNow()}
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${busyKey === "sync-now" ? "animate-spin" : ""}`}
                  strokeWidth={1.6}
                />
                <span>{busyKey === "sync-now" ? "Syncing…" : "Sync now"}</span>
              </Button>
            </div>
          </div>

          <div className="pt-0.5">
            <button
              type="button"
              data-testid="sync-manage-toggle"
              aria-expanded={manageOpen}
              onClick={() => setManageOpen((prev) => !prev)}
              className="ds-focus-ring inline-flex items-center gap-1 rounded-[6px] text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
            >
              {manageOpen ? (
                <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.6} />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
              )}
              <span>Manage sync</span>
            </button>

            {manageOpen && (
              <div
                data-testid="sync-manage-panel"
                className="mt-3 flex flex-col gap-3 rounded-[10px] bg-[var(--ds-bg-recessed)] p-3.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="text-[12px] text-[var(--ds-text-secondary)]">
                    Recovery key for linking another computer
                  </div>
                  <Button
                    variant="ghost"
                    size="sm"
                    data-testid="reveal-sync-key-btn"
                    disabled={busyKey === "reveal"}
                    onClick={() => void handleRevealRecoveryKey()}
                  >
                    <KeyRound className="h-3.5 w-3.5" strokeWidth={1.5} />
                    <span>{revealedKey ? "Hide key" : "Show recovery key"}</span>
                  </Button>
                </div>

                {revealedKey && (
                  <div className="flex flex-wrap items-center gap-2">
                    <code
                      data-testid="revealed-sync-key-value"
                      className="min-w-0 flex-1 break-all rounded-[8px] bg-[var(--ds-bg-surface)] px-2.5 py-1.5 font-mono text-[11px] text-[var(--ds-text-primary)]"
                    >
                      {revealedKey}
                    </code>
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() => void handleCopyKey(revealedKey)}
                    >
                      {copiedKey ? "Copied" : "Copy"}
                    </Button>
                  </div>
                )}

                <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={busyKey !== null}
                    onClick={() => void handleChooseSyncedFolder()}
                  >
                    <FolderOpen className="h-3.5 w-3.5" strokeWidth={1.5} />
                    <span>Switch folder</span>
                  </Button>

                  <InlineConfirm
                    confirmLabel="Turn off"
                    cancelLabel="Keep"
                    confirmTestId="confirm-disable-sync-btn"
                    onConfirm={handleDisableSync}
                  >
                    {({ arm, disabled }) => (
                      <Button
                        variant="ghost"
                        size="sm"
                        data-testid="disable-sync-btn"
                        disabled={disabled || busyKey === "disable"}
                        onClick={arm}
                      >
                        Turn off sync
                      </Button>
                    )}
                  </InlineConfirm>
                </div>
              </div>
            )}
          </div>
        </div>
      ) : (
        <div
          data-testid="sync-setup-card"
          className="flex flex-col gap-3.5 rounded-[12px] bg-[var(--ds-bg-surface)] px-4 py-4"
        >
          <div className="min-w-0">
            <div className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Keep chats &amp; memory in sync
            </div>
            <p className="mt-1 text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
              Use your own synced folder (iCloud, Google Drive, OneDrive, or Syncthing) or cloud
              storage. Encrypted end-to-end before leaving this computer.
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="primary"
              size="sm"
              data-testid="choose-sync-folder-btn"
              disabled={busyKey !== null}
              onClick={() => void handleChooseSyncedFolder()}
            >
              {busyKey === "folder" ? (
                <>
                  <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
                  <span>Connecting…</span>
                </>
              ) : (
                <>
                  <FolderOpen className="h-3.5 w-3.5" strokeWidth={1.6} />
                  <span>Choose synced folder</span>
                </>
              )}
            </Button>

            <Button
              variant="secondary"
              size="sm"
              data-testid="link-computer-p2p-btn"
              disabled={busyKey !== null}
              onClick={() => void handleOpenComputerLink()}
            >
              <Laptop className="h-3.5 w-3.5" strokeWidth={1.6} />
              <span>Link another computer</span>
            </Button>

            {busyKey === "google-drive" ? (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => void cancelSyncGoogleDriveAuth()}
              >
                <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
                <span>Cancel sign-in</span>
              </Button>
            ) : (
              <Button
                variant="secondary"
                size="sm"
                data-testid="connect-sync-google-drive-btn"
                disabled={busyKey !== null}
                onClick={() => void handleGoogleDrive()}
              >
                <Cloud className="h-3.5 w-3.5" strokeWidth={1.6} />
                <span>Google Drive</span>
              </Button>
            )}
          </div>

          <div>
            <button
              type="button"
              data-testid="sync-more-options-toggle"
              aria-expanded={moreOpen}
              onClick={() => setMoreOpen((prev) => !prev)}
              className="ds-focus-ring inline-flex items-center gap-1 rounded-[6px] text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
            >
              {moreOpen ? (
                <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.6} />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
              )}
              <span>More storage options</span>
            </button>

            {moreOpen && (
              <div
                data-testid="sync-more-options-panel"
                className="mt-3 flex flex-col gap-3 rounded-[10px] bg-[var(--ds-bg-recessed)] p-3.5"
              >
                <div className="inline-flex w-fit rounded-[8px] bg-[var(--ds-bg-surface)] p-0.5">
                  <button
                    type="button"
                    onClick={() => setCustomTab("s3")}
                    className={`rounded-[6px] px-3 py-1 text-[11.5px] transition-colors ${
                      customTab === "s3"
                        ? "bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                        : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                    }`}
                  >
                    S3 / Cloudflare R2
                  </button>
                  <button
                    type="button"
                    onClick={() => setCustomTab("web-dav")}
                    className={`rounded-[6px] px-3 py-1 text-[11.5px] transition-colors ${
                      customTab === "web-dav"
                        ? "bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                        : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                    }`}
                  >
                    WebDAV / Nextcloud
                  </button>
                  <button
                    type="button"
                    data-testid="sync-tab-remote-host"
                    onClick={() => setCustomTab("host")}
                    className={`rounded-[6px] px-3 py-1 text-[11.5px] transition-colors ${
                      customTab === "host"
                        ? "bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                        : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                    }`}
                  >
                    Always-on host
                  </button>
                </div>

                {customTab === "s3" ? (
                  <div className="flex flex-col gap-2.5">
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                      <div className="flex flex-col gap-1">
                        <label
                          htmlFor="sync-s3-endpoint"
                          className="text-[11px] text-[var(--ds-text-secondary)]"
                        >
                          Endpoint URL
                        </label>
                        <Input
                          id="sync-s3-endpoint"
                          value={s3Endpoint}
                          onChange={(e) => setS3Endpoint(e.target.value)}
                          placeholder="https://<account>.r2.cloudflarestorage.com"
                          className="h-8 bg-[var(--ds-bg-surface)] text-xs"
                        />
                      </div>
                      <div className="flex flex-col gap-1">
                        <label
                          htmlFor="sync-s3-bucket"
                          className="text-[11px] text-[var(--ds-text-secondary)]"
                        >
                          Bucket
                        </label>
                        <Input
                          id="sync-s3-bucket"
                          value={s3Bucket}
                          onChange={(e) => setS3Bucket(e.target.value)}
                          placeholder="seri-sync"
                          className="h-8 bg-[var(--ds-bg-surface)] text-xs"
                        />
                      </div>
                    </div>
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                      <div className="flex flex-col gap-1">
                        <label
                          htmlFor="sync-s3-region"
                          className="text-[11px] text-[var(--ds-text-secondary)]"
                        >
                          Region
                        </label>
                        <Input
                          id="sync-s3-region"
                          value={s3Region}
                          onChange={(e) => setS3Region(e.target.value)}
                          placeholder="auto"
                          className="h-8 bg-[var(--ds-bg-surface)] text-xs"
                        />
                      </div>
                      <div className="flex flex-col gap-1">
                        <label
                          htmlFor="sync-s3-access-key"
                          className="text-[11px] text-[var(--ds-text-secondary)]"
                        >
                          Access Key ID
                        </label>
                        <Input
                          id="sync-s3-access-key"
                          value={s3AccessKey}
                          onChange={(e) => setS3AccessKey(e.target.value)}
                          className="h-8 bg-[var(--ds-bg-surface)] font-mono text-xs"
                        />
                      </div>
                      <div className="flex flex-col gap-1">
                        <label
                          htmlFor="sync-s3-secret-key"
                          className="text-[11px] text-[var(--ds-text-secondary)]"
                        >
                          Secret Access Key
                        </label>
                        <Input
                          id="sync-s3-secret-key"
                          type="password"
                          value={s3SecretKey}
                          onChange={(e) => setS3SecretKey(e.target.value)}
                          className="h-8 bg-[var(--ds-bg-surface)] font-mono text-xs"
                        />
                      </div>
                    </div>
                    <div className="flex justify-end">
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={
                          busyKey !== null ||
                          !s3Endpoint.trim() ||
                          !s3Bucket.trim() ||
                          !s3AccessKey.trim() ||
                          !s3SecretKey.trim()
                        }
                        onClick={() => void handleConnectS3()}
                      >
                        {busyKey === "s3" ? "Connecting…" : "Connect S3"}
                      </Button>
                    </div>
                  </div>
                ) : customTab === "web-dav" ? (
                  <div className="flex flex-col gap-2.5">
                    <div className="flex flex-col gap-1">
                      <label
                        htmlFor="sync-dav-url"
                        className="text-[11px] text-[var(--ds-text-secondary)]"
                      >
                        WebDAV URL
                      </label>
                      <Input
                        id="sync-dav-url"
                        value={davUrl}
                        onChange={(e) => setDavUrl(e.target.value)}
                        placeholder="https://cloud.example.com/remote.php/dav/files/you"
                        className="h-8 bg-[var(--ds-bg-surface)] text-xs"
                      />
                    </div>
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                      <div className="flex flex-col gap-1">
                        <label
                          htmlFor="sync-dav-user"
                          className="text-[11px] text-[var(--ds-text-secondary)]"
                        >
                          Username
                        </label>
                        <Input
                          id="sync-dav-user"
                          value={davUsername}
                          onChange={(e) => setDavUsername(e.target.value)}
                          className="h-8 bg-[var(--ds-bg-surface)] text-xs"
                        />
                      </div>
                      <div className="flex flex-col gap-1">
                        <label
                          htmlFor="sync-dav-pass"
                          className="text-[11px] text-[var(--ds-text-secondary)]"
                        >
                          App password
                        </label>
                        <Input
                          id="sync-dav-pass"
                          type="password"
                          value={davPassword}
                          onChange={(e) => setDavPassword(e.target.value)}
                          className="h-8 bg-[var(--ds-bg-surface)] text-xs"
                        />
                      </div>
                    </div>
                    <div className="flex justify-end">
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={busyKey !== null || !davUrl.trim()}
                        onClick={() => void handleConnectWebDav()}
                      >
                        {busyKey === "web-dav" ? "Connecting…" : "Connect WebDAV"}
                      </Button>
                    </div>
                  </div>
                ) : (
                  <div className="flex flex-col gap-2.5">
                    <p className="text-[11.5px] text-[var(--ds-text-secondary)]">
                      Connect this computer live to an always-on Seri host (Mac Mini, home PC, or
                      server). Paste its pairing link from Settings → Devices → Link a phone.
                    </p>
                    <div className="flex flex-col gap-1">
                      <label
                        htmlFor="sync-host-pair-url"
                        className="text-[11px] text-[var(--ds-text-secondary)]"
                      >
                        Host pairing link
                      </label>
                      <Input
                        id="sync-host-pair-url"
                        data-testid="sync-host-pair-url-input"
                        value={hostPairUrlDraft}
                        onChange={(e) => setHostPairUrlDraft(e.target.value)}
                        placeholder="https://mac-mini.tail123.ts.net/?pair=..."
                        className="h-8 bg-[var(--ds-bg-surface)] text-xs"
                      />
                    </div>
                    {hostPendingCode && (
                      <div className="rounded-[8px] bg-[var(--ds-accent-soft)] px-3 py-2 text-[11.5px] text-[var(--ds-text-primary)]">
                        Approve code{" "}
                        <strong className="font-mono tracking-[0.12em]">{hostPendingCode}</strong>{" "}
                        on the host computer…
                      </div>
                    )}
                    <div className="flex justify-end">
                      <Button
                        variant="secondary"
                        size="sm"
                        data-testid="sync-host-connect-btn"
                        disabled={busyKey !== null || !hostPairUrlDraft.trim()}
                        onClick={() => void handleLinkRemoteHost()}
                      >
                        <Link2 className="h-3.5 w-3.5" strokeWidth={1.6} />
                        <span>
                          {busyKey === "link-host" ? "Waiting for approval…" : "Link host"}
                        </span>
                      </Button>
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      )}

      {/* Direct P2P Computer Pairing Panel (iroh QUIC, zero cloud needed) */}
      {p2pPanelOpen && (
        <div
          data-testid="p2p-pairing-panel"
          className="flex flex-col gap-3.5 rounded-[12px] bg-[var(--ds-bg-surface)] p-4"
        >
          <div className="flex items-center justify-between gap-2">
            <div className="inline-flex rounded-[8px] bg-[var(--ds-bg-recessed)] p-0.5">
              <button
                type="button"
                data-testid="p2p-tab-share"
                onClick={() => setP2pTab("share")}
                className={`rounded-[6px] px-3 py-1 text-[11.5px] transition-colors ${
                  p2pTab === "share"
                    ? "bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                Share this computer
              </button>
              <button
                type="button"
                data-testid="p2p-tab-enter"
                onClick={() => setP2pTab("enter")}
                className={`rounded-[6px] px-3 py-1 text-[11.5px] transition-colors ${
                  p2pTab === "enter"
                    ? "bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                Enter a code
              </button>
            </div>
            <Button variant="ghost" size="sm" onClick={() => void handleCloseComputerLink()}>
              Close
            </Button>
          </div>

          {p2pTab === "share" ? (
            <div className="flex flex-col items-center gap-3 text-center">
              {busyKey === "p2p-start" || !computerPairingInvite ? (
                <div className="flex items-center gap-2 py-6 text-xs text-[var(--ds-text-muted)]">
                  <Loader2 className="h-4 w-4 animate-spin" />
                  <span>Preparing direct encrypted link…</span>
                </div>
              ) : (
                <>
                  <div
                    data-testid="p2p-pairing-qr-svg"
                    className="h-36 w-36 rounded-[12px] bg-white p-2.5 text-[#181715] ds-border-small [&>svg]:h-full [&>svg]:w-full"
                    // Local Rust-generated QR SVG from computer pairing invite.
                    // biome-ignore lint/security/noDangerouslySetInnerHtml: local Rust-generated SVG
                    dangerouslySetInnerHTML={{ __html: computerPairingInvite.qrSvg }}
                  />
                  <p className="max-w-sm text-[12px] text-[var(--ds-text-secondary)]">
                    Copy this one-time code and paste it on your other computer under{" "}
                    <span className="text-[var(--ds-text-primary)]">Link another computer</span>.
                    Syncs directly — no cloud account needed.
                  </p>
                  <Button
                    variant="secondary"
                    size="sm"
                    data-testid="copy-p2p-code-btn"
                    onClick={() => void handleCopyPeerCode(computerPairingInvite.code)}
                  >
                    {copiedPeerCode ? (
                      <>
                        <Check className="h-3.5 w-3.5" strokeWidth={1.75} />
                        <span>Copied code</span>
                      </>
                    ) : (
                      <>
                        <Copy className="h-3.5 w-3.5" strokeWidth={1.5} />
                        <span>Copy pairing code</span>
                      </>
                    )}
                  </Button>
                </>
              )}
            </div>
          ) : (
            <div className="flex flex-col gap-2.5">
              <div className="flex flex-col gap-1">
                <label
                  htmlFor="p2p-invite-code-input"
                  className="text-[11.5px] text-[var(--ds-text-secondary)]"
                >
                  Pairing code from your other computer
                </label>
                <Input
                  id="p2p-invite-code-input"
                  data-testid="p2p-invite-code-input"
                  value={p2pCodeDraft}
                  onChange={(e) => setP2pCodeDraft(e.target.value)}
                  placeholder="seri-peer://v1/..."
                  className="h-8 font-mono text-xs"
                  autoFocus
                />
              </div>
              <div className="flex justify-end">
                <Button
                  variant="primary"
                  size="sm"
                  data-testid="p2p-connect-submit-btn"
                  disabled={busyKey !== null || p2pCodeDraft.trim().length === 0}
                  onClick={() => void handlePairWithComputer()}
                >
                  {busyKey === "p2p-join" ? (
                    <>
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      <span>Linking…</span>
                    </>
                  ) : (
                    <span>Connect</span>
                  )}
                </Button>
              </div>
            </div>
          )}
        </div>
      )}

      {/* Linked P2P computers & saved live hosts */}
      {(trustedP2pPeers.length > 0 || savedHosts.length > 0) && (
        <div data-testid="linked-computers-list" className="flex flex-col gap-2">
          {trustedP2pPeers.map((peer) => (
            <div
              key={peer.nodeId}
              data-testid={`p2p-peer-row-${peer.nodeId}`}
              className="flex items-center justify-between gap-3 rounded-[10px] bg-[var(--ds-bg-surface)] px-3.5 py-2.5"
            >
              <div className="flex min-w-0 items-center gap-2.5">
                <Laptop
                  className="h-4 w-4 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.5}
                />
                <div className="min-w-0">
                  <div className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                    {peer.name}
                  </div>
                  <div className="text-[11px] text-[var(--ds-text-muted)]">
                    Direct P2P sync
                    {peer.lastSeenMs ? (
                      <>
                        {" "}
                        · Active <RelativeTime timestampMs={peer.lastSeenMs} />
                      </>
                    ) : null}
                  </div>
                </div>
              </div>
              <InlineConfirm
                confirmLabel="Remove"
                cancelLabel="Keep"
                confirmTestId={`confirm-remove-peer-${peer.nodeId}`}
                onConfirm={async () => {
                  await removeTrustedP2pPeer(peer.nodeId);
                }}
              >
                {({ arm, disabled }) => (
                  <Button
                    variant="ghost"
                    size="sm"
                    data-testid={`remove-peer-${peer.nodeId}`}
                    disabled={disabled}
                    onClick={arm}
                  >
                    Remove
                  </Button>
                )}
              </InlineConfirm>
            </div>
          ))}

          {savedHosts.map((host) => (
            <div
              key={host.id}
              data-testid={`saved-host-row-${host.id}`}
              className="flex items-center justify-between gap-3 rounded-[10px] bg-[var(--ds-bg-surface)] px-3.5 py-2.5"
            >
              <div className="flex min-w-0 items-center gap-2.5">
                <Laptop
                  className="h-4 w-4 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.5}
                />
                <div className="min-w-0">
                  <div className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                    {host.hostName}
                  </div>
                  <div className="truncate text-[11px] text-[var(--ds-text-muted)]">
                    Always-on remote host · {host.baseUrl}
                  </div>
                </div>
              </div>
              <div className="flex items-center gap-1.5">
                <Button
                  variant="secondary"
                  size="sm"
                  data-testid={`attach-host-${host.id}`}
                  onClick={() => attachRemoteHost(host.id)}
                >
                  Connect live
                </Button>
                <InlineConfirm
                  confirmLabel="Remove"
                  cancelLabel="Keep"
                  onConfirm={() => {
                    setSavedHosts(removeSavedRemoteHost(host.id));
                  }}
                >
                  {({ arm, disabled }) => (
                    <Button variant="ghost" size="sm" disabled={disabled} onClick={arm}>
                      Remove
                    </Button>
                  )}
                </InlineConfirm>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

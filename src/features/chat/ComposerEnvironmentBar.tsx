import {
  Check,
  ChevronDown,
  ChevronRight,
  GitBranch,
  GitFork,
  Laptop,
  Layers,
  Monitor,
  RefreshCw,
  Server,
  SlidersHorizontal,
  Terminal,
  X,
} from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import type {
  ExecutionEnvironmentOption_Serialize,
  WorkspaceIsolationMode,
} from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";

interface IsolationOption {
  id: WorkspaceIsolationMode;
  label: string;
  shortLabel: string;
  description: string;
}

const ISOLATION_OPTIONS: readonly IsolationOption[] = [
  {
    id: "local-checkout",
    label: "Local Checkout",
    shortLabel: "Local",
    description: "Edit workspace directly with /undo",
  },
  {
    id: "git-worktree",
    label: "Git Worktree",
    shortLabel: "Worktree",
    description: "Isolated branch worktree per session",
  },
  {
    id: "overlay-sandbox",
    label: "Overlay Sandbox",
    shortLabel: "Overlay",
    description: "Copy-on-write sandbox without touching checkout",
  },
];

function roleIcon(env: ExecutionEnvironmentOption_Serialize) {
  if (env.role === "always-on-host") return Server;
  if (env.role === "laptop") return Laptop;
  return Monitor;
}

function osLabel(os: ExecutionEnvironmentOption_Serialize["os"]): string {
  if (os === "mac-os") return "macOS";
  if (os === "windows") return "Windows";
  return "Linux";
}

export interface ComposerEnvironmentBarProps {
  disabled?: boolean;
}

export const ComposerEnvironmentBar = memo(function ComposerEnvironmentBar({
  disabled = false,
}: ComposerEnvironmentBarProps) {
  const runtimeMode = useAppSelector((s) => s.runtime);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeSession = useAppSelector((s) =>
    s.activeSessionId ? (s.sessionsById[s.activeSessionId] ?? null) : null,
  );
  const envView = useAppSelector(
    (s) => s.executionEnvironmentsByProject[s.activeProjectId] ?? null,
  );
  const envLoading = useAppSelector((s) => s.executionEnvironmentsLoading);
  const sshHosts = useAppSelector((s) => s.sshHosts);
  const sshHostsLoading = useAppSelector((s) => s.sshHostsLoading);
  const draftExecutionDeviceId = useAppSelector((s) => s.draftExecutionDeviceId);
  const draftExecutionSshHost = useAppSelector((s) => s.draftExecutionSshHost);
  const draftIsolationMode = useAppSelector((s) => s.draftIsolationMode);
  const pendingEnvironmentFork = useAppSelector((s) => s.pendingEnvironmentFork);

  const loadExecutionEnvironments = useAppSelector((s) => s.loadExecutionEnvironments);
  const loadSshHosts = useAppSelector((s) => s.loadSshHosts);
  const setConversationExecutionTarget = useAppSelector((s) => s.setConversationExecutionTarget);
  const setConversationSshHost = useAppSelector((s) => s.setConversationSshHost);
  const configureSshHost = useAppSelector((s) => s.configureSshHost);
  const disconnectSshHost = useAppSelector((s) => s.disconnectSshHost);
  const setConversationIsolationMode = useAppSelector((s) => s.setConversationIsolationMode);
  const confirmPendingEnvironmentFork = useAppSelector((s) => s.confirmPendingEnvironmentFork);
  const dismissPendingEnvironmentFork = useAppSelector((s) => s.dismissPendingEnvironmentFork);
  const switchLocalGitBranch = useAppSelector((s) => s.switchLocalGitBranch);
  const openSettings = useAppSelector((s) => s.openSettings);

  const [envOpen, setEnvOpen] = useState(false);
  const [envOpenBelow, setEnvOpenBelow] = useState(false);
  const [sshExpanded, setSshExpanded] = useState(false);
  const [editingSshAlias, setEditingSshAlias] = useState<string | null>(null);
  const [sshPortDraft, setSshPortDraft] = useState("47892");
  const [sshTokenDraft, setSshTokenDraft] = useState("");
  const [gitOpen, setGitOpen] = useState(false);
  const [gitOpenBelow, setGitOpenBelow] = useState(false);
  const [switchingBranch, setSwitchingBranch] = useState(false);
  const envMenuRef = useRef<HTMLDivElement>(null);
  const gitMenuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!activeProjectId) return;
    void loadExecutionEnvironments(activeProjectId, false);
  }, [activeProjectId, loadExecutionEnvironments]);

  useEffect(() => {
    if (!envOpen && !gitOpen) return;
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (envOpen && envMenuRef.current && !envMenuRef.current.contains(target)) {
        setEnvOpen(false);
      }
      if (gitOpen && gitMenuRef.current && !gitMenuRef.current.contains(target)) {
        setGitOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setEnvOpen(false);
        setGitOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [envOpen, gitOpen]);

  const effectiveSshHost = activeSession
    ? (activeSession.executionSshHost ?? null)
    : draftExecutionSshHost;

  const effectiveDeviceId = activeSession
    ? (activeSession.executionDeviceId ?? envView?.selfDeviceId ?? null)
    : (draftExecutionDeviceId ?? envView?.selfDeviceId ?? null);

  const effectiveIsolation: WorkspaceIsolationMode = activeSession
    ? (activeSession.isolationMode ?? "local-checkout")
    : draftIsolationMode;

  const environments = useMemo(() => envView?.environments ?? [], [envView]);
  const localEnv = useMemo(() => environments.find((e) => e.isLocal) ?? null, [environments]);
  const remotePeers = useMemo(() => environments.filter((e) => !e.isLocal), [environments]);

  const selectedEnv = useMemo(() => {
    if (effectiveDeviceId) {
      const match = environments.find(
        (e) => e.deviceId === effectiveDeviceId || e.nodeId === effectiveDeviceId,
      );
      if (match) return match;
    }
    return localEnv ?? environments[0] ?? null;
  }, [effectiveDeviceId, environments, localEnv]);

  const isRemotePwa = runtimeMode === "remote";
  const activeSshEntry = useMemo(
    () =>
      effectiveSshHost ? (sshHosts.find((h) => h.hostAlias === effectiveSshHost) ?? null) : null,
    [effectiveSshHost, sshHosts],
  );
  const selectedIsSsh = Boolean(effectiveSshHost);
  const selectedIsRemoteNode = Boolean(!selectedIsSsh && selectedEnv && !selectedEnv.isLocal);
  const envPillLabel = selectedIsSsh
    ? (effectiveSshHost ?? "SSH Host")
    : selectedEnv
      ? selectedEnv.isLocal
        ? isRemotePwa
          ? selectedEnv.name
          : "This Computer"
        : selectedEnv.name
      : isRemotePwa
        ? "Host"
        : "This Computer";

  const SelectedEnvIcon = selectedIsSsh ? Terminal : selectedEnv ? roleIcon(selectedEnv) : Monitor;
  const gitState = selectedIsSsh ? null : (selectedEnv?.gitState ?? null);
  // Strictly show the unified Git pill ONLY when `.git` is detected on the selected environment (never gated on `gh`).
  const showGitPill = Boolean(gitState?.isGitRepo);
  const activeBranch =
    activeSession?.worktreeBranch || gitState?.currentBranch || gitState?.localBranches[0] || "git";
  const activeIsolationSpec = ISOLATION_OPTIONS.find((opt) => opt.id === effectiveIsolation) ??
    ISOLATION_OPTIONS[0] ?? {
      id: "local-checkout" as WorkspaceIsolationMode,
      label: "Local Checkout",
      shortLabel: "Local",
      description: "Edit workspace directly with /undo",
    };
  const showChatOnlyBadge = Boolean(
    !selectedIsSsh && selectedEnv && !selectedEnv.hasLocalRoot && activeProjectId !== "general",
  );

  const handleSelectEnv = (env: ExecutionEnvironmentOption_Serialize) => {
    setEnvOpen(false);
    setSshExpanded(false);
    setEditingSshAlias(null);
    void setConversationExecutionTarget(env.isLocal ? null : env.deviceId, env.name);
  };

  const handleSelectSshHost = (hostAlias: string) => {
    setEnvOpen(false);
    setSshExpanded(false);
    setEditingSshAlias(null);
    void setConversationSshHost(hostAlias);
  };

  const handleToggleSshSection = () => {
    const next = !sshExpanded;
    setSshExpanded(next);
    if (next) {
      void loadSshHosts();
    }
  };

  const handleSaveSshConfig = async (hostAlias: string) => {
    const parsedPort = Number.parseInt(sshPortDraft, 10);
    await configureSshHost({
      hostAlias,
      daemonPort: Number.isFinite(parsedPort) && parsedPort >= 1024 ? parsedPort : 47892,
      daemonToken: sshTokenDraft.trim().length > 0 ? sshTokenDraft.trim() : null,
    });
    setEditingSshAlias(null);
    setSshTokenDraft("");
  };

  const handleSelectIsolation = (mode: WorkspaceIsolationMode) => {
    void setConversationIsolationMode(mode);
  };

  const handleSwitchBranch = async (branch: string) => {
    if (switchingBranch || !selectedEnv?.isLocal || isRemotePwa) return;
    setSwitchingBranch(true);
    try {
      await switchLocalGitBranch(branch);
      setGitOpen(false);
    } finally {
      setSwitchingBranch(false);
    }
  };

  return (
    <div data-testid="composer-environment-bar" className="mb-1.5 flex flex-col gap-1.5 px-0.5">
      <div className="flex flex-wrap items-center gap-1.5">
        <div ref={envMenuRef} className="relative">
          <button
            type="button"
            disabled={disabled}
            data-testid="environment-switcher-btn"
            data-execution-device={selectedEnv?.deviceId ?? "local"}
            aria-expanded={envOpen}
            aria-haspopup="menu"
            title={`Execution environment: ${envPillLabel}`}
            onClick={() => {
              setGitOpen(false);
              setEnvOpen((prev) => {
                const next = !prev;
                if (next && envMenuRef.current) {
                  const rect = envMenuRef.current.getBoundingClientRect();
                  setEnvOpenBelow(rect.top < 380);
                }
                return next;
              });
            }}
            className="ds-focus-ring inline-flex h-7 items-center gap-1.5 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 text-[12px] font-medium text-[var(--ds-text-secondary)] shadow-[var(--ds-shadow-border-subtle)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:pointer-events-none disabled:opacity-45"
          >
            <SelectedEnvIcon
              className={`h-3.5 w-3.5 shrink-0 ${
                selectedIsRemoteNode || selectedIsSsh
                  ? "text-[var(--ds-accent)]"
                  : "text-[var(--ds-text-muted)]"
              }`}
              strokeWidth={1.6}
            />
            <span className="max-w-[160px] truncate">{envPillLabel}</span>
            {(selectedIsRemoteNode || selectedIsSsh) && (
              <span
                className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                  selectedIsSsh
                    ? activeSshEntry?.connected
                      ? "bg-[var(--ds-status-green-mid)]"
                      : "bg-[var(--ds-accent)]"
                    : selectedEnv?.online
                      ? "bg-[var(--ds-status-green-mid)]"
                      : "bg-[var(--ds-text-muted)]"
                }`}
              />
            )}
            <ChevronDown
              className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.75}
            />
          </button>

          {envOpen && (
            <div
              role="menu"
              aria-label="Execution environments"
              data-testid="environment-switcher-popover"
              className={`ds-menu ds-animate-popover absolute left-0 z-40 max-h-[min(360px,calc(100vh-120px))] w-[300px] overflow-y-auto rounded-[12px] bg-[var(--ds-bg-elevated)] ${
                envOpenBelow ? "top-full mt-2" : "bottom-full mb-2"
              }`}
            >
              <div className="flex items-center justify-between px-3 pt-2.5 pb-1">
                <span className="text-[11px] font-medium text-[var(--ds-text-muted)]">
                  Execution Environment
                </span>
                <button
                  type="button"
                  data-testid="environment-refresh-btn"
                  title="Refresh linked devices"
                  onClick={() => void loadExecutionEnvironments(activeProjectId, true)}
                  className="ds-focus-ring inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  <RefreshCw
                    className={`h-3 w-3 ${envLoading ? "animate-spin" : ""}`}
                    strokeWidth={1.7}
                  />
                </button>
              </div>

              <div className="flex flex-col gap-0.5 p-1.5">
                {localEnv && (
                  <button
                    type="button"
                    role="menuitemradio"
                    aria-checked={selectedEnv?.deviceId === localEnv.deviceId}
                    data-testid="environment-option-local"
                    onClick={() => handleSelectEnv(localEnv)}
                    className="ds-focus-ring flex w-full items-center gap-2.5 rounded-[8px] px-2.5 py-2 text-left transition-colors hover:bg-[var(--ds-bg-hover)]"
                  >
                    <Monitor
                      className="h-4 w-4 shrink-0 text-[var(--ds-text-secondary)]"
                      strokeWidth={1.6}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                        {isRemotePwa ? localEnv.name : "This Computer"}
                      </div>
                      <div className="truncate text-[11px] text-[var(--ds-text-muted)]">
                        {isRemotePwa
                          ? `Primary host · ${osLabel(localEnv.os)}`
                          : "Runs on this machine"}
                      </div>
                    </div>
                    {!selectedIsSsh && selectedEnv?.deviceId === localEnv.deviceId && (
                      <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />
                    )}
                  </button>
                )}

                {remotePeers.length > 0 && (
                  <div className="my-1 border-t border-[var(--ds-border-color)] pt-1">
                    <div className="px-2.5 pb-1 text-[10.5px] font-medium text-[var(--ds-text-muted)]">
                      Linked Devices
                    </div>
                    {remotePeers.map((peer) => {
                      const PeerIcon = roleIcon(peer);
                      const isSelected = !selectedIsSsh && selectedEnv?.deviceId === peer.deviceId;
                      const detailParts = [
                        peer.online ? "Online" : "Offline",
                        osLabel(peer.os),
                        peer.localModels.length > 0 ? peer.localModels[0] : null,
                      ].filter(Boolean);

                      return (
                        <button
                          key={peer.deviceId}
                          type="button"
                          role="menuitemradio"
                          aria-checked={isSelected}
                          data-testid={`environment-option-peer-${peer.deviceId}`}
                          onClick={() => handleSelectEnv(peer)}
                          className="ds-focus-ring flex w-full items-center gap-2.5 rounded-[8px] px-2.5 py-2 text-left transition-colors hover:bg-[var(--ds-bg-hover)]"
                        >
                          <PeerIcon
                            className="h-4 w-4 shrink-0 text-[var(--ds-text-secondary)]"
                            strokeWidth={1.6}
                          />
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-1.5">
                              <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                                {peer.name}
                              </span>
                              <span
                                className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                                  peer.online
                                    ? "bg-[var(--ds-status-green-mid)]"
                                    : "bg-[var(--ds-text-muted)]"
                                }`}
                              />
                              {!peer.hasLocalRoot && activeProjectId !== "general" && (
                                <span className="rounded bg-[var(--ds-bg-recessed)] px-1 py-0.5 text-[9.5px] text-[var(--ds-text-muted)]">
                                  Chat only
                                </span>
                              )}
                            </div>
                            <div className="truncate text-[11px] text-[var(--ds-text-muted)]">
                              {detailParts.join(" · ")}
                            </div>
                          </div>
                          {isSelected && (
                            <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />
                          )}
                        </button>
                      );
                    })}
                  </div>
                )}

                {!isRemotePwa && (
                  <div className="mt-1 border-t border-[var(--ds-border-color)] pt-1">
                    <button
                      type="button"
                      data-testid="environment-ssh-host-trigger"
                      aria-expanded={sshExpanded}
                      onClick={handleToggleSshSection}
                      className="ds-focus-ring flex w-full items-center justify-between gap-2 rounded-[8px] px-2.5 py-2 text-left text-[12px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      <span className="flex items-center gap-2">
                        <Terminal className="h-3.5 w-3.5 shrink-0" strokeWidth={1.6} />
                        <span>SSH Host</span>
                      </span>
                      <ChevronRight
                        className={`h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)] transition-transform ${
                          sshExpanded ? "rotate-90" : ""
                        }`}
                        strokeWidth={1.7}
                      />
                    </button>

                    {sshExpanded && (
                      <div
                        data-testid="environment-ssh-host-list"
                        className="mt-0.5 flex flex-col gap-0.5 pl-1"
                      >
                        {sshHostsLoading ? (
                          <div className="px-2.5 py-1.5 text-[11px] text-[var(--ds-text-muted)]">
                            Reading ~/.ssh/config…
                          </div>
                        ) : sshHosts.length === 0 ? (
                          <div className="px-2.5 py-1.5 text-[11px] text-[var(--ds-text-muted)]">
                            No hosts found in ~/.ssh/config
                          </div>
                        ) : (
                          sshHosts.map((host) => {
                            const isSelected = effectiveSshHost === host.hostAlias;
                            const isEditing = editingSshAlias === host.hostAlias;
                            const subtitle = [
                              host.user && host.hostname
                                ? `${host.user}@${host.hostname}`
                                : host.hostname,
                              host.connected
                                ? `Tunnel :${host.localTunnelPort}`
                                : `daemon :${host.daemonPort}`,
                            ]
                              .filter(Boolean)
                              .join(" · ");

                            return (
                              <div key={host.hostAlias} className="flex flex-col">
                                <div className="flex items-center gap-1 rounded-[8px] pr-1 hover:bg-[var(--ds-bg-hover)]">
                                  <button
                                    type="button"
                                    role="menuitemradio"
                                    aria-checked={isSelected}
                                    data-testid={`environment-option-ssh-${host.hostAlias}`}
                                    onClick={() => handleSelectSshHost(host.hostAlias)}
                                    className="ds-focus-ring flex min-w-0 flex-1 items-center gap-2 rounded-[8px] px-2.5 py-1.5 text-left"
                                  >
                                    <span
                                      className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                                        host.connected
                                          ? "bg-[var(--ds-status-green-mid)]"
                                          : "bg-[var(--ds-text-muted)]"
                                      }`}
                                    />
                                    <div className="min-w-0 flex-1">
                                      <div className="truncate font-mono text-[12px] text-[var(--ds-text-primary)]">
                                        {host.hostAlias}
                                      </div>
                                      <div className="truncate text-[10.5px] text-[var(--ds-text-muted)]">
                                        {subtitle}
                                      </div>
                                    </div>
                                    {isSelected && (
                                      <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />
                                    )}
                                  </button>
                                  <button
                                    type="button"
                                    aria-label={`Configure SSH host ${host.hostAlias}`}
                                    data-testid={`environment-ssh-config-${host.hostAlias}`}
                                    onClick={() => {
                                      if (isEditing) {
                                        setEditingSshAlias(null);
                                      } else {
                                        setEditingSshAlias(host.hostAlias);
                                        setSshPortDraft(String(host.daemonPort));
                                        setSshTokenDraft("");
                                      }
                                    }}
                                    className="ds-focus-ring inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-recessed)] hover:text-[var(--ds-text-primary)]"
                                  >
                                    <SlidersHorizontal className="h-3 w-3" strokeWidth={1.6} />
                                  </button>
                                </div>

                                {isEditing && (
                                  <div
                                    data-testid={`environment-ssh-config-form-${host.hostAlias}`}
                                    className="mx-2 my-1 flex flex-col gap-1.5 rounded-[8px] bg-[var(--ds-bg-recessed)] p-2"
                                  >
                                    <div className="flex items-center gap-1.5">
                                      <label
                                        htmlFor={`ssh-port-${host.hostAlias}`}
                                        className="text-[10.5px] text-[var(--ds-text-muted)]"
                                      >
                                        seri-daemon port
                                      </label>
                                      <input
                                        id={`ssh-port-${host.hostAlias}`}
                                        type="number"
                                        min={1024}
                                        max={65535}
                                        value={sshPortDraft}
                                        onChange={(e) => setSshPortDraft(e.target.value)}
                                        className="w-20 rounded-[6px] bg-[var(--ds-bg-elevated)] px-2 py-0.5 font-mono text-[11px] text-[var(--ds-text-primary)] focus:outline-none"
                                      />
                                    </div>
                                    <input
                                      type="password"
                                      placeholder={
                                        host.hasDaemonToken
                                          ? "Paired token saved in Keychain (paste to replace)"
                                          : "Paste seri-daemon device token (Keychain)"
                                      }
                                      value={sshTokenDraft}
                                      onChange={(e) => setSshTokenDraft(e.target.value)}
                                      className="w-full rounded-[6px] bg-[var(--ds-bg-elevated)] px-2 py-1 text-[11px] text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
                                    />
                                    <div className="flex items-center justify-between gap-1.5">
                                      {host.connected ? (
                                        <button
                                          type="button"
                                          onClick={() => void disconnectSshHost(host.hostAlias)}
                                          className="rounded-[6px] px-2 py-0.5 text-[11px] text-[var(--ds-danger-text)] hover:bg-[var(--ds-bg-hover)]"
                                        >
                                          Disconnect
                                        </button>
                                      ) : (
                                        <span className="text-[10px] text-[var(--ds-text-muted)]">
                                          Uses ssh-agent
                                        </span>
                                      )}
                                      <button
                                        type="button"
                                        onClick={() => void handleSaveSshConfig(host.hostAlias)}
                                        className="rounded-[6px] bg-[var(--ds-bg-inverted)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--ds-text-inverted)]"
                                      >
                                        Save
                                      </button>
                                    </div>
                                  </div>
                                )}
                              </div>
                            );
                          })
                        )}
                      </div>
                    )}
                  </div>
                )}

                {!isRemotePwa && (
                  <div className="mt-1 border-t border-[var(--ds-border-color)] pt-1">
                    <button
                      type="button"
                      data-testid="environment-manage-devices-btn"
                      onClick={() => {
                        setEnvOpen(false);
                        openSettings("devices");
                      }}
                      className="ds-focus-ring flex w-full items-center justify-between rounded-[8px] px-2.5 py-1.5 text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      <span>
                        {remotePeers.length > 0 ? "Manage linked devices" : "Link another device"}
                      </span>
                      <span className="text-[11px] text-[var(--ds-text-muted)]">Devices</span>
                    </button>
                  </div>
                )}
              </div>
            </div>
          )}
        </div>

        {showGitPill && gitState && (
          <div ref={gitMenuRef} className="relative">
            <button
              type="button"
              disabled={disabled}
              data-testid="git-environment-pill"
              data-isolation-mode={effectiveIsolation}
              data-git-branch={activeBranch}
              aria-expanded={gitOpen}
              aria-haspopup="menu"
              title={`Git branch ${activeBranch} · ${activeIsolationSpec.label}`}
              onClick={() => {
                setEnvOpen(false);
                setGitOpen((prev) => {
                  const next = !prev;
                  if (next && gitMenuRef.current) {
                    const rect = gitMenuRef.current.getBoundingClientRect();
                    setGitOpenBelow(rect.top < 360);
                  }
                  return next;
                });
              }}
              className="ds-focus-ring inline-flex h-7 items-center gap-1.5 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 text-[12px] font-medium text-[var(--ds-text-secondary)] shadow-[var(--ds-shadow-border-subtle)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:pointer-events-none disabled:opacity-45"
            >
              <GitBranch
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.6}
              />
              <span className="max-w-[130px] truncate">{activeBranch}</span>
              <span className="text-[var(--ds-text-muted)]">·</span>
              <span className="text-[11.5px] text-[var(--ds-text-muted)]">
                {activeIsolationSpec.shortLabel}
              </span>
              <ChevronDown
                className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.75}
              />
            </button>

            {gitOpen && (
              <div
                role="menu"
                aria-label="Workspace checkout and branches"
                data-testid="git-environment-popover"
                className={`ds-menu ds-animate-popover absolute left-0 z-40 max-h-[min(360px,calc(100vh-120px))] w-[290px] overflow-y-auto rounded-[12px] bg-[var(--ds-bg-elevated)] ${
                  gitOpenBelow ? "top-full mt-2" : "bottom-full mb-2"
                }`}
              >
                <div className="px-3 pt-2.5 pb-1 text-[11px] font-medium text-[var(--ds-text-muted)]">
                  Workspace Mode
                </div>
                <div className="flex flex-col gap-0.5 p-1.5">
                  {ISOLATION_OPTIONS.map((opt) => {
                    const selected = opt.id === effectiveIsolation;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        role="menuitemradio"
                        aria-checked={selected}
                        data-testid={`isolation-option-${opt.id}`}
                        onClick={() => handleSelectIsolation(opt.id)}
                        className="ds-focus-ring flex w-full items-center gap-2.5 rounded-[8px] px-2.5 py-1.5 text-left transition-colors hover:bg-[var(--ds-bg-hover)]"
                      >
                        {opt.id === "git-worktree" ? (
                          <GitFork
                            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
                            strokeWidth={1.6}
                          />
                        ) : (
                          <Layers
                            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
                            strokeWidth={1.6}
                          />
                        )}
                        <div className="min-w-0 flex-1">
                          <div className="text-[12px] font-medium text-[var(--ds-text-primary)]">
                            {opt.label}
                          </div>
                          <div className="truncate text-[10.5px] text-[var(--ds-text-muted)]">
                            {opt.description}
                          </div>
                        </div>
                        {selected && (
                          <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />
                        )}
                      </button>
                    );
                  })}
                </div>

                {gitState.localBranches.length > 0 && (
                  <div className="border-t border-[var(--ds-border-color)] p-1.5">
                    <div className="flex items-center justify-between px-2.5 pt-1 pb-1">
                      <span className="text-[10.5px] font-medium text-[var(--ds-text-muted)]">
                        Local Branches
                      </span>
                      {gitState.githubConnected && (
                        <span className="text-[10px] text-[var(--ds-text-muted)]">GitHub</span>
                      )}
                    </div>
                    <div className="max-h-[160px] overflow-y-auto">
                      {gitState.localBranches.map((branch) => {
                        const isCurrent = branch === gitState.currentBranch;
                        const canSwitch =
                          Boolean(selectedEnv?.isLocal) &&
                          !isRemotePwa &&
                          effectiveIsolation === "local-checkout" &&
                          !isCurrent;
                        return (
                          <button
                            key={branch}
                            type="button"
                            disabled={!canSwitch || switchingBranch}
                            data-testid={`git-branch-option-${branch}`}
                            onClick={() => void handleSwitchBranch(branch)}
                            className="ds-focus-ring flex w-full items-center justify-between gap-2 rounded-[7px] px-2.5 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:cursor-default disabled:hover:bg-transparent"
                          >
                            <span className="truncate font-mono text-[11.5px]">{branch}</span>
                            {isCurrent && (
                              <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />
                            )}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}

                {gitState.hasRemote && gitState.remoteBranches.length > 0 && (
                  <div className="border-t border-[var(--ds-border-color)] px-2.5 py-1.5">
                    <div className="pb-1 text-[10.5px] font-medium text-[var(--ds-text-muted)]">
                      Remote
                    </div>
                    <div className="max-h-[96px] overflow-y-auto">
                      {gitState.remoteBranches.slice(0, 8).map((branch) => (
                        <div
                          key={branch}
                          className="truncate py-0.5 font-mono text-[11px] text-[var(--ds-text-muted)]"
                        >
                          {branch}
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>
        )}

        {showChatOnlyBadge && (
          <span
            data-testid="environment-chat-only-pill"
            className="inline-flex h-6 items-center rounded-full bg-[var(--ds-bg-recessed)] px-2 text-[11px] text-[var(--ds-text-muted)]"
          >
            Chat only on {selectedEnv?.name}
          </span>
        )}
      </div>

      {pendingEnvironmentFork && (
        <div
          data-testid="environment-fork-banner"
          className="flex items-center justify-between gap-2 rounded-[10px] bg-[var(--ds-bg-elevated)] px-3 py-2 text-[12px] shadow-[var(--ds-shadow-border-subtle)]"
        >
          <span className="min-w-0 flex-1 text-[var(--ds-text-secondary)]">
            {pendingEnvironmentFork.reason}
          </span>
          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              data-testid="environment-confirm-fork-btn"
              onClick={() => void confirmPendingEnvironmentFork()}
              className="ds-focus-ring rounded-[6px] bg-[var(--ds-bg-inverted)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
            >
              Fork to {pendingEnvironmentFork.targetName}
            </button>
            <button
              type="button"
              aria-label="Dismiss environment handoff notice"
              onClick={dismissPendingEnvironmentFork}
              className="ds-focus-ring rounded-[6px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.6} />
            </button>
          </div>
        </div>
      )}
    </div>
  );
});

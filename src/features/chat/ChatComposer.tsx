import {
  ArrowLeft,
  ArrowUp,
  Bot,
  Check,
  ChevronDown,
  Clock,
  Eye,
  FoldVertical,
  ImagePlus,
  Infinity as InfinityIcon,
  ListChecks,
  Lock,
  type LucideIcon,
  MessageSquare,
  Mic,
  Network,
  Plus,
  Shield,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Square,
  Swords,
  Undo2,
  X,
  Zap,
} from "lucide-react";
import {
  type ClipboardEvent,
  type DragEvent,
  type FormEvent,
  type KeyboardEvent,
  type MutableRefObject,
  memo,
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { AttachedImageView, ReasoningEffort, SessionSummary } from "../../bindings/tauri";
import {
  type AppActions,
  type AppState,
  type ComposerDraftRequest,
  useAppSelector,
} from "../../stores/appStore";
import { draftScopeKey } from "../../stores/slices/workspaceSlice";
import { ConnectorIcon, formatIntegrationDisplayName } from "../connectors/ConnectorIcon";
import { ComposerVoiceBar, ComposerVoiceErrorBar } from "./ComposerVoiceBar";
import { MAX_IMAGE_BYTES, type SelectedModel } from "./chatModels";
import { ModelSwitcher } from "./ModelSwitcher";
import { PermissionSwitcher } from "./PermissionSwitcher";
import { buildFallbackMailRoute } from "./sessionMail";
import {
  buildSlashCommands,
  filterSlashCommands,
  isStandaloneBuiltinSlash,
  parseSlashInput,
  type SlashCommandDef,
  type SlashCommandIcon,
} from "./slashCommands";
import { useComposerVoice } from "./useComposerVoice";

const SLASH_COMMAND_ICONS: Record<SlashCommandIcon, LucideIcon> = {
  plan: ListChecks,
  ask: Shield,
  auto: Zap,
  turbo: ShieldAlert,
  readonly: Eye,
  compact: FoldVertical,
  undo: Undo2,
  new: Plus,
  agent: Bot,
  evolve: Sparkles,
  reflex: Zap,
  schedule: Clock,
  arena: Swords,
  persistent: InfinityIcon,
  swarm: Network,
  skill: Sparkles,
};

const SUPPORTS_FIELD_SIZING =
  typeof CSS !== "undefined" &&
  typeof CSS.supports === "function" &&
  CSS.supports("field-sizing", "content");

const EMPTY_SESSIONS: readonly SessionSummary[] = [];
const MAX_MENTION_CANDIDATES = 8;

interface SelectedMentionTarget {
  id: string;
  label: string;
  agentName: string | null;
  isBridge?: boolean;
}

interface PendingDraftImage {
  id: string;
  file: File;
  previewUrl: string;
  mime: string;
  bytes: number;
}

function revokePendingPreviews(items: readonly PendingDraftImage[]) {
  if (typeof URL === "undefined" || typeof URL.revokeObjectURL !== "function") return;
  for (const item of items) {
    if (item.previewUrl.startsWith("blob:")) {
      URL.revokeObjectURL(item.previewUrl);
    }
  }
}

const COMPOSER_TEXT_CLASSES =
  "w-full text-[14.5px] leading-[1.6] tracking-[-0.006em] whitespace-pre-wrap break-words";

interface ComposerAttachmentsStripProps {
  attachments: readonly AttachedImageView[];
  pendingDraftImages: readonly PendingDraftImage[];
  attachmentError: string | null;
  onRemoveAttachment: (sha256: string) => void;
  onRemovePendingImage: (id: string) => void;
}

const ComposerAttachmentsStrip = memo(function ComposerAttachmentsStrip({
  attachments,
  pendingDraftImages,
  attachmentError,
  onRemoveAttachment,
  onRemovePendingImage,
}: ComposerAttachmentsStripProps) {
  const totalAttachmentCount = attachments.length + pendingDraftImages.length;

  return (
    <>
      {totalAttachmentCount > 0 && (
        <div
          data-testid="composer-attachments"
          className="flex flex-wrap gap-2 border-b border-[var(--ds-border-color)] px-3 pt-2.5 pb-2"
        >
          {attachments.map((att) => (
            <div
              key={att.sha256}
              className="ds-border group relative flex items-center gap-2 rounded-[6px] bg-[var(--ds-bg-recessed)] p-1 pr-2"
            >
              <img
                src={att.url}
                alt={`Pending ${att.mime}`}
                className="h-9 w-9 rounded-[6px] object-cover"
              />
              <span className="font-mono text-[10px] text-[var(--ds-text-secondary)]">
                {Math.max(1, Math.round(att.bytes / 1024))} KB
              </span>
              <button
                type="button"
                aria-label="Remove image attachment"
                onClick={() => onRemoveAttachment(att.sha256)}
                className="ds-focus-ring rounded-[6px] p-0.5 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3 w-3" strokeWidth={1.5} />
              </button>
            </div>
          ))}
          {pendingDraftImages.map((item) => (
            <div
              key={item.id}
              className="ds-border group relative flex items-center gap-2 rounded-[6px] bg-[var(--ds-bg-recessed)] p-1 pr-2"
            >
              {item.previewUrl ? (
                <img
                  src={item.previewUrl}
                  alt={`Pending ${item.mime}`}
                  className="h-9 w-9 rounded-[6px] object-cover"
                />
              ) : (
                <div className="flex h-9 w-9 items-center justify-center rounded-[6px] bg-[var(--ds-bg-hover)] text-[10px] text-[var(--ds-text-muted)]">
                  IMG
                </div>
              )}
              <span className="font-mono text-[10px] text-[var(--ds-text-secondary)]">
                {Math.max(1, Math.round(item.bytes / 1024))} KB
              </span>
              <button
                type="button"
                aria-label="Remove image attachment"
                onClick={() => onRemovePendingImage(item.id)}
                className="ds-focus-ring rounded-[6px] p-0.5 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3 w-3" strokeWidth={1.5} />
              </button>
            </div>
          ))}
        </div>
      )}

      {attachmentError && (
        <div className="border-b border-[var(--ds-border-color)] bg-[var(--ds-danger-bg)] px-3 py-1.5 text-[11px] text-[var(--ds-danger-text)]">
          {attachmentError}
        </div>
      )}
    </>
  );
});

interface ComposerLeftToolbarProps {
  turnActive: boolean;
  planMode: boolean;
  onAttachFiles: (files: FileList | File[]) => Promise<void>;
  onExitPlanMode: () => void;
}

const ComposerLeftToolbar = memo(function ComposerLeftToolbar({
  turnActive,
  planMode,
  onAttachFiles,
  onExitPlanMode,
}: ComposerLeftToolbarProps) {
  const fileInputRef = useRef<HTMLInputElement>(null);

  return (
    <div className="flex flex-wrap items-center gap-1">
      <input
        ref={fileInputRef}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif"
        multiple
        className="hidden"
        onChange={(event) => {
          if (event.target.files) {
            void onAttachFiles(event.target.files);
            event.target.value = "";
          }
        }}
      />
      <button
        type="button"
        disabled={turnActive}
        data-testid="attach-image-btn"
        aria-label="Attach image"
        title="Attach image (up to 4 MiB)"
        onClick={() => fileInputRef.current?.click()}
        className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:pointer-events-none disabled:opacity-45"
      >
        <ImagePlus className="h-3.5 w-3.5" strokeWidth={1.5} />
      </button>

      <ModelSwitcher disabled={turnActive} />

      {planMode && (
        <button
          type="button"
          disabled={turnActive}
          data-testid="active-plan-indicator"
          aria-label="Exit Plan Mode"
          title="Plan Mode active (Ctrl+Shift+P or click to exit)"
          onClick={onExitPlanMode}
          className="ds-focus-ring inline-flex h-6 items-center gap-1.5 rounded-full bg-[var(--ds-accent-soft)] px-2 text-[11px] font-medium text-[var(--ds-accent)] transition-colors hover:bg-[var(--ds-bg-hover)] disabled:pointer-events-none disabled:opacity-45"
        >
          <span aria-hidden="true" className="h-2 w-2 rounded-full bg-[var(--ds-status-blue)]" />
          <span>Plan</span>
          <X className="h-2.5 w-2.5 opacity-75" strokeWidth={2} />
        </button>
      )}
    </div>
  );
});

interface WatchCadenceOption {
  value: number | null;
  triggerLabel: string;
  menuLabel: string;
}

const WATCH_CADENCE_OPTIONS: readonly WatchCadenceOption[] = [
  { value: null, triggerLabel: "Watch: Off", menuLabel: "Off" },
  { value: 15, triggerLabel: "Watch: 15m", menuLabel: "Every 15m" },
  { value: 30, triggerLabel: "Watch: 30m", menuLabel: "Every 30m" },
  { value: 60, triggerLabel: "Watch: 1h", menuLabel: "Every 1h" },
  { value: 240, triggerLabel: "Watch: 4h", menuLabel: "Every 4h" },
];

interface ComposerWatchMenuProps {
  sessionId: string;
  sessionTitle: string;
  value: number | null;
  onChange: (mins: number | null) => void;
}

const ComposerWatchMenu = memo(function ComposerWatchMenu({
  sessionId,
  sessionTitle,
  value,
  onChange,
}: ComposerWatchMenuProps) {
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const lastSessionIdRef = useRef(sessionId);

  useEffect(() => {
    if (lastSessionIdRef.current !== sessionId) {
      lastSessionIdRef.current = sessionId;
      setOpen(false);
    }
  }, [sessionId]);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (
        containerRef.current &&
        event.target instanceof Node &&
        !containerRef.current.contains(event.target)
      ) {
        setOpen(false);
      }
    };
    const handleKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        setOpen(false);
        triggerRef.current?.focus();
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  const matchedOption = WATCH_CADENCE_OPTIONS.find((opt) => opt.value === value) ?? null;
  const triggerLabel = matchedOption
    ? matchedOption.triggerLabel
    : value != null
      ? `Watch: ${value}m`
      : "Watch: Off";

  const handleOptionKeyDown = (event: KeyboardEvent<HTMLButtonElement>, idx: number) => {
    const listbox = event.currentTarget.closest('[role="listbox"]');
    if (!listbox) return;
    const items = Array.from(listbox.querySelectorAll<HTMLButtonElement>('[role="option"]'));
    if (items.length === 0) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      items[(idx + 1) % items.length]?.focus();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      items[(idx - 1 + items.length) % items.length]?.focus();
    } else if (event.key === "Home") {
      event.preventDefault();
      items[0]?.focus();
    } else if (event.key === "End") {
      event.preventDefault();
      items[items.length - 1]?.focus();
    }
  };

  return (
    <div ref={containerRef} className="relative shrink-0">
      <button
        ref={triggerRef}
        type="button"
        data-testid="composer-watch-select"
        data-watch-interval={value ?? ""}
        aria-label={`Background watch cadence for ${sessionTitle}`}
        aria-haspopup="listbox"
        aria-expanded={open}
        title="Schedule periodic read-only checks on this integration using this sub-chat's pinned subscription"
        onClick={() => setOpen((prev) => !prev)}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            setOpen(true);
          }
        }}
        className={`ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-[5px] px-1.5 py-0.5 text-[11px] font-medium transition-colors ${
          value != null
            ? "bg-[var(--ds-accent-soft)] text-[var(--ds-accent)] hover:bg-[var(--ds-bg-hover)]"
            : open
              ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
              : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        }`}
      >
        <Clock
          className={`h-3 w-3 shrink-0 ${
            value != null ? "text-[var(--ds-accent)]" : "text-[var(--ds-text-muted)]"
          }`}
          strokeWidth={1.7}
        />
        <span>{triggerLabel}</span>
        <ChevronDown
          className={`h-3 w-3 shrink-0 opacity-75 transition-transform duration-150 ${
            open ? "rotate-180" : ""
          }`}
          strokeWidth={1.75}
        />
      </button>

      {open && (
        <div
          role="listbox"
          aria-label={`Background watch cadence for ${sessionTitle}`}
          data-testid="composer-watch-menu"
          className="ds-menu ds-animate-popover absolute bottom-full left-0 z-40 mb-1.5 w-[164px] overflow-hidden rounded-[10px] bg-[var(--ds-bg-elevated)] p-1"
        >
          <div className="px-2 pt-1 pb-1 text-[10px] font-medium text-[var(--ds-text-muted)]">
            Background watch
          </div>
          {WATCH_CADENCE_OPTIONS.map((option, idx) => {
            const selected = option.value === value;
            const testKey = option.value === null ? "off" : String(option.value);
            return (
              <button
                key={testKey}
                type="button"
                role="option"
                aria-selected={selected}
                data-testid={`composer-watch-option-${testKey}`}
                onKeyDown={(event) => handleOptionKeyDown(event, idx)}
                onClick={() => {
                  setOpen(false);
                  onChange(option.value);
                }}
                className={`ds-focus-ring flex w-full cursor-pointer items-center justify-between gap-2 rounded-[6px] px-2 py-1.5 text-left text-[12px] transition-colors ${
                  selected
                    ? "bg-[var(--ds-bg-selected)] font-medium text-[var(--ds-text-primary)]"
                    : "font-normal text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <span>{option.menuLabel}</span>
                {selected && (
                  <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-accent)]" strokeWidth={2} />
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
});

interface ComposerIntegrationRailProps {
  activeSession: SessionSummary;
  integrationParent: SessionSummary | null;
  attachedChildren: readonly SessionSummary[];
  connectorDisplayName: string;
  onSelectSession: (sessionId: string, projectId: string) => Promise<void>;
  onAttachIntegration: (parentSessionId: string) => void;
  onToggleScopedTools: () => void;
  onChangeWatchInterval: (mins: number | null) => void;
  onInheritParentRoute: () => void;
}

const ComposerIntegrationRail = memo(function ComposerIntegrationRail({
  activeSession,
  integrationParent,
  attachedChildren,
  connectorDisplayName,
  onSelectSession,
  onAttachIntegration,
  onToggleScopedTools,
  onChangeWatchInterval,
  onInheritParentRoute,
}: ComposerIntegrationRailProps) {
  const meta = activeSession.integrationThread ?? null;

  if (!meta && attachedChildren.length === 0) {
    return null;
  }

  return (
    <div
      data-testid="composer-integration-rail"
      className="flex min-h-[31px] items-center justify-between gap-2 rounded-t-[12px] bg-[var(--ds-bg-subtle)] px-2.5 py-1 text-[11px]"
    >
      {meta ? (
        <>
          <div
            data-testid="composer-integration-rail-left"
            className="flex min-w-0 flex-1 items-center gap-1.5"
          >
            {meta.kind === "bridge" ? (
              <>
                <span
                  aria-hidden="true"
                  className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                    meta.linkedExternalChatId
                      ? "bg-[var(--ds-status-green-mid)]"
                      : "bg-[var(--ds-status-orange)]"
                  }`}
                />
                <ConnectorIcon
                  iconKey={meta.connectorId}
                  variant="brand"
                  className="h-3 w-3 shrink-0"
                />
                <span
                  data-testid="composer-bridge-status"
                  title={
                    meta.linkedExternalChatId
                      ? `Live 2-way bridge bound to ${meta.linkedExternalChatId} — replies here also send to ${connectorDisplayName}`
                      : `No paired channel link yet — pair ${connectorDisplayName} in Integrations or send /switch from mobile`
                  }
                  className="min-w-0 truncate font-medium text-[var(--ds-text-secondary)]"
                >
                  {meta.linkedExternalChatId
                    ? `Synced 2-way with ${connectorDisplayName}`
                    : `${connectorDisplayName} · Awaiting channel link`}
                </span>
                {meta.linkedExternalChatId && (
                  <span className="hidden shrink-0 rounded-[4px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[9.5px] text-[var(--ds-text-muted)] md:inline">
                    {meta.linkedExternalChatId}
                  </span>
                )}
              </>
            ) : (
              <>
                <ConnectorIcon
                  iconKey={meta.connectorId}
                  variant="brand"
                  className="h-3 w-3 shrink-0"
                />
                <button
                  type="button"
                  data-testid="composer-scope-toggle"
                  title="Toggle between connector-only tools and all project tools"
                  onClick={onToggleScopedTools}
                  className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-[5px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
                >
                  <ShieldCheck className="h-3 w-3 text-[var(--ds-accent)]" strokeWidth={1.75} />
                  <span>
                    {meta.scopedToolsOnly
                      ? `Scoped · ${connectorDisplayName}`
                      : "All project tools"}
                  </span>
                </button>
                {meta.readOnly && (
                  <span className="inline-flex shrink-0 items-center gap-0.5 rounded-[4px] bg-[var(--ds-bg-recessed)] px-1 py-0.5 font-mono text-[9.5px] text-[var(--ds-text-muted)]">
                    <Lock className="h-2.5 w-2.5" strokeWidth={1.8} />
                    RO
                  </span>
                )}
                <ComposerWatchMenu
                  sessionId={activeSession.id}
                  sessionTitle={activeSession.title}
                  value={meta.watchIntervalMins ?? null}
                  onChange={onChangeWatchInterval}
                />
              </>
            )}
            {integrationParent && (
              <span className="hidden min-w-0 truncate text-[var(--ds-text-muted)] sm:inline">
                · Visible in {integrationParent.title}
              </span>
            )}
          </div>
          <div className="flex shrink-0 items-center gap-1">
            {meta.routeInherited === false && integrationParent && (
              <button
                type="button"
                data-testid="composer-route-inherit-btn"
                title={`This sub-chat uses a pinned account/model. Click to inherit from ${integrationParent.title}.`}
                onClick={onInheritParentRoute}
                className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-[5px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <span>Pinned · Inherit</span>
              </button>
            )}
            {integrationParent && (
              <button
                type="button"
                data-testid="composer-back-to-parent-btn"
                onClick={() =>
                  void onSelectSession(integrationParent.id, integrationParent.projectId)
                }
                className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-[5px] px-1.5 py-0.5 text-[11px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <ArrowLeft className="h-3 w-3" strokeWidth={1.75} />
                <span className="max-w-[140px] truncate">{integrationParent.title}</span>
              </button>
            )}
          </div>
        </>
      ) : (
        <>
          <div className="-my-1 flex min-w-0 flex-1 items-center gap-1 overflow-x-auto py-1">
            <span
              aria-hidden="true"
              className="mr-0.5 h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-status-green-mid)]"
            />
            {attachedChildren.map((child) => {
              const childMeta = child.integrationThread;
              if (!childMeta) return null;
              return (
                <button
                  key={child.id}
                  type="button"
                  data-testid={`composer-child-chip-${child.id}`}
                  onClick={() => void onSelectSession(child.id, child.projectId)}
                  className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-[5px] px-1.5 py-0.5 text-[11px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  <ConnectorIcon
                    iconKey={childMeta.connectorId}
                    variant="brand"
                    className="h-3 w-3 shrink-0"
                  />
                  <span className="max-w-[120px] truncate">{child.title}</span>
                  {child.agentState === "working" && (
                    <span
                      aria-hidden="true"
                      title={`${child.title} working`}
                      className="h-1.5 w-1.5 shrink-0 animate-pulse rounded-full bg-[var(--ds-status-blue)]"
                    />
                  )}
                  {childMeta.unreadCount > 0 && (
                    <span className="inline-flex min-w-[14px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1 font-mono text-[9px] leading-3.5 font-semibold text-[var(--ds-accent)]">
                      {childMeta.unreadCount}
                    </span>
                  )}
                </button>
              );
            })}
          </div>
          <button
            type="button"
            data-testid="composer-rail-attach-btn"
            onClick={() => onAttachIntegration(activeSession.id)}
            className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-[5px] px-1.5 py-0.5 text-[11px] font-medium text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <Plus className="h-3 w-3" strokeWidth={1.8} />
            <span>Attach</span>
          </button>
        </>
      )}
    </div>
  );
});

interface ComposerDraftSectionProps {
  activeProjectId: string;
  activeSessionId: string | null;
  turnActive: boolean;
  activeSessionAgentWorking: boolean;
  selectedModel: SelectedModel | null;
  selectedEffort: ReasoningEffort;
  planMode: boolean;
  activeSkills: AppState["activeSkills"];
  peerAgents: readonly SessionSummary[];
  activeArenaRunning: boolean;
  activeSwarmRunning: boolean;
  activePersistentRunning: boolean;
  hasAttachments: boolean;
  composerDraftRequest: ComposerDraftRequest | null;
  clearComposerDraftRequest: AppActions["clearComposerDraftRequest"];
  getAttachments: () => { attachments: AttachedImageView[]; pendingFiles: File[] };
  clearAttachments: () => void;
  onPasteImages: (files: FileList | File[]) => Promise<void>;
  onShowNotice: (message: string, durationMs: number) => void;
  onCancelTurn: () => void;
  leftToolbar: ReactNode;
  permissionSwitcher: ReactNode;
  submitRef: MutableRefObject<(() => Promise<void>) | null>;
  setConversationPermissionMode: AppActions["setConversationPermissionMode"];
  setPlanMode: AppActions["setPlanMode"];
  togglePlanMode: AppActions["togglePlanMode"];
  startNewConversation: AppActions["startNewConversation"];
  setNewAgentModalOpen: AppActions["setNewAgentModalOpen"];
  compactActiveSession: AppActions["compactActiveSession"];
  undoLastCheckpoint: AppActions["undoLastCheckpoint"];
  openEvolveModal: AppActions["openEvolveModal"];
  openReflexes: AppActions["openReflexes"];
  openAutomationsHub: AppActions["openAutomationsHub"];
  openArena: AppActions["openArena"];
  launchQuickArena: AppActions["launchQuickArena"];
  openPersistent: AppActions["openPersistent"];
  launchQuickPersistent: AppActions["launchQuickPersistent"];
  openSwarm: AppActions["openSwarm"];
  launchQuickSwarm: AppActions["launchQuickSwarm"];
  sendMessage: AppActions["sendMessage"];
  enqueueMessage: AppActions["enqueueMessage"];
  sendSessionMail: AppActions["sendSessionMail"];
  getComposerDraft: AppActions["getComposerDraft"];
  setComposerDraft: AppActions["setComposerDraft"];
}

const ComposerDraftSection = memo(function ComposerDraftSection({
  activeProjectId,
  activeSessionId,
  turnActive,
  activeSessionAgentWorking,
  selectedModel,
  selectedEffort,
  planMode,
  activeSkills,
  peerAgents,
  activeArenaRunning,
  activeSwarmRunning,
  activePersistentRunning,
  hasAttachments,
  composerDraftRequest,
  clearComposerDraftRequest,
  getAttachments,
  clearAttachments,
  onPasteImages,
  onShowNotice,
  onCancelTurn,
  leftToolbar,
  permissionSwitcher,
  submitRef,
  setConversationPermissionMode,
  setPlanMode,
  togglePlanMode,
  startNewConversation,
  setNewAgentModalOpen,
  compactActiveSession,
  undoLastCheckpoint,
  openEvolveModal,
  openReflexes,
  openAutomationsHub,
  openArena,
  launchQuickArena,
  openPersistent,
  launchQuickPersistent,
  openSwarm,
  launchQuickSwarm,
  sendMessage,
  enqueueMessage,
  sendSessionMail,
  getComposerDraft,
  setComposerDraft,
}: ComposerDraftSectionProps) {
  const currentScopeKey = `${activeProjectId}:${activeSessionId ?? "new"}`;
  const draftKey = draftScopeKey(activeProjectId, activeSessionId);
  const draftKeyRef = useRef(draftKey);
  draftKeyRef.current = draftKey;

  const [draft, setDraft] = useState(() => getComposerDraft(draftKey));
  const [selectedMentionTarget, setSelectedMentionTarget] = useState<SelectedMentionTarget | null>(
    null,
  );
  const [menuDismissed, setMenuDismissed] = useState(false);
  const [selectedMenuIdx, setSelectedMenuIdx] = useState(0);

  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const mirrorRef = useRef<HTMLDivElement>(null);
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const lastLineCountRef = useRef(1);
  const resizeRafRef = useRef<number | null>(null);

  const updateDraft = useCallback(
    (nextValue: string) => {
      setDraft(nextValue);
      setComposerDraft(draftKeyRef.current, nextValue);
    },
    [setComposerDraft],
  );

  const lastScopeKeyRef = useRef(currentScopeKey);
  const lastDraftKeyRef = useRef(draftKey);
  useEffect(() => {
    if (lastScopeKeyRef.current !== currentScopeKey) {
      if (lastDraftKeyRef.current !== draftKey) {
        setComposerDraft(lastDraftKeyRef.current, draftRef.current);
        lastDraftKeyRef.current = draftKey;
        const restored = getComposerDraft(draftKey);
        setDraft(restored);
        setMenuDismissed(false);
        setSelectedMenuIdx(0);
        lastLineCountRef.current = Math.max(1, restored.split("\n").length);
        if (textareaRef.current && !SUPPORTS_FIELD_SIZING) {
          textareaRef.current.style.height = "";
          if (restored.length > 0) {
            textareaRef.current.style.height = `${Math.min(textareaRef.current.scrollHeight, 200)}px`;
          }
        }
      }
      lastScopeKeyRef.current = currentScopeKey;
      setSelectedMentionTarget(null);
    }
  }, [currentScopeKey, draftKey, getComposerDraft, setComposerDraft]);

  useEffect(() => {
    return () => {
      if (resizeRafRef.current !== null && typeof window !== "undefined") {
        window.cancelAnimationFrame(resizeRafRef.current);
      }
    };
  }, []);

  const slashCommands = useMemo(() => buildSlashCommands(activeSkills), [activeSkills]);
  const parsedSlash = useMemo(() => parseSlashInput(draft, slashCommands), [draft, slashCommands]);
  const filteredCommands = useMemo(
    () =>
      parsedSlash.isTypingCommand ? filterSlashCommands(slashCommands, parsedSlash.token) : [],
    [parsedSlash.isTypingCommand, parsedSlash.token, slashCommands],
  );
  const slashMenuOpen =
    !turnActive && parsedSlash.isTypingCommand && !menuDismissed && filteredCommands.length > 0;
  const activeMenuIdx =
    filteredCommands.length > 0 ? Math.min(selectedMenuIdx, filteredCommands.length - 1) : 0;

  const parsedDirectMail = useMemo(() => {
    const match = /^@([a-zA-Z0-9_-]+)\s+([\s\S]+)$/.exec(draft.trim());
    if (!match) return null;
    const handle = (match[1] ?? "").toLowerCase();
    const body = (match[2] ?? "").trim();
    const target = peerAgents.find((s) => s.agentName?.toLowerCase() === handle);
    if (!target || !body) return null;
    return { target, handle, body };
  }, [draft, peerAgents]);

  const mentionMatch = useMemo(() => {
    if (selectedMentionTarget || parsedDirectMail) return null;
    const match = /^@([^\n]*)$/.exec(draft);
    if (!match) return null;
    const query = (match[1] ?? "").trim().toLowerCase();
    const filtered =
      query.length === 0
        ? peerAgents
        : peerAgents.filter((s) => {
            const handle = (s.agentName ?? "").toLowerCase();
            const title = s.title.toLowerCase();
            return handle.includes(query) || title.includes(query);
          });
    return filtered.slice(0, MAX_MENTION_CANDIDATES);
  }, [draft, parsedDirectMail, peerAgents, selectedMentionTarget]);

  const mentionMenuOpen =
    !turnActive &&
    !slashMenuOpen &&
    !menuDismissed &&
    Boolean(mentionMatch && mentionMatch.length > 0);
  const activeMentionIdx =
    mentionMatch && mentionMatch.length > 0
      ? Math.min(selectedMenuIdx, mentionMatch.length - 1)
      : 0;

  const syncMirrorScroll = useCallback((el: HTMLTextAreaElement | null) => {
    if (el && mirrorRef.current) {
      mirrorRef.current.scrollTop = el.scrollTop;
    }
  }, []);

  const scheduleFallbackResize = useCallback(
    (el: HTMLTextAreaElement | null, nextValue: string) => {
      if (!el) return;
      if (SUPPORTS_FIELD_SIZING) {
        syncMirrorScroll(el);
        return;
      }
      const lineCount = nextValue.split("\n").length;
      const lineCountChanged = lineCount !== lastLineCountRef.current;
      lastLineCountRef.current = lineCount;

      if (!lineCountChanged && nextValue.length < 60) {
        syncMirrorScroll(el);
        return;
      }

      if (resizeRafRef.current !== null && typeof window !== "undefined") {
        window.cancelAnimationFrame(resizeRafRef.current);
      }
      if (typeof window !== "undefined" && typeof window.requestAnimationFrame === "function") {
        resizeRafRef.current = window.requestAnimationFrame(() => {
          resizeRafRef.current = null;
          el.style.height = "auto";
          el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
          syncMirrorScroll(el);
        });
      }
    },
    [syncMirrorScroll],
  );

  const resetDraft = useCallback(() => {
    updateDraft("");
    setSelectedMentionTarget(null);
    setMenuDismissed(false);
    setSelectedMenuIdx(0);
    lastLineCountRef.current = 1;
    if (resizeRafRef.current !== null && typeof window !== "undefined") {
      window.cancelAnimationFrame(resizeRafRef.current);
      resizeRafRef.current = null;
    }
    if (textareaRef.current) {
      if (!SUPPORTS_FIELD_SIZING) {
        textareaRef.current.style.height = "";
      }
      textareaRef.current.scrollTop = 0;
    }
    if (mirrorRef.current) {
      mirrorRef.current.scrollTop = 0;
    }
  }, [updateDraft]);

  useEffect(() => {
    if (!composerDraftRequest || composerDraftRequest.sessionId !== activeSessionId) {
      return;
    }
    const nextText = composerDraftRequest.text;
    updateDraft(nextText);
    setMenuDismissed(false);
    clearComposerDraftRequest();
    window.requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
      if (!SUPPORTS_FIELD_SIZING) {
        lastLineCountRef.current = nextText.split("\n").length;
        el.style.height = "auto";
        el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
      }
      syncMirrorScroll(el);
    });
  }, [
    activeSessionId,
    clearComposerDraftRequest,
    composerDraftRequest,
    syncMirrorScroll,
    updateDraft,
  ]);

  const executeBuiltinSlash = async (
    cmd: SlashCommandDef,
    args: string,
    currentAttachments: AttachedImageView[],
    currentPendingFiles: File[],
  ): Promise<boolean> => {
    const shas = currentAttachments.map((a) => a.sha256);

    if (cmd.name === "plan") {
      if (args.length === 0) {
        resetDraft();
        togglePlanMode();
        return true;
      }
      if (!selectedModel) return true;
      setPlanMode(true);
      resetDraft();
      clearAttachments();
      await sendMessage(args, shas, currentAttachments, currentPendingFiles);
      return true;
    }

    if (cmd.permissionMode) {
      if (args.length === 0) {
        resetDraft();
        await setConversationPermissionMode(cmd.permissionMode);
        return true;
      }
      if (!selectedModel) return true;
      resetDraft();
      clearAttachments();
      await setConversationPermissionMode(cmd.permissionMode);
      await sendMessage(args, shas, currentAttachments, currentPendingFiles);
      return true;
    }

    if (cmd.name === "compact") {
      resetDraft();
      await compactActiveSession(args.length > 0 ? args : null);
      return true;
    }

    if (cmd.name === "undo") {
      resetDraft();
      if (activeSessionId) {
        await undoLastCheckpoint(activeSessionId);
      }
      return true;
    }

    if (cmd.name === "new") {
      resetDraft();
      await startNewConversation();
      return true;
    }

    if (cmd.name === "agent") {
      resetDraft();
      setNewAgentModalOpen(true);
      return true;
    }

    if (cmd.name === "evolve") {
      resetDraft();
      openEvolveModal();
      return true;
    }

    if (cmd.name === "reflex") {
      resetDraft();
      openReflexes();
      return true;
    }

    if (cmd.name === "schedule" || cmd.name === "automate") {
      const trimmed = args.trim();
      if (trimmed.length === 0) {
        resetDraft();
        openAutomationsHub();
        return true;
      }
      if (!selectedModel) return true;
      resetDraft();
      clearAttachments();
      await sendMessage(
        `Help me set up a recurring automation: ${trimmed}\n\nCheck my available integrations and Custom MCPs with list_automation_capabilities, then propose the automation with create_automation so I can confirm it.`,
        shas,
        currentAttachments,
        currentPendingFiles,
      );
      return true;
    }

    if (cmd.name === "arena") {
      resetDraft();
      if (args.trim().length > 0) {
        void launchQuickArena(args.trim());
      } else {
        openArena("");
      }
      return true;
    }

    if (cmd.name === "persistent") {
      resetDraft();
      if (args.trim().length > 0) {
        void launchQuickPersistent(args.trim());
      } else {
        openPersistent("");
      }
      return true;
    }

    if (cmd.name === "swarm") {
      resetDraft();
      if (args.trim().length > 0) {
        void launchQuickSwarm(args.trim());
      } else {
        openSwarm("");
      }
      return true;
    }

    return false;
  };

  const acceptMenuCommand = (cmd: SlashCommandDef, preferInsert: boolean) => {
    if (!preferInsert && !cmd.takesArgs && cmd.kind === "builtin") {
      const { attachments, pendingFiles } = getAttachments();
      void executeBuiltinSlash(cmd, "", attachments, pendingFiles);
      return;
    }
    const nextValue = `${cmd.command} `;
    updateDraft(nextValue);
    setMenuDismissed(false);
    setSelectedMenuIdx(0);
    window.requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (el) {
        el.focus();
        el.setSelectionRange(nextValue.length, nextValue.length);
        scheduleFallbackResize(el, nextValue);
      }
    });
  };

  const selectMentionPeer = useCallback(
    (peer: SessionSummary) => {
      if (peer.agentName) {
        const nextValue = `@${peer.agentName} `;
        setSelectedMentionTarget(null);
        updateDraft(nextValue);
        setSelectedMenuIdx(0);
        window.requestAnimationFrame(() => {
          const el = textareaRef.current;
          if (el) {
            el.focus();
            el.setSelectionRange(nextValue.length, nextValue.length);
            scheduleFallbackResize(el, nextValue);
          }
        });
        return;
      }

      setSelectedMentionTarget({
        id: peer.id,
        label: peer.title,
        agentName: null,
        isBridge: peer.integrationThread?.kind === "bridge",
      });
      updateDraft("");
      setMenuDismissed(false);
      setSelectedMenuIdx(0);
      window.requestAnimationFrame(() => {
        const el = textareaRef.current;
        if (el) {
          el.focus();
          scheduleFallbackResize(el, "");
        }
      });
    },
    [scheduleFallbackResize, updateDraft],
  );

  const handleSubmit = async (overrideDraft?: string): Promise<boolean> => {
    const rawText = overrideDraft !== undefined ? overrideDraft : draft;
    const trimmed = rawText.trim();
    const { attachments: currentAttachments, pendingFiles: currentPendingFiles } = getAttachments();
    if (trimmed.length === 0 && currentAttachments.length === 0 && currentPendingFiles.length === 0)
      return false;

    const effectiveParsedSlash =
      overrideDraft !== undefined ? parseSlashInput(rawText, slashCommands) : parsedSlash;
    const effectiveDirectMail = (() => {
      if (overrideDraft === undefined) return parsedDirectMail;
      const match = /^@([a-zA-Z0-9_-]+)\s+([\s\S]+)$/.exec(trimmed);
      if (!match) return null;
      const handle = (match[1] ?? "").toLowerCase();
      const body = (match[2] ?? "").trim();
      const target = peerAgents.find((s) => s.agentName?.toLowerCase() === handle);
      if (!target || !body) return null;
      return { target, handle, body };
    })();

    const sessionBusy =
      turnActive ||
      activeSessionAgentWorking ||
      activeArenaRunning ||
      activePersistentRunning ||
      activeSwarmRunning;

    if (selectedMentionTarget && trimmed.length > 0 && !activeSwarmRunning) {
      const targetSpec = selectedMentionTarget.agentName
        ? `@${selectedMentionTarget.agentName}`
        : selectedMentionTarget.id;
      const targetDisplay = selectedMentionTarget.agentName
        ? `@${selectedMentionTarget.agentName}`
        : selectedMentionTarget.label;
      resetDraft();
      const res = await sendSessionMail({
        projectId: activeProjectId,
        fromSessionId: activeSessionId,
        target: targetSpec,
        body: trimmed,
        kind: "task",
        contextRefs: [],
        wake: !selectedMentionTarget.isBridge,
        recordInSenderTranscript: true,
        ...buildFallbackMailRoute(selectedModel, selectedEffort),
      });
      if (res) {
        onShowNotice(`Sent to ${targetDisplay}`, 2200);
      }
      return true;
    }

    if (effectiveDirectMail && !activeSwarmRunning) {
      resetDraft();
      const res = await sendSessionMail({
        projectId: activeProjectId,
        fromSessionId: activeSessionId,
        target: `@${effectiveDirectMail.handle}`,
        body: effectiveDirectMail.body,
        kind: "task",
        contextRefs: [],
        wake: true,
        recordInSenderTranscript: true,
        ...buildFallbackMailRoute(selectedModel, selectedEffort),
      });
      if (res) {
        onShowNotice(`Sent to @${effectiveDirectMail.handle}`, 2200);
      }
      return true;
    }

    if (sessionBusy && activeSessionId) {
      if (effectiveParsedSlash.command?.kind === "builtin") {
        return false;
      }
      const shas = currentAttachments.map((a) => a.sha256);
      resetDraft();
      clearAttachments();
      const queued = await enqueueMessage(
        trimmed,
        shas,
        currentAttachments,
        currentPendingFiles,
        activeSessionId,
      );
      return queued !== null;
    }

    if (effectiveParsedSlash.command?.kind === "builtin") {
      const handled = await executeBuiltinSlash(
        effectiveParsedSlash.command,
        effectiveParsedSlash.args,
        currentAttachments,
        currentPendingFiles,
      );
      if (handled) return true;
    }

    if (!selectedModel) return false;

    const shas = currentAttachments.map((a) => a.sha256);
    resetDraft();
    clearAttachments();
    await sendMessage(trimmed, shas, currentAttachments, currentPendingFiles);
    return true;
  };

  submitRef.current = async () => {
    await handleSubmit();
  };

  const handleVoiceInsertText = useCallback(
    (nextText: string, caretPos: number) => {
      updateDraft(nextText);
      setMenuDismissed(false);
      setSelectedMenuIdx(0);
      window.requestAnimationFrame(() => {
        const el = textareaRef.current;
        if (!el) return;
        el.focus();
        el.setSelectionRange(caretPos, caretPos);
        scheduleFallbackResize(el, nextText);
      });
    },
    [scheduleFallbackResize, updateDraft],
  );

  const handleVoiceAutoSend = async (nextText: string) => handleSubmit(nextText);

  const {
    voiceState,
    voiceEnabled,
    autoSend: voiceAutoSend,
    shortcutLabel: voiceShortcut,
    levelsRef: voiceLevelsRef,
    elapsedMsRef: voiceElapsedMsRef,
    startedAtLocalMsRef: voiceStartedAtLocalMsRef,
    starterDownloading: voiceStarterDownloading,
    starterDownloadProgress: voiceStarterDownloadProgress,
    startRecording: startVoiceRecording,
    finishRecording: finishVoiceRecording,
    cancelRecording: cancelVoiceRecording,
    dismissError: dismissVoiceError,
    downloadStarterModel: downloadVoiceStarterModel,
    cancelStarterDownload: cancelVoiceStarterDownload,
    openVoiceSettings,
  } = useComposerVoice({
    scopeKey: currentScopeKey,
    turnActive,
    draftRef,
    textareaRef,
    onInsertText: handleVoiceInsertText,
    onAutoSend: handleVoiceAutoSend,
    onShowNotice,
  });

  const voiceActive = voiceState.phase !== "idle";

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.nativeEvent.isComposing) {
      return;
    }

    if (mentionMenuOpen && mentionMatch) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setSelectedMenuIdx((prev) => (prev + 1) % mentionMatch.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setSelectedMenuIdx((prev) => (prev - 1 + mentionMatch.length) % mentionMatch.length);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setMenuDismissed(true);
        return;
      }
      if (event.key === "Tab" || (event.key === "Enter" && !event.shiftKey)) {
        const chosen = mentionMatch[activeMentionIdx];
        if (chosen) {
          event.preventDefault();
          selectMentionPeer(chosen);
          return;
        }
      }
    }

    if (event.key === "Backspace" && draft.length === 0 && selectedMentionTarget) {
      event.preventDefault();
      setSelectedMentionTarget(null);
      return;
    }

    if (slashMenuOpen) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setSelectedMenuIdx((prev) => (prev + 1) % filteredCommands.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setSelectedMenuIdx(
          (prev) => (prev - 1 + filteredCommands.length) % filteredCommands.length,
        );
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setMenuDismissed(true);
        return;
      }
      if (event.key === "Tab") {
        const chosen = filteredCommands[activeMenuIdx];
        if (chosen) {
          event.preventDefault();
          acceptMenuCommand(chosen, true);
        }
        return;
      }
      if (event.key === "Enter" && !event.shiftKey) {
        const chosen = filteredCommands[activeMenuIdx];
        if (chosen) {
          event.preventDefault();
          const isExactTyped = parsedSlash.token.toLowerCase() === chosen.command.toLowerCase();
          if (isExactTyped) {
            void handleSubmit();
          } else {
            acceptMenuCommand(chosen, false);
          }
          return;
        }
      }
    }

    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void handleSubmit();
    }
  };

  const handlePaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const items = event.clipboardData?.items;
    if (!items) return;
    const imageFiles: File[] = [];
    for (const item of Array.from(items)) {
      if (item.type.startsWith("image/")) {
        const file = item.getAsFile();
        if (file) imageFiles.push(file);
      }
    }
    if (imageFiles.length > 0) {
      event.preventDefault();
      void onPasteImages(imageFiles);
    }
  };

  const hasHighlightedSlash = parsedSlash.command !== null;
  const sessionBusy =
    turnActive ||
    activeSessionAgentWorking ||
    activeArenaRunning ||
    activePersistentRunning ||
    activeSwarmRunning;
  const hasDraftOrAttachments = draft.trim().length > 0 || hasAttachments;
  const canQueueWhileBusy =
    sessionBusy &&
    activeSessionId !== null &&
    hasDraftOrAttachments &&
    parsedSlash.command?.kind !== "builtin";
  const canSend =
    !turnActive &&
    (isStandaloneBuiltinSlash(parsedSlash) ||
      Boolean(parsedDirectMail) ||
      Boolean(selectedMentionTarget && draft.trim().length > 0) ||
      canQueueWhileBusy ||
      (selectedModel !== null && hasDraftOrAttachments));

  return (
    <>
      {mentionMenuOpen && mentionMatch && (
        <div
          role="listbox"
          aria-label="Mention agent session"
          data-testid="agent-mention-menu"
          className="ds-menu ds-animate-popover absolute right-0 bottom-full left-0 z-40 mb-2 max-h-52 overflow-y-auto rounded-[12px] bg-[var(--ds-bg-elevated)] p-1"
        >
          {mentionMatch.map((peer, idx) => {
            const isSelected = idx === activeMentionIdx;
            return (
              <button
                key={peer.id}
                type="button"
                role="option"
                data-testid={`mention-option-${peer.id}`}
                aria-selected={isSelected}
                onMouseEnter={() => setSelectedMenuIdx(idx)}
                onClick={() => selectMentionPeer(peer)}
                className={`ds-focus-ring flex w-full items-center justify-between gap-3 rounded-[6px] px-3 py-1.5 text-left text-[12.5px] transition-colors ${
                  isSelected
                    ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                {peer.agentName ? (
                  <>
                    <span className="shrink-0 font-mono text-[var(--ds-accent)]">
                      @{peer.agentName}
                    </span>
                    <span className="truncate text-[11.5px] text-[var(--ds-text-muted)]">
                      {peer.title}
                    </span>
                  </>
                ) : peer.integrationThread ? (
                  <>
                    <span className="flex min-w-0 items-center gap-1.5 truncate font-medium text-[var(--ds-text-primary)]">
                      <ConnectorIcon
                        iconKey={peer.integrationThread.connectorId}
                        variant="brand"
                        className="h-3.5 w-3.5 shrink-0"
                      />
                      <span className="truncate">{peer.title}</span>
                    </span>
                    <span className="shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                      {peer.integrationThread.kind === "bridge" ? "bridge" : "mcp"}
                    </span>
                  </>
                ) : (
                  <>
                    <span className="flex min-w-0 items-center gap-1.5 truncate font-medium text-[var(--ds-text-primary)]">
                      <MessageSquare
                        className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                        strokeWidth={1.6}
                      />
                      <span className="truncate">{peer.title}</span>
                    </span>
                    <span className="shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                      chat
                    </span>
                  </>
                )}
              </button>
            );
          })}
        </div>
      )}

      {slashMenuOpen && (
        <div
          role="listbox"
          aria-label="Slash commands"
          data-testid="slash-command-menu"
          className="ds-menu ds-animate-popover absolute right-0 bottom-full left-0 z-40 mb-2 max-h-64 overflow-y-auto rounded-[12px] bg-[var(--ds-bg-elevated)] p-1"
        >
          {filteredCommands.map((cmd, idx) => {
            const isSelected = idx === activeMenuIdx;
            const Icon = SLASH_COMMAND_ICONS[cmd.icon];
            return (
              <button
                key={cmd.command}
                type="button"
                role="option"
                aria-selected={isSelected}
                data-testid={`slash-command-item-${cmd.name}`}
                onMouseDown={(event) => event.preventDefault()}
                onMouseEnter={() => setSelectedMenuIdx(idx)}
                onClick={() => acceptMenuCommand(cmd, false)}
                className={`ds-focus-ring flex w-full items-center gap-2.5 rounded-[6px] px-3 py-1.5 text-left transition-colors ${
                  isSelected ? "bg-[var(--ds-bg-hover)]" : "hover:bg-[var(--ds-bg-hover)]"
                }`}
              >
                <Icon
                  aria-hidden="true"
                  className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.75}
                />
                <span className="shrink-0 text-[13px] font-medium text-[var(--ds-text-primary)]">
                  {cmd.name}
                </span>
                <span className="truncate text-[12.5px] text-[var(--ds-text-secondary)]">
                  {cmd.description}
                </span>
              </button>
            );
          })}
        </div>
      )}

      <ComposerVoiceErrorBar
        error={voiceState.phase === "idle" ? voiceState.error : null}
        starterDownloading={voiceStarterDownloading}
        starterDownloadProgress={voiceStarterDownloadProgress}
        onDownloadStarter={() => void downloadVoiceStarterModel()}
        onCancelDownload={() => void cancelVoiceStarterDownload()}
        onOpenSettings={openVoiceSettings}
        onDismiss={dismissVoiceError}
      />

      <div className="px-3.5 pt-3 pb-1">
        {selectedMentionTarget && (
          <div className="mb-1.5 flex items-center gap-1.5">
            <span
              data-testid="composer-mention-chip"
              className="inline-flex max-w-full items-center gap-1.5 rounded-full bg-[var(--ds-accent-soft)] px-2.5 py-0.5 text-[11.5px] font-medium text-[var(--ds-accent)]"
            >
              <span className="truncate">
                To:{" "}
                {selectedMentionTarget.agentName
                  ? `@${selectedMentionTarget.agentName}`
                  : selectedMentionTarget.label}
              </span>
              <button
                type="button"
                data-testid="composer-mention-chip-clear"
                aria-label="Clear mention target"
                onClick={() => {
                  setSelectedMentionTarget(null);
                  textareaRef.current?.focus();
                }}
                className="ds-focus-ring shrink-0 cursor-pointer rounded-full p-0.5 opacity-75 transition-opacity hover:opacity-100"
              >
                <X className="h-3 w-3" strokeWidth={1.8} />
              </button>
            </span>
          </div>
        )}
        {parsedSlash.command &&
          (parsedSlash.command.name === "schedule" || parsedSlash.command.name === "automate") && (
            <div className="mb-1.5 flex items-center gap-1.5">
              <span
                data-testid="composer-schedule-chip"
                className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-accent-soft)] px-2.5 py-0.5 text-[11.5px] font-medium text-[var(--ds-accent)]"
              >
                <Clock className="h-3 w-3" strokeWidth={1.8} />
                <span>schedule</span>
                <span className="text-[10.5px] font-normal opacity-80">
                  Describe what to automate — press Enter to create in chat
                </span>
              </span>
            </div>
          )}
        <div className="relative w-full">
          {hasHighlightedSlash && parsedSlash.command && (
            <div
              ref={mirrorRef}
              aria-hidden="true"
              className={`pointer-events-none absolute inset-0 max-h-[200px] min-h-[24px] overflow-hidden select-none ${COMPOSER_TEXT_CLASSES}`}
            >
              <span
                data-testid="composer-slash-highlight"
                className={`font-medium ${parsedSlash.command.colorClass}`}
              >
                {parsedSlash.token}
              </span>
              <span className="text-[var(--ds-text-primary)]">{parsedSlash.rawRest}</span>
              {draft.endsWith("\n") ? "\n" : null}
            </div>
          )}
          <textarea
            ref={textareaRef}
            rows={1}
            value={draft}
            readOnly={voiceActive}
            data-testid="chat-input"
            aria-label="Message input"
            placeholder={
              selectedMentionTarget
                ? `Message ${selectedMentionTarget.label}…`
                : activePersistentRunning
                  ? "Queue steering for next cycle (or click → to inject mid-cycle)…"
                  : activeSwarmRunning
                    ? "Queue message for Swarm or @worker (or click → to steer now)…"
                    : activeArenaRunning
                      ? "Queue follow-up or steer contenders…"
                      : turnActive || activeSessionAgentWorking
                        ? "Queue a message while Seri works…"
                        : selectedModel
                          ? planMode
                            ? `Plan with ${selectedModel.displayName}... (type / for commands)`
                            : `Ask ${selectedModel.displayName}... (type / for commands)`
                          : "Configure a model in Settings to start chatting..."
            }
            onChange={(event) => {
              const nextValue = event.target.value;
              updateDraft(nextValue);
              setMenuDismissed(false);
              setSelectedMenuIdx(0);
              scheduleFallbackResize(event.target, nextValue);
            }}
            onScroll={(event) => syncMirrorScroll(event.currentTarget)}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
            className={`relative block max-h-[200px] min-h-[24px] resize-none overflow-y-auto bg-transparent p-0 [field-sizing:content] placeholder:text-[var(--ds-text-muted)] focus:outline-none ${COMPOSER_TEXT_CLASSES} ${
              hasHighlightedSlash
                ? "text-transparent caret-[var(--ds-text-primary)] selection:bg-[var(--ds-accent-soft)]"
                : "text-[var(--ds-text-primary)]"
            }`}
          />
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 px-2.5 pt-1 pb-2.5">
        {voiceState.phase !== "idle" ? (
          <ComposerVoiceBar
            voiceState={voiceState}
            levelsRef={voiceLevelsRef}
            elapsedMsRef={voiceElapsedMsRef}
            startedAtLocalMsRef={voiceStartedAtLocalMsRef}
            autoSend={voiceAutoSend}
            turnActive={turnActive}
            onFinish={(forceInsertOnly) => void finishVoiceRecording(forceInsertOnly)}
            onCancel={() => void cancelVoiceRecording()}
            onCancelTurn={onCancelTurn}
          />
        ) : (
          <>
            {leftToolbar}

            <div className="flex items-center gap-1.5">
              {permissionSwitcher}
              {voiceEnabled && (
                <button
                  type="button"
                  data-testid="chat-voice-btn"
                  aria-label="Voice input"
                  title={`Voice input (${voiceShortcut})`}
                  onClick={() => void startVoiceRecording()}
                  className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  <Mic className="h-3.5 w-3.5" strokeWidth={1.5} />
                </button>
              )}
              {turnActive ? (
                <>
                  {canQueueWhileBusy && (
                    <button
                      type="button"
                      data-testid="chat-queue-btn"
                      aria-label="Queue message"
                      title="Queue message (Enter)"
                      onClick={() => void handleSubmit()}
                      className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
                    >
                      <ArrowUp className="h-3.5 w-3.5" strokeWidth={2} />
                    </button>
                  )}
                  <button
                    type="button"
                    data-testid="chat-stop-btn"
                    aria-label="Stop generating"
                    title="Stop generating"
                    onClick={onCancelTurn}
                    className="ds-border ds-focus-ring inline-flex h-7 items-center gap-1.5 rounded-[6px] bg-[var(--ds-danger-bg)] px-2.5 text-xs font-medium text-[var(--ds-danger-text)] transition-colors hover:bg-[var(--ds-danger-bg-hover)]"
                  >
                    <Square className="h-3 w-3 fill-current" strokeWidth={1.5} />
                    <span>Stop</span>
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  disabled={!canSend}
                  data-testid="chat-send-btn"
                  aria-label={sessionBusy ? "Queue message" : "Send message"}
                  title={sessionBusy ? "Queue message (Enter)" : "Send message (Enter)"}
                  onClick={() => void handleSubmit()}
                  className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:pointer-events-none disabled:bg-[var(--ds-bg-recessed)] disabled:text-[var(--ds-text-muted)]"
                >
                  <ArrowUp className="h-3.5 w-3.5" strokeWidth={2} />
                </button>
              )}
            </div>
          </>
        )}
      </div>
    </>
  );
});

export const ChatComposer = memo(function ChatComposer() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const projectSessions =
    useAppSelector((s) => s.sessionsByProject[s.activeProjectId]) ?? EMPTY_SESSIONS;
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const turnActive = useAppSelector((s) =>
    s.activeSessionId ? Boolean(s.activeStreamingSessionIds[s.activeSessionId]) : false,
  );
  const activeSessionAgentWorking = useAppSelector((s) =>
    s.activeSessionId ? s.sessionsById[s.activeSessionId]?.agentState === "working" : false,
  );
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const selectedEffort = useAppSelector((s) => s.selectedEffort);
  const planMode = useAppSelector((s) => s.planMode);
  const activeSkills = useAppSelector((s) => s.activeSkills);
  const composerDraftRequest = useAppSelector((s) => s.composerDraftRequest);

  const clearComposerDraftRequest = useAppSelector((s) => s.clearComposerDraftRequest);
  const setConversationPermissionMode = useAppSelector((s) => s.setConversationPermissionMode);
  const setPlanMode = useAppSelector((s) => s.setPlanMode);
  const togglePlanMode = useAppSelector((s) => s.togglePlanMode);
  const startNewConversation = useAppSelector((s) => s.startNewConversation);
  const setNewAgentModalOpen = useAppSelector((s) => s.setNewAgentModalOpen);
  const compactActiveSession = useAppSelector((s) => s.compactActiveSession);
  const undoLastCheckpoint = useAppSelector((s) => s.undoLastCheckpoint);
  const openEvolveModal = useAppSelector((s) => s.openEvolveModal);
  const openReflexes = useAppSelector((s) => s.openReflexes);
  const openAutomationsHub = useAppSelector((s) => s.openAutomationsHub);
  const openArena = useAppSelector((s) => s.openArena);
  const launchQuickArena = useAppSelector((s) => s.launchQuickArena);
  const openPersistent = useAppSelector((s) => s.openPersistent);
  const launchQuickPersistent = useAppSelector((s) => s.launchQuickPersistent);
  const openSwarm = useAppSelector((s) => s.openSwarm);
  const launchQuickSwarm = useAppSelector((s) => s.launchQuickSwarm);
  const activeArenaRunning = useAppSelector((s) =>
    s.activeSessionId ? Boolean(s.activeModeRunningIds.arena[s.activeSessionId]) : false,
  );
  const activeSwarmRunning = useAppSelector((s) =>
    s.activeSessionId ? Boolean(s.activeModeRunningIds.swarm[s.activeSessionId]) : false,
  );
  const activePersistentRunning = useAppSelector((s) =>
    s.activeSessionId ? Boolean(s.activeModeRunningIds.persistent[s.activeSessionId]) : false,
  );
  const swarmExcludedKey = useAppSelector((s) => {
    const runs = Object.values(s.swarmRunsBySession);
    if (runs.length === 0) return "";
    let key = "";
    for (let i = 0; i < runs.length; i += 1) {
      const run = runs[i];
      if (!run) continue;
      key += `P:${run.sessionId}\0`;
      for (let j = 0; j < run.workers.length; j += 1) {
        const worker = run.workers[j];
        if (worker) {
          key += `W:${worker.sessionId}\0`;
        }
      }
    }
    return key;
  });
  const sendMessage = useAppSelector((s) => s.sendMessage);
  const enqueueMessage = useAppSelector((s) => s.enqueueMessage);
  const sendSessionMail = useAppSelector((s) => s.sendSessionMail);
  const getComposerDraft = useAppSelector((s) => s.getComposerDraft);
  const setComposerDraft = useAppSelector((s) => s.setComposerDraft);
  const cancelActiveTurn = useAppSelector((s) => s.cancelActiveTurn);
  const attachImage = useAppSelector((s) => s.attachImage);
  const selectSession = useAppSelector((s) => s.selectSession);
  const openAttachIntegrationModal = useAppSelector((s) => s.openAttachIntegrationModal);
  const updateIntegrationThread = useAppSelector((s) => s.updateIntegrationThread);
  const inheritParentSessionRoute = useAppSelector((s) => s.inheritParentSessionRoute);
  const connectorDescriptors = useAppSelector((s) => s.connectorDescriptors);

  const activeSession = useMemo(
    () =>
      activeSessionId ? (projectSessions.find((s) => s.id === activeSessionId) ?? null) : null,
    [activeSessionId, projectSessions],
  );
  const activeIntegrationMeta = activeSession?.integrationThread ?? null;
  const integrationParent = useMemo(() => {
    if (!activeIntegrationMeta || !activeSession?.parentSessionId) {
      return null;
    }
    return projectSessions.find((s) => s.id === activeSession.parentSessionId) ?? null;
  }, [activeIntegrationMeta, activeSession?.parentSessionId, projectSessions]);
  const attachedChildren = useMemo(() => {
    if (!activeSession || activeIntegrationMeta) {
      return EMPTY_SESSIONS;
    }
    const kids = projectSessions.filter(
      (s) => s.integrationThread != null && s.parentSessionId === activeSession.id,
    );
    return kids.length === 0 ? EMPTY_SESSIONS : kids;
  }, [activeIntegrationMeta, activeSession, projectSessions]);
  const activeConnectorDisplayName = useMemo(() => {
    if (!activeIntegrationMeta) return "";
    return formatIntegrationDisplayName(activeIntegrationMeta.connectorId, connectorDescriptors);
  }, [activeIntegrationMeta, connectorDescriptors]);

  const [attachments, setAttachments] = useState<AttachedImageView[]>([]);
  const [pendingDraftImages, setPendingDraftImages] = useState<PendingDraftImage[]>([]);
  const [attachmentError, setAttachmentError] = useState<string | null>(null);
  const [mailSentNotice, setMailSentNotice] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);

  const lastSessionIdRef = useRef<string | null>(activeSessionId);
  const attachmentsRef = useRef<AttachedImageView[]>(attachments);
  const pendingDraftImagesRef = useRef<PendingDraftImage[]>(pendingDraftImages);
  const mailNoticeTimerRef = useRef<number | null>(null);
  const submitDraftRef = useRef<(() => Promise<void>) | null>(null);

  attachmentsRef.current = attachments;
  pendingDraftImagesRef.current = pendingDraftImages;

  useEffect(() => {
    return () => {
      revokePendingPreviews(pendingDraftImagesRef.current);
      if (mailNoticeTimerRef.current !== null && typeof window !== "undefined") {
        window.clearTimeout(mailNoticeTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    if (lastSessionIdRef.current !== activeSessionId) {
      lastSessionIdRef.current = activeSessionId;
      setAttachments([]);
      setPendingDraftImages((prev) => {
        revokePendingPreviews(prev);
        return [];
      });
      setAttachmentError(null);
    }
  }, [activeSessionId]);

  const peerAgents = useMemo(() => {
    if (projectSessions.length === 0) {
      return EMPTY_SESSIONS;
    }
    if (activeIntegrationMeta) {
      return integrationParent ? [integrationParent] : EMPTY_SESSIONS;
    }
    const swarmWorkerIds = new Set<string>();
    const swarmParentIds = new Set<string>();
    if (swarmExcludedKey.length > 0) {
      for (const token of swarmExcludedKey.split("\0")) {
        if (token.startsWith("P:")) {
          swarmParentIds.add(token.slice(2));
        } else if (token.startsWith("W:")) {
          swarmWorkerIds.add(token.slice(2));
        }
      }
    }
    for (const s of projectSessions) {
      if (s.title.startsWith("Swarm · ")) {
        swarmParentIds.add(s.id);
      }
    }

    const filtered = projectSessions.filter((s) => {
      if (s.id === activeSessionId) return false;
      if (swarmWorkerIds.has(s.id)) return false;
      if (s.parentSessionId && swarmParentIds.has(s.parentSessionId)) return false;
      if (s.integrationThread && s.parentSessionId !== activeSessionId) return false;
      return true;
    });
    if (filtered.length === 0) {
      return EMPTY_SESSIONS;
    }
    return filtered.sort((a, b) => {
      const aNamed = Boolean(a.agentName);
      const bNamed = Boolean(b.agentName);
      if (aNamed !== bNamed) return aNamed ? -1 : 1;
      const aChild = Boolean(a.integrationThread);
      const bChild = Boolean(b.integrationThread);
      if (aChild !== bChild) return aChild ? -1 : 1;
      return b.updatedAtMs - a.updatedAtMs;
    });
  }, [
    activeIntegrationMeta,
    activeSessionId,
    integrationParent,
    projectSessions,
    swarmExcludedKey,
  ]);

  const showMailSentNotice = useCallback((message: string, durationMs: number) => {
    setMailSentNotice(message);
    if (mailNoticeTimerRef.current !== null && typeof window !== "undefined") {
      window.clearTimeout(mailNoticeTimerRef.current);
    }
    mailNoticeTimerRef.current = window.setTimeout(() => {
      mailNoticeTimerRef.current = null;
      setMailSentNotice(null);
    }, durationMs);
  }, []);

  const handleImageFiles = useCallback(
    async (files: FileList | File[]) => {
      const list = Array.from(files).filter((file) => file.type.startsWith("image/"));
      if (list.length === 0) return;

      setAttachmentError(null);
      const sessionId = activeSessionId;

      if (!sessionId) {
        const nextItems: PendingDraftImage[] = [];
        for (const file of list) {
          if (file.size > MAX_IMAGE_BYTES) {
            setAttachmentError(`"${file.name}" exceeds the 4 MiB image limit.`);
            continue;
          }
          const previewUrl =
            typeof URL !== "undefined" && typeof URL.createObjectURL === "function"
              ? URL.createObjectURL(file)
              : "";
          nextItems.push({
            id: `${file.name}:${file.size}:${file.lastModified}:${Math.random().toString(36).slice(2, 8)}`,
            file,
            previewUrl,
            mime: file.type || "image/png",
            bytes: file.size,
          });
        }
        if (nextItems.length > 0) {
          setPendingDraftImages((prev) => [...prev, ...nextItems]);
        }
        return;
      }

      for (const file of list) {
        if (file.size > MAX_IMAGE_BYTES) {
          setAttachmentError(`"${file.name}" exceeds the 4 MiB image limit.`);
          continue;
        }
        const attached = await attachImage(sessionId, file);
        if (attached) {
          setAttachments((prev) =>
            prev.some((item) => item.sha256 === attached.sha256) ? prev : [...prev, attached],
          );
        }
      }
    },
    [activeSessionId, attachImage],
  );

  const getAttachments = useCallback(
    () => ({
      attachments: attachmentsRef.current,
      pendingFiles: pendingDraftImagesRef.current.map((item) => item.file),
    }),
    [],
  );

  const clearAttachments = useCallback(() => {
    setAttachments([]);
    setPendingDraftImages((prev) => {
      revokePendingPreviews(prev);
      return [];
    });
    setAttachmentError(null);
  }, []);

  const handleRemoveAttachment = useCallback((sha256: string) => {
    setAttachments((prev) => prev.filter((item) => item.sha256 !== sha256));
  }, []);

  const handleRemovePendingImage = useCallback((id: string) => {
    setPendingDraftImages((prev) => {
      const target = prev.find((p) => p.id === id);
      if (target) revokePendingPreviews([target]);
      return prev.filter((p) => p.id !== id);
    });
  }, []);

  const handleExitPlanMode = useCallback(() => {
    setPlanMode(false);
  }, [setPlanMode]);

  const handleCancelActiveTurn = useCallback(() => {
    void cancelActiveTurn(activeSessionId ?? undefined);
  }, [activeSessionId, cancelActiveTurn]);

  const handleFormSubmit = useCallback((event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    void submitDraftRef.current?.();
  }, []);

  const handleDragOver = useCallback(
    (event: DragEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (!dragging) setDragging(true);
    },
    [dragging],
  );

  const handleDragLeave = useCallback((event: DragEvent<HTMLFormElement>) => {
    if (event.currentTarget.contains(event.relatedTarget as Node | null)) {
      return;
    }
    setDragging(false);
  }, []);

  const handleDrop = useCallback(
    (event: DragEvent<HTMLFormElement>) => {
      event.preventDefault();
      setDragging(false);
      if (event.dataTransfer?.files && event.dataTransfer.files.length > 0) {
        void handleImageFiles(event.dataTransfer.files);
      }
    },
    [handleImageFiles],
  );

  const handleToggleScopedTools = useCallback(() => {
    if (!activeSession || !activeIntegrationMeta) return;
    void updateIntegrationThread({
      sessionId: activeSession.id,
      scopedToolsOnly: !activeIntegrationMeta.scopedToolsOnly,
    });
  }, [activeIntegrationMeta, activeSession, updateIntegrationThread]);

  const handleChangeWatchInterval = useCallback(
    (mins: number | null) => {
      if (!activeSession || !activeIntegrationMeta) return;
      void updateIntegrationThread({
        sessionId: activeSession.id,
        watchIntervalMins: mins,
      });
    },
    [activeIntegrationMeta, activeSession, updateIntegrationThread],
  );

  const handleInheritParentRoute = useCallback(() => {
    if (!activeSession || !activeIntegrationMeta) return;
    void inheritParentSessionRoute(activeSession.id);
  }, [activeIntegrationMeta, activeSession, inheritParentSessionRoute]);

  const leftToolbar = useMemo(
    () => (
      <ComposerLeftToolbar
        turnActive={turnActive}
        planMode={planMode}
        onAttachFiles={handleImageFiles}
        onExitPlanMode={handleExitPlanMode}
      />
    ),
    [handleExitPlanMode, handleImageFiles, planMode, turnActive],
  );

  const permissionSwitcher = useMemo(
    () => <PermissionSwitcher disabled={turnActive} />,
    [turnActive],
  );

  const hasAttachments = attachments.length + pendingDraftImages.length > 0;

  return (
    <form
      onSubmit={handleFormSubmit}
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
      className={`relative rounded-[12px] transition-shadow ${
        dragging
          ? "bg-[var(--ds-bg-recessed)] shadow-[var(--ds-shadow-border-medium)]"
          : "bg-[var(--ds-bg-elevated)] focus-within:shadow-[var(--ds-shadow-border-hover)]"
      }`}
    >
      {activeSession && (
        <ComposerIntegrationRail
          activeSession={activeSession}
          integrationParent={integrationParent}
          attachedChildren={attachedChildren}
          connectorDisplayName={activeConnectorDisplayName}
          onSelectSession={selectSession}
          onAttachIntegration={openAttachIntegrationModal}
          onToggleScopedTools={handleToggleScopedTools}
          onChangeWatchInterval={handleChangeWatchInterval}
          onInheritParentRoute={handleInheritParentRoute}
        />
      )}

      {mailSentNotice && (
        <div
          data-testid="composer-mail-sent-notice"
          className="px-3.5 pt-2 font-mono text-[11px] text-[var(--ds-success-text)]"
        >
          {mailSentNotice}
        </div>
      )}

      <ComposerAttachmentsStrip
        attachments={attachments}
        pendingDraftImages={pendingDraftImages}
        attachmentError={attachmentError}
        onRemoveAttachment={handleRemoveAttachment}
        onRemovePendingImage={handleRemovePendingImage}
      />

      <ComposerDraftSection
        activeProjectId={activeProjectId}
        activeSessionId={activeSessionId}
        turnActive={turnActive}
        activeSessionAgentWorking={activeSessionAgentWorking}
        selectedModel={selectedModel}
        selectedEffort={selectedEffort}
        planMode={planMode}
        activeSkills={activeSkills}
        peerAgents={peerAgents}
        activeArenaRunning={activeArenaRunning}
        activeSwarmRunning={activeSwarmRunning}
        activePersistentRunning={activePersistentRunning}
        hasAttachments={hasAttachments}
        composerDraftRequest={composerDraftRequest}
        clearComposerDraftRequest={clearComposerDraftRequest}
        getAttachments={getAttachments}
        clearAttachments={clearAttachments}
        onPasteImages={handleImageFiles}
        onShowNotice={showMailSentNotice}
        onCancelTurn={handleCancelActiveTurn}
        leftToolbar={leftToolbar}
        permissionSwitcher={permissionSwitcher}
        submitRef={submitDraftRef}
        setConversationPermissionMode={setConversationPermissionMode}
        setPlanMode={setPlanMode}
        togglePlanMode={togglePlanMode}
        startNewConversation={startNewConversation}
        setNewAgentModalOpen={setNewAgentModalOpen}
        compactActiveSession={compactActiveSession}
        undoLastCheckpoint={undoLastCheckpoint}
        openEvolveModal={openEvolveModal}
        openReflexes={openReflexes}
        openAutomationsHub={openAutomationsHub}
        openArena={openArena}
        launchQuickArena={launchQuickArena}
        openPersistent={openPersistent}
        launchQuickPersistent={launchQuickPersistent}
        openSwarm={openSwarm}
        launchQuickSwarm={launchQuickSwarm}
        sendMessage={sendMessage}
        enqueueMessage={enqueueMessage}
        sendSessionMail={sendSessionMail}
        getComposerDraft={getComposerDraft}
        setComposerDraft={setComposerDraft}
      />
    </form>
  );
});

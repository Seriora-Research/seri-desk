import {
  AlertTriangle,
  ArrowUpRight,
  Brain,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  GitFork,
  Mail,
  RotateCcw,
  Send,
  Undo2,
} from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import type {
  AttachedImageView,
  ChatMessageView_Serialize,
  McpAppViewSummary_Serialize,
  MessagePartView_Serialize,
} from "../../bindings/tauri";
import { ArtifactPreviewModal } from "../../components/ArtifactPreviewModal";
import { RelativeTime } from "../../lib/relativeTime";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon, formatIntegrationDisplayName } from "../connectors/ConnectorIcon";
import { McpAppHostFrame } from "../mcp-apps/McpAppHostFrame";
import { useMcpAppBridge } from "../mcp-apps/useMcpAppBridge";
import {
  type ActiveStreamState,
  formatAccountRoutePill,
  formatCostReport,
  formatLatency,
  formatShortRouteBadge,
  formatTokenCount,
  getAvailableCatalogModels,
  modelKey,
  routePillClassName,
  type SelectedModel,
  type ToolActivityItem,
  type TurnMetadata,
  toSelectedModel,
} from "./chatModels";
import { MarkdownContent } from "./MarkdownContent";
import {
  buildFallbackMailRoute,
  type ParsedSessionMailBlock,
  type ParsedSessionMailReply,
  parseExternalMessage,
  parseSessionMailBlocks,
  parseSessionMailReply,
} from "./sessionMail";
import { TurnWorkDisclosure } from "./ToolActivityCard";
import { useSmoothedStreamText } from "./useSmoothedStreamText";

const ConnectedMcpAppFrame = memo(function ConnectedMcpAppFrame({
  view,
}: {
  view: McpAppViewSummary_Serialize;
}) {
  const bridge = useMcpAppBridge(view);
  return <McpAppHostFrame view={view} {...bridge} />;
});

function SessionMailReplyHeader({ reply }: { reply: ParsedSessionMailReply }) {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const selectSession = useAppSelector((s) => s.selectSession);
  const targetSession = useAppSelector((s) => s.sessionsById[reply.sessionId] ?? null);
  const targetProjectId = targetSession?.projectId ?? activeProjectId;
  const displayFrom = targetSession
    ? targetSession.agentName
      ? `@${targetSession.agentName}`
      : targetSession.title
    : reply.from;

  return (
    <div
      data-testid="session-mail-reply-header"
      className="flex flex-wrap items-center gap-1.5 text-[11.5px] font-medium text-[var(--ds-text-muted)]"
    >
      <Mail className="h-3 w-3 shrink-0 text-[var(--ds-accent)]" strokeWidth={1.6} />
      <span>Reply from </span>
      <button
        type="button"
        data-testid="session-mail-reply-jump"
        onClick={() => void selectSession(reply.sessionId, targetProjectId)}
        className="ds-focus-ring inline-flex items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
      >
        <span>{displayFrom}</span>
        <ArrowUpRight className="h-3 w-3 opacity-75" strokeWidth={1.6} />
      </button>
    </div>
  );
}

function SessionMailBubble({ block }: { block: ParsedSessionMailBlock }) {
  const resolvedSender = useAppSelector((s) => {
    if (block.from.startsWith("@") || block.from === "user") {
      return block.from;
    }
    const hit = s.sessionsById[block.from];
    if (hit) {
      return hit.agentName ? `@${hit.agentName}` : hit.title;
    }
    return block.from;
  });

  return (
    <div
      data-testid="session-mail-block"
      className="ds-border w-full max-w-[85%] rounded-[12px] bg-[var(--ds-bg-recessed)] px-3.5 py-2.5"
    >
      <div
        data-testid="session-mail-header"
        className="mb-1.5 flex flex-wrap items-center gap-1.5 text-[11px] font-medium text-[var(--ds-text-muted)]"
      >
        <Mail className="h-3 w-3 shrink-0 text-[var(--ds-accent)]" strokeWidth={1.6} />
        <span>
          Mailbox · from{" "}
          <span className="font-mono text-[var(--ds-text-secondary)]">{resolvedSender}</span>
        </span>
        {block.kind && (
          <>
            <span aria-hidden="true">·</span>
            <span>{block.kind}</span>
          </>
        )}
        {block.hop > 0 && (
          <>
            <span aria-hidden="true">·</span>
            <span className="font-mono text-[10.5px]">hop {block.hop}</span>
          </>
        )}
      </div>
      <div
        data-testid="session-mail-body"
        className="text-[14px] leading-[1.55] tracking-[-0.006em] whitespace-pre-wrap break-words text-[var(--ds-text-primary)]"
      >
        {block.body}
      </div>
      {block.contextRefs.length > 0 && (
        <ul className="mt-2 flex flex-col gap-0.5 border-t border-[var(--ds-border-color)] pt-1.5 font-mono text-[11px] text-[var(--ds-text-muted)]">
          {block.contextRefs.map((ref) => (
            <li key={ref}>{ref}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

function SendToSessionPopover({ excerpt, onClose }: { excerpt: string; onClose: () => void }) {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const selectedEffort = useAppSelector((s) => s.selectedEffort);
  const sendSessionMail = useAppSelector((s) => s.sendSessionMail);
  const ref = useRef<HTMLDivElement>(null);
  const [sentTo, setSentTo] = useState<string | null>(null);

  const peers = (sessionsByProject[activeProjectId] ?? []).filter((s) => s.id !== activeSessionId);

  useEffect(() => {
    const handlePointerDown = (event: MouseEvent) => {
      if (ref.current && event.target instanceof Node && !ref.current.contains(event.target)) {
        onClose();
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [onClose]);

  const handleSend = async (target: string, label: string) => {
    const trimmed = excerpt.trim().slice(0, 4000);
    if (!trimmed) return;
    const res = await sendSessionMail({
      projectId: activeProjectId,
      fromSessionId: activeSessionId,
      target,
      body: trimmed,
      kind: "note",
      contextRefs: [],
      wake: true,
      ...buildFallbackMailRoute(selectedModel, selectedEffort),
    });
    if (res) {
      setSentTo(label);
      window.setTimeout(onClose, 900);
    }
  };

  return (
    <div
      ref={ref}
      role="menu"
      data-testid="send-to-session-popover"
      className="ds-menu ds-animate-popover absolute bottom-7 left-0 z-40 w-56 rounded-[12px] bg-[var(--ds-bg-elevated)] p-1"
    >
      <div className="px-2 py-1 text-[10.5px] font-medium text-[var(--ds-text-muted)]">
        Send context to session
      </div>
      {sentTo ? (
        <div className="px-2 py-1.5 text-[11.5px] text-[var(--ds-success-text)]">
          Sent to {sentTo}
        </div>
      ) : peers.length === 0 ? (
        <div className="px-2 py-1.5 text-[11.5px] text-[var(--ds-text-muted)]">
          No other sessions in project
        </div>
      ) : (
        peers.map((peer) => {
          const target = peer.agentName ? `@${peer.agentName}` : peer.id;
          const label = peer.agentName ? `@${peer.agentName}` : peer.title;
          return (
            <button
              key={peer.id}
              type="button"
              role="menuitem"
              onClick={() => void handleSend(target, label)}
              className="ds-focus-ring flex w-full items-center justify-between gap-2 rounded-[6px] px-2 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <span className="truncate">{label}</span>
              {peer.agentName && peer.title !== `@${peer.agentName}` && (
                <span className="max-w-[90px] truncate text-[10.5px] text-[var(--ds-text-muted)]">
                  {peer.title}
                </span>
              )}
            </button>
          );
        })
      )}
    </div>
  );
}

function ReasoningDisclosure({
  reasoning,
  streaming = false,
}: {
  reasoning: string;
  streaming?: boolean;
}) {
  const [expanded, setExpanded] = useState(false);

  if (reasoning.trim().length === 0) {
    return null;
  }

  return (
    <div className="mb-2">
      <button
        type="button"
        data-testid="reasoning-toggle"
        aria-expanded={expanded}
        onClick={() => setExpanded((prev) => !prev)}
        className="ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] py-0.5 text-[12px] font-medium text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
      >
        <Brain className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
        <span>{streaming ? "Thinking..." : "Reasoning"}</span>
        {expanded ? (
          <ChevronDown className="h-3 w-3 shrink-0 opacity-75" strokeWidth={1.75} />
        ) : (
          <ChevronRight className="h-3 w-3 shrink-0 opacity-75" strokeWidth={1.75} />
        )}
      </button>
      {expanded && (
        <div
          data-testid="reasoning-content"
          className="mt-1.5 border-l-2 border-[var(--ds-border-color)] pl-3.5 text-[12.5px] leading-relaxed whitespace-pre-wrap text-[var(--ds-text-secondary)]"
        >
          {reasoning}
        </div>
      )}
    </div>
  );
}

function TurnFooter({
  meta,
  responseText,
  createdAtMs,
  seq,
  disabled,
  onFork,
}: {
  meta?: TurnMetadata;
  responseText: string;
  createdAtMs: number;
  seq: number;
  disabled?: boolean;
  onFork: (upToSeq: number) => void;
}) {
  const [copied, setCopied] = useState(false);
  const [forwardOpen, setForwardOpen] = useState(false);
  const hasPeers = useAppSelector((s) => {
    const list = s.sessionsByProject[s.activeProjectId];
    if (!list || list.length === 0) return false;
    if (list.length > 1) return true;
    return list[0]?.id !== s.activeSessionId;
  });
  const hasTimestamp = createdAtMs > 0;

  const primaryItems: { id: string; text: string }[] = [];
  const secondaryItems: { id: string; text: string; title?: string }[] = [];
  if (meta) {
    if (meta.latencyMs !== null) {
      primaryItems.push({ id: "latency", text: formatLatency(meta.latencyMs) });
    }

    const modelLabel = meta.modelDisplayName || meta.modelId;
    if (modelLabel) {
      secondaryItems.push({
        id: "model",
        text: modelLabel,
        title: meta.modelId && meta.modelId !== modelLabel ? meta.modelId : undefined,
      });
    }
    const baseRoute = formatShortRouteBadge(
      meta.providerId,
      meta.credentialKind,
      meta.accountLabel,
    );
    const route = meta.servedProvider
      ? `${baseRoute}${meta.servedProvider !== meta.providerId ? ` (${meta.servedProvider})` : ""}`
      : baseRoute;
    secondaryItems.push({ id: "route", text: route });
    if (meta.usage) {
      secondaryItems.push({
        id: "usage",
        text: `${formatTokenCount(meta.usage.inputTokens)} in / ${formatTokenCount(meta.usage.outputTokens)} out`,
      });
    }
    const costLabel = formatCostReport(meta.cost);
    if (costLabel) {
      secondaryItems.push({ id: "cost", text: costLabel });
    }
    if (meta.doneReason && meta.doneReason !== "no-tool-call") {
      secondaryItems.push({ id: "reason", text: meta.doneReason });
    }
  }

  const handleCopy = async () => {
    try {
      await navigator.clipboard?.writeText(responseText);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };

  const hasMetaItems = primaryItems.length > 0 || secondaryItems.length > 0;

  if (!hasMetaItems && responseText.length === 0 && !hasTimestamp) {
    return null;
  }

  return (
    <div className="mt-1.5 flex w-full items-center justify-between gap-3">
      <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[11px] text-[var(--ds-text-muted)]">
        {responseText.length > 0 && (
          <button
            type="button"
            aria-label="Copy response"
            title={copied ? "Copied" : "Copy response"}
            onClick={() => void handleCopy()}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            {copied ? (
              <Check className="h-3.5 w-3.5 text-[var(--ds-success-text)]" strokeWidth={1.75} />
            ) : (
              <Copy className="h-3.5 w-3.5" strokeWidth={1.5} />
            )}
          </button>
        )}
        <button
          type="button"
          disabled={disabled}
          data-stream-guarded="true"
          data-testid="fork-msg-btn"
          aria-label="Fork conversation from here"
          title="Fork conversation from here"
          onClick={() => onFork(seq)}
          className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:pointer-events-none disabled:opacity-45"
        >
          <GitFork className="h-3.5 w-3.5" strokeWidth={1.5} />
        </button>
        {hasPeers && responseText.length > 0 && (
          <div className="relative">
            <button
              type="button"
              disabled={disabled}
              data-stream-guarded="true"
              data-testid="send-context-msg-btn"
              aria-label="Send context to another session"
              title="Send context to another session"
              onClick={() => setForwardOpen((prev) => !prev)}
              className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:pointer-events-none disabled:opacity-45"
            >
              <Send className="h-3 w-3" strokeWidth={1.5} />
            </button>
            {forwardOpen && (
              <SendToSessionPopover excerpt={responseText} onClose={() => setForwardOpen(false)} />
            )}
          </div>
        )}
        {hasTimestamp && (
          <RelativeTime
            timestampMs={createdAtMs}
            data-testid={`message-time-${seq}`}
            className="ml-0.5 text-[11px] tabular-nums text-[var(--ds-text-muted)]"
          />
        )}
        {hasMetaItems && (
          <div
            data-testid="turn-metadata"
            className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[11px] text-[var(--ds-text-muted)]"
          >
            {primaryItems.length > 0 && hasTimestamp && <span aria-hidden="true">·</span>}
            {primaryItems.map((item, idx) => (
              <span key={item.id} className="inline-flex items-center gap-1.5">
                {idx > 0 && <span aria-hidden="true">·</span>}
                <span>{item.text}</span>
              </span>
            ))}
            {secondaryItems.length > 0 && (
              <span
                data-testid="turn-metadata-details"
                className="inline-flex flex-wrap items-center gap-x-1.5 opacity-0 transition-opacity duration-150 group-hover:opacity-100 group-focus-within:opacity-100"
              >
                {secondaryItems.map((item, idx) => (
                  <span key={item.id} className="inline-flex items-center gap-1.5">
                    {(idx > 0 || primaryItems.length > 0 || hasTimestamp) && (
                      <span aria-hidden="true">·</span>
                    )}
                    <span title={item.title}>{item.text}</span>
                  </span>
                ))}
              </span>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

function ImageAttachments({
  images,
  variant = "assistant",
}: {
  images: readonly { sha256: string; mime: string; url: string }[];
  variant?: "user-strip" | "assistant";
}) {
  const [preview, setPreview] = useState<{ url: string; title: string } | null>(null);
  if (images.length === 0) {
    return null;
  }
  const isUserStrip = variant === "user-strip";
  return (
    <div
      data-testid={isUserStrip ? "user-image-attachments-strip" : "assistant-image-attachments"}
      className={
        isUserStrip ? "flex max-w-[85%] flex-wrap justify-end gap-2" : "mt-2 flex flex-wrap gap-2.5"
      }
    >
      {images.map((img) => (
        <button
          key={img.sha256}
          type="button"
          data-testid="message-image-attachment"
          onClick={() => setPreview({ url: img.url, title: `Attached ${img.mime}` })}
          className={
            isUserStrip
              ? "ds-focus-ring group/thumb block h-[72px] w-[72px] cursor-pointer overflow-hidden rounded-[12px] border border-[var(--ds-border-subtle)] bg-[var(--ds-bg-recessed)] shadow-[0_2px_8px_rgba(0,0,0,0.16)] transition-all duration-150 hover:border-[var(--ds-border-strong)] hover:brightness-105"
              : "ds-border ds-focus-ring block cursor-pointer overflow-hidden rounded-[12px] bg-[var(--ds-bg-recessed)] transition-opacity hover:opacity-95"
          }
          title="Click to enlarge"
        >
          <img
            src={img.url}
            alt={`Attached ${img.mime}`}
            className={
              isUserStrip
                ? "h-full w-full object-cover"
                : "max-h-56 max-w-[280px] rounded-[12px] object-contain"
            }
          />
        </button>
      ))}
      {preview && (
        <ArtifactPreviewModal
          url={preview.url}
          title={preview.title}
          onClose={() => setPreview(null)}
        />
      )}
    </div>
  );
}

function RerunModelPopover({
  onChoose,
  onClose,
}: {
  onChoose: (model: SelectedModel) => void;
  onClose: () => void;
}) {
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const ref = useRef<HTMLDivElement>(null);

  const available = useMemo(
    () =>
      getAvailableCatalogModels(
        catalogModels,
        providerStatuses,
        subscriptionsOverview,
        credentialAccounts,
        localDiscoveries,
      ),
    [catalogModels, providerStatuses, subscriptionsOverview, credentialAccounts, localDiscoveries],
  );

  useEffect(() => {
    const handlePointerDown = (event: MouseEvent) => {
      if (ref.current && event.target instanceof Node && !ref.current.contains(event.target)) {
        onClose();
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [onClose]);

  return (
    <div
      ref={ref}
      role="menu"
      data-testid="rerun-model-popover"
      className="ds-menu ds-animate-popover absolute top-full right-0 z-30 mt-1 w-64 overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)] p-1"
    >
      <div className="px-2 py-1 text-[10px] font-medium tracking-wider text-[var(--ds-text-muted)] uppercase">
        Fork &amp; re-run with
      </div>
      <div className="max-h-56 overflow-y-auto">
        {available.length === 0 ? (
          <p className="px-2 py-2 text-xs text-[var(--ds-text-muted)]">No models configured.</p>
        ) : (
          available.map((model) => (
            <button
              key={modelKey(model)}
              type="button"
              role="menuitem"
              onClick={() => {
                onChoose(toSelectedModel(model));
                onClose();
              }}
              className="ds-focus-ring flex w-full items-center justify-between gap-2 rounded-[6px] px-2 py-1.5 text-left text-xs text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <span className="truncate font-medium text-[var(--ds-text-primary)]">
                {model.displayName}
              </span>
              <span
                className={`shrink-0 rounded-full px-1.5 py-0.5 font-mono text-[10px] ${routePillClassName(model.credentialKind)}`}
              >
                {formatAccountRoutePill(model)}
              </span>
            </button>
          ))
        )}
      </div>
    </div>
  );
}

export interface MessageBubbleProps {
  message: ChatMessageView_Serialize;
  turnMeta?: TurnMetadata;
  toolResultsByCallId?: ReadonlyMap<
    string,
    Extract<MessagePartView_Serialize, { type: "toolResult" }>
  >;
  mergedToolActivities?: readonly ToolActivityItem[];
  mergedText?: string;
  mergedImages?: readonly { sha256: string; mime: string; url: string }[];
  workDurationMs?: number | null;
  disabled?: boolean;
  onFork: (upToSeq: number) => void;
  onUndo?: (messageSeq: number) => void;
  onForkAndRerun: (upToSeq: number, model: SelectedModel) => void;
  onOpenFile?: (path: string) => void;
}

export const MessageBubble = memo(function MessageBubble({
  message,
  turnMeta,
  toolResultsByCallId,
  mergedToolActivities,
  mergedText,
  mergedImages,
  workDurationMs,
  disabled = false,
  onFork,
  onUndo,
  onForkAndRerun,
  onOpenFile,
}: MessageBubbleProps) {
  const [rerunOpen, setRerunOpen] = useState(false);
  const [undoConfirmOpen, setUndoConfirmOpen] = useState(false);
  const [userCopied, setUserCopied] = useState(false);
  const undoConfirmRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!undoConfirmOpen) {
      return;
    }
    const handlePointerDown = (event: MouseEvent) => {
      if (
        undoConfirmRef.current &&
        event.target instanceof Node &&
        !undoConfirmRef.current.contains(event.target)
      ) {
        setUndoConfirmOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setUndoConfirmOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [undoConfirmOpen]);

  const { textParts, imageParts, toolCallParts, orphanToolResults } = useMemo(() => {
    const texts: Extract<MessagePartView_Serialize, { type: "text" }>[] = [];
    const images: Extract<MessagePartView_Serialize, { type: "artifactImage" }>[] = [];
    const calls: Extract<MessagePartView_Serialize, { type: "toolCall" }>[] = [];
    const orphans: Extract<MessagePartView_Serialize, { type: "toolResult" }>[] = [];
    for (const part of message.parts) {
      if (part.type === "text") {
        texts.push(part);
      } else if (part.type === "artifactImage") {
        images.push(part);
      } else if (part.type === "toolCall") {
        calls.push(part);
      } else if (part.type === "toolResult" && message.role === "tool") {
        orphans.push(part);
      }
    }
    return {
      textParts: texts,
      imageParts: images,
      toolCallParts: calls,
      orphanToolResults: orphans,
    };
  }, [message.parts, message.role]);

  const fullText = useMemo(
    () => mergedText ?? textParts.map((p) => p.text).join("\n\n"),
    [mergedText, textParts],
  );
  const resolvedImages = mergedImages ?? imageParts;

  const computedToolActivities: ToolActivityItem[] = useMemo(() => {
    if (mergedToolActivities) {
      return [...mergedToolActivities];
    }
    const items: ToolActivityItem[] = toolCallParts.map((call) => {
      const result = toolResultsByCallId?.get(call.id);
      const isDenied =
        Boolean(result?.isError) &&
        Boolean(result?.content && /^Permission denied|^User denied/i.test(result.content));
      return {
        callId: call.id,
        name: call.name,
        argumentsJson: call.argumentsJson,
        status: !result ? "ok" : isDenied ? "denied" : result.isError ? "error" : "ok",
        outputPreview: result ? (result.content.split("\n")[0] ?? result.content) : null,
        outputContent: result?.content ?? null,
        diff: result?.diff ?? null,
        mcpApp: result?.mcpApp ?? null,
        denialKind: null,
        denialReason: isDenied ? (result?.content ?? null) : null,
      };
    });

    for (const orphan of orphanToolResults) {
      items.push({
        callId: orphan.toolCallId,
        name: "tool",
        argumentsJson: "{}",
        status: orphan.isError ? "error" : "ok",
        outputPreview: orphan.content.split("\n")[0] ?? orphan.content,
        outputContent: orphan.content,
        diff: orphan.diff ?? null,
        mcpApp: orphan.mcpApp ?? null,
        denialKind: null,
        denialReason: null,
      });
    }
    return items;
  }, [mergedToolActivities, orphanToolResults, toolCallParts, toolResultsByCallId]);

  if (message.role === "user") {
    const hasUserTimestamp = message.createdAtMs > 0;
    const parsedExternal = parseExternalMessage(fullText);
    const displayUserText = parsedExternal ? parsedExternal.body : fullText;
    const handleCopyUser = async () => {
      if (!displayUserText) return;
      try {
        await navigator.clipboard?.writeText(displayUserText);
        setUserCopied(true);
        window.setTimeout(() => setUserCopied(false), 1500);
      } catch {
        setUserCopied(false);
      }
    };
    const actionsVisible = rerunOpen || undoConfirmOpen;
    if (fullText.trimStart().startsWith("[Resumed after restart]")) {
      return (
        <div
          data-testid={`message-recovery-${message.seq}`}
          className="flex items-center justify-center py-1"
        >
          <span className="ds-border inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] text-[var(--ds-text-muted)]">
            <RotateCcw className="h-3 w-3 shrink-0" strokeWidth={1.6} />
            <span>Resumed after restart</span>
          </span>
        </div>
      );
    }
    const parsedMail = parseSessionMailBlocks(fullText);
    if (parsedMail.mailBlocks.length > 0) {
      return (
        <div
          data-testid={`message-user-${message.seq}`}
          className="group flex flex-col items-start gap-2"
        >
          {parsedMail.mailBlocks.map((block) => (
            <SessionMailBubble
              key={`${message.seq}-${block.from}-${block.kind}-${block.hop}-${block.body.slice(0, 24)}`}
              block={block}
            />
          ))}
          {(parsedMail.remainingText.length > 0 || imageParts.length > 0) && (
            <div className="ds-border max-w-[85%] rounded-[12px] bg-[var(--ds-bg-recessed)] px-4 py-2.5 text-[14.5px] leading-[1.6] tracking-[-0.006em] text-[var(--ds-text-primary)]">
              {parsedMail.remainingText.length > 0 && (
                <div className="whitespace-pre-wrap break-words">{parsedMail.remainingText}</div>
              )}
              <ImageAttachments images={imageParts} />
            </div>
          )}
          {hasUserTimestamp && (
            <RelativeTime
              timestampMs={message.createdAtMs}
              data-testid={`message-time-${message.seq}`}
              className="text-[11px] tabular-nums text-[var(--ds-text-muted)] opacity-0 transition-opacity group-hover:opacity-100"
            />
          )}
        </div>
      );
    }
    return (
      <div
        data-testid={`message-user-${message.seq}`}
        className="group flex flex-col items-end gap-1.5"
      >
        {parsedExternal && (
          <div
            data-testid={`external-bridge-badge-${message.seq}`}
            className="flex items-center gap-1.5 px-1 text-[11px] text-[var(--ds-text-muted)]"
          >
            <ConnectorIcon
              iconKey={parsedExternal.connector}
              variant="brand"
              className="h-3 w-3 shrink-0"
            />
            <span className="font-medium text-[var(--ds-text-secondary)]">
              {parsedExternal.sender}
            </span>
            <span>· via {formatIntegrationDisplayName(parsedExternal.connector)}</span>
          </div>
        )}
        <ImageAttachments images={imageParts} variant="user-strip" />
        {displayUserText.length > 0 && (
          <div className="ds-border max-w-[85%] rounded-[14px] bg-[var(--ds-bg-recessed)] px-4 py-2.5 text-[14.5px] leading-[1.6] tracking-[-0.006em] text-[var(--ds-text-primary)]">
            <div className="whitespace-pre-wrap break-words">{displayUserText}</div>
          </div>
        )}

        <div
          className={`relative flex items-center gap-1 transition-opacity ${
            actionsVisible
              ? "opacity-100"
              : "opacity-0 focus-within:opacity-100 group-hover:opacity-100"
          }`}
        >
          {hasUserTimestamp && (
            <RelativeTime
              timestampMs={message.createdAtMs}
              data-testid={`message-time-${message.seq}`}
              className="mr-1 text-[11px] tabular-nums text-[var(--ds-text-muted)]"
            />
          )}
          {fullText.length > 0 && (
            <button
              type="button"
              data-testid="copy-user-msg-btn"
              aria-label="Copy message"
              title={userCopied ? "Copied" : "Copy message"}
              onClick={() => void handleCopyUser()}
              className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              {userCopied ? (
                <Check className="h-3.5 w-3.5 text-[var(--ds-success-text)]" strokeWidth={1.75} />
              ) : (
                <Copy className="h-3.5 w-3.5" strokeWidth={1.5} />
              )}
            </button>
          )}
          {onUndo && (
            <div ref={undoConfirmRef} className="relative">
              {undoConfirmOpen && (
                <button
                  type="button"
                  data-testid="undo-msg-confirm-btn"
                  data-stream-guarded="true"
                  disabled={disabled}
                  onClick={() => {
                    setUndoConfirmOpen(false);
                    onUndo(message.seq);
                  }}
                  className="ds-menu ds-animate-popover ds-focus-ring absolute right-0 bottom-8 z-30 whitespace-nowrap rounded-full bg-[var(--ds-bg-elevated)] px-3 py-1 text-[11.5px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
                >
                  Undo to this point
                </button>
              )}
              <button
                type="button"
                disabled={disabled}
                data-stream-guarded="true"
                data-testid="undo-msg-btn"
                aria-label="Undo to this point"
                title="Undo to this point"
                onClick={() => setUndoConfirmOpen((prev) => !prev)}
                className={`ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] transition-colors disabled:pointer-events-none disabled:opacity-45 ${
                  undoConfirmOpen
                    ? "bg-[var(--ds-bg-active)] text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <Undo2 className="h-3.5 w-3.5" strokeWidth={1.5} />
              </button>
            </div>
          )}
          <button
            type="button"
            disabled={disabled}
            data-stream-guarded="true"
            data-testid="rerun-msg-btn"
            aria-label="Re-run with another model"
            title="Re-run with another model"
            onClick={() => setRerunOpen((prev) => !prev)}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:pointer-events-none disabled:opacity-45"
          >
            <RotateCcw className="h-3.5 w-3.5" strokeWidth={1.5} />
          </button>
          {rerunOpen && (
            <RerunModelPopover
              onChoose={(model) => onForkAndRerun(message.seq, model)}
              onClose={() => setRerunOpen(false)}
            />
          )}
        </div>
      </div>
    );
  }

  const resolvedDurationMs = workDurationMs ?? turnMeta?.latencyMs ?? null;
  const parsedMailReply = parseSessionMailReply(fullText);
  const displayAssistantText = parsedMailReply ? parsedMailReply.body : fullText;

  return (
    <div
      data-testid={`message-assistant-${message.seq}`}
      className="group flex w-full min-w-0 flex-col items-start gap-2"
    >
      {parsedMailReply && <SessionMailReplyHeader reply={parsedMailReply} />}
      {computedToolActivities.length > 0 ? (
        <TurnWorkDisclosure
          items={computedToolActivities}
          reasoning={turnMeta?.reasoning ?? ""}
          durationMs={resolvedDurationMs}
          onOpenFile={onOpenFile}
        />
      ) : (
        turnMeta && <ReasoningDisclosure reasoning={turnMeta.reasoning} />
      )}
      {computedToolActivities
        .filter((item): item is ToolActivityItem & { mcpApp: McpAppViewSummary_Serialize } =>
          Boolean(item.mcpApp),
        )
        .map((item) => (
          <ConnectedMcpAppFrame key={item.mcpApp.id} view={item.mcpApp} />
        ))}
      {displayAssistantText.length > 0 && <MarkdownContent content={displayAssistantText} />}
      <ImageAttachments images={resolvedImages} />
      <TurnFooter
        meta={turnMeta}
        responseText={displayAssistantText}
        createdAtMs={message.createdAtMs}
        seq={message.seq}
        disabled={disabled}
        onFork={onFork}
      />
    </div>
  );
});

export function OptimisticUserBubble({
  text,
  attachments,
  badge,
}: {
  text: string | null;
  attachments: readonly AttachedImageView[];
  badge?: string | null;
}) {
  if ((!text || text.length === 0) && attachments.length === 0) {
    return null;
  }
  return (
    <div
      data-testid={badge ? "injected-user-bubble" : undefined}
      className="flex flex-col items-end gap-1.5"
    >
      <ImageAttachments images={attachments} variant="user-strip" />
      {text && text.length > 0 && (
        <div className="ds-border max-w-[85%] rounded-[14px] bg-[var(--ds-bg-recessed)] px-4 py-2.5 text-[14.5px] leading-[1.6] tracking-[-0.006em] text-[var(--ds-text-primary)]">
          <div className="whitespace-pre-wrap break-words">{text}</div>
        </div>
      )}
      {badge && (
        <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">{badge}</span>
      )}
    </div>
  );
}

export const FrozenLiveAssistantSegment = memo(function FrozenLiveAssistantSegment({
  text,
  reasoning,
  toolEvents,
  durationMs,
  onOpenFile,
}: {
  text: string;
  reasoning: string;
  toolEvents: readonly ToolActivityItem[];
  durationMs: number | null;
  onOpenFile?: (path: string) => void;
}) {
  if (text.length === 0 && reasoning.length === 0 && toolEvents.length === 0) {
    return null;
  }
  return (
    <div className="flex w-full min-w-0 flex-col items-start gap-2">
      {toolEvents.length > 0 ? (
        <TurnWorkDisclosure
          items={toolEvents}
          reasoning={reasoning}
          durationMs={durationMs}
          onOpenFile={onOpenFile}
        />
      ) : (
        reasoning.length > 0 && <ReasoningDisclosure reasoning={reasoning} />
      )}
      {text.length > 0 && <MarkdownContent content={text} />}
    </div>
  );
});

const LiveTurnWorkDisclosure = memo(function LiveTurnWorkDisclosure({
  items,
  reasoning,
  startedAtMs,
  turnActive,
  onOpenFile,
}: {
  items: readonly ToolActivityItem[];
  reasoning: string;
  startedAtMs: number;
  turnActive: boolean;
  onOpenFile?: (path: string) => void;
}) {
  return (
    <TurnWorkDisclosure
      items={items}
      reasoning={reasoning}
      startedAtMs={startedAtMs}
      streaming={turnActive}
      onOpenFile={onOpenFile}
    />
  );
});

export const StreamingAssistantBubble = memo(function StreamingAssistantBubble({
  stream,
  toolEvents = [],
  liveMcpApps = [],
  onOpenFile,
  onContentGrowth,
}: {
  stream: ActiveStreamState;
  toolEvents?: readonly ToolActivityItem[];
  liveMcpApps?: readonly McpAppViewSummary_Serialize[];
  onOpenFile?: (path: string) => void;
  onContentGrowth?: () => void;
}) {
  const fallbackStartedAtRef = useRef<number>(stream.startedAtMs ?? Date.now());
  const startedAtMs = stream.startedAtMs ?? fallbackStartedAtRef.current;
  const smoothedText = useSmoothedStreamText(stream.text, stream.turnActive);
  const prevSmoothedLenRef = useRef<number>(smoothedText.length);

  useEffect(() => {
    if (smoothedText.length > prevSmoothedLenRef.current) {
      onContentGrowth?.();
    }
    prevSmoothedLenRef.current = smoothedText.length;
  }, [onContentGrowth, smoothedText.length]);

  return (
    <div
      data-testid="streaming-assistant-bubble"
      className="flex w-full min-w-0 flex-col items-start gap-2"
    >
      {toolEvents.length > 0 ? (
        <LiveTurnWorkDisclosure
          items={toolEvents}
          reasoning={stream.reasoning}
          startedAtMs={startedAtMs}
          turnActive={stream.turnActive}
          onOpenFile={onOpenFile}
        />
      ) : (
        stream.reasoning.length > 0 && (
          <ReasoningDisclosure reasoning={stream.reasoning} streaming={stream.turnActive} />
        )
      )}
      {liveMcpApps.map((appView) => (
        <ConnectedMcpAppFrame key={appView.id} view={appView} />
      ))}
      {smoothedText.length > 0 ? (
        <MarkdownContent content={smoothedText} streaming={stream.turnActive} />
      ) : (
        stream.turnActive &&
        toolEvents.length === 0 && (
          <div className="inline-flex items-center gap-2 py-1 text-xs text-[var(--ds-text-muted)]">
            <span className="h-2 w-2 animate-pulse rounded-full bg-[var(--ds-text-muted)]" />
            <span>{stream.reasoning.length > 0 ? "Thinking..." : "Generating..."}</span>
          </div>
        )
      )}
      {stream.warnings.length > 0 && (
        <div className="mt-2 flex flex-col gap-1">
          {Array.from(new Set(stream.warnings)).map((warning) => (
            <div
              key={warning}
              className="ds-border inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-warning-bg)] px-2.5 py-1 text-[11px] text-[var(--ds-warning-text)]"
            >
              <AlertTriangle className="h-3 w-3 shrink-0" strokeWidth={1.5} />
              <span>{warning}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
});

import {
  Bot,
  ChevronDown,
  ChevronRight,
  FileCode2,
  FilePenLine,
  FileText,
  FolderSearch,
  Globe,
  ListChecks,
  Loader2,
  Mail,
  Search,
  Terminal,
  Users,
  Wrench,
} from "lucide-react";
import { lazy, memo, Suspense, useMemo, useState } from "react";
import { ArtifactPreviewModal } from "../../components/ArtifactPreviewModal";
import { ElapsedClock } from "../../lib/relativeTime";
import { useAppSelector } from "../../stores/appStore";
import type { ToolActivityItem } from "./chatModels";

const DiffViewer = lazy(() =>
  import("../artifacts/DiffViewer").then((m) => ({ default: m.DiffViewer })),
);

export interface ToolActivityCardProps {
  item: ToolActivityItem;
  defaultExpanded?: boolean;
  onOpenFile?: (path: string) => void;
}

export interface ToolActivityGroupProps {
  items: readonly ToolActivityItem[];
  streaming?: boolean;
  defaultExpanded?: boolean;
  onOpenFile?: (path: string) => void;
}

function toolIcon(name: string) {
  switch (name) {
    case "read_file":
      return FileText;
    case "edit":
      return FilePenLine;
    case "write_file":
      return FileCode2;
    case "glob":
      return FolderSearch;
    case "grep":
      return Search;
    case "lsp_diagnostics":
    case "lsp_definition":
    case "lsp_references":
    case "lsp_hover":
      return FileCode2;
    case "shell":
    case "terminal_open":
    case "terminal_exec":
    case "terminal_send_input":
    case "terminal_read":
    case "terminal_wait":
    case "terminal_signal":
    case "terminal_list":
    case "terminal_request_human":
      return Terminal;
    case "web_fetch":
    case "web_search":
    case "browser_open":
    case "browser_snapshot":
    case "browser_click":
    case "browser_click_point":
    case "browser_type":
    case "browser_press_key":
    case "browser_select":
    case "browser_wait":
    case "browser_scroll":
    case "browser_screenshot":
    case "browser_request_human":
    case "browser_close":
      return Globe;
    case "dispatch_subagents":
    case "list_project_sessions":
      return Users;
    case "create_agent_session":
      return Bot;
    case "send_session_mail":
      return Mail;
    case "todo":
      return ListChecks;
    default:
      return Wrench;
  }
}

function parseArgsObject(argumentsJson: string): Record<string, unknown> | null {
  try {
    const parsed = JSON.parse(argumentsJson) as unknown;
    return parsed && typeof parsed === "object" && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

function pathBasename(rawPath: string): string {
  const normalized = rawPath.replace(/\\/g, "/").replace(/\/+$/, "");
  const parts = normalized.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? rawPath;
}

function nonEmptyString(value: unknown): string | null {
  return typeof value === "string" && value.trim().length > 0 ? value.trim() : null;
}

function positiveInt(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) && value > 0
    ? Math.floor(value)
    : null;
}

function formatToolRowLabel(
  name: string,
  argumentsJson: string,
): { verb: string; target: string; tooltip: string | null } {
  const args = parseArgsObject(argumentsJson);
  const path = args ? nonEmptyString(args.path) : null;
  const pattern = args ? nonEmptyString(args.pattern) : null;
  const command = args ? (nonEmptyString(args.command) ?? nonEmptyString(args.cmd)) : null;
  const url = args ? nonEmptyString(args.url) : null;
  const query = args ? nonEmptyString(args.query) : null;

  switch (name) {
    case "read_file": {
      const start = args ? (positiveInt(args.start_line) ?? positiveInt(args.offset)) : null;
      const end = args ? positiveInt(args.end_line) : null;
      const limit = args ? positiveInt(args.limit) : null;
      let range = "";
      if (start !== null && end !== null) {
        range = ` #L${start}-${end}`;
      } else if (start !== null && limit !== null) {
        range = ` #L${start}-${start + limit - 1}`;
      } else if (start !== null) {
        range = ` #L${start}`;
      }
      return {
        verb: "Read",
        target: path ? `${pathBasename(path)}${range}` : "file",
        tooltip: path,
      };
    }
    case "glob": {
      const folder = path ? pathBasename(path) : null;
      const target = folder && pattern ? `${folder} (${pattern})` : (folder ?? pattern ?? "files");
      return {
        verb: "Listed",
        target,
        tooltip: path,
      };
    }
    case "grep": {
      const folder = path ? pathBasename(path) : null;
      const target =
        pattern && folder
          ? `"${pattern}" in ${folder}`
          : pattern
            ? `"${pattern}"`
            : (folder ?? "files");
      return {
        verb: "Searched",
        target,
        tooltip: path,
      };
    }
    case "edit":
      return {
        verb: "Edited",
        target: path ? pathBasename(path) : "file",
        tooltip: path,
      };
    case "write_file":
      return {
        verb: "Wrote",
        target: path ? pathBasename(path) : "file",
        tooltip: path,
      };
    case "lsp_diagnostics":
      return {
        verb: "Checked diagnostics",
        target: path ? pathBasename(path) : "file",
        tooltip: path,
      };
    case "lsp_definition": {
      const line = args ? positiveInt(args.line) : null;
      return {
        verb: "Found definition",
        target: path ? `${pathBasename(path)}${line ? `:${line}` : ""}` : "symbol",
        tooltip: path,
      };
    }
    case "lsp_references": {
      const line = args ? positiveInt(args.line) : null;
      return {
        verb: "Found references",
        target: path ? `${pathBasename(path)}${line ? `:${line}` : ""}` : "symbol",
        tooltip: path,
      };
    }
    case "lsp_hover": {
      const line = args ? positiveInt(args.line) : null;
      return {
        verb: "Inspected type",
        target: path ? `${pathBasename(path)}${line ? `:${line}` : ""}` : "symbol",
        tooltip: path,
      };
    }
    case "shell":
      return {
        verb: "Ran",
        target: command ?? "command",
        tooltip: command,
      };
    case "terminal_open": {
      const label = args ? nonEmptyString(args.label) : null;
      return {
        verb: "Opened terminal",
        target: label ?? command ?? "shell",
        tooltip: command ?? label,
      };
    }
    case "terminal_exec":
      return {
        verb: "Ran in terminal",
        target: command ?? "command",
        tooltip: command,
      };
    case "terminal_send_input": {
      const key = args ? nonEmptyString(args.key) : null;
      const tid = args ? nonEmptyString(args.terminal_id) : null;
      return {
        verb: "Sent input",
        target: key ? `${key}${tid ? ` (${tid})` : ""}` : (tid ?? "terminal"),
        tooltip: tid,
      };
    }
    case "terminal_read": {
      const tid = args ? nonEmptyString(args.terminal_id) : null;
      return {
        verb: "Read terminal",
        target: tid ?? "output",
        tooltip: tid,
      };
    }
    case "terminal_wait": {
      const tid = args ? nonEmptyString(args.terminal_id) : null;
      const pat = args ? nonEmptyString(args.until_pattern) : null;
      return {
        verb: "Waited for terminal",
        target: pat ?? tid ?? "ready",
        tooltip: pat ?? tid,
      };
    }
    case "terminal_signal": {
      const action = args ? nonEmptyString(args.action) : null;
      const tid = args ? nonEmptyString(args.terminal_id) : null;
      return {
        verb: "Signaled terminal",
        target: action ? `${action}${tid ? ` (${tid})` : ""}` : (tid ?? "signal"),
        tooltip: tid,
      };
    }
    case "terminal_list":
      return {
        verb: "Listed terminals",
        target: "",
        tooltip: null,
      };
    case "terminal_request_human": {
      const title = args ? nonEmptyString(args.title) : null;
      return {
        verb: "Handed off terminal",
        target: title ?? "manual step",
        tooltip: title,
      };
    }
    case "web_search":
      return {
        verb: "Searched web",
        target: query ?? "",
        tooltip: query,
      };
    case "web_fetch": {
      let hostLabel = url ?? "page";
      if (url) {
        try {
          const parsedUrl = new URL(url);
          hostLabel = `${parsedUrl.hostname}${parsedUrl.pathname === "/" ? "" : parsedUrl.pathname}`;
        } catch {
          hostLabel = url;
        }
      }
      return {
        verb: "Fetched",
        target: hostLabel,
        tooltip: url,
      };
    }
    case "browser_open": {
      let hostLabel = url ?? "page";
      if (url) {
        try {
          const parsedUrl = new URL(url);
          hostLabel = `${parsedUrl.hostname}${parsedUrl.pathname === "/" ? "" : parsedUrl.pathname}`;
        } catch {
          hostLabel = url;
        }
      }
      return {
        verb: "Opened",
        target: hostLabel,
        tooltip: url,
      };
    }
    case "browser_snapshot":
      return {
        verb: "Inspected page",
        target: "accessibility tree",
        tooltip: null,
      };
    case "browser_click": {
      const ref = args ? (nonEmptyString(args.ref) ?? nonEmptyString(args.element_ref)) : null;
      return {
        verb: "Clicked",
        target: ref ? `[${ref.replace(/^\[|\]$/g, "")}]` : "element",
        tooltip: ref,
      };
    }
    case "browser_click_point": {
      const x = typeof args?.x === "number" ? Math.round(args.x) : null;
      const y = typeof args?.y === "number" ? Math.round(args.y) : null;
      return {
        verb: "Clicked",
        target: x !== null && y !== null ? `(${x}, ${y})` : "point",
        tooltip: null,
      };
    }
    case "browser_type": {
      const ref = args ? (nonEmptyString(args.ref) ?? nonEmptyString(args.element_ref)) : null;
      return {
        verb: "Typed into",
        target: ref ? `[${ref.replace(/^\[|\]$/g, "")}]` : "element",
        tooltip: ref,
      };
    }
    case "browser_press_key": {
      const key = args ? nonEmptyString(args.key) : null;
      return {
        verb: "Pressed",
        target: key ?? "key",
        tooltip: null,
      };
    }
    case "browser_select": {
      const val = args ? (nonEmptyString(args.value) ?? nonEmptyString(args.option)) : null;
      return {
        verb: "Selected",
        target: val ?? "option",
        tooltip: val,
      };
    }
    case "browser_wait": {
      const cond = args
        ? (nonEmptyString(args.text) ??
          nonEmptyString(args.text_gone) ??
          nonEmptyString(args.url_contains))
        : null;
      return {
        verb: "Waited for",
        target: cond ?? "page",
        tooltip: cond,
      };
    }
    case "browser_scroll": {
      const dir = args ? nonEmptyString(args.direction) : null;
      return {
        verb: "Scrolled",
        target: dir ?? "down",
        tooltip: null,
      };
    }
    case "browser_screenshot":
      return {
        verb: "Captured screenshot",
        target: "viewport",
        tooltip: null,
      };
    case "browser_request_human": {
      const title = args ? nonEmptyString(args.title) : null;
      return {
        verb: "Handed off to you",
        target: title ?? "browser step",
        tooltip: title,
      };
    }
    case "browser_close":
      return {
        verb: "Closed browser",
        target: "",
        tooltip: null,
      };
    case "dispatch_subagents": {
      const tasks = args && Array.isArray(args.tasks) ? args.tasks : [];
      const count = tasks.length;
      return {
        verb: "Started",
        target: count > 0 ? `${count} ${count === 1 ? "subagent" : "subagents"}` : "subagents",
        tooltip: null,
      };
    }
    case "create_agent_session": {
      const agentName = args ? nonEmptyString(args.agent_name) : null;
      const title = args ? nonEmptyString(args.title) : null;
      return {
        verb: "Spawned",
        target: agentName ? `@${agentName}` : (title ?? "agent session"),
        tooltip: title ?? agentName,
      };
    }
    case "send_session_mail": {
      const target = args ? nonEmptyString(args.target) : null;
      return {
        verb: "Messaged",
        target: target ?? "session",
        tooltip: target,
      };
    }
    case "list_project_sessions":
      return {
        verb: "Listed",
        target: "project sessions",
        tooltip: null,
      };
    case "todo": {
      const items = args && Array.isArray(args.items) ? args.items : [];
      const done = items.filter(
        (item) =>
          item && typeof item === "object" && (item as { status?: string }).status === "done",
      ).length;
      return {
        verb: "Updated",
        target: items.length > 0 ? `steps (${done}/${items.length})` : "steps",
        tooltip: null,
      };
    }
    default: {
      const fallback = path ? pathBasename(path) : (command ?? pattern ?? url ?? query ?? "");
      return {
        verb: name,
        target: fallback,
        tooltip: path ?? command ?? url ?? query,
      };
    }
  }
}

export function summarizeToolActivityGroup(
  items: readonly ToolActivityItem[],
  streaming = false,
): string {
  if (items.length === 0) return "";

  const runningItem = items.find((item) => item.status === "running");
  let exploredCount = 0;
  let editedCount = 0;
  let commandCount = 0;
  let webCount = 0;
  let otherCount = 0;

  for (const item of items) {
    switch (item.name) {
      case "read_file":
      case "glob":
      case "grep":
        exploredCount += 1;
        break;
      case "edit":
      case "write_file":
        editedCount += 1;
        break;
      case "shell":
        commandCount += 1;
        break;
      case "web_search":
      case "web_fetch":
        webCount += 1;
        break;
      default:
        otherCount += 1;
        break;
    }
  }

  const isRunning = streaming && Boolean(runningItem);
  if (isRunning && runningItem && items.length === 1) {
    const row = formatToolRowLabel(runningItem.name, runningItem.argumentsJson);
    switch (runningItem.name) {
      case "read_file":
        return `Reading ${row.target}...`;
      case "glob":
      case "grep":
        return "Exploring files...";
      case "edit":
      case "write_file":
        return `Editing ${row.target}...`;
      case "shell":
        return "Running command...";
      case "web_search":
      case "web_fetch":
        return "Searching web...";
      default:
        return `Running ${runningItem.name}...`;
    }
  }

  const phrases: string[] = [];
  if (exploredCount > 0) {
    phrases.push(exploredCount === 1 ? "explored 1 file" : `explored ${exploredCount} files`);
  }
  if (editedCount > 0) {
    phrases.push(editedCount === 1 ? "edited 1 file" : `edited ${editedCount} files`);
  }
  if (commandCount > 0) {
    phrases.push(commandCount === 1 ? "ran command" : `ran ${commandCount} commands`);
  }
  if (webCount > 0) {
    phrases.push(webCount === 1 ? "checked web" : `checked web (${webCount})`);
  }
  if (otherCount > 0) {
    phrases.push(otherCount === 1 ? "used 1 tool" : `used ${otherCount} tools`);
  }

  const joined = phrases.join(", ");
  if (!joined) {
    return `${items.length} tool ${items.length === 1 ? "call" : "calls"}`;
  }
  const capitalized = joined.charAt(0).toUpperCase() + joined.slice(1);
  return isRunning ? `${capitalized}...` : capitalized;
}

function formatPrettyJson(raw: string): string {
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

function parseBrowserScreenshotPayload(
  name: string,
  bodyOutput: string | null | undefined,
): { artifactUri: string; url: string; title: string } | null {
  if (name !== "browser_screenshot" || !bodyOutput) {
    return null;
  }
  try {
    const parsed = JSON.parse(bodyOutput) as Record<string, unknown>;
    if (
      parsed.kind === "browser_screenshot" &&
      typeof parsed.artifactUri === "string" &&
      parsed.artifactUri.length > 0
    ) {
      return {
        artifactUri: parsed.artifactUri,
        url: typeof parsed.url === "string" ? parsed.url : "",
        title: typeof parsed.title === "string" ? parsed.title : "",
      };
    }
  } catch {
    return null;
  }
  return null;
}

const TOOLS_WITH_SELF_EXPLANATORY_ROW = new Set([
  "read_file",
  "edit",
  "write_file",
  "glob",
  "grep",
  "shell",
  "web_search",
  "web_fetch",
  "browser_open",
  "browser_snapshot",
  "browser_click",
  "browser_click_point",
  "browser_type",
  "browser_press_key",
  "browser_select",
  "browser_wait",
  "browser_scroll",
  "browser_screenshot",
  "browser_request_human",
  "browser_close",
  "lsp_diagnostics",
  "lsp_definition",
  "lsp_references",
  "lsp_hover",
  "create_agent_session",
  "send_session_mail",
  "list_project_sessions",
  "dispatch_subagents",
  "todo",
]);

export const ToolActivityCard = memo(function ToolActivityCard({
  item,
  defaultExpanded,
  onOpenFile,
}: ToolActivityCardProps) {
  const [expanded, setExpanded] = useState(
    defaultExpanded ?? Boolean(item.diff || item.status === "denied"),
  );
  const [showRawInput, setShowRawInput] = useState(false);
  const [screenshotZoomed, setScreenshotZoomed] = useState(false);
  const openTerminalSplit = useAppSelector((s) => s.openTerminalSplit);
  const isTerminalTool = item.name.startsWith("terminal_");
  const referencedTerminalId = useMemo(() => {
    if (!isTerminalTool) return null;
    const args = parseArgsObject(item.argumentsJson);
    const fromArgs = args ? nonEmptyString(args.terminal_id) : null;
    if (fromArgs) return fromArgs;
    const rawOut = item.outputContent ?? item.outputPreview ?? "";
    const match = /\b(term-\d+)\b/.exec(rawOut);
    return match?.[1] ?? null;
  }, [isTerminalTool, item.argumentsJson, item.outputContent, item.outputPreview]);

  const Icon = toolIcon(item.name);
  const rowLabel = useMemo(
    () => formatToolRowLabel(item.name, item.argumentsJson),
    [item.argumentsJson, item.name],
  );
  const hasRawArgs = Boolean(item.argumentsJson && item.argumentsJson !== "{}");
  const hideArgsByDefault = TOOLS_WITH_SELF_EXPLANATORY_ROW.has(item.name);
  const prettyArgs = useMemo(
    () => (showRawInput || !hideArgsByDefault ? formatPrettyJson(item.argumentsJson) : ""),
    [hideArgsByDefault, item.argumentsJson, showRawInput],
  );
  const bodyOutput = item.outputContent ?? item.outputPreview;
  const screenshotPayload = useMemo(
    () => parseBrowserScreenshotPayload(item.name, bodyOutput),
    [bodyOutput, item.name],
  );
  const hasDetails = Boolean(
    item.diff ||
      (item.status === "denied" && item.denialReason) ||
      (!item.diff && bodyOutput && item.status !== "denied") ||
      (!item.diff && hasRawArgs && !hideArgsByDefault),
  );

  return (
    <div data-testid="tool-activity-card" data-tool-name={item.name} className="w-full">
      <div className="flex w-full items-center gap-1">
        <button
          type="button"
          data-testid="tool-activity-toggle"
          aria-expanded={expanded}
          title={rowLabel.tooltip ?? undefined}
          onClick={() => hasDetails && setExpanded((prev) => !prev)}
          className={`ds-focus-ring group/tool flex min-w-0 flex-1 items-center gap-2 rounded-[6px] py-1 text-left text-[12.5px] transition-colors hover:text-[var(--ds-text-primary)] ${hasDetails ? "" : "cursor-default"}`}
        >
          <span className="shrink-0 text-[var(--ds-text-muted)]">{rowLabel.verb}</span>
          <Icon className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
          {rowLabel.target && (
            <span className="min-w-0 truncate text-[var(--ds-text-secondary)] group-hover/tool:text-[var(--ds-text-primary)]">
              {rowLabel.target}
            </span>
          )}
          {item.diff && item.status === "ok" && (
            <span className="shrink-0 font-mono text-[11px]">
              <span className="text-[var(--ds-diff-add-text)]">+{item.diff.added}</span>{" "}
              <span className="text-[var(--ds-diff-del-text)]">-{item.diff.removed}</span>
            </span>
          )}
          {item.status === "running" && (
            <Loader2
              className="h-3 w-3 shrink-0 animate-spin text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
              aria-label="Running"
            />
          )}
          {item.status === "denied" && (
            <span
              data-testid="tool-denied-badge"
              className="shrink-0 text-[11px] font-medium text-[var(--ds-danger-text)]"
            >
              Denied
            </span>
          )}
          {item.status === "error" && (
            <span className="shrink-0 text-[11px] font-medium text-[var(--ds-danger-text)]">
              Error
            </span>
          )}
          {hasDetails &&
            (expanded ? (
              <ChevronDown
                className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)] transition-colors group-hover/tool:text-[var(--ds-text-secondary)]"
                strokeWidth={1.75}
              />
            ) : (
              <ChevronRight
                className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)] opacity-70 transition-[color,opacity] group-hover/tool:text-[var(--ds-text-secondary)] group-hover/tool:opacity-100"
                strokeWidth={1.75}
              />
            ))}
        </button>
        {isTerminalTool && referencedTerminalId && (
          <button
            type="button"
            data-testid="tool-open-terminal-btn"
            onClick={() => openTerminalSplit(referencedTerminalId)}
            className="ds-focus-ring shrink-0 rounded-[5px] px-1.5 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            Open in Terminal
          </button>
        )}
      </div>

      {expanded && hasDetails && (
        <div className="mt-1 mb-2 ml-2 flex flex-col gap-1.5 border-l border-[var(--ds-border-color)] pl-3">
          {item.status === "denied" && item.denialReason && (
            <div className="text-xs text-[var(--ds-danger-text)]">
              {item.denialKind && (
                <span className="mr-1.5 font-mono text-[10px] uppercase opacity-75">
                  [{item.denialKind}]
                </span>
              )}
              <span>{item.denialReason}</span>
            </div>
          )}

          {item.diff && (
            <Suspense fallback={null}>
              <DiffViewer diff={item.diff} onOpenFile={onOpenFile} />
            </Suspense>
          )}

          {!item.diff && screenshotPayload && item.status !== "denied" && (
            <div className="flex flex-col gap-1.5">
              <button
                type="button"
                data-testid="browser-screenshot-thumbnail"
                onClick={() => setScreenshotZoomed(true)}
                className="ds-border ds-focus-ring group relative w-fit cursor-pointer overflow-hidden rounded-[6px] bg-[var(--ds-bg-recessed)] transition-opacity hover:opacity-95"
                title="Click to inspect full screenshot"
              >
                <img
                  src={screenshotPayload.artifactUri}
                  alt={screenshotPayload.title || screenshotPayload.url || "Browser screenshot"}
                  className="max-h-40 max-w-[280px] rounded-[6px] object-cover"
                />
              </button>
              {screenshotPayload.url && (
                <span className="truncate font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                  {screenshotPayload.url}
                </span>
              )}
              {screenshotZoomed && (
                <ArtifactPreviewModal
                  url={screenshotPayload.artifactUri}
                  title={screenshotPayload.title || screenshotPayload.url || "Browser screenshot"}
                  onClose={() => setScreenshotZoomed(false)}
                />
              )}
            </div>
          )}

          {!item.diff && !screenshotPayload && bodyOutput && item.status !== "denied" && (
            <pre className="max-h-40 overflow-auto py-0.5 font-mono text-[11px] leading-relaxed whitespace-pre-wrap break-words text-[var(--ds-text-secondary)]">
              {bodyOutput}
            </pre>
          )}

          {!item.diff && hasRawArgs && !hideArgsByDefault && (
            <pre className="max-h-32 overflow-auto py-0.5 font-mono text-[11px] leading-relaxed whitespace-pre-wrap break-words text-[var(--ds-text-muted)]">
              {prettyArgs}
            </pre>
          )}

          {!item.diff && hasRawArgs && hideArgsByDefault && (
            <div className="flex flex-col gap-1">
              <button
                type="button"
                data-testid="tool-raw-input-toggle"
                onClick={() => setShowRawInput((prev) => !prev)}
                className="ds-focus-ring w-fit rounded-[6px] text-[10.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-secondary)]"
              >
                {showRawInput ? "Hide input" : "Show input"}
              </button>
              {showRawInput && (
                <pre className="max-h-32 overflow-auto py-0.5 font-mono text-[10.5px] leading-relaxed whitespace-pre-wrap break-words text-[var(--ds-text-muted)]">
                  {prettyArgs}
                </pre>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
});

export function formatWorkDuration(ms: number | null | undefined): string | null {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms <= 0) {
    return null;
  }
  const totalSeconds = Math.max(1, Math.round(ms / 1_000));
  if (totalSeconds < 60) {
    return `${totalSeconds}s`;
  }
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  if (minutes >= 5 || seconds === 0) {
    return `${minutes}m`;
  }
  return `${minutes}m ${seconds}s`;
}

function formatLiveWorkLabel(elapsedMs: number): string {
  const label = formatWorkDuration(elapsedMs);
  return label ? `Working for ${label}` : "Working...";
}

export interface TurnWorkDisclosureProps {
  items: readonly ToolActivityItem[];
  reasoning?: string;
  durationMs?: number | null;
  startedAtMs?: number | null;
  streaming?: boolean;
  onOpenFile?: (path: string) => void;
}

export const TurnWorkDisclosure = memo(function TurnWorkDisclosure({
  items,
  reasoning = "",
  durationMs,
  startedAtMs = null,
  streaming = false,
  onOpenFile,
}: TurnWorkDisclosureProps) {
  const [workExpanded, setWorkExpanded] = useState(false);
  const [reasoningExpanded, setReasoningExpanded] = useState(false);

  if (items.length === 0) {
    return null;
  }

  const useLiveClock = streaming && startedAtMs !== null;
  const durationLabel = useLiveClock ? null : formatWorkDuration(durationMs);
  const headerLabel = streaming
    ? durationLabel
      ? `Working for ${durationLabel}`
      : "Working..."
    : durationLabel
      ? `Worked for ${durationLabel}`
      : "Worked";

  const hasReasoning = reasoning.trim().length > 0;
  const errorCount = items.filter((item) => item.status === "error").length;
  const deniedCount = items.filter((item) => item.status === "denied").length;
  const activeRunningTool = streaming
    ? [...items].reverse().find((item) => item.status === "running")
    : undefined;
  const activeRunningLabel = activeRunningTool
    ? formatToolRowLabel(activeRunningTool.name, activeRunningTool.argumentsJson)
    : null;

  return (
    <div data-testid="turn-work-disclosure" className="w-full">
      <button
        type="button"
        data-testid="turn-work-toggle"
        aria-expanded={workExpanded}
        onClick={() => setWorkExpanded((prev) => !prev)}
        className="ds-focus-ring inline-flex max-w-full items-center gap-1.5 rounded-[6px] py-0.5 text-[12.5px] font-medium text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
      >
        {streaming && <Loader2 className="h-3 w-3 shrink-0 animate-spin" strokeWidth={1.6} />}
        {useLiveClock && startedAtMs !== null ? (
          <ElapsedClock
            startedAtMs={startedAtMs}
            active={streaming}
            format={formatLiveWorkLabel}
            className="shrink-0"
          />
        ) : (
          <span className="shrink-0">{headerLabel}</span>
        )}
        {!workExpanded && activeRunningLabel && (
          <span className="min-w-0 truncate text-[12px] font-normal text-[var(--ds-text-muted)]">
            · {activeRunningLabel.verb}
            {activeRunningLabel.target ? ` ${activeRunningLabel.target}` : ""}
          </span>
        )}
        {!workExpanded && deniedCount > 0 && (
          <span className="shrink-0 text-[11px] font-normal text-[var(--ds-danger-text)]">
            · {deniedCount} denied
          </span>
        )}
        {!workExpanded && errorCount > 0 && (
          <span className="shrink-0 text-[11px] font-normal text-[var(--ds-danger-text)]">
            · {errorCount} {errorCount === 1 ? "error" : "errors"}
          </span>
        )}
        {workExpanded ? (
          <ChevronDown className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
        ) : (
          <ChevronRight className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
        )}
      </button>

      {workExpanded && (
        <div
          data-testid="turn-work-body"
          className="mt-1 ml-1.5 flex flex-col gap-1 border-l border-[var(--ds-border-color)] pl-3"
        >
          {hasReasoning && (
            <div>
              <button
                type="button"
                data-testid="reasoning-toggle"
                aria-expanded={reasoningExpanded}
                onClick={() => setReasoningExpanded((prev) => !prev)}
                className="ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] py-0.5 text-[12px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
              >
                <span>{streaming ? "Thinking..." : "Reasoning"}</span>
                {reasoningExpanded ? (
                  <ChevronDown className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
                ) : (
                  <ChevronRight className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
                )}
              </button>
              {reasoningExpanded && (
                <div
                  data-testid="reasoning-content"
                  className="mt-1 ml-1.5 border-l border-[var(--ds-border-color)] pl-3 text-[12px] leading-relaxed whitespace-pre-wrap text-[var(--ds-text-secondary)]"
                >
                  {reasoning}
                </div>
              )}
            </div>
          )}

          <div data-testid="tool-activity-group-list" className="flex flex-col gap-0.5">
            {items.map((item) => (
              <ToolActivityCard
                key={item.callId}
                item={item}
                defaultExpanded={false}
                onOpenFile={onOpenFile}
              />
            ))}
          </div>
        </div>
      )}
    </div>
  );
});

export const ToolActivityGroup = memo(function ToolActivityGroup({
  items,
  streaming = false,
  defaultExpanded = false,
  onOpenFile,
}: ToolActivityGroupProps) {
  const [expanded, setExpanded] = useState(defaultExpanded);

  const summary = useMemo(() => summarizeToolActivityGroup(items, streaming), [items, streaming]);
  const hasRunning = streaming && items.some((item) => item.status === "running");
  const errorCount = items.filter((item) => item.status === "error").length;
  const deniedCount = items.filter((item) => item.status === "denied").length;

  if (items.length === 0) {
    return null;
  }

  return (
    <div data-testid="tool-activity-group" className="w-full">
      <button
        type="button"
        data-testid="tool-activity-group-toggle"
        aria-expanded={expanded}
        onClick={() => setExpanded((prev) => !prev)}
        className="ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] py-0.5 text-[12.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
      >
        {hasRunning && <Loader2 className="h-3 w-3 shrink-0 animate-spin" strokeWidth={1.6} />}
        <span>{summary}</span>
        {deniedCount > 0 && (
          <span className="text-[11px] font-normal text-[var(--ds-danger-text)]">
            · {deniedCount} denied
          </span>
        )}
        {errorCount > 0 && (
          <span className="text-[11px] font-normal text-[var(--ds-danger-text)]">
            · {errorCount} {errorCount === 1 ? "error" : "errors"}
          </span>
        )}
        {expanded ? (
          <ChevronDown className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
        ) : (
          <ChevronRight className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
        )}
      </button>

      {expanded && (
        <div
          data-testid="tool-activity-group-list"
          className="mt-1 ml-1.5 flex flex-col gap-0.5 border-l border-[var(--ds-border-color)] pl-3"
        >
          {items.map((item) => (
            <ToolActivityCard
              key={item.callId}
              item={item}
              defaultExpanded={false}
              onOpenFile={onOpenFile}
            />
          ))}
        </div>
      )}
    </div>
  );
});

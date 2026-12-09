import {
  AlertCircle,
  Check,
  ChevronDown,
  ChevronRight,
  FileCode2,
  FilePenLine,
  FileText,
  FolderSearch,
  Globe,
  Loader2,
  Search,
  ShieldBan,
  Terminal,
  Wrench,
} from "lucide-react";
import { useMemo, useState } from "react";
import { Badge } from "../../components/ui";
import { DiffViewer } from "../artifacts/DiffViewer";
import type { ToolActivityItem } from "./chatModels";

export interface ToolActivityCardProps {
  item: ToolActivityItem;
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
    case "shell":
      return Terminal;
    case "web_fetch":
    case "web_search":
      return Globe;
    default:
      return Wrench;
  }
}

function summarizeArgs(name: string, argumentsJson: string): string {
  try {
    const parsed = JSON.parse(argumentsJson) as Record<string, unknown>;
    if (!parsed || typeof parsed !== "object") return "";
    if (typeof parsed.path === "string" && parsed.path.trim().length > 0) {
      return parsed.path.trim();
    }
    if (typeof parsed.command === "string" && parsed.command.trim().length > 0) {
      return parsed.command.trim();
    }
    if (typeof parsed.pattern === "string" && parsed.pattern.trim().length > 0) {
      return parsed.pattern.trim();
    }
    if (typeof parsed.url === "string" && parsed.url.trim().length > 0) {
      return parsed.url.trim();
    }
    if (typeof parsed.query === "string" && parsed.query.trim().length > 0) {
      return parsed.query.trim();
    }
    if (name === "shell" && typeof parsed.cmd === "string") {
      return parsed.cmd.trim();
    }
  } catch {
    return "";
  }
  return "";
}

function formatPrettyJson(raw: string): string {
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

export function ToolActivityCard({ item, defaultExpanded, onOpenFile }: ToolActivityCardProps) {
  const [expanded, setExpanded] = useState(
    defaultExpanded ?? Boolean(item.diff || item.status === "denied"),
  );

  const Icon = toolIcon(item.name);
  const argHint = useMemo(
    () => summarizeArgs(item.name, item.argumentsJson),
    [item.argumentsJson, item.name],
  );
  const prettyArgs = useMemo(() => formatPrettyJson(item.argumentsJson), [item.argumentsJson]);

  const statusIndicator = (() => {
    switch (item.status) {
      case "running":
        return (
          <span className="inline-flex items-center gap-1 font-mono text-[10px] text-[var(--text-muted)]">
            <Loader2 className="h-3 w-3 animate-spin" strokeWidth={1.5} />
            <span>Running</span>
          </span>
        );
      case "denied":
        return (
          <Badge
            data-testid="tool-denied-badge"
            className="border-[#5a242b] bg-[#241114] text-[#fca5a5]"
          >
            <ShieldBan className="h-2.5 w-2.5" strokeWidth={1.75} />
            <span>Denied</span>
          </Badge>
        );
      case "error":
        return (
          <Badge className="border-[#5a242b] bg-[#241114] text-[#fca5a5]">
            <AlertCircle className="h-2.5 w-2.5" strokeWidth={1.75} />
            <span>Error</span>
          </Badge>
        );
      case "ok":
        return (
          <span className="inline-flex items-center gap-1 font-mono text-[10px] text-[#86efac]">
            <Check className="h-3 w-3" strokeWidth={1.75} />
            {item.diff ? (
              <span>
                +{item.diff.added} -{item.diff.removed}
              </span>
            ) : (
              <span>Done</span>
            )}
          </span>
        );
    }
  })();

  const bodyOutput = item.outputContent ?? item.outputPreview;

  return (
    <div
      data-testid="tool-activity-card"
      data-tool-name={item.name}
      className="w-full overflow-hidden rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)]"
    >
      <button
        type="button"
        data-testid="tool-activity-toggle"
        aria-expanded={expanded}
        onClick={() => setExpanded((prev) => !prev)}
        className="flex w-full items-center justify-between gap-2 px-3 py-2 text-left transition-colors hover:bg-[var(--bg-elevated)]"
      >
        <div className="flex min-w-0 items-center gap-2">
          {expanded ? (
            <ChevronDown
              className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
              strokeWidth={1.5}
            />
          ) : (
            <ChevronRight
              className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
              strokeWidth={1.5}
            />
          )}
          <Icon className="h-3.5 w-3.5 shrink-0 text-[var(--text-secondary)]" strokeWidth={1.5} />
          <span className="shrink-0 font-mono text-xs font-medium text-[var(--text-primary)]">
            {item.name}
          </span>
          {argHint && (
            <span className="truncate font-mono text-[11px] text-[var(--text-muted)]">
              {argHint}
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">{statusIndicator}</div>
      </button>

      {expanded && (
        <div className="flex flex-col gap-2.5 border-t border-[var(--border-hairline)] px-3 py-2.5">
          {item.status === "denied" && item.denialReason && (
            <div className="rounded-md border border-[#3f2226] bg-[#1a1113] px-2.5 py-1.5 text-xs text-[#fca5a5]">
              {item.denialKind && (
                <span className="mr-1.5 font-mono text-[10px] uppercase opacity-75">
                  [{item.denialKind}]
                </span>
              )}
              <span>{item.denialReason}</span>
            </div>
          )}

          {item.diff && <DiffViewer diff={item.diff} onOpenFile={onOpenFile} />}

          {!item.diff && item.argumentsJson && item.argumentsJson !== "{}" && (
            <div>
              <div className="mb-1 font-mono text-[10px] text-[var(--text-muted)] uppercase">
                Arguments
              </div>
              <pre className="max-h-36 overflow-auto rounded-md border border-[var(--border-hairline)] bg-[var(--bg-primary)] px-2.5 py-2 font-mono text-[11px] leading-relaxed whitespace-pre-wrap break-all text-[var(--text-secondary)]">
                {prettyArgs}
              </pre>
            </div>
          )}

          {!item.diff && bodyOutput && item.status !== "denied" && (
            <div>
              <div className="mb-1 font-mono text-[10px] text-[var(--text-muted)] uppercase">
                Output
              </div>
              <pre className="max-h-56 overflow-auto rounded-md border border-[var(--border-hairline)] bg-[var(--bg-primary)] px-2.5 py-2 font-mono text-[11px] leading-relaxed whitespace-pre-wrap break-all text-[var(--text-secondary)]">
                {bodyOutput}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

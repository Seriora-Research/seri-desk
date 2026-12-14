import { ExternalLink, FileDiff as FileDiffIcon } from "lucide-react";
import type { FileDiff_Serialize } from "../../bindings/tauri";

export interface DiffViewerProps {
  diff: FileDiff_Serialize;
  onOpenFile?: (path: string) => void;
}

export function DiffViewer({ diff, onOpenFile }: DiffViewerProps) {
  return (
    <div
      data-testid="diff-viewer"
      className="ds-border overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)]"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ds-border-color)] bg-[var(--ds-bg-recessed)] px-3 py-1.5">
        <div className="flex min-w-0 items-center gap-2">
          <FileDiffIcon
            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
            strokeWidth={1.5}
          />
          <span className="truncate font-mono text-[11px] text-[var(--ds-text-primary)]">
            {diff.path}
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <span
            data-testid="diff-stats"
            className="inline-flex items-center gap-1.5 font-mono text-[11px]"
          >
            <span className="text-[var(--ds-diff-add-text)]">+{diff.added}</span>
            <span className="text-[var(--ds-diff-del-text)]">-{diff.removed}</span>
          </span>

          {onOpenFile && (
            <button
              type="button"
              data-testid="diff-open-file"
              onClick={() => onOpenFile(diff.path)}
              className="ds-border ds-focus-ring inline-flex items-center gap-1 rounded-[6px] bg-[var(--ds-bg-elevated)] px-2 py-0.5 text-[10px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <ExternalLink className="h-2.5 w-2.5" strokeWidth={1.5} />
              <span>Open file</span>
            </button>
          )}
        </div>
      </div>

      {diff.hunks.length === 0 ? (
        <div className="px-3 py-2 font-mono text-[11px] text-[var(--ds-text-muted)]">
          (no changes)
        </div>
      ) : (
        <div className="max-h-96 overflow-auto font-mono text-[11px] leading-[1.45]">
          {diff.hunks.map((hunk) => (
            <div key={hunk.header} data-testid="diff-hunk">
              <div className="bg-[var(--ds-bg-subtle)] px-3 py-0.5 text-[10px] text-[var(--ds-text-muted)]">
                {hunk.header}
              </div>
              <table className="w-full border-collapse">
                <tbody>
                  {hunk.lines.map((line) => {
                    const rowClass =
                      line.kind === "add"
                        ? "bg-[var(--ds-diff-add-bg)] text-[var(--ds-diff-add-text)]"
                        : line.kind === "del"
                          ? "bg-[var(--ds-diff-del-bg)] text-[var(--ds-diff-del-text)]"
                          : "text-[var(--ds-text-secondary)]";
                    const prefix = line.kind === "add" ? "+" : line.kind === "del" ? "-" : " ";
                    const prefixColor =
                      line.kind === "add"
                        ? "text-[var(--ds-diff-add-text)]"
                        : line.kind === "del"
                          ? "text-[var(--ds-diff-del-text)]"
                          : "text-[var(--ds-text-muted)]";

                    return (
                      <tr
                        key={`${hunk.header}:${line.kind}:${line.oldLine ?? "n"}:${line.newLine ?? "n"}`}
                        className={rowClass}
                      >
                        <td className="w-10 select-none border-r border-[var(--ds-border-color)] px-1.5 text-right text-[10px] text-[var(--ds-text-muted)]">
                          {line.oldLine ?? ""}
                        </td>
                        <td className="w-10 select-none border-r border-[var(--ds-border-color)] px-1.5 text-right text-[10px] text-[var(--ds-text-muted)]">
                          {line.newLine ?? ""}
                        </td>
                        <td className={`w-4 select-none px-1 text-center ${prefixColor}`}>
                          {prefix}
                        </td>
                        <td className="pr-3 whitespace-pre-wrap break-all">{line.text}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

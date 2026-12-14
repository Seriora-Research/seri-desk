import { ExternalLink, FileDiff as FileDiffIcon } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { FileDiff_Serialize } from "../../bindings/tauri";

export interface DiffViewerProps {
  diff: FileDiff_Serialize;
  onOpenFile?: (path: string) => void;
}

export const DIFF_VIRTUALIZE_THRESHOLD = 120;
const DIFF_ROW_HEIGHT_PX = 20;
const DIFF_DEFAULT_VIEWPORT_HEIGHT_PX = 384;
const DIFF_OVERSCAN_ROWS = 20;

type DiffLine = FileDiff_Serialize["hunks"][number]["lines"][number];

type FlatDiffRow =
  | { kind: "hunk"; key: string; header: string }
  | { kind: "line"; key: string; line: DiffLine };

function getDiffLineStyles(kind: DiffLine["kind"]) {
  if (kind === "add") {
    return {
      rowClass: "bg-[var(--ds-diff-add-bg)] text-[var(--ds-diff-add-text)]",
      prefix: "+",
      prefixColor: "text-[var(--ds-diff-add-text)]",
    };
  }
  if (kind === "del") {
    return {
      rowClass: "bg-[var(--ds-diff-del-bg)] text-[var(--ds-diff-del-text)]",
      prefix: "-",
      prefixColor: "text-[var(--ds-diff-del-text)]",
    };
  }
  return {
    rowClass: "text-[var(--ds-text-secondary)]",
    prefix: " ",
    prefixColor: "text-[var(--ds-text-muted)]",
  };
}

const VirtualizedDiffBody = memo(function VirtualizedDiffBody({
  rows,
}: {
  rows: readonly FlatDiffRow[];
}) {
  const scrollContainerRef = useRef<HTMLDivElement>(null);
  const rafRef = useRef<number | null>(null);
  const prevRowsRef = useRef(rows);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(DIFF_DEFAULT_VIEWPORT_HEIGHT_PX);

  useEffect(() => {
    if (prevRowsRef.current !== rows) {
      prevRowsRef.current = rows;
      setScrollTop(0);
      if (scrollContainerRef.current) {
        scrollContainerRef.current.scrollTop = 0;
      }
    }
    if (scrollContainerRef.current) {
      const h = scrollContainerRef.current.clientHeight;
      if (h > 0) {
        setViewportHeight(h);
      }
    }
  }, [rows]);

  useEffect(() => {
    return () => {
      if (rafRef.current !== null && typeof window !== "undefined") {
        window.cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
    };
  }, []);

  const handleScroll = useCallback(() => {
    if (rafRef.current !== null) return;
    rafRef.current = window.requestAnimationFrame(() => {
      rafRef.current = null;
      const el = scrollContainerRef.current;
      if (!el) return;
      setScrollTop(el.scrollTop);
      if (el.clientHeight > 0 && el.clientHeight !== viewportHeight) {
        setViewportHeight(el.clientHeight);
      }
    });
  }, [viewportHeight]);

  const totalHeight = rows.length * DIFF_ROW_HEIGHT_PX;
  const startIdx = Math.max(0, Math.floor(scrollTop / DIFF_ROW_HEIGHT_PX) - DIFF_OVERSCAN_ROWS);
  const endIdx = Math.min(
    rows.length,
    Math.ceil((scrollTop + viewportHeight) / DIFF_ROW_HEIGHT_PX) + DIFF_OVERSCAN_ROWS,
  );
  const visibleRows = rows.slice(startIdx, endIdx);
  const offsetY = startIdx * DIFF_ROW_HEIGHT_PX;

  return (
    <div
      ref={scrollContainerRef}
      data-testid="diff-virtual-scroll"
      onScroll={handleScroll}
      style={{ contain: "content" }}
      className="h-96 overflow-auto font-mono text-[11px] leading-[20px]"
    >
      <div className="relative min-w-full w-max" style={{ height: `${totalHeight}px` }}>
        <div
          className="absolute inset-x-0 top-0 min-w-full"
          style={{ transform: `translateY(${offsetY}px)` }}
        >
          {visibleRows.map((row) => {
            if (row.kind === "hunk") {
              return (
                <div
                  key={row.key}
                  data-testid="diff-hunk"
                  className="h-[20px] bg-[var(--ds-bg-subtle)] px-3 text-[10px] leading-[20px] text-[var(--ds-text-muted)]"
                >
                  {row.header}
                </div>
              );
            }

            const { rowClass, prefix, prefixColor } = getDiffLineStyles(row.line.kind);
            return (
              <div
                key={row.key}
                data-testid="diff-row"
                className={`flex h-[20px] items-baseline ${rowClass}`}
              >
                <span className="w-10 shrink-0 select-none border-r border-[var(--ds-border-color)] px-1.5 text-right text-[10px] text-[var(--ds-text-muted)]">
                  {row.line.oldLine ?? ""}
                </span>
                <span className="w-10 shrink-0 select-none border-r border-[var(--ds-border-color)] px-1.5 text-right text-[10px] text-[var(--ds-text-muted)]">
                  {row.line.newLine ?? ""}
                </span>
                <span className={`w-4 shrink-0 select-none px-1 text-center ${prefixColor}`}>
                  {prefix}
                </span>
                <span className="min-w-0 flex-1 pr-3 whitespace-pre">{row.line.text}</span>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
});

export const DiffViewer = memo(function DiffViewer({ diff, onOpenFile }: DiffViewerProps) {
  const { totalLineCount, flatRows } = useMemo(() => {
    let lines = 0;
    for (const hunk of diff.hunks) {
      lines += hunk.lines.length;
    }
    if (lines <= DIFF_VIRTUALIZE_THRESHOLD) {
      return { totalLineCount: lines, flatRows: null as FlatDiffRow[] | null };
    }
    const rows: FlatDiffRow[] = [];
    for (let hIdx = 0; hIdx < diff.hunks.length; hIdx += 1) {
      const hunk = diff.hunks[hIdx];
      if (!hunk) continue;
      rows.push({ kind: "hunk", key: `hunk:${hIdx}:${hunk.header}`, header: hunk.header });
      for (let lIdx = 0; lIdx < hunk.lines.length; lIdx += 1) {
        const line = hunk.lines[lIdx];
        if (!line) continue;
        rows.push({
          kind: "line",
          key: `${hIdx}:${lIdx}:${line.kind}:${line.oldLine ?? "n"}:${line.newLine ?? "n"}`,
          line,
        });
      }
    }
    return { totalLineCount: lines, flatRows: rows };
  }, [diff.hunks]);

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
      ) : totalLineCount > DIFF_VIRTUALIZE_THRESHOLD && flatRows !== null ? (
        <VirtualizedDiffBody rows={flatRows} />
      ) : (
        <div
          style={{ contain: "content" }}
          className="max-h-96 overflow-auto font-mono text-[11px] leading-[1.45]"
        >
          {diff.hunks.map((hunk) => (
            <div key={hunk.header} data-testid="diff-hunk">
              <div className="bg-[var(--ds-bg-subtle)] px-3 py-0.5 text-[10px] text-[var(--ds-text-muted)]">
                {hunk.header}
              </div>
              <table className="w-full border-collapse">
                <tbody>
                  {hunk.lines.map((line) => {
                    const { rowClass, prefix, prefixColor } = getDiffLineStyles(line.kind);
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
});

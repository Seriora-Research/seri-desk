import { ExternalLink, FileDiff as FileDiffIcon } from "lucide-react";
import type { FileDiff_Serialize } from "../../bindings/tauri";

export interface DiffViewerProps {
  diff: FileDiff_Serialize;
  onOpenFile?: (path: string) => void;
}

export function DiffViewer({ diff, onOpenFile }: DiffViewerProps) {
  return (
    <div data-testid="diff-viewer" className="overflow-hidden rounded-xl bg-[#0D0D10]">
      <div className="flex flex-wrap items-center justify-between gap-2 bg-white/[0.03] px-3 py-1.5">
        <div className="flex min-w-0 items-center gap-2">
          <FileDiffIcon className="h-3.5 w-3.5 shrink-0 text-[#71717A]" strokeWidth={1.5} />
          <span className="truncate font-mono text-[11px] text-[#D4D4D8]">{diff.path}</span>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <span
            data-testid="diff-stats"
            className="inline-flex items-center gap-1.5 font-mono text-[11px]"
          >
            <span className="text-[#4ade80]">+{diff.added}</span>
            <span className="text-[#f87171]">-{diff.removed}</span>
          </span>

          {onOpenFile && (
            <button
              type="button"
              data-testid="diff-open-file"
              onClick={() => onOpenFile(diff.path)}
              className="inline-flex items-center gap-1 rounded-md bg-white/[0.06] px-2 py-0.5 text-[10px] font-medium text-[#A1A1AA] transition-colors hover:bg-white/[0.11] hover:text-[#FAFAFA]"
            >
              <ExternalLink className="h-2.5 w-2.5" strokeWidth={1.5} />
              <span>Open file</span>
            </button>
          )}
        </div>
      </div>

      {diff.hunks.length === 0 ? (
        <div className="px-3 py-2 font-mono text-[11px] text-[#71717A]">(no changes)</div>
      ) : (
        <div className="max-h-96 overflow-auto font-mono text-[11px] leading-[1.45]">
          {diff.hunks.map((hunk) => (
            <div key={hunk.header} data-testid="diff-hunk">
              <div className="bg-white/[0.02] px-3 py-0.5 text-[10px] text-[#71717A]">
                {hunk.header}
              </div>
              <table className="w-full border-collapse">
                <tbody>
                  {hunk.lines.map((line) => {
                    const rowClass =
                      line.kind === "add"
                        ? "bg-emerald-950/35 text-emerald-200"
                        : line.kind === "del"
                          ? "bg-rose-950/35 text-rose-200"
                          : "text-[#A1A1AA]";
                    const prefix = line.kind === "add" ? "+" : line.kind === "del" ? "-" : " ";
                    const prefixColor =
                      line.kind === "add"
                        ? "text-emerald-400"
                        : line.kind === "del"
                          ? "text-rose-400"
                          : "text-[#71717A]";

                    return (
                      <tr
                        key={`${hunk.header}:${line.kind}:${line.oldLine ?? "n"}:${line.newLine ?? "n"}`}
                        className={rowClass}
                      >
                        <td className="w-10 select-none border-r border-white/[0.05] px-1.5 text-right text-[10px] text-[#52525B]">
                          {line.oldLine ?? ""}
                        </td>
                        <td className="w-10 select-none border-r border-white/[0.05] px-1.5 text-right text-[10px] text-[#52525B]">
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

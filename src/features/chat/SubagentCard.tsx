import { Bot } from "lucide-react";
import type { SubagentStatus } from "../../bindings/tauri";
import { Badge } from "../../components/ui";
import { formatCostReport, formatTokenCount, type SubagentActivityItem } from "./chatModels";

export interface SubagentCardProps {
  subagent: SubagentActivityItem;
}

const SUBAGENT_STATUS_META: Record<SubagentStatus, { label: string; className: string }> = {
  started: {
    label: "Running",
    className: "border-[#2c3a5e] bg-[#111726] text-[#93c5fd]",
  },
  succeeded: {
    label: "Succeeded",
    className: "border-[#254434] bg-[#102018] text-[#86efac]",
  },
  failed: {
    label: "Failed",
    className: "border-[#3f2226] bg-[#1a1113] text-[#fca5a5]",
  },
  cancelled: {
    label: "Cancelled",
    className: "border-[var(--border-hairline)] bg-transparent text-[var(--text-muted)]",
  },
  "not-run": {
    label: "Not run",
    className: "border-[var(--border-hairline)] bg-transparent text-[var(--text-muted)]",
  },
};

export function SubagentCard({ subagent }: SubagentCardProps) {
  const statusMeta = SUBAGENT_STATUS_META[subagent.status];
  const totalTokens = subagent.usage.inputTokens + subagent.usage.outputTokens;
  const formattedCost = formatCostReport(subagent.cost);

  return (
    <section
      data-testid="subagent-card"
      data-subagent-id={subagent.subagentId}
      aria-label={`Subagent ${subagent.role}`}
      className="w-full rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3.5 py-2.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Bot className="h-3.5 w-3.5 shrink-0 text-[var(--text-secondary)]" strokeWidth={1.5} />
          <span className="font-mono text-xs font-medium text-[var(--text-primary)]">
            {subagent.role}
          </span>
          <Badge className={statusMeta.className}>{statusMeta.label}</Badge>
        </div>

        <div className="flex items-center gap-2 font-mono text-[10px] text-[var(--text-muted)]">
          {totalTokens > 0 && <span>{formatTokenCount(totalTokens)} tok</span>}
          {formattedCost && <span>{formattedCost}</span>}
        </div>
      </div>

      {subagent.summary.trim().length > 0 && (
        <p className="mt-1.5 text-xs leading-relaxed text-[var(--text-secondary)]">
          {subagent.summary}
        </p>
      )}
    </section>
  );
}

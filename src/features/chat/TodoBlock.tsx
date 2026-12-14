import { Check, ChevronDown, ChevronRight, Circle } from "lucide-react";
import { memo, useEffect, useState } from "react";
import type { TodoItem } from "../../bindings/tauri";
import { SubagentDotsSpinner } from "./SubagentCard";

export interface TodoBlockProps {
  items: readonly TodoItem[];
}

export const TodoBlock = memo(function TodoBlock({ items }: TodoBlockProps) {
  const doneCount = items.filter((item) => item.status === "done").length;
  const allDone = items.length > 0 && doneCount === items.length;
  const [collapsed, setCollapsed] = useState(allDone);

  useEffect(() => {
    setCollapsed(allDone);
  }, [allDone]);

  if (items.length === 0) {
    return null;
  }

  if (allDone && collapsed) {
    return (
      <section data-testid="todo-block" aria-label="Session task checklist" className="w-full">
        <button
          type="button"
          data-testid="todo-block-toggle"
          aria-expanded={false}
          onClick={() => setCollapsed(false)}
          className="ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] py-0.5 text-[12px] font-medium text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
        >
          <Check
            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
            strokeWidth={1.8}
          />
          <span>
            Completed {items.length} {items.length === 1 ? "step" : "steps"}
          </span>
          <ChevronRight className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
        </button>
      </section>
    );
  }

  return (
    <section
      data-testid="todo-block"
      aria-label="Session task checklist"
      className="ds-border group/todo relative w-full rounded-[12px] bg-[var(--ds-bg-elevated)] px-4 py-3"
    >
      {allDone && (
        <button
          type="button"
          data-testid="todo-block-toggle"
          aria-expanded={true}
          onClick={() => setCollapsed(true)}
          className="ds-focus-ring mb-2 inline-flex items-center gap-1.5 rounded-[6px] text-[11.5px] font-medium text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
        >
          <span>
            Completed {items.length} {items.length === 1 ? "step" : "steps"}
          </span>
          <ChevronDown className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
        </button>
      )}

      <ul className="flex flex-col gap-2">
        {items.map((item) => (
          <li key={item.id} className="flex items-start gap-2.5 text-[13px] leading-[1.4]">
            {item.status === "done" ? (
              <Check
                className="mt-[3px] h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
                strokeWidth={1.8}
              />
            ) : item.status === "in_progress" ? (
              <SubagentDotsSpinner className="mt-[3px] h-3.5 w-3.5 text-[var(--ds-text-primary)]" />
            ) : (
              <Circle
                className="mt-[3px] h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.5}
              />
            )}
            <span
              className={
                item.status === "done"
                  ? "text-[var(--ds-text-muted)]"
                  : item.status === "in_progress"
                    ? "font-medium text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)]"
              }
            >
              {item.content}
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
});

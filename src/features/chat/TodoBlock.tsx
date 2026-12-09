import { CheckCircle2, Circle, CircleDot, ListTodo } from "lucide-react";
import type { TodoItem } from "../../bindings/tauri";

export interface TodoBlockProps {
  items: readonly TodoItem[];
}

export function TodoBlock({ items }: TodoBlockProps) {
  if (items.length === 0) {
    return null;
  }

  const doneCount = items.filter((item) => item.status === "done").length;

  return (
    <section
      data-testid="todo-block"
      aria-label="Session task checklist"
      className="w-full rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-4 py-3"
    >
      <div className="flex items-center justify-between gap-2 pb-2">
        <div className="flex items-center gap-2">
          <ListTodo className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
          <span className="text-xs font-medium text-[var(--text-primary)]">Checklist</span>
        </div>
        <span className="font-mono text-[11px] text-[var(--text-muted)]">
          {doneCount}/{items.length}
        </span>
      </div>

      <ul className="flex flex-col gap-1.5">
        {items.map((item) => (
          <li key={item.id} className="flex items-start gap-2 text-xs">
            {item.status === "done" ? (
              <CheckCircle2
                className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#4ade80]"
                strokeWidth={1.75}
              />
            ) : item.status === "in_progress" ? (
              <CircleDot
                className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#93c5fd]"
                strokeWidth={1.75}
              />
            ) : (
              <Circle
                className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                strokeWidth={1.5}
              />
            )}
            <span
              className={
                item.status === "done"
                  ? "text-[var(--text-muted)] line-through"
                  : item.status === "in_progress"
                    ? "font-medium text-[var(--text-primary)]"
                    : "text-[var(--text-secondary)]"
              }
            >
              {item.content}
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}

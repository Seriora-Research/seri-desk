import { Check, ChevronDown, ChevronRight, Circle } from "lucide-react";
import { useEffect, useState } from "react";
import type { TodoItem } from "../../bindings/tauri";
import { SubagentDotsSpinner } from "./SubagentCard";

export interface TodoBlockProps {
  items: readonly TodoItem[];
}

export function TodoBlock({ items }: TodoBlockProps) {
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
          className="inline-flex items-center gap-1.5 py-0.5 text-[12px] font-medium text-[#71717A] transition-colors hover:text-[#E4E4E7]"
        >
          <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]/80" strokeWidth={1.8} />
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
      className="group/todo relative w-full rounded-xl border border-white/[0.07] bg-[#111115] px-4 py-3"
    >
      {allDone && (
        <button
          type="button"
          data-testid="todo-block-toggle"
          aria-expanded={true}
          onClick={() => setCollapsed(true)}
          className="mb-2 inline-flex items-center gap-1.5 text-[11.5px] font-medium text-[#71717A] transition-colors hover:text-[#E4E4E7]"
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
                className="mt-[3px] h-3.5 w-3.5 shrink-0 text-[#4ade80]/80"
                strokeWidth={1.8}
              />
            ) : item.status === "in_progress" ? (
              <SubagentDotsSpinner className="mt-[3px] h-3.5 w-3.5 text-[#D4D4D8]" />
            ) : (
              <Circle className="mt-[3px] h-3.5 w-3.5 shrink-0 text-[#52525B]" strokeWidth={1.5} />
            )}
            <span
              className={
                item.status === "done"
                  ? "text-[#71717A]"
                  : item.status === "in_progress"
                    ? "text-[#FAFAFA]"
                    : "text-[#A1A1AA]"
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

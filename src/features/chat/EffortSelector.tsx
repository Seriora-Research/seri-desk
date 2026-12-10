import { Check, ChevronDown } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { ReasoningEffort, ReasoningSupport } from "../../bindings/tauri";
import { supportedEffortsFor } from "./chatModels";

const EFFORT_LABELS: Record<ReasoningEffort, string> = {
  off: "Off",
  low: "Low",
  medium: "Med",
  high: "High",
  max: "Max",
};

export interface EffortSelectorProps {
  reasoning: ReasoningSupport;
  value: ReasoningEffort;
  onChange: (effort: ReasoningEffort) => void;
  disabled?: boolean;
}

function labelForTier(reasoning: ReasoningSupport, tier: ReasoningEffort): string {
  if (reasoning.type === "toggle") {
    return tier === "off" ? "Off" : "Think";
  }
  return EFFORT_LABELS[tier];
}

export function EffortSelector({
  reasoning,
  value,
  onChange,
  disabled = false,
}: EffortSelectorProps) {
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);

  const supported = supportedEffortsFor(reasoning);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (
        containerRef.current &&
        event.target instanceof Node &&
        !containerRef.current.contains(event.target)
      ) {
        setOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  if (supported.length === 0) {
    return null;
  }

  const activeTier = supported.includes(value) ? value : (supported[0] ?? "medium");

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        disabled={disabled}
        data-testid="effort-selector"
        aria-label="Reasoning effort"
        aria-expanded={open}
        aria-haspopup="listbox"
        onClick={() => setOpen((prev) => !prev)}
        className="inline-flex h-7 items-center gap-1 rounded-lg px-2 py-1 text-[11.5px] font-medium text-[var(--text-secondary)] transition-colors hover:bg-white/[0.05] hover:text-[var(--text-primary)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--text-secondary)] disabled:pointer-events-none disabled:opacity-45"
      >
        <span>{labelForTier(reasoning, activeTier)}</span>
        <ChevronDown className="h-3 w-3 shrink-0 text-[var(--text-muted)]" strokeWidth={1.75} />
      </button>

      {open && (
        <div
          role="listbox"
          aria-label="Reasoning effort options"
          data-testid="effort-menu"
          className="absolute bottom-full left-0 z-40 mb-1.5 min-w-[96px] overflow-hidden rounded-lg border border-white/[0.08] bg-[#111114] p-1 shadow-xl"
        >
          {supported.map((tier) => {
            const active = activeTier === tier;
            return (
              <button
                key={tier}
                type="button"
                role="option"
                aria-selected={active}
                data-testid={`effort-option-${tier}`}
                onClick={() => {
                  onChange(tier);
                  setOpen(false);
                }}
                className={`flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-[12px] transition-colors ${
                  active
                    ? "bg-white/[0.08] font-medium text-[var(--text-primary)]"
                    : "text-[var(--text-secondary)] hover:bg-white/[0.04] hover:text-[var(--text-primary)]"
                }`}
              >
                <span>{labelForTier(reasoning, tier)}</span>
                {active && <Check className="h-3 w-3 text-[var(--text-primary)]" strokeWidth={2} />}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

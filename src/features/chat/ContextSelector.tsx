import { Check, ChevronDown } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { ContextTier } from "../../bindings/tauri";

export interface ContextSelectorProps {
  contextTiers: readonly ContextTier[];
  value: number | null;
  onChange: (tokens: number) => void;
  disabled?: boolean;
}

function subtitleForTier(tier: ContextTier): string | null {
  if (tier.wire.kind === "anthropic-beta-header") {
    return "Extended";
  }
  if (tier.wire.kind === "ollama-num-ctx") {
    return "num_ctx";
  }
  if (tier.wire.kind === "client-budget-only" && !tier.isDefault) {
    return "Budget";
  }
  return null;
}

export function ContextSelector({
  contextTiers,
  value,
  onChange,
  disabled = false,
}: ContextSelectorProps) {
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);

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

  if (contextTiers.length <= 1) {
    return null;
  }

  const activeTier =
    contextTiers.find((tier) => tier.tokens === value) ??
    contextTiers.find((tier) => tier.isDefault) ??
    contextTiers[0];

  if (!activeTier) {
    return null;
  }

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        disabled={disabled}
        data-testid="context-selector"
        aria-label="Context window"
        aria-expanded={open}
        aria-haspopup="listbox"
        title={`Context window: ${activeTier.label}`}
        onClick={() => setOpen((prev) => !prev)}
        className="inline-flex h-7 items-center gap-1 rounded-lg px-2 py-1 text-[11.5px] font-medium text-[var(--text-secondary)] transition-colors hover:bg-white/[0.05] hover:text-[var(--text-primary)] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--text-secondary)] disabled:pointer-events-none disabled:opacity-45"
      >
        <span>{activeTier.label}</span>
        <ChevronDown className="h-3 w-3 shrink-0 text-[var(--text-muted)]" strokeWidth={1.75} />
      </button>

      {open && (
        <div
          role="listbox"
          aria-label="Context window options"
          data-testid="context-menu"
          className="absolute bottom-full left-0 z-40 mb-1.5 min-w-[144px] overflow-hidden rounded-lg border border-white/[0.08] bg-[#111114] p-1 shadow-2xl"
        >
          {contextTiers.map((tier) => {
            const active = activeTier.tokens === tier.tokens;
            const subtitle = subtitleForTier(tier);
            return (
              <button
                key={tier.id}
                type="button"
                role="option"
                aria-selected={active}
                data-testid={`context-option-${tier.id}`}
                onClick={() => {
                  onChange(tier.tokens);
                  setOpen(false);
                }}
                className={`flex w-full items-center justify-between gap-2.5 rounded-md px-2 py-1.5 text-left text-[12px] transition-colors ${
                  active
                    ? "bg-white/[0.08] font-medium text-[var(--text-primary)]"
                    : "text-[var(--text-secondary)] hover:bg-white/[0.04] hover:text-[var(--text-primary)]"
                }`}
              >
                <div className="flex items-baseline gap-1.5">
                  <span>{tier.label}</span>
                  {subtitle && (
                    <span className="text-[10.5px] font-normal text-[var(--text-muted)]">
                      {subtitle}
                    </span>
                  )}
                </div>
                {active && (
                  <Check className="h-3 w-3 shrink-0 text-[var(--text-primary)]" strokeWidth={2} />
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

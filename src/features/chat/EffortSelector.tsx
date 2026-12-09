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

export function EffortSelector({
  reasoning,
  value,
  onChange,
  disabled = false,
}: EffortSelectorProps) {
  const supported = supportedEffortsFor(reasoning);
  if (supported.length === 0) {
    return null;
  }

  return (
    <fieldset
      aria-label="Reasoning effort"
      data-testid="effort-selector"
      className="m-0 inline-flex h-7 items-center rounded-md border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-0.5"
    >
      {supported.map((tier) => {
        const active = value === tier;
        const label =
          reasoning.type === "toggle" ? (tier === "off" ? "Off" : "Think") : EFFORT_LABELS[tier];
        return (
          <button
            key={tier}
            type="button"
            disabled={disabled}
            aria-pressed={active}
            data-testid={`effort-option-${tier}`}
            onClick={() => onChange(tier)}
            className={`h-full rounded px-2 text-[11px] font-medium transition-colors disabled:pointer-events-none disabled:opacity-45 ${
              active
                ? "bg-[var(--bg-elevated)] text-[var(--text-primary)]"
                : "text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
            }`}
          >
            {label}
          </button>
        );
      })}
    </fieldset>
  );
}

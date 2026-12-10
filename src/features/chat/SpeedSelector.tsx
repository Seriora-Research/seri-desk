import { Zap } from "lucide-react";
import type { SpeedMode, SpeedTier } from "../../bindings/tauri";

export interface SpeedSelectorProps {
  speedTiers: readonly SpeedTier[];
  value: SpeedMode;
  onChange: (mode: SpeedMode) => void;
  disabled?: boolean;
}

export function SpeedSelector({
  speedTiers,
  value,
  onChange,
  disabled = false,
}: SpeedSelectorProps) {
  const fastTier = speedTiers.find((tier) => tier.mode === "fast");
  if (!fastTier) {
    return null;
  }

  const isFast = value === "fast";

  return (
    <button
      type="button"
      disabled={disabled}
      data-testid="speed-selector"
      aria-label="Toggle Fast mode"
      aria-pressed={isFast}
      title={isFast ? "Fast mode enabled (click for standard)" : "Toggle Fast mode"}
      onClick={() => onChange(isFast ? "standard" : "fast")}
      className={`inline-flex h-7 items-center gap-1 rounded-lg px-2 py-1 text-[11.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--text-secondary)] disabled:pointer-events-none disabled:opacity-45 ${
        isFast
          ? "bg-[#fcd34d]/10 text-[#fcd34d] hover:bg-[#fcd34d]/15"
          : "text-[var(--text-muted)] hover:bg-white/[0.05] hover:text-[var(--text-primary)]"
      }`}
    >
      <Zap className={`h-3 w-3 shrink-0 ${isFast ? "fill-current" : ""}`} strokeWidth={1.75} />
      <span>{fastTier.label}</span>
    </button>
  );
}

import type { HTMLAttributes } from "react";

export type BadgeVariant = "default" | "muted" | "subtle";

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  variant?: BadgeVariant;
}

const BADGE_CLASSES: Record<BadgeVariant, string> = {
  default:
    "border border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]",
  muted: "border border-[var(--border-hairline)] bg-transparent text-[var(--text-muted)]",
  subtle: "border border-[#2e2e36] bg-[#1a1a20] text-[var(--text-primary)]",
};

export function Badge({ variant = "default", className = "", ...rest }: BadgeProps) {
  return (
    <span
      className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-mono text-[10px] leading-none tracking-tight ${BADGE_CLASSES[variant]} ${className}`}
      {...rest}
    />
  );
}

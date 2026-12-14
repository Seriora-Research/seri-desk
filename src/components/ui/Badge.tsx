import type { HTMLAttributes } from "react";

export type BadgeVariant = "default" | "muted" | "subtle";

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  variant?: BadgeVariant;
  dotColor?: string;
}

const BADGE_CLASSES: Record<BadgeVariant, string> = {
  default: "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)]",
  muted: "bg-[var(--ds-bg-subtle)] text-[var(--ds-text-muted)]",
  subtle: "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]",
};

export function Badge({
  variant = "default",
  dotColor,
  className = "",
  children,
  ...rest
}: BadgeProps) {
  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 font-mono text-[10.5px] leading-none font-medium tracking-tight ${BADGE_CLASSES[variant]} ${className}`}
      {...rest}
    >
      {dotColor && (
        <span
          aria-hidden="true"
          className="h-2 w-2 shrink-0 rounded-full"
          style={{ backgroundColor: dotColor }}
        />
      )}
      {children}
    </span>
  );
}

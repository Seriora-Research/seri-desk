import type { HTMLAttributes } from "react";

export type BadgeVariant = "default" | "muted" | "subtle";

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  variant?: BadgeVariant;
}

const BADGE_CLASSES: Record<BadgeVariant, string> = {
  default: "bg-white/[0.06] text-[#A1A1AA]",
  muted: "bg-white/[0.035] text-[#71717A]",
  subtle: "bg-white/[0.09] text-[#E4E4E7]",
};

export function Badge({ variant = "default", className = "", ...rest }: BadgeProps) {
  return (
    <span
      className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-mono text-[10px] leading-none tracking-tight ${BADGE_CLASSES[variant]} ${className}`}
      {...rest}
    />
  );
}

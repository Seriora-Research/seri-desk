import type { ButtonHTMLAttributes } from "react";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "icon";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
}

const VARIANT_CLASSES: Record<ButtonVariant, string> = {
  primary:
    "bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)] hover:bg-[var(--ds-bg-inverted-hover)]",
  secondary:
    "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)] ds-border hover:bg-[var(--ds-bg-hover)]",
  ghost:
    "bg-transparent text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]",
  danger:
    "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)] hover:bg-[var(--ds-danger-bg-hover)]",
};

const SIZE_CLASSES: Record<ButtonSize, string> = {
  sm: "h-7 px-2.5 text-xs gap-1.5",
  md: "h-8 px-3 text-xs gap-1.5",
  icon: "h-7 w-7 p-0 justify-center",
};

export function Button({
  variant = "secondary",
  size = "md",
  type = "button",
  className = "",
  ...rest
}: ButtonProps) {
  return (
    <button
      type={type}
      className={`ds-focus-ring inline-flex shrink-0 items-center rounded-[6px] font-medium transition-colors disabled:pointer-events-none disabled:opacity-45 ${VARIANT_CLASSES[variant]} ${SIZE_CLASSES[size]} ${className}`}
      {...rest}
    />
  );
}

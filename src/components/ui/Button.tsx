import type { ButtonHTMLAttributes } from "react";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "icon";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
}

const VARIANT_CLASSES: Record<ButtonVariant, string> = {
  primary: "bg-[#FAFAFA] text-[#09090B] hover:bg-[#E4E4E7]",
  secondary: "bg-white/[0.06] text-[#E4E4E7] hover:bg-white/[0.11] hover:text-[#FAFAFA]",
  ghost: "bg-transparent text-[#8E8E99] hover:bg-white/[0.06] hover:text-[#FAFAFA]",
  danger: "bg-[#241316] text-[#fca5a5] hover:bg-[#32171c] hover:text-[#fecaca]",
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
      className={`inline-flex shrink-0 items-center rounded-md font-medium transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--text-secondary)] disabled:pointer-events-none disabled:opacity-45 ${VARIANT_CLASSES[variant]} ${SIZE_CLASSES[size]} ${className}`}
      {...rest}
    />
  );
}

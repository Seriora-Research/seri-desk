import type { InputHTMLAttributes } from "react";

export interface InputProps extends InputHTMLAttributes<HTMLInputElement> {
  label?: string;
}

export function Input({ label, id, className = "", ...rest }: InputProps) {
  const inputElement = (
    <input
      id={id}
      className={`h-8 w-full rounded-lg bg-white/[0.045] px-2.5 text-xs text-[var(--text-primary)] placeholder:text-[#63636E] transition-colors focus:bg-white/[0.07] focus:outline-none focus:ring-1 focus:ring-white/[0.1] disabled:opacity-50 ${className}`}
      {...rest}
    />
  );

  if (!label) {
    return inputElement;
  }

  return (
    <label className="flex flex-col gap-1.5" htmlFor={id}>
      <span className="text-[11.5px] font-medium text-[#8E8E99]">{label}</span>
      {inputElement}
    </label>
  );
}

import type { InputHTMLAttributes } from "react";

export interface InputProps extends InputHTMLAttributes<HTMLInputElement> {
  label?: string;
}

export function Input({ label, id, className = "", ...rest }: InputProps) {
  const inputElement = (
    <input
      id={id}
      className={`ds-input h-8 w-full px-2.5 text-xs transition-shadow disabled:opacity-50 ${className}`}
      {...rest}
    />
  );

  if (!label) {
    return inputElement;
  }

  return (
    <label className="flex flex-col gap-1.5" htmlFor={id}>
      <span className="text-xs font-normal text-[var(--ds-text-secondary)]">{label}</span>
      {inputElement}
    </label>
  );
}

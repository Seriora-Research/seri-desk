export interface SeriLogoProps {
  className?: string;
  width?: number;
  height?: number;
}

export function SeriLogo({ className, width = 56, height = 12 }: SeriLogoProps) {
  return (
    <svg
      width={width}
      height={height}
      viewBox="0 0 622 128"
      fill="currentColor"
      aria-hidden="true"
      data-seri-logo="official"
      className={className}
    >
      <path d="M410 122A102 102 0 1 0 210 122Z" />
      <path d="M0 121Q310 115 622 121Q310 128 0 121Z" />
    </svg>
  );
}

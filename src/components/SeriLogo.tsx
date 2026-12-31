import { useId } from "react";

export interface SeriLogoProps {
  className?: string;
  width?: number;
  height?: number;
  faded?: boolean;
}

const COMPACT_VIEWBOX = "0 0 48 11";
const COMPACT_MARK_PATH = "M0.5 10.9L16.05 9.3A8 8 0 1 1 31.95 9.3L47.5 10.9L47.5 11L0.5 11Z";

const STANDARD_VIEWBOX = "0 0 240 54";
const STANDARD_MARK_PATH =
  "M4 49.73Q48 47.6 86.61 46.2A34 34 0 1 1 153.39 46.2Q192 47.6 236 49.73L4 49.73Z";

export function SeriLogo({ className, width = 48, height = 11, faded = false }: SeriLogoProps) {
  const gradientId = useId();
  const compact = height <= 14;
  const viewBox = compact ? COMPACT_VIEWBOX : STANDARD_VIEWBOX;
  const markPath = compact ? COMPACT_MARK_PATH : STANDARD_MARK_PATH;

  return (
    <svg
      width={width}
      height={height}
      viewBox={viewBox}
      fill="none"
      shapeRendering="geometricPrecision"
      aria-hidden="true"
      data-seri-logo="official"
      className={className}
    >
      {faded && (
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="currentColor" stopOpacity="0.48" />
            <stop offset="70%" stopColor="currentColor" stopOpacity="0.36" />
            <stop offset="100%" stopColor="currentColor" stopOpacity="0.25" />
          </linearGradient>
        </defs>
      )}
      <path d={markPath} fill={faded ? `url(#${gradientId})` : "currentColor"} />
    </svg>
  );
}

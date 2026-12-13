import { Info } from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

export interface InfoTooltipProps {
  text: string;
  label?: string;
}

const TOOLTIP_MAX_WIDTH = 240;
const VIEWPORT_PADDING = 12;

export function InfoTooltip({ text, label }: InfoTooltipProps) {
  const [open, setOpen] = useState(false);
  const [coords, setCoords] = useState<{ top: number; left: number; below: boolean } | null>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const tooltipId = useId();

  const updatePosition = useCallback(() => {
    const el = triggerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const centerX = rect.left + rect.width / 2;
    const half = TOOLTIP_MAX_WIDTH / 2;
    const clampedLeft = Math.max(
      VIEWPORT_PADDING + half,
      Math.min(centerX, window.innerWidth - VIEWPORT_PADDING - half),
    );
    const below = rect.top < 72;
    setCoords({
      top: below ? rect.bottom + 6 : rect.top - 6,
      left: clampedLeft,
      below,
    });
  }, []);

  useEffect(() => {
    if (!open) return;
    updatePosition();
    const onScrollOrResize = () => updatePosition();
    window.addEventListener("scroll", onScrollOrResize, true);
    window.addEventListener("resize", onScrollOrResize);
    return () => {
      window.removeEventListener("scroll", onScrollOrResize, true);
      window.removeEventListener("resize", onScrollOrResize);
    };
  }, [open, updatePosition]);

  const handleOpen = () => {
    updatePosition();
    setOpen(true);
  };

  const handleClose = () => {
    setOpen(false);
  };

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        aria-label={label ? `Info about ${label}` : "More info"}
        aria-describedby={open ? tooltipId : undefined}
        onMouseEnter={handleOpen}
        onMouseLeave={handleClose}
        onFocus={handleOpen}
        onBlur={handleClose}
        onClick={(event) => {
          event.preventDefault();
          if (open) handleClose();
          else handleOpen();
        }}
        className="inline-flex h-4 w-4 shrink-0 cursor-help items-center justify-center rounded-full text-[#52525B] transition-colors hover:text-[#A1A1AA] focus:text-[#D4D4D8] focus:outline-none"
      >
        <Info className="h-3 w-3" strokeWidth={1.7} />
      </button>

      {open &&
        coords &&
        typeof document !== "undefined" &&
        createPortal(
          <div
            id={tooltipId}
            role="tooltip"
            style={{
              top: coords.top,
              left: coords.left,
              maxWidth: TOOLTIP_MAX_WIDTH,
              transform: coords.below ? "translate(-50%, 0)" : "translate(-50%, -100%)",
            }}
            className="pointer-events-none fixed z-[100] rounded-lg bg-[#1A1A20] px-2.5 py-1.5 text-[11px] leading-[1.45] font-normal text-[#D4D4D8] shadow-[0_10px_30px_rgba(0,0,0,0.6)] ring-1 ring-white/[0.08]"
          >
            {text}
          </div>,
          document.body,
        )}
    </>
  );
}

import { type MutableRefObject, memo, useEffect, useRef } from "react";
import { VOICE_WAVEFORM_BARS } from "./useComposerVoice";

const BAR_WIDTH_PX = 2;
const BAR_GAP_PX = 2;
const BAR_RADIUS_PX = 1;
const MIN_BAR_HEIGHT_PX = 2;
const ACTIVE_LEVEL_THRESHOLD = 0.04;
const FALLBACK_WIDTH_PX = 128;
const FALLBACK_HEIGHT_PX = 20;

export interface VoiceWaveformMeterProps {
  levelsRef: MutableRefObject<Float32Array>;
  active: boolean;
}

function drawRoundedBar(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number,
) {
  const r = Math.min(radius, width / 2, height / 2);
  if (typeof ctx.roundRect === "function") {
    ctx.beginPath();
    ctx.roundRect(x, y, width, height, r);
    ctx.fill();
    return;
  }
  ctx.fillRect(x, y, width, height);
}

export const VoiceWaveformMeter = memo(function VoiceWaveformMeter({
  levelsRef,
  active,
}: VoiceWaveformMeterProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    if (!active) return;
    const canvas = canvasRef.current;
    if (!canvas) return;

    let ctx: CanvasRenderingContext2D | null = null;
    try {
      ctx = canvas.getContext("2d");
    } catch {
      return;
    }
    if (!ctx) return;
    const drawingCtx = ctx;

    let rafId: number | null = null;
    let disposed = false;

    const readThemeColors = () => {
      if (typeof window === "undefined" || typeof window.getComputedStyle !== "function") {
        return { primary: "#ededed", muted: "#666666" };
      }
      const styles = window.getComputedStyle(document.documentElement);
      return {
        primary: styles.getPropertyValue("--ds-text-primary").trim() || "#ededed",
        muted: styles.getPropertyValue("--ds-text-muted").trim() || "#666666",
      };
    };

    let colors = readThemeColors();
    let frameCount = 0;

    const renderFrame = () => {
      if (disposed) return;

      frameCount += 1;
      if (frameCount % 60 === 0) {
        colors = readThemeColors();
      }

      const rect = canvas.getBoundingClientRect();
      const cssWidth = rect.width > 0 ? Math.round(rect.width) : FALLBACK_WIDTH_PX;
      const cssHeight = rect.height > 0 ? Math.round(rect.height) : FALLBACK_HEIGHT_PX;
      const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
      const backingWidth = Math.max(1, Math.round(cssWidth * dpr));
      const backingHeight = Math.max(1, Math.round(cssHeight * dpr));

      if (canvas.width !== backingWidth || canvas.height !== backingHeight) {
        canvas.width = backingWidth;
        canvas.height = backingHeight;
      }

      drawingCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
      drawingCtx.clearRect(0, 0, cssWidth, cssHeight);

      const levels = levelsRef.current;
      const barCount = Math.min(VOICE_WAVEFORM_BARS, levels.length);
      const totalWidth = barCount * BAR_WIDTH_PX + Math.max(0, barCount - 1) * BAR_GAP_PX;
      const startX = Math.max(0, Math.floor((cssWidth - totalWidth) / 2));
      const maxBarHeight = Math.max(MIN_BAR_HEIGHT_PX, cssHeight - 2);
      const midY = cssHeight / 2;

      for (let i = 0; i < barCount; i += 1) {
        const level = levels[i] ?? 0;
        const clamped = Math.max(0, Math.min(1, level));
        const height = Math.max(
          MIN_BAR_HEIGHT_PX,
          Math.round(MIN_BAR_HEIGHT_PX + clamped * (maxBarHeight - MIN_BAR_HEIGHT_PX)),
        );
        const x = startX + i * (BAR_WIDTH_PX + BAR_GAP_PX);
        const y = midY - height / 2;
        drawingCtx.fillStyle = clamped >= ACTIVE_LEVEL_THRESHOLD ? colors.primary : colors.muted;
        drawRoundedBar(drawingCtx, x, y, BAR_WIDTH_PX, height, BAR_RADIUS_PX);
      }

      if (typeof window !== "undefined" && typeof window.requestAnimationFrame === "function") {
        rafId = window.requestAnimationFrame(renderFrame);
      }
    };

    renderFrame();

    return () => {
      disposed = true;
      if (rafId !== null && typeof window !== "undefined") {
        window.cancelAnimationFrame(rafId);
      }
    };
  }, [active, levelsRef]);

  return (
    <canvas
      ref={canvasRef}
      data-testid="voice-waveform-canvas"
      className="h-5 w-32 shrink-0 sm:w-44"
    />
  );
});

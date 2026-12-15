import { useEffect, useRef, useState } from "react";

export const FIRST_CHUNK_INSTANT_CHARS = 20;

const MIN_DT_MS = 4;
const MAX_DT_MS = 64;
const DEFAULT_FRAME_MS = 1000 / 60;
const BASE_CHARS_PER_SEC = 140;
const CATCHUP_RATE_PER_SEC = 7.5;
const WORD_LOOKAHEAD_CHARS = 4;
const SNAP_REMAINING_THRESHOLD = 3;

function isHighSurrogate(code: number): boolean {
  return code >= 0xd800 && code <= 0xdbff;
}

function isWordChar(ch: string): boolean {
  return /[A-Za-z0-9_]/.test(ch);
}

function isWhitespace(ch: string): boolean {
  return /\s/.test(ch);
}

export function prefersReducedMotion(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export function stepSmoothedStream(displayedLen: number, targetLen: number, dtMs: number): number {
  if (displayedLen >= targetLen) {
    return targetLen;
  }
  const backlog = targetLen - displayedLen;
  if (backlog <= SNAP_REMAINING_THRESHOLD) {
    return targetLen;
  }
  const clampedDt = Math.min(MAX_DT_MS, Math.max(MIN_DT_MS, dtMs));
  const charsPerSec = BASE_CHARS_PER_SEC + backlog * CATCHUP_RATE_PER_SEC;
  const step = Math.max(1, Math.round((charsPerSec * clampedDt) / 1000));
  return Math.min(targetLen, displayedLen + step);
}

export function advanceToSafeBoundary(
  text: string,
  currentLen: number,
  targetNextLen: number,
): number {
  let next = Math.max(currentLen, Math.min(text.length, targetNextLen));
  if (next >= text.length) {
    return text.length;
  }

  if (next > 0 && isHighSurrogate(text.charCodeAt(next - 1))) {
    next = Math.min(text.length, next + 1);
  }

  if (next < text.length && next - currentLen >= 2 && isWordChar(text.charAt(next))) {
    const limit = Math.min(text.length, next + WORD_LOOKAHEAD_CHARS);
    for (let i = next + 1; i <= limit; i++) {
      if (i === text.length || isWhitespace(text.charAt(i))) {
        next = i;
        break;
      }
      if (!isWordChar(text.charAt(i))) {
        break;
      }
    }
  }

  if (next > 0 && next < text.length && isHighSurrogate(text.charCodeAt(next - 1))) {
    next = Math.min(text.length, next + 1);
  }

  return next;
}

export function computeInitialRevealLen(text: string): number {
  if (text.length === 0) {
    return 0;
  }
  if (text.length <= FIRST_CHUNK_INSTANT_CHARS) {
    return text.length;
  }
  return advanceToSafeBoundary(text, 0, FIRST_CHUNK_INSTANT_CHARS);
}

function isContinuation(prev: string, next: string): boolean {
  if (next.length < prev.length) {
    return false;
  }
  if (prev.length === 0) {
    return true;
  }
  const probeLen = Math.min(prev.length, 32);
  return next.startsWith(prev.slice(0, probeLen));
}

export function useSmoothedStreamText(targetText: string, active: boolean): string {
  const reducedMotion = prefersReducedMotion();
  const [displayedLen, setDisplayedLen] = useState<number>(() => targetText.length);

  const prevTargetRef = useRef<string>(targetText);
  const targetTextRef = useRef<string>(targetText);
  const cursorRef = useRef<number>(targetText.length);
  const rafIdRef = useRef<number | null>(null);
  const lastFrameMsRef = useRef<number | null>(null);

  targetTextRef.current = targetText;

  const prevTarget = prevTargetRef.current;
  const continued = isContinuation(prevTarget, targetText);

  let effectiveLen: number;
  if (!active || reducedMotion || targetText.length === 0) {
    effectiveLen = targetText.length;
  } else if (!continued || (displayedLen === 0 && targetText.length > 0)) {
    effectiveLen = computeInitialRevealLen(targetText);
  } else {
    effectiveLen = Math.min(displayedLen, targetText.length);
  }

  useEffect(() => {
    const wasContinued = isContinuation(prevTargetRef.current, targetText);
    prevTargetRef.current = targetText;

    const cancelPending = () => {
      if (rafIdRef.current !== null) {
        cancelAnimationFrame(rafIdRef.current);
        rafIdRef.current = null;
      }
      lastFrameMsRef.current = null;
    };

    if (!active || reducedMotion || targetText.length === 0) {
      cancelPending();
      cursorRef.current = targetText.length;
      if (displayedLen !== targetText.length) {
        setDisplayedLen(targetText.length);
      }
      return;
    }

    if (!wasContinued) {
      cursorRef.current = effectiveLen;
    } else {
      cursorRef.current = Math.max(cursorRef.current, effectiveLen);
    }

    if (effectiveLen !== displayedLen) {
      setDisplayedLen(effectiveLen);
    }

    if (cursorRef.current >= targetText.length) {
      cancelPending();
      return;
    }

    if (rafIdRef.current !== null) {
      return;
    }

    const tick = (now: number) => {
      rafIdRef.current = null;
      const dt = lastFrameMsRef.current === null ? DEFAULT_FRAME_MS : now - lastFrameMsRef.current;
      lastFrameMsRef.current = now;

      const latestTarget = targetTextRef.current;
      const cur = cursorRef.current;
      if (cur >= latestTarget.length) {
        lastFrameMsRef.current = null;
        return;
      }

      const rawNext = stepSmoothedStream(cur, latestTarget.length, dt);
      const next = advanceToSafeBoundary(latestTarget, cur, rawNext);
      cursorRef.current = next;
      setDisplayedLen(next);

      if (next < latestTarget.length) {
        rafIdRef.current = requestAnimationFrame(tick);
      } else {
        lastFrameMsRef.current = null;
      }
    };

    rafIdRef.current = requestAnimationFrame(tick);
  }, [active, displayedLen, effectiveLen, reducedMotion, targetText]);

  useEffect(() => {
    return () => {
      if (rafIdRef.current !== null) {
        cancelAnimationFrame(rafIdRef.current);
        rafIdRef.current = null;
      }
      lastFrameMsRef.current = null;
    };
  }, []);

  return effectiveLen >= targetText.length ? targetText : targetText.slice(0, effectiveLen);
}

export interface StreamDeltaChunk {
  text: string;
  reasoning: string;
}

export interface StreamBuffer {
  pushText(delta: string): void;
  pushReasoning(delta: string): void;
  flush(): void;
  dispose(): void;
}

export function createStreamBuffer(onFlush: (chunk: StreamDeltaChunk) => void): StreamBuffer {
  let pendingText = "";
  let pendingReasoning = "";
  let rafId: number | null = null;
  let microtaskScheduled = false;
  let disposed = false;

  const cancelScheduled = () => {
    if (rafId !== null && typeof globalThis.cancelAnimationFrame === "function") {
      globalThis.cancelAnimationFrame(rafId);
    }
    rafId = null;
    microtaskScheduled = false;
  };

  const emitPending = () => {
    rafId = null;
    microtaskScheduled = false;
    if (disposed || (pendingText.length === 0 && pendingReasoning.length === 0)) {
      return;
    }
    const text = pendingText;
    const reasoning = pendingReasoning;
    pendingText = "";
    pendingReasoning = "";
    onFlush({ text, reasoning });
  };

  const scheduleFlush = () => {
    if (disposed || rafId !== null || microtaskScheduled) {
      return;
    }
    if (
      typeof globalThis.requestAnimationFrame === "function" &&
      typeof globalThis.cancelAnimationFrame === "function"
    ) {
      rafId = globalThis.requestAnimationFrame(() => {
        emitPending();
      });
      return;
    }
    microtaskScheduled = true;
    queueMicrotask(() => {
      if (!microtaskScheduled) {
        return;
      }
      emitPending();
    });
  };

  return {
    pushText(delta) {
      if (disposed || delta.length === 0) {
        return;
      }
      pendingText += delta;
      scheduleFlush();
    },
    pushReasoning(delta) {
      if (disposed || delta.length === 0) {
        return;
      }
      pendingReasoning += delta;
      scheduleFlush();
    },
    flush() {
      cancelScheduled();
      emitPending();
    },
    dispose() {
      disposed = true;
      cancelScheduled();
      pendingText = "";
      pendingReasoning = "";
    },
  };
}

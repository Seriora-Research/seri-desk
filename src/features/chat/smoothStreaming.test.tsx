import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";
import type { ActiveStreamState } from "./chatModels";
import { MarkdownContent } from "./MarkdownContent";
import { StreamingAssistantBubble } from "./MessageBubble";
import { healIncompleteMarkdownBlock } from "./streamingMarkdown";
import {
  advanceToSafeBoundary,
  computeInitialRevealLen,
  FIRST_CHUNK_INSTANT_CHARS,
  stepSmoothedStream,
} from "./useSmoothedStreamText";

function makeStream(overrides: Partial<ActiveStreamState> = {}): ActiveStreamState {
  return {
    turnActive: true,
    startedAtMs: 1_000,
    text: "",
    reasoning: "",
    warnings: [],
    errorMessage: null,
    optimisticUserText: null,
    optimisticAttachments: [],
    injectedSegments: [],
    lastUsage: null,
    lastCost: null,
    servedProvider: null,
    latencyMs: null,
    doneReason: null,
    ...overrides,
  };
}

describe("stepSmoothedStream & advanceToSafeBoundary", () => {
  it("scales pacing velocity with backlog and snaps tiny tails", () => {
    const smallStep = stepSmoothedStream(0, 20, 16.67);
    const largeStep = stepSmoothedStream(0, 400, 16.67);

    expect(smallStep).toBeGreaterThan(0);
    expect(smallStep).toBeLessThan(20);
    expect(largeStep).toBeGreaterThan(smallStep * 4);
    expect(stepSmoothedStream(17, 20, 16.67)).toBe(20);
    expect(stepSmoothedStream(20, 20, 16.67)).toBe(20);
  });

  it("never splits UTF-16 surrogate pairs such as emojis", () => {
    const text = "Hi 🚀 world";
    // "Hi " is length 3, high surrogate of 🚀 is at index 3, low surrogate at index 4.
    const next = advanceToSafeBoundary(text, 0, 4);
    expect(next).toBe(5);
    expect(text.slice(0, next)).toBe("Hi 🚀");
  });

  it("snaps cleanly across short word boundaries without over-jumping long tokens", () => {
    const text = "Hello world from Seri";
    // Landing at index 8 ("Hello wo") looks ahead 3 chars to complete "world" at index 11.
    expect(advanceToSafeBoundary(text, 0, 8)).toBe(11);

    const longToken = "abcdefghijklmnopqrstuvwxyz";
    expect(advanceToSafeBoundary(longToken, 0, 10)).toBe(10);
  });

  it("reveals short first chunks immediately and caps large first bursts", () => {
    expect(computeInitialRevealLen("")).toBe(0);
    expect(computeInitialRevealLen("Hello")).toBe(5);

    const longBurst =
      "Here is a detailed explanation of how smooth streaming renders tokens cleanly.";
    const initial = computeInitialRevealLen(longBurst);
    expect(initial).toBeGreaterThanOrEqual(FIRST_CHUNK_INSTANT_CHARS);
    expect(initial).toBeLessThan(longBurst.length);
  });
});

describe("healIncompleteMarkdownBlock", () => {
  it("heals unclosed bold, partial bold closing, and strips bare trailing markers", () => {
    expect(healIncompleteMarkdownBlock("Built with **Seri Desk")).toBe("Built with **Seri Desk**");
    expect(healIncompleteMarkdownBlock("Built with **Seri Desk*")).toBe("Built with **Seri Desk**");
    expect(healIncompleteMarkdownBlock("Built with **")).toBe("Built with ");
    expect(healIncompleteMarkdownBlock("Built with *")).toBe("Built with ");
  });

  it("heals unclosed inline code and strips bare trailing backticks", () => {
    expect(healIncompleteMarkdownBlock("Run `pnpm test")).toBe("Run `pnpm test`");
    expect(healIncompleteMarkdownBlock("Run `")).toBe("Run ");
  });

  it("heals unclosed strikethrough and partial closing tildes", () => {
    expect(healIncompleteMarkdownBlock("Removed ~~old path")).toBe("Removed ~~old path~~");
    expect(healIncompleteMarkdownBlock("Removed ~~old path~")).toBe("Removed ~~old path~~");
    expect(healIncompleteMarkdownBlock("Removed ~~")).toBe("Removed ");
  });

  it("hides dangling partial markdown link tails while keeping the label readable", () => {
    expect(healIncompleteMarkdownBlock("Open [Seri Desktop](https://seri-ag")).toBe(
      "Open Seri Desktop",
    );
  });

  it("ignores formatting markers inside inline code and leaves fenced code blocks untouched", () => {
    const withCode = "Check `foo **bar** ~~baz~~` right now.";
    expect(healIncompleteMarkdownBlock(withCode)).toBe(withCode);

    const fenced = "```ts\nconst x = **1";
    expect(healIncompleteMarkdownBlock(fenced)).toBe(fenced);
  });
});

describe("StreamingAssistantBubble smooth pacing integration", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("glides large bursts across rAF frames, notifies onContentGrowth, and stops at 0 idle rAFs", () => {
    const rafQueue: Array<{ id: number; cb: FrameRequestCallback }> = [];
    let nextId = 1;
    const rafSpy = vi
      .spyOn(globalThis, "requestAnimationFrame")
      .mockImplementation((cb: FrameRequestCallback) => {
        const id = nextId++;
        rafQueue.push({ id, cb });
        return id;
      });
    vi.spyOn(globalThis, "cancelAnimationFrame").mockImplementation((id: number) => {
      const idx = rafQueue.findIndex((entry) => entry.id === id);
      if (idx >= 0) {
        rafQueue.splice(idx, 1);
      }
    });

    const onGrowth = vi.fn();
    const { rerender } = render(
      <StreamingAssistantBubble stream={makeStream({ text: "" })} onContentGrowth={onGrowth} />,
    );

    const fullText =
      "First sentence introduces the architecture cleanly, and the rest of this streaming paragraph glides smoothly across animation frames without abrupt jumps.";
    rerender(
      <StreamingAssistantBubble
        stream={makeStream({ text: fullText })}
        onContentGrowth={onGrowth}
      />,
    );

    const bubble = screen.getByTestId("streaming-assistant-bubble");
    const firstLength = bubble.textContent?.length ?? 0;
    expect(firstLength).toBeGreaterThanOrEqual(FIRST_CHUNK_INSTANT_CHARS);
    expect(firstLength).toBeLessThan(fullText.length);
    expect(rafQueue.length).toBe(1);

    let now = 16;
    let safety = 0;
    while (rafQueue.length > 0 && safety < 60) {
      safety += 1;
      now += 16.67;
      act(() => {
        const batch = rafQueue.splice(0, rafQueue.length);
        for (const item of batch) {
          item.cb(now);
        }
      });
    }

    expect(bubble.textContent).toBe(fullText);
    expect(rafQueue.length).toBe(0);
    expect(rafSpy.mock.calls.length).toBeGreaterThan(2);
    expect(onGrowth.mock.calls.length).toBeGreaterThan(2);
  });

  it("snaps immediately to full text when the turn finishes", () => {
    vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation(() => 1);
    vi.spyOn(globalThis, "cancelAnimationFrame").mockImplementation(() => {});

    const { rerender } = render(<StreamingAssistantBubble stream={makeStream({ text: "" })} />);
    const fullText =
      "A long streaming burst that has not finished pacing yet before turnActive flips false.";
    rerender(<StreamingAssistantBubble stream={makeStream({ text: fullText })} />);

    const bubble = screen.getByTestId("streaming-assistant-bubble");
    expect((bubble.textContent ?? "").length).toBeLessThan(fullText.length);

    rerender(
      <StreamingAssistantBubble stream={makeStream({ text: fullText, turnActive: false })} />,
    );
    expect(bubble.textContent).toBe(fullText);
  });

  it("bypasses rAF pacing when prefers-reduced-motion is enabled", () => {
    const rafSpy = vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation(() => 1);
    const originalMatchMedia = Object.getOwnPropertyDescriptor(window, "matchMedia");
    Object.defineProperty(window, "matchMedia", {
      configurable: true,
      writable: true,
      value: (query: string) =>
        ({
          matches: query === "(prefers-reduced-motion: reduce)",
          media: query,
          onchange: null,
          addListener: () => {},
          removeListener: () => {},
          addEventListener: () => {},
          removeEventListener: () => {},
          dispatchEvent: () => false,
        }) as MediaQueryList,
    });

    try {
      const { rerender } = render(<StreamingAssistantBubble stream={makeStream({ text: "" })} />);
      const fullText =
        "Reduced motion users see the full streamed chunk immediately with zero animation loop.";
      rerender(<StreamingAssistantBubble stream={makeStream({ text: fullText })} />);

      expect(screen.getByTestId("streaming-assistant-bubble").textContent).toBe(fullText);
      expect(rafSpy).not.toHaveBeenCalled();
    } finally {
      if (originalMatchMedia) {
        Object.defineProperty(window, "matchMedia", originalMatchMedia);
      } else {
        Reflect.deleteProperty(window, "matchMedia");
      }
    }
  });

  it("heals incomplete bold syntax and applies ds-stream-block while streaming", () => {
    const { container } = render(
      <MarkdownContent content={"Testing **live bold"} streaming={true} />,
    );

    const strong = container.querySelector("strong");
    expect(strong).not.toBeNull();
    expect(strong?.textContent).toBe("live bold");
    expect(container.querySelector(".ds-stream-block")).not.toBeNull();
  });

  it("keeps chat pinned to the bottom when smooth streaming finishes even if scrollHeight jumps on swap", async () => {
    let finishTurn: (() => void) | undefined;
    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "grok-build",
          binaryFound: true,
          binaryPath: "/usr/local/bin/grok",
          authenticated: true,
          accounts: [
            {
              id: "default",
              runtimeId: "grok-build",
              label: "Personal",
              email: null,
              planType: "pro",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
          ],
        },
      ],
      sendChatResponder: async (_input, onEvent) => {
        const reply =
          "First paragraph streamed smoothly.\n\nSecond paragraph that grows the final message height after turn completion.";
        onEvent({ type: "text-delta", text: reply });
        await new Promise<void>((resolve) => {
          finishTurn = resolve;
        });
        const usage = {
          inputTokens: 40,
          outputTokens: 30,
          cacheReadTokens: 0,
          cacheWriteTokens: 0,
        };
        const cost = { amountUsd: 0, status: "included" as const, source: "subscription" };
        onEvent({ type: "done", reason: "no-tool-call", totalUsage: usage, totalCost: cost });
        return { assistantText: reply };
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
    });

    const transcript = screen.getByTestId("chat-transcript");
    let mockScrollHeight = 1_200;
    const mockClientHeight = 500;
    let currentScrollTop = 700;
    Object.defineProperty(transcript, "scrollHeight", {
      configurable: true,
      get: () => mockScrollHeight,
    });
    Object.defineProperty(transcript, "clientHeight", {
      configurable: true,
      get: () => mockClientHeight,
    });
    Object.defineProperty(transcript, "scrollTop", {
      configurable: true,
      get: () => currentScrollTop,
      set: (value: number) => {
        currentScrollTop = Math.min(value, mockScrollHeight);
      },
    });

    const input = screen.getByTestId("chat-input");
    fireEvent.change(input, { target: { value: "Explain smooth scroll" } });
    fireEvent.keyDown(input, { key: "Enter" });

    await waitFor(() => {
      expect(screen.getByTestId("streaming-assistant-bubble")).toBeInTheDocument();
    });

    // Simulate layout height jumping when the finalized bubble + metadata footer mounts
    // alongside a browser scroll event before the settle scroll runs.
    mockScrollHeight = 1_850;
    fireEvent.scroll(transcript);

    finishTurn?.();

    await waitFor(() => {
      expect(screen.getByTestId("chat-send-btn")).toBeInTheDocument();
      expect(transcript.scrollTop).toBe(1_850);
    });
  });

  it("cancels auto-scroll immediately when the user scrolls up during smooth streaming", async () => {
    let pushMore: (() => void) | undefined;
    let finishTurn: (() => void) | undefined;
    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "grok-build",
          binaryFound: true,
          binaryPath: "/usr/local/bin/grok",
          authenticated: true,
          accounts: [
            {
              id: "default",
              runtimeId: "grok-build",
              label: "Personal",
              email: null,
              planType: "pro",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
          ],
        },
      ],
      sendChatResponder: async (_input, onEvent) => {
        onEvent({
          type: "text-delta",
          text: "First chunk of a long response that streams across many animation frames.",
        });
        await new Promise<void>((resolve) => {
          pushMore = resolve;
        });
        onEvent({
          type: "text-delta",
          text: "\n\nSecond chunk arriving while the user is reading earlier messages.",
        });
        await new Promise<void>((resolve) => {
          finishTurn = resolve;
        });
        const usage = {
          inputTokens: 40,
          outputTokens: 60,
          cacheReadTokens: 0,
          cacheWriteTokens: 0,
        };
        const cost = { amountUsd: 0, status: "included" as const, source: "subscription" };
        onEvent({ type: "done", reason: "no-tool-call", totalUsage: usage, totalCost: cost });
        return {
          assistantText:
            "First chunk of a long response that streams across many animation frames.\n\nSecond chunk arriving while the user is reading earlier messages.",
        };
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
    });

    const transcript = screen.getByTestId("chat-transcript");
    let mockScrollHeight = 1_400;
    const mockClientHeight = 500;
    let currentScrollTop = 900;
    Object.defineProperty(transcript, "scrollHeight", {
      configurable: true,
      get: () => mockScrollHeight,
    });
    Object.defineProperty(transcript, "clientHeight", {
      configurable: true,
      get: () => mockClientHeight,
    });
    Object.defineProperty(transcript, "scrollTop", {
      configurable: true,
      get: () => currentScrollTop,
      set: (value: number) => {
        currentScrollTop = Math.min(value, mockScrollHeight);
      },
    });

    const input = screen.getByTestId("chat-input");
    fireEvent.change(input, { target: { value: "Write a long reply" } });
    fireEvent.keyDown(input, { key: "Enter" });

    await waitFor(() => {
      expect(screen.getByTestId("streaming-assistant-bubble")).toBeInTheDocument();
    });

    // User scrolls up with mouse wheel (even a small 15px nudge) during live streaming.
    fireEvent.wheel(transcript, { deltaY: -20 });
    currentScrollTop = 885;
    fireEvent.scroll(transcript);

    // More tokens stream in and grow the transcript height.
    mockScrollHeight = 2_100;
    pushMore?.();
    await new Promise((resolve) => setTimeout(resolve, 40));

    expect(transcript.scrollTop).toBe(885);

    // Turn finishes: must keep user's reading position instead of yanking back down.
    finishTurn?.();
    await waitFor(() => {
      expect(screen.getByTestId("chat-send-btn")).toBeInTheDocument();
    });
    await new Promise((resolve) => setTimeout(resolve, 40));

    expect(transcript.scrollTop).toBe(885);
  });
});

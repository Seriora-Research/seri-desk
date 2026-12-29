import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  __getActiveRelativeClockCountForTests,
  formatRelativeAgo,
  useRelativeTimeNow,
} from "../../../lib/relativeTime";
import { splitMarkdownBlocks } from "../MarkdownContent";
import { StreamingAssistantBubble } from "../MessageBubble";

function ClockConsumer({ ts }: { ts: number }) {
  const now = useRelativeTimeNow(30_000);
  return <span>{formatRelativeAgo(ts, now)}</span>;
}

describe("streaming UI performance optimizations", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("shares a single timer across many relative time consumers and cleans up on unmount", () => {
    vi.useFakeTimers();
    const base = Date.now();
    const ids = Array.from({ length: 25 }, (_, i) => `clock-${i}`);
    const { unmount } = render(
      <div>
        {ids.map((id) => (
          <ClockConsumer key={id} ts={base - 60_000} />
        ))}
      </div>,
    );

    expect(__getActiveRelativeClockCountForTests()).toBe(1);

    act(() => {
      vi.advanceTimersByTime(60_000);
    });

    expect(screen.getAllByText("2m ago")).toHaveLength(25);

    unmount();
    expect(__getActiveRelativeClockCountForTests()).toBe(0);
  });

  it("splits markdown blocks without breaking fenced code blocks or reference links", () => {
    const md = [
      "First paragraph.",
      "",
      "```ts",
      "const a = 1;",
      "",
      "const b = 2;",
      "```",
      "",
      "Final paragraph.",
    ].join("\n");

    const blocks = splitMarkdownBlocks(md);
    expect(blocks).toHaveLength(3);
    expect(blocks[0]).toBe("First paragraph.");
    expect(blocks[1]).toContain("const a = 1;\n\nconst b = 2;");
    expect(blocks[2]).toBe("Final paragraph.");

    const refMd = "See [docs][1].\n\n[1]: https://example.com";
    expect(splitMarkdownBlocks(refMd)).toEqual([refMd]);
  });

  it("ticks live work duration in StreamingAssistantBubble without crashing or breaking markdown", () => {
    vi.useFakeTimers();
    const startedAtMs = Date.now();
    render(
      <StreamingAssistantBubble
        stream={{
          turnActive: true,
          startedAtMs,
          text: "Paragraph one.\n\nParagraph two.",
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
        }}
        toolEvents={[
          {
            callId: "c1",
            name: "read_file",
            argumentsJson: '{"path":"Cargo.toml"}',
            status: "running",
            outputPreview: null,
            outputContent: null,
            diff: null,
            denialKind: null,
            denialReason: null,
          },
        ]}
      />,
    );

    expect(screen.getByText("Paragraph one.")).toBeTruthy();
    expect(screen.getByText("Paragraph two.")).toBeTruthy();

    act(() => {
      vi.advanceTimersByTime(3_000);
    });

    expect(screen.getByText(/Working for 3s/)).toBeTruthy();
  });
});

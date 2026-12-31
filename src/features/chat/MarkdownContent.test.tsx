import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import {
  __clearTokenizeLineCacheForTests,
  __getTokenizeLineCacheSizeForTests,
  MarkdownContent,
  tokenizeLine,
} from "./MarkdownContent";

describe("MarkdownContent code tokenization & streaming fences", () => {
  beforeEach(() => {
    __clearTokenizeLineCacheForTests();
  });

  it("merges consecutive plain tokens and preserves syntax token kinds", () => {
    const plainOnly = tokenizeLine("foo.bar(baz, qux);", "ts");
    expect(plainOnly).toEqual([{ kind: "plain", text: "foo.bar(baz, qux);", offset: 0 }]);

    const mixed = tokenizeLine('const total = foo.bar(42, "ok"); // done', "ts");
    expect(mixed).toEqual([
      { kind: "keyword", text: "const", offset: 0 },
      { kind: "plain", text: " total = foo.bar(", offset: 5 },
      { kind: "number", text: "42", offset: 22 },
      { kind: "plain", text: ", ", offset: 24 },
      { kind: "string", text: '"ok"', offset: 26 },
      { kind: "plain", text: "); ", offset: 30 },
      { kind: "comment", text: "// done", offset: 33 },
    ]);
  });

  it("caches tokenizeLine results in a bounded 2,000-entry LRU cache", () => {
    const first = tokenizeLine("const a = 1;", "ts");
    const second = tokenizeLine("const a = 1;", "TS");
    expect(second).toBe(first);
    expect(__getTokenizeLineCacheSizeForTests()).toBe(1);

    const pinned = tokenizeLine("const keepMe = 0;", "ts");
    const evictable = tokenizeLine("const evictMe = 0;", "ts");

    // Refresh pinned so evictMe becomes older than keepMe.
    expect(tokenizeLine("const keepMe = 0;", "ts")).toBe(pinned);

    for (let i = 0; i < 2_000; i += 1) {
      tokenizeLine(`const line_${i} = ${i};`, "ts");
    }

    expect(__getTokenizeLineCacheSizeForTests()).toBe(2_000);
    // evictMe was evicted so recomputing produces a fresh array reference.
    const recomputed = tokenizeLine("const evictMe = 0;", "ts");
    expect(recomputed).not.toBe(evictable);
    expect(recomputed).toEqual(evictable);
  });

  it("renders open streaming code fences with frozen highlighted lines and an unhighlighted trailing line", () => {
    const { container, rerender } = render(
      <MarkdownContent content={"```ts\nconst a = 1;\nconst b = 2"} />,
    );

    expect(screen.getByText("ts")).toBeInTheDocument();
    const tail = screen.getByTestId("streaming-code-tail");
    expect(tail).toHaveTextContent("const b = 2");
    expect(tail.querySelectorAll("span")).toHaveLength(0);

    // Completed first line is syntax-highlighted and renders plain text without extra spans.
    const codeEl = container.querySelector("pre > code");
    expect(codeEl).not.toBeNull();
    const firstLine = codeEl?.children[0] as HTMLElement;
    expect(firstLine).toHaveTextContent("const a = 1;");
    const firstLineSpans = firstLine.querySelectorAll("span");
    expect(firstLineSpans).toHaveLength(2);
    expect(firstLineSpans[0]).toHaveTextContent("const");
    expect(firstLineSpans[1]).toHaveTextContent("1");

    // Once a newline arrives, the second line becomes completed and highlighted.
    rerender(<MarkdownContent content={"```ts\nconst a = 1;\nconst b = 2\n"} />);
    expect(screen.queryByTestId("streaming-code-tail")).not.toBeInTheDocument();
    const linesAfterNewline = container.querySelectorAll("pre > code > span");
    expect(linesAfterNewline).toHaveLength(2);
    expect(linesAfterNewline[1]?.querySelectorAll("span")).toHaveLength(2);

    // Closing the fence produces identical completed code rendering.
    rerender(<MarkdownContent content={"```ts\nconst a = 1;\nconst b = 2\n```"} />);
    expect(screen.queryByTestId("streaming-code-tail")).not.toBeInTheDocument();
    const closedLines = container.querySelectorAll("pre > code > span");
    expect(closedLines).toHaveLength(2);
    expect(closedLines[0]).toHaveTextContent("const a = 1;");
    expect(closedLines[1]).toHaveTextContent("const b = 2");
  });

  it("does not treat single-line inline triple-backtick code as an open code fence", () => {
    const { container } = render(<MarkdownContent content={"```inline```"} />);
    expect(screen.queryByTestId("streaming-code-tail")).not.toBeInTheDocument();
    expect(container.querySelector("pre")).toBeNull();
    expect(screen.getByText("inline")).toBeInTheDocument();
  });

  it("renders standalone external links as soft link cards and keeps mid-sentence links inline", () => {
    render(
      <MarkdownContent
        content={[
          "Sí. Abrí directamente tu base en Upstash:",
          "",
          "[Ver `app-redis` en Upstash Console](https://console.upstash.com/redis/db-123)",
          "",
          "También podés revisar [la documentación](https://upstash.com/docs) en cualquier momento.",
        ].join("\n")}
      />,
    );

    const card = screen.getByTestId("chat-external-link-card");
    expect(card).toHaveAttribute("href", "https://console.upstash.com/redis/db-123");
    expect(card).toHaveTextContent("Ver app-redis en Upstash Console");
    expect(card).toHaveTextContent("console.upstash.com");
    // Must not nest an ugly dark code box inside the standalone link card
    expect(card.querySelector("code")).toBeNull();

    const inlineLink = screen.getByTestId("chat-inline-link");
    expect(inlineLink).toHaveAttribute("href", "https://upstash.com/docs");
    expect(inlineLink).toHaveTextContent("la documentación");
  });
});

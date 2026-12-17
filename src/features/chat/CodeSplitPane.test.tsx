import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { parseFileUriLink, parseInlineFileReference } from "../../lib/fileLinks";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { CodeSplitPane } from "./CodeSplitPane";
import { MarkdownContent } from "./MarkdownContent";

describe("File link parsing, clickable chat file chips, and CodeSplitPane", () => {
  it("parses file:// URIs and inline workspace paths while ignoring web domains and flags", () => {
    const win = parseFileUriLink(
      "file:///c:/Users/Lionel%20Arce/Projects/seri-desk/src/prompt.rs#L207-L234",
    );
    expect(win).toEqual({
      path: "c:/Users/Lionel Arce/Projects/seri-desk/src/prompt.rs",
      fileName: "prompt.rs",
      startLine: 207,
      endLine: 234,
      language: "rust",
    });

    const unix = parseFileUriLink("file:///workspace/src/App.tsx#L42");
    expect(unix).toEqual({
      path: "/workspace/src/App.tsx",
      fileName: "App.tsx",
      startLine: 42,
      endLine: undefined,
      language: "tsx",
    });

    const inlineRel = parseInlineFileReference("src-tauri/crates/seri-core/src/prompt.rs:12-18");
    expect(inlineRel).toEqual({
      path: "src-tauri/crates/seri-core/src/prompt.rs",
      fileName: "prompt.rs",
      startLine: 12,
      endLine: 18,
      language: "rust",
    });

    const inlineBareWithLine = parseInlineFileReference("prompt.rs:42");
    expect(inlineBareWithLine?.fileName).toBe("prompt.rs");
    expect(inlineBareWithLine?.startLine).toBe(42);

    // Must not falsely link domains, URLs, flags, or bare identifiers without line/path
    expect(parseInlineFileReference("seriora.ai")).toBeNull();
    expect(parseInlineFileReference("https://seriora.ai/docs")).toBeNull();
    expect(parseInlineFileReference("--flag=value")).toBeNull();
    expect(parseInlineFileReference("prompt.rs")).toBeNull();
  });

  it("opens CodeSplitPane from Markdown file:// links and inline path:line chips with line highlights and tabs", async () => {
    const scrollIntoView = vi.fn();
    Element.prototype.scrollIntoView = scrollIntoView;

    const baseClient = createPreviewClient({
      workspaceFiles: {
        "src/prompt.rs": "fn one() {}\nfn two() {\n    let x = 2;\n}\n",
        "src/App.tsx": "export function App() {\n  return <div />;\n}\n",
      },
    });
    const store = createAppStore(baseClient);
    await store.getState().bootstrap();

    render(
      <AppStoreContext.Provider value={store}>
        <MarkdownContent
          content={"Revisá [prompt.rs](file:///src/prompt.rs#L2-L3) y también `src/App.tsx:2`."}
        />
        <CodeSplitPane />
      </AppStoreContext.Provider>,
    );

    const chips = screen.getAllByTestId("chat-file-link");
    expect(chips).toHaveLength(2);
    const [firstChip, secondChip] = chips;
    if (!firstChip || !secondChip) throw new Error("expected two file chips");
    expect(firstChip).toHaveTextContent("prompt.rs");
    expect(firstChip).toHaveTextContent(":2-3");
    expect(secondChip).toHaveTextContent("App.tsx");
    expect(secondChip).toHaveTextContent(":2");

    // Click first chip -> opens CodeSplitPane, renders lines, highlights lines 2..3
    fireEvent.click(firstChip);

    await waitFor(() => {
      expect(screen.getByTestId("code-split-pane")).toBeInTheDocument();
      expect(screen.getByTestId("code-tab-prompt.rs")).toHaveAttribute("aria-selected", "true");
      expect(screen.getByText("let")).toBeInTheDocument();
    });

    const content = screen.getByTestId("code-split-content");
    expect(content.querySelector('[data-code-line="1"]')).not.toHaveAttribute("data-highlighted");
    expect(content.querySelector('[data-code-line="2"]')).toHaveAttribute(
      "data-highlighted",
      "true",
    );
    expect(content.querySelector('[data-code-line="3"]')).toHaveAttribute(
      "data-highlighted",
      "true",
    );
    expect(content.querySelector('[data-code-line="4"]')).not.toHaveAttribute("data-highlighted");

    // Click second chip -> opens second tab while preserving first tab
    fireEvent.click(secondChip);
    await waitFor(() => {
      expect(screen.getByTestId("code-tab-App.tsx")).toHaveAttribute("aria-selected", "true");
      expect(screen.getByTestId("code-tab-prompt.rs")).toHaveAttribute("aria-selected", "false");
    });

    // Close second tab -> falls back cleanly to first tab
    fireEvent.click(screen.getByTestId("code-tab-close-App.tsx"));
    await waitFor(() => {
      expect(screen.getByTestId("code-tab-prompt.rs")).toHaveAttribute("aria-selected", "true");
    });

    // Close entire code split pane
    fireEvent.click(screen.getByTestId("code-split-close-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("code-split-pane")).not.toBeInTheDocument();
    });
  });

  it("coordinates mutually exclusively with browserSplitOpen and splitSessionId", async () => {
    const baseClient = createPreviewClient();
    const store = createAppStore(baseClient);
    await store.getState().bootstrap();
    const s1 = await store.getState().createSession("Main");
    const s2 = await store.getState().createSession("Secondary");
    if (!s1 || !s2) throw new Error("expected sessions");
    await store.getState().selectSession(s1.id);

    await store.getState().setSplitSessionId(s2.id);
    expect(store.getState().splitSessionId).toBe(s2.id);

    store.getState().openCodeFile("src/prompt.rs", 10, 20);
    expect(store.getState().activeCodeFilePath).toBe("src/prompt.rs");
    expect(store.getState().splitSessionId).toBeNull();
    expect(store.getState().browserSplitOpen).toBe(false);

    store.getState().handleBrowserStateChanged({
      sessionId: s1.id,
      active: true,
      currentUrl: "https://seriora.ai",
    });
    expect(store.getState().browserSplitOpen).toBe(true);
    expect(store.getState().activeCodeFilePath).toBeNull();
  });
});

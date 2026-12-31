import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatMessageView_Serialize } from "../../bindings/tauri";
import { parseFileUriLink, parseInlineFileReference } from "../../lib/fileLinks";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { CodeSplitPane } from "./CodeSplitPane";
import { __clearLocalImagePreviewCacheForTests, MarkdownContent } from "./MarkdownContent";
import { MessageBubble } from "./MessageBubble";
import { buildMergedTranscriptItems } from "./transcriptItems";

describe("File link parsing, clickable chat file chips, and CodeSplitPane", () => {
  beforeEach(() => {
    __clearLocalImagePreviewCacheForTests();
  });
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

  it("renders a soft inline image card with preview and 1-click Save, plus full image rendering in CodeSplitPane", async () => {
    const onSaveLocalFileAs = vi.fn().mockResolvedValue("C:/Users/Test/Downloads/blur.png");
    const pngDataUrl =
      "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    const imagePath = "C:/Users/Test/Pictures/Screenshots/datos sensibles blur.png";

    const baseClient = createPreviewClient({
      onSaveLocalFileAs,
      workspaceFiles: {
        [imagePath]: {
          path: imagePath,
          relativePath: imagePath,
          rootName: null,
          fileName: "datos sensibles blur.png",
          language: "image",
          content: "",
          lineCount: 0,
          sizeBytes: 12_400,
          truncated: false,
          isBinary: true,
          imageMime: "image/png",
          imageDataUrl: pngDataUrl,
        },
      },
    });
    const store = createAppStore(baseClient);
    await store.getState().bootstrap();

    render(
      <AppStoreContext.Provider value={store}>
        <MarkdownContent
          content={
            "Listo.\n\n[Descargar imagen con datos sensibles ocultos](file:///C:/Users/Test/Pictures/Screenshots/datos%20sensibles%20blur.png)"
          }
        />
        <CodeSplitPane />
      </AppStoreContext.Provider>,
    );

    const card = await screen.findByTestId("chat-image-file-card");
    expect(card).toHaveTextContent("Descargar imagen con datos sensibles ocultos");
    expect(screen.queryByTestId("chat-file-link")).not.toBeInTheDocument();

    // Thumbnail loads asynchronously from readWorkspaceFilePreview
    await waitFor(() => {
      const thumb = card.querySelector("img");
      expect(thumb).not.toBeNull();
      expect(thumb?.getAttribute("src")).toBe(pngDataUrl);
      expect(card).toHaveTextContent("PNG · 12 KB");
    });

    // Clicking Save triggers native saveLocalFileAs without opening a broken code pane
    fireEvent.click(screen.getByTestId("chat-image-download-btn"));
    await waitFor(() => {
      expect(onSaveLocalFileAs).toHaveBeenCalledWith(
        store.getState().activeProjectId,
        imagePath,
        "datos sensibles blur.png",
      );
      expect(screen.getByTestId("chat-image-download-btn")).toHaveTextContent("Saved");
    });

    // Clicking the card opens enlarged ArtifactPreviewModal with Download button
    fireEvent.click(screen.getByTestId("chat-image-file-preview-btn"));
    expect(await screen.findByTestId("artifact-preview-modal")).toBeInTheDocument();
    expect(screen.getByTestId("artifact-preview-download")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("artifact-preview-close"));

    // Opening in side panel renders the real image viewer instead of "Binary file"
    store.getState().openCodeFile(imagePath);
    const splitImage = await screen.findByTestId("code-split-image-preview");
    expect(splitImage.querySelector("img")?.getAttribute("src")).toBe(pngDataUrl);
    expect(screen.getByTestId("code-split-download-btn")).toBeInTheDocument();
  });

  it("places user image thumbnails above the user text bubble and prevents tool text from leaking into assistant replies", async () => {
    const baseClient = createPreviewClient();
    const store = createAppStore(baseClient);
    await store.getState().bootstrap();

    const userMsg: ChatMessageView_Serialize = {
      seq: 1,
      role: "user",
      createdAtMs: 1_700_000_000_000,
      parts: [
        { type: "text", text: "blurreame la data sensible de este correo" },
        {
          type: "artifactImage",
          sha256: "a".repeat(64),
          mime: "image/png",
          bytes: 2048,
          url: "seri-artifact://sess/aaaa",
        },
      ],
    };

    render(
      <AppStoreContext.Provider value={store}>
        <MessageBubble message={userMsg} onFork={vi.fn()} onForkAndRerun={vi.fn()} />
      </AppStoreContext.Provider>,
    );

    const wrapper = screen.getByTestId("message-user-1");
    const strip = screen.getByTestId("user-image-attachments-strip");
    const textEl = screen.getByText("blurreame la data sensible de este correo");
    // Strip must be rendered outside and before the text bubble (AGY layout)
    expect(wrapper.contains(strip)).toBe(true);
    expect(strip.compareDocumentPosition(textEl) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(textEl.parentElement?.contains(strip)).toBe(false);

    // Defense in depth: tool messages carrying legacy `[Image: image/png]` text must never merge into assistant prose
    const transcriptMessages: ChatMessageView_Serialize[] = [
      {
        seq: 2,
        role: "assistant",
        createdAtMs: 1_700_000_001_000,
        parts: [{ type: "toolCall", id: "c1", name: "read_file", argumentsJson: "{}" }],
      },
      {
        seq: 3,
        role: "tool",
        createdAtMs: 1_700_000_002_000,
        parts: [
          {
            type: "toolResult",
            toolCallId: "c1",
            content: "ok",
            isError: false,
            diff: null,
            mcpApp: null,
          },
          { type: "text", text: "[Image: image/png]" },
        ],
      },
      {
        seq: 4,
        role: "assistant",
        createdAtMs: 1_700_000_003_000,
        parts: [{ type: "text", text: "Listo, imagen editada." }],
      },
    ];
    const { transcriptItems } = buildMergedTranscriptItems(transcriptMessages, {});
    expect(transcriptItems).toHaveLength(1);
    const turn = transcriptItems[0];
    expect(turn?.kind).toBe("assistant-turn");
    if (turn?.kind === "assistant-turn") {
      expect(turn.mergedText).toBe("Listo, imagen editada.");
      expect(turn.mergedText).not.toContain("[Image:");
    }
  });
});

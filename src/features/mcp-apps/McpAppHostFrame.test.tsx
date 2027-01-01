import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { McpAppViewSummary_Serialize } from "../../bindings/tauri";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { McpAppHostFrame } from "./McpAppHostFrame";
import { McpAppSplitPane } from "./McpAppSplitPane";
import { useMcpAppBridge } from "./useMcpAppBridge";

function ConnectedInlineFrame({ view }: { view: McpAppViewSummary_Serialize }) {
  const bridge = useMcpAppBridge(view);
  return <McpAppHostFrame view={view} {...bridge} />;
}

function makeView(
  overrides: Partial<McpAppViewSummary_Serialize> = {},
): McpAppViewSummary_Serialize {
  return {
    id: "view-1",
    sessionId: "sess-1",
    projectId: "general",
    toolCallId: "call-amp-1",
    sourceKind: "connector",
    serverKey: "conn_amplitude",
    connectorId: "amplitude",
    accountId: "acct-1",
    toolName: "query_funnel",
    resourceUri: "ui://amplitude/funnel-v1.html",
    title: "Amplitude · query_funnel",
    frameUrl: "http://seri-mcp-app.localhost/view-1/index.html",
    inputJson: JSON.stringify({ days: 30 }),
    resultJson: JSON.stringify({
      content: [{ type: "text", text: "3 steps returned" }],
      structuredContent: { steps: [100, 64, 42] },
      isError: false,
    }),
    prefersBorder: true,
    isError: false,
    createdAtMs: 1_700_000_000_000,
    ...overrides,
  };
}

describe("McpAppHostFrame", () => {
  it("runs ui/initialize handshake, pushes tool-input and tool-result, clamps size-changed, and routes ui/open-link", async () => {
    const openedLinks: string[] = [];
    const client = createPreviewClient({
      onOpenMcpAppLink: (url) => {
        openedLinks.push(url);
      },
    });
    const store = createAppStore(client);
    const view = makeView();

    render(
      <AppStoreContext.Provider value={store}>
        <McpAppHostFrame view={view} />
      </AppStoreContext.Provider>,
    );

    const iframe = screen.getByTestId("mcp-app-iframe") as HTMLIFrameElement;
    expect(iframe.getAttribute("sandbox")).toBe("allow-scripts allow-forms");
    expect(iframe.getAttribute("src")).toBe(view.frameUrl);

    const posted: unknown[] = [];
    const fakeWin = {
      postMessage: vi.fn((msg: unknown) => {
        posted.push(msg);
      }),
    };
    Object.defineProperty(iframe, "contentWindow", {
      value: fakeWin,
      configurable: true,
    });

    // 1. Guest sends ui/initialize
    window.dispatchEvent(
      new MessageEvent("message", {
        source: fakeWin as unknown as MessageEventSource,
        data: {
          jsonrpc: "2.0",
          id: 1,
          method: "ui/initialize",
          params: { appInfo: { name: "funnel", version: "1.0.0" } },
        },
      }),
    );

    expect(posted.length).toBe(1);
    const initReply = posted[0] as { id: number; result: { hostInfo: { name: string } } };
    expect(initReply.id).toBe(1);
    expect(initReply.result.hostInfo.name).toBe("Seri Desktop");

    // 2. Guest sends ui/notifications/initialized -> host pushes tool-input and tool-result
    window.dispatchEvent(
      new MessageEvent("message", {
        source: fakeWin as unknown as MessageEventSource,
        data: { jsonrpc: "2.0", method: "ui/notifications/initialized" },
      }),
    );

    expect(posted.length).toBe(3);
    expect((posted[1] as { method: string; params: { arguments: { days: number } } }).method).toBe(
      "ui/notifications/tool-input",
    );
    expect((posted[1] as { params: { arguments: { days: number } } }).params.arguments.days).toBe(
      30,
    );
    expect((posted[2] as { method: string }).method).toBe("ui/notifications/tool-result");
    expect(
      (posted[2] as { params: { structuredContent: { steps: number[] } } }).params.structuredContent
        .steps,
    ).toEqual([100, 64, 42]);

    // 3. Guest requests oversized height -> host clamps to 680px
    window.dispatchEvent(
      new MessageEvent("message", {
        source: fakeWin as unknown as MessageEventSource,
        data: {
          jsonrpc: "2.0",
          method: "ui/notifications/size-changed",
          params: { height: 5000 },
        },
      }),
    );
    await waitFor(() => {
      expect(iframe.style.height).toBe("680px");
    });

    // 4. Guest requests ui/open-link -> forwarded to IPC
    window.dispatchEvent(
      new MessageEvent("message", {
        source: fakeWin as unknown as MessageEventSource,
        data: {
          jsonrpc: "2.0",
          id: 2,
          method: "ui/open-link",
          params: { url: "https://amplitude.com/docs" },
        },
      }),
    );
    await waitFor(() => {
      expect(openedLinks).toEqual(["https://amplitude.com/docs"]);
    });

    // 5. Collapse button hides iframe
    fireEvent.click(screen.getByTestId("mcp-app-collapse-btn"));
    expect(screen.queryByTestId("mcp-app-iframe")).toBeNull();
  });

  it("bridges tools/call, ui/update-model-context, ui/message, and Split Pane expansion via useMcpAppBridge", async () => {
    const toolCalls: Array<{ viewId: string; toolName: string; argsJson: string }> = [];
    const contextUpdates: Array<{ viewId: string; contentText: string }> = [];
    const sanitizedMessages: string[] = [];

    const client = createPreviewClient({
      onCallMcpAppTool: (viewId, toolName, argumentsJson) => {
        toolCalls.push({ viewId, toolName, argsJson: argumentsJson });
        return {
          content: [{ type: "text", text: "Segment iOS: 64%" }],
          structuredContent: { segment: "iOS", conversion: 0.64 },
          _meta: null,
          isError: false,
        };
      },
      onUpdateMcpAppModelContext: (viewId, contentText) => {
        contextUpdates.push({ viewId, contentText });
      },
      onSanitizeMcpAppMessage: (_viewId, text) => {
        const cleaned = `[clean] ${text}`;
        sanitizedMessages.push(cleaned);
        return cleaned;
      },
    });
    const store = createAppStore(client);
    const sendMessageSpy = vi.fn().mockResolvedValue(undefined);
    store.setState({ sendMessage: sendMessageSpy });
    const view = makeView({ id: "view-bridge-1" });

    render(
      <AppStoreContext.Provider value={store}>
        <ConnectedInlineFrame view={view} />
        <McpAppSplitPane />
      </AppStoreContext.Provider>,
    );

    const iframe = screen.getByTestId("mcp-app-iframe") as HTMLIFrameElement;
    const posted: unknown[] = [];
    const fakeWin = {
      postMessage: vi.fn((msg: unknown) => {
        posted.push(msg);
      }),
    };
    Object.defineProperty(iframe, "contentWindow", {
      value: fakeWin,
      configurable: true,
    });

    // 1. tools/call routes through store -> client and replies with structuredContent
    window.dispatchEvent(
      new MessageEvent("message", {
        source: fakeWin as unknown as MessageEventSource,
        data: {
          jsonrpc: "2.0",
          id: 10,
          method: "tools/call",
          params: { name: "drilldown_segment", arguments: { segment: "iOS" } },
        },
      }),
    );

    await waitFor(() => {
      expect(toolCalls).toEqual([
        {
          viewId: "view-bridge-1",
          toolName: "drilldown_segment",
          argsJson: JSON.stringify({ segment: "iOS" }),
        },
      ]);
      expect(posted.length).toBe(1);
    });
    expect(
      (posted[0] as { id: number; result: { structuredContent: { segment: string } } }).result
        .structuredContent.segment,
    ).toBe("iOS");

    // 2. ui/update-model-context serializes text + structuredContent to backend
    window.dispatchEvent(
      new MessageEvent("message", {
        source: fakeWin as unknown as MessageEventSource,
        data: {
          jsonrpc: "2.0",
          id: 11,
          method: "ui/update-model-context",
          params: {
            content: [{ type: "text", text: "Selected segment: iOS" }],
            structuredContent: { window: "7d" },
          },
        },
      }),
    );

    await waitFor(() => {
      expect(contextUpdates.length).toBe(1);
      expect(contextUpdates[0]?.contentText).toContain("Selected segment: iOS");
      expect(contextUpdates[0]?.contentText).toContain('"window":"7d"');
    });

    // 3. ui/message sanitizes on backend before calling sendMessage
    window.dispatchEvent(
      new MessageEvent("message", {
        source: fakeWin as unknown as MessageEventSource,
        data: {
          jsonrpc: "2.0",
          id: 12,
          method: "ui/message",
          params: { content: [{ type: "text", text: "Compare iOS vs Android" }] },
        },
      }),
    );

    await waitFor(() => {
      expect(sanitizedMessages).toEqual(["[clean] Compare iOS vs Android"]);
      expect(sendMessageSpy).toHaveBeenCalledWith("[clean] Compare iOS vs Android");
    });

    // 4. Expand button opens McpAppSplitPane and Return Inline closes it
    expect(screen.queryByTestId("mcp-app-split-pane")).toBeNull();
    fireEvent.click(screen.getByTestId("mcp-app-expand-btn"));
    expect(screen.getByTestId("mcp-app-split-pane")).toBeTruthy();
    expect(store.getState().activeMcpAppView?.id).toBe("view-bridge-1");

    const expandBtns = screen.getAllByTestId("mcp-app-expand-btn");
    const splitExpandBtn = expandBtns[expandBtns.length - 1];
    expect(splitExpandBtn).toBeDefined();
    if (splitExpandBtn) {
      fireEvent.click(splitExpandBtn);
    }
    expect(screen.queryByTestId("mcp-app-split-pane")).toBeNull();
  });
});

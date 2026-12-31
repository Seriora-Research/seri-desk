import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { McpAppViewSummary_Serialize } from "../../bindings/tauri";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { McpAppHostFrame } from "./McpAppHostFrame";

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
});

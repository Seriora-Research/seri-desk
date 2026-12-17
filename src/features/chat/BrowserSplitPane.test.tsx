import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { BrowserSplitPane } from "./BrowserSplitPane";
import {
  clampSplitPaneWidth,
  computeMaxSplitPaneWidth,
  MIN_CHAT_COLUMN_WIDTH_PX,
} from "./splitPaneBounds";

describe("BrowserSplitPane & browser split store coordination", () => {
  function setupStoreWithActiveSession() {
    const baseClient = createPreviewClient();
    const startBrowserScreencast = vi.fn(baseClient.startBrowserScreencast.bind(baseClient));
    const stopBrowserScreencast = vi.fn(baseClient.stopBrowserScreencast.bind(baseClient));
    const browserNavigateUrl = vi.fn(baseClient.browserNavigateUrl.bind(baseClient));
    const browserNavigateHistory = vi.fn(baseClient.browserNavigateHistory.bind(baseClient));
    const browserDispatchInput = vi.fn(baseClient.browserDispatchInput.bind(baseClient));
    const browserResizeViewport = vi.fn(baseClient.browserResizeViewport.bind(baseClient));
    const closeSessionBrowser = vi.fn(baseClient.closeSessionBrowser.bind(baseClient));

    const store = createAppStore({
      ...baseClient,
      startBrowserScreencast,
      stopBrowserScreencast,
      browserNavigateUrl,
      browserNavigateHistory,
      browserDispatchInput,
      browserResizeViewport,
      closeSessionBrowser,
    });

    return {
      store,
      spies: {
        startBrowserScreencast,
        stopBrowserScreencast,
        browserNavigateUrl,
        browserNavigateHistory,
        browserDispatchInput,
        browserResizeViewport,
        closeSessionBrowser,
      },
    };
  }

  it("auto-opens on active browser event, respects manual hide, and coordinates with split chat", async () => {
    const { store } = setupStoreWithActiveSession();
    await store.getState().bootstrap();
    const s1 = await store.getState().createSession("Browse task");
    const s2 = await store.getState().createSession("Second chat");
    if (!s1 || !s2) throw new Error("expected created sessions");
    await store.getState().selectSession(s1.id);

    await store.getState().setSplitSessionId(s2.id);
    expect(store.getState().splitSessionId).toBe(s2.id);
    expect(store.getState().browserSplitOpen).toBe(false);

    store.getState().handleBrowserStateChanged({
      sessionId: s1.id,
      active: true,
      currentUrl: "https://seriora.ai",
    });
    expect(store.getState().browserSplitOpen).toBe(true);
    expect(store.getState().splitSessionId).toBeNull();
    expect(store.getState().activeBrowserUrlBySession[s1.id]).toBe("https://seriora.ai");

    store.getState().closeBrowserSplit();
    expect(store.getState().browserSplitOpen).toBe(false);

    store.getState().handleBrowserStateChanged({
      sessionId: s1.id,
      active: true,
      currentUrl: "https://seriora.ai/docs",
    });
    expect(store.getState().browserSplitOpen).toBe(false);
    expect(store.getState().activeBrowserUrlBySession[s1.id]).toBe("https://seriora.ai/docs");

    store.getState().toggleBrowserSplit();
    expect(store.getState().browserSplitOpen).toBe(true);

    await store.getState().setSplitSessionId(s2.id);
    expect(store.getState().splitSessionId).toBe(s2.id);
    expect(store.getState().browserSplitOpen).toBe(false);
  });

  it("starts/stops screencast, toggles floating Control pill, coalesces wheel, and navigates", async () => {
    const { store, spies } = setupStoreWithActiveSession();
    await store.getState().bootstrap();
    const session = await store.getState().createSession("Live view");
    if (!session) throw new Error("expected created session");
    await store.getState().selectSession(session.id);

    store.getState().handleBrowserStateChanged({
      sessionId: session.id,
      active: true,
      currentUrl: "https://example.com",
    });

    const { unmount } = render(
      <AppStoreContext.Provider value={store}>
        <BrowserSplitPane sessionId={session.id} />
      </AppStoreContext.Provider>,
    );

    await waitFor(() => {
      expect(spies.startBrowserScreencast).toHaveBeenCalledWith(session.id, 1280, 800);
    });

    const canvas = screen.getByTestId("browser-screencast-canvas");
    vi.spyOn(canvas, "getBoundingClientRect").mockReturnValue({
      left: 0,
      top: 0,
      width: 640,
      height: 400,
      right: 640,
      bottom: 400,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    });

    // In Live (observe) mode, clicking canvas does NOT dispatch CDP mouse input
    fireEvent.pointerDown(canvas, { clientX: 320, clientY: 200, button: 0 });
    expect(spies.browserDispatchInput).not.toHaveBeenCalled();

    // Floating monochrome Control pill toggles interactive mode
    fireEvent.click(screen.getByTestId("browser-interactive-toggle"));
    expect(screen.getByTestId("browser-interactive-toggle")).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // Mouse down projects 320x200 on 640x400 rect -> 640x400 viewport coords
    fireEvent.pointerDown(canvas, { clientX: 320, clientY: 200, button: 0 });
    expect(spies.browserDispatchInput).toHaveBeenCalledWith(session.id, {
      kind: "mouseDown",
      x: 640,
      y: 400,
      button: "left",
      clickCount: 1,
    });

    // Rapid wheel deltas coalesce per rAF
    fireEvent.wheel(canvas, { clientX: 160, clientY: 100, deltaX: 0, deltaY: 60 });
    fireEvent.wheel(canvas, { clientX: 160, clientY: 100, deltaX: 0, deltaY: 80 });
    await waitFor(() => {
      expect(spies.browserDispatchInput).toHaveBeenCalledWith(session.id, {
        kind: "wheel",
        x: 320,
        y: 200,
        deltaX: 0,
        deltaY: 140,
      });
    });

    // Exit control mode via floating pill
    fireEvent.click(screen.getByTestId("browser-interactive-toggle"));
    expect(screen.getByTestId("browser-interactive-toggle")).toHaveAttribute(
      "aria-pressed",
      "false",
    );

    // Navigate via URL bar
    const urlInput = screen.getByTestId("browser-url-input");
    fireEvent.change(urlInput, { target: { value: "seriora.ai" } });
    const form = urlInput.closest("form");
    if (!form) throw new Error("expected URL form");
    fireEvent.submit(form);
    await waitFor(() => {
      expect(spies.browserNavigateUrl).toHaveBeenCalledWith(session.id, "https://seriora.ai");
    });

    // Reload history button
    fireEvent.click(screen.getByTestId("browser-nav-reload"));
    await waitFor(() => {
      expect(spies.browserNavigateHistory).toHaveBeenCalledWith(session.id, "reload");
    });

    act(() => {
      unmount();
    });
    expect(spies.stopBrowserScreencast).toHaveBeenCalledWith(session.id);
  });

  it("clamps split pane max width to preserve usable ChatView width alongside the sidebar", () => {
    // 1200px window with 240px open sidebar -> max split = 1200 - 240 - 380 = 580px
    expect(computeMaxSplitPaneWidth(360, 0.68, 1200, 240)).toBe(
      1200 - 240 - MIN_CHAT_COLUMN_WIDTH_PX,
    );
    expect(clampSplitPaneWidth(950, 360, 0.68, 1200, 240)).toBe(580);

    // Collapsing sidebar to 48px gives more room up to ratio cap (1200 - 48 - 380 = 772px)
    expect(computeMaxSplitPaneWidth(360, 0.68, 1200, 48)).toBe(772);
    expect(clampSplitPaneWidth(950, 360, 0.68, 1200, 48)).toBe(772);

    // Wide 1920px monitor honors the 68% ratio cap cleanly
    expect(computeMaxSplitPaneWidth(360, 0.68, 1920, 240)).toBe(1300);
  });

  it("forwards Ctrl+V clipboard paste and IME accented composition via insertText in Control mode", async () => {
    const { store, spies } = setupStoreWithActiveSession();
    await store.getState().bootstrap();
    const session = await store.getState().createSession("Paste Test");
    if (!session) throw new Error("expected created session");
    await store.getState().selectSession(session.id);
    store.getState().handleBrowserStateChanged({
      sessionId: session.id,
      active: true,
      currentUrl: "https://example.com/login",
    });

    const originalClipboard = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { readText: vi.fn(async () => "482910") },
    });

    try {
      const { unmount } = render(
        <AppStoreContext.Provider value={store}>
          <BrowserSplitPane sessionId={session.id} />
        </AppStoreContext.Provider>,
      );
      fireEvent.click(screen.getByTestId("browser-interactive-toggle"));

      const stage = screen.getByTestId("browser-viewport-stage");
      fireEvent.keyDown(stage, { key: "v", code: "KeyV", ctrlKey: true });
      await waitFor(() => {
        expect(spies.browserDispatchInput).toHaveBeenCalledWith(session.id, {
          kind: "insertText",
          text: "482910",
        });
      });

      fireEvent.compositionEnd(stage, { data: "ñ" });
      await waitFor(() => {
        expect(spies.browserDispatchInput).toHaveBeenCalledWith(session.id, {
          kind: "insertText",
          text: "ñ",
        });
      });

      act(() => {
        unmount();
      });
    } finally {
      if (originalClipboard) {
        Object.defineProperty(navigator, "clipboard", originalClipboard);
      } else {
        Reflect.deleteProperty(navigator, "clipboard");
      }
    }
  });

  it("auto-enters Control mode on BrowserHandoff and resolves via Done, continue", async () => {
    const baseClient = createPreviewClient();
    const resolveInterruptSpy = vi.fn(baseClient.resolveInterrupt.bind(baseClient));
    const store = createAppStore({
      ...baseClient,
      resolveInterrupt: resolveInterruptSpy,
    });
    await store.getState().bootstrap();
    const session = await store.getState().createSession("Booking Flow");
    if (!session) throw new Error("expected created session");
    await store.getState().selectSession(session.id);

    const { unmount } = render(
      <AppStoreContext.Provider value={store}>
        <BrowserSplitPane sessionId={session.id} />
      </AppStoreContext.Provider>,
    );

    act(() => {
      store.setState((prev) => ({
        pendingInterruptBySession: {
          ...prev.pendingInterruptBySession,
          [session.id]: {
            kind: "browser-handoff",
            interruptId: "int-handoff-1",
            reason: "login",
            title: "Sign in to PedidosYa",
            instructions: "Log into your account, then click Done, continue.",
            currentUrl: "https://www.pedidosya.com.ar/login",
          },
        },
      }));
    });

    const bar = await screen.findByTestId("browser-handoff-bar");
    expect(bar).toHaveTextContent("Sign in");
    expect(bar).toHaveTextContent("Sign in to PedidosYa");
    expect(screen.getByTestId("browser-viewport-stage")).toHaveAttribute("tabIndex", "0");

    fireEvent.click(screen.getByTestId("browser-handoff-continue-btn"));
    await waitFor(() => {
      expect(resolveInterruptSpy).toHaveBeenCalledWith(session.id, "int-handoff-1", {
        kind: "browser-handoff-decision",
        action: "continue",
        note: null,
      });
    });

    act(() => {
      store.setState((prev) => ({
        pendingInterruptBySession: {
          ...prev.pendingInterruptBySession,
          [session.id]: null,
        },
      }));
    });

    await waitFor(() => {
      expect(screen.queryByTestId("browser-handoff-bar")).not.toBeInTheDocument();
      expect(screen.getByTestId("browser-viewport-stage")).toHaveAttribute("tabIndex", "-1");
    });

    act(() => {
      unmount();
    });
  });
});

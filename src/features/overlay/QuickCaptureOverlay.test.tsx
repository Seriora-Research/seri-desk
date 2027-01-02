import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { QuickCaptureOverlay } from "./QuickCaptureOverlay";

describe("QuickCaptureOverlay", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("stays unmounted when closed and opens pull-on-invoke with environment picker", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    await store.getState().bootstrap();

    const { rerender } = render(
      <AppStoreContext.Provider value={store}>
        <QuickCaptureOverlay />
      </AppStoreContext.Provider>,
    );

    expect(screen.queryByTestId("quick-capture-overlay")).toBeNull();

    store.getState().setQuickOverlayOpen(true);
    rerender(
      <AppStoreContext.Provider value={store}>
        <QuickCaptureOverlay />
      </AppStoreContext.Provider>,
    );

    expect(await screen.findByTestId("quick-capture-overlay")).toBeTruthy();
    expect(screen.getByTestId("environment-switcher-btn")).toBeTruthy();

    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(store.getState().quickOverlayOpen).toBe(false);
    });
  });

  it("dispatches prompt cleanly and closes overlay", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    await store.getState().bootstrap();
    store.setState({ quickOverlayOpen: true });

    render(
      <AppStoreContext.Provider value={store}>
        <QuickCaptureOverlay />
      </AppStoreContext.Provider>,
    );

    const input = await screen.findByTestId("quick-capture-input");
    fireEvent.change(input, { target: { value: "Run tests on Mac Mini" } });
    fireEvent.click(screen.getByTestId("quick-capture-send-btn"));

    await waitFor(() => {
      expect(store.getState().quickOverlayOpen).toBe(false);
    });
  });
});

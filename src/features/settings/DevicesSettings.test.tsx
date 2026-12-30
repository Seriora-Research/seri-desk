import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { DevicesSettings } from "./DevicesSettings";

describe("DevicesSettings", () => {
  it("links a phone in one step, shows QR + confirmation code, and keeps Advanced collapsed by default", async () => {
    const store = createAppStore(createPreviewClient());
    render(
      <AppStoreContext.Provider value={store}>
        <DevicesSettings />
      </AppStoreContext.Provider>,
    );

    expect(await screen.findByTestId("no-paired-devices")).toBeInTheDocument();
    expect(screen.queryByTestId("devices-advanced-panel")).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId("link-phone-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("remote-pairing-qr-card")).toBeInTheDocument();
    });
    expect(screen.getByTestId("remote-pairing-code")).toHaveTextContent("SER-100");
    expect(screen.getByTestId("remote-pairing-qr-svg").innerHTML).toContain("<svg");

    fireEvent.click(screen.getByTestId("devices-advanced-toggle"));
    expect(screen.getByTestId("devices-advanced-panel")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("cancel-pairing-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("remote-pairing-qr-card")).not.toBeInTheDocument();
    });
  });

  it("approves a live pending device and lets the user disconnect it", async () => {
    const store = createAppStore(createPreviewClient());
    render(
      <AppStoreContext.Provider value={store}>
        <DevicesSettings />
      </AppStoreContext.Provider>,
    );

    expect(await screen.findByTestId("no-paired-devices")).toBeInTheDocument();

    act(() => {
      const current = store.getState().remoteHostStatus;
      store.getState().handleRemoteHostStatusChanged({
        ...(current ?? {
          config: {
            enabled: true,
            bindMode: "lan",
            port: 47892,
            hostName: "Workstation",
            publicBaseUrl: null,
          },
          running: true,
          boundAddr: "127.0.0.1:47892",
          connectUrls: ["http://127.0.0.1:47892"],
          activeConnections: 0,
          onlineDeviceIds: [],
          pairedDevices: [],
          pendingPairings: [],
          activePairing: null,
          lastError: null,
        }),
        pendingPairings: [
          {
            requestId: "req-1",
            deviceName: "Lionel iPhone",
            platform: "iOS",
            confirmationCode: "ABC-DEF",
            requestedAtMs: Date.now(),
            expiresAtMs: Date.now() + 300_000,
          },
        ],
      });
    });

    expect(await screen.findByTestId("pending-pairing-req-1")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("approve-pairing-req-1"));

    await waitFor(() => {
      expect(screen.queryByTestId("no-paired-devices")).not.toBeInTheDocument();
      expect(screen.getByText("iPhone")).toBeInTheDocument();
    });

    const pairedId = store.getState().remoteHostStatus?.pairedDevices[0]?.id;
    expect(pairedId).toBeTruthy();

    fireEvent.click(screen.getByTestId(`disconnect-device-${pairedId}`));
    fireEvent.click(screen.getByTestId(`confirm-disconnect-device-${pairedId}`));

    await waitFor(() => {
      expect(screen.getByTestId("no-paired-devices")).toBeInTheDocument();
    });
  });
});

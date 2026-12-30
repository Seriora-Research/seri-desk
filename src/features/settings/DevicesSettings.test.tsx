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

  it("configures folder sync in one click, shows recovery key, syncs, and turns off cleanly", async () => {
    const client = createPreviewClient();
    client.pickFolders = async () => ["/Users/lionel/iCloud/SeriSync"];
    const store = createAppStore(client);

    render(
      <AppStoreContext.Provider value={store}>
        <DevicesSettings />
      </AppStoreContext.Provider>,
    );

    expect(await screen.findByTestId("sync-setup-card")).toBeInTheDocument();
    expect(screen.queryByTestId("sync-more-options-panel")).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId("choose-sync-folder-btn"));

    expect(await screen.findByTestId("sync-active-card")).toBeInTheDocument();
    expect(screen.getByTestId("sync-recovery-key-card")).toBeInTheDocument();
    expect(screen.getByTestId("sync-recovery-key-value").textContent).toContain("SERI-");

    fireEvent.click(screen.getByTestId("sync-now-btn"));
    expect(await screen.findByTestId("sync-notice-banner")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("sync-manage-toggle"));
    expect(screen.getByTestId("sync-manage-panel")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("reveal-sync-key-btn"));
    expect(await screen.findByTestId("revealed-sync-key-value")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("disable-sync-btn"));
    fireEvent.click(screen.getByTestId("confirm-disable-sync-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("sync-setup-card")).toBeInTheDocument();
    });
  });

  it("prompts for recovery key with zero Vault ID friction when an existing vault folder is picked", async () => {
    const client = createPreviewClient();
    client.pickFolders = async () => ["/Users/lionel/iCloud/existing-vault"];
    const store = createAppStore(client);

    render(
      <AppStoreContext.Provider value={store}>
        <DevicesSettings />
      </AppStoreContext.Provider>,
    );

    expect(await screen.findByTestId("sync-setup-card")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("choose-sync-folder-btn"));

    expect(await screen.findByTestId("sync-join-vault-card")).toBeInTheDocument();
    fireEvent.change(screen.getByTestId("sync-join-recovery-key-input"), {
      target: { value: "SERI-AAAA-BBBB-CCCC" },
    });
    fireEvent.click(screen.getByTestId("sync-join-connect-btn"));

    expect(await screen.findByTestId("sync-active-card")).toBeInTheDocument();
    expect(screen.queryByTestId("sync-join-vault-card")).not.toBeInTheDocument();
  });

  it("links another computer via direct P2P code and lets the user remove it", async () => {
    const store = createAppStore(createPreviewClient());
    render(
      <AppStoreContext.Provider value={store}>
        <DevicesSettings />
      </AppStoreContext.Provider>,
    );

    expect(await screen.findByTestId("link-computer-p2p-btn")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("link-computer-p2p-btn"));

    expect(await screen.findByTestId("p2p-pairing-panel")).toBeInTheDocument();
    expect(await screen.findByTestId("p2p-pairing-qr-svg")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("p2p-tab-enter"));
    fireEvent.change(screen.getByTestId("p2p-invite-code-input"), {
      target: { value: "seri-peer://v1/preview-code" },
    });
    fireEvent.click(screen.getByTestId("p2p-connect-submit-btn"));

    expect(await screen.findByTestId("sync-active-card")).toBeInTheDocument();
    expect(await screen.findByTestId("linked-computers-list")).toBeInTheDocument();
    expect(screen.getByText("MacBook Pro")).toBeInTheDocument();

    const peerId = store.getState().trustedP2pPeers[0]?.nodeId;
    expect(peerId).toBeTruthy();

    fireEvent.click(screen.getByTestId(`remove-peer-${peerId}`));
    fireEvent.click(screen.getByTestId(`confirm-remove-peer-${peerId}`));

    await waitFor(() => {
      expect(screen.queryByText("MacBook Pro")).not.toBeInTheDocument();
    });
  });
});

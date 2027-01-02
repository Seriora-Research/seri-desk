import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ExecutionEnvironmentsView_Serialize } from "../../bindings/tauri";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { ComposerEnvironmentBar } from "./ComposerEnvironmentBar";

describe("ComposerEnvironmentBar", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("hides the Git pill on General and non-Git workspaces while showing This Computer", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    await store.getState().bootstrap();

    render(
      <AppStoreContext.Provider value={store}>
        <ComposerEnvironmentBar />
      </AppStoreContext.Provider>,
    );

    const envBtn = await screen.findByTestId("environment-switcher-btn");
    expect(envBtn.textContent).toContain("This Computer");
    expect(screen.queryByTestId("git-environment-pill")).toBeNull();
  });

  it("shows unified Git pill on local .git repo without requiring gh and updates isolation mode", async () => {
    const client = createPreviewClient();
    const repoEnv: ExecutionEnvironmentsView_Serialize = {
      selfDeviceId: "dev-laptop",
      selfDeviceName: "My Laptop",
      syncConfigured: true,
      environments: [
        {
          deviceId: "dev-laptop",
          nodeId: "node-laptop",
          name: "My Laptop",
          isLocal: true,
          online: true,
          os: "windows",
          role: "laptop",
          gpuSummary: null,
          localModels: [],
          hasLocalRoot: true,
          gitState: {
            projectId: "proj-repo",
            hasLocalRoot: true,
            isGitRepo: true,
            currentBranch: "dev",
            localBranches: ["dev", "main"],
            remoteBranches: [],
            hasRemote: false,
            githubConnected: false,
          },
          lastSeenMs: 1000,
        },
        {
          deviceId: "dev-mac-mini",
          nodeId: "node-mac-mini",
          name: "Mac Mini 24/7",
          isLocal: false,
          online: true,
          os: "mac-os",
          role: "always-on-host",
          gpuSummary: "Apple M4",
          localModels: ["qwen3:32b"],
          hasLocalRoot: true,
          gitState: {
            projectId: "proj-repo",
            hasLocalRoot: true,
            isGitRepo: true,
            currentBranch: "dev",
            localBranches: ["dev", "main"],
            remoteBranches: ["origin/dev"],
            hasRemote: true,
            githubConnected: false,
          },
          lastSeenMs: 1000,
        },
      ],
    };

    client.getExecutionEnvironments = vi.fn().mockResolvedValue(repoEnv);
    const store = createAppStore(client);
    await store.getState().bootstrap();
    store.setState({
      activeProjectId: "proj-repo",
      activeSessionId: null,
    });

    render(
      <AppStoreContext.Provider value={store}>
        <ComposerEnvironmentBar />
      </AppStoreContext.Provider>,
    );

    const gitPill = await screen.findByTestId("git-environment-pill");
    expect(gitPill.textContent).toContain("dev");
    expect(gitPill.textContent).toContain("Local");

    fireEvent.click(gitPill);
    const worktreeOption = await screen.findByTestId("isolation-option-git-worktree");
    fireEvent.click(worktreeOption);

    await waitFor(() => {
      expect(screen.getByTestId("git-environment-pill").textContent).toContain("Worktree");
    });

    // Switch to paired Mac Mini 24/7 node.
    fireEvent.click(screen.getByTestId("environment-switcher-btn"));
    const macMiniOption = await screen.findByTestId("environment-option-peer-dev-mac-mini");
    fireEvent.click(macMiniOption);

    await waitFor(() => {
      expect(screen.getByTestId("environment-switcher-btn").textContent).toContain("Mac Mini 24/7");
    });
  });

  it("prompts a 1-click fork banner when switching environments mid-session requires fork", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    await store.getState().bootstrap();
    const session = await store.getState().createSession("Active thread");
    if (!session) {
      throw new Error("Expected session to be created");
    }

    client.getExecutionEnvironments = vi.fn().mockResolvedValue({
      selfDeviceId: "dev-laptop",
      selfDeviceName: "My Laptop",
      syncConfigured: false,
      environments: [
        {
          deviceId: "dev-laptop",
          nodeId: null,
          name: "My Laptop",
          isLocal: true,
          online: true,
          os: "windows",
          role: "laptop",
          gpuSummary: null,
          localModels: [],
          hasLocalRoot: false,
          gitState: null,
          lastSeenMs: 1000,
        },
        {
          deviceId: "dev-mac-mini",
          nodeId: "node-mac-mini",
          name: "Mac Mini 24/7",
          isLocal: false,
          online: true,
          os: "mac-os",
          role: "always-on-host",
          gpuSummary: null,
          localModels: [],
          hasLocalRoot: false,
          gitState: null,
          lastSeenMs: 1000,
        },
      ],
    });
    client.updateSessionExecutionTarget = vi.fn().mockResolvedValue({
      session,
      requiresFork: true,
      reason: "Active local worktree requires a forked sub-thread.",
    });

    render(
      <AppStoreContext.Provider value={store}>
        <ComposerEnvironmentBar />
      </AppStoreContext.Provider>,
    );

    await waitFor(() => {
      expect(screen.getByTestId("environment-switcher-btn")).toBeTruthy();
    });

    fireEvent.click(screen.getByTestId("environment-switcher-btn"));
    fireEvent.click(await screen.findByTestId("environment-option-peer-dev-mac-mini"));

    const banner = await screen.findByTestId("environment-fork-banner");
    expect(banner.textContent).toContain("Active local worktree requires a forked sub-thread.");

    fireEvent.click(screen.getByTestId("environment-confirm-fork-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("environment-fork-banner")).toBeNull();
    });
  });

  it("lazily lists SSH hosts from ~/.ssh/config and selects an SSH daemon target", async () => {
    const client = createPreviewClient();
    const listSshSpy = vi.fn().mockResolvedValue([
      {
        hostAlias: "vps-24x7",
        hostname: "100.64.0.20",
        user: "lionel",
        sshPort: 22,
        daemonPort: 47892,
        connected: false,
        localTunnelPort: null,
        hasDaemonToken: true,
        remoteHostName: null,
        lastUsedAtMs: null,
        fromSshConfig: true,
      },
    ]);
    client.listSshHosts = listSshSpy;

    const store = createAppStore(client);
    await store.getState().bootstrap();

    render(
      <AppStoreContext.Provider value={store}>
        <ComposerEnvironmentBar />
      </AppStoreContext.Provider>,
    );

    await screen.findByTestId("environment-switcher-btn");
    // Must remain lazy until the user explicitly opens SSH Host.
    expect(listSshSpy).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId("environment-switcher-btn"));
    fireEvent.click(await screen.findByTestId("environment-ssh-host-trigger"));

    const sshOpt = await screen.findByTestId("environment-option-ssh-vps-24x7");
    expect(listSshSpy).toHaveBeenCalledTimes(1);
    fireEvent.click(sshOpt);

    await waitFor(() => {
      expect(screen.getByTestId("environment-switcher-btn").textContent).toContain("vps-24x7");
    });
  });

  it("opens and revokes an isolated preview tunnel and keeps WebAuthn hidden on plain HTTP", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    await store.getState().bootstrap();

    render(
      <AppStoreContext.Provider value={store}>
        <ComposerEnvironmentBar />
      </AppStoreContext.Provider>,
    );

    const previewBtn = await screen.findByTestId("preview-tunnel-btn");
    fireEvent.click(previewBtn);

    const portInput = await screen.findByTestId("preview-tunnel-port-input");
    const labelInput = screen.getByTestId("preview-tunnel-label-input");
    fireEvent.change(portInput, { target: { value: "3000" } });
    fireEvent.change(labelInput, { target: { value: "Next Dev" } });
    fireEvent.click(screen.getByTestId("preview-tunnel-create-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("preview-tunnel-count").textContent).toBe("1");
    });
    const createdId = store.getState().previewTunnels[0]?.id;
    expect(createdId).toBeTruthy();
    expect(screen.getByTestId(`preview-tunnel-url-${createdId}`).textContent).toContain(
      "/_seri_auth?ticket=",
    );
    // WebAuthn badge MUST remain hidden on HTTP / non-domain hosts.
    expect(screen.queryByTestId("preview-webauthn-badge")).toBeNull();

    fireEvent.click(screen.getByTestId(`preview-tunnel-revoke-${createdId}`));
    await waitFor(() => {
      expect(screen.queryByTestId("preview-tunnel-count")).toBeNull();
    });
  });

  it("shows WebAuthn badge when HTTPS domain is eligible and renders read-only live terminal peek", async () => {
    const client = createPreviewClient();
    client.getWebauthnStatus = vi.fn().mockResolvedValue({
      eligible: true,
      rpId: "mac-mini.tail1234.ts.net",
      reason: "Biometric WebAuthn enabled for mac-mini.tail1234.ts.net.",
    });
    const store = createAppStore(client);
    await store.getState().bootstrap();
    store.setState({
      terminals: [
        {
          id: "term-1",
          projectId: "general",
          sessionId: null,
          subagentRunId: null,
          scope: "project",
          kind: "task",
          label: "vite-dev",
          title: "vite-dev",
          shellId: "pwsh",
          shellLabel: "PowerShell",
          shellFamily: "power-shell",
          initialCwd: "/workspace",
          currentCwd: "/workspace",
          command: "pnpm dev",
          workerLabel: null,
          worktreeBranch: null,
          size: { cols: 120, rows: 36 },
          lease: { kind: "user-owned", allowAgentObserve: true, leaseEpoch: 1 },
          activity: { kind: "running", foregroundProcess: "node" },
          altScreen: false,
          exitCode: null,
          startedAtMs: 1000,
          finishedAtMs: null,
          lastActivityAtMs: 1000,
          outputBytes: 128,
          unreadLines: 0,
          tailPreview: "VITE ready",
        },
      ],
    });

    render(
      <AppStoreContext.Provider value={store}>
        <ComposerEnvironmentBar />
      </AppStoreContext.Provider>,
    );

    fireEvent.click(await screen.findByTestId("preview-tunnel-btn"));

    const badge = await screen.findByTestId("preview-webauthn-badge");
    expect(badge.textContent).toContain("mac-mini.tail1234.ts.net");

    fireEvent.click(await screen.findByTestId("preview-live-peek-btn-term-1"));
    const output = await screen.findByTestId("preview-live-peek-output");
    expect(output.textContent).toContain("VITE ready");
  });
});

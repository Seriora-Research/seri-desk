import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

function createProjectSeed() {
  return {
    projects: [
      {
        id: "proj-alpha",
        name: "Alpha Repo",
        kind: "workspace" as const,
        roots: ["/workspace/alpha"],
        archived: false,
        createdAtMs: 1_000,
        updatedAtMs: 2_000,
      },
    ],
    providerKeys: {
      anthropic: "sk-ant-test-key-1234567890",
    },
  };
}

describe("PermissionsSettings and Composer Permission Mode", () => {
  it("configures global modes, categories, shell prefixes, deny rules, and project overrides", async () => {
    const client = createPreviewClient(createProjectSeed());
    const store = createAppStore(client);

    render(<App store={store} />);
    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    fireEvent.click(await screen.findByTestId("settings-nav-permissions"));

    await waitFor(() => {
      expect(screen.getByTestId("permissions-settings")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("perm-mode-auto"));
    await waitFor(() => {
      expect(screen.getByTestId("perm-mode-auto")).toHaveAttribute("aria-pressed", "true");
    });

    expect(screen.queryByTestId("perm-cat-project-write-allow")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("perm-advanced-toggle"));

    fireEvent.click(screen.getByTestId("perm-cat-project-write-allow"));
    fireEvent.click(screen.getByTestId("perm-cat-shell-deny"));
    await waitFor(() => {
      expect(screen.getByTestId("perm-cat-project-write-allow")).toHaveAttribute(
        "aria-pressed",
        "true",
      );
      expect(screen.getByTestId("perm-cat-shell-deny")).toHaveAttribute("aria-pressed", "true");
    });

    const prefixInput = screen.getByTestId("shell-prefix-input");
    fireEvent.change(prefixInput, { target: { value: "cargo test" } });
    fireEvent.click(screen.getByTestId("shell-prefix-add"));
    await waitFor(() => {
      expect(screen.getByTestId("shell-prefix-item")).toHaveTextContent("cargo test");
    });

    fireEvent.change(prefixInput, { target: { value: "rm -rf" } });
    fireEvent.click(screen.getByTestId("shell-prefix-add"));
    await waitFor(() => {
      expect(screen.getByTestId("permissions-error")).toHaveTextContent(/disallowed/i);
    });

    const denyInput = screen.getByTestId("deny-rule-input");
    fireEvent.change(denyInput, { target: { value: "read_file(**/.env*)" } });
    fireEvent.click(screen.getByTestId("deny-rule-add"));
    await waitFor(() => {
      expect(screen.getByTestId("deny-rule-item")).toHaveTextContent("read_file(**/.env*)");
    });

    fireEvent.change(denyInput, { target: { value: "bad-rule" } });
    fireEvent.click(screen.getByTestId("deny-rule-add"));
    await waitFor(() => {
      expect(screen.getByTestId("permissions-error")).toHaveTextContent(/invalid deny rule/i);
    });

    fireEvent.click(screen.getByTestId("perm-scope-project"));
    fireEvent.click(screen.getByTestId("perm-mode-read-only"));
    await waitFor(() => {
      expect(screen.getByTestId("perm-mode-read-only")).toHaveAttribute("aria-pressed", "true");
    });

    const globalAfter = await client.getPermissionPolicy(null);
    expect(globalAfter.mode).toBe("auto");

    fireEvent.click(screen.getByTestId("perm-reset-project"));
    await waitFor(() => {
      expect(screen.getByTestId("perm-mode-auto")).toHaveAttribute("aria-pressed", "true");
      expect(screen.getByTestId("permissions-status")).toHaveTextContent(/Reset/i);
    });
  });

  it("switches per-conversation permission modes including Turbo via PermissionSwitcher and slash commands", async () => {
    const client = createPreviewClient(createProjectSeed());
    const store = createAppStore(client);

    render(<App store={store} />);
    await waitFor(() => {
      expect(screen.getByTestId("permission-switcher-btn")).toHaveTextContent("Ask");
    });

    fireEvent.click(screen.getByTestId("permission-switcher-btn"));
    expect(screen.getByTestId("permission-switcher-popover")).toBeInTheDocument();
    expect(screen.getByTestId("permission-switcher-popover")).toHaveTextContent(
      "This Conversation",
    );
    expect(screen.getByTestId("perm-from-settings-ask")).toHaveTextContent("From settings");

    fireEvent.click(screen.getByTestId("perm-switcher-option-turbo"));
    await waitFor(() => {
      expect(screen.getByTestId("permission-switcher-btn")).toHaveTextContent("Turbo");
    });
    // Per-conversation preset must not mutate the global or project Settings default.
    expect((await client.getPermissionPolicy(null)).mode).toBe("ask");

    const input = screen.getByTestId("chat-input");
    fireEvent.change(input, { target: { value: "/readonly" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => {
      expect(screen.getByTestId("permission-switcher-btn")).toHaveTextContent("Read-Only");
    });

    fireEvent.change(input, { target: { value: "/turbo" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => {
      expect(screen.getByTestId("permission-switcher-btn")).toHaveTextContent("Turbo");
    });

    // Starting a new conversation resets back to the Settings default ("Ask").
    await store.getState().startNewConversation();
    await waitFor(() => {
      expect(screen.getByTestId("permission-switcher-btn")).toHaveTextContent("Ask");
    });

    fireEvent.click(screen.getByTestId("permission-switcher-btn"));
    fireEvent.click(screen.getByTestId("perm-switcher-settings-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("permissions-settings")).toBeInTheDocument();
    });
  });

  it("highlights active project overrides when viewing global defaults and lets the user switch", async () => {
    const client = createPreviewClient(createProjectSeed());
    await client.updatePermissionPolicy(GENERAL_PROJECT_ID, {
      mode: "ask",
      outsideProjectRead: "ask",
      projectWrite: "ask",
      outsideProjectWrite: "ask",
      shell: "ask",
      webFetch: "ask",
      webSearch: "ask",
      mcp: "ask",
      connectorRead: "allow",
      connectorWrite: "ask",
      projectAllowedTools: ["conn_cloudflare_execute@0e014457abc1"],
      shellPrefixAllowlist: [],
      denyRules: [],
    });
    const store = createAppStore(client);

    render(<App store={store} />);
    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    fireEvent.click(await screen.findByTestId("settings-nav-permissions"));

    await waitFor(() => {
      expect(screen.getByTestId("perm-project-override-notice")).toBeInTheDocument();
      expect(screen.getByTestId("perm-project-override-dot")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("perm-switch-to-project"));
    await waitFor(() => {
      expect(screen.getByTestId("perm-scope-project")).toHaveAttribute("aria-pressed", "true");
      expect(screen.queryByTestId("perm-project-override-notice")).not.toBeInTheDocument();
    });
  });
});

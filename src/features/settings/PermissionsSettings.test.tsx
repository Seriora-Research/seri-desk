import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/ipc";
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
    fireEvent.click(screen.getByTestId("settings-nav-permissions"));

    await waitFor(() => {
      expect(screen.getByTestId("permissions-settings")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("perm-mode-auto"));
    await waitFor(() => {
      expect(screen.getByTestId("perm-mode-auto")).toHaveAttribute("aria-pressed", "true");
    });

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

  it("switches the active project permission mode via /auto, /readonly, and /ask slash commands", async () => {
    const client = createPreviewClient(createProjectSeed());
    const store = createAppStore(client);

    render(<App store={store} />);
    await waitFor(() => {
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
    });
    expect(screen.queryByTestId("active-perm-indicator")).not.toBeInTheDocument();

    const input = screen.getByTestId("chat-input");
    fireEvent.change(input, { target: { value: "/auto" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => {
      expect(screen.getByTestId("active-perm-indicator")).toHaveTextContent("Auto");
    });

    fireEvent.change(input, { target: { value: "/readonly" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => {
      expect(screen.getByTestId("active-perm-indicator")).toHaveTextContent("Read-only");
    });

    fireEvent.change(input, { target: { value: "/ask" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => {
      expect(screen.queryByTestId("active-perm-indicator")).not.toBeInTheDocument();
    });
  });
});

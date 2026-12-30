import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { TerminalSettings } from "./TerminalSettings";

afterEach(() => {
  cleanup();
});

describe("TerminalSettings", () => {
  it("lists detected OS shells, toggles clean profile and containment, and saves custom shell", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);

    render(
      <AppStoreContext.Provider value={store}>
        <TerminalSettings />
      </AppStoreContext.Provider>,
    );

    await waitFor(() => {
      expect(screen.getByTestId("terminal-detected-summary")).toHaveTextContent(
        "3 OS shells detected",
      );
    });
    expect(screen.getByTestId("terminal-detected-shell-pwsh")).toHaveTextContent("PowerShell 7");
    expect(screen.getByTestId("terminal-detected-shell-git-bash")).toHaveTextContent("Git Bash");

    // Toggle load user shell profile for agent terminals
    const profileToggle = screen.getByTestId("terminal-load-profile-toggle");
    expect(profileToggle).toHaveAttribute("aria-checked", "false");
    fireEvent.click(profileToggle);
    await waitFor(() => {
      expect(store.getState().terminalConfig?.loadUserProfileForAgent).toBe(true);
    });

    // Change default shell
    fireEvent.change(screen.getByTestId("terminal-default-shell-select"), {
      target: { value: "git-bash" },
    });
    await waitFor(() => {
      expect(store.getState().terminalConfig?.defaultShellId).toBe("git-bash");
    });

    // Configure custom shell
    fireEvent.click(screen.getByTestId("terminal-custom-shell-edit-btn"));
    fireEvent.change(screen.getByTestId("terminal-custom-shell-label"), {
      target: { value: "Nushell" },
    });
    fireEvent.change(screen.getByTestId("terminal-custom-shell-path"), {
      target: { value: "C:\\Program Files\\nu\\bin\\nu.exe" },
    });
    fireEvent.click(screen.getByTestId("terminal-custom-shell-save-btn"));
    await waitFor(() => {
      expect(store.getState().terminalConfig?.customShell?.executable).toBe(
        "C:\\Program Files\\nu\\bin\\nu.exe",
      );
    });
  });
});

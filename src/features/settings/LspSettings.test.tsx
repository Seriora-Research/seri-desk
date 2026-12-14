import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

afterEach(() => {
  cleanup();
});

describe("Phase 10 Code Intelligence (LSP) Settings", () => {
  it("renders detected language servers, toggles LSP and auto-diagnostics, and saves/clears custom binary paths", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);

    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-extensions"));
    fireEvent.click(await within(modal).findByTestId("extensions-subtab-lsp"));

    expect(await screen.findByTestId("lsp-settings")).toBeInTheDocument();
    expect(await screen.findByTestId("lsp-server-row-rust")).toHaveTextContent("Detected");
    expect(screen.getByTestId("lsp-server-row-python")).toHaveTextContent("Not installed");
    expect(screen.getByTestId("lsp-active-count")).toHaveTextContent("0 running (lazy)");

    // Toggle auto-diagnostics off
    const autoDiagToggle = screen.getByTestId("lsp-auto-diagnostics-toggle");
    expect(autoDiagToggle).toHaveAttribute("aria-checked", "true");
    fireEvent.click(autoDiagToggle);
    await waitFor(() => {
      expect(screen.getByTestId("lsp-auto-diagnostics-toggle")).toHaveAttribute(
        "aria-checked",
        "false",
      );
    });

    // Set a custom binary path for Python
    fireEvent.click(screen.getByTestId("lsp-override-btn-python"));
    const input = await screen.findByTestId("lsp-override-input-python");
    fireEvent.change(input, { target: { value: "/opt/bin/basedpyright-langserver" } });
    fireEvent.click(screen.getByTestId("lsp-override-save-python"));

    await waitFor(() => {
      expect(screen.getByTestId("lsp-server-row-python")).toHaveTextContent("Detected");
      expect(screen.getByTestId("lsp-server-row-python")).toHaveTextContent(
        "/opt/bin/basedpyright-langserver",
      );
    });

    // Disable LSP globally
    fireEvent.click(screen.getByTestId("lsp-enabled-toggle"));
    await waitFor(() => {
      expect(screen.getByTestId("lsp-enabled-toggle")).toHaveAttribute("aria-checked", "false");
      expect(screen.getByTestId("lsp-auto-diagnostics-toggle")).toBeDisabled();
    });
  });
});

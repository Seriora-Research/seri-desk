import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";
import { ToolActivityCard } from "../chat/ToolActivityCard";

afterEach(() => {
  cleanup();
});

describe("Phase 11 Native Browser (CDP) UI", () => {
  it("configures Browser Settings toggles and custom path, and closes active browser pill in ChatHeader", async () => {
    const client = createPreviewClient({
      browserStatus: {
        activeSessions: [],
      },
    });
    const store = createAppStore(client);

    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
    });

    // Open Settings -> Extensions & Tools -> Browser
    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-extensions"));
    fireEvent.click(await within(modal).findByTestId("extensions-subtab-browser"));

    expect(await screen.findByTestId("browser-settings")).toBeInTheDocument();
    expect(await screen.findByTestId("browser-detected-summary")).toHaveTextContent(
      "Microsoft Edge",
    );
    expect(screen.getByTestId("browser-active-count")).toHaveTextContent("0 running");
    expect(screen.getByTestId("browser-persistent-toggle")).toHaveAttribute("aria-checked", "true");

    fireEvent.click(screen.getByTestId("browser-clear-profile-btn"));
    expect(screen.getByText("Clears logins and cookies.")).toBeInTheDocument();
    const confirmClearBtn = screen.getByTestId("confirm-browser-clear-profile-btn");
    expect(confirmClearBtn).toBeInTheDocument();

    fireEvent.keyDown(confirmClearBtn, { key: "Escape" });
    expect(screen.getByTestId("settings-modal")).toBeInTheDocument();
    expect(screen.getByTestId("browser-clear-profile-btn")).not.toBeDisabled();

    fireEvent.click(screen.getByTestId("browser-clear-profile-btn"));
    fireEvent.click(screen.getByTestId("confirm-browser-clear-profile-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("browser-clear-profile-btn")).toBeDisabled();
    });

    // Toggle persistent profile off to ephemeral
    fireEvent.click(screen.getByTestId("browser-persistent-toggle"));
    await waitFor(() => {
      expect(screen.getByTestId("browser-persistent-toggle")).toHaveAttribute(
        "aria-checked",
        "false",
      );
      expect(screen.getByTestId("browser-active-count")).toHaveTextContent("ephemeral profile");
    });

    // Toggle headless mode off and localhost off
    fireEvent.click(screen.getByTestId("browser-headless-toggle"));
    await waitFor(() => {
      expect(screen.getByTestId("browser-headless-toggle")).toHaveAttribute(
        "aria-checked",
        "false",
      );
    });

    fireEvent.click(screen.getByTestId("browser-localhost-toggle"));
    await waitFor(() => {
      expect(screen.getByTestId("browser-localhost-toggle")).toHaveAttribute(
        "aria-checked",
        "false",
      );
    });

    // Save custom binary path
    fireEvent.click(screen.getByTestId("browser-custom-path-btn"));
    const input = await screen.findByTestId("browser-custom-path-input");
    fireEvent.change(input, { target: { value: "/usr/bin/chromium" } });
    fireEvent.click(screen.getByTestId("browser-custom-path-save"));
    await waitFor(() => {
      expect(screen.getByTestId("browser-runtime-row")).toHaveTextContent("/usr/bin/chromium");
    });

    // Close settings modal
    fireEvent.click(within(modal).getByLabelText("Close settings"));

    // Simulate active browser event for the active session (create/pick a session first)
    const activeProject = store.getState().activeProjectId;
    const session = await client.createSession({ projectId: activeProject, title: "Browser Test" });
    await act(async () => {
      await store.getState().selectSession(session.id);
      store.getState().handleBrowserStateChanged({
        sessionId: session.id,
        active: true,
        currentUrl: "http://127.0.0.1:4173/demo",
      });
    });

    expect(await screen.findByTestId("browser-active-pill")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("browser-close-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("browser-active-pill")).not.toBeInTheDocument();
    });
  });

  it("renders inline clickable PNG thumbnail for browser_screenshot tool activity", () => {
    render(
      <ToolActivityCard
        defaultExpanded
        item={{
          callId: "call-shot-1",
          name: "browser_screenshot",
          argumentsJson: "{}",
          status: "ok",
          outputPreview: "Captured PNG screenshot",
          diff: null,
          denialKind: null,
          denialReason: null,
          outputContent: JSON.stringify({
            kind: "browser_screenshot",
            url: "http://127.0.0.1:4173/demo",
            title: "Demo App",
            mime: "image/png",
            bytes: 1234,
            artifactUri: "http://seri-artifact.localhost/sess-1/abc123",
          }),
        }}
      />,
    );

    const thumb = screen.getByTestId("browser-screenshot-thumbnail");
    const img = within(thumb).getByRole("img");
    expect(img).toHaveAttribute("src", "http://seri-artifact.localhost/sess-1/abc123");
    expect(img).toHaveAttribute("alt", "Demo App");
  });
});

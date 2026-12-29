import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

describe("SettingsModal 8-section navigation & instant search", () => {
  it("groups all 8 settings into 3 clear categories and filters by sub-feature keywords", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    const settingsBtn = await screen.findByTestId("settings-btn");
    fireEvent.click(settingsBtn);

    const modal = await screen.findByTestId("settings-modal");
    expect(within(modal).getByTestId("settings-category-workspace")).toBeInTheDocument();
    expect(within(modal).getByTestId("settings-category-safety-learning")).toBeInTheDocument();
    expect(within(modal).getByTestId("settings-category-tools-system")).toBeInTheDocument();

    const expectedSections = [
      "general",
      "projects",
      "models",
      "permissions",
      "review",
      "automations",
      "integrations",
      "extensions",
      "diagnostics",
    ] as const;
    for (const id of expectedSections) {
      expect(within(modal).getByTestId(`settings-nav-${id}`)).toBeInTheDocument();
    }
    expect(within(modal).queryByTestId("settings-nav-providers")).not.toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-subscriptions")).not.toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-local")).not.toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-lsp")).not.toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-browser")).not.toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-plugins")).not.toBeInTheDocument();

    const searchInput = within(modal).getByTestId("settings-search-input");

    // Searching "tray" or "theme" jumps straight to General
    fireEvent.change(searchInput, { target: { value: "tray" } });
    expect(within(modal).getByTestId("settings-nav-general")).toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-models")).not.toBeInTheDocument();

    fireEvent.keyDown(searchInput, { key: "Enter" });
    await waitFor(() => {
      expect(store.getState().activeSettingsSection).toBe("general");
    });

    // Searching "web search" or "lsp" surfaces Extensions & Tools
    fireEvent.change(searchInput, { target: { value: "web search" } });
    expect(within(modal).getByTestId("settings-nav-extensions")).toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-general")).not.toBeInTheDocument();

    fireEvent.change(searchInput, { target: { value: "ollama" } });
    expect(within(modal).getByTestId("settings-nav-models")).toBeInTheDocument();

    fireEvent.change(searchInput, { target: { value: "reflex" } });
    expect(within(modal).getByTestId("settings-nav-automations")).toBeInTheDocument();

    // Pressing Escape clears the filter without closing Settings
    fireEvent.keyDown(searchInput, { key: "Escape" });
    expect(searchInput).toHaveValue("");
    expect(screen.getByTestId("settings-modal")).toBeInTheDocument();
    expect(within(modal).getByTestId("settings-nav-models")).toBeInTheDocument();
  });

  it("toggles Light and Dark Vercel Geist themes from Sidebar and General Settings", async () => {
    window.localStorage.removeItem("seri.theme");
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    const themeBtn = await screen.findByTestId("theme-toggle-btn");
    expect(document.documentElement.dataset.theme).toBe("light");

    fireEvent.click(themeBtn);
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(window.localStorage.getItem("seri.theme")).toBe("dark");

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");

    const lightPref = await within(modal).findByTestId("theme-pref-light");
    fireEvent.click(lightPref);
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(window.localStorage.getItem("seri.theme")).toBe("light");
  });

  it("keeps Settings panels decluttered and exposes technical details via InfoTooltip", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");

    expect(
      within(modal).queryByText("Appearance, desktop behavior, shortcuts & app updates."),
    ).not.toBeInTheDocument();

    const trayInfoBtn = await within(modal).findByRole("button", {
      name: "Info about System tray icon",
    });
    expect(
      within(modal).queryByText("Choose Light, Dark, or match your operating system theme."),
    ).not.toBeInTheDocument();

    fireEvent.mouseEnter(trayInfoBtn);
    expect(screen.getByRole("tooltip")).toHaveTextContent(/system tray/i);
  });
});

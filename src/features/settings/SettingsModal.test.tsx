import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

describe("SettingsModal categorized navigation & instant search", () => {
  it("groups all settings into 4 clear categories and filters by feature keywords", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    const settingsBtn = await screen.findByTestId("settings-btn");
    fireEvent.click(settingsBtn);

    const modal = await screen.findByTestId("settings-modal");
    expect(within(modal).getByTestId("settings-category-models-accounts")).toBeInTheDocument();
    expect(within(modal).getByTestId("settings-category-workspace-safety")).toBeInTheDocument();
    expect(within(modal).getByTestId("settings-category-capabilities")).toBeInTheDocument();
    expect(within(modal).getByTestId("settings-category-system")).toBeInTheDocument();

    const searchInput = within(modal).getByTestId("settings-search-input");

    // Searching by hidden feature keyword ("tray") jumps straight to Diagnostics
    fireEvent.change(searchInput, { target: { value: "tray" } });
    expect(within(modal).getByTestId("settings-nav-diagnostics")).toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-models")).not.toBeInTheDocument();

    // Pressing Enter opens the top matching section
    fireEvent.keyDown(searchInput, { key: "Enter" });
    await waitFor(() => {
      expect(store.getState().activeSettingsSection).toBe("diagnostics");
    });

    // Searching by "web search" surfaces Providers
    fireEvent.change(searchInput, { target: { value: "web search" } });
    expect(within(modal).getByTestId("settings-nav-providers")).toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-diagnostics")).not.toBeInTheDocument();

    // Pressing Escape clears the filter without closing Settings
    fireEvent.keyDown(searchInput, { key: "Escape" });
    expect(searchInput).toHaveValue("");
    expect(screen.getByTestId("settings-modal")).toBeInTheDocument();
    expect(within(modal).getByTestId("settings-nav-models")).toBeInTheDocument();
  });

  it("toggles Light and Dark Vercel Geist themes from Sidebar and Diagnostics Settings", async () => {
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
    fireEvent.click(within(modal).getByTestId("settings-nav-diagnostics"));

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

    // Settings header no longer renders redundant section subtitles
    expect(
      within(modal).queryByText("Curate which catalog models appear in the switcher."),
    ).not.toBeInTheDocument();

    // Diagnostics toggles expose concise explanations via InfoTooltip instead of inline prose
    fireEvent.click(within(modal).getByTestId("settings-nav-diagnostics"));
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

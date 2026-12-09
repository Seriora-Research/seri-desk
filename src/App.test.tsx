import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { commands } from "./bindings/tauri";

describe("App", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders Seri metadata resolved from Tauri appInfo", async () => {
    vi.spyOn(commands, "appInfo").mockResolvedValue({
      name: "Seri",
      version: "0.1.0",
      platform: "windows",
    });

    render(<App />);

    expect(screen.getByRole("heading", { name: "Seri" })).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByTestId("app-platform")).toHaveTextContent("windows");
      expect(screen.getByTestId("app-runtime")).toHaveTextContent("desktop");
    });
    expect(screen.getByText("v0.1.0")).toBeInTheDocument();
  });

  it("falls back cleanly when running outside Tauri", async () => {
    vi.spyOn(commands, "appInfo").mockRejectedValue(new Error("Tauri IPC unavailable"));

    render(<App />);

    expect(screen.getByRole("heading", { name: "Seri" })).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByTestId("app-platform")).toHaveTextContent("web");
      expect(screen.getByTestId("app-runtime")).toHaveTextContent("web");
    });
  });
});

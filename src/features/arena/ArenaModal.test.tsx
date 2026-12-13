import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

describe("Phase 13 Multi-Model Arena UI", () => {
  it("opens Arena, races models in Overlay CoW with verify, applies winner, and synthesizes/applies Semantic Graft", async () => {
    const client = createPreviewClient({
      providerKeys: {
        openai: "sk-test-openai",
        anthropic: "sk-test-anthropic",
      },
      projects: [
        {
          id: "proj-arena",
          name: "Parser Repo",
          kind: "workspace",
          roots: ["/workspace/parser"],
          archived: false,
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("sidebar-arena-btn")).toBeInTheDocument();
    });

    await act(async () => {
      await store.getState().selectProject("proj-arena");
    });

    // Open Arena from Sidebar button
    fireEvent.click(screen.getByTestId("sidebar-arena-btn"));
    expect(await screen.findByTestId("arena-modal")).toBeInTheDocument();
    expect(screen.getByTestId("arena-launcher")).toBeInTheDocument();

    // Open searchable contender dropdown and filter models
    const contenderBtn = await screen.findByTestId("arena-contender-select-0");
    fireEvent.click(contenderBtn);
    const popover = await screen.findByTestId("arena-contender-select-0-popover");
    const searchInput = popover.querySelector("input");
    expect(searchInput).not.toBeNull();
    if (searchInput) {
      fireEvent.change(searchInput, { target: { value: "gpt" } });
    }
    const firstMatch = popover.querySelectorAll("button")[1] ?? popover.querySelector("button");
    expect(firstMatch).not.toBeNull();
    if (firstMatch) {
      fireEvent.click(firstMatch);
    }

    // Fill prompt and optional verify command, then launch race
    fireEvent.change(screen.getByTestId("arena-prompt-input"), {
      target: { value: "Optimize tokenizer and add empty-input guard" },
    });
    fireEvent.change(screen.getByTestId("arena-verify-cmd"), {
      target: { value: "pnpm test" },
    });
    fireEvent.click(screen.getByTestId("arena-launch-btn"));

    // Objective Scorecard renders both lanes + verify status + diff viewer
    expect(await screen.findByTestId("arena-scorecard-view")).toBeInTheDocument();
    expect(screen.getByTestId("arena-lane-card-lane-1")).toBeInTheDocument();
    expect(screen.getByTestId("arena-lane-card-lane-2")).toBeInTheDocument();
    expect(screen.getByTestId("arena-lane-inspector")).toBeInTheDocument();
    expect(screen.getAllByTestId("diff-viewer").length).toBeGreaterThan(0);

    // Switch to lane-2 and click Apply Winner
    fireEvent.click(screen.getByTestId("arena-lane-card-lane-2"));
    fireEvent.click(screen.getByTestId("arena-apply-winner-btn"));

    const appliedBanner = await screen.findByTestId("arena-applied-banner");
    expect(appliedBanner).toHaveTextContent("src/parser.ts");
    expect(appliedBanner).toHaveTextContent("/undo ready");

    // Open Semantic Graft panel, synthesize combined patch, and apply it
    fireEvent.click(screen.getByTestId("arena-open-graft-btn"));
    expect(await screen.findByTestId("arena-graft-panel")).toBeInTheDocument();
    fireEvent.change(screen.getByTestId("arena-graft-instructions"), {
      target: { value: "Keep fast-path from #1 and empty guard from #2" },
    });
    fireEvent.click(screen.getByTestId("arena-synthesize-graft-btn"));

    const graftPreview = await screen.findByTestId("arena-graft-preview");
    expect(graftPreview).toHaveTextContent("Combined fast-path normalization");
    expect(graftPreview).toHaveTextContent("Graft verify passed");

    fireEvent.click(screen.getByTestId("arena-apply-graft-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("arena-applied-banner")).toHaveTextContent("Semantic Graft");
    });
  });

  it("opens Arena prefilled when typing /arena <prompt> in ChatComposer", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    const textarea = await screen.findByRole("textbox");
    fireEvent.change(textarea, { target: { value: "/arena Compare caching strategies" } });
    fireEvent.keyDown(textarea, { key: "Enter" });

    expect(await screen.findByTestId("arena-modal")).toBeInTheDocument();
    expect(screen.getByTestId("arena-prompt-input")).toHaveValue("Compare caching strategies");
  });
});

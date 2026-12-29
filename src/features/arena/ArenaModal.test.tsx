import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

describe("Phase 13 Multi-Model Arena — Autonomous Inline Flow & Defaults", () => {
  it("configures defaults in ArenaModal, launches into a dedicated Arena chat, auto-grafts, and applies inline", async () => {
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

    // Open Arena configurator from Sidebar button
    fireEvent.click(screen.getByTestId("sidebar-arena-btn"));
    expect(await screen.findByTestId("arena-modal")).toBeInTheDocument();
    expect(screen.getByTestId("arena-launcher")).toBeInTheDocument();

    // Searchable contender dropdown filters models cleanly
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

    // Fill prompt and verify command, then launch (saves defaults + closes modal + opens dedicated chat)
    fireEvent.change(screen.getByTestId("arena-prompt-input"), {
      target: { value: "Optimize tokenizer and add empty-input guard" },
    });
    fireEvent.change(screen.getByTestId("arena-verify-cmd"), {
      target: { value: "pnpm test" },
    });
    fireEvent.click(screen.getByTestId("arena-launch-btn"));

    // Dedicated Arena conversation opens inline without blocking modal
    expect(await screen.findByTestId("arena-inline-panel")).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.queryByTestId("arena-modal")).not.toBeInTheDocument();
    });

    // Dedicated session titled "Arena · ..." is created and selected
    const activeSid = store.getState().activeSessionId;
    expect(activeSid).toBeTruthy();
    const projSessions = store.getState().sessionsByProject["proj-arena"] ?? [];
    const arenaSession = projSessions.find((s) => s.id === activeSid);
    expect(arenaSession?.title).toMatch(/^Arena · Optimize tokenizer/);

    // Auto-Graft combined patch card renders immediately with rationale + verify status
    const graftPreview = await screen.findByTestId("arena-graft-preview");
    expect(graftPreview).toHaveTextContent("Combined fast-path normalization");
    expect(graftPreview).toHaveTextContent("verify ok");

    // Inspect combined diff toggle shows DiffViewer
    fireEvent.click(screen.getByTestId("arena-toggle-graft-diff"));
    expect(screen.getAllByTestId("diff-viewer").length).toBeGreaterThan(0);

    // Clicking a contender card opens its inline inspector and allows individual Apply
    fireEvent.click(screen.getByTestId("arena-lane-card-lane-2"));
    expect(await screen.findByTestId("arena-lane-inspector")).toBeInTheDocument();
    expect(screen.getByTestId("arena-apply-winner-btn")).toBeInTheDocument();

    // 1-click Apply Combined writes patch and persists confirmation into conversation transcript
    fireEvent.click(screen.getByTestId("arena-apply-graft-btn"));
    const appliedBanner = await screen.findByTestId("arena-applied-banner");
    expect(appliedBanner).toHaveTextContent("Semantic Graft");
    expect(appliedBanner).toHaveTextContent("/undo ready");

    await waitFor(() => {
      const transcript = activeSid ? store.getState().transcriptsBySession[activeSid] : undefined;
      expect(transcript?.messages.length).toBeGreaterThanOrEqual(3);
      const joined =
        transcript?.messages
          .flatMap((m) =>
            m.parts
              .filter((p): p is { type: "text"; text: string } => p.type === "text")
              .map((p) => p.text),
          )
          .join("\n") ?? "";
      expect(joined).toContain("Arena Decision Record");
      expect(joined).toContain("Arena Applied — Combined Patch");
    });

    // Verify saved defaults persisted in client
    const defaults = await client.getArenaDefaults("proj-arena");
    expect(defaults.contenders.length).toBe(2);
    expect(defaults.autoGraft).toBe(true);
    expect(defaults.defaultVerifyCommand).toBe("pnpm test");

    // Clicking Defaults from ArenaInlinePanel opens defaults-only mode (no prompt or launch button).
    fireEvent.click(screen.getByTestId("arena-inline-configure-btn"));
    expect(await screen.findByTestId("arena-modal")).toBeInTheDocument();
    expect(screen.queryByTestId("arena-prompt-input")).not.toBeInTheDocument();
    expect(screen.queryByTestId("arena-launch-btn")).not.toBeInTheDocument();
    expect(screen.getByTestId("arena-save-defaults-btn")).toBeInTheDocument();
  });

  it("launches /arena <prompt> directly into a dedicated inline Arena chat with zero modal friction", async () => {
    const client = createPreviewClient({
      providerKeys: {
        openai: "sk-test-openai",
        anthropic: "sk-test-anthropic",
      },
      projects: [
        {
          id: "proj-quick",
          name: "Quick Repo",
          kind: "workspace",
          roots: ["/workspace/quick"],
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
      await store.getState().selectProject("proj-quick");
    });

    const textarea = await screen.findByRole("textbox");
    fireEvent.change(textarea, { target: { value: "/arena Compare caching strategies" } });
    fireEvent.keyDown(textarea, { key: "Enter" });

    // No modal should pop up — races immediately inline inside a new dedicated session!
    expect(await screen.findByTestId("arena-inline-panel")).toBeInTheDocument();
    expect(screen.queryByTestId("arena-modal")).not.toBeInTheDocument();
    expect(await screen.findByTestId("arena-graft-preview")).toBeInTheDocument();

    const activeSid = store.getState().activeSessionId;
    const session = (store.getState().sessionsByProject["proj-quick"] ?? []).find(
      (s) => s.id === activeSid,
    );
    expect(session?.title).toBe("Arena · Compare caching strategies");

    fireEvent.click(screen.getByTestId("arena-inline-discard-btn"));
    const discardDialog = await screen.findByTestId("discard-arena-dialog");
    expect(discardDialog).toHaveTextContent("Discard Arena Run");
    expect(screen.getByTestId("arena-inline-panel")).toBeInTheDocument();

    fireEvent.click(within(discardDialog).getByTestId("confirm-dialog-cancel"));
    expect(screen.queryByTestId("discard-arena-dialog")).not.toBeInTheDocument();
    expect(screen.getByTestId("arena-inline-panel")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("arena-inline-discard-btn"));
    const confirmDiscardDialog = await screen.findByTestId("discard-arena-dialog");
    fireEvent.click(within(confirmDiscardDialog).getByTestId("confirm-dialog-confirm"));
    await waitFor(() => {
      expect(screen.queryByTestId("arena-inline-panel")).not.toBeInTheDocument();
    });
  });

  it("opens Arena configurator modal when typing bare /arena without arguments", async () => {
    const client = createPreviewClient({
      providerKeys: { openai: "sk-test-openai" },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const textarea = await screen.findByRole("textbox");
    fireEvent.change(textarea, { target: { value: "/arena" } });
    fireEvent.keyDown(textarea, { key: "Enter" });

    expect(await screen.findByTestId("arena-modal")).toBeInTheDocument();
    expect(screen.getByTestId("arena-save-defaults-btn")).toBeInTheDocument();
  });
});

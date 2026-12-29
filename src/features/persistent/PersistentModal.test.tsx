import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

describe("Phase 14 Persistent Mode — 1-step slash, defaults modal, inline timeline & steering", () => {
  it("opens PersistentModal via /persistent, saves defaults, launches dedicated session, and applies changes", async () => {
    const client = createPreviewClient({
      providerKeys: {
        openai: "sk-test-openai",
      },
      projects: [
        {
          id: "proj-pers",
          name: "Auth Repo",
          kind: "workspace",
          roots: ["/workspace/auth"],
          archived: false,
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
    });

    await act(async () => {
      await store.getState().selectProject("proj-pers");
    });

    // Bare /persistent opens the defaults configurator modal.
    const input = screen.getByTestId("chat-input");
    fireEvent.change(input, { target: { value: "/persistent" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    expect(await screen.findByTestId("persistent-modal")).toBeInTheDocument();
    // Progressive disclosure: only Goal + Model appear upfront until Budget & verification is expanded.
    expect(screen.getByTestId("persistent-goal-input")).toBeInTheDocument();
    expect(screen.getByTestId("persistent-model-picker")).toBeInTheDocument();
    expect(screen.queryByTestId("persistent-horizon-4h")).not.toBeInTheDocument();
    expect(screen.queryByTestId("persistent-verify-input")).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId("persistent-advanced-toggle"));

    // Hovering an info icon reveals a concise plain-language tooltip for the field.
    const horizonInfoBtn = screen.getByRole("button", { name: "Info about Time Horizon" });
    fireEvent.mouseEnter(horizonInfoBtn);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(/Hard time limit/i);
    fireEvent.mouseLeave(horizonInfoBtn);

    fireEvent.click(screen.getByTestId("persistent-horizon-4h"));
    fireEvent.click(screen.getByTestId("persistent-cycles-24"));
    fireEvent.change(screen.getByTestId("persistent-verify-input"), {
      target: { value: "pnpm test" },
    });
    fireEvent.click(screen.getByTestId("persistent-save-defaults-btn"));

    await waitFor(() => {
      expect(store.getState().persistentDefaults?.deadlineSecs).toBe(14400);
      expect(store.getState().persistentDefaults?.maxCycles).toBe(24);
    });

    // Fill goal & start Persistent run.
    fireEvent.change(screen.getByTestId("persistent-goal-input"), {
      target: { value: "Eliminate token refresh race condition" },
    });
    fireEvent.click(screen.getByTestId("persistent-start-btn"));

    expect(await screen.findByTestId("persistent-inline-panel")).toBeInTheDocument();
    expect(screen.getByTestId("persistent-cycle-row-1")).toBeInTheDocument();
    expect(screen.getByTestId("persistent-cycle-row-2")).toBeInTheDocument();

    // Expand cycle & inspect diff & apply.
    fireEvent.click(screen.getByTestId("persistent-cycle-row-2"));
    fireEvent.click(screen.getByTestId("persistent-inspect-diff-btn"));
    fireEvent.click(screen.getByTestId("persistent-apply-btn"));

    await waitFor(() => {
      const sid = store.getState().activeSessionId;
      expect(sid).not.toBeNull();
      expect(sid && store.getState().persistentRunsBySession[sid]?.applied).toBe(true);
    });

    // Clicking Defaults from PersistentInlinePanel opens defaults-only mode (no Goal or Start button).
    fireEvent.click(screen.getByTestId("persistent-defaults-btn"));
    expect(await screen.findByTestId("persistent-modal")).toBeInTheDocument();
    expect(screen.queryByTestId("persistent-goal-input")).not.toBeInTheDocument();
    expect(screen.queryByTestId("persistent-start-btn")).not.toBeInTheDocument();
    expect(screen.getByTestId("persistent-save-defaults-btn")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("persistent-modal")).not.toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("persistent-discard-btn"));
    const discardDialog = await screen.findByTestId("discard-persistent-dialog");
    expect(discardDialog).toHaveTextContent("Discard Persistent Run");
    expect(screen.getByTestId("persistent-inline-panel")).toBeInTheDocument();

    fireEvent.click(within(discardDialog).getByTestId("confirm-dialog-cancel"));
    expect(screen.queryByTestId("discard-persistent-dialog")).not.toBeInTheDocument();
    expect(screen.getByTestId("persistent-inline-panel")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("persistent-discard-btn"));
    const confirmDiscardDialog = await screen.findByTestId("discard-persistent-dialog");
    fireEvent.click(within(confirmDiscardDialog).getByTestId("confirm-dialog-confirm"));
    await waitFor(() => {
      expect(screen.queryByTestId("persistent-inline-panel")).not.toBeInTheDocument();
    });
  });

  it("launches 1-step via /persistent <goal> and supports mid-run steering via composer", async () => {
    const client = createPreviewClient({
      providerKeys: {
        openai: "sk-test-openai",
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
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
    });

    await act(async () => {
      await store.getState().selectProject("proj-quick");
    });

    const input = screen.getByTestId("chat-input");
    fireEvent.change(input, { target: { value: "/persistent Fix memory leak in cache worker" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    expect(await screen.findByTestId("persistent-inline-panel")).toBeInTheDocument();
    const sid = store.getState().activeSessionId;
    expect(sid).not.toBeNull();
    const activeSessions = store.getState().sessionsByProject["proj-quick"] ?? [];
    expect(activeSessions.some((s) => s.title.startsWith("Persistent · Fix memory leak"))).toBe(
      true,
    );

    // Simulate active cycle state to verify mid-run steering & Pause button.
    if (sid) {
      const current = store.getState().persistentRunsBySession[sid];
      if (current) {
        act(() => {
          store.setState({
            persistentRunsBySession: {
              ...store.getState().persistentRunsBySession,
              [sid]: { ...current, status: "working" },
            },
          });
        });
      }
    }

    expect(await screen.findByTestId("persistent-pause-btn")).toBeInTheDocument();
    fireEvent.change(screen.getByTestId("chat-input"), {
      target: { value: "Prioritize LRU eviction tests first" },
    });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    expect(await screen.findByTestId("persistent-steer-banner")).toBeInTheDocument();
    expect(screen.getByTestId("persistent-steer-banner").textContent).toContain(
      "Prioritize LRU eviction tests first",
    );
  });
});

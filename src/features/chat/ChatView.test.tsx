import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { SendChatInput_Deserialize } from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createStreamBuffer } from "../../lib/streamBuffer";
import { createAppStore } from "../../stores/appStore";

function createConfiguredSeed() {
  return {
    providerKeys: {
      anthropic: "sk-ant-test-key-1234567890",
      openrouter: "sk-or-test-key-1234567890",
    },
    externalRuntimes: [
      {
        runtimeId: "grok-build",
        binaryFound: true,
        binaryPath: "/usr/local/bin/grok",
        authenticated: true,
        accounts: [
          {
            id: "grok-personal",
            runtimeId: "grok-build",
            label: "Personal",
            email: null,
            planType: "pro",
            authenticated: true,
            isDefault: true,
            usesDefaultHome: true,
            running: true,
            lastError: null,
            createdAtMs: 1_000,
          },
        ],
      },
    ],
    localEndpoints: [
      {
        id: "local-ollama-1",
        name: "Ollama",
        preset: "ollama" as const,
        baseUrl: "http://127.0.0.1:11434/v1",
        enabled: true,
        createdAtMs: 1_000,
        updatedAtMs: 1_000,
      },
    ],
    localDiscoveries: {
      "local-ollama-1": {
        status: "online" as const,
        latencyMs: 8,
        models: [
          {
            providerId: "local-ollama-1",
            modelId: "qwen2.5-coder:14b",
            displayName: "qwen2.5-coder:14b",
            credentialKind: "local" as const,
            contextWindow: 32_768,
            maxOutputTokens: 8_192,
            supportsToolCalling: true,
            supportsVision: false,
            reasoning: { type: "none" as const },
            pricing: null,
            contextTiers: [],
            speedTiers: [],
            modelTier: "local-small" as const,
          },
        ],
      },
    },
  };
}

describe("createStreamBuffer", () => {
  it("coalesces rapid text and reasoning deltas into one rAF flush and flushes synchronously before non-delta events", () => {
    const callbacks = new Map<number, FrameRequestCallback>();
    let nextId = 1;
    const rafSpy = vi
      .spyOn(globalThis, "requestAnimationFrame")
      .mockImplementation((cb: FrameRequestCallback) => {
        const id = nextId++;
        callbacks.set(id, cb);
        return id;
      });
    const cafSpy = vi.spyOn(globalThis, "cancelAnimationFrame").mockImplementation((id: number) => {
      callbacks.delete(id);
    });

    try {
      const flushes: Array<{ text: string; reasoning: string }> = [];
      const buffer = createStreamBuffer((chunk) => flushes.push(chunk));

      buffer.pushReasoning("Step 1. ");
      buffer.pushReasoning("Step 2.");
      buffer.pushText("Hello ");
      buffer.pushText("world");

      expect(callbacks.size).toBe(1);
      expect(flushes).toEqual([]);

      const [firstCb] = Array.from(callbacks.values());
      callbacks.clear();
      firstCb?.(16);

      expect(flushes).toEqual([{ text: "Hello world", reasoning: "Step 1. Step 2." }]);

      buffer.pushText("Final");
      expect(callbacks.size).toBe(1);
      buffer.flush();

      expect(callbacks.size).toBe(0);
      expect(flushes).toEqual([
        { text: "Hello world", reasoning: "Step 1. Step 2." },
        { text: "Final", reasoning: "" },
      ]);

      buffer.dispose();
    } finally {
      rafSpy.mockRestore();
      cafSpy.mockRestore();
    }
  });
});

describe("Minimalist Chat UI", () => {
  it("streams rAF-coalesced deltas, renders Markdown code blocks, toggles reasoning, and shows turn metadata", async () => {
    const rafQueue: FrameRequestCallback[] = [];
    const rafSpy = vi
      .spyOn(globalThis, "requestAnimationFrame")
      .mockImplementation((cb: FrameRequestCallback) => {
        rafQueue.push(cb);
        return rafQueue.length;
      });
    const cafSpy = vi.spyOn(globalThis, "cancelAnimationFrame").mockImplementation(() => {});

    let emitText: (() => void) | undefined;
    let finishTurn: (() => void) | undefined;

    const client = createPreviewClient({
      ...createConfiguredSeed(),
      sendChatResponder: async (_input, onEvent) => {
        onEvent({ type: "reasoning-delta", text: "Checking edge cases. " });
        onEvent({ type: "reasoning-delta", text: "Formulating answer." });
        await new Promise<void>((resolve) => {
          emitText = resolve;
        });
        onEvent({ type: "text-delta", text: "Here is a snippet:\n\n```ts\nconst x = 42;\n```" });
        await new Promise<void>((resolve) => {
          finishTurn = resolve;
        });
        const usage = {
          inputTokens: 120,
          outputTokens: 45,
          cacheReadTokens: 0,
          cacheWriteTokens: 0,
        };
        const cost = { amountUsd: 0.0024, status: "actual" as const, source: "provider" };
        onEvent({
          type: "usage",
          usage,
          cost,
          servedProvider: "xai",
          latencyMs: 420,
        });
        onEvent({
          type: "done",
          reason: "no-tool-call",
          totalUsage: usage,
          totalCost: cost,
        });
        return {
          assistantText: "Here is a snippet:\n\n```ts\nconst x = 42;\n```",
        };
      },
    });

    const store = createAppStore(client);
    try {
      render(<App store={store} />);

      await waitFor(() => {
        expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("Grok 4");
      });

      const input = screen.getByTestId("chat-input");
      fireEvent.change(input, { target: { value: "Write a TS constant" } });
      fireEvent.keyDown(input, { key: "Enter" });

      await waitFor(() => {
        expect(screen.getByTestId("chat-stop-btn")).toBeInTheDocument();
        expect(rafQueue.length).toBeGreaterThan(0);
      });

      act(() => {
        const frame = rafQueue.splice(0, rafQueue.length);
        for (const cb of frame) {
          cb(16);
        }
      });

      expect(screen.getByTestId("reasoning-toggle")).toHaveTextContent("Thinking...");
      expect(screen.queryByTestId("reasoning-content")).not.toBeInTheDocument();

      emitText?.();
      await waitFor(() => {
        expect(rafQueue.length).toBeGreaterThan(0);
      });
      act(() => {
        const frame = rafQueue.splice(0, rafQueue.length);
        for (const cb of frame) {
          cb(32);
        }
      });

      expect(screen.getByTestId("streaming-assistant-bubble")).toHaveTextContent(
        "Here is a snippet:",
      );

      finishTurn?.();

      await waitFor(() => {
        expect(screen.getByTestId("chat-send-btn")).toBeInTheDocument();
        expect(screen.getByTestId("turn-metadata")).toHaveTextContent("420ms");
      });

      const meta = screen.getByTestId("turn-metadata");
      const details = screen.getByTestId("turn-metadata-details");
      expect(details).toHaveClass("opacity-0", "group-hover:opacity-100");
      expect(details).not.toHaveTextContent("420ms");
      expect(details).toHaveTextContent("Grok 4");
      expect(details).toHaveTextContent("Grok Build · Personal");
      expect(details).toHaveTextContent("120 in / 45 out");
      expect(details).toHaveTextContent("$0.0024");
      expect(meta).not.toHaveTextContent("grok-4");
      expect(screen.getByTitle("grok-4")).toHaveTextContent("Grok 4");

      expect(screen.getByText("ts")).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Copy code" })).toBeInTheDocument();

      const reasoningToggle = screen.getByTestId("reasoning-toggle");
      expect(reasoningToggle).toHaveTextContent("Reasoning");
      expect(screen.queryByTestId("reasoning-content")).not.toBeInTheDocument();

      fireEvent.click(reasoningToggle);
      expect(screen.getByTestId("reasoning-content")).toHaveTextContent(
        "Checking edge cases. Formulating answer.",
      );
    } finally {
      rafSpy.mockRestore();
      cafSpy.mockRestore();
    }
  });

  it("switches models mid-session via unified ModelSwitcher and adapts flyout effort options to supported tiers", async () => {
    const sentInputs: SendChatInput_Deserialize[] = [];
    const client = createPreviewClient({
      ...createConfiguredSeed(),
      sendChatResponder: async (input, onEvent) => {
        sentInputs.push(input);
        const reply = `Handled by ${input.modelId}`;
        onEvent({ type: "text-delta", text: reply });
        const usage = { inputTokens: 10, outputTokens: 5, cacheReadTokens: 0, cacheWriteTokens: 0 };
        const cost = { amountUsd: 0, status: "local" as const, source: "local" };
        onEvent({ type: "done", reason: "no-tool-call", totalUsage: usage, totalCost: cost });
        return { assistantText: reply };
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("Grok 4");
    });

    expect(screen.queryByTestId("effort-selector")).not.toBeInTheDocument();
    expect(screen.queryByTestId("context-selector")).not.toBeInTheDocument();
    expect(screen.queryByTestId("speed-selector")).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const popover = screen.getByTestId("model-switcher-popover");
    const flyout = within(popover).getByTestId("model-options-flyout");
    expect(within(flyout).getByTestId("effort-option-low")).toBeInTheDocument();
    expect(within(flyout).getByTestId("effort-option-high")).toBeInTheDocument();
    expect(within(flyout).queryByTestId("effort-option-medium")).not.toBeInTheDocument();
    expect(within(flyout).queryByTestId("effort-option-max")).not.toBeInTheDocument();

    const groupHeaders = within(popover).getAllByTestId("model-group-header");
    expect(groupHeaders.map((h) => h.textContent)).toEqual([
      "Grok Build · PersonalACP",
      "Local ModelsLocal",
      "Anthropic #1API",
      "OpenRouter #1API",
    ]);
    const grokOption = within(popover).getByTestId(
      "model-option-subscription-grok-acp-grok-personal-grok-4",
    );
    expect(grokOption).not.toHaveTextContent("Grok Build · Personal · ACP");
    expect(grokOption.querySelector('[data-provider-logo="xai"]')).not.toBeNull();
    const openrouterAccountId =
      store.getState().credentialAccounts?.apiKeys.find((acc) => acc.providerId === "openrouter")
        ?.id ?? "";
    const openrouterOption = within(popover).getByTestId(
      `model-option-apiKey-openrouter-${openrouterAccountId}-anthropic/claude-sonnet-4`,
    );
    expect(openrouterOption.querySelector('[data-provider-logo="openrouter"]')).not.toBeNull();
    expect(openrouterOption.querySelector('[data-provider-logo="anthropic"]')).toBeNull();

    expect(within(popover).queryByTestId("model-search-input")).not.toBeInTheDocument();
    const qwenOption = within(popover).getByTestId(
      "model-option-local-local-ollama-1-qwen2.5-coder:14b",
    );
    fireEvent.mouseEnter(qwenOption);
    expect(within(popover).queryByTestId("model-options-flyout")).not.toBeInTheDocument();
    fireEvent.click(qwenOption);

    expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("qwen2.5-coder:14b");
    expect(screen.queryByTestId("model-switcher-option-summary")).not.toBeInTheDocument();

    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "First turn local" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByText("Handled by qwen2.5-coder:14b")).toBeInTheDocument();
    });

    const activeSessionBeforeSwitch = store.getState().activeSessionId;

    const anthropicAccountId =
      store.getState().credentialAccounts?.apiKeys.find((acc) => acc.providerId === "anthropic")
        ?.id ?? "";
    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const reopenedPopover = screen.getByTestId("model-switcher-popover");
    expect(within(reopenedPopover).queryByTestId("model-options-flyout")).not.toBeInTheDocument();

    const claudeOption = within(reopenedPopover).getByTestId(
      `model-option-apiKey-anthropic-${anthropicAccountId}-claude-sonnet-4-5`,
    );
    fireEvent.mouseEnter(claudeOption);
    const claudeFlyout = within(reopenedPopover).getByTestId("model-options-flyout");
    fireEvent.click(within(claudeFlyout).getByTestId("effort-option-high"));

    expect(screen.queryByTestId("model-switcher-popover")).not.toBeInTheDocument();
    expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("Claude Sonnet 4.5");
    expect(screen.getByTestId("model-switcher-option-summary")).toHaveTextContent("High");

    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "Second turn cloud" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByText("Handled by claude-sonnet-4-5")).toBeInTheDocument();
    });

    expect(store.getState().activeSessionId).toBe(activeSessionBeforeSwitch);
    expect(
      within(screen.getByTestId("chat-transcript")).getByText("First turn local"),
    ).toBeInTheDocument();
    expect(sentInputs[0]?.modelId).toBe("qwen2.5-coder:14b");
    expect(sentInputs[0]?.reasoningEffort).toBeNull();
    expect(sentInputs[1]?.modelId).toBe("claude-sonnet-4-5");
    expect(sentInputs[1]?.reasoningEffort).toBe("high");
  });

  it("forks from a message into a child session and supports fork & re-run with another model", async () => {
    const sentInputs: SendChatInput_Deserialize[] = [];
    const client = createPreviewClient({
      ...createConfiguredSeed(),
      sessions: [
        {
          id: "sess-parent",
          projectId: GENERAL_PROJECT_ID,
          parentSessionId: null,
          forkFromSeq: null,
          title: "Design review",
          modelProvider: "xai",
          modelId: "grok-4",
          credentialKind: "subscription",
          reasoningEffort: "low",
          createdAtMs: 1_000,
          updatedAtMs: 1_000,
        },
      ],
      messages: [
        {
          sessionId: "sess-parent",
          projectId: GENERAL_PROJECT_ID,
          seq: 1,
          role: "user",
          text: "Compare SQLite WAL and journal modes",
        },
        {
          sessionId: "sess-parent",
          projectId: GENERAL_PROJECT_ID,
          seq: 2,
          role: "assistant",
          text: "WAL allows concurrent readers.",
        },
        {
          sessionId: "sess-parent",
          projectId: GENERAL_PROJECT_ID,
          seq: 3,
          role: "user",
          text: "Now explain FTS5 triggers",
        },
      ],
      sendChatResponder: async (input, onEvent) => {
        sentInputs.push(input);
        const reply = `Re-run via ${input.modelId}`;
        onEvent({ type: "text-delta", text: reply });
        onEvent({
          type: "done",
          reason: "no-tool-call",
          totalUsage: { inputTokens: 15, outputTokens: 8, cacheReadTokens: 0, cacheWriteTokens: 0 },
          totalCost: { amountUsd: 0.001, status: "estimated", source: "catalog" },
        });
        return { assistantText: reply };
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("message-user-1")).toBeInTheDocument();
      expect(screen.getByTestId("message-user-3")).toBeInTheDocument();
    });

    // Fork icon lives beneath the assistant message.
    const firstAssistantMsg = screen.getByTestId("message-assistant-2");
    fireEvent.click(within(firstAssistantMsg).getByTestId("fork-msg-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("Design review (fork)");
    });
    expect(screen.getByTestId("message-user-1")).toBeInTheDocument();
    expect(screen.getByTestId("message-assistant-2")).toBeInTheDocument();
    expect(screen.queryByTestId("message-user-3")).not.toBeInTheDocument();

    // Undo to this point rewinds conversation to before user message and populates composer.
    const forkedUserMsg = screen.getByTestId("message-user-1");
    fireEvent.click(within(forkedUserMsg).getByTestId("rerun-msg-btn"));
    const rerunMenu = screen.getByTestId("rerun-model-popover");
    fireEvent.click(within(rerunMenu).getByRole("menuitem", { name: /Claude Sonnet 4\.5/i }));

    await waitFor(() => {
      expect(screen.getByText("Re-run via claude-sonnet-4-5")).toBeInTheDocument();
    });
    expect(sentInputs).toHaveLength(1);
    expect(sentInputs[0]?.modelId).toBe("claude-sonnet-4-5");
    expect(sentInputs[0]?.text).toBe("Compare SQLite WAL and journal modes");

    const rerunUserMsg = screen.getByTestId("message-user-1");
    fireEvent.click(within(rerunUserMsg).getByTestId("undo-msg-btn"));
    fireEvent.click(within(rerunUserMsg).getByTestId("undo-msg-confirm-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("message-user-1")).not.toBeInTheDocument();
      expect(screen.getByTestId("chat-input")).toHaveValue("Compare SQLite WAL and journal modes");
    });
  });

  it("cancels an active streaming turn when Stop is clicked", async () => {
    let aborted = false;
    const client = createPreviewClient({
      ...createConfiguredSeed(),
      sendChatResponder: async (_input, onEvent, signal) => {
        onEvent({ type: "text-delta", text: "Partial stream..." });
        await new Promise<void>((resolve) => {
          signal.addEventListener("abort", () => {
            aborted = true;
            resolve();
          });
        });
        onEvent({
          type: "done",
          reason: "aborted",
          totalUsage: { inputTokens: 10, outputTokens: 3, cacheReadTokens: 0, cacheWriteTokens: 0 },
          totalCost: { amountUsd: null, status: "included", source: "subscription" },
        });
        return { cancelled: true };
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("Grok 4");
    });

    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "Long task" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("chat-stop-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("chat-stop-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("chat-send-btn")).toBeInTheDocument();
    });
    expect(aborted).toBe(true);
  });

  it("renames session inline, compacts context, and exports Markdown", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
    const anchorClickSpy = vi
      .spyOn(HTMLAnchorElement.prototype, "click")
      .mockImplementation(() => {});

    try {
      const client = createPreviewClient({
        ...createConfiguredSeed(),
        sessions: [
          {
            id: "sess-compact",
            projectId: GENERAL_PROJECT_ID,
            parentSessionId: null,
            forkFromSeq: null,
            title: "Long thread",
            modelProvider: "anthropic",
            modelId: "claude-sonnet-4-5",
            credentialKind: "apiKey",
            reasoningEffort: "medium",
            createdAtMs: 1_000,
            updatedAtMs: 2_000,
          },
        ],
        messages: [
          {
            sessionId: "sess-compact",
            projectId: GENERAL_PROJECT_ID,
            seq: 1,
            role: "user",
            text: "First long message explaining requirements ".repeat(10),
          },
          {
            sessionId: "sess-compact",
            projectId: GENERAL_PROJECT_ID,
            seq: 2,
            role: "assistant",
            text: "First detailed architecture response ".repeat(10),
          },
          {
            sessionId: "sess-compact",
            projectId: GENERAL_PROJECT_ID,
            seq: 3,
            role: "user",
            text: "Follow up question",
          },
          {
            sessionId: "sess-compact",
            projectId: GENERAL_PROJECT_ID,
            seq: 4,
            role: "assistant",
            text: "Concise follow up answer",
          },
        ],
      });
      const store = createAppStore(client);
      render(<App store={store} />);

      await waitFor(() => {
        expect(screen.getByTestId("active-session-title")).toHaveTextContent("Long thread");
      });

      fireEvent.click(screen.getByTestId("active-session-title"));
      const titleInput = screen.getByTestId("session-title-input");
      fireEvent.change(titleInput, { target: { value: "Architecture recap" } });
      fireEvent.keyDown(titleInput, { key: "Enter" });

      await waitFor(() => {
        expect(screen.getByTestId("active-session-title")).toHaveTextContent("Architecture recap");
      });

      fireEvent.click(screen.getByTestId("session-actions-menu-btn"));
      fireEvent.click(screen.getByTestId("compact-btn"));
      await waitFor(() => {
        expect(screen.getByTestId("compact-status")).toHaveTextContent("→");
      });

      fireEvent.click(screen.getByTestId("session-actions-menu-btn"));
      fireEvent.click(screen.getByTestId("export-md-btn"));
      await waitFor(() => {
        expect(screen.getByTestId("export-md-status")).toHaveTextContent(/Exported|Copied/i);
      });
      expect(writeText).toHaveBeenCalledTimes(1);
      expect(anchorClickSpy).toHaveBeenCalledTimes(1);
      const exported = writeText.mock.calls[0]?.[0] as string;
      expect(exported).toContain("# Architecture recap");
      expect(exported).toContain("## User");
      expect(exported).toContain("## Assistant");
      expect(exported).toContain("Concise follow up answer");
    } finally {
      anchorClickSpy.mockRestore();
    }
  });

  it("differentiates multiple subscriptions and API keys for the same provider in ModelSwitcher and routes credentialId on send", async () => {
    const sentInputs: SendChatInput_Deserialize[] = [];
    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "codex",
          binaryFound: true,
          binaryPath: "/usr/local/bin/codex",
          authenticated: true,
          accounts: [
            {
              id: "sub-chatgpt-personal",
              runtimeId: "codex",
              label: "Personal",
              email: "personal@example.com",
              planType: "plus",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
            {
              id: "sub-chatgpt-work",
              runtimeId: "codex",
              label: "Work",
              email: "work@example.com",
              planType: "pro",
              authenticated: true,
              isDefault: false,
              usesDefaultHome: false,
              running: false,
              lastError: null,
              createdAtMs: 2_000,
            },
          ],
        },
      ],
      apiKeyAccounts: [
        {
          id: "api-openai-prod",
          providerId: "openai",
          label: "Prod",
          apiKey: "sk-openai-prod-1234567890",
          isDefault: true,
        },
      ],
      sendChatResponder: async (input, onEvent) => {
        sentInputs.push(input);
        const reply = `Routed via ${input.credentialKind}:${input.credentialId}`;
        onEvent({ type: "text-delta", text: reply });
        onEvent({
          type: "done",
          reason: "no-tool-call",
          totalUsage: { inputTokens: 10, outputTokens: 5, cacheReadTokens: 0, cacheWriteTokens: 0 },
          totalCost: { amountUsd: null, status: "included", source: "subscription" },
        });
        return { assistantText: reply };
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("GPT-5.3 Codex");
      expect(screen.getByTestId("model-switcher-btn")).toHaveAttribute(
        "data-route-kind",
        "subscription",
      );
      expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent("Personal");
    });

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const popover = screen.getByTestId("model-switcher-popover");
    const headers = within(popover).getAllByTestId("model-group-header");
    expect(headers.map((h) => h.textContent)).toEqual([
      "ChatGPT · PersonalCodex",
      "ChatGPT · WorkCodex",
      "ProdAPI",
    ]);

    const prodApiOption = within(popover).getByTestId(
      "model-option-apiKey-openai-api-openai-prod-gpt-4.1",
    );
    expect(prodApiOption).not.toHaveTextContent("API · Prod");
    fireEvent.click(prodApiOption);

    expect(store.getState().selectedModel?.credentialKind).toBe("apiKey");
    expect(store.getState().selectedModel?.credentialId).toBe("api-openai-prod");
    expect(screen.getByTestId("model-switcher-btn")).toHaveAttribute("data-route-kind", "api-key");
    expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent("Prod");

    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "Use API Prod" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByText("Routed via apiKey:api-openai-prod")).toBeInTheDocument();
    });
    expect(sentInputs[0]?.credentialKind).toBe("apiKey");
    expect(sentInputs[0]?.credentialId).toBe("api-openai-prod");

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const reopened = screen.getByTestId("model-switcher-popover");
    const workSubOption = within(reopened).getByTestId(
      "model-option-subscription-codex-app-server-sub-chatgpt-work-gpt-5.3-codex",
    );
    expect(workSubOption).not.toHaveTextContent("ChatGPT · Work · Codex");
    fireEvent.click(workSubOption);

    expect(store.getState().selectedModel?.credentialKind).toBe("subscription");
    expect(store.getState().selectedModel?.credentialId).toBe("sub-chatgpt-work");
    expect(screen.getByTestId("model-switcher-btn")).toHaveAttribute(
      "data-route-kind",
      "subscription",
    );
    expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent("Work");

    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "Use Sub Work" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByText("Routed via subscription:sub-chatgpt-work")).toBeInTheDocument();
    });
    expect(sentInputs[1]?.credentialKind).toBe("subscription");
    expect(sentInputs[1]?.credentialId).toBe("sub-chatgpt-work");
  });

  it("autocompletes slash commands, renders inline syntax coloring, and runs /plan, permission, and session commands", async () => {
    const sentInputs: SendChatInput_Deserialize[] = [];
    const undoCalls: string[] = [];
    const client = createPreviewClient({
      ...createConfiguredSeed(),
      activeSkillsByProject: {
        [GENERAL_PROJECT_ID]: [
          {
            name: "review-pr",
            description: "Inspect pull request changes",
            argumentHint: "[pr-number]",
            disableModelInvocation: false,
            author: "workspace",
            path: "/skills/review-pr/SKILL.md",
          },
        ],
      },
      onUndoLastCheckpoint: (sessionId) => {
        undoCalls.push(sessionId);
        return {
          preUndoCheckpointId: "chk-pre-undo",
          restored: [],
          deleted: [],
          preserved: [],
        };
      },
      sendChatResponder: async (input, onEvent) => {
        sentInputs.push(input);
        const reply = `Reply for: ${input.text}`;
        onEvent({ type: "text-delta", text: reply });
        onEvent({
          type: "done",
          reason: "no-tool-call",
          totalUsage: { inputTokens: 10, outputTokens: 5, cacheReadTokens: 0, cacheWriteTokens: 0 },
          totalCost: { amountUsd: null, status: "included", source: "subscription" },
        });
        return { assistantText: reply };
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
      expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("Grok 4");
    });

    expect(screen.queryByTestId("active-plan-indicator")).not.toBeInTheDocument();
    expect(screen.getByTestId("permission-switcher-btn")).toHaveTextContent("Ask");

    const input = screen.getByTestId("chat-input") as HTMLTextAreaElement;

    fireEvent.change(input, { target: { value: "/" } });
    const menu = screen.getByTestId("slash-command-menu");
    const planItem = within(menu).getByTestId("slash-command-item-plan");
    expect(planItem).toHaveTextContent("plan");
    expect(planItem).toHaveTextContent("Plan carefully before executing a task.");
    expect(planItem).not.toHaveTextContent("/plan");
    expect(planItem).not.toHaveTextContent("[prompt]");
    expect(within(menu).getByTestId("slash-command-item-ask")).toBeInTheDocument();
    expect(within(menu).getByTestId("slash-command-item-auto")).toBeInTheDocument();
    expect(within(menu).getByTestId("slash-command-item-readonly")).toBeInTheDocument();
    expect(within(menu).getByTestId("slash-command-item-compact")).toBeInTheDocument();
    expect(within(menu).getByTestId("slash-command-item-undo")).toBeInTheDocument();
    expect(within(menu).getByTestId("slash-command-item-new")).toBeInTheDocument();
    expect(within(menu).getByTestId("slash-command-item-review-pr")).toBeInTheDocument();
    expect(menu).not.toHaveTextContent("[pr-number]");

    fireEvent.keyDown(input, { key: "ArrowDown" });
    fireEvent.keyDown(input, { key: "ArrowUp" });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(input.value).toBe("/plan ");
    expect(screen.queryByTestId("slash-command-menu")).not.toBeInTheDocument();

    fireEvent.change(input, { target: { value: "/plan refactor auth" } });
    const highlight = screen.getByTestId("composer-slash-highlight");
    expect(highlight).toHaveTextContent("/plan");
    expect(highlight.className).toContain("text-[var(--ds-accent)]");

    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => {
      expect(sentInputs).toHaveLength(1);
      expect(screen.getByText("Reply for: refactor auth")).toBeInTheDocument();
    });
    expect(sentInputs[0]?.planMode).toBe(true);
    expect(sentInputs[0]?.text).toBe("refactor auth");
    expect(screen.getByTestId("active-plan-indicator")).toHaveTextContent("Plan");

    fireEvent.click(screen.getByTestId("active-plan-indicator"));
    expect(screen.queryByTestId("active-plan-indicator")).not.toBeInTheDocument();

    const activeInput = screen.getByTestId("chat-input") as HTMLTextAreaElement;

    fireEvent.change(activeInput, { target: { value: "/auto" } });
    expect(screen.getByTestId("composer-slash-highlight").className).toContain(
      "text-[var(--ds-status-green)]",
    );
    fireEvent.keyDown(activeInput, { key: "Enter" });
    await waitFor(() => {
      expect(screen.getByTestId("permission-switcher-btn")).toHaveTextContent("Auto");
    });

    fireEvent.change(activeInput, { target: { value: "/readonly" } });
    expect(screen.getByTestId("composer-slash-highlight").className).toContain(
      "text-[var(--ds-status-orange)]",
    );
    fireEvent.keyDown(activeInput, { key: "Enter" });
    await waitFor(() => {
      expect(screen.getByTestId("permission-switcher-btn")).toHaveTextContent("Read-Only");
    });

    fireEvent.change(activeInput, { target: { value: "/ask" } });
    expect(screen.getByTestId("composer-slash-highlight").className).toContain(
      "text-[var(--ds-status-teal)]",
    );
    fireEvent.keyDown(activeInput, { key: "Enter" });
    await waitFor(() => {
      expect(screen.getByTestId("permission-switcher-btn")).toHaveTextContent("Ask");
    });

    const activeSessionId = store.getState().activeSessionId;
    expect(activeSessionId).toBeTruthy();
    fireEvent.change(activeInput, { target: { value: "/undo" } });
    expect(screen.getByTestId("composer-slash-highlight").className).toContain(
      "text-[var(--ds-status-purple)]",
    );
    fireEvent.keyDown(activeInput, { key: "Enter" });
    await waitFor(() => {
      expect(undoCalls).toEqual([activeSessionId]);
    });

    fireEvent.change(activeInput, { target: { value: "/new" } });
    fireEvent.keyDown(activeInput, { key: "Enter" });
    await waitFor(() => {
      expect(store.getState().activeSessionId).not.toBe(activeSessionId);
    });
  });

  it("renders unified model flyout options only when supported, toggles Fast switch, remembers per-model effort/context/speed prefs, syncs header denominator, and excludes /fast from slash commands", async () => {
    const sentInputs: SendChatInput_Deserialize[] = [];
    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "grok-build",
          binaryFound: true,
          binaryPath: "/usr/local/bin/grok",
          authenticated: true,
          accounts: [
            {
              id: "grok-default",
              runtimeId: "grok-build",
              label: "Personal",
              email: null,
              planType: "pro",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
          ],
        },
        {
          runtimeId: "codex",
          binaryFound: true,
          binaryPath: "/usr/local/bin/codex",
          authenticated: true,
          accounts: [
            {
              id: "codex-default",
              runtimeId: "codex",
              label: "Personal",
              email: "dev@example.com",
              planType: "plus",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
          ],
        },
      ],
      providerKeys: {
        openai: "sk-openai-test-key-1234567890",
      },
      sessions: [
        {
          id: "sess-tiers",
          projectId: GENERAL_PROJECT_ID,
          parentSessionId: null,
          forkFromSeq: null,
          title: "Tier check",
          modelProvider: "grok-acp",
          modelId: "grok-4.7",
          credentialKind: "subscription",
          reasoningEffort: "low",
          createdAtMs: 1_000,
          updatedAtMs: 1_000,
        },
      ],
      catalogModels: [
        {
          providerId: "grok-acp",
          modelId: "grok-4.7",
          displayName: "Grok 4.7",
          credentialKind: "subscription",
          contextWindow: 500_000,
          maxOutputTokens: 32_768,
          supportsToolCalling: true,
          supportsVision: true,
          reasoning: { type: "effort", values: ["low", "high"] },
          pricing: null,
          contextTiers: [
            {
              id: "256k",
              label: "256k",
              tokens: 256_000,
              isDefault: false,
              wire: { kind: "client-budget-only" },
            },
            {
              id: "500k",
              label: "500k",
              tokens: 500_000,
              isDefault: true,
              wire: { kind: "client-budget-only" },
            },
          ],
          speedTiers: [],
          modelTier: "frontier",
        },
        {
          providerId: "codex-app-server",
          modelId: "gpt-5.6-luna",
          displayName: "GPT-5.6-Luna",
          credentialKind: "subscription",
          contextWindow: 1_100_000,
          maxOutputTokens: 32_768,
          supportsToolCalling: true,
          supportsVision: true,
          reasoning: { type: "effort", values: ["low", "medium", "high"] },
          pricing: null,
          contextTiers: [
            {
              id: "256k",
              label: "256k",
              tokens: 256_000,
              isDefault: false,
              wire: { kind: "client-budget-only" },
            },
            {
              id: "1.1m",
              label: "1.1M",
              tokens: 1_100_000,
              isDefault: true,
              wire: { kind: "client-budget-only" },
            },
          ],
          speedTiers: [
            {
              mode: "standard",
              label: "Standard",
              wire: { kind: "default" },
            },
            {
              mode: "fast",
              label: "Fast",
              wire: { kind: "open-ai-service-tier", tier: "priority" },
            },
          ],
          modelTier: "frontier",
        },
        {
          providerId: "openai",
          modelId: "gpt-4.1-mini",
          displayName: "GPT-4.1 Mini",
          credentialKind: "apiKey",
          contextWindow: 128_000,
          maxOutputTokens: 16_384,
          supportsToolCalling: true,
          supportsVision: true,
          reasoning: { type: "none" },
          pricing: null,
          contextTiers: [],
          speedTiers: [],
          modelTier: "standard",
        },
      ],
      sendChatResponder: async (input, onEvent) => {
        sentInputs.push(input);
        const reply = `Reply from ${input.modelId}`;
        onEvent({ type: "text-delta", text: reply });
        onEvent({
          type: "done",
          reason: "no-tool-call",
          totalUsage: {
            inputTokens: 20,
            outputTokens: 10,
            cacheReadTokens: 0,
            cacheWriteTokens: 0,
          },
          totalCost: { amountUsd: null, status: "included", source: "subscription" },
        });
        return { assistantText: reply };
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("Grok 4.7");
    });

    const triggerBtn = screen.getByTestId("model-switcher-btn");
    expect(triggerBtn.querySelector('[data-provider-logo="xai"]')).not.toBeNull();
    expect(screen.getByTestId("model-switcher-option-summary")).toHaveTextContent(/^Low$/);
    expect(triggerBtn).not.toHaveTextContent("500k");
    expect(screen.queryByTestId("model-switcher-active-pill")).not.toBeInTheDocument();
    expect(screen.queryByTestId("model-switcher-fast-indicator")).not.toBeInTheDocument();
    expect(screen.getByTestId("context-usage-bar")).toHaveTextContent("/ 500k");

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const grokFlyout = screen.getByTestId("model-options-flyout");
    expect(within(grokFlyout).getByText("Thinking effort")).toBeInTheDocument();
    expect(within(grokFlyout).getByText("Context window")).toBeInTheDocument();
    expect(within(grokFlyout).queryByTestId("speed-selector")).not.toBeInTheDocument();

    fireEvent.click(within(grokFlyout).getByTestId("effort-option-high"));
    expect(screen.getByTestId("model-switcher-option-summary")).toHaveTextContent(/^High$/);

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    fireEvent.click(
      within(screen.getByTestId("model-options-flyout")).getByTestId("context-option-256k"),
    );

    expect(screen.getByTestId("model-switcher-option-summary")).toHaveTextContent(/^High$/);
    expect(screen.getByTestId("model-switcher-btn")).not.toHaveTextContent("256k");
    expect(screen.getByTestId("context-usage-bar")).toHaveTextContent("/ 256k");

    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "Grok turn" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));
    await waitFor(() => {
      expect(sentInputs).toHaveLength(1);
    });
    expect(sentInputs[0]?.modelId).toBe("grok-4.7");
    expect(sentInputs[0]?.reasoningEffort).toBe("high");
    expect(sentInputs[0]?.contextWindow).toBe(256_000);
    expect(sentInputs[0]?.speedMode).toBeNull();

    const codexSubId = "codex-default";
    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const lunaRow = within(screen.getByTestId("model-switcher-popover")).getByTestId(
      `model-option-subscription-codex-app-server-${codexSubId}-gpt-5.6-luna`,
    );
    fireEvent.mouseEnter(lunaRow);

    const lunaFlyout = screen.getByTestId("model-options-flyout");
    expect(within(lunaFlyout).getByText("Thinking effort")).toBeInTheDocument();
    expect(within(lunaFlyout).getByText("Context window")).toBeInTheDocument();
    const fastSwitch = within(lunaFlyout).getByTestId("speed-selector");
    expect(fastSwitch).toHaveAttribute("role", "switch");
    expect(fastSwitch).toHaveAttribute("aria-checked", "false");

    fireEvent.click(fastSwitch);
    expect(screen.getByTestId("model-switcher-popover")).toBeInTheDocument();
    expect(
      within(screen.getByTestId("model-options-flyout")).getByTestId("speed-selector"),
    ).toHaveAttribute("aria-checked", "true");
    expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("GPT-5.6-Luna");
    expect(
      screen.getByTestId("model-switcher-btn").querySelector('[data-provider-logo="openai"]'),
    ).not.toBeNull();
    const fastIndicator = screen.getByTestId("model-switcher-fast-indicator");
    expect(fastIndicator).toHaveTextContent("Fast");
    expect(fastIndicator.className).toContain("text-[var(--ds-success-text)]");
    expect(fastIndicator.querySelector("svg")).not.toBeNull();
    expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent(
      "ChatGPT · Personal",
    );
    expect(screen.getByTestId("context-usage-bar")).toHaveTextContent("/ 1.1M");

    fireEvent.click(
      within(screen.getByTestId("model-options-flyout")).getByTestId("effort-option-medium"),
    );
    expect(screen.queryByTestId("model-switcher-popover")).not.toBeInTheDocument();
    expect(screen.getByTestId("model-switcher-option-summary")).toHaveTextContent(/^Medium$/);
    expect(screen.getByTestId("model-switcher-btn")).not.toHaveTextContent("1.1M");

    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "Luna fast turn" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));
    await waitFor(() => {
      expect(sentInputs).toHaveLength(2);
    });
    expect(sentInputs[1]?.modelId).toBe("gpt-5.6-luna");
    expect(sentInputs[1]?.reasoningEffort).toBe("medium");
    expect(sentInputs[1]?.contextWindow).toBe(1_100_000);
    expect(sentInputs[1]?.speedMode).toBe("fast");

    const openaiApiId =
      store.getState().credentialAccounts?.apiKeys.find((acc) => acc.providerId === "openai")?.id ??
      "";
    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const miniRow = within(screen.getByTestId("model-switcher-popover")).getByTestId(
      `model-option-apiKey-openai-${openaiApiId}-gpt-4.1-mini`,
    );
    fireEvent.mouseEnter(miniRow);
    expect(screen.queryByTestId("model-options-flyout")).not.toBeInTheDocument();
    fireEvent.click(miniRow);

    expect(screen.queryByTestId("model-switcher-option-summary")).not.toBeInTheDocument();
    expect(screen.queryByTestId("model-switcher-fast-indicator")).not.toBeInTheDocument();
    expect(screen.getByTestId("context-usage-bar")).toHaveTextContent("/ 128k");

    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "Mini plain turn" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));
    await waitFor(() => {
      expect(sentInputs).toHaveLength(3);
    });
    expect(sentInputs[2]?.modelId).toBe("gpt-4.1-mini");
    expect(sentInputs[2]?.reasoningEffort).toBeNull();
    expect(sentInputs[2]?.contextWindow).toBeNull();
    expect(sentInputs[2]?.speedMode).toBeNull();

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    fireEvent.click(
      within(screen.getByTestId("model-switcher-popover")).getByTestId(
        `model-option-subscription-codex-app-server-${codexSubId}-gpt-5.6-luna`,
      ),
    );
    expect(screen.getByTestId("model-switcher-option-summary")).toHaveTextContent(/^Medium$/);
    expect(screen.getByTestId("model-switcher-fast-indicator")).toHaveTextContent("Fast");

    const grokSubId = "grok-default";
    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    fireEvent.click(
      within(screen.getByTestId("model-switcher-popover")).getByTestId(
        `model-option-subscription-grok-acp-${grokSubId}-grok-4.7`,
      ),
    );
    expect(screen.getByTestId("model-switcher-option-summary")).toHaveTextContent(/^High$/);
    expect(screen.getByTestId("model-switcher-btn")).not.toHaveTextContent("256k");
    expect(screen.queryByTestId("model-switcher-fast-indicator")).not.toBeInTheDocument();
    expect(screen.getByTestId("context-usage-bar")).toHaveTextContent("/ 256k");

    const input = screen.getByTestId("chat-input");
    fireEvent.change(input, { target: { value: "/" } });
    const slashMenu = screen.getByTestId("slash-command-menu");
    expect(within(slashMenu).queryByTestId("slash-command-item-fast")).not.toBeInTheDocument();
    expect(slashMenu).not.toHaveTextContent("/fast");
    expect(slashMenu).not.toHaveTextContent("[prompt]");

    fireEvent.change(input, { target: { value: "/fast" } });
    expect(screen.queryByTestId("slash-command-menu")).not.toBeInTheDocument();
    expect(screen.queryByTestId("composer-slash-highlight")).not.toBeInTheDocument();
  });

  it("curates large API catalogs via Settings Models search and switches while keeping ModelSwitcher search-free", async () => {
    const openrouterModels = Array.from({ length: 10 }, (_, idx) => ({
      providerId: "openrouter",
      modelId: idx === 7 ? "openai/gpt-5.6-luna" : `vendor/model-${idx}`,
      displayName: idx === 7 ? "GPT-5.6 Luna" : `Vendor Model ${idx}`,
      credentialKind: "apiKey" as const,
      contextWindow: idx === 7 ? 1_050_000 : 128_000,
      maxOutputTokens: 16_384,
      supportsToolCalling: true,
      supportsVision: true,
      reasoning: { type: "effort" as const, values: ["low", "medium", "high"] as const },
      pricing: null,
      contextTiers: [],
      speedTiers: [],
      modelTier: (idx === 7 ? "frontier" : "standard") as "frontier" | "standard",
    }));

    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "grok-build",
          binaryFound: true,
          binaryPath: "/usr/local/bin/grok",
          authenticated: true,
          accounts: [
            {
              id: "grok-default",
              runtimeId: "grok-build",
              label: "Personal",
              email: null,
              planType: "pro",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
          ],
        },
      ],
      providerKeys: {
        openrouter: "sk-or-test-key-1234567890",
      },
      catalogModels: [
        {
          providerId: "grok-acp",
          modelId: "grok-4.7",
          displayName: "Grok 4.7",
          credentialKind: "subscription",
          contextWindow: 500_000,
          maxOutputTokens: 32_768,
          supportsToolCalling: true,
          supportsVision: true,
          reasoning: { type: "effort", values: ["low", "high"] },
          pricing: null,
          contextTiers: [],
          speedTiers: [],
          modelTier: "frontier",
        },
        ...openrouterModels.map((m) => ({
          ...m,
          reasoning: { type: "effort" as const, values: [...m.reasoning.values] },
        })),
      ],
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("Grok 4.7");
    });

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const popover = screen.getByTestId("model-switcher-popover");
    expect(within(popover).queryByTestId("model-search-input")).not.toBeInTheDocument();
    expect(
      within(popover)
        .getAllByTestId("model-group-header")
        .map((h) => h.textContent),
    ).toEqual(["Grok Build · PersonalACP"]);

    fireEvent.click(within(popover).getByTestId("manage-models-settings-btn"));
    const settingsModal = await screen.findByTestId("settings-modal");
    const searchInput = await within(settingsModal).findByTestId("settings-models-search");
    expect(searchInput).toBeInTheDocument();

    fireEvent.change(searchInput, { target: { value: "5.6 luna" } });
    const lunaToggle = within(settingsModal).getByTestId(
      "model-visibility-toggle-apiKey::openrouter::openai/gpt-5.6-luna",
    );
    expect(lunaToggle).toHaveAttribute("role", "switch");
    expect(lunaToggle).toHaveAttribute("aria-checked", "false");

    fireEvent.click(lunaToggle);
    await waitFor(() => {
      expect(lunaToggle).toHaveAttribute("aria-checked", "true");
    });

    fireEvent.change(searchInput, { target: { value: "grok 4.7" } });
    const grokToggle = within(settingsModal).getByTestId(
      "model-visibility-toggle-subscription::grok-acp::grok-4.7",
    );
    expect(grokToggle).toHaveAttribute("aria-checked", "true");
    fireEvent.click(grokToggle);
    await waitFor(() => {
      expect(grokToggle).toHaveAttribute("aria-checked", "false");
    });

    fireEvent.click(within(settingsModal).getByRole("button", { name: "Close settings" }));

    await waitFor(() => {
      expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("GPT-5.6 Luna");
    });

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const updatedPopover = screen.getByTestId("model-switcher-popover");
    expect(
      within(updatedPopover)
        .getAllByTestId("model-group-header")
        .map((h) => h.textContent),
    ).toEqual(["OpenRouter #1API"]);
    const openrouterAccountId =
      store.getState().credentialAccounts?.apiKeys.find((acc) => acc.providerId === "openrouter")
        ?.id ?? "";
    expect(
      within(updatedPopover).getByTestId(
        `model-option-apiKey-openrouter-${openrouterAccountId}-openai/gpt-5.6-luna`,
      ),
    ).toBeInTheDocument();
  });
});

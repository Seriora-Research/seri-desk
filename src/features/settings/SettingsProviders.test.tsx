import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import type { SubscriptionStatus_Serialize } from "../../bindings/tauri";
import { createPreviewClient, type PreviewSeed } from "../../lib/ipc";
import { createAppStore } from "../../stores/appStore";

async function openSettingsSection(
  section: "providers" | "subscriptions" | "local",
  seed: PreviewSeed = {},
) {
  const client = createPreviewClient(seed);
  const store = createAppStore(client);
  render(<App store={store} />);

  await waitFor(() => {
    expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
  });

  fireEvent.click(screen.getByTestId("settings-btn"));
  const modal = screen.getByTestId("settings-modal");
  fireEvent.click(within(modal).getByTestId(`settings-nav-${section}`));

  if (section === "providers") {
    await waitFor(() => {
      expect(within(modal).getByTestId("provider-row-anthropic")).toBeInTheDocument();
    });
  } else if (section === "subscriptions") {
    await waitFor(() => {
      expect(within(modal).getByTestId("subscription-card-xai")).toBeInTheDocument();
    });
  } else {
    await waitFor(() => {
      expect(within(modal).getByTestId("local-models-settings")).toBeInTheDocument();
      expect(store.getState().localLoading).toBe(false);
    });
  }

  return { modal, client, store };
}

describe("Settings: Providers, Subscriptions & Local Models", () => {
  it("lists all 7 providers, tests & masks API keys, shows warnings/errors, shadows by subscription, and deletes keys", async () => {
    const { modal } = await openSettingsSection("providers", {
      grokSubscription: { connected: true, accountId: "grok_acct_99" },
      validateProviderKey: (_providerId, apiKey) => {
        if (apiKey === "sk-bad-key-1234567890") {
          return {
            ok: false,
            checked: true,
            warning: null,
            error: "Authentication failed (HTTP 401): invalid key",
          };
        }
        if (apiKey === "sk-warn-key-1234567890") {
          return {
            ok: true,
            checked: false,
            warning: "Rate limit exceeded; key saved without live probe.",
            error: null,
          };
        }
        return { ok: true, checked: true, warning: null, error: null };
      },
    });

    await waitFor(() => {
      expect(within(modal).getByTestId("provider-row-anthropic")).toBeInTheDocument();
    });

    for (const id of ["anthropic", "openai", "google", "xai", "groq", "openrouter", "vercel"]) {
      expect(within(modal).getByTestId(`provider-row-${id}`)).toBeInTheDocument();
    }

    const xaiRow = within(modal).getByTestId("provider-row-xai");
    expect(within(xaiRow).getByTestId("provider-shadowed-xai")).toHaveTextContent(
      "Covered by subscription",
    );

    const openrouterRow = within(modal).getByTestId("provider-row-openrouter");
    expect(within(openrouterRow).getByText("Aggregator")).toBeInTheDocument();

    const anthropicRow = within(modal).getByTestId("provider-row-anthropic");
    expect(within(anthropicRow).getByText("Native")).toBeInTheDocument();

    fireEvent.change(within(anthropicRow).getByTestId("provider-key-input-anthropic"), {
      target: { value: "sk-bad-key-1234567890" },
    });
    fireEvent.click(within(anthropicRow).getByTestId("provider-key-save-anthropic"));
    await waitFor(() => {
      expect(within(anthropicRow).getByTestId("provider-feedback-anthropic")).toHaveTextContent(
        "HTTP 401",
      );
    });
    expect(
      within(anthropicRow).queryByTestId("provider-masked-key-anthropic"),
    ).not.toBeInTheDocument();

    fireEvent.change(within(anthropicRow).getByTestId("provider-key-input-anthropic"), {
      target: { value: "sk-warn-key-1234567890" },
    });
    fireEvent.click(within(anthropicRow).getByTestId("provider-key-save-anthropic"));
    await waitFor(() => {
      expect(within(anthropicRow).getByTestId("provider-masked-key-anthropic")).toHaveTextContent(
        "sk-w...7890",
      );
      expect(within(anthropicRow).getByTestId("provider-feedback-anthropic")).toHaveTextContent(
        "Rate limit exceeded",
      );
    });

    fireEvent.click(within(anthropicRow).getByTestId("provider-key-delete-anthropic"));
    await waitFor(() => {
      expect(
        within(anthropicRow).queryByTestId("provider-masked-key-anthropic"),
      ).not.toBeInTheDocument();
    });

    fireEvent.change(within(openrouterRow).getByTestId("provider-key-input-openrouter"), {
      target: { value: "sk-or-v1-offline123456" },
    });
    fireEvent.click(within(openrouterRow).getByTestId("provider-key-save-offline-openrouter"));
    await waitFor(() => {
      expect(within(openrouterRow).getByTestId("provider-masked-key-openrouter")).toHaveTextContent(
        "sk-o...3456",
      );
    });
  });

  it("runs Grok Device Flow UI, imports & disconnects Codex auth, and updates advanced OAuth config", async () => {
    let resolveGrokPoll: ((status: SubscriptionStatus_Serialize) => void) | undefined;

    const { modal } = await openSettingsSection("subscriptions", {
      grokDeviceChallenge: {
        userCode: "XAI-9942",
        verificationUri: "https://auth.x.ai/device",
        verificationUriComplete: "https://auth.x.ai/device?user_code=XAI-9942",
        deviceCode: "dev-grok-1",
        intervalSecs: 1,
        expiresInSecs: 300,
      },
      completeGrokDeviceFlow: () =>
        new Promise<SubscriptionStatus_Serialize>((resolve) => {
          resolveGrokPoll = resolve;
        }),
      externalCodexAuth: {
        accountId: "chatgpt_acct_42",
        planType: "pro",
      },
    });

    await waitFor(() => {
      expect(within(modal).getByTestId("subscription-card-xai")).toBeInTheDocument();
      expect(within(modal).getByTestId("subscription-card-openai")).toBeInTheDocument();
    });

    const grokCard = within(modal).getByTestId("subscription-card-xai");
    expect(within(grokCard).getByTestId("grok-borrowed-warning")).toHaveTextContent(
      /Grok Build's OAuth client id/i,
    );

    fireEvent.click(within(grokCard).getByTestId("connect-grok-btn"));

    await waitFor(() => {
      expect(within(grokCard).getByTestId("grok-device-challenge")).toBeInTheDocument();
      expect(within(grokCard).getByTestId("grok-user-code")).toHaveTextContent("XAI-9942");
      expect(within(grokCard).getByTestId("grok-verification-link")).toHaveAttribute(
        "href",
        "https://auth.x.ai/device?user_code=XAI-9942",
      );
      expect(within(grokCard).getByTestId("cancel-grok-btn")).toBeInTheDocument();
    });

    resolveGrokPoll?.({
      providerId: "xai",
      connected: true,
      accountId: "xai_user_777",
      planType: null,
      expiresAtMs: Date.now() + 3_600_000,
      borrowedClientWarning: "Borrowed Grok client",
    });

    await waitFor(() => {
      expect(within(grokCard).getByTestId("subscription-status-xai")).toHaveTextContent(
        "Connected",
      );
      expect(within(grokCard).getByTestId("subscription-account-xai")).toHaveTextContent(
        "xai_user_777",
      );
    });

    const codexCard = within(modal).getByTestId("subscription-card-openai");
    expect(within(codexCard).getByTestId("codex-borrowed-warning")).toHaveTextContent(
      /Codex CLI's OAuth client id/i,
    );

    fireEvent.click(within(codexCard).getByTestId("import-codex-btn"));
    await waitFor(() => {
      expect(within(codexCard).getByTestId("subscription-status-openai")).toHaveTextContent(
        "Connected",
      );
      expect(within(codexCard).getByTestId("subscription-account-openai")).toHaveTextContent(
        "chatgpt_acct_42",
      );
      expect(within(codexCard).getByTestId("subscription-plan-openai")).toHaveTextContent("pro");
    });

    fireEvent.click(within(codexCard).getByTestId("disconnect-codex-btn"));
    await waitFor(() => {
      expect(within(codexCard).getByTestId("subscription-status-openai")).toHaveTextContent(
        "Disconnected",
      );
      expect(within(codexCard).getByTestId("codex-feedback")).toHaveTextContent(
        /auth\.json was not modified/i,
      );
    });

    fireEvent.click(within(grokCard).getByTestId("grok-advanced-toggle"));
    fireEvent.change(within(grokCard).getByLabelText("Grok client version"), {
      target: { value: "2.1.0" },
    });
    fireEvent.click(within(grokCard).getByTestId("grok-config-save"));
    await waitFor(() => {
      expect(within(grokCard).getByTestId("grok-feedback")).toHaveTextContent(
        "Grok OAuth config updated.",
      );
    });
  });

  it("adds Ollama preset and custom endpoint, renders discovery metadata, and saves & resets model overrides", async () => {
    const { modal, client } = await openSettingsSection("local", {
      localDiscoveries: {
        ollama: {
          status: "online",
          latencyMs: 14,
          models: [
            {
              providerId: "local-ollama",
              modelId: "qwen2.5-coder:14b",
              displayName: "qwen2.5-coder:14b",
              credentialKind: "local",
              contextWindow: 32_768,
              maxOutputTokens: 8_192,
              supportsToolCalling: true,
              supportsVision: false,
              reasoning: { type: "none" },
              pricing: null,
            },
          ],
        },
        custom: {
          status: "offline",
          latencyMs: null,
          error: "connection refused",
          models: [],
        },
      },
    });

    await waitFor(() => {
      expect(within(modal).getByTestId("local-preset-ollama")).toBeInTheDocument();
    });

    fireEvent.click(within(modal).getByTestId("local-preset-ollama"));

    await waitFor(() => {
      expect(within(modal).getByText("qwen2.5-coder:14b")).toBeInTheDocument();
    });

    expect(within(modal).getByText("Online · 14 ms")).toBeInTheDocument();
    expect(within(modal).getByText("Local · $0")).toBeInTheDocument();
    expect(within(modal).getByText("32k ctx")).toBeInTheDocument();
    expect(within(modal).getByText("Tools")).toBeInTheDocument();
    expect(within(modal).queryByText("Vision")).not.toBeInTheDocument();

    fireEvent.click(
      within(modal).getByRole("button", { name: "Override metadata for qwen2.5-coder:14b" }),
    );
    fireEvent.change(within(modal).getByLabelText("Context window"), {
      target: { value: "131072" },
    });
    fireEvent.change(within(modal).getByLabelText("Max output tokens"), {
      target: { value: "16384" },
    });
    fireEvent.change(within(modal).getByLabelText("Vision"), {
      target: { value: "true" },
    });
    fireEvent.change(within(modal).getByLabelText("Reasoning wire format"), {
      target: { value: "openAiReasoningEffort" },
    });
    fireEvent.click(within(modal).getByTestId("local-override-save"));

    await waitFor(() => {
      expect(within(modal).getByText("128k ctx")).toBeInTheDocument();
      expect(within(modal).getByText("Vision")).toBeInTheDocument();
      expect(within(modal).getByText("Reasoning")).toBeInTheDocument();
      expect(within(modal).getByText("Overridden")).toBeInTheDocument();
    });

    fireEvent.click(
      within(modal).getByRole("button", { name: "Override metadata for qwen2.5-coder:14b" }),
    );
    fireEvent.click(within(modal).getByTestId("local-override-reset"));

    await waitFor(() => {
      expect(within(modal).getByText("32k ctx")).toBeInTheDocument();
      expect(within(modal).queryByText("Overridden")).not.toBeInTheDocument();
    });

    fireEvent.click(within(modal).getByTestId("local-custom-toggle"));
    fireEvent.change(within(modal).getByTestId("local-custom-name"), {
      target: { value: "LAN vLLM" },
    });
    fireEvent.change(within(modal).getByTestId("local-custom-url"), {
      target: { value: "http://192.168.1.50:8000/v1" },
    });
    fireEvent.change(within(modal).getByTestId("local-custom-api-key"), {
      target: { value: "vllm-lan-token-123456" },
    });
    fireEvent.click(within(modal).getByTestId("local-custom-submit"));

    await waitFor(() => {
      expect(within(modal).getByText("LAN vLLM")).toBeInTheDocument();
      expect(within(modal).getByText("http://192.168.1.50:8000/v1")).toBeInTheDocument();
      expect(within(modal).getByText("Offline")).toBeInTheDocument();
    });

    const endpoints = await client.listLocalEndpoints();
    expect(endpoints).toHaveLength(2);
  });

  it("configures web search providers and subagent per-role model routing", async () => {
    const { modal, client } = await openSettingsSection("providers");

    const webSearchCard = await within(modal).findByTestId("web-search-settings");
    const providerSelect = within(webSearchCard).getByTestId("web-search-provider-select");
    expect(providerSelect).toHaveValue("duckduckgo");

    fireEvent.change(providerSelect, { target: { value: "tavily" } });
    fireEvent.change(within(webSearchCard).getByTestId("web-search-key-input"), {
      target: { value: "tvly-test-key-123456" },
    });
    fireEvent.click(within(webSearchCard).getByTestId("web-search-save-btn"));

    await waitFor(() => {
      expect(within(webSearchCard).getByTestId("web-search-feedback")).toHaveTextContent(
        "Web search provider saved.",
      );
      expect(within(webSearchCard).getByText("Key stored in Keychain")).toBeInTheDocument();
    });
    expect(await client.getWebSearchConfig()).toEqual({
      provider: "tavily",
      searxngUrl: null,
      hasTavilyKey: true,
      hasBraveKey: false,
    });

    fireEvent.change(providerSelect, { target: { value: "searxng" } });
    fireEvent.change(within(webSearchCard).getByTestId("web-search-searxng-input"), {
      target: { value: "https://search.example.com/" },
    });
    fireEvent.click(within(webSearchCard).getByTestId("web-search-save-btn"));

    await waitFor(async () => {
      expect(await client.getWebSearchConfig()).toEqual({
        provider: "searxng",
        searxngUrl: "https://search.example.com",
        hasTavilyKey: true,
        hasBraveKey: false,
      });
    });

    const routesCard = within(modal).getByTestId("subagent-routes-settings");
    const exploreSelect = within(routesCard).getByTestId("subagent-route-explore");
    const planSelect = within(routesCard).getByTestId("subagent-route-plan");

    fireEvent.change(exploreSelect, { target: { value: "anthropic/claude-sonnet-4-5" } });
    fireEvent.change(planSelect, { target: { value: "openai/gpt-4.1" } });
    fireEvent.click(within(routesCard).getByTestId("subagent-routes-save-btn"));

    await waitFor(() => {
      expect(within(routesCard).getByTestId("subagent-routes-feedback")).toHaveTextContent(
        "Subagent role routes saved.",
      );
    });
    expect(await client.getSubagentRoleRoutes()).toEqual({
      routes: [
        { role: "explore", modelSpec: "anthropic/claude-sonnet-4-5" },
        { role: "plan", modelSpec: "openai/gpt-4.1" },
      ],
    });
  });
});

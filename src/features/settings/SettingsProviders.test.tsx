import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import type { SubscriptionStatus_Serialize } from "../../bindings/tauri";
import { createPreviewClient, type PreviewSeed } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

async function openSettingsSection(
  section: "providers" | "subscriptions" | "local" | "search-routing",
  seed: PreviewSeed = {},
) {
  const client = createPreviewClient(seed);
  const store = createAppStore(client);
  render(<App store={store} />);

  await waitFor(() => {
    expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
  });

  fireEvent.click(screen.getByTestId("settings-btn"));
  const modal = await screen.findByTestId("settings-modal");

  if (section === "search-routing") {
    fireEvent.click(within(modal).getByTestId("settings-nav-extensions"));
    fireEvent.click(await within(modal).findByTestId("extensions-subtab-search-routing"));
    await waitFor(() => {
      expect(within(modal).getByTestId("web-search-settings")).toBeInTheDocument();
    });
    return { modal, client, store };
  }

  fireEvent.click(within(modal).getByTestId("settings-nav-models"));

  if (section === "providers") {
    await waitFor(() => {
      expect(within(modal).getByTestId("add-api-key-card")).toBeInTheDocument();
    });
  } else if (section === "subscriptions") {
    await waitFor(() => {
      expect(within(modal).getByTestId("add-subscription-card")).toBeInTheDocument();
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
  it("adds 3 API keys for the same provider via selector, tests, renames, switches active, and deletes without removing siblings", async () => {
    const { modal, store } = await openSettingsSection("providers", {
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

    const addCard = within(modal).getByTestId("add-api-key-card");
    const providerSelect = within(addCard).getByTestId("api-key-provider-select");
    const optionValues = Array.from((providerSelect as HTMLSelectElement).options).map(
      (opt) => opt.value,
    );
    expect(optionValues).toEqual([
      "anthropic",
      "openai",
      "google",
      "xai",
      "groq",
      "openrouter",
      "vercel",
    ]);

    fireEvent.change(providerSelect, { target: { value: "xai" } });
    expect(within(addCard).getByTestId("provider-shadowed-xai")).toHaveTextContent(
      "Subscription also connected",
    );

    fireEvent.change(providerSelect, { target: { value: "openrouter" } });
    expect(within(addCard).getByTestId("api-key-provider-base-url")).toHaveTextContent(
      "https://openrouter.ai/api/v1",
    );

    fireEvent.change(within(addCard).getByTestId("api-key-secret-input"), {
      target: { value: "sk-bad-key-1234567890" },
    });
    fireEvent.click(within(addCard).getByTestId("api-key-test-save-btn"));
    await waitFor(() => {
      expect(within(addCard).getByTestId("add-api-key-feedback")).toHaveTextContent("HTTP 401");
    });
    expect(store.getState().credentialAccounts?.apiKeys ?? []).toHaveLength(0);

    fireEvent.change(within(addCard).getByTestId("api-key-label-input"), {
      target: { value: "Production" },
    });
    fireEvent.change(within(addCard).getByTestId("api-key-secret-input"), {
      target: { value: "sk-warn-key-1234567890" },
    });
    fireEvent.click(within(addCard).getByTestId("api-key-test-save-btn"));
    await waitFor(() => {
      expect(within(addCard).getByTestId("add-api-key-feedback")).toHaveTextContent(
        "Rate limit exceeded",
      );
      expect(store.getState().credentialAccounts?.apiKeys ?? []).toHaveLength(1);
    });

    fireEvent.change(within(addCard).getByTestId("api-key-label-input"), {
      target: { value: "Staging" },
    });
    fireEvent.change(within(addCard).getByTestId("api-key-secret-input"), {
      target: { value: "sk-or-v1-staging123456" },
    });
    fireEvent.click(within(addCard).getByTestId("api-key-save-btn"));
    await waitFor(() => {
      expect(store.getState().credentialAccounts?.apiKeys ?? []).toHaveLength(2);
    });

    fireEvent.change(within(addCard).getByTestId("api-key-secret-input"), {
      target: { value: "sk-or-v1-sandbox987654" },
    });
    fireEvent.click(within(addCard).getByTestId("api-key-save-btn"));
    await waitFor(() => {
      expect(store.getState().credentialAccounts?.apiKeys ?? []).toHaveLength(3);
    });

    const list = within(modal).getByTestId("connected-api-keys-list");
    expect(within(list).getByText("Connected API Keys (3)")).toBeInTheDocument();

    const accounts = store.getState().credentialAccounts?.apiKeys ?? [];
    const prod = accounts.find((a) => a.label === "Production");
    const staging = accounts.find((a) => a.label === "Staging");
    const autoThird = accounts.find((a) => a.label !== "Production" && a.label !== "Staging");
    if (!prod || !staging || !autoThird) {
      throw new Error("Expected 3 OpenRouter API key accounts.");
    }
    expect(prod.isDefault).toBe(true);
    expect(staging.isDefault).toBe(false);
    expect(autoThird.label).toBe("OpenRouter #1");

    const stagingCard = within(list).getByTestId(`api-key-account-${staging.id}`);
    expect(within(stagingCard).getByTestId(`api-key-masked-${staging.id}`)).toHaveTextContent(
      "sk-o...3456",
    );

    fireEvent.click(within(stagingCard).getByTestId(`rename-account-${staging.id}`));
    fireEvent.change(within(stagingCard).getByTestId(`rename-account-input-${staging.id}`), {
      target: { value: "Client Alpha" },
    });
    fireEvent.click(within(stagingCard).getByTestId(`rename-account-save-${staging.id}`));
    await waitFor(() => {
      expect(within(stagingCard).getByTestId(`account-label-${staging.id}`)).toHaveTextContent(
        "Client Alpha",
      );
    });

    fireEvent.click(within(stagingCard).getByTestId(`set-default-account-${staging.id}`));
    await waitFor(() => {
      expect(
        within(stagingCard).getByTestId(`default-account-badge-${staging.id}`),
      ).toHaveTextContent("Active");
    });

    fireEvent.click(within(stagingCard).getByTestId(`test-api-key-${staging.id}`));
    await waitFor(() => {
      expect(within(stagingCard).getByTestId(`api-key-feedback-${staging.id}`)).toHaveTextContent(
        "Live key probe succeeded.",
      );
    });

    const prodCard = within(list).getByTestId(`api-key-account-${prod.id}`);
    fireEvent.click(within(prodCard).getByTestId(`delete-account-${prod.id}`));
    expect(within(prodCard).getByText("Removes saved API key.")).toBeInTheDocument();
    expect(within(list).getByText("Connected API Keys (3)")).toBeInTheDocument();

    fireEvent.keyDown(within(prodCard).getByTestId(`confirm-delete-account-${prod.id}`), {
      key: "Escape",
    });
    expect(screen.getByTestId("settings-modal")).toBeInTheDocument();
    expect(within(prodCard).getByTestId(`delete-account-${prod.id}`)).toBeInTheDocument();

    fireEvent.click(within(prodCard).getByTestId(`delete-account-${prod.id}`));
    fireEvent.click(within(prodCard).getByTestId(`confirm-delete-account-${prod.id}`));
    await waitFor(() => {
      expect(within(list).getByText("Connected API Keys (2)")).toBeInTheDocument();
      expect(within(list).queryByTestId(`api-key-account-${prod.id}`)).not.toBeInTheDocument();
      expect(within(list).getByTestId(`api-key-account-${staging.id}`)).toBeInTheDocument();
      expect(within(list).getByTestId(`api-key-account-${autoThird.id}`)).toBeInTheDocument();
    });
  });

  it("connects multiple ChatGPT and Grok subscriptions via selector, switches active, renames, reconnects, disconnects one, and hides raw OAuth config fields", async () => {
    let resolveGrokPoll: ((status: SubscriptionStatus_Serialize) => void) | undefined;

    const { modal, store } = await openSettingsSection("subscriptions", {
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

    const addCard = within(modal).getByTestId("add-subscription-card");
    const serviceSelect = within(addCard).getByTestId("subscription-service-select");
    expect(serviceSelect).toHaveValue("openai");

    fireEvent.change(within(addCard).getByTestId("subscription-label-input"), {
      target: { value: "Work" },
    });
    fireEvent.click(within(addCard).getByTestId("connect-subscription-btn"));
    await waitFor(() => {
      expect(store.getState().credentialAccounts?.subscriptions ?? []).toHaveLength(1);
    });

    fireEvent.change(within(addCard).getByTestId("subscription-label-input"), {
      target: { value: "Personal" },
    });
    fireEvent.click(within(addCard).getByTestId("import-codex-auth-btn"));
    await waitFor(() => {
      expect(store.getState().credentialAccounts?.subscriptions ?? []).toHaveLength(2);
    });

    fireEvent.change(serviceSelect, { target: { value: "xai" } });
    fireEvent.change(within(addCard).getByTestId("subscription-label-input"), {
      target: { value: "Research" },
    });
    fireEvent.click(within(addCard).getByTestId("connect-subscription-btn"));

    await waitFor(() => {
      expect(within(addCard).getByTestId("grok-device-challenge")).toBeInTheDocument();
      expect(within(addCard).getByTestId("grok-user-code")).toHaveTextContent("XAI-9942");
      expect(within(addCard).getByTestId("grok-verification-link")).toHaveAttribute(
        "href",
        "https://auth.x.ai/device?user_code=XAI-9942",
      );
      expect(within(addCard).getByTestId("cancel-subscription-btn")).toBeInTheDocument();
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
      expect(store.getState().credentialAccounts?.subscriptions ?? []).toHaveLength(3);
    });

    const list = within(modal).getByTestId("connected-subscriptions-list");
    expect(within(list).getByText("Connected Subscriptions (3)")).toBeInTheDocument();

    const subs = store.getState().credentialAccounts?.subscriptions ?? [];
    const workSub = subs.find((s) => s.label === "Work");
    const personalSub = subs.find((s) => s.label === "Personal");
    const grokSub = subs.find((s) => s.label === "Research");
    if (!workSub || !personalSub || !grokSub) {
      throw new Error("Expected 3 subscription accounts.");
    }

    expect(workSub.isDefault).toBe(true);
    expect(personalSub.isDefault).toBe(false);
    expect(grokSub.isDefault).toBe(true);

    const personalCard = within(list).getByTestId(`subscription-account-${personalSub.id}`);
    expect(personalCard).toHaveTextContent("chatgpt_acct_42");
    expect(personalCard).toHaveTextContent("pro");

    fireEvent.click(within(personalCard).getByTestId(`set-default-account-${personalSub.id}`));
    await waitFor(() => {
      expect(
        within(personalCard).getByTestId(`default-account-badge-${personalSub.id}`),
      ).toHaveTextContent("Active");
    });

    fireEvent.click(within(personalCard).getByTestId(`rename-account-${personalSub.id}`));
    fireEvent.change(within(personalCard).getByTestId(`rename-account-input-${personalSub.id}`), {
      target: { value: "Home Pro" },
    });
    fireEvent.click(within(personalCard).getByTestId(`rename-account-save-${personalSub.id}`));
    await waitFor(() => {
      expect(within(personalCard).getByTestId(`account-label-${personalSub.id}`)).toHaveTextContent(
        "Home Pro",
      );
    });

    const workCard = within(list).getByTestId(`subscription-account-${workSub.id}`);
    fireEvent.click(within(workCard).getByTestId(`reconnect-subscription-${workSub.id}`));
    await waitFor(() => {
      expect(within(addCard).getByTestId("subscription-feedback")).toHaveTextContent(
        'Reconnected ChatGPT subscription "Work".',
      );
    });
    expect(store.getState().credentialAccounts?.subscriptions ?? []).toHaveLength(3);

    fireEvent.click(within(workCard).getByTestId(`delete-account-${workSub.id}`));
    expect(within(workCard).getByText("Removes saved tokens.")).toBeInTheDocument();
    expect(within(list).getByText("Connected Subscriptions (3)")).toBeInTheDocument();
    fireEvent.click(within(workCard).getByTestId(`confirm-delete-account-${workSub.id}`));
    await waitFor(() => {
      expect(within(list).getByText("Connected Subscriptions (2)")).toBeInTheDocument();
      expect(
        within(list).queryByTestId(`subscription-account-${workSub.id}`),
      ).not.toBeInTheDocument();
      expect(
        within(list).getByTestId(`subscription-account-${personalSub.id}`),
      ).toBeInTheDocument();
      expect(within(list).getByTestId(`subscription-account-${grokSub.id}`)).toBeInTheDocument();
      expect(within(addCard).getByTestId("subscription-feedback")).toHaveTextContent(
        /auth\.json was not modified/i,
      );
    });

    // Raw OAuth client/issuer/version config inputs are removed from the GUI.
    expect(within(addCard).queryByTestId("subscription-advanced-toggle")).not.toBeInTheDocument();
    expect(within(addCard).queryByLabelText("Grok client version")).not.toBeInTheDocument();
    expect(within(addCard).queryByLabelText("ChatGPT client ID")).not.toBeInTheDocument();
    expect(within(addCard).queryByTestId("subscription-config-save")).not.toBeInTheDocument();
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
              contextTiers: [],
              speedTiers: [],
              modelTier: "local-small",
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

    const localSection = within(modal).getByTestId("local-models-settings");
    expect(within(localSection).getByText("Online · 14 ms")).toBeInTheDocument();
    expect(within(localSection).getByText("Local · $0")).toBeInTheDocument();
    expect(within(localSection).getByText("32k ctx")).toBeInTheDocument();
    expect(within(localSection).getByText("Tools")).toBeInTheDocument();
    expect(within(localSection).queryByText("Vision")).not.toBeInTheDocument();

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

    const customEndpoint = endpoints.find((ep) => ep.name === "LAN vLLM");
    if (!customEndpoint) {
      throw new Error("Expected custom endpoint LAN vLLM");
    }
    const customCard = within(modal).getByTestId(`local-endpoint-${customEndpoint.id}`);
    fireEvent.click(within(customCard).getByTestId(`local-delete-${customEndpoint.id}`));
    expect(within(customCard).getByText("Removes endpoint.")).toBeInTheDocument();
    expect(await client.listLocalEndpoints()).toHaveLength(2);
    fireEvent.click(within(customCard).getByTestId(`confirm-local-delete-${customEndpoint.id}`));
    await waitFor(async () => {
      expect(
        within(modal).queryByTestId(`local-endpoint-${customEndpoint.id}`),
      ).not.toBeInTheDocument();
      expect(await client.listLocalEndpoints()).toHaveLength(1);
    });
  });

  it("configures web search providers and subagent per-role model routing under Extensions & Tools", async () => {
    const { modal, client } = await openSettingsSection("search-routing");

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

    fireEvent.change(providerSelect, { target: { value: "tavily" } });
    fireEvent.click(within(webSearchCard).getByTestId("web-search-clear-key-btn"));
    expect(within(webSearchCard).getByText("Removes saved key.")).toBeInTheDocument();
    expect((await client.getWebSearchConfig()).hasTavilyKey).toBe(true);
    fireEvent.click(within(webSearchCard).getByTestId("confirm-web-search-clear-key-btn"));
    await waitFor(async () => {
      expect((await client.getWebSearchConfig()).hasTavilyKey).toBe(false);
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

  it("manages Google Antigravity (ACP) runtime status, custom path, login, and surfaces models in ModelSwitcher", async () => {
    const { modal } = await openSettingsSection("subscriptions", {
      providerKeys: { google: "AIzaSyExampleKey1234567890" },
    });

    const acpSection = await within(modal).findByTestId("antigravity-acp-section");
    await waitFor(() => {
      expect(within(acpSection).getByTestId("acp-status-badge")).toHaveTextContent("CLI not found");
    });
    expect(within(acpSection).getByTestId("acp-install-hint")).toHaveTextContent("agy acp --login");
    expect(within(acpSection).getByTestId("acp-login-btn")).toBeDisabled();

    fireEvent.click(within(acpSection).getByTestId("acp-binary-path-toggle"));
    fireEvent.change(within(acpSection).getByTestId("acp-binary-path-input"), {
      target: { value: "/usr/local/bin/agy" },
    });
    fireEvent.click(within(acpSection).getByTestId("acp-binary-path-save"));

    await waitFor(() => {
      expect(within(acpSection).getByTestId("acp-status-badge")).toHaveTextContent(
        "Sign in required",
      );
    });
    expect(within(acpSection).getByTestId("acp-login-btn")).not.toBeDisabled();

    fireEvent.click(within(acpSection).getByTestId("acp-login-btn"));
    await waitFor(() => {
      expect(within(acpSection).getByTestId("acp-status-badge")).toHaveTextContent("Connected");
      expect(within(acpSection).getByTestId("acp-feedback")).toHaveTextContent("Loaded 1 model(s)");
    });

    // Close Settings and verify Antigravity ACP model appears distinctly in ModelSwitcher
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("settings-modal")).not.toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const switcherMenu = await screen.findByTestId("model-switcher-popover");
    expect(within(switcherMenu).getByText("Google Antigravity")).toBeInTheDocument();
    expect(within(switcherMenu).getByText("ACP")).toBeInTheDocument();
    const acpOption = within(switcherMenu).getByTestId(
      "model-option-subscription-antigravity-acp-gemini-3.1-pro",
    );
    expect(acpOption.querySelector('[data-provider-logo="antigravity-acp"]')).not.toBeNull();
  });
});

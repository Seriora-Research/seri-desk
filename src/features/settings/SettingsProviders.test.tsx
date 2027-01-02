import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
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
    fireEvent.click(await within(modal).findByTestId("models-subtab-api-keys"));
    await waitFor(() => {
      expect(within(modal).getByTestId("add-api-key-card")).toBeInTheDocument();
    });
  } else if (section === "subscriptions") {
    await waitFor(() => {
      expect(within(modal).getByTestId("subscriptions-settings")).toBeInTheDocument();
      expect(store.getState().externalRuntimes.length).toBeGreaterThan(0);
    });
  } else {
    fireEvent.click(await within(modal).findByTestId("models-subtab-local"));
    await waitFor(() => {
      expect(within(modal).getByTestId("local-models-settings")).toBeInTheDocument();
      expect(store.getState().localLoading).toBe(false);
    });
  }

  return { modal, client, store };
}

describe("Settings: Providers, Subscriptions & Local Models", () => {
  it("lists all built-in API key providers and shows their base URL", async () => {
    const { modal } = await openSettingsSection("providers");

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

    fireEvent.change(providerSelect, { target: { value: "openrouter" } });
    expect(within(addCard).getByTestId("api-key-provider-base-url")).toHaveTextContent(
      "https://openrouter.ai/api/v1",
    );
  });

  it("auto-detects API key provider via Smart Paste and lets the user switch Focused Tabs cleanly", async () => {
    const { modal } = await openSettingsSection("providers", {
      providerKeys: { openai: "sk-demo-existing-1234567890" },
    });
    const addCard = within(modal).getByTestId("add-api-key-card");
    const secretInput = within(addCard).getByTestId("api-key-secret-input");
    const providerSelect = within(addCard).getByTestId("api-key-provider-select");

    fireEvent.change(secretInput, { target: { value: "xai-demo-secret-123456" } });
    expect(providerSelect).toHaveValue("xai");
    expect(within(addCard).getByTestId("smart-paste-detected")).toHaveTextContent("Detected: xAI");

    fireEvent.change(secretInput, { target: { value: "sk-or-v1-demo-secret-999999" } });
    expect(providerSelect).toHaveValue("openrouter");
    expect(within(addCard).getByTestId("smart-paste-detected")).toHaveTextContent(
      "Detected: OpenRouter",
    );

    fireEvent.change(secretInput, { target: { value: "gsk_demo_secret_888888" } });
    expect(providerSelect).toHaveValue("groq");
    expect(within(addCard).getByTestId("smart-paste-detected")).toHaveTextContent("Detected: Groq");

    // Switching tabs renders each Focused Tab cleanly without stacking all sections.
    fireEvent.click(within(modal).getByTestId("models-subtab-subscriptions"));
    expect(within(modal).getByTestId("subscriptions-settings")).toBeInTheDocument();
    expect(within(modal).queryByTestId("add-api-key-card")).not.toBeInTheDocument();

    fireEvent.click(within(modal).getByTestId("models-subtab-local"));
    expect(within(modal).getByTestId("local-models-settings")).toBeInTheDocument();
    expect(within(modal).queryByTestId("subscriptions-settings")).not.toBeInTheDocument();

    fireEvent.click(within(modal).getByTestId("models-subtab-catalog"));
    expect(await within(modal).findByTestId("settings-models-search")).toBeInTheDocument();
  });

  it("handles API key validation errors, warnings, multi-key save, rename, active switch, and delete without removing siblings", async () => {
    const { modal, store } = await openSettingsSection("providers", {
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
    fireEvent.change(providerSelect, { target: { value: "openrouter" } });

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

  it("connects official ChatGPT Codex App-Server, Antigravity, Claude CLI, and Custom ACP runtimes via collapsible drawer and surfaces them in ModelSwitcher", async () => {
    const { modal, store } = await openSettingsSection("subscriptions", {
      providerKeys: { google: "AIzaSyExampleKey1234567890" },
    });

    // When no official CLIs are installed, the primary list shows a clean empty hint and
    // uninstalled CLIs are neatly collapsed in the secondary drawer.
    expect(await within(modal).findByTestId("active-external-runtimes-empty")).toBeInTheDocument();
    const drawerToggle = within(modal).getByTestId("available-official-clis-toggle");
    expect(drawerToggle).toHaveTextContent("Add another official CLI · 8 available");
    expect(within(modal).queryByTestId("available-official-clis-list")).not.toBeInTheDocument();

    fireEvent.click(drawerToggle);
    const availableList = await within(modal).findByTestId("available-official-clis-list");
    expect(
      within(availableList).getByTestId("available-runtime-row-gemini-cli"),
    ).toBeInTheDocument();
    expect(within(availableList).getByTestId("available-runtime-row-kiro")).toBeInTheDocument();
    expect(
      within(availableList).getByTestId("available-runtime-row-qwen-code"),
    ).toBeInTheDocument();
    expect(within(availableList).getByTestId("available-runtime-row-opencode")).toBeInTheDocument();
    expect(
      within(availableList).getByTestId("available-runtime-row-claude-cli"),
    ).toBeInTheDocument();

    // Set binary path for Codex -> promotes it into Active & Detected.
    fireEvent.click(within(availableList).getByTestId("available-set-path-codex"));
    expect(within(availableList).getByTestId("runtime-install-hint-codex")).toHaveTextContent(
      "@openai/codex",
    );
    fireEvent.change(within(availableList).getByTestId("runtime-binary-input-codex"), {
      target: { value: "/usr/local/bin/codex" },
    });
    fireEvent.click(within(availableList).getByTestId("runtime-binary-save-codex"));

    const codexSection = await within(modal).findByTestId("external-runtime-codex");
    await waitFor(() => {
      expect(within(codexSection).getByTestId("runtime-status-codex")).toHaveTextContent(
        "Sign in required",
      );
    });

    fireEvent.click(within(codexSection).getByTestId("runtime-login-codex-default"));
    await waitFor(() => {
      expect(within(codexSection).getByTestId("runtime-status-codex")).toHaveTextContent(
        "Connected",
      );
      expect(within(codexSection).getByTestId("runtime-feedback-codex")).toHaveTextContent(
        "Loaded 1 model(s)",
      );
    });

    // Add a second isolated ChatGPT account ("Work"), sign in, set default, rename.
    fireEvent.click(within(codexSection).getByTestId("runtime-add-account-toggle-codex"));
    fireEvent.change(within(codexSection).getByTestId("runtime-add-account-input-codex"), {
      target: { value: "Work" },
    });
    fireEvent.click(within(codexSection).getByTestId("runtime-add-account-submit-codex"));

    await waitFor(() => {
      const codexRt = store.getState().externalRuntimes.find((r) => r.runtimeId === "codex");
      expect(codexRt?.accounts).toHaveLength(2);
    });
    const workAcc = store
      .getState()
      .externalRuntimes.find((r) => r.runtimeId === "codex")
      ?.accounts.find((a) => a.label === "Work");
    if (!workAcc) {
      throw new Error("Expected Work account on Codex runtime");
    }

    fireEvent.click(within(codexSection).getByTestId(`runtime-login-codex-${workAcc.id}`));
    await waitFor(() => {
      const updated = store
        .getState()
        .externalRuntimes.find((r) => r.runtimeId === "codex")
        ?.accounts.find((a) => a.id === workAcc.id);
      expect(updated?.authenticated).toBe(true);
    });

    fireEvent.click(within(codexSection).getByTestId(`runtime-set-default-codex-${workAcc.id}`));
    await waitFor(() => {
      expect(
        within(codexSection).getByTestId(`runtime-default-badge-codex-${workAcc.id}`),
      ).toHaveTextContent("Default");
    });

    fireEvent.click(within(codexSection).getByTestId(`rename-account-codex-${workAcc.id}`));
    fireEvent.change(within(codexSection).getByTestId(`rename-account-input-codex-${workAcc.id}`), {
      target: { value: "Team Pro" },
    });
    fireEvent.click(within(codexSection).getByTestId(`rename-account-save-codex-${workAcc.id}`));
    await waitFor(() => {
      expect(
        within(codexSection).getByTestId(`account-label-codex-${workAcc.id}`),
      ).toHaveTextContent("Team Pro");
    });

    // Promote Google Antigravity (single-machine login: no Add account button).
    fireEvent.click(within(modal).getByTestId("available-set-path-antigravity"));
    fireEvent.change(within(modal).getByTestId("runtime-binary-input-antigravity"), {
      target: { value: "/usr/local/bin/agy" },
    });
    fireEvent.click(within(modal).getByTestId("runtime-binary-save-antigravity"));

    const agySection = await within(modal).findByTestId("external-runtime-antigravity");
    expect(
      within(agySection).queryByTestId("runtime-add-account-toggle-antigravity"),
    ).not.toBeInTheDocument();
    await waitFor(() => {
      expect(within(agySection).getByTestId("runtime-status-antigravity")).toHaveTextContent(
        "Sign in required",
      );
    });
    fireEvent.click(within(agySection).getByTestId("runtime-login-antigravity-default"));
    await waitFor(() => {
      expect(within(agySection).getByTestId("runtime-status-antigravity")).toHaveTextContent(
        "Connected",
      );
    });

    // Promote Claude Code (CLI) and verify the Anthropic ToS legal gate notice & commercial CTA.
    fireEvent.click(within(modal).getByTestId("available-set-path-claude-cli"));
    fireEvent.change(within(modal).getByTestId("runtime-binary-input-claude-cli"), {
      target: { value: "/usr/local/bin/claude" },
    });
    fireEvent.click(within(modal).getByTestId("runtime-binary-save-claude-cli"));

    const claudeSection = await within(modal).findByTestId("external-runtime-claude-cli");
    expect(within(claudeSection).getByTestId("runtime-legal-notice-claude-cli")).toHaveTextContent(
      "Anthropic Terms of Service",
    );
    expect(within(claudeSection).getByTestId("runtime-login-claude-cli-default")).toHaveTextContent(
      "Verify commercial auth",
    );

    // Register a Custom ACP Agent via handshake test + save.
    fireEvent.click(within(modal).getByTestId("add-custom-acp-toggle"));
    fireEvent.change(within(modal).getByTestId("custom-acp-name-input"), {
      target: { value: "Goose" },
    });
    fireEvent.change(within(modal).getByTestId("custom-acp-command-input"), {
      target: { value: "/usr/local/bin/goose" },
    });
    fireEvent.change(within(modal).getByTestId("custom-acp-env-input"), {
      target: { value: "GOOSE_HOME" },
    });
    fireEvent.click(within(modal).getByTestId("custom-acp-test-btn"));
    await waitFor(() => {
      expect(within(modal).getByTestId("custom-acp-handshake-result")).toHaveTextContent(
        "ACP handshake succeeded",
      );
    });
    fireEvent.click(within(modal).getByTestId("custom-acp-save-btn"));
    const gooseSection = await within(modal).findByTestId("external-runtime-custom-acp:goose");
    expect(
      within(gooseSection).getByTestId("runtime-add-account-toggle-custom-acp:goose"),
    ).toBeInTheDocument();

    // Close Settings and verify both Codex accounts and Antigravity appear distinctly in ModelSwitcher.
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("settings-modal")).not.toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("model-switcher-btn"));
    const switcherMenu = await screen.findByTestId("model-switcher-popover");
    expect(within(switcherMenu).getByText("ChatGPT · Personal")).toBeInTheDocument();
    expect(within(switcherMenu).getByText("ChatGPT · Team Pro")).toBeInTheDocument();
    expect(within(switcherMenu).getByText("Google Antigravity")).toBeInTheDocument();
    const acpOption = within(switcherMenu).getByTestId(
      "model-option-subscription-antigravity-acp-gemini-3.1-pro",
    );
    expect(acpOption.querySelector('[data-provider-logo="antigravity-acp"]')).not.toBeNull();
    const codexOption = within(switcherMenu).getByTestId(
      `model-option-subscription-codex-app-server-${workAcc.id}-gpt-5.4`,
    );
    expect(codexOption.querySelector('[data-provider-logo="openai"]')).not.toBeNull();
  });

  it("disconnects the sole configured subscription account and blocks chatting when no accounts remain", async () => {
    const { modal, store } = await openSettingsSection("subscriptions");

    // Expand uninstalled official CLIs and connect ONLY Google Antigravity (no API keys, no local models).
    fireEvent.click(within(modal).getByTestId("available-official-clis-toggle"));
    fireEvent.click(within(modal).getByTestId("available-set-path-antigravity"));
    fireEvent.change(within(modal).getByTestId("runtime-binary-input-antigravity"), {
      target: { value: "/usr/local/bin/agy" },
    });
    fireEvent.click(within(modal).getByTestId("runtime-binary-save-antigravity"));

    const agySection = await within(modal).findByTestId("external-runtime-antigravity");
    // Before signing in, the sole unauthenticated system account has no disconnect button.
    expect(
      within(agySection).queryByTestId("runtime-remove-antigravity-default"),
    ).not.toBeInTheDocument();

    fireEvent.click(within(agySection).getByTestId("runtime-login-antigravity-default"));
    await waitFor(() => {
      expect(within(agySection).getByTestId("runtime-status-antigravity")).toHaveTextContent(
        "Connected",
      );
      expect(store.getState().selectedModel?.providerId).toBe("antigravity-acp");
    });

    // Once connected, the disconnect button is available even on a single-account runtime.
    fireEvent.click(within(agySection).getByTestId("runtime-remove-antigravity-default"));
    expect(
      within(agySection).getByText("Disconnects from Seri (keeps local CLI files)."),
    ).toBeInTheDocument();
    fireEvent.click(within(agySection).getByTestId("confirm-runtime-remove-antigravity-default"));

    await waitFor(() => {
      expect(within(agySection).getByTestId("runtime-status-antigravity")).toHaveTextContent(
        "Sign in required",
      );
      expect(within(agySection).getByTestId("runtime-feedback-antigravity")).toHaveTextContent(
        'Disconnected "Default" from Google Antigravity.',
      );
      expect(store.getState().selectedModel).toBeNull();
    });

    // Close Settings and confirm chat composer blocks sending when 0 accounts remain.
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("settings-modal")).not.toBeInTheDocument();
    });

    const input = screen.getByTestId("chat-input") as HTMLTextAreaElement;
    expect(input.placeholder).toContain("Configure a model in Settings to start chatting");
    fireEvent.change(input, { target: { value: "Try sending with zero accounts" } });
    expect(screen.getByTestId("chat-send-btn")).toBeDisabled();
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
});

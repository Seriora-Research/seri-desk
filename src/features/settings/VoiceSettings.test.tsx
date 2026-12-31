import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import type { VoiceDownloadProgressEvent_Serialize } from "../../bindings/tauri";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

afterEach(() => {
  cleanup();
});

describe("VoiceSettings & Command Palette integration", () => {
  it("navigates via Extensions & Tools -> Voice and Command Palette, and finds Voice via Settings search", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    // Open via Command Palette ("Voice Input Settings")
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const palette = await screen.findByTestId("command-palette");
    fireEvent.change(within(palette).getByTestId("command-palette-input"), {
      target: { value: "Voice Input" },
    });
    fireEvent.click(within(palette).getByTestId("command-palette-item-action-voice-settings"));

    const modal = await screen.findByTestId("settings-modal");
    expect(await within(modal).findByTestId("voice-settings")).toBeInTheDocument();

    // Settings search matches "whisper" to Extensions & Tools
    const searchInput = within(modal).getByTestId("settings-search-input");
    fireEvent.change(searchInput, { target: { value: "whisper" } });
    expect(within(modal).getByTestId("settings-nav-extensions")).toBeInTheDocument();
    expect(within(modal).queryByTestId("settings-nav-general")).not.toBeInTheDocument();
  });

  it("downloads, cancels, unloads, and deletes Local Whisper models with live progress", async () => {
    let finishTiny!: () => void;
    let pushTinyProgress!: (event: VoiceDownloadProgressEvent_Serialize) => void;
    let cancelBaseResolve!: () => void;

    const client = createPreviewClient({
      voiceInstalledModels: ["large-v3-turbo-q"],
      voiceLoadedModel: "large-v3-turbo-q",
      onDownloadVoiceModel: (model, emitProgress, signal) => {
        if (model === "tiny-q8") {
          pushTinyProgress = emitProgress;
          emitProgress({
            stage: "downloading",
            model: "tiny-q8",
            downloadedBytes: 20_000_000,
            totalBytes: 44_324_067,
            percent: 45,
          });
          return new Promise<void>((resolve) => {
            finishTiny = resolve;
          });
        }
        emitProgress({
          stage: "downloading",
          model,
          downloadedBytes: 10_000_000,
          totalBytes: 292_886_385,
          percent: 12,
        });
        return new Promise<void>((resolve) => {
          cancelBaseResolve = resolve;
          signal.addEventListener("abort", () => resolve());
        });
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-extensions"));
    fireEvent.click(await within(modal).findByTestId("extensions-subtab-voice"));

    expect(await screen.findByTestId("voice-settings")).toBeInTheDocument();
    expect(screen.getByTestId("voice-local-model-tiny-q8")).toHaveTextContent("Recommended");
    expect(screen.getByTestId("voice-local-model-large-v3-turbo-q")).toHaveTextContent(
      "Loaded in RAM",
    );

    // Unload loaded model from RAM
    fireEvent.click(screen.getByTestId("voice-unload-model-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("voice-local-model-large-v3-turbo-q")).not.toHaveTextContent(
        "Loaded in RAM",
      );
    });

    // Download Tiny (Q8) with live progress bar
    fireEvent.click(screen.getByTestId("voice-download-model-tiny-q8"));
    const progress = await screen.findByTestId("voice-download-progress-tiny-q8");
    expect(progress).toHaveTextContent("45%");

    act(() => {
      pushTinyProgress({ stage: "verifying", model: "tiny-q8" });
    });
    expect(screen.getByTestId("voice-download-progress-tiny-q8")).toHaveTextContent("Verifying");

    await act(async () => {
      finishTiny();
    });
    await waitFor(() => {
      expect(screen.getByTestId("voice-local-model-tiny-q8")).toHaveTextContent("Installed");
      expect(screen.getByTestId("voice-readiness-badge")).toHaveTextContent("Ready");
    });

    // Start Base download then cancel mid-flight
    fireEvent.click(screen.getByTestId("voice-download-model-base"));
    expect(await screen.findByTestId("voice-download-progress-base")).toHaveTextContent("12%");
    fireEvent.click(screen.getByTestId("voice-cancel-download-base"));
    await act(async () => {
      cancelBaseResolve();
    });
    await waitFor(() => {
      expect(screen.queryByTestId("voice-download-progress-base")).not.toBeInTheDocument();
      expect(screen.getByTestId("voice-download-model-base")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("voice-delete-model-tiny-q8"));
    expect(screen.getByText("Deletes downloaded model.")).toBeInTheDocument();
    expect(screen.getByTestId("voice-local-model-tiny-q8")).toHaveTextContent("Installed");
    fireEvent.click(screen.getByTestId("confirm-voice-delete-model-tiny-q8"));
    await waitFor(() => {
      expect(screen.getByTestId("voice-download-model-tiny-q8")).toBeInTheDocument();
      expect(screen.getByTestId("voice-readiness-badge")).toHaveTextContent("Setup needed");
    });
  });

  it("enforces BYOK-only readiness for OpenAI API and persists Custom OpenAI-Compat Keychain key, device, language, prompt, and toggles", async () => {
    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "codex",
          binaryFound: true,
          binaryPath: "/usr/local/bin/codex",
          authenticated: true,
          accounts: [
            {
              id: "default",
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
      voiceInstalledModels: ["tiny-q8"],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-extensions"));
    fireEvent.click(await within(modal).findByTestId("extensions-subtab-voice"));

    expect(await screen.findByTestId("voice-settings")).toBeInTheDocument();

    // Selecting OpenAI API while only ChatGPT subscription is connected reports Missing key
    const providerSelect = screen.getByTestId("voice-provider-select");
    fireEvent.change(providerSelect, { target: { value: "open-ai-api" } });
    expect(screen.getByTestId("voice-byok-status")).toHaveTextContent("No OpenAI API key");
    expect(screen.getByTestId("voice-open-models-btn")).toBeInTheDocument();

    // Switch to Custom OpenAI-Compatible Endpoint + save URL, model, Keychain key, mic, language, and vocabulary hint
    fireEvent.change(providerSelect, { target: { value: "custom-open-ai-compat" } });
    fireEvent.change(screen.getByTestId("voice-custom-base-url-input"), {
      target: { value: "http://127.0.0.1:8080/v1" },
    });
    fireEvent.change(screen.getByTestId("voice-api-model-input"), {
      target: { value: "faster-whisper-large-v3" },
    });
    fireEvent.change(screen.getByTestId("voice-custom-api-key-input"), {
      target: { value: "stt-secret-key-999" },
    });
    fireEvent.change(screen.getByTestId("voice-device-select"), {
      target: { value: "usb-mic" },
    });
    fireEvent.change(screen.getByTestId("voice-language-select"), {
      target: { value: "es" },
    });
    fireEvent.change(screen.getByTestId("voice-initial-prompt-input"), {
      target: { value: "Seri, Rust, Tauri" },
    });

    fireEvent.click(screen.getByTestId("voice-save-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("voice-settings-feedback")).toHaveTextContent(
        "Voice settings saved.",
      );
      expect(screen.getByTestId("voice-custom-key-saved-badge")).toHaveTextContent(
        "Key saved in OS Keychain",
      );
      expect(screen.getByTestId("voice-readiness-badge")).toHaveTextContent(
        "Ready · Custom STT · 127.0.0.1:8080",
      );
    });
    // Password input clears after saving to OS Keychain
    expect(screen.getByTestId("voice-custom-api-key-input")).toHaveValue("");

    const persisted = await client.getVoiceConfig();
    expect(persisted.config.provider).toBe("custom-open-ai-compat");
    expect(persisted.config.inputDeviceId).toBe("usb-mic");
    expect(persisted.config.language).toBe("es");
    expect(persisted.config.initialPrompt).toBe("Seri, Rust, Tauri");
    expect(persisted.hasCustomApiKey).toBe(true);

    fireEvent.click(screen.getByTestId("voice-custom-key-clear-btn"));
    expect(screen.getByText("Removes saved key.")).toBeInTheDocument();
    expect(screen.getByTestId("voice-custom-key-saved-badge")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("confirm-voice-custom-key-clear-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("voice-custom-key-saved-badge")).not.toBeInTheDocument();
    });
    expect((await client.getVoiceConfig()).hasCustomApiKey).toBe(false);

    // Toggle auto-send ON and voice shortcut OFF
    fireEvent.click(screen.getByTestId("voice-autosend-toggle"));
    await waitFor(() => {
      expect(screen.getByTestId("voice-autosend-toggle")).toHaveAttribute("aria-checked", "true");
    });

    fireEvent.click(screen.getByTestId("voice-shortcut-toggle"));
    await waitFor(() => {
      expect(screen.getByTestId("voice-shortcut-toggle")).toHaveAttribute("aria-checked", "false");
    });

    // Disabling voice hides the composer mic button
    fireEvent.click(screen.getByTestId("voice-enabled-toggle"));
    await waitFor(() => {
      expect(screen.getByTestId("voice-enabled-toggle")).toHaveAttribute("aria-checked", "false");
    });
    fireEvent.click(within(modal).getByLabelText("Close settings"));
    await waitFor(() => {
      expect(screen.queryByTestId("chat-voice-btn")).not.toBeInTheDocument();
    });
  });
});

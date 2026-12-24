import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type {
  VoiceDownloadProgressEvent_Serialize,
  VoiceSessionEvent_Serialize,
  VoiceTranscriptionResult_Serialize,
} from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";
import { formatVoiceDuration, spliceTranscriptAtRange } from "./useComposerVoice";

let mockCanvasCtx: {
  setTransform: ReturnType<typeof vi.fn>;
  clearRect: ReturnType<typeof vi.fn>;
  fillRect: ReturnType<typeof vi.fn>;
  beginPath: ReturnType<typeof vi.fn>;
  roundRect: ReturnType<typeof vi.fn>;
  fill: ReturnType<typeof vi.fn>;
  fillStyle: string;
};

beforeEach(() => {
  mockCanvasCtx = {
    setTransform: vi.fn(),
    clearRect: vi.fn(),
    fillRect: vi.fn(),
    beginPath: vi.fn(),
    roundRect: vi.fn(),
    fill: vi.fn(),
    fillStyle: "",
  };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
    () => mockCanvasCtx as unknown as CanvasRenderingContext2D,
  );
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function configuredModelSeed() {
  return {
    providerKeys: {
      anthropic: "sk-ant-test-key-1234567890",
    },
    sessions: [
      {
        id: "sess-a",
        projectId: GENERAL_PROJECT_ID,
        parentSessionId: null,
        forkFromSeq: null,
        title: "Session A",
        modelProvider: null,
        modelId: null,
        credentialKind: null,
        reasoningEffort: null,
        createdAtMs: 2_000,
        updatedAtMs: 2_000,
      },
      {
        id: "sess-b",
        projectId: GENERAL_PROJECT_ID,
        parentSessionId: null,
        forkFromSeq: null,
        title: "Session B",
        modelProvider: null,
        modelId: null,
        credentialKind: null,
        reasoningEffort: null,
        createdAtMs: 1_000,
        updatedAtMs: 1_000,
      },
    ],
  };
}

describe("voice composer helpers", () => {
  it("splices transcripts with smart spacing around words and punctuation", () => {
    expect(spliceTranscriptAtRange("", { start: 0, end: 0 }, "  hello world  ")).toEqual({
      nextText: "hello world",
      caretPos: 11,
    });
    expect(spliceTranscriptAtRange("Fixnow", { start: 3, end: 3 }, "the tests")).toEqual({
      nextText: "Fix the tests now",
      caretPos: 13,
    });
    expect(spliceTranscriptAtRange("Check this.", { start: 10, end: 10 }, "now")).toEqual({
      nextText: "Check this now.",
      caretPos: 14,
    });
    expect(spliceTranscriptAtRange("Replace old text", { start: 8, end: 11 }, "new")).toEqual({
      nextText: "Replace new text",
      caretPos: 11,
    });
  });

  it("formats elapsed voice durations as M:SS", () => {
    expect(formatVoiceDuration(0)).toBe("0:00");
    expect(formatVoiceDuration(9_400)).toBe("0:09");
    expect(formatVoiceDuration(65_000)).toBe("1:05");
  });
});

describe("ChatComposer Voice Input", () => {
  it("records via mic button, renders waveform/silence/nearLimit cues, and splices transcript at cursor", async () => {
    let voiceBus:
      | {
          emitSessionEvent: (event: VoiceSessionEvent_Serialize) => void;
          emitDownloadProgress: (event: VoiceDownloadProgressEvent_Serialize) => void;
        }
      | undefined;

    const client = createPreviewClient({
      ...configuredModelSeed(),
      voiceInstalledModels: ["tiny-q8"],
      voiceTranscriptText: "cargo test",
      onVoiceEventBusReady: (bus) => {
        voiceBus = bus;
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const input = (await screen.findByTestId("chat-input")) as HTMLTextAreaElement;
    await waitFor(() => {
      expect(screen.getByTestId("chat-voice-btn")).toBeInTheDocument();
    });

    fireEvent.change(input, { target: { value: "Runnow" } });
    input.setSelectionRange(3, 3);

    fireEvent.click(screen.getByTestId("chat-voice-btn"));

    const voiceBar = await screen.findByTestId("composer-voice-bar");
    await waitFor(() => {
      expect(voiceBar).toHaveAttribute("data-voice-phase", "recording");
    });
    expect(screen.getByTestId("voice-waveform-canvas")).toBeInTheDocument();
    expect(mockCanvasCtx.roundRect).toHaveBeenCalledTimes(28);
    expect(input).toHaveAttribute("readonly");

    const sessionState = await client.getVoiceSessionState();
    expect(sessionState.state).toBe("recording");
    if (sessionState.state !== "recording") throw new Error("expected recording");

    act(() => {
      voiceBus?.emitSessionEvent({
        type: "level",
        recordingId: sessionState.recordingId,
        rms: 0.001,
        peak: 0.002,
        elapsedMs: 2600,
        nearLimit: false,
      });
    });
    expect(await screen.findByTestId("voice-silent-warning")).toHaveTextContent(
      "No audio detected",
    );

    act(() => {
      voiceBus?.emitSessionEvent({
        type: "level",
        recordingId: sessionState.recordingId,
        rms: 0.15,
        peak: 0.25,
        elapsedMs: 3100,
        nearLimit: true,
      });
    });
    await waitFor(() => {
      expect(screen.queryByTestId("voice-silent-warning")).not.toBeInTheDocument();
      expect(screen.getByTestId("voice-elapsed-timer").className).toContain("--ds-warning-text");
    });

    fireEvent.click(screen.getByTestId("voice-finish-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();
      expect(input).toHaveValue("Run cargo test now");
    });
  });

  it("supports Ctrl+Shift+M tap-toggle vs >=400ms push-to-talk hold and ignores IME/repeat/modal", async () => {
    let nowMs = 10_000;
    vi.spyOn(Date, "now").mockImplementation(() => nowMs);

    const client = createPreviewClient({
      ...configuredModelSeed(),
      voiceInstalledModels: ["tiny-q8"],
      voiceTranscriptText: "hola mundo",
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const input = await screen.findByTestId("chat-input");
    await waitFor(() => {
      expect(screen.getByTestId("chat-voice-btn")).toBeInTheDocument();
    });

    // Ignored during IME composition and key repeat
    fireEvent.keyDown(window, { key: "M", ctrlKey: true, shiftKey: true, isComposing: true });
    expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: "M", ctrlKey: true, shiftKey: true, repeat: true });
    expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();

    // Ignored while Settings modal is open
    act(() => {
      store.getState().openSettings("general");
    });
    fireEvent.keyDown(window, { key: "M", ctrlKey: true, shiftKey: true });
    expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();
    act(() => {
      store.getState().closeSettings();
    });

    // Tap (< 400ms) toggles recording ON and stays recording on keyup
    fireEvent.keyDown(window, { key: "M", ctrlKey: true, shiftKey: true });
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "recording",
      );
    });
    nowMs += 150;
    fireEvent.keyUp(window, { key: "M" });
    expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
      "data-voice-phase",
      "recording",
    );

    // Second tap toggles OFF and transcribes
    nowMs += 200;
    fireEvent.keyDown(window, { key: "M", ctrlKey: true, shiftKey: true });
    await waitFor(() => {
      expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();
      expect(input).toHaveValue("hola mundo");
    });

    // Hold (>= 400ms) acts as push-to-talk and stops on keyup
    fireEvent.change(input, { target: { value: "" } });
    fireEvent.keyDown(window, { key: "M", ctrlKey: true, shiftKey: true });
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "recording",
      );
    });
    nowMs += 550;
    fireEvent.keyUp(window, { key: "M" });
    await waitFor(() => {
      expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();
      expect(input).toHaveValue("hola mundo");
    });
  });

  it("cancels recording on Escape without bubbling and cancels on session switch", async () => {
    const cancelSpy = vi.fn().mockResolvedValue(true);
    const client = createPreviewClient({
      ...configuredModelSeed(),
      voiceInstalledModels: ["tiny-q8"],
      onCancelVoiceRecording: cancelSpy,
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-voice-btn")).toBeInTheDocument();
    });

    const bubbleSpy = vi.fn();
    window.addEventListener("keydown", bubbleSpy);

    fireEvent.click(screen.getByTestId("chat-voice-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "recording",
      );
    });

    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();
    });
    expect(cancelSpy).toHaveBeenCalledTimes(1);
    expect(bubbleSpy).not.toHaveBeenCalled();
    window.removeEventListener("keydown", bubbleSpy);

    // Start recording again, then switch sessions -> auto-cancels with notice
    fireEvent.click(screen.getByTestId("chat-voice-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "recording",
      );
    });

    await act(async () => {
      await store.getState().selectSession("sess-b");
    });

    await waitFor(() => {
      expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();
      expect(screen.getByTestId("composer-mail-sent-notice")).toHaveTextContent(
        "Voice recording cancelled",
      );
    });
    expect(cancelSpy).toHaveBeenCalledTimes(2);
  });

  it("keeps transcript scoped when switching sessions during transcription", async () => {
    let resolveStop!: (result: VoiceTranscriptionResult_Serialize) => void;
    const client = createPreviewClient({
      ...configuredModelSeed(),
      voiceInstalledModels: ["tiny-q8"],
      onStopVoiceRecording: () =>
        new Promise((resolve) => {
          resolveStop = resolve;
        }),
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const input = await screen.findByTestId("chat-input");
    await waitFor(() => {
      expect(screen.getByTestId("chat-voice-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("chat-voice-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "recording",
      );
    });

    fireEvent.click(screen.getByTestId("voice-finish-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "transcribing",
      );
    });

    await act(async () => {
      await store.getState().selectSession("sess-b");
    });

    await act(async () => {
      resolveStop({
        recordingId: "voice-rec-1",
        text: "Only for session A",
        detectedLanguage: "en",
        provider: "local-whisper",
        routeLabel: "Local · Whisper Tiny (Q8)",
        modelId: "tiny-q8",
        audioDurationMs: 900,
        processingMs: 120,
        wasSilence: false,
        salvagedDisconnect: false,
      });
    });

    await waitFor(() => {
      expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();
    });
    expect(input).toHaveValue("");
  });

  it("auto-sends when enabled, respects Shift+Enter insert-only, and downgrades cleanly while turnActive", async () => {
    let releaseTurn: (() => void) | undefined;
    const sentPrompts: string[] = [];

    const client = createPreviewClient({
      ...configuredModelSeed(),
      voiceInstalledModels: ["tiny-q8"],
      voiceConfig: { autoSend: true },
      voiceTranscriptText: "Ship voice input",
      sendChatResponder: async (input) => {
        sentPrompts.push(input.text);
        await new Promise<void>((resolve) => {
          releaseTurn = resolve;
        });
        return { assistantText: "Done!" };
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const input = await screen.findByTestId("chat-input");
    await waitFor(() => {
      expect(store.getState().selectedModel).not.toBeNull();
      expect(screen.getByTestId("chat-voice-btn")).toBeInTheDocument();
    });

    // Shift+Enter while recording forces insert-only even when autoSend is true
    fireEvent.click(screen.getByTestId("chat-voice-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("voice-finish-btn")).toHaveTextContent("Send");
    });
    fireEvent.keyDown(window, { key: "Enter", shiftKey: true });
    await waitFor(() => {
      expect(input).toHaveValue("Ship voice input");
    });
    expect(sentPrompts).toHaveLength(0);

    // Normal Enter auto-sends and starts an active turn
    fireEvent.change(input, { target: { value: "" } });
    fireEvent.click(screen.getByTestId("chat-voice-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "recording",
      );
    });
    fireEvent.keyDown(window, { key: "Enter" });
    await waitFor(() => {
      expect(sentPrompts).toEqual(["Ship voice input"]);
      expect(screen.getByTestId("chat-stop-btn")).toBeInTheDocument();
    });

    // While turnActive === true, mic stays usable, Stop stays visible, and autoSend downgrades to draft insert
    expect(screen.getByTestId("chat-voice-btn")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("chat-voice-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "recording",
      );
      expect(screen.getByTestId("chat-stop-btn")).toBeInTheDocument();
      expect(screen.getByTestId("voice-finish-btn")).toHaveTextContent("Done");
    });

    fireEvent.click(screen.getByTestId("voice-finish-btn"));
    await waitFor(() => {
      expect(input).toHaveValue("Ship voice input");
    });
    expect(sentPrompts).toEqual(["Ship voice input"]);

    await act(async () => {
      releaseTurn?.();
    });
    await waitFor(() => {
      expect(screen.queryByTestId("chat-stop-btn")).not.toBeInTheDocument();
    });
  });

  it("shows 1-click Whisper Tiny inline download on model-not-installed and transitions to ready", async () => {
    let finishDownload!: () => void;
    let pushProgress!: (event: VoiceDownloadProgressEvent_Serialize) => void;

    const client = createPreviewClient({
      ...configuredModelSeed(),
      voiceInstalledModels: [],
      onDownloadVoiceModel: (_model, emitProgress) => {
        pushProgress = emitProgress;
        emitProgress({
          stage: "downloading",
          model: "tiny-q8",
          downloadedBytes: 15_000_000,
          totalBytes: 44_324_067,
          percent: 34,
        });
        return new Promise<void>((resolve) => {
          finishDownload = resolve;
        });
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-voice-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("chat-voice-btn"));

    const errorBar = await screen.findByTestId("voice-inline-error");
    expect(errorBar).toHaveTextContent("Local Whisper model not downloaded yet");
    expect(screen.getByTestId("voice-download-starter-btn")).toHaveTextContent(
      "Download Whisper Tiny (44 MB)",
    );
    expect(screen.getByTestId("voice-open-settings-btn")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("voice-download-starter-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("voice-inline-download-progress")).toBeInTheDocument();
      expect(screen.getByTestId("voice-inline-error")).toHaveTextContent("34%");
    });

    act(() => {
      pushProgress({
        stage: "downloading",
        model: "tiny-q8",
        downloadedBytes: 38_000_000,
        totalBytes: 44_324_067,
        percent: 86,
      });
    });
    expect(screen.getByTestId("voice-inline-error")).toHaveTextContent("86%");

    await act(async () => {
      finishDownload();
    });

    await waitFor(() => {
      expect(screen.queryByTestId("voice-inline-error")).not.toBeInTheDocument();
      expect(screen.getByTestId("composer-mail-sent-notice")).toHaveTextContent(
        "Whisper Tiny ready",
      );
    });

    // Clicking mic now immediately enters recording
    fireEvent.click(screen.getByTestId("chat-voice-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "recording",
      );
    });
  });

  it("shows actionable missing-api-key error linking to Voice Settings and supports dismiss", async () => {
    const client = createPreviewClient({
      ...configuredModelSeed(),
      voiceConfig: { provider: "open-ai-api" },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-voice-btn")).toBeInTheDocument();
      expect(store.getState().voiceConfig?.config.provider).toBe("open-ai-api");
    });

    fireEvent.click(screen.getByTestId("chat-voice-btn"));

    const errorBar = await screen.findByTestId("voice-inline-error");
    expect(errorBar).toHaveAttribute("data-error-code", "missing-api-key");
    expect(errorBar).toHaveTextContent(/OpenAI API requires an API key/i);

    fireEvent.click(screen.getByTestId("voice-open-settings-btn"));
    expect(await screen.findByTestId("voice-settings")).toBeInTheDocument();

    fireEvent.click(screen.getByLabelText("Close settings"));
    fireEvent.click(screen.getByTestId("voice-error-dismiss-btn"));
    expect(screen.queryByTestId("voice-inline-error")).not.toBeInTheDocument();
  });

  it("auto-finishes and transcribes when receiving auto-stopped-max-duration event", async () => {
    let voiceBus:
      | {
          emitSessionEvent: (event: VoiceSessionEvent_Serialize) => void;
          emitDownloadProgress: (event: VoiceDownloadProgressEvent_Serialize) => void;
        }
      | undefined;

    const client = createPreviewClient({
      ...configuredModelSeed(),
      voiceInstalledModels: ["tiny-q8"],
      voiceTranscriptText: "auto capped transcript",
      onVoiceEventBusReady: (bus) => {
        voiceBus = bus;
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const input = await screen.findByTestId("chat-input");
    await waitFor(() => {
      expect(screen.getByTestId("chat-voice-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("chat-voice-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("composer-voice-bar")).toHaveAttribute(
        "data-voice-phase",
        "recording",
      );
    });

    const sessionState = await client.getVoiceSessionState();
    if (sessionState.state !== "recording") throw new Error("expected recording");

    await act(async () => {
      voiceBus?.emitSessionEvent({
        type: "auto-stopped-max-duration",
        recordingId: sessionState.recordingId,
        durationMs: 120_000,
      });
    });

    await waitFor(() => {
      expect(screen.queryByTestId("composer-voice-bar")).not.toBeInTheDocument();
      expect(input).toHaveValue("auto capped transcript");
    });
  });
});

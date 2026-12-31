import { afterEach, describe, expect, it, vi } from "vitest";
import type { ModeProgressEvent_Deserialize } from "../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../lib/ipc";
import { createPreviewClient } from "../lib/previewClient";
import { createAppStore, getLiveStreamStore } from "./appStore";

function createConfiguredPreviewSeed() {
  return {
    externalRuntimes: [
      {
        runtimeId: "grok-build",
        binaryFound: true,
        binaryPath: "/usr/local/bin/grok",
        authenticated: true,
        accounts: [
          {
            id: "default",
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
  };
}

describe("useLiveStreamStore isolation and atomic lifecycle", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("flushes 60Hz streaming text/reasoning/tool deltas with ZERO useAppStore subscriber notifications and clears live state before committing transcript", async () => {
    const rafCallbacks: FrameRequestCallback[] = [];
    vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation((cb: FrameRequestCallback) => {
      rafCallbacks.push(cb);
      return rafCallbacks.length;
    });
    vi.spyOn(globalThis, "cancelAnimationFrame").mockImplementation(() => {});

    let emitBatch: (() => void) | undefined;
    let finishTurn: (() => void) | undefined;

    const client = createPreviewClient({
      ...createConfiguredPreviewSeed(),
      sendChatResponder: async (_input, onEvent) => {
        await new Promise<void>((resolve) => {
          emitBatch = resolve;
        });

        for (let i = 0; i < 60; i += 1) {
          onEvent({ type: "reasoning-delta", text: `r${i} ` });
          onEvent({ type: "text-delta", text: `tok${i} ` });
          const frame = rafCallbacks.splice(0, rafCallbacks.length);
          for (const cb of frame) {
            cb(16 * (i + 1));
          }
        }

        onEvent({
          type: "tool-call",
          callId: "call-live-1",
          name: "read_file",
          argumentsJson: '{"path":"README.md"}',
        });
        onEvent({
          type: "tool-result",
          callId: "call-live-1",
          name: "read_file",
          outputPreview: "ok",
          isError: false,
        });

        await new Promise<void>((resolve) => {
          finishTurn = resolve;
        });

        onEvent({
          type: "done",
          reason: "no-tool-call",
          totalUsage: {
            inputTokens: 10,
            outputTokens: 60,
            cacheReadTokens: 0,
            cacheWriteTokens: 0,
          },
          totalCost: { amountUsd: 0.001, status: "actual", source: "provider" },
        });
        return { assistantText: "Final committed answer" };
      },
    });

    const store = createAppStore(client);
    const liveStore = getLiveStreamStore(store);
    await store.getState().bootstrap();
    const session = await store.getState().createSession("Stream test");
    if (!session) throw new Error("Expected session");

    const sendPromise = store.getState().sendMessage("Stream 60 frames");

    await vi.waitFor(() => {
      expect(emitBatch).toBeDefined();
      expect(store.getState().activeStreamingSessionIds[session.id]).toBe(true);
    });

    let appStoreNotificationsDuringStream = 0;
    let liveStoreNotificationsDuringStream = 0;
    let liveWasClearedBeforeTranscriptCommit: boolean | null = null;

    const unsubApp = store.subscribe((next, prev) => {
      appStoreNotificationsDuringStream += 1;
      const committed =
        next.transcriptsBySession[session.id] !== prev.transcriptsBySession[session.id];
      if (committed) {
        const liveSnap = liveStore.getState().streamingBySession[session.id];
        liveWasClearedBeforeTranscriptCommit =
          !liveSnap?.turnActive && (liveSnap?.text ?? "") === "";
      }
    });
    const unsubLive = liveStore.subscribe(() => {
      liveStoreNotificationsDuringStream += 1;
    });

    emitBatch?.();
    await vi.waitFor(() => {
      expect(finishTurn).toBeDefined();
    });

    expect(appStoreNotificationsDuringStream).toBe(0);
    expect(liveStoreNotificationsDuringStream).toBeGreaterThanOrEqual(60);
    expect(liveStore.getState().streamingBySession[session.id]?.text).toContain("tok59 ");
    expect(liveStore.getState().streamingBySession[session.id]?.reasoning).toContain("r59 ");
    expect(liveStore.getState().toolEventsBySession[session.id]?.[0]?.status).toBe("ok");

    finishTurn?.();
    await sendPromise;

    unsubApp();
    unsubLive();

    expect(liveWasClearedBeforeTranscriptCommit).toBe(true);
    expect(store.getState().activeStreamingSessionIds[session.id]).toBeUndefined();
    expect(liveStore.getState().streamingBySession[session.id]?.turnActive).toBe(false);
    expect(liveStore.getState().streamingBySession[session.id]?.text).toBe("");
    expect(liveStore.getState().toolEventsBySession[session.id]).toEqual([]);
  });

  it("routes background deltas and live mode progress exclusively to liveStreamStore and cleans up atomically on clearSessionLiveState, deleteSession, and reset", async () => {
    const rafCallbacks: FrameRequestCallback[] = [];
    vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation((cb: FrameRequestCallback) => {
      rafCallbacks.push(cb);
      return rafCallbacks.length;
    });
    vi.spyOn(globalThis, "cancelAnimationFrame").mockImplementation(() => {});

    const client = createPreviewClient();
    const store = createAppStore(client);
    const liveStore = getLiveStreamStore(store);
    await store.getState().bootstrap();

    const s1 = await store.getState().createSession("Session One");
    const s2 = await store.getState().createSession("Session Two");
    if (!s1 || !s2) throw new Error("Expected sessions");

    expect(store.getState().sessionsById[s1.id]?.title).toBe("Session One");
    expect(store.getState().sessionsById[s2.id]?.title).toBe("Session Two");

    store.getState().handleSessionStateChanged({
      sessionId: s1.id,
      projectId: GENERAL_PROJECT_ID,
      agentState: "working",
      unreadMailCount: 0,
      updatedAtMs: s1.updatedAtMs,
    });
    expect(store.getState().activeStreamingSessionIds[s1.id]).toBe(true);

    let appNotifications = 0;
    const unsubApp = store.subscribe(() => {
      appNotifications += 1;
    });

    for (let i = 0; i < 10; i += 1) {
      store.getState().handleBackgroundTurnEvent({
        sessionId: s1.id,
        projectId: GENERAL_PROJECT_ID,
        event: { type: "text-delta", text: `chunk-${i} ` },
      });
      const frame = rafCallbacks.splice(0, rafCallbacks.length);
      for (const cb of frame) cb(16 * (i + 1));
    }

    const persistentTick: ModeProgressEvent_Deserialize = {
      modeId: "persistent",
      runId: "run-p-1",
      phase: "working",
      isolation: "overlay-cow",
      lanes: [],
      summary: "Editing src/app.ts",
    };
    store.getState().handleModeProgressEvent(persistentTick);

    expect(appNotifications).toBe(0);
    expect(liveStore.getState().streamingBySession[s1.id]?.text).toContain("chunk-9 ");
    expect(liveStore.getState().persistentLiveBySession[s2.id]?.summary).toBe("Editing src/app.ts");
    unsubApp();

    store.getState().clearSessionLiveState(s1.id);
    expect(store.getState().activeStreamingSessionIds[s1.id]).toBeUndefined();
    expect(liveStore.getState().streamingBySession[s1.id]?.turnActive).toBe(false);
    expect(liveStore.getState().streamingBySession[s1.id]?.text).toBe("");

    await store.getState().deleteSession(s1.id);
    expect(store.getState().sessionsById[s1.id]).toBeUndefined();
    expect(liveStore.getState().streamingBySession[s1.id]).toBeUndefined();
    expect(liveStore.getState().toolEventsBySession[s1.id]).toBeUndefined();

    store.getState().reset();
    expect(store.getState().sessionsById).toEqual({});
    expect(store.getState().activeStreamingSessionIds).toEqual({});
    expect(liveStore.getState().streamingBySession).toEqual({});
    expect(liveStore.getState().persistentLiveBySession).toEqual({});
    expect(liveStore.getState().arenaLiveProgress).toBeNull();
  });
});

import { describe, expect, it, vi } from "vitest";
import type {
  MessageSearchHit,
  ModeProgressEvent_Deserialize,
  Project,
  SessionSummary,
  SwarmRunView_Serialize,
} from "../bindings/tauri";
import { type DesktopClient, GENERAL_PROJECT_ID } from "../lib/ipc";
import { createPreviewClient } from "../lib/previewClient";
import { createAppStore, getLiveStreamStore } from "./appStore";

function makeSession(overrides: Partial<SessionSummary> & { id: string; projectId: string }) {
  return {
    parentSessionId: null,
    forkFromSeq: null,
    title: "Session",
    modelProvider: null,
    modelId: null,
    credentialKind: null,
    reasoningEffort: null,
    createdAtMs: 1_000,
    updatedAtMs: 1_000,
    ...overrides,
  } satisfies SessionSummary;
}

function makeWorkspaceProject(overrides: Partial<Project> & { id: string; name: string }): Project {
  return {
    kind: "workspace",
    roots: ["/work/repo"],
    archived: false,
    createdAtMs: 2_000,
    updatedAtMs: 2_000,
    ...overrides,
  };
}

function makeSwarmRun(
  overrides: Partial<SwarmRunView_Serialize> & {
    runId: string;
    projectId: string;
    sessionId: string;
  },
): SwarmRunView_Serialize {
  return {
    prompt: "Build feature in parallel",
    status: "running",
    isolation: "overlay-cow",
    verifyCommand: null,
    planSummary: "3 parallel workers",
    ownershipWarnings: [],
    workers: [],
    boardMessages: [],
    integrationSummary: null,
    verifyOutcome: null,
    mergedDiffs: [],
    filesTouched: 0,
    addedLines: 0,
    removedLines: 0,
    conflictFiles: [],
    applied: false,
    canApply: false,
    createdAtMs: 1_000,
    finishedAtMs: null,
    ...overrides,
  };
}

function makeSwarmProgressEvent(
  runId: string,
  phase: string,
  summary?: string,
): ModeProgressEvent_Deserialize {
  return {
    modeId: "swarm",
    runId,
    phase,
    isolation: "overlay-cow",
    lanes: [],
    summary: summary ?? null,
  };
}

describe("appStore", () => {
  it("bootstraps with appInfo, General project, and initial sessions", async () => {
    const client = createPreviewClient({
      appInfo: { name: "Seri", version: "0.1.0", platform: "windows" },
      sessions: [
        makeSession({
          id: "sess-1",
          projectId: GENERAL_PROJECT_ID,
          title: "Welcome",
          updatedAtMs: 5_000,
        }),
      ],
    });
    const store = createAppStore(client);

    await store.getState().bootstrap();

    const state = store.getState();
    expect(state.loading).toBe(false);
    expect(state.error).toBeNull();
    expect(state.appInfo?.platform).toBe("windows");
    expect(state.projects.map((p) => p.id)).toEqual([GENERAL_PROJECT_ID]);
    expect(state.activeProjectId).toBe(GENERAL_PROJECT_ID);
    expect(state.activeSessionId).toBe("sess-1");
    expect(state.sessionsByProject[GENERAL_PROJECT_ID]).toHaveLength(1);
  });

  it("creates a workspace project with deduplicated roots and switches to it", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    await store.getState().bootstrap();
    store.getState().setNewProjectModalOpen(true);

    const created = await store.getState().createProject({
      name: "Seri Desk",
      roots: ["/repo/seri", " /repo/seri ", "/repo/docs"],
    });

    expect(created).not.toBeNull();
    expect(created?.roots).toEqual(["/repo/seri", "/repo/docs"]);
    const state = store.getState();
    expect(state.activeProjectId).toBe(created?.id);
    expect(state.newProjectModalOpen).toBe(false);
    expect(state.projects.some((p) => p.id === created?.id)).toBe(true);
    expect(state.sessionsByProject[created?.id ?? ""]).toEqual([]);
  });

  it("renames, updates roots, archives with fallback to General, and restores via includeArchived", async () => {
    const workspace = makeWorkspaceProject({ id: "proj-alpha", name: "Alpha" });
    const client = createPreviewClient({
      projects: [workspace],
      sessions: [
        makeSession({ id: "gen-1", projectId: GENERAL_PROJECT_ID, title: "General thread" }),
      ],
    });
    const store = createAppStore(client);
    await store.getState().bootstrap();
    await store.getState().selectProject("proj-alpha");

    await store.getState().updateProject("proj-alpha", {
      name: "Alpha Renamed",
      roots: ["/work/repo", "/work/shared"],
    });
    expect(store.getState().projects.find((p) => p.id === "proj-alpha")?.name).toBe(
      "Alpha Renamed",
    );
    expect(store.getState().projects.find((p) => p.id === "proj-alpha")?.roots).toEqual([
      "/work/repo",
      "/work/shared",
    ]);

    await store.getState().updateProject("proj-alpha", { archived: true });
    expect(store.getState().projects.some((p) => p.id === "proj-alpha")).toBe(false);
    expect(store.getState().activeProjectId).toBe(GENERAL_PROJECT_ID);
    expect(store.getState().activeSessionId).toBe("gen-1");

    await store.getState().setIncludeArchived(true);
    expect(store.getState().projects.find((p) => p.id === "proj-alpha")?.archived).toBe(true);

    await store.getState().updateProject("proj-alpha", { archived: false });
    await store.getState().setIncludeArchived(false);
    expect(store.getState().projects.find((p) => p.id === "proj-alpha")?.archived).toBe(false);
  });

  it("protects General from deletion and falls back to General when deleting active workspace", async () => {
    const workspace = makeWorkspaceProject({ id: "proj-del", name: "Disposable" });
    const client = createPreviewClient({ projects: [workspace] });
    const store = createAppStore(client);
    await store.getState().bootstrap();
    await store.getState().selectProject("proj-del");

    const deletedGeneral = await store.getState().deleteProject(GENERAL_PROJECT_ID);
    expect(deletedGeneral).toBe(false);
    expect(store.getState().error).toMatch(/General/i);

    const deletedWorkspace = await store.getState().deleteProject("proj-del");
    expect(deletedWorkspace).toBe(true);
    expect(store.getState().error).toBeNull();
    expect(store.getState().activeProjectId).toBe(GENERAL_PROJECT_ID);
    expect(store.getState().projects.map((p) => p.id)).toEqual([GENERAL_PROJECT_ID]);
  });

  it("creates, selects, and deletes sessions within the active project", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    await store.getState().bootstrap();

    const first = await store.getState().createSession("First chat");
    const second = await store.getState().createSession("Second chat");
    expect(first).not.toBeNull();
    expect(second).not.toBeNull();
    expect(store.getState().activeSessionId).toBe(second?.id);

    await store.getState().selectSession(first?.id ?? null);
    expect(store.getState().activeSessionId).toBe(first?.id);

    await store.getState().deleteSession(first?.id ?? "");
    expect(store.getState().activeSessionId).toBe(second?.id);
    expect(store.getState().sessionsByProject[GENERAL_PROJECT_ID]?.map((s) => s.id)).toEqual([
      second?.id,
    ]);
  });

  it("scopes FTS5 search to active project by default and supports searching all projects", async () => {
    const workspace = makeWorkspaceProject({ id: "proj-rust", name: "Rust Core" });
    const client = createPreviewClient({
      projects: [workspace],
      sessions: [
        makeSession({ id: "s-gen", projectId: GENERAL_PROJECT_ID, title: "Notes" }),
        makeSession({ id: "s-rust", projectId: "proj-rust", title: "SQLite FTS" }),
      ],
      messages: [
        {
          sessionId: "s-gen",
          projectId: GENERAL_PROJECT_ID,
          seq: 1,
          text: "General checklist with sqlite pragma",
        },
        {
          sessionId: "s-rust",
          projectId: "proj-rust",
          seq: 1,
          text: "Configure sqlite WAL and FTS5 triggers",
        },
      ],
    });
    const store = createAppStore(client);
    await store.getState().bootstrap();

    await store.getState().setSearchQuery("sqlite");
    expect(store.getState().searchHits.map((h) => h.sessionId)).toEqual(["s-gen"]);

    await store.getState().setSearchAllProjects(true);
    expect(
      store
        .getState()
        .searchHits.map((h) => h.sessionId)
        .sort(),
    ).toEqual(["s-gen", "s-rust"]);

    await store.getState().selectSession("s-rust", "proj-rust");
    expect(store.getState().activeProjectId).toBe("proj-rust");
    expect(store.getState().activeSessionId).toBe("s-rust");

    await store.getState().setSearchQuery("   ");
    expect(store.getState().searchHits).toEqual([]);
    expect(store.getState().isSearching).toBe(false);
  });

  it("discards stale out-of-order search responses", async () => {
    const deferred: { resolve?: (hits: MessageSearchHit[]) => void } = {};
    const baseClient = createPreviewClient();
    const slowHit: MessageSearchHit = {
      sessionId: "old",
      projectId: GENERAL_PROJECT_ID,
      sessionTitle: "Stale",
      seq: 1,
      snippet: "stale snippet",
      createdAtMs: 1,
    };
    const fastHit: MessageSearchHit = {
      sessionId: "new",
      projectId: GENERAL_PROJECT_ID,
      sessionTitle: "Fresh",
      seq: 2,
      snippet: "fresh snippet",
      createdAtMs: 2,
    };
    const racingClient: DesktopClient = {
      ...baseClient,
      searchMessages: (_projectId, query) => {
        if (query === "first") {
          return new Promise<MessageSearchHit[]>((resolve) => {
            deferred.resolve = resolve;
          });
        }
        return Promise.resolve([fastHit]);
      },
    };

    const store = createAppStore(racingClient);
    const firstPromise = store.getState().setSearchQuery("first");
    const secondPromise = store.getState().setSearchQuery("second");

    await secondPromise;
    expect(store.getState().searchHits).toEqual([fastHit]);

    deferred.resolve?.([slowHit]);
    await firstPromise;
    expect(store.getState().searchHits).toEqual([fastHit]);
  });

  it("toggles sidebar, settings modal, and section navigation", () => {
    const store = createAppStore(createPreviewClient());
    expect(store.getState().sidebarOpen).toBe(true);
    store.getState().toggleSidebar();
    expect(store.getState().sidebarOpen).toBe(false);

    store.getState().openSettings("review");
    expect(store.getState().settingsOpen).toBe(true);
    expect(store.getState().activeSettingsSection).toBe("review");

    store.getState().setActiveSettingsSection("diagnostics");
    expect(store.getState().activeSettingsSection).toBe("diagnostics");

    store.getState().closeSettings();
    expect(store.getState().settingsOpen).toBe(false);
  });

  it("skips redundant loadSessionTranscript IPC when switching back to a cached unchanged session", async () => {
    const baseClient = createPreviewClient();
    let transcriptLoads = 0;
    const countedClient: DesktopClient = {
      ...baseClient,
      loadSessionTranscript: async (sessionId) => {
        transcriptLoads += 1;
        return baseClient.loadSessionTranscript(sessionId);
      },
    };
    const store = createAppStore(countedClient);
    await store.getState().bootstrap();

    const s1 = await store.getState().createSession("Session One");
    const s2 = await store.getState().createSession("Session Two");
    if (!s1 || !s2) {
      throw new Error("Expected sessions to be created");
    }

    await store.getState().selectSession(s1.id, GENERAL_PROJECT_ID);
    const loadsAfterFirstSelect = transcriptLoads;

    await store.getState().selectSession(s2.id, GENERAL_PROJECT_ID);
    await store.getState().selectSession(s1.id, GENERAL_PROJECT_ID);

    // Both s1 and s2 are already cached with matching updatedAtMs, so switching back and forth makes 0 extra IPC calls.
    expect(transcriptLoads).toBe(loadsAfterFirstSelect);
  });

  it("streams live background turn events and invalidates stale cached transcripts when background turns finish", async () => {
    const baseClient = createPreviewClient();
    let transcriptLoads = 0;
    const countedClient: DesktopClient = {
      ...baseClient,
      loadSessionTranscript: async (sessionId) => {
        transcriptLoads += 1;
        return baseClient.loadSessionTranscript(sessionId);
      },
    };
    const store = createAppStore(countedClient);
    await store.getState().bootstrap();

    const parent = await store.getState().createSession("Parent");
    const child = await store.getState().createSession("Child Agent");
    if (!parent || !child) {
      throw new Error("Expected sessions to be created");
    }

    // Visit child while empty (caches empty transcript), then switch back to parent.
    await store.getState().selectSession(child.id, GENERAL_PROJECT_ID);
    await store.getState().selectSession(parent.id, GENERAL_PROJECT_ID);
    const loadsBeforeBg = transcriptLoads;

    // Background mailbox worker starts working and emits live tool + text events.
    store.getState().handleSessionStateChanged({
      sessionId: child.id,
      projectId: GENERAL_PROJECT_ID,
      agentState: "working",
      unreadMailCount: 0,
      updatedAtMs: child.updatedAtMs,
    });
    expect(getLiveStreamStore(store).getState().streamingBySession[child.id]?.turnActive).toBe(
      true,
    );
    expect(store.getState().activeStreamingSessionIds[child.id]).toBe(true);

    store.getState().handleBackgroundTurnEvent({
      sessionId: child.id,
      projectId: GENERAL_PROJECT_ID,
      event: {
        type: "tool-call",
        callId: "bg-call-1",
        name: "read_file",
        argumentsJson: '{"path":"README.md"}',
      },
    });
    expect(getLiveStreamStore(store).getState().toolEventsBySession[child.id]?.[0]?.name).toBe(
      "read_file",
    );

    // Background worker finishes while parent is still active -> cached child transcript is invalidated.
    store.getState().handleSessionStateChanged({
      sessionId: child.id,
      projectId: GENERAL_PROJECT_ID,
      agentState: "idle",
      unreadMailCount: 0,
      updatedAtMs: child.updatedAtMs + 5_000,
    });
    expect(getLiveStreamStore(store).getState().streamingBySession[child.id]?.turnActive).toBe(
      false,
    );
    expect(store.getState().activeStreamingSessionIds[child.id]).toBeUndefined();
    expect(store.getState().transcriptsBySession[child.id]).toBeUndefined();

    // Selecting child again MUST reload its persisted transcript instead of serving stale [].
    await store.getState().selectSession(child.id, GENERAL_PROJECT_ID);
    expect(transcriptLoads).toBe(loadsBeforeBg + 1);
  });

  it("coalesces burst Swarm running progress IPCs and flushes immediately on terminal ready", async () => {
    vi.useFakeTimers();
    try {
      const baseClient = createPreviewClient();
      let getSwarmRunCalls = 0;
      let listSessionsCalls = 0;
      let currentStatus: SwarmRunView_Serialize["status"] = "running";
      const runId = "swarm-burst-1";

      const countedClient: DesktopClient = {
        ...baseClient,
        getSwarmRunBySession: async (sessionId) => {
          getSwarmRunCalls += 1;
          return makeSwarmRun({
            runId,
            projectId: GENERAL_PROJECT_ID,
            sessionId,
            status: currentStatus,
          });
        },
        listSessions: async (projectId) => {
          listSessionsCalls += 1;
          return baseClient.listSessions(projectId);
        },
      };

      const store = createAppStore(countedClient);
      await store.getState().bootstrap();
      const session = await store.getState().createSession("Swarm Burst");
      if (!session) {
        throw new Error("Expected session to be created");
      }

      // Reset counters after bootstrap/session creation so we only measure progress events.
      getSwarmRunCalls = 0;
      listSessionsCalls = 0;

      // Fire a burst of 15 Swarm `running` progress events within 100ms (run not yet loaded).
      for (let i = 0; i < 15; i += 1) {
        store
          .getState()
          .handleModeProgressEvent(makeSwarmProgressEvent(runId, "running", `Tool tick ${i + 1}`));
        await vi.advanceTimersByTimeAsync(6);
      }

      // Event #1 flushed immediately (run not yet loaded); events #2..#15 coalesced into 300ms timer.
      expect(getSwarmRunCalls).toBe(1);
      expect(listSessionsCalls).toBe(1);

      // Advance past the 300ms trailing coalesce window -> single trailing flush captures #2..#15.
      await vi.advanceTimersByTimeAsync(310);
      expect(getSwarmRunCalls).toBe(2);
      expect(listSessionsCalls).toBe(2);

      // Terminal `ready` MUST bypass the 300ms throttle and flush immediately (0ms advance).
      currentStatus = "ready";
      store
        .getState()
        .handleModeProgressEvent(makeSwarmProgressEvent(runId, "ready", "All workers ready"));
      await Promise.resolve();
      await Promise.resolve();

      expect(getSwarmRunCalls).toBe(3);
      expect(listSessionsCalls).toBe(3);
      expect(store.getState().swarmRunsBySession[session.id]?.status).toBe("ready");
    } finally {
      vi.useRealTimers();
    }
  });

  it("flushes Swarm phase transitions immediately, deduplicates in-flight IPCs, and cleans up timers on deleteSession/reset", async () => {
    vi.useFakeTimers();
    try {
      const baseClient = createPreviewClient();
      let getSwarmRunCalls = 0;
      let listSessionsCalls = 0;
      let swarmStarted = false;
      let currentStatus: SwarmRunView_Serialize["status"] = "planning";
      let deferredRunResolve: ((run: SwarmRunView_Serialize | null) => void) | null = null;
      const runId = "swarm-lifecycle-1";

      const countedClient: DesktopClient = {
        ...baseClient,
        getSwarmRunBySession: async (sessionId) => {
          getSwarmRunCalls += 1;
          if (!swarmStarted) {
            return null;
          }
          if (
            deferredRunResolve === null &&
            currentStatus === "running" &&
            getSwarmRunCalls === 2
          ) {
            return new Promise<SwarmRunView_Serialize | null>((resolve) => {
              deferredRunResolve = resolve;
            });
          }
          return makeSwarmRun({
            runId,
            projectId: GENERAL_PROJECT_ID,
            sessionId,
            status: currentStatus,
          });
        },
        listSessions: async (projectId) => {
          listSessionsCalls += 1;
          return baseClient.listSessions(projectId);
        },
      };

      const store = createAppStore(countedClient);
      await store.getState().bootstrap();
      const s1 = await store.getState().createSession("Swarm Phases");
      const s2 = await store.getState().createSession("Swarm Cleanup");
      if (!s1 || !s2) {
        throw new Error("Expected sessions to be created");
      }
      await store.getState().selectSession(s1.id, GENERAL_PROJECT_ID);

      getSwarmRunCalls = 0;
      listSessionsCalls = 0;
      swarmStarted = true;

      // 1) Initial `planning` loads immediately (run not yet loaded).
      store.getState().handleModeProgressEvent(makeSwarmProgressEvent(runId, "planning"));
      await Promise.resolve();
      await Promise.resolve();
      expect(getSwarmRunCalls).toBe(1);
      expect(listSessionsCalls).toBe(0);

      // 2) Phase transition `planning` -> `running` flushes immediately and holds in-flight.
      currentStatus = "running";
      store.getState().handleModeProgressEvent(makeSwarmProgressEvent(runId, "running"));
      expect(getSwarmRunCalls).toBe(2);
      expect(listSessionsCalls).toBe(1);

      // Additional same-phase events while in-flight do NOT fire concurrent duplicate IPCs.
      for (let i = 0; i < 5; i += 1) {
        store.getState().handleModeProgressEvent(makeSwarmProgressEvent(runId, "running"));
      }
      expect(getSwarmRunCalls).toBe(2);

      // Phase transition `running` -> `integrating` arrives mid-flight -> flushes immediately when in-flight settles.
      currentStatus = "integrating";
      store.getState().handleModeProgressEvent(makeSwarmProgressEvent(runId, "integrating"));
      expect(getSwarmRunCalls).toBe(2);

      const resolveInFlight = deferredRunResolve as
        | ((run: SwarmRunView_Serialize | null) => void)
        | null;
      resolveInFlight?.(
        makeSwarmRun({
          runId,
          projectId: GENERAL_PROJECT_ID,
          sessionId: s1.id,
          status: "running",
        }),
      );
      await vi.advanceTimersByTimeAsync(0);
      expect(getSwarmRunCalls).toBe(3);

      // Phase transition `integrating` -> `verifying` flushes immediately.
      currentStatus = "verifying";
      store.getState().handleModeProgressEvent(makeSwarmProgressEvent(runId, "verifying"));
      await vi.advanceTimersByTimeAsync(0);
      expect(getSwarmRunCalls).toBe(4);

      // 3) Pending trailing timer is cancelled on deleteSession.
      await store.getState().selectSession(s2.id, GENERAL_PROJECT_ID);
      const runId2 = "swarm-delete-1";
      store.setState((prev) => ({
        swarmRunsBySession: {
          ...prev.swarmRunsBySession,
          [s2.id]: makeSwarmRun({
            runId: runId2,
            projectId: GENERAL_PROJECT_ID,
            sessionId: s2.id,
            status: "running",
          }),
        },
      }));
      getSwarmRunCalls = 0;
      listSessionsCalls = 0;
      store.getState().handleModeProgressEvent(makeSwarmProgressEvent(runId2, "running"));
      await store.getState().deleteSession(s2.id);
      await vi.advanceTimersByTimeAsync(500);
      expect(getSwarmRunCalls).toBe(0);
      expect(listSessionsCalls).toBe(0);

      // 4) Pending trailing timer is cancelled on reset().
      const runId3 = "swarm-reset-1";
      store.setState((prev) => ({
        activeSessionId: s1.id,
        swarmRunsBySession: {
          ...prev.swarmRunsBySession,
          [s1.id]: makeSwarmRun({
            runId: runId3,
            projectId: GENERAL_PROJECT_ID,
            sessionId: s1.id,
            status: "running",
          }),
        },
      }));
      store.getState().handleModeProgressEvent(makeSwarmProgressEvent(runId3, "running"));
      store.getState().reset();
      await vi.advanceTimersByTimeAsync(500);
      expect(getSwarmRunCalls).toBe(0);
      expect(listSessionsCalls).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });
});

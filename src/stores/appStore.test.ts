import { describe, expect, it, vi } from "vitest";
import type {
  ArenaRunView_Serialize,
  CatalogModel_Serialize,
  CheckpointRecord,
  ModeProgressEvent_Deserialize,
  PersistentRunView_Serialize,
  Project,
  SessionSummary,
  SwarmRunView_Serialize,
} from "../bindings/tauri";
import { type DesktopClient, GENERAL_PROJECT_ID } from "../lib/ipc";
import { createPreviewClient } from "../lib/previewClient";
import { createAppStore, getLiveStreamStore, MAX_CACHED_TRANSCRIPTS } from "./appStore";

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

    const scopedHits = await store.getState().searchSessions("sqlite", GENERAL_PROJECT_ID);
    expect(scopedHits.map((h) => h.sessionId)).toEqual(["s-gen"]);

    const allHits = await store.getState().searchSessions("sqlite", null);
    expect(allHits.map((h) => h.sessionId).sort()).toEqual(["s-gen", "s-rust"]);

    await store.getState().selectSession("s-rust", "proj-rust");
    expect(store.getState().activeProjectId).toBe("proj-rust");
    expect(store.getState().activeSessionId).toBe("s-rust");

    const emptyHits = await store.getState().searchSessions("   ", null);
    expect(emptyHits).toEqual([]);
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

  it("caps cached transcripts at 15 via LRU while protecting active, split, streaming, and mode-running sessions", async () => {
    const sessions = Array.from({ length: 20 }, (_, i) =>
      makeSession({
        id: `sess-lru-${i}`,
        projectId: GENERAL_PROJECT_ID,
        title: `Thread ${i}`,
        // Descending updatedAtMs so bootstrap loads sess-lru-0 first.
        updatedAtMs: 50_000 - i,
      }),
    );
    const client = createPreviewClient({ sessions });
    const store = createAppStore(client);
    await store.getState().bootstrap();

    // Load sessions 1..14 so 0..14 (15 total) are cached with 0 oldest and 14 most recent.
    for (let i = 1; i < MAX_CACHED_TRANSCRIPTS; i += 1) {
      await store.getState().loadTranscript(`sess-lru-${i}`);
    }
    expect(Object.keys(store.getState().transcriptsBySession)).toHaveLength(MAX_CACHED_TRANSCRIPTS);

    // Protect sess-lru-0 (split), sess-lru-1 (streaming), and sess-lru-2 (active persistent run).
    // Refresh recency of sess-lru-3 by selecting it so sess-lru-4 becomes the oldest evictable session.
    store.setState((prev) => ({
      splitSessionId: "sess-lru-0",
      activeStreamingSessionIds: { ...prev.activeStreamingSessionIds, "sess-lru-1": true },
      persistentRunsBySession: {
        ...prev.persistentRunsBySession,
        "sess-lru-2": {
          runId: "pers-protect-1",
          projectId: GENERAL_PROJECT_ID,
          sessionId: "sess-lru-2",
          goal: "Keep running",
          doneCriteria: [],
          status: "working",
          isolation: "overlay-cow",
          verifyCommand: null,
          maxCycles: 4,
          deadlineSecs: 600,
          tokenBudget: null,
          costBudgetUsd: null,
          cycles: [],
          mergedDiffs: [],
          filesTouched: 0,
          addedLines: 0,
          removedLines: 0,
          applied: false,
          canApply: false,
          createdAtMs: 1_000,
          finishedAtMs: null,
        } as unknown as PersistentRunView_Serialize,
      },
      turnMetaBySession: {
        ...prev.turnMetaBySession,
        "sess-lru-4": {
          1: {
            modelId: "claude-sonnet-4-5",
            providerId: "anthropic",
            credentialKind: "apiKey",
            servedProvider: null,
            usage: null,
            cost: null,
            latencyMs: null,
            reasoning: "",
            doneReason: null,
          },
        },
      },
    }));
    await store.getState().selectSession("sess-lru-3", GENERAL_PROJECT_ID);

    // Loading 5 more sessions (15..19) must cap cached transcripts at 15 and never evict protected sessions.
    for (let i = MAX_CACHED_TRANSCRIPTS; i < 20; i += 1) {
      await store.getState().selectSession(`sess-lru-${i}`, GENERAL_PROJECT_ID);
    }

    const state = store.getState();
    const cachedIds = Object.keys(state.transcriptsBySession);
    expect(cachedIds).toHaveLength(MAX_CACHED_TRANSCRIPTS);
    // Protected sessions (split, streaming, active mode, activeSessionId) and refreshed sess-lru-3 survive:
    expect(state.transcriptsBySession["sess-lru-0"]).toBeDefined();
    expect(state.transcriptsBySession["sess-lru-1"]).toBeDefined();
    expect(state.transcriptsBySession["sess-lru-2"]).toBeDefined();
    expect(state.transcriptsBySession["sess-lru-3"]).toBeDefined();
    expect(state.transcriptsBySession["sess-lru-19"]).toBeDefined();
    // Oldest unprotected sessions (4..8) were evicted along with their per-session metadata:
    expect(state.transcriptsBySession["sess-lru-4"]).toBeUndefined();
    expect(state.turnMetaBySession["sess-lru-4"]).toBeUndefined();
    expect(state.plansBySession["sess-lru-4"]).toBeUndefined();
    expect(state.todosBySession["sess-lru-4"]).toBeUndefined();
  });

  it("clears all per-session maps and live stream state completely on deleteSession", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    await store.getState().bootstrap();

    const target = await store.getState().createSession("Doomed Session");
    const survivor = await store.getState().createSession("Survivor Session");
    if (!target || !survivor) {
      throw new Error("Expected sessions to be created");
    }

    const id = target.id;
    const liveStore = getLiveStreamStore(store);
    liveStore.getState().startSessionStream(id, { text: "partial stream" });
    liveStore.getState().setSwarmLive(id, makeSwarmProgressEvent("sw-del", "running"));

    const checkpoint: CheckpointRecord = {
      id: "cp-del-1",
      sessionId: id,
      projectId: GENERAL_PROJECT_ID,
      seq: 1,
      kind: "mutation",
      toolName: "edit",
      summary: "edit file",
      createdAtMs: 1_000,
    };

    store.setState((prev) => ({
      splitSessionId: id,
      worktreeStatusBySession: { ...prev.worktreeStatusBySession, [id]: null },
      activeBrowserUrlBySession: { ...prev.activeBrowserUrlBySession, [id]: "https://example.com" },
      activeStreamingSessionIds: { ...prev.activeStreamingSessionIds, [id]: true },
      streamErrorBySession: { ...prev.streamErrorBySession, [id]: "transient error" },
      turnMetaBySession: {
        ...prev.turnMetaBySession,
        [id]: {
          1: {
            modelId: "gpt-4.1",
            providerId: "openai",
            credentialKind: "apiKey",
            servedProvider: null,
            usage: null,
            cost: null,
            latencyMs: null,
            reasoning: "",
            doneReason: null,
          },
        },
      },
      compactingBySession: { ...prev.compactingBySession, [id]: true },
      pendingInterruptBySession: {
        ...prev.pendingInterruptBySession,
        [id]: {
          kind: "permission-approval",
          interruptId: "int-del-1",
          callId: "call-1",
          toolName: "shell",
          category: "shell",
          summary: "Run test",
          detail: "echo hi",
          allowProjectGrant: false,
          suggestedShellPrefix: null,
        },
      },
      checkpointsBySession: { ...prev.checkpointsBySession, [id]: [checkpoint] },
      plansBySession: { ...prev.plansBySession, [id]: [] },
      todosBySession: {
        ...prev.todosBySession,
        [id]: [{ id: "t1", content: "step", status: "pending" }],
      },
      subagentsBySession: { ...prev.subagentsBySession, [id]: [] },
      arenaRunningSessionId: id,
      arenaCancellingSessionId: id,
      arenaGraftStatusBySession: { ...prev.arenaGraftStatusBySession, [id]: "grafting" },
      arenaRunsBySession: {
        ...prev.arenaRunsBySession,
        [id]: { runId: "ar-1", sessionId: id } as unknown as ArenaRunView_Serialize,
      },
      arenaAppliedNoticeBySession: {
        ...prev.arenaAppliedNoticeBySession,
        [id]: { label: "Lane 1", files: ["a.ts"] },
      },
      arenaPanelDismissedBySession: { ...prev.arenaPanelDismissedBySession, [id]: true },
      persistentRunsBySession: {
        ...prev.persistentRunsBySession,
        [id]: {
          runId: "pr-1",
          sessionId: id,
          status: "completed",
        } as unknown as PersistentRunView_Serialize,
      },
      persistentAppliedNoticeBySession: {
        ...prev.persistentAppliedNoticeBySession,
        [id]: { files: ["b.ts"] },
      },
      swarmRunsBySession: {
        ...prev.swarmRunsBySession,
        [id]: makeSwarmRun({ runId: "sw-del", projectId: GENERAL_PROJECT_ID, sessionId: id }),
      },
      swarmAppliedNoticeBySession: {
        ...prev.swarmAppliedNoticeBySession,
        [id]: { files: ["c.ts"] },
      },
      composerDraftRequest: { sessionId: id, text: "draft", nonce: 1 },
    }));

    const deleted = await store.getState().deleteSession(id);
    expect(deleted).toBe(true);

    const state = store.getState();
    expect(id in state.transcriptsBySession).toBe(false);
    expect(state.transcriptLruOrder).not.toContain(id);
    expect(id in state.turnMetaBySession).toBe(false);
    expect(id in state.checkpointsBySession).toBe(false);
    expect(id in state.plansBySession).toBe(false);
    expect(id in state.todosBySession).toBe(false);
    expect(id in state.subagentsBySession).toBe(false);
    expect(id in state.activeBrowserUrlBySession).toBe(false);
    expect(id in state.worktreeStatusBySession).toBe(false);
    expect(id in state.compactingBySession).toBe(false);
    expect(id in state.pendingInterruptBySession).toBe(false);
    expect(id in state.streamErrorBySession).toBe(false);
    expect(id in state.activeStreamingSessionIds).toBe(false);
    expect(id in state.activePendingInterruptSessionIds).toBe(false);
    expect(id in state.arenaGraftStatusBySession).toBe(false);
    expect(id in state.arenaRunsBySession).toBe(false);
    expect(id in state.arenaAppliedNoticeBySession).toBe(false);
    expect(id in state.arenaPanelDismissedBySession).toBe(false);
    expect(id in state.persistentRunsBySession).toBe(false);
    expect(id in state.persistentAppliedNoticeBySession).toBe(false);
    expect(id in state.swarmRunsBySession).toBe(false);
    expect(id in state.swarmAppliedNoticeBySession).toBe(false);
    expect(state.splitSessionId).toBeNull();
    expect(state.arenaRunningSessionId).toBeNull();
    expect(state.arenaCancellingSessionId).toBeNull();
    expect(state.composerDraftRequest).toBeNull();
    expect(id in liveStore.getState().streamingBySession).toBe(false);
    expect(id in liveStore.getState().toolEventsBySession).toBe(false);
    expect(id in liveStore.getState().swarmLiveBySession).toBe(false);
  });

  it("serves cached selectSession, cross-project switches, and back/forward with 0 IPCs and loads checkpoints lazily", async () => {
    const workspace = makeWorkspaceProject({ id: "proj-other", name: "Other Repo" });
    const baseClient = createPreviewClient({
      projects: [workspace],
      sessions: [
        makeSession({
          id: "s-gen-1",
          projectId: GENERAL_PROJECT_ID,
          title: "General Chat",
          updatedAtMs: 2_000,
        }),
        makeSession({
          id: "s-other-1",
          projectId: "proj-other",
          title: "Workspace Chat",
          updatedAtMs: 3_000,
        }),
        makeSession({
          id: "s-swarm-1",
          projectId: GENERAL_PROJECT_ID,
          title: "Swarm · Parallel work",
          updatedAtMs: 4_000,
        }),
      ],
    });

    let transcriptCalls = 0;
    let checkpointCalls = 0;
    let persistentCalls = 0;
    let swarmCalls = 0;
    let listSessionsCalls = 0;

    const countedClient: DesktopClient = {
      ...baseClient,
      loadSessionTranscript: async (sessionId) => {
        transcriptCalls += 1;
        return baseClient.loadSessionTranscript(sessionId);
      },
      listCheckpoints: async (sessionId) => {
        checkpointCalls += 1;
        return baseClient.listCheckpoints(sessionId);
      },
      getPersistentRunBySession: async (sessionId) => {
        persistentCalls += 1;
        return baseClient.getPersistentRunBySession(sessionId);
      },
      getSwarmRunBySession: async (sessionId) => {
        swarmCalls += 1;
        return baseClient.getSwarmRunBySession(sessionId);
      },
      listSessions: async (projectId) => {
        listSessionsCalls += 1;
        return baseClient.listSessions(projectId);
      },
    };

    const store = createAppStore(countedClient);
    await store.getState().bootstrap();

    // Bootstrap must NOT eagerly fetch checkpoints while checkpointsOpen is false.
    expect(checkpointCalls).toBe(0);

    // Prime caches for both standard sessions across two projects.
    await store.getState().selectSession("s-gen-1", GENERAL_PROJECT_ID);
    await store.getState().selectSession("s-other-1", "proj-other");

    // Reset all counters after initial visits.
    transcriptCalls = 0;
    checkpointCalls = 0;
    persistentCalls = 0;
    swarmCalls = 0;
    listSessionsCalls = 0;

    // Cross-project selectSession + back + forward between cached sessions must make ZERO IPCs.
    await store.getState().selectSession("s-gen-1", GENERAL_PROJECT_ID);
    await store.getState().goBackSession();
    await store.getState().goForwardSession();

    expect(store.getState().activeSessionId).toBe("s-gen-1");
    expect(store.getState().activeProjectId).toBe(GENERAL_PROJECT_ID);
    expect(transcriptCalls).toBe(0);
    expect(checkpointCalls).toBe(0);
    expect(persistentCalls).toBe(0);
    expect(swarmCalls).toBe(0);
    expect(listSessionsCalls).toBe(0);

    // Opening the checkpoints panel lazily triggers listCheckpoints once.
    store.getState().toggleCheckpointsOpen();
    await Promise.resolve();
    await Promise.resolve();
    expect(checkpointCalls).toBe(1);

    // Mode-prefixed session still checks its mode run IPC, and negative-caches null on repeat visits.
    await store.getState().selectSession("s-swarm-1", GENERAL_PROJECT_ID);
    expect(swarmCalls).toBe(1);
    expect(persistentCalls).toBe(0);

    await store.getState().selectSession("s-gen-1", GENERAL_PROJECT_ID);
    await store.getState().selectSession("s-swarm-1", GENERAL_PROJECT_ID);
    expect(swarmCalls).toBe(1);
  });

  it("launches global IPCs concurrently with Stage 1 during bootstrap and handles seri:catalog-updated", async () => {
    const workspace = makeWorkspaceProject({ id: "proj-slow", name: "Slow Project" });
    const baseClient = createPreviewClient({
      projects: [workspace],
      sessions: [
        makeSession({
          id: "s-fast-active",
          projectId: GENERAL_PROJECT_ID,
          title: "Active Thread",
          updatedAtMs: 5_000,
        }),
        makeSession({
          id: "s-slow-other",
          projectId: "proj-slow",
          title: "Other Thread",
          updatedAtMs: 4_000,
        }),
      ],
    });

    const invokedAtT0: string[] = [];
    let checkpointCalls = 0;
    let resolveAppInfo!: () => void;
    let resolveProjects!: () => void;
    let resolveSlowCatalog!: () => void;
    let resolveSlowOtherSessions!: () => void;

    const appInfoGate = new Promise<void>((r) => {
      resolveAppInfo = r;
    });
    const projectsGate = new Promise<void>((r) => {
      resolveProjects = r;
    });
    const slowCatalogGate = new Promise<void>((r) => {
      resolveSlowCatalog = r;
    });
    const slowOtherSessionsGate = new Promise<void>((r) => {
      resolveSlowOtherSessions = r;
    });

    const parallelClient: DesktopClient = {
      ...baseClient,
      appInfo: async () => {
        invokedAtT0.push("appInfo");
        await appInfoGate;
        return baseClient.appInfo();
      },
      listProjects: async (includeArchived) => {
        invokedAtT0.push("listProjects");
        await projectsGate;
        return baseClient.listProjects(includeArchived);
      },
      listProviderStatuses: async () => {
        invokedAtT0.push("listProviderStatuses");
        return baseClient.listProviderStatuses();
      },
      listSubscriptionsOverview: async () => {
        invokedAtT0.push("listSubscriptionsOverview");
        return baseClient.listSubscriptionsOverview();
      },
      listCredentialAccounts: async () => {
        invokedAtT0.push("listCredentialAccounts");
        return baseClient.listCredentialAccounts();
      },
      listCatalogModels: async (refreshRemote) => {
        invokedAtT0.push("listCatalogModels");
        await slowCatalogGate;
        return baseClient.listCatalogModels(refreshRemote);
      },
      getModelVisibility: async () => {
        invokedAtT0.push("getModelVisibility");
        return baseClient.getModelVisibility();
      },
      getPermissionPolicy: async (projectId) => {
        if (projectId === null) {
          invokedAtT0.push("getPermissionPolicy:global");
        }
        return baseClient.getPermissionPolicy(projectId);
      },
      listPendingReviews: async () => {
        invokedAtT0.push("listPendingReviews");
        return baseClient.listPendingReviews();
      },
      listSessions: async (projectId) => {
        if (projectId === "proj-slow") {
          await slowOtherSessionsGate;
        }
        return baseClient.listSessions(projectId);
      },
      listCheckpoints: async (sessionId) => {
        checkpointCalls += 1;
        return baseClient.listCheckpoints(sessionId);
      },
    };

    const store = createAppStore(parallelClient);
    const bootstrapPromise = store.getState().bootstrap();

    // Before appInfo or listProjects even resolve, all 7 project-independent global IPCs MUST already be in flight!
    expect(invokedAtT0).toEqual(
      expect.arrayContaining([
        "appInfo",
        "listProjects",
        "listProviderStatuses",
        "listSubscriptionsOverview",
        "listCredentialAccounts",
        "listCatalogModels",
        "getModelVisibility",
        "getPermissionPolicy:global",
        "listPendingReviews",
      ]),
    );

    // Release Stage 1 while keeping slowCatalogGate and slowOtherSessionsGate blocked.
    resolveAppInfo();
    resolveProjects();
    // Wait until active project's sessions + active transcript resolve without waiting on slow global/other IPCs.
    await vi.waitFor(() => {
      expect(store.getState().loading).toBe(false);
      expect(store.getState().activeSessionId).toBe("s-fast-active");
      expect(store.getState().transcriptsBySession["s-fast-active"]).toBeDefined();
    });
    expect(checkpointCalls).toBe(0);

    // Release remaining background gates and let bootstrap finish cleanly.
    resolveSlowCatalog();
    resolveSlowOtherSessions();
    await bootstrapPromise;

    expect(store.getState().sessionsByProject["proj-slow"]).toHaveLength(1);
    expect(checkpointCalls).toBe(0);

    // Verify seri:catalog-updated refreshes catalogModels seamlessly in the background.
    const swrModel: CatalogModel_Serialize = {
      providerId: "local-ollama-swr",
      modelId: "qwen3-coder:30b",
      displayName: "Qwen3 Coder 30B",
      credentialKind: "local",
      contextWindow: 65_536,
      maxOutputTokens: 8_192,
      supportsToolCalling: true,
      supportsVision: false,
      reasoning: { type: "none" },
      pricing: null,
      contextTiers: [],
      speedTiers: [],
      modelTier: "local-small",
    };
    const beforeCalls = invokedAtT0.length;
    await store.getState().handleCatalogUpdated([swrModel]);
    expect(store.getState().catalogModels).toEqual([swrModel]);
    // Direct Vec<CatalogModel> payload updates store without firing an extra listCatalogModels IPC.
    expect(invokedAtT0.length).toBe(beforeCalls);
  });

  it("pins projects/sessions, cascades parent archive to integration children, clears unread on open and globally, and reorders sessions", async () => {
    const p1 = makeWorkspaceProject({ id: "proj-alpha", name: "Alpha" });
    const p2 = makeWorkspaceProject({ id: "proj-beta", name: "Beta" });
    const client = createPreviewClient({
      projects: [p1, p2],
      sessions: [
        makeSession({
          id: "s-parent",
          projectId: "proj-alpha",
          title: "Parent Chat",
          updatedAtMs: 2_000,
        }),
        makeSession({
          id: "s-child",
          projectId: "proj-alpha",
          parentSessionId: "s-parent",
          title: "Mark",
          updatedAtMs: 1_900,
          integrationThread: {
            connectorId: "telegram",
            accountId: null,
            kind: "bridge",
            scopeLabel: "Mark",
            scopedToolsOnly: true,
            readOnly: false,
            watchIntervalMins: null,
            unreadCount: 2,
            digestSummary: "Pinged",
            digestUpdatedAtMs: 1_900,
          },
        }),
        makeSession({
          id: "s-sibling",
          projectId: "proj-alpha",
          title: "Sibling Chat",
          updatedAtMs: 1_500,
        }),
        makeSession({
          id: "s-beta",
          projectId: "proj-beta",
          title: "Beta Chat",
          updatedAtMs: 1_000,
        }),
      ],
    });
    const store = createAppStore(client);
    await store.getState().bootstrap();

    await store.getState().updateProject("proj-beta", { pinned: true });
    expect(store.getState().projects.find((p) => p.id === "proj-beta")?.pinned).toBe(true);

    await store.getState().updateSessionMetadata("s-sibling", { pinned: true, markedUnread: true });
    expect(store.getState().sessionsById["s-sibling"]?.pinned).toBe(true);
    expect(store.getState().sessionsById["s-sibling"]?.markedUnread).toBe(true);

    await store.getState().selectSession("s-sibling", "proj-alpha");
    expect(store.getState().sessionsById["s-sibling"]?.markedUnread).toBe(false);

    const rejected = await store.getState().updateSessionMetadata("s-child", { archived: true });
    expect(rejected).toBeNull();

    await store.getState().updateSessionMetadata("s-parent", { archived: true });
    expect(store.getState().sessionsById["s-parent"]?.archived).toBe(true);
    expect(store.getState().sessionsById["s-child"]?.archived).toBe(true);

    await store.getState().updateSessionMetadata("s-parent", { archived: false });
    expect(store.getState().sessionsById["s-child"]?.archived).toBe(false);

    await store.getState().updateSessionMetadata("s-beta", { markedUnread: true });
    await store.getState().markAllSessionsRead();
    expect(store.getState().sessionsById["s-beta"]?.markedUnread).toBe(false);
    expect(store.getState().sessionsById["s-child"]?.integrationThread?.unreadCount).toBe(0);

    await store.getState().reorderSessions("proj-alpha", ["s-sibling", "s-parent"]);
    expect(store.getState().sessionsById["s-sibling"]?.sortOrder).toBe(0);
    expect(store.getState().sessionsById["s-parent"]?.sortOrder).toBe(1);
  });
});

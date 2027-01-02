import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { Profiler, type ProfilerOnRenderCallback, useRef } from "react";
import { afterAll, afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import type {
  ChatMessageView_Serialize,
  CheckpointRecord,
  Project,
  SessionSummary_Serialize,
} from "../bindings/tauri";
import {
  buildChatTurnRailEntries,
  ChatTurnRail,
  type ChatTurnRailEntry,
} from "../features/chat/ChatTurnRail";
import {
  __clearTokenizeLineCacheForTests,
  MarkdownContent,
} from "../features/chat/MarkdownContent";
import { buildMergedTranscriptItems } from "../features/chat/transcriptItems";
import { Sidebar } from "../features/projects/Sidebar";
import { GENERAL_PROJECT_ID } from "../lib/ipc";
import { createPreviewClient } from "../lib/previewClient";
import { RelativeTime } from "../lib/relativeTime";
import { AppStoreContext, createAppStore } from "../stores/appStore";

interface BenchResult {
  name: string;
  runs: number;
  warmup_runs: number;
  median_ms: number;
  min_ms: number;
  max_ms: number;
  samples_ms: number[];
  errors: number;
  work_units: Record<string, number>;
}

interface SyncBenchSpec<Ctx> {
  setup?: (iteration: number) => Ctx;
  run: (ctx: Ctx, iteration: number) => Record<string, number>;
  teardown?: (ctx: Ctx, iteration: number) => void;
}

interface AsyncBenchSpec<Ctx> {
  setup?: (iteration: number) => Promise<Ctx> | Ctx;
  run: (ctx: Ctx, iteration: number) => Promise<Record<string, number>>;
  teardown?: (ctx: Ctx, iteration: number) => Promise<void> | void;
}

const nodeProcess = (
  globalThis as {
    process?: {
      env?: Record<string, string | undefined>;
      version?: string;
      platform?: string;
      arch?: string;
      hrtime?: { bigint: () => bigint };
    };
  }
).process;

const benchEnv = nodeProcess?.env ?? {};
const RUN_BENCH = benchEnv.SERI_RUN_PERF_BENCH === "1";

function nowWallMs(): number {
  const hr = nodeProcess?.hrtime?.bigint;
  if (typeof hr === "function") {
    return Number(hr()) / 1_000_000;
  }
  return performance.now();
}

function round3(value: number): number {
  return Math.round(value * 1000) / 1000;
}

function summarize(
  name: string,
  samples: number[],
  errors: number,
  workUnits: Record<string, number>,
): BenchResult {
  const sorted = [...samples].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  const median =
    sorted.length % 2 === 1
      ? (sorted[mid] ?? 0)
      : ((sorted[mid - 1] ?? 0) + (sorted[mid] ?? 0)) / 2;
  return {
    name,
    runs: samples.length,
    warmup_runs: 1,
    median_ms: round3(median),
    min_ms: round3(sorted[0] ?? 0),
    max_ms: round3(sorted[sorted.length - 1] ?? 0),
    samples_ms: samples.map(round3),
    errors,
    work_units: workUnits,
  };
}

function runSyncBench<Ctx = undefined>(
  name: string,
  timedRuns: number,
  spec: SyncBenchSpec<Ctx>,
): BenchResult {
  const execute = (
    iteration: number,
    timed: boolean,
  ): { ms: number; units: Record<string, number> } => {
    const ctx = spec.setup ? spec.setup(iteration) : (undefined as Ctx);
    try {
      const start = timed ? nowWallMs() : 0;
      const units = spec.run(ctx, iteration);
      const ms = timed ? nowWallMs() - start : 0;
      return { ms, units };
    } finally {
      spec.teardown?.(ctx, iteration);
    }
  };

  execute(-1, false);
  const samples: number[] = [];
  let errors = 0;
  let lastUnits: Record<string, number> = {};
  for (let i = 0; i < timedRuns; i += 1) {
    try {
      const out = execute(i, true);
      samples.push(out.ms);
      lastUnits = out.units;
    } catch {
      errors += 1;
    }
  }
  return summarize(name, samples, errors, lastUnits);
}

async function runAsyncBench<Ctx = undefined>(
  name: string,
  timedRuns: number,
  spec: AsyncBenchSpec<Ctx>,
): Promise<BenchResult> {
  const execute = async (
    iteration: number,
    timed: boolean,
  ): Promise<{ ms: number; units: Record<string, number> }> => {
    const ctx = spec.setup ? await spec.setup(iteration) : (undefined as Ctx);
    try {
      const start = timed ? nowWallMs() : 0;
      const units = await spec.run(ctx, iteration);
      const ms = timed ? nowWallMs() - start : 0;
      return { ms, units };
    } finally {
      await spec.teardown?.(ctx, iteration);
    }
  };

  await execute(-1, false);
  const samples: number[] = [];
  let errors = 0;
  let lastUnits: Record<string, number> = {};
  for (let i = 0; i < timedRuns; i += 1) {
    try {
      const out = await execute(i, true);
      samples.push(out.ms);
      lastUnits = out.units;
    } catch {
      errors += 1;
    }
  }
  return summarize(name, samples, errors, lastUnits);
}

function buildFourKbMarkdownReply(turnIndex: number): string {
  const sections: string[] = [
    `## Turn ${turnIndex} Architecture Notes`,
    `Reviewed \`src-tauri/src/chat/mod.rs\` and [the storage layer](https://example.local/docs/${turnIndex}).`,
    "",
    "- **Invariant**: keep `sessions_by_project` normalized without duplicating entries.",
    "- *Observation*: avoid full DOM walks during scroll frames.",
    "",
    "```ts",
    `export function computeTurnHash_${turnIndex}(input: string): number {`,
    "  let acc = 2166136261;",
    "  for (let i = 0; i < input.length; i += 1) {",
    "    acc ^= input.charCodeAt(i);",
    "    acc = Math.imul(acc, 16777619);",
    "  }",
    "  return acc >>> 0;",
    "}",
    "```",
    "",
  ];
  const filler =
    "Profiling confirmed that repeated regex passes over multi-kilobyte markdown replies dominate main-thread time when transcripts exceed two hundred turns with inline `code_spans`, **bold labels**, and [reference links](https://example.local/ref). ";
  let out = sections.join("\n");
  while (out.length < 4096) {
    out += `${filler}\n`;
  }
  return out.slice(0, 4120);
}

function buildSyntheticTurns(
  turnCount: number,
  checkpointCount: number,
  baseTs = 1_750_000_000_000,
): {
  messages: ChatMessageView_Serialize[];
  checkpoints: CheckpointRecord[];
} {
  const messages: ChatMessageView_Serialize[] = [];
  for (let t = 0; t < turnCount; t += 1) {
    const userSeq = t * 2;
    const asstSeq = t * 2 + 1;
    const turnTs = baseTs + t * 60_000;
    messages.push({
      seq: userSeq,
      role: "user",
      parts: [{ type: "text", text: `Investigate latency spike in module_${t} and summarize.` }],
      createdAtMs: turnTs,
    });
    messages.push({
      seq: asstSeq,
      role: "assistant",
      parts: [{ type: "text", text: buildFourKbMarkdownReply(t) }],
      createdAtMs: turnTs + 2_500,
    });
  }

  const checkpoints: CheckpointRecord[] = [];
  const stride = Math.max(1, Math.floor(turnCount / Math.max(1, checkpointCount)));
  for (let c = 0; c < checkpointCount; c += 1) {
    const turnIdx = Math.min(turnCount - 1, c * stride);
    checkpoints.push({
      id: `cp-${c}`,
      sessionId: "bench-session",
      projectId: "bench-project",
      seq: c + 1,
      kind: "mutation",
      toolName: "edit_file",
      summary: `Edit module_${turnIdx}.ts`,
      createdAtMs: baseTs + turnIdx * 60_000 + 1_200,
    });
  }
  return { messages, checkpoints };
}

function buildStreamingMarkdownDocument(): string {
  const lines: string[] = [
    "# Streaming Performance Benchmark Report",
    "",
    "This benchmark streams incremental markdown chunks covering prose, inline `code`, **bold text**, [links](https://example.local/spec), a large TypeScript code fence, and a 30-row GitHub Flavored Markdown table.",
    "",
    "## Implementation Listing",
    "",
    "```ts",
  ];
  for (let i = 0; i < 220; i += 1) {
    if (i % 15 === 0) {
      lines.push(`// Section ${i}: tokenizing hot loop with numeric literals and strings`);
    } else if (i % 5 === 0) {
      lines.push(
        `export async function processChunk_${i}(payload: string, limit = ${100 + i}): Promise<number> {`,
      );
    } else if (i % 5 === 4) {
      lines.push("  return result + 42;");
      lines.push("}");
    } else {
      lines.push(
        `  const item_${i} = payload.slice(0, ${i + 16}) || "fallback_value_${i}"; // len=${i}`,
      );
    }
  }
  lines.push("```", "", "## Metrics Summary", "");
  lines.push("| Metric | Baseline | Target | Notes |");
  lines.push("| --- | ---: | ---: | --- |");
  for (let row = 0; row < 30; row += 1) {
    lines.push(
      `| metric_${row} | ${(row * 3.7 + 12.1).toFixed(1)} ms | ${(row * 1.1 + 4.0).toFixed(1)} ms | row \`#${row}\` verified |`,
    );
  }
  lines.push(
    "",
    "## Conclusion",
    "",
    "All streaming markdown blocks rendered cleanly with balanced fences and complete GFM table rows.",
  );
  return lines.join("\n");
}

function makeProject(index: number, now: number): Project {
  return {
    id: `proj-${index}`,
    name: `Project ${index}`,
    kind: "workspace",
    roots: [`/workspace/proj-${index}`],
    archived: false,
    createdAtMs: now - (index + 1) * 86_400_000,
    updatedAtMs: now - index * 3_600_000,
  };
}

function makeSession(
  projectId: string,
  projIdx: number,
  sessIdx: number,
  now: number,
): SessionSummary_Serialize {
  return {
    id: `sess-${projIdx}-${sessIdx}`,
    projectId,
    parentSessionId: null,
    forkFromSeq: null,
    title: `Session ${projIdx}.${sessIdx} task`,
    modelProvider: "openai",
    modelId: "gpt-4.1",
    credentialKind: "api_key",
    reasoningEffort: null,
    agentName: null,
    systemPromptOverride: null,
    credentialId: null,
    workspaceMode: "inherit",
    worktreePath: null,
    worktreeBranch: null,
    executionDeviceId: null,
    executionSshHost: null,
    isolationMode: "local-checkout",
    agentState: "idle",
    unreadMailCount: 0,
    runtimeKind: "native",
    acpAgentId: null,
    acpSessionId: null,
    integrationThread: null,
    pinned: false,
    archived: false,
    markedUnread: false,
    sortOrder: null,
    lastMessageAtMs: null,
    createdAtMs: now - (sessIdx + 1) * 7_200_000,
    updatedAtMs: now - (sessIdx + 2) * 3_600_000,
  };
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => {
    window.setTimeout(resolve, ms);
  });
}

async function writeJsonOutput(path: string, payload: unknown): Promise<void> {
  const fsMod = "node:fs";
  const pathMod = "node:path";
  const fs = (await import(/* @vite-ignore */ fsMod)) as {
    mkdirSync: (dir: string, options?: { recursive?: boolean }) => void;
    writeFileSync: (file: string, content: string, encoding: string) => void;
  };
  const nodePath = (await import(/* @vite-ignore */ pathMod)) as {
    dirname: (file: string) => string;
  };
  fs.mkdirSync(nodePath.dirname(path), { recursive: true });
  fs.writeFileSync(path, `${JSON.stringify(payload, null, 2)}\n`, "utf8");
}

function ScrollRailHarness({ entries }: { entries: readonly ChatTurnRailEntry[] }) {
  const containerRef = useRef<HTMLDivElement>(null);
  return (
    <div>
      <div ref={containerRef} data-testid="bench-scroll-container">
        {entries.map((entry) => (
          <div key={entry.seq} data-turn-seq={entry.seq}>
            Turn {entry.index}
          </div>
        ))}
      </div>
      <ChatTurnRail entries={entries} scrollContainerRef={containerRef} onJumpToTurn={() => {}} />
    </div>
  );
}

const collectedResults: BenchResult[] = [];

describe.runIf(RUN_BENCH)("frontend performance benchmark harness", () => {
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  afterAll(async () => {
    const header =
      "\n=== FRONTEND PERFORMANCE BENCHMARK SUMMARY ===\n" +
      "Benchmark                              | Runs | Median ms | Min ms   | Max ms   | Errors | Work Units\n" +
      "---------------------------------------+------+-----------+----------+----------+--------+-----------";
    const rows = collectedResults.map((r) => {
      const units = Object.entries(r.work_units)
        .map(([k, v]) => `${k}=${v}`)
        .join(", ");
      return `${r.name.padEnd(38)} | ${String(r.runs).padStart(4)} | ${r.median_ms
        .toFixed(3)
        .padStart(9)} | ${r.min_ms.toFixed(3).padStart(8)} | ${r.max_ms
        .toFixed(3)
        .padStart(8)} | ${String(r.errors).padStart(6)} | ${units}`;
    });
    console.log(`${header}\n${rows.join("\n")}\n`);

    const outPath = benchEnv.SERI_BENCH_OUT;
    if (outPath) {
      await writeJsonOutput(outPath, {
        suite: "frontend",
        generated_at: new Date().toISOString(),
        runtime: {
          node: nodeProcess?.version ?? "unknown",
          platform: nodeProcess?.platform ?? "unknown",
          arch: nodeProcess?.arch ?? "unknown",
        },
        benchmarks: collectedResults,
      });
    }
  });

  it("1. turn_rail_build_300_cold", () => {
    const { messages, checkpoints } = buildSyntheticTurns(300, 50);

    const res = runSyncBench("turn_rail_build_300_cold", 7, {
      setup: () => buildMergedTranscriptItems(messages, {}).transcriptItems,
      run: (transcriptItems) => {
        const entries = buildChatTurnRailEntries(transcriptItems, checkpoints);
        expect(entries.length).toBe(300);
        const withCheckpoint = entries.filter((e) => e.hasCheckpoint).length;
        expect(withCheckpoint).toBeGreaterThanOrEqual(50);
        expect((entries[0]?.replyPreview.length ?? 0) > 20).toBe(true);
        return {
          entries: entries.length,
          checkpoints: checkpoints.length,
          with_checkpoint: withCheckpoint,
        };
      },
    });

    expect(res.errors).toBe(0);
    collectedResults.push(res);
  });

  it("2. turn_rail_build_300_incremental", () => {
    const baseTs = 1_750_000_000_000;
    const { messages, checkpoints } = buildSyntheticTurns(300, 50, baseTs);
    const prevItems = buildMergedTranscriptItems(messages, {}).transcriptItems;
    // Prime any per-item cache on the baseline 300 turns before timing incremental append.
    const baselineEntries = buildChatTurnRailEntries(prevItems, checkpoints);
    expect(baselineEntries.length).toBe(300);

    const res = runSyncBench("turn_rail_build_300_incremental", 7, {
      setup: (iter) => {
        const turnTs = baseTs + (300 + Math.max(0, iter)) * 60_000;
        const appended: ChatMessageView_Serialize[] = [
          ...messages,
          {
            seq: 600,
            role: "user",
            parts: [{ type: "text", text: `Follow-up incremental turn iter=${iter}` }],
            createdAtMs: turnTs,
          },
          {
            seq: 601,
            role: "assistant",
            parts: [{ type: "text", text: buildFourKbMarkdownReply(300 + iter) }],
            createdAtMs: turnTs + 2_000,
          },
        ];
        const nextItems = buildMergedTranscriptItems(appended, {}, prevItems).transcriptItems;
        let sharedCount = 0;
        for (let i = 0; i < prevItems.length; i += 1) {
          if (nextItems[i] === prevItems[i]) {
            sharedCount += 1;
          }
        }
        expect(sharedCount).toBe(prevItems.length);
        return { nextItems, sharedCount };
      },
      run: ({ nextItems, sharedCount }) => {
        const entries = buildChatTurnRailEntries(nextItems, checkpoints);
        expect(entries.length).toBe(301);
        return {
          total_entries: entries.length,
          shared_items: sharedCount,
          new_turns: 1,
        };
      },
    });

    expect(res.errors).toBe(0);
    collectedResults.push(res);
  });

  it("3. turn_rail_scroll_200_turns", () => {
    const entries: ChatTurnRailEntry[] = Array.from({ length: 200 }, (_, i) => ({
      index: i + 1,
      seq: i * 2,
      prompt: `Turn ${i + 1} prompt`,
      replyPreview: `Turn ${i + 1} reply preview summary`,
      createdAtMs: 1_750_000_000_000 + i * 60_000,
      hasCheckpoint: i % 10 === 0,
      isMajor: i % 10 === 0,
    }));

    const res = runSyncBench("turn_rail_scroll_200_turns", 7, {
      setup: () => {
        const rafQueue: FrameRequestCallback[] = [];
        let rafIdCounter = 1;
        const rafSpy = vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
          rafQueue.push(cb);
          return rafIdCounter++;
        });
        const cancelRafSpy = vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => {});

        const rendered = render(<ScrollRailHarness entries={entries} />);
        const container = rendered.getByTestId("bench-scroll-container");
        const turnNodes = Array.from(container.querySelectorAll<HTMLElement>("[data-turn-seq]"));
        expect(turnNodes.length).toBe(200);

        let currentScrollTop = 0;
        Object.defineProperty(container, "scrollHeight", { value: 40_000, configurable: true });
        Object.defineProperty(container, "clientHeight", { value: 800, configurable: true });
        Object.defineProperty(container, "scrollTop", {
          get: () => currentScrollTop,
          set: (val: number) => {
            currentScrollTop = val;
          },
          configurable: true,
        });

        let rectReads = 0;
        const makeRect = (top: number): DOMRect =>
          ({
            top,
            bottom: top + 160,
            left: 0,
            right: 600,
            width: 600,
            height: 160,
            x: 0,
            y: top,
            toJSON: () => ({}),
          }) as DOMRect;

        container.getBoundingClientRect = () => {
          rectReads += 1;
          return makeRect(0);
        };

        for (let i = 0; i < turnNodes.length; i += 1) {
          const node = turnNodes[i];
          if (!node) continue;
          const baseTop = i * 180;
          node.getBoundingClientRect = () => {
            rectReads += 1;
            return makeRect(baseTop - currentScrollTop);
          };
        }

        const qsaSpy = vi.spyOn(container, "querySelectorAll");
        qsaSpy.mockClear();
        rectReads = 0;
        rafQueue.length = 0;

        return {
          container,
          turnNodes,
          rafQueue,
          qsaSpy,
          rafSpy,
          cancelRafSpy,
          unmount: rendered.unmount,
          setScrollTop: (val: number) => {
            currentScrollTop = val;
          },
          getRectReads: () => rectReads,
        };
      },
      run: (ctx) => {
        const frames = 50;
        for (let frame = 0; frame < frames; frame += 1) {
          ctx.setScrollTop(Math.floor((frame / (frames - 1)) * 34_000));
          act(() => {
            fireEvent.scroll(ctx.container);
            while (ctx.rafQueue.length > 0) {
              const cb = ctx.rafQueue.shift();
              cb?.(performance.now());
            }
          });
        }
        return {
          scroll_frames: frames,
          turn_nodes: ctx.turnNodes.length,
          query_selector_all_calls: ctx.qsaSpy.mock.calls.length,
          get_bounding_client_rect_calls: ctx.getRectReads(),
        };
      },
      teardown: (ctx) => {
        ctx.unmount();
        ctx.rafSpy.mockRestore();
        ctx.cancelRafSpy.mockRestore();
        ctx.qsaSpy.mockRestore();
      },
    });

    expect(res.errors).toBe(0);
    collectedResults.push(res);
  });

  it("4. markdown_streaming_400_chunks", { timeout: 90_000 }, () => {
    const fullDoc = buildStreamingMarkdownDocument();
    const totalChunks = 400;
    const chunkStep = Math.max(1, Math.ceil(fullDoc.length / totalChunks));
    const chunks: string[] = [];
    for (let i = 1; i <= totalChunks; i += 1) {
      chunks.push(fullDoc.slice(0, Math.min(fullDoc.length, i * chunkStep)));
    }
    expect(chunks.length).toBe(400);
    expect(chunks[chunks.length - 1]).toBe(fullDoc);

    const res = runSyncBench("markdown_streaming_400_chunks", 7, {
      setup: () => {
        __clearTokenizeLineCacheForTests();
        const first = chunks[0] ?? "";
        return render(<MarkdownContent content={first} />);
      },
      run: ({ rerender, container }) => {
        for (let i = 1; i < chunks.length; i += 1) {
          rerender(<MarkdownContent content={chunks[i] ?? ""} />);
        }
        const tables = container.querySelectorAll("table").length;
        const rows = container.querySelectorAll("tbody tr").length;
        const codeBlocks = container.querySelectorAll("pre").length;
        expect(tables).toBeGreaterThanOrEqual(1);
        expect(rows).toBe(30);
        expect(codeBlocks).toBeGreaterThanOrEqual(1);
        return {
          chunks: chunks.length,
          doc_chars: fullDoc.length,
          table_rows: rows,
          code_blocks: codeBlocks,
        };
      },
      teardown: ({ unmount }) => {
        unmount();
      },
    });

    expect(res.errors).toBe(0);
    collectedResults.push(res);
  });

  it("5. store_session_state_1000_events", () => {
    const now = 1_750_000_000_000;
    const projectCount = 10;
    const sessionsPerProject = 30;
    const projects: Project[] = Array.from({ length: projectCount }, (_, p) => makeProject(p, now));
    const baseSessionsByProject: Record<string, SessionSummary_Serialize[]> = {
      [GENERAL_PROJECT_ID]: [],
    };
    const allSessions: SessionSummary_Serialize[] = [];
    for (let p = 0; p < projectCount; p += 1) {
      const pid = `proj-${p}`;
      const list = Array.from({ length: sessionsPerProject }, (_, s) =>
        makeSession(pid, p, s, now),
      );
      baseSessionsByProject[pid] = list;
      allSessions.push(...list);
    }

    const res = runSyncBench("store_session_state_1000_events", 7, {
      setup: () => {
        const client = createPreviewClient({ projects, sessions: allSessions });
        const store = createAppStore(client);
        store.setState({
          projects,
          activeProjectId: "proj-0",
          activeSessionId: null,
          sessionsByProject: Object.fromEntries(
            Object.entries(baseSessionsByProject).map(([k, list]) => [
              k,
              list.map((s) => ({ ...s })),
            ]),
          ),
        });
        let notifications = 0;
        const unsubscribe = store.subscribe(() => {
          notifications += 1;
        });
        return { store, unsubscribe, getNotifications: () => notifications };
      },
      run: ({ store, getNotifications }) => {
        let realChanges = 0;
        let noopUpdates = 0;
        const totalEvents = 1000;
        for (let i = 0; i < totalEvents; i += 1) {
          const target = allSessions[i % allSessions.length];
          if (!target) continue;
          const isNoop = i % 2 === 1;
          const current = store.getState().sessionsById[target.id] ?? target;
          const currentAgentState = current.agentState ?? "idle";
          const currentUnread = current.unreadMailCount ?? 0;
          if (isNoop) {
            noopUpdates += 1;
            store.getState().handleSessionStateChanged({
              sessionId: current.id,
              projectId: current.projectId,
              agentState: currentAgentState,
              unreadMailCount: currentUnread,
              updatedAtMs: current.updatedAtMs,
            });
          } else {
            realChanges += 1;
            const nextState = currentAgentState === "idle" ? "working" : "idle";
            store.getState().handleSessionStateChanged({
              sessionId: current.id,
              projectId: current.projectId,
              agentState: nextState,
              unreadMailCount: (currentUnread + 1) % 5,
              updatedAtMs: current.updatedAtMs + 1000,
            });
          }
        }
        expect(realChanges + noopUpdates).toBe(1000);
        return {
          events_dispatched: totalEvents,
          sessions: allSessions.length,
          real_changes: realChanges,
          noop_updates: noopUpdates,
          store_notifications: getNotifications(),
        };
      },
      teardown: ({ unsubscribe }) => {
        unsubscribe();
      },
    });

    expect(res.errors).toBe(0);
    collectedResults.push(res);
  });

  it("6. sidebar_render_200_sessions", async () => {
    const now = 1_750_000_000_000;
    const projectCount = 5;
    const sessionsPerProject = 40;
    const projects: Project[] = Array.from({ length: projectCount }, (_, p) => makeProject(p, now));
    const sessionsByProject: Record<string, SessionSummary_Serialize[]> = {
      [GENERAL_PROJECT_ID]: [],
    };
    const allSessions: SessionSummary_Serialize[] = [];
    for (let p = 0; p < projectCount; p += 1) {
      const pid = `proj-${p}`;
      const list = Array.from({ length: sessionsPerProject }, (_, s) =>
        makeSession(pid, p, s, now),
      );
      sessionsByProject[pid] = list;
      allSessions.push(...list);
    }

    const res = await runAsyncBench("sidebar_render_200_sessions", 7, {
      setup: () => {
        const client = createPreviewClient({ projects, sessions: allSessions });
        const store = createAppStore(client);
        store.setState({
          sidebarOpen: true,
          projects,
          activeProjectId: "proj-0",
          activeSessionId: "sess-0-0",
          sessionsByProject: Object.fromEntries(
            Object.entries(sessionsByProject).map(([k, list]) => [k, list.map((s) => ({ ...s }))]),
          ),
          updateCheckResult: {
            status: "available",
            currentVersion: "0.1.0-beta.6",
            latestVersion: "0.1.0-beta.7",
            notes: "Perf release",
          },
        });

        let sidebarCommits = 0;
        let profilerActualMs = 0;
        const onRender: ProfilerOnRenderCallback = (_id, phase, actualDuration) => {
          if (phase === "update") {
            sidebarCommits += 1;
            profilerActualMs += actualDuration;
          }
        };

        const rendered = render(
          <AppStoreContext.Provider value={store}>
            <Profiler id="sidebar-bench" onRender={onRender}>
              <Sidebar />
            </Profiler>
          </AppStoreContext.Provider>,
        );

        const renderedRows = rendered.container.querySelectorAll(
          "ul[data-testid^='project-sessions-'] > li",
        ).length;
        expect(renderedRows).toBe(200);
        sidebarCommits = 0;
        profilerActualMs = 0;

        return {
          store,
          rendered,
          renderedRows,
          getCommits: () => sidebarCommits,
          getActualMs: () => profilerActualMs,
        };
      },
      run: async ({ store, rendered, renderedRows, getCommits, getActualMs }) => {
        // 1) Click 1 session row
        const targetBtn = rendered.getByTestId("session-item-sess-0-1");
        await act(async () => {
          fireEvent.click(targetBtn);
          await Promise.resolve();
        });
        expect(store.getState().activeSessionId).toBe("sess-0-1");

        // 2) Fire 5 handleSessionStateChanged events
        for (let i = 0; i < 5; i += 1) {
          const sess = allSessions[10 + i * 40];
          if (!sess) continue;
          act(() => {
            store.getState().handleSessionStateChanged({
              sessionId: sess.id,
              projectId: sess.projectId,
              agentState: i % 2 === 0 ? "working" : "idle",
              unreadMailCount: i + 1,
              updatedAtMs: now + (i + 1) * 1000,
            });
          });
        }

        // 3) Fire 5 handleUpdateProgressEvent download ticks
        for (let tick = 1; tick <= 5; tick += 1) {
          act(() => {
            store.getState().handleUpdateProgressEvent({
              stage: "downloading",
              downloadedBytes: tick * 2_000_000,
              totalBytes: 10_000_000,
              percent: tick * 20,
            });
          });
        }

        const commits = getCommits();
        return {
          visible_rows: renderedRows,
          sidebar_update_commits: commits,
          estimated_row_reconciliations: commits * renderedRows,
          profiler_actual_ms: round3(getActualMs()),
        };
      },
      teardown: ({ rendered }) => {
        rendered.unmount();
      },
    });

    expect(res.errors).toBe(0);
    collectedResults.push(res);
  });

  it("7. relative_time_30s_tick_200_nodes", () => {
    const baseNow = 1_750_000_000_000;
    const twoHoursMs = 2 * 3_600_000;
    const fourteenDaysMs = 14 * 86_400_000;
    const timestamps = Array.from({ length: 200 }, (_, i) => {
      const ageMs = twoHoursMs + Math.floor(((fourteenDaysMs - twoHoursMs) * i) / 199);
      return baseNow - ageMs;
    });

    const res = runSyncBench("relative_time_30s_tick_200_nodes", 7, {
      setup: () => {
        vi.useFakeTimers({
          toFake: ["Date", "setTimeout", "clearTimeout", "setInterval", "clearInterval"],
        });
        vi.setSystemTime(baseNow);

        let rerenderedNodes = 0;
        const onNodeRender: ProfilerOnRenderCallback = (_id, phase) => {
          if (phase === "update") {
            rerenderedNodes += 1;
          }
        };

        const rendered = render(
          <div>
            {timestamps.map((ts, idx) => (
              <Profiler key={ts} id={`rt-${idx}`} onRender={onNodeRender}>
                <RelativeTime timestampMs={ts} variant="ago" intervalMs={30_000} />
              </Profiler>
            ))}
          </div>,
        );

        const timeNodes = rendered.container.querySelectorAll("time");
        expect(timeNodes.length).toBe(200);
        rerenderedNodes = 0;

        return {
          rendered,
          timeNodes,
          getRerenders: () => rerenderedNodes,
        };
      },
      run: ({ timeNodes, getRerenders }) => {
        act(() => {
          vi.advanceTimersByTime(30_000);
        });
        expect(timeNodes[0]?.textContent).toBe("2h ago");
        expect(timeNodes[199]?.textContent).toBe("2w ago");
        return {
          mounted_nodes: timeNodes.length,
          rerendered_nodes: getRerenders(),
        };
      },
      teardown: ({ rendered }) => {
        rendered.unmount();
        vi.useRealTimers();
      },
    });

    expect(res.errors).toBe(0);
    collectedResults.push(res);
  });

  it("8. bootstrap_to_finish_startup_latency", { timeout: 30_000 }, async () => {
    const now = 1_750_000_000_000;
    const projects: Project[] = [makeProject(0, now), makeProject(1, now), makeProject(2, now)];
    const sessions: SessionSummary_Serialize[] = [
      makeSession(GENERAL_PROJECT_ID, 99, 0, now),
      makeSession("proj-0", 0, 0, now),
      makeSession("proj-1", 1, 0, now),
      makeSession("proj-2", 2, 0, now),
    ];

    const res = await runAsyncBench("bootstrap_to_finish_startup_latency", 7, {
      setup: () => {
        const origConsoleError = console.error;
        const consoleSpy = vi.spyOn(console, "error").mockImplementation((...args: unknown[]) => {
          const first = typeof args[0] === "string" ? args[0] : "";
          if (first.includes("not wrapped in act")) {
            return;
          }
          origConsoleError(...args);
        });
        const baseClient = createPreviewClient({ projects, sessions });
        let finishStartupCalls = 0;
        let resolveFinish!: () => void;
        const finishCalled = new Promise<void>((resolve) => {
          resolveFinish = resolve;
        });
        const backgroundPromises: Promise<unknown>[] = [];
        const trackBg = <T,>(promise: Promise<T>): Promise<T> => {
          backgroundPromises.push(promise.catch(() => {}));
          return promise;
        };

        const wrappedClient = {
          ...baseClient,
          appInfo: async () => {
            await delay(5);
            return baseClient.appInfo();
          },
          listProjects: async (includeArchived: boolean) => {
            await delay(5);
            return baseClient.listProjects(includeArchived);
          },
          listSessions: (projectId: string) => {
            const isPrimary = projectId === GENERAL_PROJECT_ID;
            const p = (async () => {
              await delay(isPrimary ? 5 : 120);
              return baseClient.listSessions(projectId);
            })();
            return isPrimary ? p : trackBg(p);
          },
          loadSessionTranscript: async (sessionId: string) => {
            await delay(5);
            return baseClient.loadSessionTranscript(sessionId);
          },
          listSessionMailActivity: async (sessionId: string, limit?: number) => {
            await delay(5);
            return baseClient.listSessionMailActivity(sessionId, limit);
          },
          listActiveSkills: (projectId: string) =>
            trackBg(
              (async () => {
                await delay(120);
                return baseClient.listActiveSkills(projectId);
              })(),
            ),
          listPendingReviews: () =>
            trackBg(
              (async () => {
                await delay(120);
                return baseClient.listPendingReviews();
              })(),
            ),
          listProviderStatuses: () =>
            trackBg(
              (async () => {
                await delay(120);
                return baseClient.listProviderStatuses();
              })(),
            ),
          listExternalRuntimes: () =>
            trackBg(
              (async () => {
                await delay(120);
                return baseClient.listExternalRuntimes();
              })(),
            ),
          listCredentialAccounts: () =>
            trackBg(
              (async () => {
                await delay(120);
                return baseClient.listCredentialAccounts();
              })(),
            ),
          listCatalogModels: (includeHidden: boolean) =>
            trackBg(
              (async () => {
                await delay(120);
                return baseClient.listCatalogModels(includeHidden);
              })(),
            ),
          getModelVisibility: () =>
            trackBg(
              (async () => {
                await delay(120);
                return baseClient.getModelVisibility();
              })(),
            ),
          getPermissionPolicy: (projectId: string | null) =>
            trackBg(
              (async () => {
                await delay(120);
                return baseClient.getPermissionPolicy(projectId);
              })(),
            ),
          finishStartup: async () => {
            finishStartupCalls += 1;
            await baseClient.finishStartup();
            resolveFinish();
          },
        };

        const store = createAppStore(wrappedClient);
        return {
          store,
          consoleSpy,
          finishCalled,
          backgroundPromises,
          getFinishCalls: () => finishStartupCalls,
          unmountRef: { current: null as null | (() => void) },
        };
      },
      run: async (ctx) => {
        const rendered = render(<App store={ctx.store} />);
        ctx.unmountRef.current = rendered.unmount;
        await ctx.finishCalled;
        expect(ctx.getFinishCalls()).toBe(1);
        expect(ctx.store.getState().loading).toBe(false);
        return {
          projects: ctx.store.getState().projects.length,
          critical_delay_ms: 5,
          non_critical_delay_ms: 120,
          finish_startup_calls: ctx.getFinishCalls(),
        };
      },
      teardown: async (ctx) => {
        ctx.unmountRef.current?.();
        await Promise.all(ctx.backgroundPromises);
        ctx.consoleSpy.mockRestore();
      },
    });

    expect(res.errors).toBe(0);
    collectedResults.push(res);
  });
});

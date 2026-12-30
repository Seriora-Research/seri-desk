import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  InterruptRequest_Deserialize,
  InterruptResponse_Deserialize,
  TerminalMeta_Serialize,
  TerminalStreamEvent_Deserialize,
} from "../../bindings/tauri";

// Lightweight xterm stub for jsdom (real WebGL + Canvas rendering is verified in verify-seri E2E).
vi.mock("@xterm/xterm", () => {
  class MockTerminal {
    cols = 100;
    rows = 32;
    options: Record<string, unknown> = {};
    unicode = { activeVersion: "11" };
    buffer = { active: { getLine: () => null } };
    parser = {
      registerCsiHandler: () => ({ dispose: () => {} }),
    };
    private dataListeners: Array<(data: string) => void> = [];
    private written: string[] = [];

    loadAddon(addon: { activate?: (t: unknown) => void }) {
      addon.activate?.(this);
    }
    open(el: HTMLElement) {
      const box = document.createElement("div");
      box.className = "xterm-mock-surface";
      el.appendChild(box);
    }
    registerLinkProvider() {
      return { dispose: () => {} };
    }
    attachCustomKeyEventHandler() {}
    onData(cb: (data: string) => void) {
      this.dataListeners.push(cb);
      return {
        dispose: () => {
          this.dataListeners = this.dataListeners.filter((f) => f !== cb);
        },
      };
    }
    write(chunk: string | Uint8Array) {
      this.written.push(typeof chunk === "string" ? chunk : new TextDecoder().decode(chunk));
    }
    reset() {
      this.written = [];
    }
    scrollToBottom() {}
    focus() {}
    hasSelection() {
      return false;
    }
    getSelection() {
      return "";
    }
    clearSelection() {}
    paste(text: string) {
      for (const cb of this.dataListeners) cb(text);
    }
    dispose() {
      this.dataListeners = [];
    }
  }
  return { Terminal: MockTerminal };
});

vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class {
    activate() {}
    fit() {}
    dispose() {}
  },
}));

vi.mock("@xterm/addon-webgl", () => ({
  WebglAddon: class {
    activate() {}
    onContextLoss() {}
    dispose() {}
  },
}));

vi.mock("@xterm/addon-search", () => ({
  SearchAddon: class {
    activate() {}
    findNext(q: string) {
      return q.length > 0;
    }
    findPrevious(q: string) {
      return q.length > 0;
    }
    dispose() {}
  },
}));

vi.mock("@xterm/addon-web-links", () => ({
  WebLinksAddon: class {
    activate() {}
    dispose() {}
  },
}));

vi.mock("@xterm/addon-unicode11", () => ({
  Unicode11Addon: class {
    activate() {}
    dispose() {}
  },
}));

import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";
import { InterruptCard } from "../interrupts/InterruptCard";
import { TerminalStreamSession } from "./terminalStreamRegistry";

afterEach(() => {
  cleanup();
});

function makeAgentTerminal(
  overrides: Partial<TerminalMeta_Serialize> = {},
): TerminalMeta_Serialize {
  const now = Date.now();
  return {
    id: "term-agent-1",
    projectId: "general",
    sessionId: "sess-1",
    subagentRunId: null,
    scope: "session",
    kind: "shell",
    label: "dev-server",
    title: "PowerShell 7",
    shellId: "pwsh",
    shellLabel: "PowerShell 7",
    shellFamily: "power-shell",
    initialCwd: "/workspace",
    currentCwd: "/workspace",
    command: "pnpm dev",
    workerLabel: null,
    worktreeBranch: null,
    size: { cols: 100, rows: 32 },
    lease: {
      kind: "agent-owned",
      sessionId: "sess-1",
      turnId: null,
      activeCallId: null,
      leaseEpoch: 1,
    },
    activity: { kind: "running", foregroundProcess: "node" },
    altScreen: false,
    exitCode: null,
    startedAtMs: now,
    finishedAtMs: null,
    lastActivityAtMs: now,
    outputBytes: 128,
    unreadLines: 2,
    tailPreview: "ready on http://localhost:1420",
    ...overrides,
  };
}

describe("Phase 17 Right-Split Terminal UI", () => {
  it("stays closed and unmounted by default and NEVER auto-opens on agent terminal events or handoffs", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("header-terminal-toggle-btn")).toBeInTheDocument();
    });
    expect(screen.queryByTestId("terminal-split-pane")).not.toBeInTheDocument();
    expect(store.getState().terminalSplitOpen).toBe(false);

    // Agent spawns a running terminal -> metadata updates, header dot appears, pane stays CLOSED.
    act(() => {
      store.getState().handleTerminalsUpdated([makeAgentTerminal()]);
    });
    expect(store.getState().terminalSplitOpen).toBe(false);
    expect(screen.queryByTestId("terminal-split-pane")).not.toBeInTheDocument();

    // Agent requests human terminal handoff -> pane STILL stays CLOSED until user clicks Open.
    act(() => {
      store.getState().handleSessionInterruptRequested({
        sessionId: "sess-1",
        projectId: "general",
        request: {
          kind: "terminal-handoff",
          interruptId: "int-term-1",
          terminalId: "term-agent-1",
          reason: "secret-prompt",
          title: "Enter SSH passphrase",
          instructions: "Open terminal and type your passphrase.",
          detectedPrompt: "Enter passphrase:",
        },
      });
    });
    expect(store.getState().terminalSplitOpen).toBe(false);
    expect(screen.queryByTestId("terminal-split-pane")).not.toBeInTheDocument();
  });

  it("opens explicitly in the right split, spawns OS shells from picker, and enforces mutual exclusion with CodeSplitPane", async () => {
    const client = createPreviewClient({
      workspaceFiles: { "src/main.rs": "fn main() {}\n" },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const toggleBtn = await screen.findByTestId("header-terminal-toggle-btn");
    fireEvent.click(toggleBtn);

    expect(await screen.findByTestId("terminal-split-pane")).toBeInTheDocument();
    await waitFor(() => {
      expect(store.getState().terminals.length).toBeGreaterThanOrEqual(1);
    });

    // Open OS shell picker dropdown and launch Git Bash tab.
    fireEvent.click(screen.getByTestId("terminal-shell-picker-btn"));
    const pickerMenu = await screen.findByTestId("terminal-shell-picker-menu");
    expect(pickerMenu).toHaveTextContent("PowerShell 7");
    expect(pickerMenu).toHaveTextContent("Git Bash");
    expect(pickerMenu).toHaveTextContent("Command Prompt");

    fireEvent.click(screen.getByTestId("terminal-shell-option-git-bash"));
    await waitFor(() => {
      expect(store.getState().terminals).toHaveLength(2);
    });

    // Opening CodeSplitPane closes TerminalSplitPane (mutually exclusive right split slot).
    act(() => {
      store.getState().openCodeFile("src/main.rs", 1, 1);
    });
    await waitFor(() => {
      expect(store.getState().terminalSplitOpen).toBe(false);
      expect(screen.queryByTestId("terminal-split-pane")).not.toBeInTheDocument();
      expect(screen.getByTestId("code-split-pane")).toBeInTheDocument();
    });

    // Re-opening terminal closes CodeSplitPane cleanly.
    fireEvent.click(screen.getByTestId("header-terminal-toggle-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("terminal-split-pane")).toBeInTheDocument();
      expect(screen.queryByTestId("code-split-pane")).not.toBeInTheDocument();
    });

    // Hiding pane unmounts it while keeping PTYs alive in metadata.
    fireEvent.click(screen.getByTestId("terminal-split-hide-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("terminal-split-pane")).not.toBeInTheDocument();
    });
    expect(store.getState().terminals).toHaveLength(2);
  });

  it("supports Take Control, private Share toggle, and Hand back on agent-owned terminals", async () => {
    const agentTerm = makeAgentTerminal({ sessionId: null });
    const client = createPreviewClient({ terminals: [agentTerm] });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("header-terminal-toggle-btn")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("header-terminal-toggle-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("terminal-ownership-badge")).toHaveTextContent("Agent controlling");
    });

    fireEvent.click(screen.getByTestId("terminal-take-control-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("terminal-ownership-badge")).toHaveTextContent("You controlling");
      expect(screen.getByTestId("terminal-share-toggle-btn")).toHaveTextContent("Private");
    });

    fireEvent.click(screen.getByTestId("terminal-share-toggle-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("terminal-share-toggle-btn")).toHaveTextContent("Shared");
    });
  });

  it("renders TerminalHandoffCard with explicit Open terminal button and resolves Continue", async () => {
    const resolved: Array<{ id: string; response: InterruptResponse_Deserialize }> = [];
    const onFocusTerminal = vi.fn();
    const request: InterruptRequest_Deserialize = {
      kind: "terminal-handoff",
      interruptId: "int-handoff-1",
      terminalId: "term-7",
      reason: "secret-prompt",
      title: "Enter npm OTP",
      instructions: "Complete authentication in the terminal pane.",
      detectedPrompt: "One-time password:",
    };

    render(
      <InterruptCard
        request={request}
        onResolve={async (id, response) => {
          resolved.push({ id, response });
        }}
        onFocusTerminal={onFocusTerminal}
      />,
    );

    expect(screen.getByTestId("terminal-handoff-card")).toHaveTextContent(
      "Secret-blind quarantine active",
    );
    fireEvent.click(screen.getByTestId("terminal-handoff-open-btn"));
    expect(onFocusTerminal).toHaveBeenCalledWith("term-7");

    fireEvent.click(screen.getByTestId("terminal-handoff-card-continue"));
    await waitFor(() => {
      expect(resolved).toEqual([
        {
          id: "int-handoff-1",
          response: { kind: "terminal-handoff-decision", action: "continue", note: null },
        },
      ]);
    });
  });

  it("batches TerminalStreamSession flow-control ACKs at 64 KiB and fences stale tab callbacks", async () => {
    const acks: Array<{ id: string; seq: number; bytes: number }> = [];
    const listeners = new Map<string, (ev: TerminalStreamEvent_Deserialize) => void>();
    const session = new TerminalStreamSession({
      attach: async (terminalId, _cols, _rows, onEvent) => {
        listeners.set(terminalId, onEvent);
        return makeAgentTerminal({ id: terminalId });
      },
      detach: async (terminalId) => {
        listeners.delete(terminalId);
      },
      ack: async (terminalId, seq, ackedBytes) => {
        acks.push({ id: terminalId, seq, bytes: ackedBytes });
      },
    });

    const received: string[] = [];
    await session.attach("term-a", 80, 24, {
      onSnapshot: (ansi) => received.push(`snap:${ansi}`),
      onData: (chunk) => received.push(typeof chunk === "string" ? chunk : "bin"),
      onClosed: () => received.push("closed"),
    });

    const emitA = listeners.get("term-a");
    emitA?.({ kind: "snapshot", seq: 1, ansi: "INIT", cols: 80, rows: 24, dropped_bytes: 0 });
    emitA?.({ kind: "deltaUtf8", seq: 2, data: "a".repeat(40_000), byte_len: 40_000 });
    expect(acks).toHaveLength(0);
    emitA?.({ kind: "deltaUtf8", seq: 3, data: "b".repeat(30_000), byte_len: 30_000 });
    expect(acks).toEqual([{ id: "term-a", seq: 3, bytes: 70_000 }]);

    // Switching to term-b fences late callbacks from term-a.
    await session.attach("term-b", 80, 24, {
      onSnapshot: (ansi) => received.push(`snapB:${ansi}`),
      onData: (chunk) => received.push(`B:${String(chunk)}`),
      onClosed: () => {},
    });
    emitA?.({ kind: "deltaUtf8", seq: 4, data: "STALE", byte_len: 5 });
    expect(received.some((x) => x.includes("STALE"))).toBe(false);

    await session.detach();
  });
});

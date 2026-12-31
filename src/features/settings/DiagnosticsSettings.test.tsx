import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { DiagnosticCheck_Serialize, DiagnosticsReport_Serialize } from "../../bindings/tauri";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { DiagnosticsSettings } from "./DiagnosticsSettings";

function makeReport(checks: DiagnosticCheck_Serialize[]): DiagnosticsReport_Serialize {
  return {
    checkedAtMs: 1_700_000_100_000,
    checks,
    storage: {
      dbBytes: 2 * 1024 * 1024,
      artifactsBytes: 4 * 1024 * 1024,
      checkpointsBytes: 6 * 1024 * 1024,
      totalBytes: 12 * 1024 * 1024,
    },
    secretScan: {
      dbMessagesAffected: 0,
      dbRecapsAffected: 0,
      memoryFilesAffected: 0,
      totalHits: 0,
      findingsByKind: {},
    },
  };
}

const HEALTHY_CHECKS: DiagnosticCheck_Serialize[] = [
  {
    id: "sqlite-integrity",
    title: "SQLite Integrity",
    status: "ok",
    summary: "Foreign keys and messages_fts index verified cleanly.",
    details: ["PRAGMA foreign_key_check: 0 violations", "messages_fts integrity-check: ok"],
    actionHint: null,
  },
  {
    id: "credentials",
    title: "OS Keychain & Credentials",
    status: "ok",
    summary: "2 API key(s) and 1 OAuth subscription(s) ready.",
    details: ["API keys configured (2): OpenAI (Work), Anthropic (Personal)"],
    actionHint: null,
  },
  {
    id: "local-endpoints",
    title: "Local Model Endpoints",
    status: "info",
    summary: "No local model endpoints configured.",
    details: [],
    actionHint: null,
  },
  {
    id: "acp-runtime",
    title: "Google Antigravity (ACP)",
    status: "ok",
    summary: "Detected `agy` 0.4.2 (3 cached model(s)).",
    details: ["Binary: C:\\Users\\demo\\agy.exe", "Process state: idle (lazy) · Cached models: 3"],
    actionHint: null,
  },
  {
    id: "lsp-servers",
    title: "Code Intelligence (LSP)",
    status: "info",
    summary: "No local LSP servers detected (0 subprocesses running).",
    details: [
      "TypeScript: not installed (npm i -g typescript-language-server)",
      "Rust: not installed (rustup component add rust-analyzer)",
    ],
    actionHint: "Install rust-analyzer, typescript-language-server, pyright, gopls, or clangd",
  },
  {
    id: "browser-cdp",
    title: "Native Browser (CDP)",
    status: "ok",
    summary: "Detected Chrome · 0 active session(s) (ephemeral profile, lazy).",
    details: ["Browser: Chrome (C:\\Program Files\\Google\\Chrome\\chrome.exe)"],
    actionHint: null,
  },
  {
    id: "native-terminal",
    title: "Native Integrated Terminal",
    status: "ok",
    summary: "3 shell(s) detected (default: PowerShell) · 0 active PTY(s) · KILL_ON_JOB_CLOSE.",
    details: ["OS containment (KILL_ON_JOB_CLOSE): Windows Job Object"],
    actionHint: null,
  },
  {
    id: "extensions-trust",
    title: "Plugins, MCP & Hooks Trust",
    status: "ok",
    summary: "1 enabled plugin(s), 2 MCP server(s), 0 trusted hook dir(s).",
    details: ["Plugins: 1 enabled / 1 installed"],
    actionHint: null,
  },
  {
    id: "worktrees",
    title: "Session Git Worktrees",
    status: "ok",
    summary: "0 active session worktree(s), 0 orphaned directories.",
    details: [],
    actionHint: null,
  },
  {
    id: "storage-footprint",
    title: "Storage Footprint",
    status: "ok",
    summary: "Total 12.40 MiB across SQLite, artifacts, and checkpoints.",
    details: ["seri.db (+ WAL/SHM): 2.00 MiB"],
    actionHint: "Run Storage GC & Compact DB",
  },
  {
    id: "secret-scan",
    title: "Residual Secret Scan",
    status: "ok",
    summary: "No residual secrets detected in SQLite or memory files.",
    details: ["SQLite messages & recaps: clean"],
    actionHint: null,
  },
];

describe("DiagnosticsSettings", () => {
  it("groups healthy checks into Core and Tools, hides raw technical output by default, and reveals details on click", async () => {
    const store = createAppStore(
      createPreviewClient({
        diagnosticsReport: makeReport(HEALTHY_CHECKS),
      }),
    );

    render(
      <AppStoreContext.Provider value={store}>
        <DiagnosticsSettings />
      </AppStoreContext.Provider>,
    );

    const overview = await screen.findByTestId("diagnostics-health-overview");
    await waitFor(() => {
      expect(overview).toHaveTextContent("Everything looks healthy");
    });
    expect(overview).toHaveTextContent("9 ready");
    expect(overview).toHaveTextContent("2 optional");
    expect(screen.queryByTestId("diagnostics-attention-group")).not.toBeInTheDocument();

    const coreGroup = screen.getByTestId("diagnostics-core-group");
    const toolsGroup = screen.getByTestId("diagnostics-tools-group");

    expect(within(coreGroup).getByTestId("diagnostic-check-sqlite-integrity")).toHaveTextContent(
      "App Database",
    );
    expect(within(coreGroup).getByTestId("diagnostic-check-credentials")).toHaveTextContent(
      "2 API keys and 1 subscription connected.",
    );
    expect(within(coreGroup).getByTestId("diagnostic-check-secret-scan")).toHaveTextContent(
      "No residual secrets detected in chats or memory files.",
    );
    expect(within(coreGroup).getByTestId("diagnostic-check-storage-footprint")).toHaveTextContent(
      "Using 12.40 MB on this computer.",
    );

    expect(within(toolsGroup).getByTestId("diagnostic-check-browser-cdp")).toHaveTextContent(
      "Ready with Chrome.",
    );
    expect(within(toolsGroup).getByTestId("diagnostic-check-native-terminal")).toHaveTextContent(
      "Ready using PowerShell.",
    );
    expect(within(toolsGroup).getByTestId("diagnostic-check-acp-runtime")).toHaveTextContent(
      "Connected with 3 models available.",
    );
    expect(within(toolsGroup).getByTestId("diagnostic-check-lsp-servers")).toHaveTextContent(
      "Optional",
    );

    expect(screen.queryByText(/PRAGMA foreign_key_check/)).not.toBeInTheDocument();
    expect(screen.queryByText(/KILL_ON_JOB_CLOSE/)).not.toBeInTheDocument();
    expect(screen.queryByText(/npm i -g typescript-language-server/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Install rust-analyzer/)).not.toBeInTheDocument();

    const lspToggle = screen.getByTestId("diagnostic-check-toggle-lsp-servers");
    expect(lspToggle).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(lspToggle);

    expect(lspToggle).toHaveAttribute("aria-expanded", "true");
    const lspDrawer = screen.getByTestId("diagnostic-check-details-lsp-servers");
    expect(lspDrawer).toHaveTextContent("Why this matters");
    expect(lspDrawer).toHaveTextContent("npm i -g typescript-language-server");
    expect(lspDrawer).toHaveTextContent("Install rust-analyzer");

    fireEvent.click(within(lspDrawer).getByTestId("diagnostic-check-link-lsp-servers"));
    expect(store.getState().activeSettingsSection).toBe("extensions");
    expect(store.getState().activeSettingsSubTab).toBe("lsp");

    fireEvent.click(lspToggle);
    expect(lspToggle).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByTestId("diagnostic-check-details-lsp-servers")).not.toBeInTheDocument();
  });

  it("elevates fail before warn in Needs attention, expands them by default with verbatim summaries, and supports Prune Orphans without collapsing", async () => {
    const client = createPreviewClient({
      diagnosticsReport: makeReport([
        {
          id: "worktrees",
          title: "Session Git Worktrees",
          status: "warn",
          summary: "Detected 2 orphaned worktree director(y/ies) on disk.",
          details: ["proj/sess-1: /tmp/wt-1"],
          actionHint: "Prune orphan worktrees",
        },
        {
          id: "sqlite-integrity",
          title: "SQLite Integrity",
          status: "fail",
          summary: "Database integrity check reported errors.",
          details: ["Foreign key error: messages.session_id"],
          actionHint: "Back up seri.db and inspect corrupted records",
        },
        {
          id: "custom-probe",
          title: "Custom Health Probe",
          status: "ok",
          summary: "Custom backend probe passed.",
          details: ["probe=ok"],
          actionHint: null,
        },
      ]),
    });
    const pruneSpy = vi.spyOn(client, "pruneOrphanWorktrees");
    const store = createAppStore(client);

    render(
      <AppStoreContext.Provider value={store}>
        <DiagnosticsSettings />
      </AppStoreContext.Provider>,
    );

    const overview = await screen.findByTestId("diagnostics-health-overview");
    await waitFor(() => {
      expect(overview).toHaveTextContent("2 items need attention");
    });

    const attentionGroup = screen.getByTestId("diagnostics-attention-group");
    const attentionArticles = within(attentionGroup).getAllByRole("article");
    expect(attentionArticles[0]).toHaveAttribute(
      "data-testid",
      "diagnostic-check-sqlite-integrity",
    );
    expect(attentionArticles[1]).toHaveAttribute("data-testid", "diagnostic-check-worktrees");

    expect(screen.getByTestId("diagnostic-check-toggle-sqlite-integrity")).toHaveAttribute(
      "aria-expanded",
      "true",
    );
    expect(screen.getByTestId("diagnostic-check-sqlite-integrity")).toHaveTextContent(
      "Database integrity check reported errors.",
    );
    expect(screen.getByTestId("diagnostic-check-details-sqlite-integrity")).toHaveTextContent(
      "Back up seri.db and inspect corrupted records",
    );

    expect(screen.getByTestId("diagnostic-check-toggle-worktrees")).toHaveAttribute(
      "aria-expanded",
      "true",
    );
    expect(screen.getByTestId("diagnostic-check-worktrees")).toHaveTextContent(
      "Detected 2 orphaned worktree director(y/ies) on disk.",
    );

    fireEvent.click(screen.getByTestId("diagnostics-prune-worktrees-btn"));
    await waitFor(() => {
      expect(pruneSpy).toHaveBeenCalledTimes(1);
    });
    expect(screen.getByTestId("diagnostic-check-toggle-worktrees")).toHaveAttribute(
      "aria-expanded",
      "true",
    );

    const toolsGroup = screen.getByTestId("diagnostics-tools-group");
    expect(within(toolsGroup).getByTestId("diagnostic-check-custom-probe")).toHaveTextContent(
      "Custom Health Probe",
    );
    expect(within(toolsGroup).getByTestId("diagnostic-check-custom-probe")).toHaveTextContent(
      "Custom backend probe passed.",
    );
  });

  it("provides plain-English InfoTooltips for Storage & GC and Secret Scrub", async () => {
    const store = createAppStore(
      createPreviewClient({
        diagnosticsReport: makeReport(HEALTHY_CHECKS),
      }),
    );

    render(
      <AppStoreContext.Provider value={store}>
        <DiagnosticsSettings />
      </AppStoreContext.Provider>,
    );

    await screen.findByTestId("diagnostics-health-overview");

    expect(screen.getByRole("button", { name: "Info about Storage & GC" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Info about Secret Scrub" })).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Info about Trajectory Telemetry" }),
    ).toBeInTheDocument();
  });
});

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type {
  McpServerStatusView,
  McpToolDescriptor,
  PluginSummary_Serialize,
  ReviewProposalView_Serialize,
} from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

const SAMPLE_PROPOSALS: ReviewProposalView_Serialize[] = [
  {
    proposal: {
      id: "rev-1",
      kind: "memory",
      scope: "memory-global",
      projectId: null,
      targetPath: "/data/memories/MEMORY.md",
      title: "Record pnpm convention",
      proposedContent: "- [2026-04-02] Use pnpm for frontend checks.",
      baseSha256: "abc123",
      status: "pending",
      createdAtMs: 1_700_000_000_000,
      resolvedAtMs: null,
    },
    currentContent: "",
    diff: {
      path: "/data/memories/MEMORY.md",
      added: 1,
      removed: 0,
      hunks: [
        {
          header: "@@ -0,0 +1,1 @@",
          lines: [
            {
              kind: "add",
              oldLine: null,
              newLine: 1,
              text: "- [2026-04-02] Use pnpm for frontend checks.",
            },
          ],
        },
      ],
    },
    staleOnDisk: false,
  },
  {
    proposal: {
      id: "rev-2",
      kind: "skill",
      scope: "skill-project",
      projectId: GENERAL_PROJECT_ID,
      targetPath: "/workspace/.seri/skills/release/SKILL.md",
      title: "Add release checklist skill",
      proposedContent: "---\nname: release\ndescription: Release flow\n---\n\nRun checks.",
      baseSha256: "def456",
      status: "pending",
      createdAtMs: 1_700_000_001_000,
      resolvedAtMs: null,
    },
    currentContent: "",
    diff: {
      path: "/workspace/.seri/skills/release/SKILL.md",
      added: 1,
      removed: 0,
      hunks: [
        {
          header: "@@ -0,0 +1,1 @@",
          lines: [{ kind: "add", oldLine: null, newLine: 1, text: "Run checks." }],
        },
      ],
    },
    staleOnDisk: true,
  },
];

const SAMPLE_PLUGINS: PluginSummary_Serialize[] = [
  {
    id: "bundle-alpha",
    name: "Bundle Alpha",
    version: "1.2.0",
    description: "Provides project skills and a local stdio MCP server.",
    installPath: "/data/plugins/bundle-alpha",
    sourceUrl: null,
    globalEnabled: false,
    projectEnabled: null,
    skillCount: 2,
    ruleCount: 1,
    agentCount: 1,
    mcpServerCount: 1,
    hasHooks: true,
    requiresTrustReview: true,
  },
];

const SAMPLE_MCP_SERVERS: McpServerStatusView[] = [
  {
    name: "local-fs",
    transportKind: "stdio",
    displayTarget: "node server.js",
    source: "plugin:bundle-alpha",
    enabled: true,
    removable: false,
    approvedStdio: false,
    toolCount: 1,
    tools: [
      {
        serverName: "local-fs",
        name: "list_notes",
        description: "List workspace notes",
        inputSchema: { type: "object", properties: {} },
        fingerprint: "9a8b7c6d5e4f",
      },
    ],
  },
];

describe("Phase 5 Settings: Pending Review (Memory & Skills) and Plugins & MCP", () => {
  it("shows Settings badge on bootstrap, approves/rejects review proposals, and edits active memory", async () => {
    const approvedCalls: Array<{
      id: string;
      editedContent: string | null;
      expectedBaseSha256: string | null;
    }> = [];
    const rejectedIds: string[] = [];
    const savedMemoryCalls: Array<{ scope: string; content: string }> = [];

    const client = createPreviewClient({
      pendingReviews: SAMPLE_PROPOSALS,
      memoryContents: {
        user: "- [2026-04-01] Prefers concise summaries.",
        global: "- [2026-04-01] Uses Rust workspace.",
        byProject: { [GENERAL_PROJECT_ID]: "- [2026-04-01] General notes." },
      },
      activeSkillsByProject: {
        [GENERAL_PROJECT_ID]: [
          {
            name: "verify-seri",
            description: "Run desktop app verification.",
            argumentHint: "<target>",
            disableModelInvocation: false,
            author: "human",
            path: "/repo/.agents/skills/verify-seri/SKILL.md",
          },
        ],
      },
      onApproveReview: (id, editedContent, expectedBaseSha256) => {
        approvedCalls.push({ id, editedContent, expectedBaseSha256 });
      },
      onRejectReview: (id) => {
        rejectedIds.push(id);
      },
      onSaveMemory: (scope, _projectId, content) => {
        savedMemoryCalls.push({ scope, content });
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    // Dedicated quiet Review pill appears in Sidebar footer after bootstrap, while Settings still opens General.
    await waitFor(() => {
      expect(screen.getByTestId("sidebar-review-pill-btn")).toHaveTextContent("Review (2)");
      expect(screen.getByTestId("settings-pending-badge")).toHaveTextContent("2");
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const generalModal = await screen.findByTestId("settings-modal");
    expect(await within(generalModal).findByTestId("general-settings")).toBeInTheDocument();
    fireEvent.click(within(generalModal).getByRole("button", { name: "Close settings" }));

    // Clicking the dedicated Review pill opens Self-Evolve directly.
    fireEvent.click(screen.getByTestId("sidebar-review-pill-btn"));
    const modal = await screen.findByTestId("settings-modal");
    await waitFor(() => {
      expect(within(modal).getByTestId("review-inbox-settings")).toBeInTheDocument();
    });

    expect(within(modal).getByTestId("review-stale-rev-2")).toHaveTextContent("Changed on disk");
    expect(within(modal).getAllByTestId("diff-viewer")).toHaveLength(2);

    // Edit & Approve first proposal.
    fireEvent.click(within(modal).getByTestId("review-edit-toggle-rev-1"));
    fireEvent.change(within(modal).getByTestId("review-edit-input-rev-1"), {
      target: { value: "- [2026-04-02] Use pnpm 9 for frontend checks." },
    });
    fireEvent.click(within(modal).getByTestId("review-approve-rev-1"));

    await waitFor(() => {
      expect(approvedCalls).toHaveLength(1);
      expect(screen.getByTestId("settings-pending-badge")).toHaveTextContent("1");
    });
    expect(approvedCalls[0]).toEqual({
      id: "rev-1",
      editedContent: "- [2026-04-02] Use pnpm 9 for frontend checks.",
      expectedBaseSha256: "abc123",
    });

    // Reject second proposal and confirm badge disappears.
    fireEvent.click(within(modal).getByTestId("review-reject-rev-2"));
    await waitFor(() => {
      expect(rejectedIds).toEqual(["rev-2"]);
      expect(screen.queryByTestId("settings-pending-badge")).not.toBeInTheDocument();
    });

    // Switch to Active Memory & Skills tab, edit USER.md, and toggle Archivist.
    fireEvent.click(within(modal).getByTestId("review-tab-active"));
    await waitFor(() => {
      expect(within(modal).getByTestId("memory-editor-user")).toHaveValue(
        "- [2026-04-01] Prefers concise summaries.",
      );
    });
    expect(within(modal).getByTestId("memory-editor-global")).toBeInTheDocument();
    expect(within(modal).queryByTestId("memory-editor-project")).not.toBeInTheDocument();
    expect(within(modal).getByText("verify-seri")).toBeInTheDocument();

    fireEvent.change(within(modal).getByTestId("memory-editor-user"), {
      target: { value: "- [2026-04-02] Updated user preference." },
    });
    fireEvent.click(within(modal).getByTestId("memory-save-user"));
    await waitFor(() => {
      expect(savedMemoryCalls).toEqual([
        { scope: "user", content: "- [2026-04-02] Updated user preference." },
      ]);
    });

    const archivistToggle = within(modal).getByTestId("archivist-enabled-toggle");
    expect(archivistToggle).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(archivistToggle);
    await waitFor(() => {
      expect(within(modal).getByTestId("archivist-enabled-toggle")).toHaveAttribute(
        "aria-pressed",
        "false",
      );
    });
  });

  it("installs, toggles, and uninstalls plugins and approves/refreshes MCP stdio servers", async () => {
    const approvedStdio = vi.fn();
    const refreshedTools: McpToolDescriptor[] = [
      {
        serverName: "local-fs",
        name: "list_notes",
        description: "List workspace notes",
        inputSchema: { type: "object", properties: {} },
        fingerprint: "9a8b7c6d5e4f",
      },
      {
        serverName: "local-fs",
        name: "search_notes",
        description: "Search notes by keyword",
        inputSchema: { type: "object", properties: {} },
        fingerprint: "112233445566",
      },
    ];

    const client = createPreviewClient({
      plugins: SAMPLE_PLUGINS,
      mcpServersByProject: {
        [GENERAL_PROJECT_ID]: SAMPLE_MCP_SERVERS,
      },
      mcpRegistryEntries: [
        {
          registryName: "io.github.upstash/context7",
          suggestedName: "context7-docs",
          title: "Context7 Docs",
          description: "Up-to-date docs for AI agents",
          version: "4.9.8",
          websiteUrl: "https://context7.com",
          transportKind: "http",
          url: "https://mcp.context7.com/mcp",
          command: null,
          args: [],
          fields: [
            {
              name: "Authorization",
              description: "API key",
              isSecret: true,
              isRequired: false,
            },
          ],
        },
      ],
      onApproveMcpStdio: approvedStdio,
      onRefreshMcpTools: () => refreshedTools,
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-extensions"));

    await waitFor(() => {
      expect(within(modal).getByTestId("plugins-settings")).toBeInTheDocument();
      expect(within(modal).getByTestId("plugin-card-bundle-alpha")).toBeInTheDocument();
    });

    // Trust review badge & Global toggle.
    expect(within(modal).getByTestId("plugin-trust-warning-bundle-alpha")).toBeInTheDocument();
    const globalToggle = within(modal).getByTestId("plugin-toggle-global-bundle-alpha");
    expect(globalToggle).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(globalToggle);
    await waitFor(() => {
      expect(within(modal).getByTestId("plugin-toggle-global-bundle-alpha")).toHaveAttribute(
        "aria-pressed",
        "true",
      );
    });

    // Install a new plugin via manual path input.
    fireEvent.change(within(modal).getByTestId("plugin-install-path"), {
      target: { value: "/plugins/git-helper" },
    });
    fireEvent.click(within(modal).getByTestId("plugin-install-submit"));
    await waitFor(() => {
      expect(within(modal).getByTestId("plugin-card-git-helper")).toBeInTheDocument();
    });

    fireEvent.click(within(modal).getByTestId("plugin-uninstall-git-helper"));
    expect(within(modal).getByText("Removes plugin files.")).toBeInTheDocument();
    expect(within(modal).getByTestId("plugin-card-git-helper")).toBeInTheDocument();
    fireEvent.click(within(modal).getByRole("button", { name: "Cancel" }));
    expect(within(modal).getByTestId("plugin-card-git-helper")).toBeInTheDocument();

    fireEvent.click(within(modal).getByTestId("plugin-uninstall-git-helper"));
    fireEvent.click(within(modal).getByTestId("confirm-plugin-uninstall-git-helper"));
    await waitFor(() => {
      expect(within(modal).queryByTestId("plugin-card-git-helper")).not.toBeInTheDocument();
    });

    // Install a plugin bundle directly from a GitHub repo shorthand.
    fireEvent.change(within(modal).getByTestId("plugin-install-path"), {
      target: { value: "Seriora-Research/github-bundle" },
    });
    fireEvent.click(within(modal).getByTestId("plugin-install-submit"));
    await waitFor(() => {
      expect(within(modal).getByTestId("plugin-card-github-bundle")).toBeInTheDocument();
      expect(within(modal).getByTestId("plugin-source-github-bundle")).toHaveTextContent(
        "github.com/Seriora-Research/github-bundle",
      );
    });
    fireEvent.click(within(modal).getByTestId("plugin-uninstall-github-bundle"));
    fireEvent.click(within(modal).getByTestId("confirm-plugin-uninstall-github-bundle"));
    await waitFor(() => {
      expect(within(modal).queryByTestId("plugin-card-github-bundle")).not.toBeInTheDocument();
    });

    // Approve stdio MCP server and refresh its tools.
    expect(within(modal).getByTestId("mcp-server-local-fs")).toHaveTextContent("9a8b7c6d5e4f");
    fireEvent.click(within(modal).getByTestId("mcp-approve-local-fs"));
    await waitFor(() => {
      expect(approvedStdio).toHaveBeenCalledWith(GENERAL_PROJECT_ID, "local-fs");
      expect(within(modal).queryByTestId("mcp-approve-local-fs")).not.toBeInTheDocument();
    });

    fireEvent.click(within(modal).getByTestId("mcp-refresh-local-fs"));
    await waitFor(() => {
      expect(within(modal).getByTestId("mcp-tool-fp-search_notes")).toHaveTextContent(
        "112233445566",
      );
    });

    // Add a manual HTTP MCP server with a secret header, toggle it, and delete it.
    fireEvent.click(within(modal).getByTestId("mcp-add-toggle"));
    fireEvent.change(within(modal).getByTestId("mcp-name-input"), {
      target: { value: "context7" },
    });
    fireEvent.change(within(modal).getByTestId("mcp-url-input"), {
      target: { value: "https://mcp.context7.com/mcp" },
    });
    fireEvent.click(within(modal).getByTestId("mcp-add-kv-btn"));
    fireEvent.change(within(modal).getByTestId("mcp-kv-key-1"), {
      target: { value: "Authorization" },
    });
    fireEvent.change(within(modal).getByTestId("mcp-kv-value-1"), {
      target: { value: "Bearer secret-ctx" },
    });
    fireEvent.click(within(modal).getByTestId("mcp-save-submit"));

    await waitFor(() => {
      expect(within(modal).getByTestId("mcp-server-context7")).toBeInTheDocument();
    });
    const toggle = within(modal).getByTestId("mcp-toggle-context7");
    expect(toggle).toHaveAttribute("aria-checked", "true");
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(within(modal).getByTestId("mcp-toggle-context7")).toHaveAttribute(
        "aria-checked",
        "false",
      );
    });
    fireEvent.click(within(modal).getByTestId("mcp-delete-context7"));
    expect(within(modal).getByText("Removes MCP server.")).toBeInTheDocument();
    expect(within(modal).getByTestId("mcp-server-context7")).toBeInTheDocument();
    fireEvent.click(within(modal).getByTestId("confirm-mcp-delete-context7"));
    await waitFor(() => {
      expect(within(modal).queryByTestId("mcp-server-context7")).not.toBeInTheDocument();
    });

    // Search Official MCP Registry tab and install a server into Installed MCP list.
    fireEvent.click(within(modal).getByTestId("plugins-tab-registry"));
    const regSearch = await within(modal).findByTestId("mcp-registry-search");
    fireEvent.change(regSearch, { target: { value: "context7" } });
    fireEvent.submit(regSearch.closest("form") as HTMLFormElement);

    const installBtn = await within(modal).findByTestId("mcp-registry-install-context7-docs");
    fireEvent.click(installBtn);
    const authField = await within(modal).findByTestId("mcp-registry-field-Authorization");
    fireEvent.change(authField, { target: { value: "Bearer reg-token" } });
    fireEvent.click(within(modal).getByTestId("mcp-registry-confirm-context7-docs"));

    await waitFor(() => {
      expect(within(modal).getByTestId("mcp-server-context7-docs")).toBeInTheDocument();
    });
  });

  it("filters Pending Review by category, runs /evolve into Pending Review, and rolls back Policy versions", async () => {
    const client = createPreviewClient({
      providerKeys: { anthropic: "sk-ant-test-key-1234567890" },
      pendingReviews: SAMPLE_PROPOSALS,
      policyOverviews: {
        frontier: {
          tier: "frontier",
          content:
            "- Do not retry failing edits blind; instead re-read the lines first. (Except: typo.)\n",
          charCount: 86,
          capChars: 2200,
          ruleCount: 1,
          maxRules: 12,
          activeVersion: 2,
          versions: [
            {
              id: "pv-2",
              tier: "frontier",
              version: 2,
              sha256: "sha2",
              content:
                "- Do not retry failing edits blind; instead re-read the lines first. (Except: typo.)\n",
              note: "Latest",
              active: true,
              promotedAtMs: 1_700_000_200_000,
            },
            {
              id: "pv-1",
              tier: "frontier",
              version: 1,
              sha256: "sha1",
              content:
                "- Do not scan huge files with read_file; instead grep first. (Except: <150 lines.)\n",
              note: "Initial",
              active: false,
              promotedAtMs: 1_700_000_100_000,
            },
          ],
          regression: {
            regressed: true,
            sessionsBefore: 4,
            sessionsAfter: 4,
            frictionRateBefore: 0.25,
            frictionRateAfter: 1.5,
            previousVersion: 1,
            summary: "Friction rose from 0.25 to 1.50 incidents/session after v2 (4 sessions).",
          },
          verification: null,
        },
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("sidebar-review-pill-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("sidebar-review-pill-btn"));
    const modal = await screen.findByTestId("settings-modal");
    await waitFor(() => {
      expect(within(modal).getByTestId("review-filter-memory")).toBeInTheDocument();
    });

    // Filter to Memory only -> hides Skill proposal.
    fireEvent.click(within(modal).getByTestId("review-filter-memory"));
    expect(within(modal).getByTestId("review-proposal-rev-1")).toBeInTheDocument();
    expect(within(modal).queryByTestId("review-proposal-rev-2")).not.toBeInTheDocument();

    // Open Evolve modal from Review header, run evolution, and confirm Policy proposal lands in Pending Review.
    fireEvent.click(within(modal).getByTestId("review-evolve-btn"));
    const evolveModal = await screen.findByTestId("evolve-modal");
    await waitFor(() => {
      expect(within(evolveModal).getByTestId("evolve-run-btn")).not.toBeDisabled();
    });
    fireEvent.click(within(evolveModal).getByTestId("evolve-run-btn"));
    await waitFor(() => {
      expect(within(evolveModal).getByTestId("evolve-result-banner")).toHaveTextContent(
        "Staged 1 harness policy rule in Pending Review.",
      );
    });
    fireEvent.click(within(evolveModal).getByTestId("evolve-open-review-btn"));

    await waitFor(() => {
      expect(within(modal).getByTestId("review-filter-policy")).toBeInTheDocument();
    });

    // Switch to Policy tab, see regression alert, and roll back to v1 in 1 click.
    fireEvent.click(within(modal).getByTestId("review-tab-policy"));
    const policyPanel = await within(modal).findByTestId("policy-panel");
    expect(within(policyPanel).getByTestId("policy-regression-banner")).toBeInTheDocument();
    fireEvent.click(within(policyPanel).getByTestId("policy-regression-rollback"));
    await waitFor(() => {
      expect(within(policyPanel).getByTestId("policy-editor")).toHaveValue(
        "- Do not scan huge files with read_file; instead grep first. (Except: <150 lines.)\n",
      );
    });
  });

  it("shows live step-by-step progress bar during EvolveModal execution", async () => {
    const deferred: {
      emitProgress?: (event: import("../../bindings/tauri").PolicyEvolveProgress) => void;
      resolveRun?: (report: import("../../bindings/tauri").PolicyEvolveReport_Serialize) => void;
    } = {};

    const client = createPreviewClient({
      providerKeys: { anthropic: "sk-ant-test-key" },
      onRunPolicyEvolve: (_input, onProgress) =>
        new Promise((resolve) => {
          deferred.emitProgress = onProgress;
          deferred.resolveRun = resolve;
        }),
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-review"));
    fireEvent.click(await within(modal).findByTestId("review-evolve-btn"));

    const evolveModal = await screen.findByTestId("evolve-modal");
    await waitFor(() => {
      expect(within(evolveModal).getByTestId("evolve-run-btn")).not.toBeDisabled();
    });

    fireEvent.click(within(evolveModal).getByTestId("evolve-run-btn"));

    const progressEl = await within(evolveModal).findByTestId("evolve-progress");
    expect(within(evolveModal).queryByTestId("evolve-run-btn")).not.toBeInTheDocument();
    expect(within(progressEl).getByRole("progressbar")).toBeInTheDocument();

    act(() => {
      deferred.emitProgress?.({
        stage: "analyzing",
        current: 4,
        total: 4,
        percent: 72,
        message: "Analyzing recurring harness patterns across 4 sessions...",
      });
    });

    await waitFor(() => {
      expect(within(progressEl).getByText("72%")).toBeInTheDocument();
      expect(within(progressEl).getByTestId("evolve-step-compacting")).toHaveAttribute(
        "data-state",
        "done",
      );
      expect(within(progressEl).getByTestId("evolve-step-analyzing")).toHaveAttribute(
        "data-state",
        "active",
      );
      expect(within(progressEl).getByTestId("evolve-step-validating")).toHaveAttribute(
        "data-state",
        "pending",
      );
    });

    act(() => {
      deferred.resolveRun?.({
        targetTier: "frontier",
        sessionsAnalyzed: 4,
        newlyCompactedLlm: 1,
        newlyCompactedTrivial: 0,
        operationsAccepted: 1,
        operationsDropped: 0,
        stagedProposalId: "rev-policy-live",
        summary: "Staged 1 harness policy rule in Pending Review.",
        usage: { inputTokens: 1000, outputTokens: 200, cacheReadTokens: 0, cacheWriteTokens: 0 },
      });
    });

    await waitFor(() => {
      expect(within(evolveModal).getByTestId("evolve-result-banner")).toBeInTheDocument();
      expect(within(evolveModal).queryByTestId("evolve-progress")).not.toBeInTheDocument();
    });
  });

  it("configures Smart auto write policy, dedicated curator model, 1-click memory Undo, and Consolidate & prune", async () => {
    const consolidateSpy = vi.fn().mockResolvedValue({
      summary: "Removed 1 duplicate entry.",
      directWrites: 1,
      stagedProposals: 0,
      curatorModel: "GPT-4.1",
    });

    const client = createPreviewClient({
      providerKeys: { openai: "sk-test" },
      memoryContents: {
        user: "- [2026-04-01] Prefers concise summaries.\n- [2026-04-10] Auto-saved preference.",
        global: "- [2026-04-01] Uses Rust workspace.",
      },
      memoryAutoWrites: [
        {
          id: "auto-1",
          scopeKey: "user",
          projectId: null,
          scopeLabel: "USER.md",
          action: "add",
          reason: "Detected explicit formatting preference",
          previousContent: "- [2026-04-01] Prefers concise summaries.",
          newContent:
            "- [2026-04-01] Prefers concise summaries.\n- [2026-04-10] Auto-saved preference.",
          addedLine: "- [2026-04-10] Auto-saved preference.",
          curatorModel: "GPT-4.1",
          createdAtMs: 1_700_000_000_000,
          reverted: false,
        },
      ],
      onConsolidateMemory: consolidateSpy,
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-review"));
    fireEvent.click(await within(modal).findByTestId("review-tab-active"));

    // Switch Write Policy to Smart auto
    const smartBtn = await within(modal).findByTestId("archivist-mode-smart-auto");
    fireEvent.click(smartBtn);
    await waitFor(() => {
      expect(within(modal).getByTestId("archivist-mode-smart-auto")).toHaveAttribute(
        "aria-pressed",
        "true",
      );
    });

    // Consolidate is disabled until a dedicated Curator Model is chosen
    expect(within(modal).getByTestId("memory-consolidate-btn")).toBeDisabled();

    // Pick GPT-4.1 as dedicated Curator Model
    fireEvent.click(within(modal).getByTestId("archivist-curator-picker"));
    const popover = await within(modal).findByTestId("archivist-curator-picker-popover");
    fireEvent.click(within(popover).getByText("GPT-4.1"));

    await waitFor(() => {
      expect(within(modal).getByTestId("memory-consolidate-btn")).not.toBeDisabled();
    });

    // Run Consolidate & prune
    fireEvent.click(within(modal).getByTestId("memory-consolidate-btn"));
    await waitFor(() => {
      expect(consolidateSpy).toHaveBeenCalledTimes(1);
      expect(within(modal).getByText(/Removed 1 duplicate entry\./)).toBeInTheDocument();
    });

    // 1-click Undo restores previous USER.md content
    fireEvent.click(within(modal).getByTestId("memory-auto-undo-auto-1"));
    await waitFor(() => {
      expect(within(modal).getByTestId("memory-editor-user")).toHaveValue(
        "- [2026-04-01] Prefers concise summaries.",
      );
      expect(within(modal).getByText("Reverted")).toBeInTheDocument();
    });
  });

  it("displays measured Policy health metrics, regression alert rollback, and quiet empty state", async () => {
    const client = createPreviewClient({
      policyOverviews: {
        frontier: {
          tier: "frontier",
          content: "- Always run tests after edits.\n",
          charCount: 32,
          capChars: 2200,
          ruleCount: 1,
          maxRules: 12,
          activeVersion: 2,
          versions: [
            {
              id: "pv-f2",
              tier: "frontier",
              version: 2,
              sha256: "sha-f2",
              content: "- Always run tests after edits.\n",
              note: "v2",
              active: true,
              promotedAtMs: 2_000,
            },
            {
              id: "pv-f1",
              tier: "frontier",
              version: 1,
              sha256: "sha-f1",
              content: "- Keep edits minimal.\n",
              note: "v1",
              active: false,
              promotedAtMs: 1_000,
            },
          ],
          regression: null,
          verification: {
            activeMetrics: {
              version: 2,
              turnCount: 4,
              toolCallCount: 10,
              toolErrorCount: 3,
              toolErrorRate: 0.3,
              retryCount: 2,
              avgTokens: 1_450,
              totalTokens: 5_800,
            },
            previousMetrics: {
              version: 1,
              turnCount: 5,
              toolCallCount: 10,
              toolErrorCount: 1,
              toolErrorRate: 0.1,
              retryCount: 0,
              avgTokens: 1_200,
              totalTokens: 6_000,
            },
            deltaErrorRate: 0.2,
            regressionFlagged: true,
            regressionReason:
              "Tool error rate rose from 10.0% (v1) to 30.0% (v2) across 4 turns (+20.0 pp).",
          },
        },
        standard: {
          tier: "standard",
          content: "",
          charCount: 0,
          capChars: 2200,
          ruleCount: 0,
          maxRules: 12,
          activeVersion: 1,
          versions: [
            {
              id: "pv-s1",
              tier: "standard",
              version: 1,
              sha256: "sha-s1",
              content: "",
              note: "v1",
              active: true,
              promotedAtMs: 1_000,
            },
          ],
          regression: null,
          verification: {
            activeMetrics: {
              version: 1,
              turnCount: 0,
              toolCallCount: 0,
              toolErrorCount: 0,
              toolErrorRate: 0,
              retryCount: 0,
              avgTokens: 0,
              totalTokens: 0,
            },
            previousMetrics: null,
            deltaErrorRate: null,
            regressionFlagged: false,
            regressionReason: null,
          },
        },
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-review"));
    fireEvent.click(await within(modal).findByTestId("review-tab-policy"));

    const metricsStrip = await within(modal).findByTestId("policy-health-metrics");
    expect(metricsStrip).toHaveTextContent("4");
    expect(metricsStrip).toHaveTextContent("30.0%");
    expect(within(metricsStrip).getByTestId("policy-error-delta")).toHaveTextContent("+20.0 pp");
    expect(metricsStrip).toHaveTextContent("1,450");

    // Regression alert surfaces from verification.regressionFlagged and 1-click rollback restores v1.
    const banner = within(modal).getByTestId("policy-regression-banner");
    expect(banner).toHaveTextContent("Tool error rate rose from 10.0% (v1) to 30.0% (v2)");
    fireEvent.click(within(modal).getByTestId("policy-regression-rollback"));
    await waitFor(() => {
      expect(within(modal).getByTestId("policy-editor")).toHaveValue("- Keep edits minimal.\n");
    });

    // Switch to Standard tier with 0 active turns -> quiet empty state appears.
    fireEvent.click(within(modal).getByTestId("policy-tier-standard"));
    expect(await within(modal).findByTestId("policy-metrics-empty")).toHaveTextContent(
      "No turns recorded under the active policy yet.",
    );
  });
});

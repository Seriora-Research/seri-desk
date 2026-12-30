import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type {
  DiagnosticsReport_Serialize,
  HooksTrustStatusView_Serialize,
  ScheduleRecord_Serialize,
  UpdateInstallResult_Serialize,
} from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

const SAMPLE_SCHEDULE: ScheduleRecord_Serialize = {
  id: "sched-existing",
  projectId: GENERAL_PROJECT_ID,
  name: "Nightly audit",
  prompt: "Check workspace status and report anomalies.",
  targetKind: "prompt",
  reflexId: null,
  cadenceKind: "cron",
  cadenceValue: "0 2 * * *",
  timezone: "UTC",
  allowWebTools: false,
  capabilityGrants: [],
  deliveryTargets: [],
  notifyOnlyOnActionable: false,
  retentionDays: 30,
  maxDurationSeconds: 300,
  misfirePolicy: "catch-up-once",
  misfireWindowSeconds: 43_200,
  modelProvider: null,
  modelId: null,
  credentialKind: null,
  credentialId: null,
  reasoningEffort: null,
  enabled: false,
  phase: "idle",
  nextRunAtMs: null,
  lastRunAtMs: null,
  consecutiveFailures: 3,
  backoffUntilMs: null,
  pauseReason: "Auto-paused after 3 consecutive failures",
  createdAtMs: 1_700_000_000_000,
  updatedAtMs: 1_700_000_000_000,
};

const SAMPLE_HOOKS: HooksTrustStatusView_Serialize[] = [
  {
    dirPath: "/workspace/.seri/hooks",
    source: "project",
    status: "modified",
    currentAggregateSha256: "abcdef1234567890abcdef1234567890",
    approvedAggregateSha256: "11111111111111111111111111111111",
    approvedAtMs: 1_700_000_000_000,
    files: [
      {
        relativePath: "hooks.yaml",
        sha256: "aaaabbbbccccddddeeeeffff",
        approvedSha256: "aaaabbbbccccddddeeeeffff",
        content: "pre_tool_use:\n  - script: guard.sh\n",
        changeKind: "unchanged",
      },
      {
        relativePath: "guard.sh",
        sha256: "999988887777666655554444",
        approvedSha256: "000011112222333344445555",
        content: "#!/bin/sh\necho 'checking tool'\nexit 0\n",
        changeKind: "modified",
      },
    ],
  },
];

const SAMPLE_DIAGNOSTICS: DiagnosticsReport_Serialize = {
  checkedAtMs: 1_700_000_100_000,
  checks: [
    {
      id: "sqlite-integrity",
      title: "SQLite & FTS5 Integrity",
      status: "ok",
      summary: "Foreign keys and FTS5 index verified clean.",
      details: ["PRAGMA foreign_key_check: 0 issues"],
      actionHint: null,
    },
    {
      id: "secret-scan",
      title: "Residual Secret Scan",
      status: "warn",
      summary: "2 potential residual secret hit(s) detected.",
      details: ["messages: 1 row", "memory: 1 file"],
      actionHint: "Run Scrub & VACUUM",
    },
  ],
  storage: {
    dbBytes: 512 * 1024,
    artifactsBytes: 1024 * 1024,
    checkpointsBytes: 2 * 1024 * 1024,
    totalBytes: 3584 * 1024,
  },
  secretScan: {
    dbMessagesAffected: 1,
    dbRecapsAffected: 0,
    memoryFilesAffected: 1,
    totalHits: 2,
    findingsByKind: { "github-pat": 2 },
  },
};

describe("Phase 6 Settings: Automations, Hooks Trust Review, and Diagnostics", () => {
  it("creates cron and interval schedules, toggles pause/resume, runs now, and deletes", async () => {
    const client = createPreviewClient({
      schedules: [SAMPLE_SCHEDULE],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-automations"));

    await waitFor(() => {
      expect(within(modal).getByTestId("automations-settings")).toBeInTheDocument();
      expect(within(modal).getByTestId("automations-open-reflexes-btn")).toBeInTheDocument();
      expect(within(modal).getByTestId("schedule-card-sched-existing")).toBeInTheDocument();
    });

    // Existing auto-paused schedule displays pauseReason alert and can be resumed.
    const existingCard = within(modal).getByTestId("schedule-card-sched-existing");
    expect(existingCard).toHaveTextContent("Auto-paused after 3 consecutive failures");
    expect(existingCard).toHaveTextContent("Paused");

    fireEvent.click(within(existingCard).getByTestId("schedule-toggle-sched-existing"));
    await waitFor(() => {
      expect(within(modal).getByTestId("schedule-card-sched-existing")).toHaveTextContent("Active");
    });

    // Run now executes and opens run history showing ok status.
    fireEvent.click(within(modal).getByTestId("schedule-run-sched-existing"));
    await waitFor(() => {
      expect(within(modal).getByTestId("schedule-card-sched-existing")).toHaveTextContent(
        'Completed read-only run for "Nightly audit".',
      );
    });

    // Pause back.
    fireEvent.click(within(modal).getByTestId("schedule-toggle-sched-existing"));
    await waitFor(() => {
      expect(within(modal).getByTestId("schedule-card-sched-existing")).toHaveTextContent("Paused");
    });

    // Create a new interval schedule with web tools opted-in.
    fireEvent.change(within(modal).getByTestId("schedule-name-input"), {
      target: { value: "Hourly changelog watch" },
    });
    fireEvent.change(within(modal).getByTestId("schedule-cadence-kind"), {
      target: { value: "interval" },
    });
    fireEvent.change(within(modal).getByTestId("schedule-cadence-value"), {
      target: { value: "1800" },
    });
    fireEvent.change(within(modal).getByTestId("schedule-prompt-input"), {
      target: { value: "Check latest release notes." },
    });
    const webToggle = within(modal).getByTestId("schedule-allow-web-toggle");
    expect(webToggle).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(webToggle);
    expect(webToggle).toHaveAttribute("aria-pressed", "true");

    fireEvent.click(within(modal).getByTestId("schedule-create-submit"));

    await waitFor(() => {
      expect(within(modal).getByText("Hourly changelog watch")).toBeInTheDocument();
      expect(within(modal).getByText("Read-only + Web")).toBeInTheDocument();
      expect(within(modal).getByText("interval: 1800")).toBeInTheDocument();
      expect(within(modal).getByText("TZ: local")).toBeInTheDocument();
    });

    fireEvent.click(within(modal).getByTestId("schedule-delete-sched-existing"));
    expect(within(modal).getByText("Cannot be undone.")).toBeInTheDocument();
    const confirmSchedDelete = within(modal).getByTestId("confirm-schedule-delete-sched-existing");
    expect(within(modal).getByTestId("schedule-card-sched-existing")).toBeInTheDocument();

    fireEvent.keyDown(confirmSchedDelete, { key: "Escape" });
    expect(screen.getByTestId("settings-modal")).toBeInTheDocument();
    expect(within(modal).getByTestId("schedule-delete-sched-existing")).toBeInTheDocument();

    fireEvent.click(within(modal).getByTestId("schedule-delete-sched-existing"));
    fireEvent.click(within(modal).getByTestId("confirm-schedule-delete-sched-existing"));
    await waitFor(() => {
      expect(within(modal).queryByTestId("schedule-card-sched-existing")).not.toBeInTheDocument();
    });

    // Create schedules with explicit UTC and custom fixed offset (-03:00) timezones.
    fireEvent.change(within(modal).getByTestId("schedule-name-input"), {
      target: { value: "UTC morning sync" },
    });
    fireEvent.change(within(modal).getByTestId("schedule-prompt-input"), {
      target: { value: "Review CI status." },
    });
    fireEvent.change(within(modal).getByTestId("schedule-timezone-select"), {
      target: { value: "UTC" },
    });
    fireEvent.click(within(modal).getByTestId("schedule-create-submit"));

    await waitFor(() => {
      expect(within(modal).getByText("UTC morning sync")).toBeInTheDocument();
      expect(within(modal).getByText("TZ: UTC")).toBeInTheDocument();
    });

    fireEvent.change(within(modal).getByTestId("schedule-name-input"), {
      target: { value: "Buenos Aires digest" },
    });
    fireEvent.change(within(modal).getByTestId("schedule-prompt-input"), {
      target: { value: "Summarize daily PRs." },
    });
    fireEvent.change(within(modal).getByTestId("schedule-timezone-select"), {
      target: { value: "custom" },
    });
    fireEvent.change(within(modal).getByTestId("schedule-timezone-offset"), {
      target: { value: "-03:00" },
    });
    fireEvent.click(within(modal).getByTestId("schedule-create-submit"));

    await waitFor(() => {
      expect(within(modal).getByText("Buenos Aires digest")).toBeInTheDocument();
      expect(within(modal).getByText("TZ: -03:00")).toBeInTheDocument();
    });
  });

  it("creates and runs a 0-Token Reflex schedule in Automations without a prompt", async () => {
    const client = createPreviewClient({
      reflexes: [
        {
          id: "rfx-lint",
          projectId: GENERAL_PROJECT_ID,
          name: "Workspace Lint Check",
          description: "Runs deterministic workspace lint verification.",
          sourceSessionId: null,
          params: [],
          steps: [
            {
              id: "step-1",
              label: "Read package.json",
              toolName: "read_file",
              argumentsJson: '{"path":"package.json"}',
              assertions: [],
              continueOnError: false,
            },
          ],
          allowSelfHeal: false,
          version: 1,
          runCount: 2,
          lastRunAtMs: 1_700_000_000_000,
          lastStatus: "succeeded",
          createdAtMs: 1_700_000_000_000,
          updatedAtMs: 1_700_000_000_000,
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-automations"));

    await waitFor(() => {
      expect(within(modal).getByTestId("automations-settings")).toBeInTheDocument();
      expect(within(modal).getByTestId("schedule-target-reflex")).toBeInTheDocument();
    });

    // Switch action type to 0-Token Reflex -> hides Prompt textarea and web toggle, shows Reflex selector.
    fireEvent.click(within(modal).getByTestId("schedule-target-reflex"));
    await waitFor(() => {
      expect(within(modal).getByTestId("schedule-reflex-select")).toBeInTheDocument();
      expect(within(modal).queryByTestId("schedule-prompt-input")).not.toBeInTheDocument();
      expect(within(modal).queryByTestId("schedule-allow-web-toggle")).not.toBeInTheDocument();
    });

    fireEvent.change(within(modal).getByTestId("schedule-name-input"), {
      target: { value: "Hourly Lint Reflex" },
    });
    fireEvent.change(within(modal).getByTestId("schedule-cadence-kind"), {
      target: { value: "interval" },
    });
    fireEvent.change(within(modal).getByTestId("schedule-cadence-value"), {
      target: { value: "3600" },
    });
    fireEvent.change(within(modal).getByTestId("schedule-reflex-select"), {
      target: { value: "rfx-lint" },
    });

    fireEvent.click(within(modal).getByTestId("schedule-create-submit"));

    await waitFor(() => {
      expect(within(modal).getByText("Hourly Lint Reflex")).toBeInTheDocument();
      expect(within(modal).getByText("Reflex: Workspace Lint Check")).toBeInTheDocument();
    });

    const createdCard = within(modal)
      .getByText("Hourly Lint Reflex")
      .closest("article") as HTMLElement;
    expect(createdCard).toHaveTextContent("0-token Reflex");

    const scheduleId = createdCard.getAttribute("data-testid")?.replace("schedule-card-", "") ?? "";
    expect(scheduleId).not.toBe("");

    fireEvent.click(within(createdCard).getByTestId(`schedule-run-${scheduleId}`));
    await waitFor(() => {
      expect(within(modal).getByTestId(`schedule-card-${scheduleId}`)).toHaveTextContent(
        'Reflex "Workspace Lint Check" completed (1/1 steps, 0 tokens).',
      );
    });
  });

  it("audits modified hook scripts in HookReviewModal, approves trust, and revokes trust", async () => {
    const client = createPreviewClient({
      projectHooksByProject: {
        [GENERAL_PROJECT_ID]: SAMPLE_HOOKS,
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    const extensionsNav = within(modal).getByTestId("settings-nav-extensions");
    expect(extensionsNav).toHaveTextContent("Tools");
    fireEvent.click(extensionsNav);
    fireEvent.click(await within(modal).findByTestId("extensions-subtab-hooks"));

    const hooksSection = await within(modal).findByTestId("hooks-trust-section");
    await waitFor(() => {
      expect(within(hooksSection).getByTestId("hook-dir-card-0")).toBeInTheDocument();
    });

    const hookCard = within(hooksSection).getByTestId("hook-dir-card-0");
    expect(hookCard).toHaveTextContent("Modified");
    expect(hookCard).toHaveTextContent("2 files");
    expect(hookCard).toHaveTextContent("abcdef123456…");
    expect(within(hookCard).queryByTestId("hooks-revoke-btn-0")).not.toBeInTheDocument();

    // Open review modal and verify script contents + change badges.
    fireEvent.click(within(hookCard).getByTestId("hooks-review-btn-0"));
    const reviewModal = await screen.findByTestId("hook-review-modal");
    expect(within(reviewModal).getByTestId("hook-review-file-guard.sh")).toHaveTextContent(
      "modified",
    );
    expect(within(reviewModal).getByTestId("hook-review-file-guard.sh")).toHaveTextContent(
      "checking tool",
    );

    // Escape closes only HookReviewModal, keeping SettingsModal open.
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("hook-review-modal")).not.toBeInTheDocument();
      expect(screen.getByTestId("settings-modal")).toBeInTheDocument();
    });

    // Re-open and approve trust.
    fireEvent.click(within(hooksSection).getByTestId("hooks-review-btn-0"));
    const reviewModal2 = await screen.findByTestId("hook-review-modal");
    fireEvent.click(within(reviewModal2).getByTestId("hooks-approve-confirm"));

    await waitFor(() => {
      expect(screen.queryByTestId("hook-review-modal")).not.toBeInTheDocument();
      expect(within(hooksSection).getByTestId("hook-dir-card-0")).toHaveTextContent("Trusted");
      expect(within(hooksSection).getByTestId("hooks-revoke-btn-0")).toBeInTheDocument();
    });

    // Revoke trust and confirm status returns to Untrusted.
    fireEvent.click(within(hooksSection).getByTestId("hooks-revoke-btn-0"));
    await waitFor(() => {
      expect(within(hooksSection).getByTestId("hook-dir-card-0")).toHaveTextContent("Untrusted");
      expect(within(hooksSection).queryByTestId("hooks-revoke-btn-0")).not.toBeInTheDocument();
    });
  });

  it("renders Diagnostics health checks, runs GC and Secret Scrub, toggles Desktop preferences, and checks for updates", async () => {
    const client = createPreviewClient({
      appInfo: { name: "Seri", version: "1.0.0", platform: "windows" },
      diagnosticsReport: SAMPLE_DIAGNOSTICS,
      desktopPreferences: {
        notificationsEnabled: true,
        trayEnabled: true,
        autostartEnabled: true,
        quickLauncherShortcut: null,
        autoUpdateOnStartup: true,
        autoResumeInterruptedTasks: true,
      },
      updateCheckResult: {
        status: "available",
        currentVersion: "1.0.0",
        latestVersion: "1.1.0",
        notes: "Includes faster scheduler wake recovery.",
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-diagnostics"));

    const diag = await within(modal).findByTestId("diagnostics-settings");
    await waitFor(() => {
      expect(within(diag).getByTestId("diagnostic-check-sqlite-integrity")).toBeInTheDocument();
      expect(within(diag).getByTestId("diagnostic-check-secret-scan")).toHaveTextContent(
        "2 potential residual secret hit(s) detected.",
      );
    });
    expect(within(modal).queryByText("Phase 6")).not.toBeInTheDocument();

    // Run GC & Compact DB.
    fireEvent.click(within(diag).getByTestId("diagnostics-gc-btn"));
    await waitFor(() => {
      expect(within(diag).getByTestId("diagnostics-gc-result")).toHaveTextContent(
        "Reclaimed 1.0 MB",
      );
    });

    // Run Scrub & VACUUM and verify diagnostics refresh clears residual secret hits.
    fireEvent.click(within(diag).getByTestId("diagnostics-scrub-btn"));
    await waitFor(() => {
      expect(within(diag).getByTestId("diagnostics-scrub-result")).toHaveTextContent(
        "Scrubbed 2 hit(s)",
      );
      expect(within(diag).getByTestId("diagnostic-check-secret-scan")).toHaveTextContent(
        "No residual secrets detected",
      );
    });

    // Switch to General for Desktop preferences & App updates.
    fireEvent.click(within(modal).getByTestId("settings-nav-general"));
    const generalSection = await within(modal).findByTestId("general-settings");
    const polishCard = within(generalSection).getByTestId("desktop-polish-card");
    const notifToggle = within(polishCard).getByTestId("pref-notifications-toggle");
    const trayToggle = within(polishCard).getByTestId("pref-tray-toggle");
    const autostartToggle = within(polishCard).getByTestId("pref-autostart-toggle");
    const autoUpdateToggle = within(polishCard).getByTestId("general-auto-update-toggle");
    const autoResumeToggle = within(polishCard).getByTestId("general-auto-resume-toggle");
    expect(notifToggle).toHaveAttribute("aria-pressed", "true");
    expect(trayToggle).toHaveAttribute("aria-pressed", "true");
    expect(autostartToggle).toHaveAttribute("aria-pressed", "true");
    expect(autoUpdateToggle).toHaveAttribute("aria-pressed", "true");
    expect(autoResumeToggle).toHaveAttribute("aria-pressed", "true");

    fireEvent.click(notifToggle);
    fireEvent.click(trayToggle);
    fireEvent.click(autostartToggle);
    fireEvent.click(autoUpdateToggle);
    fireEvent.click(autoResumeToggle);

    await waitFor(async () => {
      expect(within(polishCard).getByTestId("pref-notifications-toggle")).toHaveAttribute(
        "aria-pressed",
        "false",
      );
      expect(within(polishCard).getByTestId("pref-tray-toggle")).toHaveAttribute(
        "aria-pressed",
        "false",
      );
      expect(within(polishCard).getByTestId("pref-autostart-toggle")).toHaveAttribute(
        "aria-pressed",
        "false",
      );
      expect(within(polishCard).getByTestId("general-auto-update-toggle")).toHaveAttribute(
        "aria-pressed",
        "false",
      );
      expect(within(polishCard).getByTestId("general-auto-resume-toggle")).toHaveAttribute(
        "aria-pressed",
        "false",
      );
      expect((await client.getDesktopPreferences()).trayEnabled).toBe(false);
      expect((await client.getDesktopPreferences()).autostartEnabled).toBe(false);
      expect((await client.getDesktopPreferences()).autoUpdateOnStartup).toBe(false);
      expect((await client.getDesktopPreferences()).autoResumeInterruptedTasks).toBe(false);
    });

    // Save and clear quick launcher shortcut.
    fireEvent.change(within(polishCard).getByTestId("pref-shortcut-input"), {
      target: { value: "Alt+Space" },
    });
    fireEvent.click(within(polishCard).getByTestId("pref-shortcut-save"));
    await waitFor(async () => {
      expect(within(polishCard).getByTestId("pref-shortcut-feedback")).toHaveTextContent(
        "Global shortcut set to Alt+Space.",
      );
      expect((await client.getDesktopPreferences()).quickLauncherShortcut).toBe("Alt+Space");
    });

    fireEvent.click(within(polishCard).getByTestId("pref-shortcut-clear"));
    await waitFor(async () => {
      expect(within(polishCard).getByTestId("pref-shortcut-feedback")).toHaveTextContent(
        "Global shortcut cleared.",
      );
      expect((await client.getDesktopPreferences()).quickLauncherShortcut).toBeNull();
    });

    // Check for Updates.
    fireEvent.click(within(polishCard).getByTestId("check-updates-btn"));
    await waitFor(() => {
      expect(polishCard).toHaveTextContent("New version");
      expect(polishCard).toHaveTextContent("v1.0.0 → v1.1.0");
      expect(polishCard).not.toHaveTextContent("Includes faster scheduler wake recovery.");
      expect(within(polishCard).getByTestId("update-release-notes-link")).toHaveAttribute(
        "href",
        "https://github.com/Seriora-Research/seri-desk/releases/tag/v1.1.0",
      );
    });
  });

  it("manages trajectory telemetry recording, retention, and clearing in Diagnostics", async () => {
    const client = createPreviewClient({
      diagnosticsReport: SAMPLE_DIAGNOSTICS,
      trajectoryConfig: { enabled: true, retentionDays: 30 },
      trajectoryStats: {
        eventCount: 14,
        sessionCount: 3,
        oldestEventMs: 1_700_000_000_000,
        newestEventMs: 1_700_000_090_000,
        byTier: [{ tier: "frontier", sessions: 3, events: 14 }],
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-diagnostics"));

    const trajSection = await within(modal).findByTestId("trajectory-telemetry-section");
    await waitFor(() => {
      expect(within(trajSection).getByTestId("trajectory-stats-summary")).toHaveTextContent(
        "3 session(s) · 14 event(s)",
      );
      expect(trajSection).toHaveTextContent("frontier: 3s / 14e");
    });

    fireEvent.click(within(trajSection).getByTestId("trajectory-enabled-toggle"));
    fireEvent.click(within(trajSection).getByTestId("trajectory-retention-14"));
    await waitFor(async () => {
      const cfg = await client.getTrajectoryConfig();
      expect(cfg.enabled).toBe(false);
      expect(cfg.retentionDays).toBe(14);
    });

    fireEvent.click(within(trajSection).getByTestId("trajectory-clear-btn"));
    expect(within(trajSection).getByText("Deletes recorded events.")).toBeInTheDocument();
    expect(within(trajSection).getByTestId("trajectory-stats-summary")).toHaveTextContent(
      "3 session(s) · 14 event(s)",
    );
    fireEvent.click(within(trajSection).getByTestId("confirm-trajectory-clear-btn"));
    await waitFor(() => {
      expect(within(trajSection).getByTestId("trajectory-stats-summary")).toHaveTextContent(
        "0 session(s) · 0 event(s)",
      );
      expect(within(trajSection).getByTestId("trajectory-feedback")).toHaveTextContent(
        "Cleared 14 recorded trajectory event(s).",
      );
    });
  });

  it("streams in-client auto-updater progress from available to downloading, installing, and relaunch", async () => {
    let resolveCheck:
      | ((value: {
          status: "available";
          currentVersion: string;
          latestVersion: string;
          notes: string;
        }) => void)
      | null = null;
    let resolveInstall: ((value: UpdateInstallResult_Serialize) => void) | null = null;
    const relaunchSpy = vi.fn();

    const client = createPreviewClient({
      appInfo: { name: "Seri", version: "0.1.0-beta.1", platform: "windows" },
      diagnosticsReport: SAMPLE_DIAGNOSTICS,
      onCheckForUpdates: () =>
        new Promise((resolve) => {
          resolveCheck = resolve;
        }),
      onInstallAvailableUpdate: () =>
        new Promise<UpdateInstallResult_Serialize>((resolve) => {
          resolveInstall = resolve;
        }),
      onRelaunchApp: relaunchSpy,
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });
    expect(screen.queryByTestId("sidebar-update-pill")).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");

    const polishCard = await within(modal).findByTestId("desktop-polish-card");
    const checkBtn = within(polishCard).getByTestId("check-updates-btn");
    fireEvent.click(checkBtn);

    // Fixed-size spinner appears inside Check for Updates while checking
    await waitFor(() => {
      expect(within(checkBtn).getByTestId("check-updates-spinner")).toBeInTheDocument();
      expect(checkBtn).toHaveAttribute("aria-busy", "true");
    });

    act(() => {
      resolveCheck?.({
        status: "available",
        currentVersion: "0.1.0-beta.1",
        latestVersion: "0.1.0-beta.2",
        notes: "## Seri Desktop Beta\n### Downloads - **Windows (x64):** `.exe`",
      });
    });

    await waitFor(() => {
      expect(within(checkBtn).queryByTestId("check-updates-spinner")).not.toBeInTheDocument();
      expect(within(polishCard).getByTestId("update-new-version-badge")).toHaveTextContent(
        "New version",
      );
      expect(within(polishCard).getByTestId("updates-header-new-badge")).toHaveTextContent(
        "New version",
      );
      expect(within(modal).getByTestId("settings-nav-general-update-badge")).toHaveTextContent(
        "New",
      );
      expect(within(polishCard).getByTestId("install-update-btn")).toHaveTextContent(
        "Download Update",
      );
      expect(polishCard).not.toHaveTextContent("## Seri Desktop Beta");
      expect(within(polishCard).getByTestId("update-release-notes-link")).toHaveAttribute(
        "href",
        "https://github.com/Seriora-Research/seri-desk/releases/tag/v0.1.0-beta.2",
      );
      expect(screen.getByTestId("sidebar-update-pill")).toHaveTextContent("Update v0.1.0-beta.2");
      expect(screen.getByTestId("sidebar-update-install-btn")).toHaveTextContent("Install");
    });

    // Trigger Download Update and stream seri:update-progress lifecycle events.
    fireEvent.click(within(polishCard).getByTestId("install-update-btn"));

    await waitFor(() => {
      expect(within(polishCard).getByTestId("update-progress-bar")).toBeInTheDocument();
    });

    act(() => {
      store.getState().handleUpdateProgressEvent({
        stage: "downloading",
        downloadedBytes: 4_200_000,
        totalBytes: 10_000_000,
        percent: 42,
      });
    });

    await waitFor(() => {
      const progressBar = within(polishCard).getByTestId("update-progress-bar");
      expect(progressBar).toHaveTextContent("Downloading 42%");
      expect(progressBar).toHaveTextContent("4.0 MB / 9.5 MB");
      expect(screen.getByTestId("sidebar-update-pill")).toHaveTextContent("Downloading 42%...");
    });

    act(() => {
      store.getState().handleUpdateProgressEvent({ stage: "installing" });
    });

    await waitFor(() => {
      expect(within(polishCard).getByTestId("update-progress-bar")).toHaveTextContent(
        "Installing update...",
      );
      expect(screen.getByTestId("sidebar-update-pill")).toHaveTextContent("Installing...");
    });

    act(() => {
      store.getState().handleUpdateProgressEvent({
        stage: "installed",
        version: "0.1.0-beta.2",
        restartRequired: true,
      });
      resolveInstall?.({
        installed: true,
        version: "0.1.0-beta.2",
        restartRequired: true,
        message: null,
      });
    });

    await waitFor(() => {
      expect(within(polishCard).getByTestId("relaunch-update-btn")).toHaveTextContent(
        "Restart to Update",
      );
      expect(within(polishCard).queryByTestId("update-progress-bar")).not.toBeInTheDocument();
      expect(screen.getByTestId("sidebar-update-pill")).toHaveTextContent("v0.1.0-beta.2 ready");
      expect(screen.getByTestId("sidebar-update-restart-btn")).toHaveTextContent("Restart");
    });

    fireEvent.click(within(polishCard).getByTestId("relaunch-update-btn"));
    await waitFor(() => {
      expect(relaunchSpy).toHaveBeenCalledTimes(1);
    });

    fireEvent.click(screen.getByTestId("sidebar-update-restart-btn"));
    await waitFor(() => {
      expect(relaunchSpy).toHaveBeenCalledTimes(2);
    });
  });

  it("dismisses the Sidebar update pill for that version without affecting Diagnostics and surfaces install errors inline", async () => {
    const client = createPreviewClient({
      appInfo: { name: "Seri", version: "0.1.0-beta.1", platform: "windows" },
      diagnosticsReport: SAMPLE_DIAGNOSTICS,
      updateCheckResult: {
        status: "available",
        currentVersion: "0.1.0-beta.1",
        latestVersion: "0.1.0-beta.3",
        notes: "Security and performance fixes.",
      },
      onInstallAvailableUpdate: () => Promise.reject(new Error("Signature verification failed.")),
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");

    const polishCard = await within(modal).findByTestId("desktop-polish-card");
    fireEvent.click(within(polishCard).getByTestId("check-updates-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("sidebar-update-pill")).toHaveTextContent("Update v0.1.0-beta.3");
      expect(within(polishCard).getByTestId("install-update-btn")).toBeInTheDocument();
    });

    // Dismissing the Sidebar pill hides it for v0.1.0-beta.3 while leaving Diagnostics intact.
    fireEvent.click(screen.getByTestId("sidebar-update-dismiss-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("sidebar-update-pill")).not.toBeInTheDocument();
      expect(within(polishCard).getByTestId("install-update-btn")).toBeInTheDocument();
    });

    // Install error appears inline cleanly without crashing the settings view.
    fireEvent.click(within(polishCard).getByTestId("install-update-btn"));
    await waitFor(() => {
      expect(within(polishCard).getByTestId("update-install-error")).toHaveTextContent(
        "Signature verification failed.",
      );
      expect(within(polishCard).getByTestId("install-update-btn")).not.toBeDisabled();
    });
  });

  it("surfaces the Sidebar Restart pill immediately when a silent background update finishes while chatting", async () => {
    const relaunchSpy = vi.fn();
    const client = createPreviewClient({
      appInfo: { name: "Seri", version: "0.1.0-beta.5", platform: "windows" },
      onRelaunchApp: relaunchSpy,
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });
    expect(screen.queryByTestId("settings-modal")).not.toBeInTheDocument();
    expect(screen.queryByTestId("sidebar-update-pill")).not.toBeInTheDocument();

    act(() => {
      store.getState().handleUpdateProgressEvent({
        stage: "installed",
        version: "0.1.0-beta.6",
        restartRequired: true,
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId("sidebar-update-pill")).toHaveTextContent("v0.1.0-beta.6 ready");
      expect(screen.getByTestId("sidebar-update-restart-btn")).toHaveTextContent("Restart");
    });

    fireEvent.click(screen.getByTestId("sidebar-update-restart-btn"));
    await waitFor(() => {
      expect(relaunchSpy).toHaveBeenCalledTimes(1);
    });
  });
});

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";
import { InterruptCard } from "../interrupts/InterruptCard";
import {
  buildCadenceFromPreset,
  humanizeCadence,
  parseScheduleToVisual,
} from "./scheduleHumanizer";

describe("Automations Hub — non-technical UI, Magic builder, Templates, /schedule & Chat Proposal Card", () => {
  it("humanizes cadences and round-trips visual presets cleanly", () => {
    expect(humanizeCadence("cron", "0 9 * * 1-5", "local")).toBe("Weekdays at 9:00 AM");
    expect(humanizeCadence("cron", "30 8 * * *", "local")).toBe("Every day at 8:30 AM");
    expect(humanizeCadence("interval", "3600", "local")).toBe("Every hour");
    expect(humanizeCadence("interval", "1800", "local")).toBe("Every 30 minutes");

    const built = buildCadenceFromPreset("weekdays", "08:45", 1, "");
    expect(built).toEqual({ cadenceKind: "cron", cadenceValue: "45 8 * * 1-5" });
    const parsed = parseScheduleToVisual(built.cadenceKind, built.cadenceValue);
    expect(parsed.preset).toBe("weekdays");
    expect(parsed.timeHHMM).toBe("08:45");
  });

  it("opens empty Automations Hub, drafts from natural language, creates, previews, edits, runs, and promotes to chat", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("sidebar-automations-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("sidebar-automations-btn"));
    const hub = await screen.findByTestId("automations-hub");
    expect(within(hub).getByTestId("automations-empty-hero")).toBeInTheDocument();
    expect(hub).not.toHaveTextContent(/English or Spanish/i);
    expect(screen.getByTestId("header-automations-breadcrumb")).toHaveTextContent("Automations");

    // Describe an automation in natural language via the empty hero bar
    fireEvent.change(within(hub).getByTestId("automations-hero-input"), {
      target: {
        value:
          "De lunes a viernes busca noticias de IA en la web y mandame un resumen por Telegram",
      },
    });
    fireEvent.click(within(hub).getByTestId("automations-hero-submit"));

    const modal = await screen.findByTestId("automation-create-modal");
    expect(modal).not.toHaveTextContent(/English or Spanish/i);
    const draftPreview = await within(modal).findByTestId("automation-draft-preview");
    expect(draftPreview).toHaveTextContent("Weekdays at 9:00 AM");
    expect(draftPreview).toHaveTextContent("Web search");
    expect(
      within(draftPreview).getByTestId("automation-draft-missing-connections"),
    ).toHaveTextContent("Connect Telegram");

    // Edit title inline directly in the preview card before turning on
    const inlineTitleInput = within(draftPreview).getByTestId("automation-draft-title-input");
    fireEvent.change(inlineTitleInput, { target: { value: "AI News Morning Brief" } });

    // Turn on directly from the 1-screen draft card
    fireEvent.click(within(draftPreview).getByTestId("automation-draft-turn-on-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("automation-create-modal")).not.toBeInTheDocument();
      expect(screen.getByTestId("automation-detail-pane")).toBeInTheDocument();
      expect(screen.getByTestId("automation-detail-title")).toHaveTextContent(
        "AI News Morning Brief",
      );
    });

    // Test preview runs a dry run without external delivery
    fireEvent.click(screen.getByTestId("automation-preview-btn"));
    const previewCard = await screen.findByTestId("automation-preview-result");
    expect(previewCard).toHaveTextContent("Dry run — nothing was sent to external apps");

    // Edit automation via visual builder
    fireEvent.click(screen.getByTestId("automation-edit-btn"));
    const editModal = await screen.findByTestId("automation-create-modal");
    fireEvent.change(within(editModal).getByTestId("automation-name-input"), {
      target: { value: "Daily AI News Digest" },
    });
    fireEvent.click(within(editModal).getByTestId("automation-preset-every-hour"));
    expect(within(editModal).getByTestId("automation-human-schedule-preview")).toHaveTextContent(
      "Every hour",
    );
    fireEvent.click(within(editModal).getByTestId("automation-save-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("automation-detail-title")).toHaveTextContent(
        "Daily AI News Digest",
      );
    });

    // Run now -> renders latest report with delivery receipt + Open as conversation button
    fireEvent.click(screen.getByTestId("automation-run-now-btn"));
    const report = await screen.findByTestId("automation-latest-report");
    expect(report).toHaveTextContent('Completed read-only run for "Daily AI News Digest".');
    expect(report).toHaveTextContent("Sent to Seri Inbox");

    // Toggle pause via switch
    const toggleSwitch = screen.getByTestId("automation-detail-switch");
    expect(toggleSwitch).toHaveAttribute("aria-checked", "true");
    fireEvent.click(toggleSwitch);
    await waitFor(() => {
      expect(toggleSwitch).toHaveAttribute("aria-checked", "false");
    });

    // Delete with inline confirm
    fireEvent.click(screen.getByTestId("automation-delete-btn"));
    fireEvent.click(screen.getByTestId("confirm-automation-delete-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("automations-empty-hero")).toBeInTheDocument();
    });
  });

  it("shows /schedule chip in ChatComposer and opens Automations Hub when invoked with no args", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    const input = await screen.findByTestId("chat-input");
    fireEvent.change(input, { target: { value: "/schedule " } });

    expect(await screen.findByTestId("composer-schedule-chip")).toHaveTextContent("schedule");

    // Submitting bare /schedule opens the Automations Hub
    fireEvent.keyDown(input, { key: "Enter" });
    expect(await screen.findByTestId("automations-hub")).toBeInTheDocument();
  });

  it("renders a clean non-technical AutomationProposalCard in InterruptCard for chat-created automations", async () => {
    const onResolve = vi.fn().mockResolvedValue(undefined);
    render(
      <InterruptCard
        request={{
          kind: "permission-approval",
          interruptId: "int-auto-1",
          callId: "call-auto-1",
          toolName: "create_automation",
          category: "automation",
          summary: 'Create automation "Morning Linear Digest"',
          detail:
            "Schedule: Weekdays at 9:00 AM\nAccess: Read-only · Linear\nDelivery: Seri Inbox, Telegram (Personal)",
          allowProjectGrant: false,
          suggestedShellPrefix: null,
        }}
        onResolve={onResolve}
      />,
    );

    const card = screen.getByTestId("automation-proposal-card");
    expect(card).toHaveTextContent('Create automation "Morning Linear Digest"');
    expect(card).toHaveTextContent("Read-only safe");
    expect(card).toHaveTextContent("Weekdays at 9:00 AM");
    expect(card).toHaveTextContent("Create & Turn On");

    fireEvent.click(within(card).getByTestId("interrupt-allow-once"));
    await waitFor(() => {
      expect(onResolve).toHaveBeenCalledWith("int-auto-1", {
        kind: "permission-decision",
        decision: "allow-once",
        note: null,
        grantedPrefix: null,
      });
    });
  });

  it("creates an automation from the Templates gallery and supports Custom MCP selection", async () => {
    const client = createPreviewClient({
      mcpServersByProject: {
        [GENERAL_PROJECT_ID]: [
          {
            name: "company-crm",
            transportKind: "http",
            displayTarget: "https://crm.internal/mcp",
            source: "user",
            enabled: true,
            removable: true,
            approvedStdio: true,
            toolCount: 3,
            tools: [],
          },
        ],
      },
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("sidebar-automations-btn"));
    fireEvent.click(await screen.findByTestId("automations-new-btn"));

    const modal = await screen.findByTestId("automation-create-modal");
    fireEvent.click(within(modal).getByTestId("automation-modal-tab-templates"));
    fireEvent.click(within(modal).getByTestId("modal-template-morning-news-digest"));

    // Template pre-fills Visual Builder cleanly
    expect(within(modal).getByTestId("automation-name-input")).toHaveValue(
      "Morning News & AI Brief",
    );
    expect(within(modal).getByTestId("automation-allow-web-toggle")).toHaveAttribute(
      "aria-checked",
      "true",
    );

    // Open Custom MCPs section and select our custom CRM MCP server
    fireEvent.click(within(modal).getByTestId("automation-custom-mcp-toggle"));
    const crmChip = await within(modal).findByTestId("automation-grant-mcp-company-crm");
    fireEvent.click(crmChip);
    expect(crmChip).toHaveAttribute("aria-pressed", "true");

    fireEvent.click(within(modal).getByTestId("automation-save-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("automation-detail-title")).toHaveTextContent(
        "Morning News & AI Brief",
      );
      expect(screen.getByTestId("automation-detail-pane")).toHaveTextContent("MCP: company-crm");
    });
  });

  it("renders staged Automation Action proposals in Review Inbox with Approve & Execute", async () => {
    const client = createPreviewClient({
      pendingReviews: [
        {
          proposal: {
            id: "rev-conn-1",
            kind: "connector-action",
            scope: "automation:sched-1",
            projectId: GENERAL_PROJECT_ID,
            targetPath: "connector-action:sched-1:connector_linear_create_issue",
            title: "Linear Triage: create_issue (linear)",
            proposedContent: JSON.stringify(
              {
                kind: "connector-account",
                scheduleId: "sched-1",
                scheduleName: "Linear Triage",
                accountId: "acc-lin-1",
                connectorId: "linear",
                serverName: null,
                toolName: "create_issue",
                qualifiedToolName: "connector_linear_create_issue",
                toolFingerprint: null,
                arguments: { title: "Follow up on flaky CI" },
                expiresAtMs: Date.now() + 3_600_000,
              },
              null,
              2,
            ),
            baseSha256: null,
            status: "pending",
            createdAtMs: Date.now(),
            resolvedAtMs: null,
          },
          currentContent: "",
          diff: {
            path: "linear/create_issue",
            added: 5,
            removed: 0,
            hunks: [],
          },
          staleOnDisk: false,
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("sidebar-review-pill-btn"));
    const modal = await screen.findByTestId("settings-modal");
    const actionCard = await within(modal).findByTestId("review-connector-action-rev-conn-1");
    expect(actionCard).toHaveTextContent("linear");
    expect(actionCard).toHaveTextContent("create_issue");
    expect(actionCard).toHaveTextContent("from Linear Triage");
    expect(actionCard).toHaveTextContent("Follow up on flaky CI");

    const approveBtn = within(modal).getByTestId("review-approve-rev-conn-1");
    expect(approveBtn).toHaveTextContent("Approve & Execute");
    fireEvent.click(approveBtn);
    await waitFor(() => {
      expect(within(modal).queryByTestId("review-proposal-rev-conn-1")).not.toBeInTheDocument();
    });
  });
});

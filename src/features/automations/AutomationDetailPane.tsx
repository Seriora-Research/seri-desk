import {
  AlertTriangle,
  ArrowUpRight,
  Bell,
  BellOff,
  Check,
  Clock,
  Eye,
  Folder,
  Globe,
  Loader2,
  Pencil,
  Play,
  Plug,
  Send,
  Shield,
  Square,
  Trash2,
  Zap,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type {
  AutomationPreviewResult_Serialize,
  ScheduleRecord_Serialize,
  ScheduleRunRecord_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, InlineConfirm } from "../../components/ui";
import { formatError, GENERAL_PROJECT_ID } from "../../lib/ipc";
import { RelativeTime } from "../../lib/relativeTime";
import { useAppSelector } from "../../stores/appStore";
import { MarkdownContent } from "../chat/MarkdownContent";
import { ConnectorIcon } from "../connectors/ConnectorIcon";
import {
  formatDurationShort,
  formatNextRunSummary,
  humanizeCadence,
  humanizeScheduleIssue,
  isScheduleRunning,
  runStatusMeta,
  scheduleNeedsAttention,
} from "./scheduleHumanizer";

const EMPTY_RUNS: readonly ScheduleRunRecord_Serialize[] = [];

export interface AutomationDetailPaneProps {
  schedule: ScheduleRecord_Serialize;
}

export function AutomationDetailPane({ schedule }: AutomationDetailPaneProps) {
  const projects = useAppSelector((s) => s.projects);
  const reflexes = useAppSelector((s) => s.reflexes);
  const capabilities = useAppSelector((s) => s.automationCapabilities);
  const runs = useAppSelector((s) => s.scheduleRunsById[schedule.id] ?? EMPTY_RUNS);

  const loadScheduleRuns = useAppSelector((s) => s.loadScheduleRuns);
  const pauseSchedule = useAppSelector((s) => s.pauseSchedule);
  const resumeSchedule = useAppSelector((s) => s.resumeSchedule);
  const runScheduleNow = useAppSelector((s) => s.runScheduleNow);
  const runSchedulePreview = useAppSelector((s) => s.runSchedulePreview);
  const cancelScheduleRun = useAppSelector((s) => s.cancelScheduleRun);
  const deleteSchedule = useAppSelector((s) => s.deleteSchedule);
  const promoteAutomationSession = useAppSelector((s) => s.promoteAutomationSession);
  const openCreateAutomationModal = useAppSelector((s) => s.openCreateAutomationModal);
  const openSettings = useAppSelector((s) => s.openSettings);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);

  const [selectedRunId, setSelectedRunId] = useState<string | null>(null);
  const [previewResult, setPreviewResult] = useState<AutomationPreviewResult_Serialize | null>(
    null,
  );
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    setSelectedRunId(null);
    setPreviewResult(null);
    setLocalError(null);
    void loadScheduleRuns(schedule.id, 30);
  }, [loadScheduleRuns, schedule.id]);

  const projectName = useMemo(() => {
    if (schedule.projectId === GENERAL_PROJECT_ID) {
      return "General";
    }
    return projects.find((p) => p.id === schedule.projectId)?.name ?? "Project";
  }, [projects, schedule.projectId]);

  const linkedReflex = useMemo(
    () => (schedule.reflexId ? (reflexes.find((r) => r.id === schedule.reflexId) ?? null) : null),
    [reflexes, schedule.reflexId],
  );

  const activeRun: ScheduleRunRecord_Serialize | null = useMemo(() => {
    if (runs.length === 0) return null;
    if (selectedRunId) {
      return runs.find((r) => r.id === selectedRunId) ?? runs[0] ?? null;
    }
    return runs[0] ?? null;
  }, [runs, selectedRunId]);

  const integrationDisplayName = (connectorId: string): string =>
    capabilities?.integrations.find((i) => i.connectorId === connectorId)?.displayName ??
    connectorId;

  const isRunning = isScheduleRunning(schedule);
  const needsAttention = scheduleNeedsAttention(schedule);
  const recovery = useMemo(() => {
    const raw =
      schedule.pauseReason ?? (schedule.consecutiveFailures > 0 ? runs[0]?.error : null) ?? null;
    return raw ? humanizeScheduleIssue(raw) : null;
  }, [runs, schedule.consecutiveFailures, schedule.pauseReason]);

  const handleToggleEnabled = async () => {
    setBusyAction("toggle");
    setLocalError(null);
    try {
      if (schedule.enabled) {
        await pauseSchedule(schedule.id, "Paused by user");
      } else {
        await resumeSchedule(schedule.id);
      }
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleTestPreview = async () => {
    setBusyAction("preview");
    setLocalError(null);
    try {
      const result = await runSchedulePreview(schedule.id);
      setPreviewResult(result);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleRunNow = async () => {
    setBusyAction("run");
    setLocalError(null);
    setPreviewResult(null);
    try {
      const run = await runScheduleNow(schedule.id);
      setSelectedRunId(run.id);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleStop = async () => {
    setBusyAction("stop");
    setLocalError(null);
    try {
      await cancelScheduleRun(schedule.id);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleDelete = async () => {
    setBusyAction("delete");
    setLocalError(null);
    try {
      await deleteSchedule(schedule.id);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleOpenAsChat = async (sessionId: string) => {
    setBusyAction("promote");
    setLocalError(null);
    try {
      await promoteAutomationSession(sessionId);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const deliveryTargets =
    schedule.deliveryTargets.length > 0
      ? schedule.deliveryTargets
      : [{ kind: "seri-inbox" as const, desktopNotification: true }];

  return (
    <div
      data-testid="automation-detail-pane"
      className="flex min-h-0 flex-1 flex-col overflow-y-auto px-6 py-5"
    >
      <div className="mx-auto flex w-full max-w-[780px] flex-col gap-5">
        {/* Header */}
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <h2
                data-testid="automation-detail-title"
                className="truncate text-[18px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]"
              >
                {schedule.name}
              </h2>
              <Badge
                dotColor={
                  isRunning
                    ? "var(--ds-status-blue)"
                    : needsAttention
                      ? "var(--ds-status-orange)"
                      : schedule.enabled
                        ? "var(--ds-status-green-mid)"
                        : "var(--ds-text-muted)"
                }
              >
                {isRunning
                  ? "Running"
                  : needsAttention
                    ? "Needs attention"
                    : schedule.enabled
                      ? "Active"
                      : "Paused"}
              </Badge>
              {schedule.targetKind === "reflex" && (
                <Badge variant="muted">
                  <Zap className="h-2.5 w-2.5" strokeWidth={1.7} />
                  <span>0-token fast mode</span>
                </Badge>
              )}
            </div>

            <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-[12px] text-[var(--ds-text-secondary)]">
              <span className="inline-flex items-center gap-1.5">
                <Clock className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
                <span>
                  {humanizeCadence(schedule.cadenceKind, schedule.cadenceValue, schedule.timezone)}
                </span>
              </span>
              <span className="text-[var(--ds-text-muted)]">·</span>
              <span
                data-testid="automation-detail-next-run"
                className="text-[var(--ds-text-muted)]"
              >
                {formatNextRunSummary(schedule)}
              </span>
              <span className="text-[var(--ds-text-muted)]">·</span>
              <span className="inline-flex items-center gap-1 text-[var(--ds-text-muted)]">
                <Folder className="h-3 w-3" strokeWidth={1.6} />
                <span>{projectName}</span>
              </span>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            {isRunning ? (
              <Button
                variant="danger"
                size="sm"
                data-testid="automation-stop-btn"
                disabled={busyAction !== null}
                onClick={() => void handleStop()}
              >
                <Square className="h-3 w-3" strokeWidth={1.7} />
                <span>Stop</span>
              </Button>
            ) : (
              <>
                <Button
                  variant="secondary"
                  size="sm"
                  data-testid="automation-preview-btn"
                  disabled={busyAction !== null}
                  title="Run a dry test without sending messages to Telegram, Slack, or WhatsApp"
                  onClick={() => void handleTestPreview()}
                >
                  {busyAction === "preview" ? (
                    <Loader2 className="h-3 w-3 animate-spin" strokeWidth={1.7} />
                  ) : (
                    <Eye className="h-3 w-3" strokeWidth={1.7} />
                  )}
                  <span>Test preview</span>
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  data-testid="automation-run-now-btn"
                  disabled={busyAction !== null}
                  onClick={() => void handleRunNow()}
                >
                  {busyAction === "run" ? (
                    <Loader2 className="h-3 w-3 animate-spin" strokeWidth={1.7} />
                  ) : (
                    <Play className="h-3 w-3" strokeWidth={1.7} />
                  )}
                  <span>Run now</span>
                </Button>
              </>
            )}

            <Button
              variant="secondary"
              size="sm"
              data-testid="automation-edit-btn"
              disabled={busyAction !== null}
              onClick={() => openCreateAutomationModal({ editScheduleId: schedule.id })}
            >
              <Pencil className="h-3 w-3" strokeWidth={1.6} />
              <span>Edit</span>
            </Button>

            <button
              type="button"
              role="switch"
              aria-checked={schedule.enabled}
              aria-label={schedule.enabled ? `Pause ${schedule.name}` : `Enable ${schedule.name}`}
              data-testid="automation-detail-switch"
              disabled={busyAction !== null}
              onClick={() => void handleToggleEnabled()}
              className={`ds-focus-ring relative inline-flex h-6 w-10 shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:opacity-45 ${
                schedule.enabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-hover)]"
              }`}
            >
              <span
                className={`inline-block h-4 w-4 rounded-full bg-white shadow-sm transition-transform ${
                  schedule.enabled ? "translate-x-5" : "translate-x-1"
                }`}
              />
            </button>

            <InlineConfirm
              warning="Delete?"
              confirmLabel="Delete"
              confirmTestId="confirm-automation-delete-btn"
              busy={busyAction === "delete"}
              resetKey={schedule.id}
              onConfirm={handleDelete}
            >
              {({ arm, disabled }) => (
                <button
                  type="button"
                  data-testid="automation-delete-btn"
                  aria-label={`Delete ${schedule.name}`}
                  title="Delete automation"
                  disabled={disabled || busyAction !== null}
                  onClick={arm}
                  className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)] disabled:opacity-45"
                >
                  <Trash2 className="h-3.5 w-3.5" strokeWidth={1.6} />
                </button>
              )}
            </InlineConfirm>
          </div>
        </div>

        {localError && (
          <div
            role="alert"
            className="flex items-center gap-2 rounded-[10px] bg-[var(--ds-danger-bg)] px-3.5 py-2.5 text-[12px] text-[var(--ds-danger-text)]"
          >
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.7} />
            <span>{localError}</span>
          </div>
        )}

        {/* Humanized Attention Banner */}
        {needsAttention && recovery && (
          <div
            data-testid="automation-attention-banner"
            className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] bg-[var(--ds-warning-bg)] px-4 py-3 text-[12px] text-[var(--ds-warning-text)]"
          >
            <div className="flex min-w-0 items-start gap-2.5">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" strokeWidth={1.7} />
              <div className="min-w-0">
                <div className="font-medium">{recovery.headline}</div>
                <p className="mt-0.5 text-[11.5px] opacity-90">{recovery.guidance}</p>
              </div>
            </div>
            <Button
              variant="secondary"
              size="sm"
              data-testid="automation-recovery-cta"
              onClick={() => {
                if (recovery.actionKind === "models") {
                  openSettings("models");
                } else if (recovery.actionKind === "integrations") {
                  openIntegrations({ tab: "catalog" });
                } else {
                  void handleToggleEnabled();
                }
              }}
            >
              {recovery.actionLabel}
            </Button>
          </div>
        )}

        {/* Instructions + Access & Delivery Strip */}
        <div className="rounded-[12px] bg-[var(--ds-bg-elevated)] p-4">
          <div className="text-[11px] font-medium tracking-wide text-[var(--ds-text-muted)] uppercase">
            {schedule.targetKind === "reflex" ? "Compiled procedure" : "Instructions"}
          </div>
          <p className="mt-1.5 whitespace-pre-wrap text-[13px] leading-relaxed text-[var(--ds-text-primary)]">
            {schedule.targetKind === "reflex"
              ? linkedReflex
                ? `${linkedReflex.name} — ${linkedReflex.description || `${linkedReflex.steps.length} deterministic steps`}`
                : `Compiled Reflex (${schedule.reflexId ?? "unlinked"})`
              : schedule.prompt}
          </p>

          <div className="mt-3.5 flex flex-wrap items-center gap-1.5 border-t border-[var(--ds-border-color)] pt-3">
            <span className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] text-[var(--ds-text-secondary)]">
              <Shield className="h-3 w-3 text-[var(--ds-status-green-mid)]" strokeWidth={1.7} />
              <span>
                {schedule.capabilityGrants.some((g) => !g.readOnly)
                  ? "Staged writes → Review Inbox"
                  : "Read-only safe mode"}
              </span>
            </span>

            {schedule.allowWebTools && (
              <span className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] text-[var(--ds-text-secondary)]">
                <Globe className="h-3 w-3 text-[var(--ds-accent)]" strokeWidth={1.7} />
                <span>Web search</span>
              </span>
            )}

            {schedule.capabilityGrants.map((grant) =>
              grant.kind === "connector-account" ? (
                <span
                  key={`conn:${grant.accountId}`}
                  className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] text-[var(--ds-text-secondary)]"
                >
                  <ConnectorIcon
                    iconKey={grant.connectorId}
                    variant="brand"
                    className="h-3 w-3 shrink-0"
                  />
                  <span>{integrationDisplayName(grant.connectorId)}</span>
                </span>
              ) : (
                <span
                  key={`mcp:${grant.serverName}`}
                  className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] text-[var(--ds-text-secondary)]"
                >
                  <Plug className="h-3 w-3 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
                  <span>MCP: {grant.serverName}</span>
                </span>
              ),
            )}

            <span className="mx-1 text-[11px] text-[var(--ds-text-muted)]">→</span>

            {deliveryTargets.map((target) =>
              target.kind === "seri-inbox" ? (
                <span
                  key="seri-inbox"
                  className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] text-[var(--ds-text-secondary)]"
                >
                  <Bell className="h-3 w-3 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
                  <span>Seri Inbox</span>
                </span>
              ) : (
                <span
                  key={`deliv-${target.connectorId}-${target.accountId}`}
                  className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] text-[var(--ds-text-secondary)]"
                >
                  <ConnectorIcon
                    iconKey={target.connectorId}
                    variant="brand"
                    className="h-3 w-3 shrink-0"
                  />
                  <span>{target.targetLabel || integrationDisplayName(target.connectorId)}</span>
                </span>
              ),
            )}

            {schedule.notifyOnlyOnActionable && (
              <span className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] text-[var(--ds-text-muted)]">
                <BellOff className="h-3 w-3" strokeWidth={1.6} />
                <span>Quiet unless actionable</span>
              </span>
            )}
          </div>
        </div>

        {/* Dry-Run Preview Card */}
        {previewResult && (
          <div
            data-testid="automation-preview-result"
            className="rounded-[12px] border border-[var(--ds-accent)]/30 bg-[var(--ds-bg-elevated)] p-4"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Eye className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={1.7} />
                <span className="text-[12.5px] font-semibold text-[var(--ds-text-primary)]">
                  Test preview
                </span>
                <span className="text-[11px] text-[var(--ds-text-muted)]">
                  Dry run — nothing was sent to external apps
                </span>
              </div>
              <button
                type="button"
                onClick={() => setPreviewResult(null)}
                className="text-[11px] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
              >
                Dismiss
              </button>
            </div>

            {previewResult.error ? (
              <p className="mt-2.5 text-[12.5px] text-[var(--ds-danger-text)]">
                {previewResult.error}
              </p>
            ) : (
              <div className="mt-3 text-[13px] leading-relaxed text-[var(--ds-text-primary)]">
                <MarkdownContent content={previewResult.summary} />
              </div>
            )}

            <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--ds-border-color)] pt-2.5 text-[11px] text-[var(--ds-text-muted)]">
              <span className="inline-flex items-center gap-1.5">
                <Send className="h-3 w-3" strokeWidth={1.6} />
                <span>
                  {previewResult.wasQuiet
                    ? "Quiet run — would stay silent and not send notifications"
                    : `Would deliver to: ${previewResult.wouldDeliverTo.join(", ") || "Seri Inbox"}`}
                </span>
              </span>
              {previewResult.sessionId && (
                <button
                  type="button"
                  onClick={() => void handleOpenAsChat(previewResult.sessionId as string)}
                  className="inline-flex items-center gap-1 font-medium text-[var(--ds-accent)] hover:underline"
                >
                  <span>Open as conversation</span>
                  <ArrowUpRight className="h-3 w-3" strokeWidth={1.8} />
                </button>
              )}
            </div>
          </div>
        )}

        {/* Latest / Selected Run Report */}
        <div className="flex flex-col gap-3">
          <div className="flex items-center justify-between">
            <h3 className="text-[12px] font-semibold tracking-wide text-[var(--ds-text-muted)] uppercase">
              {activeRun && runs[0] && activeRun.id !== runs[0].id
                ? "Selected run report"
                : "Latest report"}
            </h3>
            {activeRun?.sessionId && (
              <Button
                variant="ghost"
                size="sm"
                data-testid="automation-open-conversation-btn"
                disabled={busyAction !== null}
                onClick={() => void handleOpenAsChat(activeRun.sessionId as string)}
              >
                <span>Open as conversation</span>
                <ArrowUpRight className="h-3.5 w-3.5" strokeWidth={1.7} />
              </Button>
            )}
          </div>

          {!activeRun ? (
            <div
              data-testid="automation-no-runs"
              className="flex flex-col items-center justify-center rounded-[12px] bg-[var(--ds-bg-elevated)] px-6 py-10 text-center"
            >
              <Clock className="h-6 w-6 text-[var(--ds-text-muted)] opacity-60" strokeWidth={1.5} />
              <p className="mt-2.5 text-[13px] font-medium text-[var(--ds-text-primary)]">
                No runs yet
              </p>
              <p className="mt-1 max-w-sm text-[12px] text-[var(--ds-text-secondary)]">
                Run a quick test preview to see what Seri will produce, or wait for the next
                scheduled slot.
              </p>
              <div className="mt-4 flex items-center gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={busyAction !== null}
                  onClick={() => void handleTestPreview()}
                >
                  <Eye className="h-3 w-3" strokeWidth={1.6} />
                  <span>Test preview</span>
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={busyAction !== null}
                  onClick={() => void handleRunNow()}
                >
                  <Play className="h-3 w-3" strokeWidth={1.6} />
                  <span>Run now</span>
                </Button>
              </div>
            </div>
          ) : (
            <div
              data-testid="automation-latest-report"
              className="rounded-[12px] bg-[var(--ds-bg-elevated)] p-4"
            >
              <div className="flex flex-wrap items-center justify-between gap-2 pb-3 border-b border-[var(--ds-border-color)]">
                <div className="flex flex-wrap items-center gap-2">
                  <Badge dotColor={runStatusMeta(activeRun.status).dotColor}>
                    {runStatusMeta(activeRun.status).label}
                  </Badge>
                  {activeRun.wasQuiet && <Badge variant="muted">Nothing new · quiet run</Badge>}
                  <span className="text-[11.5px] text-[var(--ds-text-muted)]">
                    <RelativeTime timestampMs={activeRun.finishedAtMs ?? activeRun.startedAtMs} />
                  </span>
                  {formatDurationShort(
                    activeRun.finishedAtMs !== null
                      ? activeRun.finishedAtMs - activeRun.startedAtMs
                      : null,
                  ) && (
                    <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                      {formatDurationShort(
                        activeRun.finishedAtMs !== null
                          ? activeRun.finishedAtMs - activeRun.startedAtMs
                          : null,
                      )}
                    </span>
                  )}
                </div>

                {activeRun.deliveryReceipts.length > 0 && (
                  <div className="flex flex-wrap items-center gap-1.5">
                    {activeRun.deliveryReceipts.map((receipt) => (
                      <span
                        key={`${receipt.connectorId ?? "inbox"}:${receipt.targetLabel}`}
                        className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10.5px] ${
                          receipt.error
                            ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
                            : receipt.skippedQuiet
                              ? "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)]"
                              : "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                        }`}
                      >
                        {receipt.delivered ? (
                          <Check className="h-2.5 w-2.5" strokeWidth={2} />
                        ) : receipt.error ? (
                          <AlertTriangle className="h-2.5 w-2.5" strokeWidth={2} />
                        ) : (
                          <BellOff className="h-2.5 w-2.5" strokeWidth={1.8} />
                        )}
                        <span>
                          {receipt.delivered
                            ? `Sent to ${receipt.targetLabel}`
                            : receipt.skippedQuiet
                              ? `${receipt.targetLabel} (quiet)`
                              : `${receipt.targetLabel}: ${receipt.error}`}
                        </span>
                      </span>
                    ))}
                  </div>
                )}
              </div>

              {activeRun.error ? (
                <div className="mt-3 rounded-[8px] bg-[var(--ds-danger-bg)] px-3 py-2.5 text-[12px] text-[var(--ds-danger-text)]">
                  {activeRun.error}
                </div>
              ) : activeRun.summary ? (
                <div className="mt-3 text-[13px] leading-relaxed text-[var(--ds-text-primary)]">
                  <MarkdownContent content={activeRun.summary} />
                </div>
              ) : (
                <p className="mt-3 text-[12px] text-[var(--ds-text-muted)]">
                  Run completed without output text.
                </p>
              )}
            </div>
          )}
        </div>

        {/* Recent History */}
        {runs.length > 1 && (
          <div className="flex flex-col gap-2">
            <h3 className="text-[12px] font-semibold tracking-wide text-[var(--ds-text-muted)] uppercase">
              Run history ({runs.length})
            </h3>
            <div className="flex flex-col gap-1">
              {runs.map((run) => {
                const isSelected = activeRun?.id === run.id;
                const meta = runStatusMeta(run.status);
                const duration = formatDurationShort(
                  run.finishedAtMs !== null ? run.finishedAtMs - run.startedAtMs : null,
                );
                return (
                  <button
                    key={run.id}
                    type="button"
                    data-testid={`automation-run-row-${run.id}`}
                    onClick={() => setSelectedRunId(run.id)}
                    className={`ds-focus-ring flex w-full items-center justify-between gap-3 rounded-[8px] px-3 py-2 text-left transition-colors ${
                      isSelected
                        ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                        : "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)]"
                    }`}
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <span
                        className="h-2 w-2 shrink-0 rounded-full"
                        style={{ backgroundColor: meta.dotColor }}
                      />
                      <span className="truncate text-[12px] font-medium text-[var(--ds-text-primary)]">
                        {run.error
                          ? run.error
                          : run.wasQuiet
                            ? "Nothing new (quiet run)"
                            : (run.summary?.split("\n")[0] ?? meta.label)}
                      </span>
                    </div>
                    <div className="flex shrink-0 items-center gap-2.5 text-[11px] text-[var(--ds-text-muted)]">
                      {duration && <span className="font-mono">{duration}</span>}
                      <RelativeTime timestampMs={run.finishedAtMs ?? run.startedAtMs} />
                    </div>
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

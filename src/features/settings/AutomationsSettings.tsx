import {
  AlertCircle,
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Clock,
  Globe,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Shield,
  Trash2,
  Zap,
} from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import type {
  ScheduleCadenceKind,
  ScheduleRecord_Serialize,
  ScheduleRunStatus,
  ScheduleTargetKind,
} from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

const CADENCE_HINTS: Record<ScheduleCadenceKind, { placeholder: string; hint: string }> = {
  cron: {
    placeholder: "0 9 * * 1-5",
    hint: "5-field cron expression in local/selected timezone (e.g. 0 9 * * 1-5 for weekdays at 09:00).",
  },
  interval: {
    placeholder: "3600",
    hint: "Interval in seconds between runs (e.g. 3600 = every hour).",
  },
  once: {
    placeholder: "2026-12-31T09:00:00Z",
    hint: "One-shot RFC 3339 / ISO-8601 timestamp with explicit timezone offset.",
  },
};

function formatTimestamp(ms: number | null): string {
  if (ms === null || !Number.isFinite(ms)) {
    return "—";
  }
  return new Date(ms).toLocaleString();
}

function runStatusDotColor(status: ScheduleRunStatus): string {
  switch (status) {
    case "ok":
      return "var(--ds-status-green-mid)";
    case "running":
    case "claimed":
      return "var(--ds-status-blue)";
    case "paused":
    case "timed-out":
      return "var(--ds-status-orange)";
    case "skipped":
      return "var(--ds-text-muted)";
    case "failed":
      return "var(--ds-status-red)";
  }
}

const DEFAULT_SCHEDULE_TIMEZONE = "local";
type ScheduleTimezoneMode = "local" | "UTC" | "custom";

export function AutomationsSettings() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const projects = useAppSelector((s) => s.projects);
  const schedules = useAppSelector((s) => s.schedules);
  const schedulesLoading = useAppSelector((s) => s.schedulesLoading);
  const scheduleRunsById = useAppSelector((s) => s.scheduleRunsById);
  const reflexes = useAppSelector((s) => s.reflexes);
  const reflexesCount = reflexes.length;
  const reflexSuggestions = useAppSelector((s) => s.reflexSuggestions);

  const loadSchedules = useAppSelector((s) => s.loadSchedules);
  const loadReflexes = useAppSelector((s) => s.loadReflexes);
  const loadReflexSuggestions = useAppSelector((s) => s.loadReflexSuggestions);
  const createSchedule = useAppSelector((s) => s.createSchedule);
  const deleteSchedule = useAppSelector((s) => s.deleteSchedule);
  const pauseSchedule = useAppSelector((s) => s.pauseSchedule);
  const resumeSchedule = useAppSelector((s) => s.resumeSchedule);
  const runScheduleNow = useAppSelector((s) => s.runScheduleNow);
  const loadScheduleRuns = useAppSelector((s) => s.loadScheduleRuns);
  const openReflexes = useAppSelector((s) => s.openReflexes);
  const closeSettings = useAppSelector((s) => s.closeSettings);

  const [name, setName] = useState("");
  const [targetKind, setTargetKind] = useState<ScheduleTargetKind>("prompt");
  const [selectedReflexId, setSelectedReflexId] = useState("");
  const [prompt, setPrompt] = useState("");
  const [cadenceKind, setCadenceKind] = useState<ScheduleCadenceKind>("cron");
  const [cadenceValue, setCadenceValue] = useState("0 9 * * 1-5");
  const [timezoneMode, setTimezoneMode] = useState<ScheduleTimezoneMode>(DEFAULT_SCHEDULE_TIMEZONE);
  const [customTimezoneOffset, setCustomTimezoneOffset] = useState("");
  const [allowWebTools, setAllowWebTools] = useState(false);
  const [expandedRuns, setExpandedRuns] = useState<Record<string, boolean>>({});
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  const activeProject = projects.find((p) => p.id === activeProjectId) ?? projects[0];
  const effectiveReflexId =
    selectedReflexId && reflexes.some((r) => r.id === selectedReflexId)
      ? selectedReflexId
      : (reflexes[0]?.id ?? "");

  useEffect(() => {
    void loadSchedules(activeProjectId);
    void loadReflexes(activeProjectId);
    void loadReflexSuggestions(activeProjectId);
  }, [activeProjectId, loadSchedules, loadReflexes, loadReflexSuggestions]);

  const handleCadenceKindChange = (nextKind: ScheduleCadenceKind) => {
    setCadenceKind(nextKind);
    setCadenceValue(CADENCE_HINTS[nextKind].placeholder);
  };

  const handleCreate = async (event: FormEvent) => {
    event.preventDefault();
    const trimmedName = name.trim();
    const trimmedPrompt = prompt.trim();
    const trimmedCadence = cadenceValue.trim();
    const resolvedTimezone = timezoneMode === "custom" ? customTimezoneOffset.trim() : timezoneMode;
    if (!trimmedName || !trimmedCadence || !resolvedTimezone) {
      return;
    }
    if (targetKind === "prompt" && !trimmedPrompt) {
      return;
    }
    if (targetKind === "reflex" && !effectiveReflexId) {
      return;
    }
    setBusyKey("create");
    setLocalError(null);
    try {
      await createSchedule({
        projectId: activeProjectId,
        name: trimmedName,
        prompt: targetKind === "reflex" ? "" : trimmedPrompt,
        targetKind,
        reflexId: targetKind === "reflex" ? effectiveReflexId : null,
        cadenceKind,
        cadenceValue: trimmedCadence,
        timezone: resolvedTimezone,
        allowWebTools: targetKind === "reflex" ? false : allowWebTools,
      });
      setName("");
      setPrompt("");
      setTimezoneMode(DEFAULT_SCHEDULE_TIMEZONE);
      setCustomTimezoneOffset("");
      setAllowWebTools(false);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleTogglePause = async (schedule: ScheduleRecord_Serialize) => {
    setBusyKey(`toggle:${schedule.id}`);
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
      setBusyKey(null);
    }
  };

  const handleRunNow = async (scheduleId: string) => {
    setBusyKey(`run:${scheduleId}`);
    setLocalError(null);
    try {
      await runScheduleNow(scheduleId);
      setExpandedRuns((prev) => ({ ...prev, [scheduleId]: true }));
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleDelete = async (scheduleId: string) => {
    setBusyKey(`delete:${scheduleId}`);
    setLocalError(null);
    try {
      await deleteSchedule(scheduleId);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleToggleHistory = async (scheduleId: string) => {
    const willOpen = !expandedRuns[scheduleId];
    setExpandedRuns((prev) => ({ ...prev, [scheduleId]: willOpen }));
    if (willOpen) {
      await loadScheduleRuns(scheduleId, 20);
    }
  };

  const cadenceMeta = CADENCE_HINTS[cadenceKind];

  return (
    <section data-testid="automations-settings" className="flex flex-col gap-6">
      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div
        data-testid="automations-reflexes-card"
        className="ds-border flex flex-wrap items-center justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-canvas)] px-4 py-3"
      >
        <div className="flex min-w-0 items-center gap-2.5">
          <Zap className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                Compiled Reflexes
              </span>
              <Badge variant="muted">0-token</Badge>
              {reflexesCount > 0 && <Badge variant="subtle">{reflexesCount} saved</Badge>}
              {reflexSuggestions.length > 0 && (
                <Badge
                  variant="subtle"
                  data-testid="automations-reflex-suggestions-badge"
                  dotColor="var(--ds-status-orange)"
                >
                  {reflexSuggestions.length} detected
                </Badge>
              )}
            </div>
            <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-secondary)]">
              Run deterministic compiled procedures locally without spending tokens.
            </p>
          </div>
        </div>
        <Button
          variant="secondary"
          size="sm"
          data-testid="automations-open-reflexes-btn"
          onClick={() => {
            closeSettings();
            openReflexes();
          }}
        >
          <Zap className="h-3 w-3" strokeWidth={1.6} />
          <span>Manage Reflexes</span>
        </Button>
      </div>

      <form
        onSubmit={(event) => void handleCreate(event)}
        className="ds-border flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-canvas)] p-4"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Clock className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              New Scheduled Task
            </h4>
            <Badge dotColor="var(--ds-status-green-mid)">
              <Shield className="h-2.5 w-2.5" strokeWidth={1.75} />
              <span>Read-Only Sandbox</span>
            </Badge>
            <InfoTooltip
              label="Read-Only Sandbox"
              text="Unattended runs execute in read-only mode (no file writes or shell commands). Missed slots during sleep are skipped, and 3 consecutive failures auto-pause the schedule."
            />
          </div>
          <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
            Project: {activeProject?.name ?? activeProjectId}
          </span>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <div className="flex flex-col gap-1">
            <label
              htmlFor="schedule-name-input"
              className="text-[11px] text-[var(--ds-text-secondary)]"
            >
              Name
            </label>
            <Input
              id="schedule-name-input"
              value={name}
              data-testid="schedule-name-input"
              placeholder="Morning repo digest"
              disabled={busyKey === "create"}
              onChange={(event) => setName(event.target.value)}
            />
          </div>

          <div className="grid grid-cols-2 gap-2">
            <label className="flex flex-col gap-1">
              <span className="text-[11px] text-[var(--ds-text-secondary)]">Cadence</span>
              <select
                value={cadenceKind}
                data-testid="schedule-cadence-kind"
                disabled={busyKey === "create"}
                onChange={(event) =>
                  handleCadenceKindChange(event.target.value as ScheduleCadenceKind)
                }
                className="ds-input h-8 px-2 text-xs transition-shadow disabled:opacity-50"
              >
                <option
                  value="cron"
                  className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                >
                  Cron
                </option>
                <option
                  value="interval"
                  className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                >
                  Interval (sec)
                </option>
                <option
                  value="once"
                  className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                >
                  Once (ISO)
                </option>
              </select>
            </label>

            <div className="flex flex-col gap-1">
              <div className="flex items-center gap-1">
                <label
                  htmlFor="schedule-cadence-value"
                  className="text-[11px] text-[var(--ds-text-secondary)]"
                >
                  Value
                </label>
                <InfoTooltip label="Cadence value" text={cadenceMeta.hint} />
              </div>
              <Input
                id="schedule-cadence-value"
                value={cadenceValue}
                data-testid="schedule-cadence-value"
                placeholder={cadenceMeta.placeholder}
                disabled={busyKey === "create"}
                onChange={(event) => setCadenceValue(event.target.value)}
                className="font-mono text-xs"
              />
            </div>
          </div>
        </div>

        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          <label className="flex flex-col gap-1">
            <span className="text-[11px] text-[var(--ds-text-secondary)]">Timezone</span>
            <select
              value={timezoneMode}
              data-testid="schedule-timezone-select"
              disabled={busyKey === "create"}
              onChange={(event) => setTimezoneMode(event.target.value as ScheduleTimezoneMode)}
              className="ds-input h-8 px-2 text-xs transition-shadow disabled:opacity-50"
            >
              <option
                value="local"
                className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
              >
                Local OS timezone
              </option>
              <option
                value="UTC"
                className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
              >
                UTC
              </option>
              <option
                value="custom"
                className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
              >
                Custom offset (e.g. -03:00)
              </option>
            </select>
          </label>

          {timezoneMode === "custom" && (
            <div className="flex flex-col gap-1">
              <label
                htmlFor="schedule-timezone-offset"
                className="text-[11px] text-[var(--ds-text-secondary)]"
              >
                Fixed Offset
              </label>
              <Input
                id="schedule-timezone-offset"
                value={customTimezoneOffset}
                data-testid="schedule-timezone-offset"
                placeholder="-03:00 or +02:00"
                disabled={busyKey === "create"}
                onChange={(event) => setCustomTimezoneOffset(event.target.value)}
                className="font-mono text-xs"
              />
            </div>
          )}
        </div>

        <div className="flex flex-col gap-1.5">
          <span className="text-[11px] text-[var(--ds-text-secondary)]">Action</span>
          <fieldset
            aria-label="Schedule action type"
            className="m-0 inline-flex w-fit items-center gap-1 rounded-[8px] border-0 bg-[var(--ds-bg-recessed)] p-1"
          >
            <button
              type="button"
              data-testid="schedule-target-prompt"
              aria-pressed={targetKind === "prompt"}
              disabled={busyKey === "create"}
              onClick={() => setTargetKind("prompt")}
              className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                targetKind === "prompt"
                  ? "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)] shadow-sm"
                  : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              Prompt
            </button>
            <button
              type="button"
              data-testid="schedule-target-reflex"
              aria-pressed={targetKind === "reflex"}
              disabled={busyKey === "create"}
              onClick={() => setTargetKind("reflex")}
              className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                targetKind === "reflex"
                  ? "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)] shadow-sm"
                  : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <Zap className="h-3 w-3" strokeWidth={1.6} />
              <span>0-Token Reflex</span>
            </button>
          </fieldset>
        </div>

        {targetKind === "prompt" ? (
          <label className="flex flex-col gap-1">
            <span className="text-[11px] text-[var(--ds-text-secondary)]">Prompt</span>
            <textarea
              rows={3}
              value={prompt}
              data-testid="schedule-prompt-input"
              placeholder="Summarize open TODOs and recent git status without modifying files..."
              disabled={busyKey === "create"}
              onChange={(event) => setPrompt(event.target.value)}
              className="ds-input w-full resize-y px-2.5 py-2 text-xs"
            />
          </label>
        ) : (
          <div className="flex flex-col gap-1">
            <label
              htmlFor="schedule-reflex-select"
              className="text-[11px] text-[var(--ds-text-secondary)]"
            >
              Saved Reflex
            </label>
            {reflexes.length === 0 ? (
              <div
                data-testid="schedule-no-reflexes-hint"
                className="flex flex-wrap items-center justify-between gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2 text-xs text-[var(--ds-text-secondary)]"
              >
                <span>No compiled Reflexes saved for this project yet.</span>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    closeSettings();
                    openReflexes();
                  }}
                >
                  Open Reflexes
                </Button>
              </div>
            ) : (
              <select
                id="schedule-reflex-select"
                value={effectiveReflexId}
                data-testid="schedule-reflex-select"
                disabled={busyKey === "create"}
                onChange={(event) => setSelectedReflexId(event.target.value)}
                className="ds-input h-8 px-2 text-xs transition-shadow disabled:opacity-50"
              >
                {reflexes.map((reflex) => (
                  <option
                    key={reflex.id}
                    value={reflex.id}
                    className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                  >
                    {reflex.name} ({reflex.steps.length}{" "}
                    {reflex.steps.length === 1 ? "step" : "steps"})
                  </option>
                ))}
              </select>
            )}
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
          {targetKind === "prompt" ? (
            <button
              type="button"
              data-testid="schedule-allow-web-toggle"
              aria-pressed={allowWebTools}
              disabled={busyKey === "create"}
              onClick={() => setAllowWebTools((prev) => !prev)}
              className={`ds-focus-ring inline-flex items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-[11.5px] font-medium transition-colors ${
                allowWebTools
                  ? "bg-[var(--ds-accent-soft)] text-[var(--ds-accent)]"
                  : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <Globe className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Allow web_fetch / web_search: {allowWebTools ? "ON" : "OFF"}</span>
            </button>
          ) : (
            <span className="inline-flex items-center gap-1.5 text-[11.5px] text-[var(--ds-text-muted)]">
              <Zap className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Executes deterministically at 0 LLM tokens.</span>
            </span>
          )}

          <Button
            variant="primary"
            size="sm"
            type="submit"
            data-testid="schedule-create-submit"
            disabled={
              busyKey === "create" ||
              name.trim().length === 0 ||
              cadenceValue.trim().length === 0 ||
              (targetKind === "prompt"
                ? prompt.trim().length === 0
                : effectiveReflexId.length === 0) ||
              (timezoneMode === "custom" && customTimezoneOffset.trim().length === 0)
            }
          >
            <Plus className="h-3.5 w-3.5" strokeWidth={1.75} />
            <span>Create Schedule</span>
          </Button>
        </div>
      </form>

      <div className="flex flex-col gap-3 border-t border-[var(--ds-border-color)] pt-6">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-baseline gap-2">
            <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              Schedules
            </h4>
            <span className="text-[11px] text-[var(--ds-text-muted)]">{schedules.length}</span>
          </div>
          <Button
            variant="ghost"
            size="sm"
            disabled={schedulesLoading}
            onClick={() => void loadSchedules(activeProjectId)}
          >
            <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.5} />
            <span>Refresh</span>
          </Button>
        </div>

        {schedules.length === 0 ? (
          <p className="py-2 text-xs text-[var(--ds-text-muted)]">No schedules yet.</p>
        ) : (
          <div className="divide-y divide-[var(--ds-border-color)]">
            {schedules.map((schedule) => {
              const runs = scheduleRunsById[schedule.id] ?? [];
              const isExpanded = Boolean(expandedRuns[schedule.id]);
              const linkedReflex =
                schedule.targetKind === "reflex" && schedule.reflexId
                  ? reflexes.find((r) => r.id === schedule.reflexId)
                  : undefined;
              return (
                <article
                  key={schedule.id}
                  data-testid={`schedule-card-${schedule.id}`}
                  className="flex flex-col gap-3 py-3.5 first:pt-1 last:pb-1"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-[200px] flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-[13px] font-semibold text-[var(--ds-text-primary)]">
                          {schedule.name}
                        </span>
                        <Badge variant="default">
                          {schedule.cadenceKind}: {schedule.cadenceValue}
                        </Badge>
                        {schedule.targetKind === "reflex" ? (
                          <Badge
                            variant="muted"
                            data-testid={`schedule-reflex-badge-${schedule.id}`}
                          >
                            <Zap className="h-2.5 w-2.5" strokeWidth={1.75} />
                            <span>0-token Reflex</span>
                          </Badge>
                        ) : (
                          <Badge variant="muted">
                            {schedule.allowWebTools ? "Read-only + Web" : "Read-only"}
                          </Badge>
                        )}
                        <Badge
                          dotColor={
                            schedule.enabled
                              ? "var(--ds-status-green-mid)"
                              : "var(--ds-status-orange)"
                          }
                        >
                          {schedule.enabled ? "Active" : "Paused"}
                        </Badge>
                      </div>
                      {schedule.targetKind === "reflex" ? (
                        <p className="mt-1.5 line-clamp-2 text-xs text-[var(--ds-text-secondary)]">
                          Reflex: {linkedReflex?.name ?? schedule.reflexId ?? "Unlinked Reflex"}
                        </p>
                      ) : (
                        <p className="mt-1.5 line-clamp-2 text-xs text-[var(--ds-text-secondary)]">
                          {schedule.prompt}
                        </p>
                      )}
                      <div className="mt-1.5 flex flex-wrap items-center gap-3 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                        <span>Next: {formatTimestamp(schedule.nextRunAtMs)}</span>
                        <span>Last: {formatTimestamp(schedule.lastRunAtMs)}</span>
                        <span>TZ: {schedule.timezone}</span>
                      </div>
                    </div>

                    <div className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
                      <Button
                        variant="secondary"
                        size="sm"
                        data-testid={`schedule-run-${schedule.id}`}
                        disabled={busyKey === `run:${schedule.id}`}
                        onClick={() => void handleRunNow(schedule.id)}
                      >
                        <Play className="h-3 w-3" strokeWidth={1.75} />
                        <span>Run now</span>
                      </Button>

                      <Button
                        variant="secondary"
                        size="sm"
                        data-testid={`schedule-toggle-${schedule.id}`}
                        disabled={busyKey === `toggle:${schedule.id}`}
                        onClick={() => void handleTogglePause(schedule)}
                      >
                        {schedule.enabled ? (
                          <>
                            <Pause className="h-3 w-3" strokeWidth={1.75} />
                            <span>Pause</span>
                          </>
                        ) : (
                          <>
                            <Play className="h-3 w-3" strokeWidth={1.75} />
                            <span>Resume</span>
                          </>
                        )}
                      </Button>

                      <InlineConfirm
                        warning="Cannot be undone."
                        confirmLabel="Delete"
                        confirmAriaLabel={`Confirm delete ${schedule.name}`}
                        confirmTestId={`confirm-schedule-delete-${schedule.id}`}
                        busy={busyKey === `delete:${schedule.id}`}
                        onConfirm={() => handleDelete(schedule.id)}
                      >
                        {({ arm, disabled }) => (
                          <Button
                            variant="ghost"
                            size="icon"
                            data-testid={`schedule-delete-${schedule.id}`}
                            aria-label={`Delete ${schedule.name}`}
                            disabled={disabled}
                            onClick={arm}
                            className="text-[var(--ds-text-muted)] hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)]"
                          >
                            <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                          </Button>
                        )}
                      </InlineConfirm>
                    </div>
                  </div>

                  {schedule.pauseReason && (
                    <div
                      role="status"
                      className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-warning-bg)] px-3 py-2 text-[11px] text-[var(--ds-warning-text)]"
                    >
                      <AlertTriangle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                      <span>{schedule.pauseReason}</span>
                    </div>
                  )}

                  <div>
                    <button
                      type="button"
                      data-testid={`schedule-history-toggle-${schedule.id}`}
                      onClick={() => void handleToggleHistory(schedule.id)}
                      className="ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
                    >
                      {isExpanded ? (
                        <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.5} />
                      ) : (
                        <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.5} />
                      )}
                      <span>Run History{runs.length > 0 ? ` (${runs.length})` : ""}</span>
                    </button>

                    {isExpanded && (
                      <div className="mt-2 ml-1 flex flex-col gap-2 border-l border-[var(--ds-border-color)] pl-3">
                        {runs.length === 0 ? (
                          <p className="text-[11px] text-[var(--ds-text-muted)]">
                            No runs recorded yet.
                          </p>
                        ) : (
                          runs.map((run) => (
                            <div
                              key={run.id}
                              data-testid={`schedule-run-row-${run.id}`}
                              className="flex flex-col gap-1 py-1"
                            >
                              <div className="flex flex-wrap items-center justify-between gap-2">
                                <Badge dotColor={runStatusDotColor(run.status)}>{run.status}</Badge>
                                <span className="font-mono text-[10px] text-[var(--ds-text-muted)]">
                                  {formatTimestamp(run.startedAtMs)}
                                </span>
                              </div>
                              {run.summary && (
                                <p className="text-[11px] text-[var(--ds-text-secondary)]">
                                  {run.summary}
                                </p>
                              )}
                              {run.error && (
                                <p className="font-mono text-[11px] text-[var(--ds-danger-text)]">
                                  {run.error}
                                </p>
                              )}
                            </div>
                          ))
                        )}
                      </div>
                    )}
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}

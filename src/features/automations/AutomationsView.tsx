import {
  AlertTriangle,
  ArrowRight,
  Clock,
  Folder,
  Globe,
  Plus,
  Search,
  Sparkles,
  Zap,
} from "lucide-react";
import { type FormEvent, useEffect, useMemo, useState } from "react";
import type { ScheduleRecord_Serialize } from "../../bindings/tauri";
import { Button, Input } from "../../components/ui";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon } from "../connectors/ConnectorIcon";
import { AutomationDetailPane } from "./AutomationDetailPane";
import { AUTOMATION_TEMPLATES, MAGIC_PROMPT_EXAMPLES } from "./automationTemplates";
import {
  formatNextRunSummary,
  humanizeCadence,
  isScheduleRunning,
  scheduleNeedsAttention,
} from "./scheduleHumanizer";

type StatusFilter = "all" | "active" | "attention";

export function AutomationsView() {
  const projects = useAppSelector((s) => s.projects);
  const schedules = useAppSelector((s) => s.schedules);
  const selectedAutomationId = useAppSelector((s) => s.selectedAutomationId);
  const seenAutomationRunAtById = useAppSelector((s) => s.seenAutomationRunAtById);
  const desktopPreferences = useAppSelector((s) => s.desktopPreferences);
  const osWatcherStatus = useAppSelector((s) => s.osWatcherStatus);

  const loadSchedules = useAppSelector((s) => s.loadSchedules);
  const loadAutomationCapabilities = useAppSelector((s) => s.loadAutomationCapabilities);
  const loadOsWatcherStatus = useAppSelector((s) => s.loadOsWatcherStatus);
  const selectAutomation = useAppSelector((s) => s.selectAutomation);
  const openCreateAutomationModal = useAppSelector((s) => s.openCreateAutomationModal);
  const pauseSchedule = useAppSelector((s) => s.pauseSchedule);
  const resumeSchedule = useAppSelector((s) => s.resumeSchedule);
  const updateDesktopPreferences = useAppSelector((s) => s.updateDesktopPreferences);

  const [scopeFilter, setScopeFilter] = useState<string>("all");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [heroPrompt, setHeroPrompt] = useState("");
  const [enablingTray, setEnablingTray] = useState(false);

  useEffect(() => {
    void loadSchedules(null);
    void loadAutomationCapabilities(null);
  }, [loadAutomationCapabilities, loadSchedules]);

  const osEventScheduleCount = useMemo(
    () => schedules.filter((s) => s.enabled && s.triggerKind === "os-event").length,
    [schedules],
  );

  useEffect(() => {
    if (osEventScheduleCount > 0) {
      void loadOsWatcherStatus();
    }
  }, [loadOsWatcherStatus, osEventScheduleCount]);

  const activeCount = useMemo(() => schedules.filter((s) => s.enabled).length, [schedules]);
  const attentionCount = useMemo(
    () => schedules.filter((s) => scheduleNeedsAttention(s)).length,
    [schedules],
  );

  const projectIdsWithSchedules = useMemo(() => {
    const ids = new Set<string>();
    for (const s of schedules) {
      ids.add(s.projectId);
    }
    return ids;
  }, [schedules]);

  const filteredSchedules = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return schedules.filter((s) => {
      if (scopeFilter !== "all" && s.projectId !== scopeFilter) {
        return false;
      }
      if (statusFilter === "active" && !s.enabled) {
        return false;
      }
      if (statusFilter === "attention" && !scheduleNeedsAttention(s)) {
        return false;
      }
      if (q.length > 0) {
        const hay =
          `${s.name} ${s.prompt} ${humanizeCadence(s.cadenceKind, s.cadenceValue, s.timezone)}`.toLowerCase();
        if (!hay.includes(q)) {
          return false;
        }
      }
      return true;
    });
  }, [schedules, scopeFilter, statusFilter, searchQuery]);

  const selectedSchedule: ScheduleRecord_Serialize | null = useMemo(() => {
    if (filteredSchedules.length === 0) return null;
    if (selectedAutomationId) {
      const found = filteredSchedules.find((s) => s.id === selectedAutomationId);
      if (found) return found;
    }
    return filteredSchedules[0] ?? null;
  }, [filteredSchedules, selectedAutomationId]);

  const handleHeroSubmit = (event: FormEvent) => {
    event.preventDefault();
    const trimmed = heroPrompt.trim();
    if (!trimmed) return;
    openCreateAutomationModal({ initialPrompt: trimmed });
    setHeroPrompt("");
  };

  const handleEnableTray = async () => {
    if (!desktopPreferences) return;
    setEnablingTray(true);
    try {
      await updateDesktopPreferences({
        ...desktopPreferences,
        trayEnabled: true,
      });
    } finally {
      setEnablingTray(false);
    }
  };

  const showTrayNotice = desktopPreferences !== null && desktopPreferences.trayEnabled === false;

  return (
    <main
      data-testid="automations-hub"
      className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[var(--ds-bg-canvas)]"
    >
      {/* Top Bar */}
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 px-6 py-3.5">
        <div className="flex items-center gap-3">
          <div className="flex items-center gap-2">
            <Clock className="h-4 w-4 text-[var(--ds-text-secondary)]" strokeWidth={1.7} />
            <h1 className="text-[15px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              Automations
            </h1>
          </div>
          {schedules.length > 0 && (
            <div className="flex items-center gap-1.5">
              <span className="rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-secondary)]">
                {activeCount} active
              </span>
              {osWatcherStatus && osWatcherStatus.activeWatcherCount > 0 && (
                <span
                  data-testid="automations-os-watchers-pill"
                  className="rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[11px] font-medium text-[var(--ds-status-green-mid)]"
                >
                  {osWatcherStatus.activeWatcherCount} OS watcher
                  {osWatcherStatus.activeWatcherCount === 1 ? "" : "s"} · 0 tok
                </span>
              )}
              {attentionCount > 0 && (
                <button
                  type="button"
                  onClick={() =>
                    setStatusFilter((prev) => (prev === "attention" ? "all" : "attention"))
                  }
                  className="inline-flex cursor-pointer items-center gap-1 rounded-full bg-[var(--ds-warning-bg)] px-2 py-0.5 text-[11px] font-medium text-[var(--ds-warning-text)] transition-opacity hover:opacity-85"
                >
                  <AlertTriangle className="h-3 w-3" strokeWidth={1.7} />
                  <span>{attentionCount} needs attention</span>
                </button>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center gap-2">
          <Button
            variant="primary"
            size="sm"
            data-testid="automations-new-btn"
            onClick={() => openCreateAutomationModal()}
          >
            <Plus className="h-3.5 w-3.5" strokeWidth={1.8} />
            <span>New Automation</span>
          </Button>
        </div>
      </div>

      {/* Non-intrusive tray warning when user turned background tray OFF */}
      {showTrayNotice && (
        <div
          data-testid="automations-tray-warning"
          className="flex shrink-0 flex-wrap items-center justify-between gap-2 bg-[var(--ds-warning-bg)] px-6 py-2 text-[12px] text-[var(--ds-warning-text)]"
        >
          <span>
            Background tray is off — automations will pause when you close the Seri window.
          </span>
          <Button
            variant="secondary"
            size="sm"
            data-testid="automations-enable-tray-btn"
            disabled={enablingTray}
            onClick={() => void handleEnableTray()}
          >
            Keep running in background
          </Button>
        </div>
      )}

      {/* Empty State Hero */}
      {schedules.length === 0 ? (
        <div
          data-testid="automations-empty-hero"
          className="flex min-h-0 flex-1 flex-col items-center overflow-y-auto px-6 py-12"
        >
          <div className="flex w-full max-w-[680px] flex-col items-center text-center">
            <div className="flex h-11 w-11 items-center justify-center rounded-[12px] bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]">
              <Sparkles className="h-5 w-5" strokeWidth={1.6} />
            </div>
            <h2 className="mt-4 text-[22px] font-semibold tracking-[-0.025em] text-[var(--ds-text-primary)]">
              What should Seri handle automatically?
            </h2>
            <p className="mt-1.5 max-w-[460px] text-[13px] leading-relaxed text-[var(--ds-text-secondary)]">
              Describe a routine in plain language — daily news briefs, issue checks, or alerts sent
              straight to Telegram, Slack, or WhatsApp.
            </p>

            <form
              onSubmit={handleHeroSubmit}
              className="mt-6 flex w-full items-center gap-2 rounded-[14px] bg-[var(--ds-bg-elevated)] p-2 shadow-[var(--ds-shadow-border-small)]"
            >
              <input
                type="text"
                value={heroPrompt}
                data-testid="automations-hero-input"
                placeholder="Every weekday at 9am check my GitHub PRs and send a summary to Telegram…"
                onChange={(e) => setHeroPrompt(e.target.value)}
                className="min-w-0 flex-1 bg-transparent px-3 py-2 text-[13.5px] text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
              />
              <Button
                type="submit"
                variant="primary"
                size="md"
                data-testid="automations-hero-submit"
                disabled={heroPrompt.trim().length === 0}
              >
                <span>Draft</span>
                <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.8} />
              </Button>
            </form>

            <div className="mt-3 flex flex-wrap justify-center gap-1.5">
              {MAGIC_PROMPT_EXAMPLES.slice(0, 3).map((example) => (
                <button
                  key={example}
                  type="button"
                  onClick={() => openCreateAutomationModal({ initialPrompt: example })}
                  className="ds-focus-ring max-w-[320px] truncate rounded-full bg-[var(--ds-bg-recessed)] px-3 py-1 text-[11px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  {example}
                </button>
              ))}
            </div>
          </div>

          <div className="mt-10 w-full max-w-[780px]">
            <div className="mb-3 flex items-center justify-between">
              <span className="text-[11.5px] font-semibold tracking-wide text-[var(--ds-text-muted)] uppercase">
                Start from a template
              </span>
              <button
                type="button"
                onClick={() => openCreateAutomationModal()}
                className="text-[12px] text-[var(--ds-accent)] hover:underline"
              >
                Browse all →
              </button>
            </div>
            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-3">
              {AUTOMATION_TEMPLATES.slice(0, 6).map((tpl) => (
                <button
                  key={tpl.id}
                  type="button"
                  data-testid={`hero-template-${tpl.id}`}
                  onClick={() => openCreateAutomationModal({ initialPrompt: tpl.prompt })}
                  className="ds-focus-ring group flex flex-col items-start rounded-[12px] bg-[var(--ds-bg-elevated)] p-3.5 text-left transition-colors hover:bg-[var(--ds-bg-hover)]"
                >
                  <div className="flex w-full items-center justify-between gap-2">
                    <span className="inline-flex h-7 w-7 items-center justify-center rounded-[8px] bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)]">
                      {tpl.iconKey === "web" ? (
                        <Globe className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={1.7} />
                      ) : tpl.iconKey === "workspace" ? (
                        <Folder
                          className="h-3.5 w-3.5 text-[var(--ds-text-secondary)]"
                          strokeWidth={1.7}
                        />
                      ) : (
                        <ConnectorIcon
                          iconKey={tpl.iconKey}
                          variant="brand"
                          className="h-3.5 w-3.5"
                        />
                      )}
                    </span>
                    <span className="text-[10.5px] text-[var(--ds-text-muted)]">
                      {humanizeCadence(tpl.cadenceKind, tpl.cadenceValue)}
                    </span>
                  </div>
                  <div className="mt-2.5 text-[13px] font-medium text-[var(--ds-text-primary)]">
                    {tpl.title}
                  </div>
                  <p className="mt-1 line-clamp-2 text-[11.5px] leading-relaxed text-[var(--ds-text-secondary)]">
                    {tpl.tagline}
                  </p>
                </button>
              ))}
            </div>
          </div>
        </div>
      ) : (
        /* Master-Detail Workspace */
        <div className="flex min-h-0 flex-1 overflow-hidden">
          {/* Left Master List */}
          <aside className="flex w-[320px] shrink-0 flex-col bg-[var(--ds-bg-surface)]">
            <div className="flex flex-col gap-2 p-3">
              {schedules.length > 3 && (
                <div className="relative">
                  <Search
                    className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[var(--ds-text-muted)]"
                    strokeWidth={1.6}
                  />
                  <Input
                    value={searchQuery}
                    data-testid="automations-search-input"
                    placeholder="Filter automations…"
                    onChange={(e) => setSearchQuery(e.target.value)}
                    className="h-7 pl-8 text-[12px]"
                  />
                </div>
              )}

              <div className="flex items-center gap-1">
                {(
                  [
                    ["all", "All"],
                    ["active", "Active"],
                    ["attention", "Attention"],
                  ] as const
                ).map(([key, label]) => (
                  <button
                    key={key}
                    type="button"
                    data-testid={`automations-filter-${key}`}
                    onClick={() => setStatusFilter(key)}
                    className={`ds-focus-ring rounded-[6px] px-2 py-1 text-[11px] font-medium transition-colors ${
                      statusFilter === key
                        ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                        : "text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    }`}
                  >
                    {label}
                  </button>
                ))}
              </div>

              {projectIdsWithSchedules.size > 1 && (
                <div className="flex flex-wrap items-center gap-1">
                  <button
                    type="button"
                    onClick={() => setScopeFilter("all")}
                    className={`rounded-full px-2 py-0.5 text-[10.5px] transition-colors ${
                      scopeFilter === "all"
                        ? "bg-[var(--ds-bg-inverted)] font-medium text-[var(--ds-text-inverted)]"
                        : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                    }`}
                  >
                    All scopes
                  </button>
                  {projects
                    .filter((p) => projectIdsWithSchedules.has(p.id))
                    .map((p) => (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() => setScopeFilter(p.id)}
                        className={`rounded-full px-2 py-0.5 text-[10.5px] transition-colors ${
                          scopeFilter === p.id
                            ? "bg-[var(--ds-bg-inverted)] font-medium text-[var(--ds-text-inverted)]"
                            : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                        }`}
                      >
                        {p.id === GENERAL_PROJECT_ID ? "General" : p.name}
                      </button>
                    ))}
                </div>
              )}
            </div>

            <div className="flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto p-2">
              {filteredSchedules.length === 0 ? (
                <p className="px-3 py-6 text-center text-[12px] text-[var(--ds-text-muted)]">
                  No automations match your filter.
                </p>
              ) : (
                filteredSchedules.map((item) => {
                  const isSelected = selectedSchedule?.id === item.id;
                  const isRunning = isScheduleRunning(item);
                  const needsAttn = scheduleNeedsAttention(item);
                  const hasUnread =
                    item.lastRunAtMs !== null &&
                    (seenAutomationRunAtById[item.id] ?? 0) < item.lastRunAtMs;
                  const connectorIds = Array.from(
                    new Set([
                      ...item.capabilityGrants
                        .filter((g) => g.kind === "connector-account")
                        .map((g) => g.connectorId),
                      ...item.deliveryTargets
                        .filter((t) => t.kind === "connector-channel")
                        .map((t) => t.connectorId),
                    ]),
                  );

                  return (
                    <div
                      key={item.id}
                      data-testid={`automation-list-item-${item.id}`}
                      className={`group flex items-start justify-between gap-2 rounded-[10px] p-2.5 transition-colors ${
                        isSelected ? "bg-[var(--ds-bg-hover)]" : "hover:bg-[var(--ds-bg-elevated)]"
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => selectAutomation(item.id)}
                        className="ds-focus-ring flex min-w-0 flex-1 flex-col items-start rounded-[6px] text-left"
                      >
                        <div className="flex w-full items-center gap-1.5">
                          <span
                            className={`h-2 w-2 shrink-0 rounded-full ${
                              isRunning ? "animate-pulse" : ""
                            }`}
                            style={{
                              backgroundColor: isRunning
                                ? "var(--ds-status-blue)"
                                : needsAttn
                                  ? "var(--ds-status-orange)"
                                  : item.enabled
                                    ? "var(--ds-status-green-mid)"
                                    : "var(--ds-text-muted)",
                            }}
                          />
                          <span className="truncate text-[13px] font-medium text-[var(--ds-text-primary)]">
                            {item.name}
                          </span>
                          {hasUnread && !isSelected && (
                            <span
                              title="Unread run"
                              aria-hidden="true"
                              className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-accent)]"
                            />
                          )}
                        </div>

                        <div className="mt-1 truncate pl-3.5 text-[11.5px] text-[var(--ds-text-secondary)]">
                          {humanizeCadence(item.cadenceKind, item.cadenceValue, item.timezone)}
                        </div>

                        <div className="mt-1.5 flex flex-wrap items-center gap-1.5 pl-3.5 text-[10.5px] text-[var(--ds-text-muted)]">
                          <span>{formatNextRunSummary(item)}</span>
                          {item.allowWebTools && (
                            <Globe className="h-3 w-3 text-[var(--ds-accent)]" strokeWidth={1.6} />
                          )}
                          {item.triggerKind === "os-event" && (
                            <span
                              data-testid={`automation-os-badge-${item.id}`}
                              className="rounded bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 text-[9.5px] font-medium text-[var(--ds-status-green-mid)]"
                            >
                              OS · 0 tok
                            </span>
                          )}
                          {item.targetKind === "reflex" && (
                            <Zap
                              className="h-3 w-3 text-[var(--ds-status-green-mid)]"
                              strokeWidth={1.7}
                            />
                          )}
                          {connectorIds.slice(0, 3).map((cid) => (
                            <ConnectorIcon
                              key={cid}
                              iconKey={cid}
                              variant="brand"
                              className="h-3 w-3 shrink-0"
                            />
                          ))}
                        </div>
                      </button>

                      <button
                        type="button"
                        role="switch"
                        aria-checked={item.enabled}
                        aria-label={item.enabled ? `Pause ${item.name}` : `Enable ${item.name}`}
                        data-testid={`automation-switch-${item.id}`}
                        onClick={() => {
                          if (item.enabled) {
                            void pauseSchedule(item.id, "Paused by user");
                          } else {
                            void resumeSchedule(item.id);
                          }
                        }}
                        className={`ds-focus-ring mt-0.5 relative inline-flex h-5 w-8 shrink-0 cursor-pointer items-center rounded-full transition-colors ${
                          item.enabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-recessed)]"
                        }`}
                      >
                        <span
                          className={`inline-block h-3.5 w-3.5 rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                            item.enabled ? "translate-x-4" : "translate-x-0.5"
                          }`}
                        />
                      </button>
                    </div>
                  );
                })
              )}
            </div>
          </aside>

          {/* Right Detail Pane */}
          {selectedSchedule ? (
            <AutomationDetailPane schedule={selectedSchedule} />
          ) : (
            <div className="flex flex-1 items-center justify-center p-8 text-[13px] text-[var(--ds-text-muted)]">
              Select an automation to inspect its reports and settings.
            </div>
          )}
        </div>
      )}
    </main>
  );
}

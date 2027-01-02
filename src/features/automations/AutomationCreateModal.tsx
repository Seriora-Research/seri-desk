import {
  AlertCircle,
  ArrowRight,
  Bell,
  BellOff,
  Check,
  ChevronDown,
  ChevronRight,
  Clock,
  ExternalLink,
  Folder,
  Globe,
  Loader2,
  Pencil,
  Plug,
  Search,
  Shield,
  SlidersHorizontal,
  Sparkles,
  X,
  Zap,
} from "lucide-react";
import { type FormEvent, useEffect, useMemo, useState } from "react";
import type {
  AutomationCapabilityGrant_Deserialize,
  AutomationDeliveryTarget_Deserialize,
  AutomationDraft_Serialize,
  OsEventTriggerConfig_Deserialize,
  OsTriggerKind,
  PortTriggerCondition,
  ProcessTriggerCondition,
  ResourceMetricKind,
  ScheduleCadenceKind,
  ScheduleMisfirePolicy,
  ScheduleTargetKind,
  ScheduleTriggerKind,
} from "../../bindings/tauri";
import { Badge, Button, Input, Modal } from "../../components/ui";
import { formatError, GENERAL_PROJECT_ID } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon } from "../connectors/ConnectorIcon";
import {
  AUTOMATION_TEMPLATES,
  type AutomationTemplate,
  MAGIC_PROMPT_EXAMPLES,
} from "./automationTemplates";
import {
  buildCadenceFromPreset,
  defaultOnceIso,
  humanizeCadence,
  parseScheduleToVisual,
  type VisualSchedulePreset,
} from "./scheduleHumanizer";

type ModalTab = "describe" | "templates" | "custom";

const PRESET_OPTIONS: readonly { id: VisualSchedulePreset; label: string }[] = [
  { id: "daily", label: "Every day" },
  { id: "weekdays", label: "Weekdays" },
  { id: "weekly", label: "Weekly" },
  { id: "every-hour", label: "Every hour" },
  { id: "every-30m", label: "Every 30m" },
  { id: "every-6h", label: "Every 6h" },
  { id: "once", label: "Once" },
];

const WEEKDAY_OPTIONS: readonly { value: number; label: string }[] = [
  { value: 1, label: "Mon" },
  { value: 2, label: "Tue" },
  { value: 3, label: "Wed" },
  { value: 4, label: "Thu" },
  { value: 5, label: "Fri" },
  { value: 6, label: "Sat" },
  { value: 0, label: "Sun" },
];

export function AutomationCreateModal() {
  const open = useAppSelector((s) => s.automationsCreateModalOpen);
  const initialPrompt = useAppSelector((s) => s.automationsCreateModalInitialPrompt);
  const editingId = useAppSelector((s) => s.automationsEditingId);
  const schedules = useAppSelector((s) => s.schedules);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const capabilities = useAppSelector((s) => s.automationCapabilities);
  const reflexes = useAppSelector((s) => s.reflexes);

  const closeCreateAutomationModal = useAppSelector((s) => s.closeCreateAutomationModal);
  const loadAutomationCapabilities = useAppSelector((s) => s.loadAutomationCapabilities);
  const draftAutomationFromPrompt = useAppSelector((s) => s.draftAutomationFromPrompt);
  const createSchedule = useAppSelector((s) => s.createSchedule);
  const updateSchedule = useAppSelector((s) => s.updateSchedule);
  const openAutomationsHub = useAppSelector((s) => s.openAutomationsHub);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);

  const editingSchedule = useMemo(
    () => (editingId ? (schedules.find((s) => s.id === editingId) ?? null) : null),
    [editingId, schedules],
  );

  const [tab, setTab] = useState<ModalTab>(editingSchedule ? "custom" : "describe");
  const [magicInput, setMagicInput] = useState("");
  const [draft, setDraft] = useState<AutomationDraft_Serialize | null>(null);
  const [drafting, setDrafting] = useState(false);

  // Custom / Edit state
  const [projectId, setProjectId] = useState<string>(activeProjectId || GENERAL_PROJECT_ID);
  const [name, setName] = useState("");
  const [prompt, setPrompt] = useState("");
  const [targetKind, setTargetKind] = useState<ScheduleTargetKind>("prompt");
  const [reflexId, setReflexId] = useState<string>("");
  const [reflexParams, setReflexParams] = useState<Record<string, string>>({});
  const [preset, setPreset] = useState<VisualSchedulePreset>("weekdays");
  const [timeHHMM, setTimeHHMM] = useState("09:00");
  const [weekday, setWeekday] = useState(1);
  const [onceIso, setOnceIso] = useState(defaultOnceIso());
  const [cadenceKind, setCadenceKind] = useState<ScheduleCadenceKind>("cron");
  const [cadenceValue, setCadenceValue] = useState("0 9 * * 1-5");
  const [triggerKind, setTriggerKind] = useState<ScheduleTriggerKind>("cron");
  const [osWatcherKind, setOsWatcherKind] = useState<OsTriggerKind>("fs-watch");
  const [osWatchPath, setOsWatchPath] = useState("");
  const [osWatchExtensions, setOsWatchExtensions] = useState("");
  const [osWatchRecursive, setOsWatchRecursive] = useState(false);
  const [osProcessName, setOsProcessName] = useState("");
  const [osProcessCondition, setOsProcessCondition] = useState<ProcessTriggerCondition>("exited");
  const [osPortNumber, setOsPortNumber] = useState("3000");
  const [osPortCondition, setOsPortCondition] = useState<PortTriggerCondition>("closed");
  const [osResourceMetric, setOsResourceMetric] = useState<ResourceMetricKind>("memory");
  const [osResourceThreshold, setOsResourceThreshold] = useState("85");
  const [osCooldownSecs, setOsCooldownSecs] = useState("60");
  const [osMaxFiresPerHour, setOsMaxFiresPerHour] = useState("10");
  const [timezone, setTimezone] = useState("local");
  const [customTimezone, setCustomTimezone] = useState("");
  const [allowWebTools, setAllowWebTools] = useState(false);
  const [proposeWritesForApproval, setProposeWritesForApproval] = useState(false);
  const [notifyOnlyOnActionable, setNotifyOnlyOnActionable] = useState(false);
  const [misfirePolicy, setMisfirePolicy] = useState<ScheduleMisfirePolicy>("catch-up-once");
  const [maxDurationSeconds, setMaxDurationSeconds] = useState(300);

  const [selectedConnectorAccountIds, setSelectedConnectorAccountIds] = useState<string[]>([]);
  const [selectedMcpServers, setSelectedMcpServers] = useState<string[]>([]);
  const [deliverToInbox, setDeliverToInbox] = useState(true);
  const [inboxDesktopNotify, setInboxDesktopNotify] = useState(true);
  const [selectedDeliveryAccountIds, setSelectedDeliveryAccountIds] = useState<string[]>([]);

  const [integrationSearch, setIntegrationSearch] = useState("");
  const [visibleUnconnectedLimit, setVisibleUnconnectedLimit] = useState(8);
  const [mcpSectionOpen, setMcpSectionOpen] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Hydrate when modal opens or switches between create/edit
  useEffect(() => {
    if (!open) return;
    setError(null);
    setDraft(null);
    setIntegrationSearch("");
    setVisibleUnconnectedLimit(8);

    if (editingSchedule) {
      setTab("custom");
      setProjectId(editingSchedule.projectId);
      setName(editingSchedule.name);
      setPrompt(editingSchedule.prompt);
      setTargetKind(editingSchedule.targetKind);
      setReflexId(editingSchedule.reflexId ?? "");
      setReflexParams(
        Object.fromEntries(
          Object.entries(editingSchedule.reflexParams ?? {}).filter(
            (entry): entry is [string, string] => typeof entry[1] === "string",
          ),
        ),
      );
      const visual = parseScheduleToVisual(
        editingSchedule.cadenceKind,
        editingSchedule.cadenceValue,
      );
      setPreset(visual.preset);
      setTimeHHMM(visual.timeHHMM);
      setWeekday(visual.weekday);
      setOnceIso(visual.onceIso);
      setCadenceKind(editingSchedule.cadenceKind);
      setCadenceValue(editingSchedule.cadenceValue);
      setTriggerKind(editingSchedule.triggerKind ?? "cron");
      if (editingSchedule.triggerKind === "os-event" && editingSchedule.triggerConfigJson) {
        try {
          const parsed = JSON.parse(
            editingSchedule.triggerConfigJson,
          ) as OsEventTriggerConfig_Deserialize;
          setOsWatcherKind(parsed.kind);
          setOsCooldownSecs(String(parsed.cooldownSecs ?? 60));
          setOsMaxFiresPerHour(String(parsed.maxFiresPerHour ?? 10));
          if (parsed.kind === "fs-watch") {
            setOsWatchPath(parsed.path);
            setOsWatchRecursive(Boolean(parsed.recursive));
            setOsWatchExtensions((parsed.extensions ?? []).join(", "));
          } else if (parsed.kind === "process-watch") {
            setOsProcessName(parsed.processName);
            setOsProcessCondition(parsed.triggerOn);
          } else if (parsed.kind === "port-watch") {
            setOsPortNumber(String(parsed.port));
            setOsPortCondition(parsed.triggerOn);
          } else if (parsed.kind === "resource-watch") {
            setOsResourceMetric(parsed.metric);
            setOsResourceThreshold(String(parsed.thresholdPct));
          }
        } catch {
          // keep default OS watcher form fields
        }
      }
      if (editingSchedule.timezone === "local" || editingSchedule.timezone === "UTC") {
        setTimezone(editingSchedule.timezone);
        setCustomTimezone("");
      } else {
        setTimezone("custom");
        setCustomTimezone(editingSchedule.timezone);
      }
      setAllowWebTools(editingSchedule.allowWebTools);
      setProposeWritesForApproval(editingSchedule.capabilityGrants.some((g) => !g.readOnly));
      setNotifyOnlyOnActionable(editingSchedule.notifyOnlyOnActionable);
      setMisfirePolicy(editingSchedule.misfirePolicy);
      setMaxDurationSeconds(editingSchedule.maxDurationSeconds);
      setSelectedConnectorAccountIds(
        editingSchedule.capabilityGrants
          .filter((g) => g.kind === "connector-account")
          .map((g) => g.accountId),
      );
      const mcpNames = editingSchedule.capabilityGrants
        .filter((g) => g.kind === "mcp-server")
        .map((g) => g.serverName);
      setSelectedMcpServers(mcpNames);
      setMcpSectionOpen(mcpNames.length > 0);
      const inboxTarget = editingSchedule.deliveryTargets.find((t) => t.kind === "seri-inbox");
      setDeliverToInbox(editingSchedule.deliveryTargets.length === 0 || Boolean(inboxTarget));
      setInboxDesktopNotify(inboxTarget?.desktopNotification ?? true);
      setSelectedDeliveryAccountIds(
        editingSchedule.deliveryTargets
          .filter((t) => t.kind === "connector-channel")
          .map((t) => t.accountId),
      );
      setAdvancedOpen(visual.preset === "custom" || editingSchedule.targetKind === "reflex");
      return;
    }

    setProjectId(activeProjectId || GENERAL_PROJECT_ID);
    setName("");
    setPrompt("");
    setTargetKind("prompt");
    setReflexId(reflexes[0]?.id ?? "");
    setReflexParams({});
    setPreset("weekdays");
    setTimeHHMM("09:00");
    setWeekday(1);
    setOnceIso(defaultOnceIso());
    setCadenceKind("cron");
    setCadenceValue("0 9 * * 1-5");
    setTimezone("local");
    setCustomTimezone("");
    setAllowWebTools(false);
    setProposeWritesForApproval(false);
    setNotifyOnlyOnActionable(false);
    setMisfirePolicy("catch-up-once");
    setMaxDurationSeconds(300);
    setSelectedConnectorAccountIds([]);
    setSelectedMcpServers([]);
    setDeliverToInbox(true);
    setInboxDesktopNotify(true);
    setSelectedDeliveryAccountIds([]);
    setMcpSectionOpen(false);
    setAdvancedOpen(false);
    setTab("describe");
    setMagicInput(initialPrompt);
  }, [activeProjectId, editingSchedule, initialPrompt, open, reflexes]);

  // Auto-draft when opened with an initial prompt from Empty Hero or Chat menu
  useEffect(() => {
    if (!open || editingSchedule || !initialPrompt.trim()) {
      return;
    }
    let cancelled = false;
    setDrafting(true);
    void draftAutomationFromPrompt(initialPrompt.trim(), activeProjectId)
      .then((res) => {
        if (!cancelled) {
          setDraft(res);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setError(formatError(err));
        }
      })
      .finally(() => {
        if (!cancelled) {
          setDrafting(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [activeProjectId, draftAutomationFromPrompt, editingSchedule, initialPrompt, open]);

  useEffect(() => {
    if (open) {
      void loadAutomationCapabilities(projectId);
    }
  }, [loadAutomationCapabilities, open, projectId]);

  const readIntegrations = useMemo(
    () => (capabilities?.integrations ?? []).filter((i) => i.supportsReadTools),
    [capabilities],
  );
  const deliveryIntegrations = useMemo(
    () => (capabilities?.integrations ?? []).filter((i) => i.supportsDelivery),
    [capabilities],
  );
  const filteredReadIntegrations = useMemo(() => {
    const q = integrationSearch.trim().toLowerCase();
    if (!q) return readIntegrations;
    return readIntegrations.filter(
      (i) =>
        i.displayName.toLowerCase().includes(q) ||
        i.connectorId.toLowerCase().includes(q) ||
        i.summary.toLowerCase().includes(q),
    );
  }, [integrationSearch, readIntegrations]);

  const allAccountsById = useMemo(() => {
    const map = new Map<
      string,
      { connectorId: string; displayName: string; label: string; pairedOwnerChatId: string | null }
    >();
    for (const cap of capabilities?.integrations ?? []) {
      for (const acc of cap.accounts) {
        map.set(acc.accountId, {
          connectorId: cap.connectorId,
          displayName: cap.displayName,
          label: acc.label,
          pairedOwnerChatId: acc.pairedOwnerChatId,
        });
      }
    }
    return map;
  }, [capabilities]);

  const applyPresetChange = (
    nextPreset: VisualSchedulePreset,
    nextTime = timeHHMM,
    nextWeekday = weekday,
    nextOnce = onceIso,
  ) => {
    setPreset(nextPreset);
    setTimeHHMM(nextTime);
    setWeekday(nextWeekday);
    setOnceIso(nextOnce);
    if (nextPreset !== "custom") {
      const built = buildCadenceFromPreset(nextPreset, nextTime, nextWeekday, nextOnce);
      setCadenceKind(built.cadenceKind);
      setCadenceValue(built.cadenceValue);
    }
  };

  const applyDraftToCustomForm = (source: AutomationDraft_Serialize) => {
    setProjectId(source.projectId || activeProjectId || GENERAL_PROJECT_ID);
    setName(source.name);
    setPrompt(source.prompt);
    setTargetKind("prompt");
    const visual = parseScheduleToVisual(source.cadenceKind, source.cadenceValue);
    setPreset(visual.preset);
    setTimeHHMM(visual.timeHHMM);
    setWeekday(visual.weekday);
    setOnceIso(visual.onceIso);
    setCadenceKind(source.cadenceKind);
    setCadenceValue(source.cadenceValue);
    setTimezone(source.timezone === "UTC" ? "UTC" : "local");
    setAllowWebTools(source.allowWebTools);
    setNotifyOnlyOnActionable(source.notifyOnlyOnActionable);
    setSelectedConnectorAccountIds(
      source.capabilityGrants.filter((g) => g.kind === "connector-account").map((g) => g.accountId),
    );
    setSelectedMcpServers(
      source.capabilityGrants.filter((g) => g.kind === "mcp-server").map((g) => g.serverName),
    );
    setDeliverToInbox(
      source.deliveryTargets.length === 0 ||
        source.deliveryTargets.some((t) => t.kind === "seri-inbox"),
    );
    setSelectedDeliveryAccountIds(
      source.deliveryTargets.filter((t) => t.kind === "connector-channel").map((t) => t.accountId),
    );
    setTab("custom");
  };

  const applyTemplate = (tpl: AutomationTemplate) => {
    setName(tpl.title);
    setPrompt(tpl.prompt);
    setTargetKind("prompt");
    const visual = parseScheduleToVisual(tpl.cadenceKind, tpl.cadenceValue);
    setPreset(visual.preset);
    setTimeHHMM(visual.timeHHMM);
    setWeekday(visual.weekday);
    setCadenceKind(tpl.cadenceKind);
    setCadenceValue(tpl.cadenceValue);
    setAllowWebTools(tpl.allowWebTools);
    setNotifyOnlyOnActionable(tpl.notifyOnlyOnActionable);

    // Auto-select connected accounts for suggested integrations
    const readIds: string[] = [];
    for (const cid of tpl.suggestedReadConnectors) {
      const cap = capabilities?.integrations.find((i) => i.connectorId === cid);
      const activeAcc = cap?.accounts.find((a) => a.enabled);
      if (activeAcc) readIds.push(activeAcc.accountId);
    }
    setSelectedConnectorAccountIds(readIds);

    const deliveryIds: string[] = [];
    for (const cid of tpl.suggestedDeliveryConnectors) {
      const cap = capabilities?.integrations.find((i) => i.connectorId === cid);
      const activeAcc = cap?.accounts.find((a) => a.enabled && a.pairedOwnerChatId);
      if (activeAcc) {
        deliveryIds.push(activeAcc.accountId);
        break;
      }
    }
    setSelectedDeliveryAccountIds(deliveryIds);
    setDeliverToInbox(true);
    setTab("custom");
  };

  const handleGenerateDraft = async (event?: FormEvent) => {
    event?.preventDefault();
    const trimmed = magicInput.trim();
    if (!trimmed) return;
    setDrafting(true);
    setError(null);
    try {
      const result = await draftAutomationFromPrompt(trimmed, projectId);
      setDraft(result);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setDrafting(false);
    }
  };

  const handleSaveDraftDirect = async () => {
    if (!draft) return;
    setSaving(true);
    setError(null);
    try {
      const resolvedName = draft.name.trim() || "Untitled Automation";
      const created = await createSchedule({
        projectId: draft.projectId || projectId,
        name: resolvedName,
        prompt: draft.prompt,
        targetKind: "prompt",
        cadenceKind: draft.cadenceKind,
        cadenceValue: draft.cadenceValue,
        timezone: draft.timezone || "local",
        allowWebTools: draft.allowWebTools,
        capabilityGrants: draft.capabilityGrants,
        deliveryTargets: draft.deliveryTargets,
        notifyOnlyOnActionable: draft.notifyOnlyOnActionable,
      });
      closeCreateAutomationModal();
      openAutomationsHub(created.id);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const handleSubmitCustom = async (event: FormEvent) => {
    event.preventDefault();
    const trimmedName = name.trim();
    const trimmedPrompt = prompt.trim();
    const resolvedTz = timezone === "custom" ? customTimezone.trim() || "local" : timezone;
    if (!trimmedName) {
      setError("Give this automation a short name.");
      return;
    }
    if (targetKind === "prompt" && !trimmedPrompt) {
      setError("Describe what Seri should do when this automation runs.");
      return;
    }
    if (targetKind === "reflex" && !reflexId) {
      setError("Select a compiled Reflex to run.");
      return;
    }

    const capabilityGrants: AutomationCapabilityGrant_Deserialize[] = [
      ...selectedConnectorAccountIds
        .map((accountId) => {
          const info = allAccountsById.get(accountId);
          return info
            ? {
                kind: "connector-account" as const,
                accountId,
                connectorId: info.connectorId,
                readOnly: !proposeWritesForApproval,
              }
            : null;
        })
        .filter((x): x is NonNullable<typeof x> => x !== null),
      ...selectedMcpServers.map((serverName) => ({
        kind: "mcp-server" as const,
        serverName,
        readOnly: !proposeWritesForApproval,
      })),
    ];

    const deliveryTargets: AutomationDeliveryTarget_Deserialize[] = [];
    if (deliverToInbox) {
      deliveryTargets.push({ kind: "seri-inbox", desktopNotification: inboxDesktopNotify });
    }
    for (const accountId of selectedDeliveryAccountIds) {
      const info = allAccountsById.get(accountId);
      if (info) {
        deliveryTargets.push({
          kind: "connector-channel",
          accountId,
          connectorId: info.connectorId,
          targetChatId: info.pairedOwnerChatId,
          targetLabel: `${info.displayName} (${info.label})`,
        });
      }
    }

    setSaving(true);
    setError(null);
    let resolvedTriggerConfigJson: string | null = null;
    if (triggerKind === "os-event") {
      const cooldownSecs = Math.max(0, Number.parseInt(osCooldownSecs, 10) || 60);
      const maxFiresPerHour = Math.min(
        60,
        Math.max(1, Number.parseInt(osMaxFiresPerHour, 10) || 10),
      );
      let cfg: OsEventTriggerConfig_Deserialize;
      if (osWatcherKind === "fs-watch") {
        const cleanPath = osWatchPath.trim();
        if (!cleanPath) {
          setSaving(false);
          setError("Enter a folder path to watch.");
          return;
        }
        const extensions = osWatchExtensions
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean);
        cfg = {
          kind: "fs-watch",
          path: cleanPath,
          recursive: osWatchRecursive,
          extensions,
          stabilityMs: 1500,
          cooldownSecs,
          maxFiresPerHour,
        };
      } else if (osWatcherKind === "process-watch") {
        const cleanProc = osProcessName.trim();
        if (!cleanProc) {
          setSaving(false);
          setError("Enter a process name to watch.");
          return;
        }
        cfg = {
          kind: "process-watch",
          processName: cleanProc,
          triggerOn: osProcessCondition,
          cooldownSecs,
          maxFiresPerHour,
        };
      } else if (osWatcherKind === "port-watch") {
        const parsedPort = Number.parseInt(osPortNumber, 10);
        if (!Number.isFinite(parsedPort) || parsedPort < 1 || parsedPort > 65535) {
          setSaving(false);
          setError("Enter a valid loopback port (1-65535).");
          return;
        }
        cfg = {
          kind: "port-watch",
          port: parsedPort,
          triggerOn: osPortCondition,
          cooldownSecs,
          maxFiresPerHour,
        };
      } else {
        const pct = Math.min(100, Math.max(1, Number.parseInt(osResourceThreshold, 10) || 85));
        cfg = {
          kind: "resource-watch",
          metric: osResourceMetric,
          thresholdPct: pct,
          cooldownSecs,
          maxFiresPerHour,
        };
      }
      resolvedTriggerConfigJson = JSON.stringify(cfg);
    }

    try {
      if (editingSchedule) {
        await updateSchedule(editingSchedule.id, {
          name: trimmedName,
          prompt: targetKind === "reflex" ? "" : trimmedPrompt,
          triggerKind,
          triggerConfigJson: resolvedTriggerConfigJson,
          targetKind,
          reflexId: targetKind === "reflex" ? reflexId : null,
          reflexParams: targetKind === "reflex" ? reflexParams : {},
          cadenceKind,
          cadenceValue: triggerKind === "os-event" ? "os_event" : cadenceValue.trim(),
          timezone: resolvedTz,
          allowWebTools: targetKind === "reflex" ? false : allowWebTools,
          capabilityGrants,
          deliveryTargets,
          notifyOnlyOnActionable,
          misfirePolicy,
          maxDurationSeconds,
        });
        closeCreateAutomationModal();
      } else {
        const created = await createSchedule({
          projectId,
          name: trimmedName,
          prompt: targetKind === "reflex" ? "" : trimmedPrompt,
          triggerKind,
          triggerConfigJson: resolvedTriggerConfigJson,
          targetKind,
          reflexId: targetKind === "reflex" ? reflexId : null,
          reflexParams: targetKind === "reflex" ? reflexParams : {},
          cadenceKind,
          cadenceValue: triggerKind === "os-event" ? "os_event" : cadenceValue.trim(),
          timezone: resolvedTz,
          allowWebTools: targetKind === "reflex" ? false : allowWebTools,
          capabilityGrants,
          deliveryTargets,
          notifyOnlyOnActionable,
          misfirePolicy,
          maxDurationSeconds,
        });
        closeCreateAutomationModal();
        openAutomationsHub(created.id);
      }
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const toggleId = (list: string[], id: string): string[] =>
    list.includes(id) ? list.filter((item) => item !== id) : [...list, id];

  return (
    <Modal
      open={open}
      onClose={closeCreateAutomationModal}
      titleId="automation-create-modal-title"
      className="max-w-[660px]"
      testId="automation-create-modal"
    >
      <div className="flex items-center justify-between px-5 pt-4 pb-3">
        <h2
          id="automation-create-modal-title"
          className="text-[14.5px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]"
        >
          {editingSchedule ? `Edit "${editingSchedule.name}"` : "New Automation"}
        </h2>
        <button
          type="button"
          aria-label="Close"
          onClick={closeCreateAutomationModal}
          className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <X className="h-4 w-4" strokeWidth={1.6} />
        </button>
      </div>
      <div className="flex max-h-[78vh] flex-col gap-4 overflow-y-auto px-5 py-4">
        {!editingSchedule && (
          <div className="inline-flex w-fit items-center gap-1 rounded-[8px] bg-[var(--ds-bg-recessed)] p-1">
            {(
              [
                ["describe", "Describe", Sparkles],
                ["templates", "Templates", Clock],
                ["custom", "Custom", SlidersHorizontal],
              ] as const
            ).map(([id, label, Icon]) => (
              <button
                key={id}
                type="button"
                data-testid={`automation-modal-tab-${id}`}
                onClick={() => setTab(id)}
                className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] px-3 py-1 text-[12px] font-medium transition-colors ${
                  tab === id
                    ? "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)] shadow-sm"
                    : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <Icon className="h-3.5 w-3.5" strokeWidth={1.6} />
                <span>{label}</span>
              </button>
            ))}
          </div>
        )}

        {error && (
          <div
            role="alert"
            className="flex items-center gap-2 rounded-[8px] bg-[var(--ds-danger-bg)] px-3 py-2 text-[12px] text-[var(--ds-danger-text)]"
          >
            <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.7} />
            <span>{error}</span>
          </div>
        )}

        {/* TAB 1: DESCRIBE (MAGIC NATURAL LANGUAGE) */}
        {tab === "describe" && !editingSchedule && (
          <div className="flex flex-col gap-4">
            <form onSubmit={(e) => void handleGenerateDraft(e)} className="flex flex-col gap-2.5">
              <label
                htmlFor="automation-magic-textarea"
                className="text-[12.5px] font-medium text-[var(--ds-text-primary)]"
              >
                Tell Seri what you want automated
              </label>
              <textarea
                id="automation-magic-textarea"
                rows={3}
                value={magicInput}
                data-testid="automation-magic-input"
                placeholder="e.g. Every weekday at 9am check my Linear issues and GitHub PRs and send me a summary on Telegram"
                onChange={(e) => setMagicInput(e.target.value)}
                className="ds-input w-full resize-none px-3 py-2.5 text-[13px] leading-relaxed"
              />
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-[11px] text-[var(--ds-text-muted)]">
                  Seri picks the schedule, apps, and delivery channel for you to review.
                </span>
                <Button
                  type="submit"
                  variant="primary"
                  size="sm"
                  data-testid="automation-magic-draft-btn"
                  disabled={drafting || magicInput.trim().length === 0}
                >
                  {drafting ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.7} />
                  ) : (
                    <Sparkles className="h-3.5 w-3.5" strokeWidth={1.7} />
                  )}
                  <span>{drafting ? "Drafting…" : "Draft automation"}</span>
                </Button>
              </div>
            </form>

            {!draft && (
              <div className="flex flex-col gap-1.5">
                <span className="text-[11px] font-medium text-[var(--ds-text-muted)]">
                  Try an example
                </span>
                <div className="flex flex-col gap-1.5">
                  {MAGIC_PROMPT_EXAMPLES.map((example) => (
                    <button
                      key={example}
                      type="button"
                      onClick={() => {
                        setMagicInput(example);
                        setDrafting(true);
                        setError(null);
                        void draftAutomationFromPrompt(example, projectId)
                          .then(setDraft)
                          .catch((err) => setError(formatError(err)))
                          .finally(() => setDrafting(false));
                      }}
                      className="ds-focus-ring flex items-center justify-between gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      <span className="truncate">{example}</span>
                      <ArrowRight className="h-3.5 w-3.5 shrink-0 opacity-60" strokeWidth={1.6} />
                    </button>
                  ))}
                </div>
              </div>
            )}

            {draft && (
              <div
                data-testid="automation-draft-preview"
                className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="group flex items-center gap-1.5">
                      <input
                        type="text"
                        value={draft.name}
                        aria-label="Automation title"
                        data-testid="automation-draft-title-input"
                        placeholder="Automation title"
                        onChange={(e) =>
                          setDraft((prev) => (prev ? { ...prev, name: e.target.value } : prev))
                        }
                        className="ds-focus-ring min-w-0 flex-1 rounded-[6px] border-0 bg-transparent px-1.5 py-0.5 -ml-1.5 text-[14px] font-semibold text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] focus:bg-[var(--ds-bg-elevated)] focus:outline-none"
                      />
                      <Pencil
                        className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)] opacity-60 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100"
                        strokeWidth={1.6}
                        aria-hidden="true"
                      />
                    </div>
                    <div className="mt-1 flex items-center gap-1.5 text-[12px] text-[var(--ds-text-secondary)]">
                      <Clock
                        className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                        strokeWidth={1.6}
                      />
                      <span>{draft.humanSchedule}</span>
                    </div>
                  </div>
                  <Badge dotColor="var(--ds-status-green-mid)">
                    <Shield className="h-2.5 w-2.5" strokeWidth={1.8} />
                    <span>Read-only safe</span>
                  </Badge>
                </div>

                <p className="rounded-[8px] bg-[var(--ds-bg-elevated)] px-3 py-2 text-[12.5px] leading-relaxed text-[var(--ds-text-secondary)]">
                  {draft.prompt}
                </p>

                <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
                  {draft.allowWebTools && (
                    <span className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 text-[var(--ds-text-secondary)]">
                      <Globe className="h-3 w-3 text-[var(--ds-accent)]" strokeWidth={1.6} />
                      <span>Web search</span>
                    </span>
                  )}
                  {draft.capabilityGrants.map((g) =>
                    g.kind === "connector-account" ? (
                      <span
                        key={g.accountId}
                        className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 text-[var(--ds-text-secondary)]"
                      >
                        <ConnectorIcon
                          iconKey={g.connectorId}
                          variant="brand"
                          className="h-3 w-3"
                        />
                        <span>{g.connectorId} (read-only)</span>
                      </span>
                    ) : (
                      <span
                        key={g.serverName}
                        className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 text-[var(--ds-text-secondary)]"
                      >
                        <Plug className="h-3 w-3" strokeWidth={1.6} />
                        <span>MCP: {g.serverName}</span>
                      </span>
                    ),
                  )}
                  {draft.deliveryTargets.map((t) => (
                    <span
                      key={
                        t.kind === "seri-inbox" ? "seri-inbox" : `${t.connectorId}:${t.accountId}`
                      }
                      className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 text-[var(--ds-text-secondary)]"
                    >
                      {t.kind === "seri-inbox" ? (
                        <>
                          <Bell className="h-3 w-3" strokeWidth={1.6} />
                          <span>Seri Inbox</span>
                        </>
                      ) : (
                        <>
                          <ConnectorIcon
                            iconKey={t.connectorId}
                            variant="brand"
                            className="h-3 w-3"
                          />
                          <span>Send to {t.targetLabel || t.connectorId}</span>
                        </>
                      )}
                    </span>
                  ))}
                  {draft.notifyOnlyOnActionable && (
                    <span className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 text-[var(--ds-text-muted)]">
                      <BellOff className="h-3 w-3" strokeWidth={1.6} />
                      <span>Quiet unless actionable</span>
                    </span>
                  )}
                </div>

                {draft.missingConnections.length > 0 && (
                  <div
                    data-testid="automation-draft-missing-connections"
                    className="flex flex-wrap items-center gap-2 rounded-[8px] bg-[var(--ds-warning-bg)] px-3 py-2 text-[11.5px] text-[var(--ds-warning-text)]"
                  >
                    <span>Not connected yet:</span>
                    {draft.missingConnections.map((m) => (
                      <button
                        key={`${m.connectorId}-${m.role}`}
                        type="button"
                        onClick={() => {
                          closeCreateAutomationModal();
                          openIntegrations({ tab: "catalog", connectorId: m.connectorId });
                        }}
                        className="inline-flex cursor-pointer items-center gap-1 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 font-medium text-[var(--ds-text-primary)] hover:opacity-85"
                      >
                        <ConnectorIcon
                          iconKey={m.connectorId}
                          variant="brand"
                          className="h-3 w-3"
                        />
                        <span>Connect {m.displayName}</span>
                        <ExternalLink className="h-2.5 w-2.5 opacity-60" strokeWidth={1.7} />
                      </button>
                    ))}
                  </div>
                )}

                <div className="flex flex-wrap items-center justify-end gap-2 pt-1">
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    data-testid="automation-draft-customize-btn"
                    onClick={() => applyDraftToCustomForm(draft)}
                  >
                    Customize
                  </Button>
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    data-testid="automation-draft-turn-on-btn"
                    disabled={saving}
                    onClick={() => void handleSaveDraftDirect()}
                  >
                    {saving ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.7} />
                    ) : (
                      <Check className="h-3.5 w-3.5" strokeWidth={1.9} />
                    )}
                    <span>Turn On Automation</span>
                  </Button>
                </div>
              </div>
            )}
          </div>
        )}

        {/* TAB 2: TEMPLATES GALLERY */}
        {tab === "templates" && !editingSchedule && (
          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
            {AUTOMATION_TEMPLATES.map((tpl) => (
              <button
                key={tpl.id}
                type="button"
                data-testid={`modal-template-${tpl.id}`}
                onClick={() => applyTemplate(tpl)}
                className="ds-focus-ring flex flex-col items-start rounded-[12px] bg-[var(--ds-bg-recessed)] p-3.5 text-left transition-colors hover:bg-[var(--ds-bg-hover)]"
              >
                <div className="flex w-full items-center justify-between gap-2">
                  <span className="inline-flex h-7 w-7 items-center justify-center rounded-[8px] bg-[var(--ds-bg-elevated)]">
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
                <div className="mt-2 text-[13px] font-medium text-[var(--ds-text-primary)]">
                  {tpl.title}
                </div>
                <p className="mt-1 text-[11.5px] leading-relaxed text-[var(--ds-text-secondary)]">
                  {tpl.tagline}
                </p>
              </button>
            ))}
          </div>
        )}

        {/* TAB 3: SIMPLE VISUAL BUILDER (CREATE & EDIT) */}
        {tab === "custom" && (
          <form onSubmit={(e) => void handleSubmitCustom(e)} className="flex flex-col gap-5">
            {/* Step 1: What */}
            <div className="flex flex-col gap-2.5">
              <div className="flex items-center justify-between">
                <span className="text-[12px] font-semibold text-[var(--ds-text-primary)]">
                  1. What should Seri do?
                </span>
                <Badge dotColor="var(--ds-status-green-mid)">
                  <Shield className="h-2.5 w-2.5" strokeWidth={1.8} />
                  <span>Read-only safe</span>
                </Badge>
              </div>
              <Input
                value={name}
                data-testid="automation-name-input"
                placeholder="Name (e.g. Morning PR & Linear Digest)"
                onChange={(e) => setName(e.target.value)}
              />
              {targetKind === "prompt" ? (
                <textarea
                  rows={3}
                  value={prompt}
                  data-testid="automation-prompt-input"
                  placeholder="Describe what Seri should check, research, or summarize…"
                  onChange={(e) => setPrompt(e.target.value)}
                  className="ds-input w-full resize-none px-3 py-2 text-[12.5px] leading-relaxed"
                />
              ) : (
                <div className="flex flex-col gap-2">
                  <select
                    value={reflexId}
                    data-testid="automation-reflex-select"
                    onChange={(e) => {
                      const nextId = e.target.value;
                      setReflexId(nextId);
                      const chosen = reflexes.find((r) => r.id === nextId);
                      if (chosen) {
                        const defaults: Record<string, string> = {};
                        for (const p of chosen.params) {
                          if (p.defaultValue) {
                            defaults[p.name] = p.defaultValue;
                          }
                        }
                        setReflexParams(defaults);
                      }
                    }}
                    className="ds-input h-8 px-2.5 text-[12.5px]"
                  >
                    {reflexes.length === 0 ? (
                      <option value="">No compiled Reflexes in this project</option>
                    ) : (
                      reflexes.map((r) => (
                        <option
                          key={r.id}
                          value={r.id}
                          className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                        >
                          {r.name} ({r.steps.length} steps · 0 tokens)
                        </option>
                      ))
                    )}
                  </select>
                  {(() => {
                    const chosenReflex = reflexes.find((r) => r.id === reflexId);
                    if (!chosenReflex || chosenReflex.params.length === 0) return null;
                    return (
                      <div
                        data-testid="automation-reflex-params"
                        className="flex flex-col gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] p-2.5"
                      >
                        <span className="text-[11px] font-medium text-[var(--ds-text-muted)]">
                          Static parameters for this Reflex
                        </span>
                        {chosenReflex.params.map((param) => (
                          <div key={param.name} className="flex flex-col gap-1">
                            <label
                              htmlFor={`reflex-param-${param.name}`}
                              className="text-[11px] text-[var(--ds-text-secondary)]"
                            >
                              {param.label || param.name}
                            </label>
                            <Input
                              id={`reflex-param-${param.name}`}
                              value={reflexParams[param.name] ?? param.defaultValue ?? ""}
                              placeholder={param.defaultValue ?? `Value for ${param.name}`}
                              onChange={(e) =>
                                setReflexParams((prev) => ({
                                  ...prev,
                                  [param.name]: e.target.value,
                                }))
                              }
                              className="h-7 font-mono text-[11.5px]"
                            />
                          </div>
                        ))}
                      </div>
                    );
                  })()}
                </div>
              )}
            </div>

            {/* Step 2: When */}
            <div className="flex flex-col gap-2.5">
              <div className="flex items-center justify-between">
                <span className="text-[12px] font-semibold text-[var(--ds-text-primary)]">
                  2. When should it run?
                </span>
                <span
                  data-testid="automation-human-schedule-preview"
                  className="text-[11.5px] text-[var(--ds-text-secondary)]"
                >
                  {triggerKind === "os-event"
                    ? "OS Event Watcher · 0 tokens"
                    : humanizeCadence(
                        cadenceKind,
                        cadenceValue,
                        timezone === "custom" ? customTimezone : timezone,
                      )}
                </span>
              </div>

              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  data-testid="automation-trigger-cron-btn"
                  onClick={() => setTriggerKind("cron")}
                  className={`ds-focus-ring rounded-[8px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                    triggerKind === "cron"
                      ? "bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)]"
                      : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)]"
                  }`}
                >
                  Schedule
                </button>
                <button
                  type="button"
                  data-testid="automation-trigger-os-event-btn"
                  onClick={() => setTriggerKind("os-event")}
                  className={`ds-focus-ring rounded-[8px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                    triggerKind === "os-event"
                      ? "bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)]"
                      : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)]"
                  }`}
                >
                  OS Event (0 tokens)
                </button>
              </div>

              {triggerKind === "os-event" ? (
                <div
                  data-testid="automation-os-event-config"
                  className="flex flex-col gap-2.5 rounded-[10px] bg-[var(--ds-bg-recessed)] p-3"
                >
                  <div className="flex flex-wrap gap-1.5">
                    {(
                      [
                        ["fs-watch", "Folder Watch"],
                        ["process-watch", "Process"],
                        ["port-watch", "Local Port"],
                        ["resource-watch", "Resource"],
                      ] as const
                    ).map(([kind, label]) => (
                      <button
                        key={kind}
                        type="button"
                        data-testid={`automation-os-kind-${kind}`}
                        onClick={() => setOsWatcherKind(kind)}
                        className={`ds-focus-ring rounded-full px-2.5 py-1 text-[11px] font-medium transition-colors ${
                          osWatcherKind === kind
                            ? "bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)]"
                            : "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)]"
                        }`}
                      >
                        {label}
                      </button>
                    ))}
                  </div>

                  {osWatcherKind === "fs-watch" && (
                    <div className="flex flex-col gap-2">
                      <Input
                        value={osWatchPath}
                        data-testid="automation-os-fs-path-input"
                        placeholder="Folder path to watch (e.g. C:\\Users\\...\\Inbox)"
                        onChange={(e) => setOsWatchPath(e.target.value)}
                        className="font-mono text-[12px]"
                      />
                      <div className="flex flex-wrap items-center gap-2">
                        <Input
                          value={osWatchExtensions}
                          data-testid="automation-os-fs-ext-input"
                          placeholder="Extensions (optional, e.g. pdf, log)"
                          onChange={(e) => setOsWatchExtensions(e.target.value)}
                          className="h-8 flex-1 text-[11.5px]"
                        />
                        <label className="flex items-center gap-1.5 text-[11.5px] text-[var(--ds-text-secondary)]">
                          <input
                            type="checkbox"
                            checked={osWatchRecursive}
                            onChange={(e) => setOsWatchRecursive(e.target.checked)}
                          />
                          <span>Recursive</span>
                        </label>
                      </div>
                    </div>
                  )}

                  {osWatcherKind === "process-watch" && (
                    <div className="flex flex-wrap items-center gap-2">
                      <Input
                        value={osProcessName}
                        data-testid="automation-os-proc-input"
                        placeholder="Process name (e.g. cargo, python)"
                        onChange={(e) => setOsProcessName(e.target.value)}
                        className="flex-1 font-mono text-[12px]"
                      />
                      <select
                        value={osProcessCondition}
                        onChange={(e) =>
                          setOsProcessCondition(e.target.value as ProcessTriggerCondition)
                        }
                        className="ds-input h-8 px-2 text-[12px]"
                      >
                        <option value="exited">When exited</option>
                        <option value="started">When started</option>
                      </select>
                    </div>
                  )}

                  {osWatcherKind === "port-watch" && (
                    <div className="flex flex-wrap items-center gap-2">
                      <Input
                        type="number"
                        min={1}
                        max={65535}
                        value={osPortNumber}
                        data-testid="automation-os-port-input"
                        placeholder="3000"
                        onChange={(e) => setOsPortNumber(e.target.value)}
                        className="w-28 font-mono text-[12px]"
                      />
                      <select
                        value={osPortCondition}
                        onChange={(e) => setOsPortCondition(e.target.value as PortTriggerCondition)}
                        className="ds-input h-8 px-2 text-[12px]"
                      >
                        <option value="closed">When port closes</option>
                        <option value="opened">When port opens</option>
                      </select>
                    </div>
                  )}

                  {osWatcherKind === "resource-watch" && (
                    <div className="flex flex-wrap items-center gap-2">
                      <select
                        value={osResourceMetric}
                        onChange={(e) => setOsResourceMetric(e.target.value as ResourceMetricKind)}
                        className="ds-input h-8 px-2 text-[12px]"
                      >
                        <option value="memory">Memory</option>
                        <option value="disk">Disk</option>
                        <option value="cpu">CPU</option>
                      </select>
                      <label
                        htmlFor="automation-os-resource-threshold"
                        className="flex items-center gap-1.5 text-[12px] text-[var(--ds-text-secondary)]"
                      >
                        <span>Threshold %</span>
                        <Input
                          id="automation-os-resource-threshold"
                          type="number"
                          min={1}
                          max={100}
                          value={osResourceThreshold}
                          onChange={(e) => setOsResourceThreshold(e.target.value)}
                          className="h-8 w-20 font-mono text-[12px]"
                        />
                      </label>
                    </div>
                  )}

                  <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--ds-text-muted)]">
                    <span>Auto-excludes .git, node_modules, target &amp; SERI_DATA_DIR</span>
                    <div className="flex items-center gap-2">
                      <label className="flex items-center gap-1">
                        <span>Cooldown (s)</span>
                        <input
                          type="number"
                          min={0}
                          value={osCooldownSecs}
                          onChange={(e) => setOsCooldownSecs(e.target.value)}
                          className="w-14 rounded bg-[var(--ds-bg-elevated)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--ds-text-primary)]"
                        />
                      </label>
                      <label className="flex items-center gap-1">
                        <span>Max/hr</span>
                        <input
                          type="number"
                          min={1}
                          max={60}
                          value={osMaxFiresPerHour}
                          onChange={(e) => setOsMaxFiresPerHour(e.target.value)}
                          className="w-12 rounded bg-[var(--ds-bg-elevated)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--ds-text-primary)]"
                        />
                      </label>
                    </div>
                  </div>
                </div>
              ) : (
                <>
                  <div className="flex flex-wrap gap-1.5">
                    {PRESET_OPTIONS.map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        data-testid={`automation-preset-${opt.id}`}
                        onClick={() => applyPresetChange(opt.id)}
                        className={`ds-focus-ring rounded-full px-3 py-1 text-[11.5px] font-medium transition-colors ${
                          preset === opt.id
                            ? "bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)]"
                            : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>

                  {(preset === "daily" || preset === "weekdays" || preset === "weekly") && (
                    <div className="flex flex-wrap items-center gap-3">
                      <label className="flex items-center gap-2 text-[12px] text-[var(--ds-text-secondary)]">
                        <span>At</span>
                        <input
                          type="time"
                          value={timeHHMM}
                          data-testid="automation-time-input"
                          onChange={(e) =>
                            applyPresetChange(preset, e.target.value, weekday, onceIso)
                          }
                          className="ds-input h-8 px-2.5 font-mono text-[12px]"
                        />
                      </label>
                      {preset === "weekly" && (
                        <div className="flex items-center gap-1">
                          {WEEKDAY_OPTIONS.map((day) => (
                            <button
                              key={day.value}
                              type="button"
                              onClick={() =>
                                applyPresetChange("weekly", timeHHMM, day.value, onceIso)
                              }
                              className={`rounded-[6px] px-2 py-1 text-[11px] font-medium transition-colors ${
                                weekday === day.value
                                  ? "bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)]"
                                  : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)]"
                              }`}
                            >
                              {day.label}
                            </button>
                          ))}
                        </div>
                      )}
                    </div>
                  )}

                  {preset === "once" && (
                    <Input
                      value={onceIso}
                      data-testid="automation-once-input"
                      placeholder="2026-12-31T09:00:00Z"
                      onChange={(e) => applyPresetChange("once", timeHHMM, weekday, e.target.value)}
                      className="font-mono text-[12px]"
                    />
                  )}
                </>
              )}
            </div>

            {/* Step 3: Apps & Knowledge (Scalable Integrations + Custom MCPs) */}
            {targetKind === "prompt" && (
              <div className="flex flex-col gap-2.5">
                <div className="flex items-center justify-between">
                  <span className="text-[12px] font-semibold text-[var(--ds-text-primary)]">
                    3. Apps &amp; knowledge it can read
                  </span>
                  <button
                    type="button"
                    onClick={() => {
                      closeCreateAutomationModal();
                      openIntegrations({ tab: "catalog" });
                    }}
                    className="inline-flex items-center gap-1 text-[11px] text-[var(--ds-accent)] hover:underline"
                  >
                    <span>Manage integrations</span>
                    <ExternalLink className="h-3 w-3" strokeWidth={1.6} />
                  </button>
                </div>

                {/* Web Search Toggle */}
                <button
                  type="button"
                  role="switch"
                  aria-checked={allowWebTools}
                  data-testid="automation-allow-web-toggle"
                  onClick={() => setAllowWebTools((prev) => !prev)}
                  className={`ds-focus-ring flex items-center justify-between rounded-[10px] px-3 py-2 text-left transition-colors ${
                    allowWebTools
                      ? "bg-[var(--ds-bg-selected)] text-[var(--ds-text-primary)]"
                      : "bg-[var(--ds-bg-surface)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)]"
                  }`}
                >
                  <span className="flex items-center gap-2 text-[12px] font-medium">
                    <Globe className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={1.7} />
                    <span>Allow Web Search &amp; Reading</span>
                  </span>
                  <span className="text-[11px] font-medium">{allowWebTools ? "On" : "Off"}</span>
                </button>

                {/* Searchable Integrations Grid */}
                {readIntegrations.length > 0 && (
                  <div className="flex flex-col gap-2 rounded-[10px] bg-[var(--ds-bg-recessed)] p-2.5">
                    {readIntegrations.length > 6 && (
                      <div className="relative">
                        <Search
                          className="pointer-events-none absolute top-1/2 left-2.5 h-3 w-3 -translate-y-1/2 text-[var(--ds-text-muted)]"
                          strokeWidth={1.6}
                        />
                        <Input
                          value={integrationSearch}
                          data-testid="automation-integrations-search"
                          placeholder="Search integrations (GitHub, Linear, Sentry, Gmail…)"
                          onChange={(e) => setIntegrationSearch(e.target.value)}
                          className="h-7 pl-7 text-[11.5px]"
                        />
                      </div>
                    )}
                    <div className="flex max-h-[160px] flex-wrap gap-1.5 overflow-y-auto">
                      {(() => {
                        const hasSearch = integrationSearch.trim().length > 0;
                        const connectedCaps = filteredReadIntegrations.filter((cap) =>
                          cap.accounts.some((a) => a.enabled),
                        );
                        const unconnectedCaps = filteredReadIntegrations.filter(
                          (cap) => !cap.accounts.some((a) => a.enabled),
                        );
                        const visibleUnconnected = hasSearch
                          ? unconnectedCaps
                          : unconnectedCaps.slice(0, visibleUnconnectedLimit);
                        const remainingUnconnected =
                          unconnectedCaps.length - visibleUnconnected.length;

                        return (
                          <>
                            {connectedCaps.flatMap((cap) => {
                              const connectedAccounts = cap.accounts.filter((a) => a.enabled);
                              return connectedAccounts.map((acc) => {
                                const selected = selectedConnectorAccountIds.includes(
                                  acc.accountId,
                                );
                                return (
                                  <button
                                    key={acc.accountId}
                                    type="button"
                                    aria-pressed={selected}
                                    data-testid={`automation-grant-connector-${acc.accountId}`}
                                    onClick={() =>
                                      setSelectedConnectorAccountIds((prev) =>
                                        toggleId(prev, acc.accountId),
                                      )
                                    }
                                    className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                                      selected
                                        ? "bg-[var(--ds-bg-selected)] text-[var(--ds-text-primary)]"
                                        : "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)] hover:bg-[var(--ds-bg-hover)]"
                                    }`}
                                  >
                                    <ConnectorIcon
                                      iconKey={cap.connectorId}
                                      variant="brand"
                                      className="h-3 w-3 shrink-0"
                                    />
                                    <span>
                                      {connectedAccounts.length > 1
                                        ? `${cap.displayName} · ${acc.label}`
                                        : cap.displayName}
                                    </span>
                                    {selected && (
                                      <Check
                                        className="h-3 w-3 text-[var(--ds-accent)]"
                                        strokeWidth={2.2}
                                      />
                                    )}
                                  </button>
                                );
                              });
                            })}
                            {visibleUnconnected.map((cap) => (
                              <button
                                key={cap.connectorId}
                                type="button"
                                onClick={() => {
                                  closeCreateAutomationModal();
                                  openIntegrations({
                                    tab: "catalog",
                                    connectorId: cap.connectorId,
                                  });
                                }}
                                title={`Connect ${cap.displayName} in Integrations`}
                                className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-1 text-[11px] text-[var(--ds-text-muted)] opacity-75 transition-opacity hover:opacity-100"
                              >
                                <ConnectorIcon
                                  iconKey={cap.connectorId}
                                  variant="brand"
                                  className="h-3 w-3 opacity-70"
                                />
                                <span>{cap.displayName}</span>
                                <span className="text-[10px] text-[var(--ds-accent)]">Connect</span>
                              </button>
                            ))}
                            {remainingUnconnected > 0 && (
                              <button
                                type="button"
                                data-testid="automation-integrations-more-btn"
                                onClick={() => setVisibleUnconnectedLimit((prev) => prev + 12)}
                                className="ds-focus-ring inline-flex cursor-pointer items-center rounded-full bg-[var(--ds-bg-hover)] px-2.5 py-1 text-[11px] font-medium text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                              >
                                +{remainingUnconnected} more
                              </button>
                            )}
                          </>
                        );
                      })()}
                    </div>
                  </div>
                )}

                {/* Collapsible Custom MCPs & Extensions */}
                <div className="rounded-[10px] bg-[var(--ds-bg-recessed)] px-3 py-2">
                  <button
                    type="button"
                    data-testid="automation-custom-mcp-toggle"
                    onClick={() => setMcpSectionOpen((prev) => !prev)}
                    className="flex w-full items-center justify-between text-[11.5px] font-medium text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                  >
                    <span className="inline-flex items-center gap-1.5">
                      <Plug className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
                      <span>
                        Custom MCPs &amp; Extensions ({capabilities?.mcpServers.length ?? 0})
                      </span>
                    </span>
                    {mcpSectionOpen ? (
                      <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.6} />
                    ) : (
                      <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
                    )}
                  </button>

                  {mcpSectionOpen && (
                    <div className="mt-2.5 flex flex-col gap-1.5">
                      {(capabilities?.mcpServers.length ?? 0) === 0 ? (
                        <div className="flex items-center justify-between text-[11.5px] text-[var(--ds-text-muted)]">
                          <span>No Custom MCP servers configured yet.</span>
                          <button
                            type="button"
                            onClick={() => {
                              closeCreateAutomationModal();
                              openIntegrations({ tab: "installed", openAddMcp: true });
                            }}
                            className="text-[var(--ds-accent)] hover:underline"
                          >
                            Add Custom MCP →
                          </button>
                        </div>
                      ) : (
                        <div className="flex flex-wrap gap-1.5">
                          {capabilities?.mcpServers.map((mcp) => {
                            const selected = selectedMcpServers.includes(mcp.serverName);
                            const disabled = !mcp.enabled || !mcp.approved;
                            return (
                              <button
                                key={mcp.serverName}
                                type="button"
                                disabled={disabled}
                                aria-pressed={selected}
                                data-testid={`automation-grant-mcp-${mcp.serverName}`}
                                title={
                                  !mcp.approved
                                    ? "Approve this stdio MCP server in Integrations → Installed first"
                                    : `${mcp.serverName} (${mcp.transport}, read-only)`
                                }
                                onClick={() =>
                                  setSelectedMcpServers((prev) => toggleId(prev, mcp.serverName))
                                }
                                className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11.5px] font-medium transition-colors disabled:opacity-45 ${
                                  selected
                                    ? "bg-[var(--ds-bg-selected)] text-[var(--ds-text-primary)]"
                                    : "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)] hover:bg-[var(--ds-bg-hover)]"
                                }`}
                              >
                                <Plug className="h-3 w-3" strokeWidth={1.6} />
                                <span>{mcp.serverName}</span>
                                {!mcp.approved && (
                                  <span className="text-[10px] opacity-75">(unapproved)</span>
                                )}
                                {selected && (
                                  <Check
                                    className="h-3 w-3 text-[var(--ds-accent)]"
                                    strokeWidth={2.2}
                                  />
                                )}
                              </button>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              </div>
            )}

            {/* Step 4: Delivery */}
            <div className="flex flex-col gap-2.5">
              <span className="text-[12px] font-semibold text-[var(--ds-text-primary)]">
                4. Where should Seri send the result?
              </span>

              <div className="flex flex-wrap gap-1.5">
                <button
                  type="button"
                  aria-pressed={deliverToInbox}
                  data-testid="automation-deliver-inbox"
                  onClick={() => setDeliverToInbox((prev) => !prev)}
                  className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-[11.5px] font-medium transition-colors ${
                    deliverToInbox
                      ? "bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)]"
                      : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)]"
                  }`}
                >
                  <Bell className="h-3 w-3" strokeWidth={1.7} />
                  <span>Seri Inbox</span>
                </button>

                {deliveryIntegrations.map((cap) => {
                  const enabledAccounts = cap.accounts.filter((a) => a.enabled);
                  if (enabledAccounts.length === 0) {
                    return (
                      <button
                        key={cap.connectorId}
                        type="button"
                        onClick={() => {
                          closeCreateAutomationModal();
                          openIntegrations({ tab: "catalog", connectorId: cap.connectorId });
                        }}
                        className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-1 text-[11px] text-[var(--ds-text-muted)] opacity-75 hover:opacity-100"
                      >
                        <ConnectorIcon
                          iconKey={cap.connectorId}
                          variant="brand"
                          className="h-3 w-3 opacity-70"
                        />
                        <span>{cap.displayName}</span>
                        <span className="text-[10px] text-[var(--ds-accent)]">Connect</span>
                      </button>
                    );
                  }
                  return enabledAccounts.map((acc) => {
                    const selected = selectedDeliveryAccountIds.includes(acc.accountId);
                    return (
                      <button
                        key={acc.accountId}
                        type="button"
                        aria-pressed={selected}
                        data-testid={`automation-deliver-connector-${acc.accountId}`}
                        onClick={() =>
                          setSelectedDeliveryAccountIds((prev) => toggleId(prev, acc.accountId))
                        }
                        className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-[11.5px] font-medium transition-colors ${
                          selected
                            ? "bg-[var(--ds-bg-selected)] text-[var(--ds-text-primary)]"
                            : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)] hover:bg-[var(--ds-bg-hover)]"
                        }`}
                      >
                        <ConnectorIcon
                          iconKey={cap.connectorId}
                          variant="brand"
                          className="h-3 w-3 shrink-0"
                        />
                        <span>
                          {enabledAccounts.length > 1
                            ? `${cap.displayName} · ${acc.label}`
                            : cap.displayName}
                        </span>
                        {selected && (
                          <Check className="h-3 w-3 text-[var(--ds-accent)]" strokeWidth={2.2} />
                        )}
                      </button>
                    );
                  });
                })}
              </div>

              <label className="flex cursor-pointer items-center gap-2 text-[12px] text-[var(--ds-text-secondary)]">
                <input
                  type="checkbox"
                  checked={notifyOnlyOnActionable}
                  data-testid="automation-quiet-mode-checkbox"
                  onChange={(e) => setNotifyOnlyOnActionable(e.target.checked)}
                  className="h-3.5 w-3.5 rounded accent-[var(--ds-accent)]"
                />
                <span>Only notify me when something needs attention</span>
              </label>
            </div>

            {/* Step 5: Advanced (Collapsed by Default) */}
            <div className="rounded-[10px] bg-[var(--ds-bg-recessed)] px-3 py-2">
              <button
                type="button"
                data-testid="automation-advanced-toggle"
                onClick={() => setAdvancedOpen((prev) => !prev)}
                className="flex w-full items-center justify-between text-[11.5px] font-medium text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
              >
                <span>Advanced options (Project, Cron, Timezone, Missed runs, 0-Token Reflex)</span>
                {advancedOpen ? (
                  <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.6} />
                ) : (
                  <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
                )}
              </button>

              {advancedOpen && (
                <div className="mt-3 grid grid-cols-1 gap-3 pt-2 sm:grid-cols-2">
                  {!editingSchedule && (
                    <label className="flex flex-col gap-1">
                      <span className="text-[11px] text-[var(--ds-text-muted)]">Project scope</span>
                      <select
                        value={projectId}
                        data-testid="automation-project-select"
                        onChange={(e) => setProjectId(e.target.value)}
                        className="ds-input h-8 px-2 text-[12px]"
                      >
                        {projects.map((p) => (
                          <option
                            key={p.id}
                            value={p.id}
                            className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                          >
                            {p.id === GENERAL_PROJECT_ID ? "General" : p.name}
                          </option>
                        ))}
                      </select>
                    </label>
                  )}

                  <label className="flex flex-col gap-1">
                    <span className="text-[11px] text-[var(--ds-text-muted)]">Timezone</span>
                    <select
                      value={timezone}
                      data-testid="automation-timezone-select"
                      onChange={(e) => setTimezone(e.target.value)}
                      className="ds-input h-8 px-2 text-[12px]"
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
                        Custom offset (-03:00)
                      </option>
                    </select>
                  </label>

                  {timezone === "custom" && (
                    <div className="flex flex-col gap-1">
                      <label
                        htmlFor="automation-custom-tz-input"
                        className="text-[11px] text-[var(--ds-text-muted)]"
                      >
                        Fixed offset
                      </label>
                      <Input
                        id="automation-custom-tz-input"
                        value={customTimezone}
                        data-testid="automation-custom-tz-input"
                        placeholder="-03:00"
                        onChange={(e) => setCustomTimezone(e.target.value)}
                        className="h-8 font-mono text-[12px]"
                      />
                    </div>
                  )}

                  <label className="flex flex-col gap-1">
                    <span className="text-[11px] text-[var(--ds-text-muted)]">
                      Raw cadence ({cadenceKind})
                    </span>
                    <div className="flex gap-1.5">
                      <select
                        value={cadenceKind}
                        data-testid="automation-raw-cadence-kind"
                        onChange={(e) => {
                          setCadenceKind(e.target.value as ScheduleCadenceKind);
                          setPreset("custom");
                        }}
                        className="ds-input h-8 w-24 px-2 text-[11.5px]"
                      >
                        <option value="cron">Cron</option>
                        <option value="interval">Sec</option>
                        <option value="once">Once</option>
                      </select>
                      <Input
                        value={cadenceValue}
                        data-testid="automation-raw-cadence-value"
                        onChange={(e) => {
                          setCadenceValue(e.target.value);
                          setPreset("custom");
                        }}
                        className="h-8 flex-1 font-mono text-[12px]"
                      />
                    </div>
                  </label>

                  <label className="flex flex-col gap-1">
                    <span className="text-[11px] text-[var(--ds-text-muted)]">
                      If laptop was asleep
                    </span>
                    <select
                      value={misfirePolicy}
                      data-testid="automation-misfire-select"
                      onChange={(e) => setMisfirePolicy(e.target.value as ScheduleMisfirePolicy)}
                      className="ds-input h-8 px-2 text-[12px]"
                    >
                      <option
                        value="catch-up-once"
                        className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                      >
                        Run once when awake
                      </option>
                      <option
                        value="skip-missed"
                        className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                      >
                        Skip missed runs
                      </option>
                    </select>
                  </label>

                  <div className="flex flex-col gap-1">
                    <label
                      htmlFor="automation-timeout-input"
                      className="text-[11px] text-[var(--ds-text-muted)]"
                    >
                      Timeout (seconds)
                    </label>
                    <Input
                      id="automation-timeout-input"
                      type="number"
                      min={30}
                      max={1800}
                      value={maxDurationSeconds}
                      onChange={(e) =>
                        setMaxDurationSeconds(
                          Math.max(30, Math.min(1800, Number.parseInt(e.target.value, 10) || 300)),
                        )
                      }
                      className="h-8 font-mono text-[12px]"
                    />
                  </div>

                  <label className="flex cursor-pointer items-start gap-2 text-[12px] text-[var(--ds-text-secondary)] sm:col-span-2">
                    <input
                      type="checkbox"
                      checked={proposeWritesForApproval}
                      data-testid="automation-staged-writes-checkbox"
                      onChange={(e) => setProposeWritesForApproval(e.target.checked)}
                      className="mt-0.5 h-3.5 w-3.5 rounded accent-[var(--ds-accent)]"
                    />
                    <span>
                      Allow proposing write actions for connected apps &amp; MCPs (staged in Review
                      Inbox for 1-click approval — never executed automatically)
                    </span>
                  </label>

                  <div className="flex flex-col gap-1 sm:col-span-2">
                    <span className="text-[11px] text-[var(--ds-text-muted)]">Execution mode</span>
                    <div className="inline-flex w-fit items-center gap-1 rounded-[8px] bg-[var(--ds-bg-elevated)] p-1">
                      <button
                        type="button"
                        data-testid="automation-mode-prompt"
                        onClick={() => setTargetKind("prompt")}
                        className={`rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                          targetKind === "prompt"
                            ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                            : "text-[var(--ds-text-secondary)]"
                        }`}
                      >
                        AI Prompt
                      </button>
                      <button
                        type="button"
                        data-testid="automation-mode-reflex"
                        onClick={() => setTargetKind("reflex")}
                        className={`inline-flex items-center gap-1 rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                          targetKind === "reflex"
                            ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                            : "text-[var(--ds-text-secondary)]"
                        }`}
                      >
                        <Zap className="h-3 w-3" strokeWidth={1.6} />
                        <span>0-Token Reflex</span>
                      </button>
                    </div>
                  </div>
                </div>
              )}
            </div>

            <div className="flex items-center justify-end gap-2 pt-3">
              <Button type="button" variant="ghost" size="sm" onClick={closeCreateAutomationModal}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant="primary"
                size="sm"
                data-testid="automation-save-btn"
                disabled={saving}
              >
                {saving ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.7} />
                ) : (
                  <Check className="h-3.5 w-3.5" strokeWidth={1.9} />
                )}
                <span>{editingSchedule ? "Save changes" : "Create Automation"}</span>
              </Button>
            </div>
          </form>
        )}
      </div>
    </Modal>
  );
}

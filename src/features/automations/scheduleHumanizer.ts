import type {
  ScheduleCadenceKind,
  ScheduleRecord_Serialize,
  ScheduleRunStatus,
} from "../../bindings/tauri";

export type VisualSchedulePreset =
  | "every-30m"
  | "every-hour"
  | "every-6h"
  | "daily"
  | "weekdays"
  | "weekly"
  | "once"
  | "custom";

export interface VisualScheduleState {
  preset: VisualSchedulePreset;
  timeHHMM: string;
  weekday: number;
  onceIso: string;
  cadenceKind: ScheduleCadenceKind;
  cadenceValue: string;
}

const WEEKDAY_NAMES = [
  "Sunday",
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
] as const;

export function formatClockTime(hour: number, minute: number): string {
  const h = ((hour % 24) + 24) % 24;
  const m = Math.max(0, Math.min(59, minute));
  const suffix = h >= 12 ? "PM" : "AM";
  const displayHour = h % 12 === 0 ? 12 : h % 12;
  const paddedMin = String(m).padStart(2, "0");
  return `${displayHour}:${paddedMin} ${suffix}`;
}

export function humanizeCadence(
  kind: ScheduleCadenceKind,
  value: string,
  timezone?: string | null,
): string {
  const trimmed = value.trim();
  if (trimmed === "os_event" || trimmed === "os-event") {
    return "OS Event Watcher · 0 tokens";
  }
  const tzSuffix = timezone && timezone !== "local" && timezone.trim() ? ` (${timezone})` : "";

  if (kind === "interval") {
    const secs = Number.parseInt(trimmed, 10);
    if (!Number.isFinite(secs) || secs <= 0) {
      return "Custom interval";
    }
    if (secs < 60) {
      return secs === 1 ? "Every second" : `Every ${secs} seconds`;
    }
    if (secs % 86_400 === 0) {
      const days = secs / 86_400;
      return days === 1 ? "Every day" : `Every ${days} days`;
    }
    if (secs % 3_600 === 0) {
      const hours = secs / 3_600;
      return hours === 1 ? "Every hour" : `Every ${hours} hours`;
    }
    if (secs % 60 === 0) {
      const mins = secs / 60;
      return mins === 1 ? "Every minute" : `Every ${mins} minutes`;
    }
    return `Every ${Math.round(secs / 60)} minutes`;
  }

  if (kind === "once") {
    const parsed = new Date(trimmed);
    if (!Number.isNaN(parsed.getTime())) {
      const formatted = parsed.toLocaleString(undefined, {
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "2-digit",
      });
      return `Once on ${formatted}`;
    }
    return "One-time run";
  }

  const parts = trimmed.split(/\s+/);
  if (parts.length !== 5) {
    return trimmed ? `Custom (${trimmed})` : "Custom schedule";
  }
  const [minField = "*", hourField = "*", domField = "*", monthField = "*", dowField = "*"] = parts;

  if (
    minField.startsWith("*/") &&
    hourField === "*" &&
    domField === "*" &&
    monthField === "*" &&
    dowField === "*"
  ) {
    const step = Number.parseInt(minField.slice(2), 10);
    if (Number.isFinite(step) && step > 0) {
      return step === 1 ? "Every minute" : `Every ${step} minutes`;
    }
  }

  if (
    minField === "0" &&
    hourField === "*" &&
    domField === "*" &&
    monthField === "*" &&
    dowField === "*"
  ) {
    return "Every hour";
  }

  if (
    minField === "0" &&
    hourField.startsWith("*/") &&
    domField === "*" &&
    monthField === "*" &&
    dowField === "*"
  ) {
    const step = Number.parseInt(hourField.slice(2), 10);
    if (Number.isFinite(step) && step > 0) {
      return step === 1 ? "Every hour" : `Every ${step} hours`;
    }
  }

  const minute = Number.parseInt(minField, 10);
  const hour = Number.parseInt(hourField, 10);
  if (Number.isFinite(minute) && Number.isFinite(hour) && domField === "*" && monthField === "*") {
    const timeLabel = formatClockTime(hour, minute);
    if (dowField === "*") {
      return `Every day at ${timeLabel}${tzSuffix}`;
    }
    if (dowField === "1-5" || dowField === "MON-FRI") {
      return `Weekdays at ${timeLabel}${tzSuffix}`;
    }
    if (dowField === "0,6" || dowField === "6,0" || dowField === "SAT,SUN") {
      return `Weekends at ${timeLabel}${tzSuffix}`;
    }
    const dowNum = Number.parseInt(dowField, 10);
    if (Number.isFinite(dowNum) && dowNum >= 0 && dowNum <= 7) {
      const dayName = WEEKDAY_NAMES[dowNum % 7];
      return `Every ${dayName} at ${timeLabel}${tzSuffix}`;
    }
  }

  return `Custom (${trimmed})${tzSuffix}`;
}

export function buildCadenceFromPreset(
  preset: VisualSchedulePreset,
  timeHHMM: string,
  weekday: number,
  onceIso: string,
  fallbackKind: ScheduleCadenceKind = "cron",
  fallbackValue = "0 9 * * *",
): { cadenceKind: ScheduleCadenceKind; cadenceValue: string } {
  const [rawH, rawM] = timeHHMM.split(":");
  const hour = Math.max(0, Math.min(23, Number.parseInt(rawH ?? "9", 10) || 0));
  const minute = Math.max(0, Math.min(59, Number.parseInt(rawM ?? "0", 10) || 0));
  const safeDay = ((weekday % 7) + 7) % 7;

  switch (preset) {
    case "every-30m":
      return { cadenceKind: "interval", cadenceValue: "1800" };
    case "every-hour":
      return { cadenceKind: "interval", cadenceValue: "3600" };
    case "every-6h":
      return { cadenceKind: "interval", cadenceValue: "21600" };
    case "daily":
      return { cadenceKind: "cron", cadenceValue: `${minute} ${hour} * * *` };
    case "weekdays":
      return { cadenceKind: "cron", cadenceValue: `${minute} ${hour} * * 1-5` };
    case "weekly":
      return { cadenceKind: "cron", cadenceValue: `${minute} ${hour} * * ${safeDay}` };
    case "once":
      return {
        cadenceKind: "once",
        cadenceValue: onceIso.trim() || defaultOnceIso(),
      };
    case "custom":
      return { cadenceKind: fallbackKind, cadenceValue: fallbackValue };
  }
}

export function defaultOnceIso(): string {
  const next = new Date(Date.now() + 60 * 60 * 1_000);
  next.setSeconds(0, 0);
  return next.toISOString();
}

export function parseScheduleToVisual(
  kind: ScheduleCadenceKind,
  value: string,
): VisualScheduleState {
  const trimmed = value.trim();
  const base: VisualScheduleState = {
    preset: "custom",
    timeHHMM: "09:00",
    weekday: 1,
    onceIso: defaultOnceIso(),
    cadenceKind: kind,
    cadenceValue: trimmed,
  };

  if (kind === "once") {
    return {
      ...base,
      preset: "once",
      onceIso: trimmed || defaultOnceIso(),
    };
  }

  if (kind === "interval") {
    if (trimmed === "1800") return { ...base, preset: "every-30m" };
    if (trimmed === "3600") return { ...base, preset: "every-hour" };
    if (trimmed === "21600") return { ...base, preset: "every-6h" };
    return base;
  }

  const parts = trimmed.split(/\s+/);
  if (parts.length === 5) {
    const [minField = "*", hourField = "*", domField = "*", monthField = "*", dowField = "*"] =
      parts;
    const min = Number.parseInt(minField, 10);
    const hour = Number.parseInt(hourField, 10);
    if (Number.isFinite(min) && Number.isFinite(hour) && domField === "*" && monthField === "*") {
      const timeHHMM = `${String(hour).padStart(2, "0")}:${String(min).padStart(2, "0")}`;
      if (dowField === "*") {
        return { ...base, preset: "daily", timeHHMM };
      }
      if (dowField === "1-5" || dowField === "MON-FRI") {
        return { ...base, preset: "weekdays", timeHHMM };
      }
      const dow = Number.parseInt(dowField, 10);
      if (Number.isFinite(dow) && dow >= 0 && dow <= 7) {
        return { ...base, preset: "weekly", timeHHMM, weekday: dow % 7 };
      }
    }
  }
  return base;
}

export function formatRelativeCountdown(targetMs: number | null, nowMs = Date.now()): string {
  if (targetMs === null || !Number.isFinite(targetMs)) {
    return "Not scheduled";
  }
  const diffMs = targetMs - nowMs;
  if (diffMs <= 60_000) {
    return "Soon";
  }
  const mins = Math.round(diffMs / 60_000);
  if (mins < 60) {
    return `in ${mins}m`;
  }
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  if (hours < 24) {
    return remMins > 0 ? `in ${hours}h ${remMins}m` : `in ${hours}h`;
  }
  const days = Math.floor(hours / 24);
  if (days === 1) {
    return "tomorrow";
  }
  return `in ${days} days`;
}

export function isScheduleRunning(schedule: ScheduleRecord_Serialize): boolean {
  return schedule.phase === "firing" || schedule.phase === "claimed";
}

export function formatNextRunSummary(schedule: ScheduleRecord_Serialize): string {
  if (isScheduleRunning(schedule)) {
    return "Running now…";
  }
  if (!schedule.enabled) {
    return schedule.pauseReason ? "Needs attention" : "Paused";
  }
  if (schedule.backoffUntilMs && schedule.backoffUntilMs > Date.now()) {
    return `Retrying ${formatRelativeCountdown(schedule.backoffUntilMs)}`;
  }
  if (schedule.triggerKind === "os-event") {
    return "Watching OS · 0 tokens";
  }
  if (schedule.nextRunAtMs) {
    return `Next run ${formatRelativeCountdown(schedule.nextRunAtMs)}`;
  }
  return "Active";
}

export function scheduleNeedsAttention(schedule: ScheduleRecord_Serialize): boolean {
  if (schedule.consecutiveFailures > 0) {
    return true;
  }
  if (!schedule.enabled && schedule.pauseReason) {
    const lower = schedule.pauseReason.toLowerCase();
    return !lower.includes("paused by user");
  }
  return false;
}

export interface HumanizedRecovery {
  headline: string;
  guidance: string;
  actionKind: "models" | "integrations" | "resume";
  actionLabel: string;
}

export function humanizeScheduleIssue(raw: string): HumanizedRecovery {
  const lower = raw.toLowerCase();
  if (
    lower.includes("api key") ||
    lower.includes("credential") ||
    lower.includes("subscription") ||
    lower.includes("provider") ||
    lower.includes("model") ||
    lower.includes("401") ||
    lower.includes("unauthorized")
  ) {
    return {
      headline: "AI model connection needs attention",
      guidance:
        "Reconnect your AI account or pick an active model in Settings, then turn this automation back on.",
      actionKind: "models",
      actionLabel: "Open Models & Accounts",
    };
  }
  if (
    lower.includes("connector") ||
    lower.includes("oauth") ||
    lower.includes("telegram") ||
    lower.includes("slack") ||
    lower.includes("whatsapp") ||
    lower.includes("discord") ||
    lower.includes("linear") ||
    lower.includes("github") ||
    lower.includes("token")
  ) {
    return {
      headline: "A connected app needs to be re-authenticated",
      guidance:
        "Open Integrations to reconnect the expired app account, then resume this automation.",
      actionKind: "integrations",
      actionLabel: "Open Integrations",
    };
  }
  return {
    headline: "Paused after repeated run failures",
    guidance: raw,
    actionKind: "resume",
    actionLabel: "Resume automation",
  };
}

export function runStatusMeta(status: ScheduleRunStatus): {
  label: string;
  dotColor: string;
} {
  switch (status) {
    case "ok":
      return { label: "Completed", dotColor: "var(--ds-status-green-mid)" };
    case "running":
    case "claimed":
      return { label: "Running", dotColor: "var(--ds-status-blue)" };
    case "paused":
      return { label: "Paused", dotColor: "var(--ds-status-orange)" };
    case "timed-out":
      return { label: "Timed out", dotColor: "var(--ds-status-orange)" };
    case "skipped":
      return { label: "Skipped", dotColor: "var(--ds-text-muted)" };
    case "failed":
      return { label: "Failed", dotColor: "var(--ds-status-red)" };
  }
}

export function formatDurationShort(ms: number | null | undefined): string | null {
  if (ms == null || !Number.isFinite(ms) || ms <= 0) {
    return null;
  }
  if (ms < 1_000) {
    return `${Math.round(ms)}ms`;
  }
  const secs = Math.round(ms / 1_000);
  if (secs < 60) {
    return `${secs}s`;
  }
  const mins = Math.floor(secs / 60);
  const rem = secs % 60;
  return rem > 0 ? `${mins}m ${rem}s` : `${mins}m`;
}

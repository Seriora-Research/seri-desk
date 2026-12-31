import type { DiagnosticCheck, DiagnosticStatus } from "../../bindings/tauri";
import type { SettingsSection, SettingsSubTab } from "../../stores/appStore";

export type DiagnosticGroup = "core" | "tools";

export type DiagnosticIconKey =
  | "database"
  | "credentials"
  | "privacy"
  | "storage"
  | "browser"
  | "terminal"
  | "antigravity"
  | "local-models"
  | "code"
  | "extensions"
  | "git"
  | "system";

export interface DiagnosticStatusTone {
  label: string;
  dotColor: string;
  pillClassName: string;
}

export const DIAGNOSTIC_STATUS_META: Record<DiagnosticStatus, DiagnosticStatusTone> = {
  ok: {
    label: "Ready",
    dotColor: "var(--ds-status-green-mid)",
    pillClassName: "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]",
  },
  info: {
    label: "Optional",
    dotColor: "var(--ds-text-muted)",
    pillClassName: "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)]",
  },
  warn: {
    label: "Attention",
    dotColor: "var(--ds-status-orange)",
    pillClassName: "bg-[var(--ds-warning-bg)] text-[var(--ds-warning-text)]",
  },
  fail: {
    label: "Issue",
    dotColor: "var(--ds-status-red)",
    pillClassName: "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]",
  },
};

export interface DiagnosticSettingsLink {
  section: SettingsSection;
  subTab?: SettingsSubTab;
  label: string;
}

export interface DiagnosticCheckSpec {
  title: string;
  why: string;
  group: DiagnosticGroup;
  icon: DiagnosticIconKey;
  order: number;
  infoLabel?: string;
  settingsLink?: DiagnosticSettingsLink;
  formatSummary?: (check: DiagnosticCheck) => string;
}

export interface ResolvedDiagnosticCheck {
  id: string;
  title: string;
  why: string;
  group: DiagnosticGroup;
  icon: DiagnosticIconKey;
  status: DiagnosticStatus;
  tone: DiagnosticStatusTone;
  summary: string;
  details: string[];
  actionHint: string | null;
  settingsLink?: DiagnosticSettingsLink;
  needsAttention: boolean;
}

export type DiagnosticsOverviewState = "healthy" | "attention" | "issue";

export interface DiagnosticsOverview {
  state: DiagnosticsOverviewState;
  headline: string;
  description: string;
  readyCount: number;
  optionalCount: number;
  attentionCount: number;
}

export interface DiagnosticsViewModel {
  overview: DiagnosticsOverview;
  attentionChecks: ResolvedDiagnosticCheck[];
  coreChecks: ResolvedDiagnosticCheck[];
  toolChecks: ResolvedDiagnosticCheck[];
}

function pluralize(count: number, singular: string, plural: string): string {
  return `${count} ${count === 1 ? singular : plural}`;
}

function formatCredentialsSummary(check: DiagnosticCheck): string {
  if (check.status === "info") {
    return "No accounts or API keys connected yet.";
  }
  const match = check.summary.match(
    /(\d+)\s+API key\(s\)\s+and\s+(\d+)\s+OAuth subscription\(s\)/i,
  );
  if (match) {
    const keys = Number(match[1]);
    const subs = Number(match[2]);
    const parts: string[] = [];
    if (keys > 0) {
      parts.push(pluralize(keys, "API key", "API keys"));
    }
    if (subs > 0) {
      parts.push(pluralize(subs, "subscription", "subscriptions"));
    }
    if (parts.length > 0) {
      return `${parts.join(" and ")} connected.`;
    }
  }
  return "Connected accounts and API keys are ready.";
}

function formatStorageSummary(check: DiagnosticCheck): string {
  const rawSize = check.summary.match(/Total\s+([\d.]+\s*(?:B|KiB|MiB|GiB|KB|MB|GB))/i)?.[1];
  if (rawSize) {
    const size = rawSize.replace("KiB", "KB").replace("MiB", "MB").replace("GiB", "GB");
    return `Using ${size} on this computer.`;
  }
  return "Local storage usage is healthy.";
}

function formatBrowserSummary(check: DiagnosticCheck): string {
  if (/^Disabled in Settings/i.test(check.summary)) {
    return "Turned off in Tools settings.";
  }
  if (/No local Chromium browser detected/i.test(check.summary)) {
    return "No compatible browser found. Install Chrome, Edge, or Brave to browse the web.";
  }
  const browserName = check.summary.match(/^Detected\s+([^·]+?)(?:\s*·|\s*$)/i)?.[1]?.trim();
  if (browserName) {
    return `Ready with ${browserName}.`;
  }
  return check.status === "ok"
    ? "Built-in browser is ready."
    : "Optional browser tool is not active.";
}

function formatTerminalSummary(check: DiagnosticCheck): string {
  if (/^Disabled in Settings/i.test(check.summary)) {
    return "Turned off in Tools settings.";
  }
  const shellName = check.summary.match(/\(default:\s*([^)]+)\)/i)?.[1]?.trim();
  if (shellName) {
    return `Ready using ${shellName}.`;
  }
  return check.status === "ok"
    ? "Built-in terminal is ready."
    : "Optional terminal tool is not active.";
}

function formatAntigravitySummary(check: DiagnosticCheck): string {
  if (check.status === "info") {
    return "Not installed. Only needed if you use Google Antigravity.";
  }
  const match = check.summary.match(/\((\d+)\s+cached model\(s\)\)/i);
  if (match) {
    const count = Number(match[1]);
    if (count > 0) {
      return `Connected with ${pluralize(count, "model", "models")} available.`;
    }
  }
  return "Connected and ready.";
}

function formatLocalEndpointsSummary(check: DiagnosticCheck): string {
  if (/all disabled/i.test(check.summary)) {
    return "Configured, but currently turned off.";
  }
  if (check.status === "info") {
    return "Not set up. Add Ollama or LM Studio to run models offline.";
  }
  const match = check.summary.match(
    /(\d+)\/(\d+)\s+enabled endpoint\(s\)\s+online\s+\((\d+)\s+model\(s\)/i,
  );
  if (match) {
    const online = Number(match[1]);
    const models = Number(match[3]);
    if (models > 0) {
      return `${pluralize(online, "local server", "local servers")} online with ${pluralize(models, "model", "models")}.`;
    }
    return `${pluralize(online, "local server", "local servers")} online.`;
  }
  return "Local AI server is online.";
}

function formatLspSummary(check: DiagnosticCheck): string {
  if (/^Disabled in Settings/i.test(check.summary)) {
    return "Turned off in Tools settings.";
  }
  if (/No local LSP servers detected/i.test(check.summary)) {
    return "No language tools installed yet. Optional unless you edit code.";
  }
  const match = check.summary.match(/(\d+)\/(\d+)\s+language server\(s\)\s+detected/i);
  if (match) {
    const count = Number(match[1]);
    return `${pluralize(count, "language tool", "language tools")} ready for coding projects.`;
  }
  return check.status === "ok" ? "Code intelligence is ready." : "Optional for coding projects.";
}

function formatExtensionsSummary(check: DiagnosticCheck): string {
  const match = check.summary.match(
    /(\d+)\s+enabled plugin\(s\),\s+(\d+)\s+MCP server\(s\),\s+(\d+)\s+trusted hook dir\(s\)/i,
  );
  if (match) {
    const plugins = Number(match[1]);
    const mcp = Number(match[2]);
    const hooks = Number(match[3]);
    if (plugins === 0 && mcp === 0 && hooks === 0) {
      return "No extra plugins or hooks installed.";
    }
    const parts: string[] = [];
    if (plugins > 0) parts.push(pluralize(plugins, "plugin", "plugins"));
    if (mcp > 0) parts.push(pluralize(mcp, "tool server", "tool servers"));
    if (hooks > 0) parts.push(`${pluralize(hooks, "trusted hook folder", "trusted hook folders")}`);
    return `${parts.join(", ")} active and trusted.`;
  }
  return "Installed plugins and hooks are trusted.";
}

function formatWorktreesSummary(check: DiagnosticCheck): string {
  const match = check.summary.match(/(\d+)\s+active session worktree\(s\)/i);
  if (match) {
    const active = Number(match[1]);
    if (active === 0) {
      return "No active task folders and nothing to clean up.";
    }
    return `${pluralize(active, "active task folder", "active task folders")}, nothing to clean up.`;
  }
  return "All workspace folders are clean.";
}

export const DIAGNOSTIC_CHECK_REGISTRY: Record<string, DiagnosticCheckSpec> = {
  "sqlite-integrity": {
    title: "App Database",
    why: "Stores your chats, projects, and search history locally on this computer.",
    group: "core",
    icon: "database",
    order: 1,
    formatSummary: (check) =>
      check.status === "ok" ? "Chats, projects, and search index are healthy." : check.summary,
  },
  credentials: {
    title: "Accounts & API Keys",
    why: "Keeps your AI provider accounts and API keys stored safely in your system keychain.",
    group: "core",
    icon: "credentials",
    order: 2,
    infoLabel: "Not set up",
    settingsLink: { section: "models", subTab: "accounts", label: "Manage accounts" },
    formatSummary: formatCredentialsSummary,
  },
  "secret-scan": {
    title: "Privacy & Secret Scan",
    why: "Checks your saved chats and memory files to make sure passwords or keys were not saved by mistake.",
    group: "core",
    icon: "privacy",
    order: 3,
    formatSummary: (check) =>
      check.status === "ok"
        ? "No residual secrets detected in chats or memory files."
        : check.summary,
  },
  "storage-footprint": {
    title: "Local Storage",
    why: "Tracks how much disk space Seri uses for chats, saved files, and undo checkpoints.",
    group: "core",
    icon: "storage",
    order: 4,
    formatSummary: formatStorageSummary,
  },
  "browser-cdp": {
    title: "Built-in Browser",
    why: "Lets Seri open web pages and inspect sites when you ask it to browse.",
    group: "tools",
    icon: "browser",
    order: 5,
    settingsLink: { section: "extensions", subTab: "browser", label: "Open Browser settings" },
    formatSummary: formatBrowserSummary,
  },
  "native-terminal": {
    title: "Built-in Terminal",
    why: "Lets Seri run commands and scripts safely inside your project folders.",
    group: "tools",
    icon: "terminal",
    order: 6,
    settingsLink: { section: "extensions", subTab: "terminal", label: "Open Terminal settings" },
    formatSummary: formatTerminalSummary,
  },
  "acp-runtime": {
    title: "Google Antigravity",
    why: "Connects Seri to your local Google Antigravity CLI so you can use its models.",
    group: "tools",
    icon: "antigravity",
    order: 7,
    settingsLink: { section: "models", subTab: "accounts", label: "Manage accounts" },
    formatSummary: formatAntigravitySummary,
  },
  "local-endpoints": {
    title: "Local AI Models",
    why: "Connects to local AI apps like Ollama or LM Studio to run models offline on this computer.",
    group: "tools",
    icon: "local-models",
    order: 8,
    settingsLink: { section: "models", subTab: "accounts", label: "Manage local models" },
    formatSummary: formatLocalEndpointsSummary,
  },
  "lsp-servers": {
    title: "Code Intelligence",
    why: "Helps Seri catch code errors, check types, and navigate symbols in programming projects.",
    group: "tools",
    icon: "code",
    order: 9,
    settingsLink: { section: "extensions", subTab: "lsp", label: "Open Code Intelligence" },
    formatSummary: formatLspSummary,
  },
  "extensions-trust": {
    title: "Plugins & Extensions",
    why: "Verifies that installed plugins, tool servers, and project hooks have been reviewed and trusted.",
    group: "tools",
    icon: "extensions",
    order: 10,
    settingsLink: { section: "extensions", subTab: "hooks", label: "Open Tools" },
    formatSummary: formatExtensionsSummary,
  },
  worktrees: {
    title: "Git Workspaces",
    why: "Manages isolated code folders Seri creates when working on separate tasks at the same time.",
    group: "tools",
    icon: "git",
    order: 11,
    formatSummary: formatWorktreesSummary,
  },
};

function isAttentionStatus(status: DiagnosticStatus): boolean {
  return status === "warn" || status === "fail";
}

function resolveCheck(check: DiagnosticCheck): {
  resolved: ResolvedDiagnosticCheck;
  order: number;
} {
  const spec = DIAGNOSTIC_CHECK_REGISTRY[check.id];
  const needsAttention = isAttentionStatus(check.status);
  const summary = needsAttention ? check.summary : (spec?.formatSummary?.(check) ?? check.summary);

  const baseTone = DIAGNOSTIC_STATUS_META[check.status];
  const tone =
    check.status === "info" && spec?.infoLabel ? { ...baseTone, label: spec.infoLabel } : baseTone;

  return {
    order: spec?.order ?? Number.MAX_SAFE_INTEGER,
    resolved: {
      id: check.id,
      title: spec?.title ?? check.title,
      why: spec?.why ?? "Additional system check reported by Seri.",
      group: spec?.group ?? "tools",
      icon: spec?.icon ?? "system",
      status: check.status,
      tone,
      summary,
      details: check.details,
      actionHint: check.actionHint ?? null,
      settingsLink: spec?.settingsLink,
      needsAttention,
    },
  };
}

function buildOverview(checks: readonly ResolvedDiagnosticCheck[]): DiagnosticsOverview {
  let readyCount = 0;
  let optionalCount = 0;
  let warnCount = 0;
  let failCount = 0;

  for (const check of checks) {
    switch (check.status) {
      case "ok":
        readyCount += 1;
        break;
      case "info":
        optionalCount += 1;
        break;
      case "warn":
        warnCount += 1;
        break;
      case "fail":
        failCount += 1;
        break;
    }
  }

  const attentionCount = warnCount + failCount;

  if (failCount > 0) {
    return {
      state: "issue",
      headline:
        attentionCount === 1 ? "1 issue needs attention" : `${attentionCount} items need attention`,
      description:
        attentionCount === 1
          ? "Review the highlighted item below to restore full functionality."
          : "Review the highlighted items below so Seri can keep running smoothly.",
      readyCount,
      optionalCount,
      attentionCount,
    };
  }

  if (warnCount > 0) {
    return {
      state: "attention",
      headline: warnCount === 1 ? "1 item needs attention" : `${warnCount} items need attention`,
      description:
        warnCount === 1
          ? "Most of Seri is working well, with a quick item to review below."
          : "Most of Seri is working well, with a few items to review below.",
      readyCount,
      optionalCount,
      attentionCount,
    };
  }

  return {
    state: "healthy",
    headline: "Everything looks healthy",
    description: "Your database, privacy checks, and active tools are working normally.",
    readyCount,
    optionalCount,
    attentionCount: 0,
  };
}

export function resolveDiagnosticsView(checks: readonly DiagnosticCheck[]): DiagnosticsViewModel {
  const entries = checks.map((check, index) => ({
    ...resolveCheck(check),
    index,
  }));

  const sortBySpecOrder = (
    a: { order: number; index: number },
    b: { order: number; index: number },
  ) => a.order - b.order || a.index - b.index;

  const attentionChecks = entries
    .filter((entry) => entry.resolved.needsAttention)
    .sort((a, b) => {
      const severityA = a.resolved.status === "fail" ? 0 : 1;
      const severityB = b.resolved.status === "fail" ? 0 : 1;
      return severityA - severityB || sortBySpecOrder(a, b);
    })
    .map((entry) => entry.resolved);

  const coreChecks = entries
    .filter((entry) => !entry.resolved.needsAttention && entry.resolved.group === "core")
    .sort(sortBySpecOrder)
    .map((entry) => entry.resolved);

  const toolChecks = entries
    .filter((entry) => !entry.resolved.needsAttention && entry.resolved.group === "tools")
    .sort(sortBySpecOrder)
    .map((entry) => entry.resolved);

  const allResolved = entries.map((entry) => entry.resolved);

  return {
    overview: buildOverview(allResolved),
    attentionChecks,
    coreChecks,
    toolChecks,
  };
}

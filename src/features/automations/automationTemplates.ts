import type { ScheduleCadenceKind } from "../../bindings/tauri";

export type AutomationTemplateCategory = "research" | "engineering" | "productivity" | "ops";

export interface AutomationTemplate {
  id: string;
  title: string;
  tagline: string;
  category: AutomationTemplateCategory;
  iconKey: string;
  cadenceKind: ScheduleCadenceKind;
  cadenceValue: string;
  allowWebTools: boolean;
  notifyOnlyOnActionable: boolean;
  suggestedReadConnectors: readonly string[];
  suggestedDeliveryConnectors: readonly string[];
  prompt: string;
  quickQuestionLabel?: string;
  quickQuestionPlaceholder?: string;
}

export const AUTOMATION_TEMPLATES: readonly AutomationTemplate[] = [
  {
    id: "morning-news-digest",
    title: "Morning News & AI Brief",
    tagline: "Daily web search summary of topics you follow, ready before work.",
    category: "research",
    iconKey: "web",
    cadenceKind: "cron",
    cadenceValue: "0 8 * * *",
    allowWebTools: true,
    notifyOnlyOnActionable: false,
    suggestedReadConnectors: [],
    suggestedDeliveryConnectors: ["telegram", "whatsapp"],
    prompt:
      "Search the web for the top 5 most important news updates from the last 24 hours on AI models, developer tools, and tech launches. Return a concise bulleted brief with source links.",
    quickQuestionLabel: "Topics to follow",
    quickQuestionPlaceholder: "AI models, developer tools, and tech launches",
  },
  {
    id: "github-pr-watch",
    title: "GitHub PR & Issue Watch",
    tagline: "Spot stalled pull requests, review requests, or urgent issues every morning.",
    category: "engineering",
    iconKey: "github",
    cadenceKind: "cron",
    cadenceValue: "0 9 * * 1-5",
    allowWebTools: false,
    notifyOnlyOnActionable: true,
    suggestedReadConnectors: ["github"],
    suggestedDeliveryConnectors: ["slack", "telegram"],
    prompt:
      "Check open pull requests and new issues assigned to me or awaiting review on GitHub. Highlight anything blocked, failing checks, or waiting more than 24 hours.",
  },
  {
    id: "linear-daily-triage",
    title: "Daily Linear Triage",
    tagline: "Summarize high-priority Linear issues and newly assigned work on weekdays.",
    category: "engineering",
    iconKey: "linear",
    cadenceKind: "cron",
    cadenceValue: "0 9 * * 1-5",
    allowWebTools: false,
    notifyOnlyOnActionable: false,
    suggestedReadConnectors: ["linear"],
    suggestedDeliveryConnectors: ["slack", "telegram"],
    prompt:
      "Review my active and newly created Linear issues. Group them by Urgent/High priority, in-progress blockers, and items needing triage today.",
  },
  {
    id: "sentry-error-watch",
    title: "Hourly Sentry Error Alert",
    tagline: "Stay quiet when healthy; alert immediately if new production errors spike.",
    category: "ops",
    iconKey: "sentry",
    cadenceKind: "interval",
    cadenceValue: "3600",
    allowWebTools: false,
    notifyOnlyOnActionable: true,
    suggestedReadConnectors: ["sentry"],
    suggestedDeliveryConnectors: ["telegram", "slack"],
    prompt:
      "Check Sentry for new unresolved issues or sudden error spikes in the last hour. Only alert me if there is a real regression or elevated error count, with top stack trace context.",
  },
  {
    id: "gmail-calendar-brief",
    title: "Morning Gmail & Calendar Brief",
    tagline: "Get today's meetings and urgent unread emails in one calm morning recap.",
    category: "productivity",
    iconKey: "google-workspace",
    cadenceKind: "cron",
    cadenceValue: "30 8 * * 1-5",
    allowWebTools: false,
    notifyOnlyOnActionable: false,
    suggestedReadConnectors: ["google-workspace"],
    suggestedDeliveryConnectors: ["whatsapp", "telegram"],
    prompt:
      "Summarize my Google Calendar events for today and list the most important unread emails in Gmail that need a reply or action.",
  },
  {
    id: "competitor-web-radar",
    title: "Competitor & Product Radar",
    tagline: "Track competitor launches, pricing changes, or changelog updates automatically.",
    category: "research",
    iconKey: "web",
    cadenceKind: "cron",
    cadenceValue: "0 10 * * 1",
    allowWebTools: true,
    notifyOnlyOnActionable: true,
    suggestedReadConnectors: [],
    suggestedDeliveryConnectors: ["slack", "telegram"],
    prompt:
      "Search the web for new product releases, blog posts, or pricing changes from our main competitors over the past week. Summarize concrete changes with links.",
    quickQuestionLabel: "Companies or products to track",
    quickQuestionPlaceholder: "e.g. Cursor, Linear, Vercel",
  },
  {
    id: "workspace-repo-digest",
    title: "Workspace Codebase Digest",
    tagline: "Read-only morning check of open TODOs, recent changes, and local project health.",
    category: "engineering",
    iconKey: "workspace",
    cadenceKind: "cron",
    cadenceValue: "0 9 * * 1-5",
    allowWebTools: false,
    notifyOnlyOnActionable: false,
    suggestedReadConnectors: [],
    suggestedDeliveryConnectors: [],
    prompt:
      "Inspect the project workspace in read-only mode. Summarize recent git commits, open TODO/FIXME items, and any obvious issues to address today.",
  },
  {
    id: "hourly-changelog-check",
    title: "Hourly Release & Status Check",
    tagline: "Check a site, status page, or release feed hourly and only ping when it changes.",
    category: "ops",
    iconKey: "web",
    cadenceKind: "interval",
    cadenceValue: "3600",
    allowWebTools: true,
    notifyOnlyOnActionable: true,
    suggestedReadConnectors: [],
    suggestedDeliveryConnectors: ["telegram", "discord"],
    prompt:
      "Search the web for any new release announcements or service status incidents affecting our stack in the last hour. Stay quiet if everything is unchanged.",
    quickQuestionLabel: "Service or release feed to watch",
    quickQuestionPlaceholder: "e.g. Rust releases, Cloudflare Status",
  },
];

export const MAGIC_PROMPT_EXAMPLES: readonly string[] = [
  "Every weekday at 9am check my Linear issues and GitHub PRs and send me a summary on Telegram",
  "Every day at 8am search the web for the top AI news and give me a short brief",
  "Check Sentry every hour and alert me on Slack only if new errors spike",
  "Todos los días a las 9am buscá noticias de tecnología y mandame un resumen por WhatsApp",
];

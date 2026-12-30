import type {
  ConnectorAccountView_Serialize,
  ConnectorCategory,
  ConnectorDescriptor_Serialize,
} from "../../bindings/tauri";

export type CatalogShelfFilter =
  | "all"
  | "bridges"
  | "dev"
  | "productivity"
  | "business"
  | "design"
  | "research"
  | "mcp-registry";

export type BuiltinShelfId = Exclude<CatalogShelfFilter, "all" | "mcp-registry">;

export interface ShelfSpec {
  id: BuiltinShelfId | "more";
  title: string;
  description: string;
  categories: readonly ConnectorCategory[];
  searchKeywords: readonly string[];
}

export const SHELF_OVERVIEW_INITIAL = 4;
export const SHELF_CATEGORY_INITIAL = 8;
export const SHELF_PAGE_STEP = 8;
export const SEARCH_SHELF_INITIAL = 12;

export const BUILTIN_SHELVES: readonly ShelfSpec[] = [
  {
    id: "bridges",
    title: "Chat Bridges",
    description:
      "Talk to Seri from Telegram, Slack, Discord, or WhatsApp with live 2-way sync and owner pairing.",
    categories: ["messaging", "team-chat"],
    searchKeywords: ["chat bridges", "messaging", "bridge"],
  },
  {
    id: "dev",
    title: "Developer & Cloud",
    description:
      "Repositories, deployments, databases, observability, edge workers, and product analytics.",
    categories: ["dev-ops"],
    searchKeywords: ["developer", "cloud", "devops"],
  },
  {
    id: "productivity",
    title: "Productivity & Knowledge",
    description:
      "Issues, projects, docs, email, calendars, meeting notes, and cloud files connected to Seri.",
    categories: ["productivity", "issue-tracking", "knowledge"],
    searchKeywords: ["productivity", "knowledge", "project management"],
  },
  {
    id: "business",
    title: "Business & Support",
    description:
      "Payments, CRM pipelines, customer support conversations, scheduling, and workflow hubs.",
    categories: ["business"],
    searchKeywords: ["business", "support"],
  },
  {
    id: "design",
    title: "Design & Creative",
    description: "Design files, brand kits, collaborative whiteboards, and visual CMS sites.",
    categories: ["design"],
    searchKeywords: ["design", "creative"],
  },
  {
    id: "research",
    title: "Research & Docs",
    description:
      "Live library documentation, web crawling, structured extraction, and deep semantic search.",
    categories: ["research"],
    searchKeywords: ["research"],
  },
];

export const KNOWN_CATEGORIES = new Set<ConnectorCategory>(
  BUILTIN_SHELVES.flatMap((shelf) => shelf.categories),
);

export const CATALOG_FILTER_OPTIONS: readonly { id: CatalogShelfFilter; label: string }[] = [
  { id: "all", label: "All categories" },
  ...BUILTIN_SHELVES.map((shelf) => ({
    id: shelf.id as CatalogShelfFilter,
    label: shelf.title,
  })),
  { id: "mcp-registry", label: "Community MCP Registry" },
];

const CONNECTOR_SEARCH_ALIASES: Readonly<Record<string, readonly string[]>> = {
  whatsapp: ["wsp", "wpp", "chat", "mobile", "mensajes", "whatsapp"],
  telegram: ["tg", "bot", "chat", "mensajes"],
  slack: ["chat", "channels", "canales", "messages", "mensajes", "team"],
  discord: ["chat", "servers", "channels", "canales", "messages", "mensajes"],
  github: ["pr", "prs", "pull requests", "repos", "actions", "issues", "code", "git"],
  gitlab: ["mr", "mrs", "merge requests", "pipelines", "repos", "git"],
  sentry: ["errors", "errores", "exceptions", "stack traces", "bugs", "crashes", "alerts"],
  linear: ["issues", "tickets", "sprints", "roadmap", "tasks", "tareas"],
  vercel: ["deploy", "deployments", "hosting", "preview", "logs", "domains", "edge"],
  cloudflare: ["workers", "dns", "r2", "d1", "kv", "edge", "cdn", "pages"],
  notion: ["docs", "wiki", "notes", "notas", "pages", "knowledge", "documentos"],
  "google-workspace": [
    "gmail",
    "google calendar",
    "calendar",
    "calendario",
    "drive",
    "docs",
    "sheets",
    "email",
    "correo",
  ],
  atlassian: ["jira", "confluence", "tickets", "wiki", "issues"],
  stripe: ["payments", "billing", "mrr", "invoices", "subscriptions", "pagos", "facturas"],
  hubspot: ["crm", "contacts", "deals", "leads", "sales", "ventas"],
  intercom: ["support", "tickets", "customers", "helpdesk", "soporte"],
  zapier: ["zaps", "workflows", "automate", "apps", "webhooks"],
  calendly: ["meetings", "bookings", "schedule", "appointments", "reuniones", "citas"],
  asana: ["tasks", "projects", "milestones", "tareas"],
  clickup: ["tasks", "sprints", "lists", "tareas"],
  monday: ["monday.com", "boards", "workflows", "tableros"],
  airtable: ["bases", "tables", "spreadsheet", "database", "crm"],
  todoist: ["tasks", "todo", "to-do", "checklist", "tareas"],
  granola: ["meetings", "transcripts", "notes", "reuniones", "notas"],
  dropbox: ["files", "cloud storage", "folders", "archivos"],
  box: ["files", "enterprise storage", "documents", "archivos"],
  figma: ["design", "frames", "components", "tokens", "ui", "diseño"],
  canva: ["design", "presentations", "decks", "brand", "graphics", "diseño"],
  miro: ["whiteboard", "diagrams", "sticky notes", "roadmap", "diagramas"],
  webflow: ["cms", "website", "landing page", "publish", "web"],
  neon: ["postgres", "postgresql", "database", "branches", "sql", "db"],
  supabase: ["postgres", "postgresql", "database", "auth", "sql", "db"],
  netlify: ["deploy", "hosting", "sites", "functions"],
  render: ["deploy", "hosting", "services", "logs", "backend"],
  datadog: ["logs", "metrics", "apm", "traces", "monitors", "incidents"],
  honeycomb: ["observability", "traces", "telemetry", "slo"],
  posthog: ["analytics", "funnels", "flags", "experiments", "metricas"],
  context7: ["docs", "documentation", "libraries", "sdk"],
  firecrawl: ["scrape", "scraping", "crawl", "markdown", "extract"],
  exa: ["search", "research", "neural search", "companies", "web", "buscar"],
  calcom: ["cal.com", "calendar", "bookings", "schedule", "meetings", "reuniones", "citas"],
  paypal: ["payments", "invoices", "disputes", "billing", "pagos", "facturas"],
  square: ["pos", "payments", "orders", "catalog", "commerce", "pagos", "ventas"],
  klaviyo: ["email", "marketing", "campaigns", "flows", "segments", "newsletter"],
  mailchimp: ["email", "marketing", "audiences", "campaigns", "newsletter", "correo"],
  framer: ["website", "design", "landing page", "cms", "sites", "diseño", "web"],
  elevenlabs: ["voice", "tts", "audio", "speech", "sound effects", "voz", "agents"],
  mux: ["video", "streaming", "live stream", "playback", "media", "encoding"],
  railway: ["deploy", "deployments", "hosting", "services", "logs", "backend", "paas"],
  clerk: ["auth", "authentication", "users", "organizations", "login", "usuarios"],
  resend: ["email", "transactional", "smtp", "domains", "mail", "correo"],
  upstash: ["redis", "qstash", "queues", "vector", "cache", "serverless"],
  grafana: ["metrics", "prometheus", "loki", "logs", "dashboards", "alerts", "observability"],
  digitalocean: ["droplets", "cloud", "vps", "app platform", "hosting", "infra"],
  prisma: ["orm", "postgres", "postgresql", "database", "schema", "migrations", "db"],
  turso: ["sqlite", "libsql", "edge", "database", "sql", "db"],
  planetscale: ["mysql", "vitess", "postgres", "database", "branches", "sql", "db"],
  convex: ["backend", "realtime", "database", "functions", "serverless", "db"],
  mongodb: ["atlas", "nosql", "document", "database", "collections", "db"],
  sanity: ["cms", "groq", "content", "headless", "studio", "schemas"],
  amplitude: ["analytics", "funnels", "cohorts", "charts", "product", "metricas"],
  mixpanel: ["analytics", "funnels", "retention", "events", "product", "metricas"],
  huggingface: ["hf", "ml", "models", "datasets", "papers", "spaces", "ai", "ia"],
  tavily: ["search", "web search", "research", "extract", "crawl", "buscar"],
  deepwiki: ["wiki", "github", "repo", "architecture", "docs", "codebase", "documentation"],
};

export function shelfIdForCategory(category: ConnectorCategory): BuiltinShelfId | "more" {
  for (const shelf of BUILTIN_SHELVES) {
    if (shelf.categories.includes(category)) {
      return shelf.id;
    }
  }
  return "more";
}

function matchesCatalogToken(
  descriptor: ConnectorDescriptor_Serialize,
  token: string,
  shelf: ShelfSpec | undefined,
): boolean {
  if (
    descriptor.displayName.toLowerCase().includes(token) ||
    descriptor.id.toLowerCase().includes(token) ||
    descriptor.tagline.toLowerCase().includes(token) ||
    descriptor.category.toLowerCase().includes(token)
  ) {
    return true;
  }
  const aliases = CONNECTOR_SEARCH_ALIASES[descriptor.id];
  if (aliases?.some((alias) => alias.includes(token))) {
    return true;
  }
  if (
    shelf &&
    (shelf.title.toLowerCase().includes(token) ||
      shelf.searchKeywords.some((kw) => kw.includes(token)))
  ) {
    return true;
  }
  return false;
}

export function matchesCatalogQuery(
  descriptor: ConnectorDescriptor_Serialize,
  normalizedQuery: string,
): boolean {
  const trimmed = normalizedQuery.trim().toLowerCase();
  if (!trimmed) return true;
  const shelf = BUILTIN_SHELVES.find((s) => s.categories.includes(descriptor.category));
  if (matchesCatalogToken(descriptor, trimmed, shelf)) {
    return true;
  }
  const tokens = trimmed.split(/\s+/).filter(Boolean);
  if (tokens.length <= 1) return false;
  return tokens.every((token) => matchesCatalogToken(descriptor, token, shelf));
}

export function matchesMcpServerQuery(
  server: { name: string; displayTarget: string; transportKind: string },
  normalizedQuery: string,
): boolean {
  const trimmed = normalizedQuery.trim().toLowerCase();
  if (!trimmed) return true;
  const haystack =
    `${server.name} ${server.displayTarget} ${server.transportKind} mcp custom`.toLowerCase();
  return trimmed
    .split(/\s+/)
    .filter(Boolean)
    .every((token) => haystack.includes(token));
}

export function sortDescriptorsForShelf(
  items: readonly ConnectorDescriptor_Serialize[],
  accountsByConnector: ReadonlyMap<string, readonly ConnectorAccountView_Serialize[]>,
): ConnectorDescriptor_Serialize[] {
  const connected: ConnectorDescriptor_Serialize[] = [];
  const unconnected: ConnectorDescriptor_Serialize[] = [];
  for (const item of items) {
    if ((accountsByConnector.get(item.id)?.length ?? 0) > 0) {
      connected.push(item);
    } else {
      unconnected.push(item);
    }
  }
  return [...connected, ...unconnected];
}

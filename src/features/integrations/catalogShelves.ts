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
  whatsapp: ["wsp", "wpp", "chat", "mobile"],
  telegram: ["tg", "bot", "chat"],
  github: ["pr", "prs", "pull requests", "repos", "actions"],
  gitlab: ["mr", "mrs", "merge requests", "pipelines", "repos"],
  "google-workspace": ["gmail", "google calendar", "calendar", "drive", "docs", "sheets", "email"],
  atlassian: ["jira", "confluence", "tickets", "wiki"],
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
  figma: ["design", "frames", "components", "tokens", "ui"],
  canva: ["design", "presentations", "decks", "brand", "graphics"],
  miro: ["whiteboard", "diagrams", "sticky notes", "roadmap"],
  webflow: ["cms", "website", "landing page", "publish"],
  neon: ["postgres", "postgresql", "database", "branches", "sql"],
  supabase: ["postgres", "postgresql", "database", "auth", "sql"],
  netlify: ["deploy", "hosting", "sites", "functions"],
  render: ["deploy", "hosting", "services", "logs", "backend"],
  datadog: ["logs", "metrics", "apm", "traces", "monitors", "incidents"],
  honeycomb: ["observability", "traces", "telemetry", "slo"],
  posthog: ["analytics", "funnels", "flags", "experiments"],
  context7: ["docs", "documentation", "libraries", "sdk"],
  firecrawl: ["scrape", "scraping", "crawl", "markdown", "extract"],
  exa: ["search", "research", "neural search", "companies", "web"],
};

export function shelfIdForCategory(category: ConnectorCategory): BuiltinShelfId | "more" {
  for (const shelf of BUILTIN_SHELVES) {
    if (shelf.categories.includes(category)) {
      return shelf.id;
    }
  }
  return "more";
}

export function matchesCatalogQuery(
  descriptor: ConnectorDescriptor_Serialize,
  normalizedQuery: string,
): boolean {
  if (!normalizedQuery) return true;
  if (
    descriptor.displayName.toLowerCase().includes(normalizedQuery) ||
    descriptor.id.toLowerCase().includes(normalizedQuery) ||
    descriptor.tagline.toLowerCase().includes(normalizedQuery) ||
    descriptor.category.toLowerCase().includes(normalizedQuery)
  ) {
    return true;
  }
  const aliases = CONNECTOR_SEARCH_ALIASES[descriptor.id];
  if (aliases?.some((alias) => alias.includes(normalizedQuery))) {
    return true;
  }
  const shelf = BUILTIN_SHELVES.find((s) => s.categories.includes(descriptor.category));
  if (
    shelf &&
    (shelf.title.toLowerCase().includes(normalizedQuery) ||
      shelf.searchKeywords.some((kw) => kw.includes(normalizedQuery)))
  ) {
    return true;
  }
  return false;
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

import type {
  ConnectorAccountView_Serialize,
  ConnectorCategory,
  ConnectorDescriptor_Serialize,
} from "../../bindings/tauri";

export type CatalogShelfFilter =
  | "all"
  | "bridges"
  | "finance"
  | "business"
  | "productivity"
  | "design"
  | "dev"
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
    id: "productivity",
    title: "Productivity & Knowledge",
    description:
      "Issues, projects, docs, contracts, forms, HR, meeting notes, email, calendars, and cloud files.",
    categories: ["productivity", "issue-tracking", "knowledge"],
    searchKeywords: ["productivity", "knowledge", "project management", "admin", "administrativo"],
  },
  {
    id: "finance",
    title: "Finance & Billing",
    description:
      "Payments, ERP accounting, ARCA/AFIP e-invoicing, corporate spend, banking, SaaS billing, and payroll.",
    categories: ["finance"],
    searchKeywords: [
      "finance",
      "finanzas",
      "billing",
      "accounting",
      "contabilidad",
      "facturacion",
      "payments",
      "pagos",
      "payroll",
      "banking",
    ],
  },
  {
    id: "business",
    title: "Business, Sales & Support",
    description:
      "CRM pipelines, e-commerce stores, customer support, SEO, email marketing, scheduling, and automations.",
    categories: ["business"],
    searchKeywords: [
      "business",
      "sales",
      "ventas",
      "crm",
      "support",
      "soporte",
      "marketing",
      "ecommerce",
    ],
  },
  {
    id: "design",
    title: "Product & Design",
    description:
      "Design files, roadmaps, UX research, diagrams, brand kits, media assets, and visual CMS sites.",
    categories: ["design"],
    searchKeywords: ["product", "producto", "design", "diseño", "creative", "ux", "diagrams"],
  },
  {
    id: "dev",
    title: "Developer & Cloud",
    description:
      "Repositories, deployments, databases, incidents, security, feature flags, CI/CD, observability, and analytics.",
    categories: ["dev-ops"],
    searchKeywords: ["developer", "cloud", "devops", "engineering", "tech"],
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
  // Finance & Billing
  lapyme: [
    "la pyme",
    "lapymear",
    "erp",
    "arca",
    "afip",
    "facturacion",
    "facturas",
    "contabilidad",
    "stock",
    "inventario",
    "ventas",
    "cuentas corrientes",
    "argentina",
    "pyme",
    "finanzas",
  ],
  mercadopago: [
    "mercado pago",
    "mp",
    "pagos",
    "payments",
    "cobros",
    "latam",
    "argentina",
    "brasil",
    "mexico",
    "checkout",
    "finanzas",
  ],
  wise: [
    "transferwise",
    "fx",
    "currency",
    "transfers",
    "banking",
    "banco",
    "transferencias",
    "divisas",
    "multimoneda",
    "finanzas",
  ],
  mercury: [
    "bank",
    "banking",
    "banco",
    "treasury",
    "tesoreria",
    "cash flow",
    "cards",
    "accounting",
    "finanzas",
  ],
  ramp: [
    "spend",
    "expenses",
    "gastos",
    "corporate cards",
    "tarjetas",
    "bills",
    "vendors",
    "reimbursements",
    "finanzas",
  ],
  holded: [
    "erp",
    "accounting",
    "contabilidad",
    "invoicing",
    "facturacion",
    "facturas",
    "treasury",
    "espana",
    "finanzas",
  ],
  expensify: [
    "expenses",
    "gastos",
    "receipts",
    "recibos",
    "viaticos",
    "reimbursements",
    "reembolsos",
    "finanzas",
  ],
  paddle: [
    "billing",
    "mor",
    "merchant of record",
    "subscriptions",
    "saas",
    "invoices",
    "payments",
    "pagos",
    "finanzas",
  ],
  polar: [
    "billing",
    "mor",
    "merchant of record",
    "subscriptions",
    "checkout",
    "saas",
    "payments",
    "pagos",
    "finanzas",
  ],
  revenuecat: [
    "iap",
    "subscriptions",
    "mobile",
    "ios",
    "android",
    "paywalls",
    "mrr",
    "app store",
    "finanzas",
  ],
  mollie: ["payments", "pagos", "europe", "europa", "sepa", "refunds", "orders", "finanzas"],
  airwallex: [
    "treasury",
    "tesoreria",
    "fx",
    "global accounts",
    "cards",
    "payments",
    "multimoneda",
    "finanzas",
  ],
  orb: [
    "usage billing",
    "metering",
    "invoices",
    "subscriptions",
    "saas",
    "facturacion",
    "finanzas",
  ],
  chartmogul: ["mrr", "arr", "churn", "ltv", "saas", "revenue", "subscriptions", "finanzas"],
  baremetrics: ["mrr", "arr", "churn", "saas", "revenue", "forecast", "subscriptions", "finanzas"],
  gusto: ["payroll", "nomina", "sueldos", "hr", "rrhh", "contractors", "benefits", "finanzas"],
  remote: ["eor", "payroll", "nomina", "global hr", "rrhh", "contractors", "hiring", "finanzas"],
  plaid: ["fintech", "banking", "open banking", "link", "transactions", "finanzas"],
  deel: [
    "eor",
    "payroll",
    "nomina",
    "salaries",
    "sueldos",
    "hiring cost",
    "calculator",
    "rrhh",
    "finanzas",
  ],
  // Business, Sales & Support
  tiendanube: [
    "nuvemshop",
    "ecommerce",
    "e-commerce",
    "tienda",
    "store",
    "productos",
    "pedidos",
    "orders",
    "stock",
    "cupones",
    "latam",
    "argentina",
    "ventas",
  ],
  pipedrive: ["crm", "sales", "ventas", "deals", "pipelines", "leads", "contacts", "comercial"],
  attio: ["crm", "sales", "ventas", "deals", "contacts", "companies", "lists", "comercial"],
  close: ["crm", "sales", "ventas", "inside sales", "leads", "calls", "opportunities", "comercial"],
  apollo: [
    "prospecting",
    "prospeccion",
    "b2b",
    "leads",
    "outbound",
    "enrichment",
    "sequences",
    "ventas",
  ],
  clay: ["gtm", "enrichment", "prospecting", "outbound", "leads", "data", "ventas"],
  helpscout: ["help scout", "support", "soporte", "tickets", "mailbox", "helpdesk", "customers"],
  brevo: ["sendinblue", "email", "marketing", "campaigns", "campanas", "newsletter", "crm"],
  customerio: ["customer.io", "lifecycle", "email", "marketing", "segments", "campaigns"],
  ahrefs: ["seo", "backlinks", "keywords", "serp", "traffic", "marketing", "organic"],
  semrush: ["seo", "keywords", "traffic", "competitors", "marketing", "ads", "organic"],
  make: [
    "integromat",
    "automation",
    "automatizacion",
    "workflows",
    "scenarios",
    "no-code",
    "nocode",
  ],
  // Productivity, Admin & Knowledge
  pandadoc: [
    "proposals",
    "propuestas",
    "contracts",
    "contratos",
    "esign",
    "firma electronica",
    "legal",
    "sales",
    "admin",
  ],
  trello: ["kanban", "boards", "tableros", "cards", "tarjetas", "tasks", "tareas", "projects"],
  coda: ["docs", "documentos", "tables", "tablas", "wiki", "workflows", "knowledge"],
  tally: ["forms", "formularios", "surveys", "encuestas", "responses", "admin"],
  jotform: ["forms", "formularios", "approvals", "aprobaciones", "submissions", "admin"],
  fireflies: ["meetings", "reuniones", "transcripts", "transcripciones", "notes", "notas", "audio"],
  "read-ai": ["read ai", "meetings", "reuniones", "transcripts", "recaps", "notes", "notas"],
  basecamp: ["projects", "proyectos", "todos", "tareas", "messages", "team"],
  bamboohr: ["hr", "rrhh", "people", "directory", "time off", "vacaciones", "empleados", "admin"],
  shortcut: ["clubhouse", "stories", "epics", "sprints", "issues", "tickets", "agile"],
  // Product & Design
  productboard: [
    "product",
    "producto",
    "roadmap",
    "features",
    "feedback",
    "insights",
    "prioritization",
  ],
  dovetail: [
    "ux",
    "research",
    "user interviews",
    "entrevistas",
    "insights",
    "product",
    "producto",
    "diseño",
  ],
  lucid: [
    "lucidchart",
    "lucidspark",
    "diagrams",
    "diagramas",
    "flowcharts",
    "architecture",
    "whiteboard",
  ],
  whimsical: [
    "flowcharts",
    "wireframes",
    "mind maps",
    "diagrams",
    "diagramas",
    "product",
    "diseño",
  ],
  wix: ["website", "sitio web", "store", "tienda", "cms", "landing page", "web"],
  contentful: ["cms", "headless", "content", "contenido", "entries", "locales", "publishing"],
  cloudinary: ["media", "images", "imagenes", "video", "assets", "dam", "cdn", "diseño"],
  // Developer & Cloud
  incidentio: ["incident.io", "incidents", "incidentes", "on-call", "alerts", "postmortems", "sre"],
  launchdarkly: ["feature flags", "flags", "rollouts", "targeting", "experiments", "releases"],
  snyk: ["security", "seguridad", "vulnerabilities", "cve", "dependencies", "code scan"],
  axiom: ["logs", "apl", "events", "observability", "traces", "telemetry"],
  betterstack: ["better stack", "uptime", "logs", "incidents", "status page", "monitoring"],
  newrelic: ["new relic", "apm", "nrql", "metrics", "traces", "alerts", "observability"],
  circleci: ["ci", "cd", "pipelines", "builds", "tests", "workflows", "devops"],
  buildkite: ["ci", "cd", "pipelines", "builds", "agents", "tests", "devops"],
  algolia: ["search", "busqueda", "indices", "relevance", "ranking", "analytics"],
  jam: ["bugs", "qa", "replays", "console", "network", "screenshots", "product", "tickets"],
  hex: ["notebooks", "sql", "analytics", "bi", "data", "dashboards", "python", "datos"],
  flyio: ["fly.io", "machines", "deploy", "edge", "containers", "hosting", "infra"],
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

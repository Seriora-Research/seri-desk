import { Link2 } from "lucide-react";

export const CUSTOM_MCP_CONNECTOR_PREFIX = "mcp:";

export function isCustomMcpConnectorId(connectorId: string): boolean {
  return connectorId.startsWith(CUSTOM_MCP_CONNECTOR_PREFIX);
}

export function parseCustomMcpName(connectorId: string): string | null {
  if (!connectorId.startsWith(CUSTOM_MCP_CONNECTOR_PREFIX)) {
    return null;
  }
  const name = connectorId.slice(CUSTOM_MCP_CONNECTOR_PREFIX.length).trim();
  return name.length > 0 ? name : null;
}

const BUILTIN_CONNECTOR_LABELS: Readonly<Record<string, string>> = {
  telegram: "Telegram",
  slack: "Slack",
  discord: "Discord",
  whatsapp: "WhatsApp",
  linear: "Linear",
  github: "GitHub",
  sentry: "Sentry",
  supabase: "Supabase",
  "google-workspace": "Google Workspace",
  vercel: "Vercel",
  notion: "Notion",
  figma: "Figma",
  cloudflare: "Cloudflare",
  posthog: "PostHog",
  atlassian: "Atlassian",
  stripe: "Stripe",
  hubspot: "HubSpot",
  intercom: "Intercom",
  canva: "Canva",
  asana: "Asana",
  zapier: "Zapier",
  airtable: "Airtable",
  clickup: "ClickUp",
  monday: "monday.com",
  todoist: "Todoist",
  calendly: "Calendly",
  granola: "Granola",
  dropbox: "Dropbox",
  box: "Box",
  miro: "Miro",
  neon: "Neon",
  netlify: "Netlify",
  render: "Render",
  gitlab: "GitLab",
  webflow: "Webflow",
  datadog: "Datadog",
  honeycomb: "Honeycomb",
  context7: "Context7",
  firecrawl: "Firecrawl",
  exa: "Exa",
  calcom: "Cal.com",
  paypal: "PayPal",
  square: "Square",
  klaviyo: "Klaviyo",
  mailchimp: "Mailchimp",
  framer: "Framer",
  elevenlabs: "ElevenLabs",
  mux: "Mux",
  railway: "Railway",
  clerk: "Clerk",
  resend: "Resend",
  upstash: "Upstash",
  grafana: "Grafana",
  digitalocean: "DigitalOcean",
  prisma: "Prisma",
  turso: "Turso",
  planetscale: "PlanetScale",
  convex: "Convex",
  mongodb: "MongoDB Atlas",
  sanity: "Sanity",
  amplitude: "Amplitude",
  mixpanel: "Mixpanel",
  huggingface: "Hugging Face",
  tavily: "Tavily",
  deepwiki: "DeepWiki",
  lapyme: "La Pyme",
  mercadopago: "Mercado Pago",
  wise: "Wise",
  holded: "Holded",
  paddle: "Paddle",
  orb: "Orb",
  chartmogul: "ChartMogul",
  baremetrics: "Baremetrics",
  remote: "Remote",
  plaid: "Plaid",
  mercury: "Mercury",
  ramp: "Ramp",
  expensify: "Expensify",
  polar: "Polar",
  revenuecat: "RevenueCat",
  mollie: "Mollie",
  airwallex: "Airwallex",
  gusto: "Gusto",
  deel: "Deel",
  tiendanube: "Tiendanube",
  attio: "Attio",
  clay: "Clay",
  helpscout: "Help Scout",
  brevo: "Brevo",
  customerio: "Customer.io",
  ahrefs: "Ahrefs",
  semrush: "Semrush",
  make: "Make",
  pipedrive: "Pipedrive",
  close: "Close",
  apollo: "Apollo.io",
  pandadoc: "PandaDoc",
  trello: "Trello",
  coda: "Coda",
  tally: "Tally",
  jotform: "Jotform",
  fireflies: "Fireflies.ai",
  "read-ai": "Read AI",
  basecamp: "Basecamp",
  bamboohr: "BambooHR",
  shortcut: "Shortcut",
  productboard: "Productboard",
  lucid: "Lucid",
  whimsical: "Whimsical",
  wix: "Wix",
  contentful: "Contentful",
  cloudinary: "Cloudinary",
  dovetail: "Dovetail",
  incidentio: "incident.io",
  launchdarkly: "LaunchDarkly",
  snyk: "Snyk",
  axiom: "Axiom",
  betterstack: "Better Stack",
  newrelic: "New Relic",
  circleci: "CircleCI",
  buildkite: "Buildkite",
  algolia: "Algolia",
  jam: "Jam",
  hex: "Hex",
  flyio: "Fly.io",
};

export function formatIntegrationDisplayName(
  connectorId: string,
  descriptors?: readonly { id: string; displayName: string }[],
): string {
  const customMcp = parseCustomMcpName(connectorId);
  if (customMcp) {
    return customMcp;
  }
  return (
    descriptors?.find((d) => d.id === connectorId)?.displayName ??
    BUILTIN_CONNECTOR_LABELS[connectorId] ??
    connectorId
  );
}

export interface ConnectorBrandTheme {
  fg: string;
  tint: string;
}

const DEFAULT_BRAND_THEME: ConnectorBrandTheme = {
  fg: "var(--ds-text-secondary)",
  tint: "var(--ds-bg-recessed)",
};

const CUSTOM_MCP_BRAND_THEME: ConnectorBrandTheme = {
  fg: "#14B8A6",
  tint: "rgba(20, 184, 166, 0.14)",
};

export const CONNECTOR_BRAND_THEMES: Readonly<Record<string, ConnectorBrandTheme>> = {
  telegram: { fg: "#38BDF8", tint: "rgba(56, 189, 248, 0.14)" },
  slack: { fg: "#E879F9", tint: "rgba(232, 121, 249, 0.14)" },
  discord: { fg: "#818CF8", tint: "rgba(129, 140, 248, 0.14)" },
  whatsapp: { fg: "#4ADE80", tint: "rgba(74, 222, 128, 0.14)" },
  linear: { fg: "#818CF8", tint: "rgba(129, 140, 248, 0.14)" },
  github: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  sentry: { fg: "#C084FC", tint: "rgba(192, 132, 252, 0.14)" },
  supabase: { fg: "#34D399", tint: "rgba(52, 211, 153, 0.14)" },
  "google-workspace": { fg: "#F87171", tint: "rgba(248, 113, 113, 0.14)" },
  vercel: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  notion: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  figma: { fg: "#FB7185", tint: "rgba(251, 113, 133, 0.14)" },
  cloudflare: { fg: "#FB923C", tint: "rgba(251, 146, 60, 0.14)" },
  posthog: { fg: "#60A5FA", tint: "rgba(96, 165, 250, 0.14)" },
  atlassian: { fg: "#60A5FA", tint: "rgba(96, 165, 250, 0.14)" },
  stripe: { fg: "#818CF8", tint: "rgba(99, 91, 255, 0.16)" },
  hubspot: { fg: "#FB923C", tint: "rgba(255, 122, 89, 0.15)" },
  intercom: { fg: "#60A5FA", tint: "rgba(59, 130, 246, 0.15)" },
  canva: { fg: "#22D3EE", tint: "rgba(34, 211, 238, 0.14)" },
  asana: { fg: "#FB7185", tint: "rgba(240, 106, 106, 0.15)" },
  zapier: { fg: "#F97316", tint: "rgba(249, 115, 22, 0.15)" },
  airtable: { fg: "#FBBF24", tint: "rgba(251, 191, 36, 0.14)" },
  clickup: { fg: "#A78BFA", tint: "rgba(167, 139, 250, 0.15)" },
  monday: { fg: "#F43F5E", tint: "rgba(244, 63, 94, 0.14)" },
  todoist: { fg: "#F87171", tint: "rgba(228, 67, 50, 0.15)" },
  calendly: { fg: "#38BDF8", tint: "rgba(0, 107, 255, 0.15)" },
  granola: { fg: "#4ADE80", tint: "rgba(74, 222, 128, 0.14)" },
  dropbox: { fg: "#60A5FA", tint: "rgba(0, 97, 255, 0.15)" },
  box: { fg: "#38BDF8", tint: "rgba(0, 97, 213, 0.15)" },
  miro: { fg: "#FACC15", tint: "rgba(250, 204, 21, 0.15)" },
  neon: { fg: "#34D399", tint: "rgba(0, 229, 153, 0.14)" },
  netlify: { fg: "#2DD4BF", tint: "rgba(45, 212, 191, 0.14)" },
  render: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  gitlab: { fg: "#FB923C", tint: "rgba(252, 109, 38, 0.15)" },
  webflow: { fg: "#60A5FA", tint: "rgba(20, 110, 245, 0.15)" },
  datadog: { fg: "#C084FC", tint: "rgba(168, 85, 247, 0.15)" },
  honeycomb: { fg: "#FBBF24", tint: "rgba(245, 158, 11, 0.15)" },
  context7: { fg: "#34D399", tint: "rgba(52, 211, 153, 0.14)" },
  firecrawl: { fg: "#FB923C", tint: "rgba(251, 146, 60, 0.15)" },
  exa: { fg: "#818CF8", tint: "rgba(99, 102, 241, 0.15)" },
  calcom: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  paypal: { fg: "#38BDF8", tint: "rgba(0, 112, 186, 0.16)" },
  square: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  klaviyo: { fg: "#4ADE80", tint: "rgba(74, 222, 128, 0.14)" },
  mailchimp: { fg: "#FACC15", tint: "rgba(250, 204, 21, 0.15)" },
  framer: { fg: "#38BDF8", tint: "rgba(0, 153, 255, 0.15)" },
  elevenlabs: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  mux: { fg: "#FB7185", tint: "rgba(251, 113, 133, 0.15)" },
  railway: { fg: "#C084FC", tint: "rgba(192, 132, 252, 0.15)" },
  clerk: { fg: "#818CF8", tint: "rgba(108, 71, 255, 0.16)" },
  resend: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  upstash: { fg: "#34D399", tint: "rgba(0, 233, 163, 0.14)" },
  grafana: { fg: "#FB923C", tint: "rgba(244, 104, 0, 0.15)" },
  digitalocean: { fg: "#38BDF8", tint: "rgba(0, 128, 255, 0.15)" },
  prisma: { fg: "#2DD4BF", tint: "rgba(45, 212, 191, 0.15)" },
  turso: { fg: "#2DD4BF", tint: "rgba(79, 248, 210, 0.14)" },
  planetscale: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  convex: { fg: "#FB923C", tint: "rgba(238, 52, 47, 0.15)" },
  mongodb: { fg: "#4ADE80", tint: "rgba(0, 237, 100, 0.14)" },
  sanity: { fg: "#F87171", tint: "rgba(240, 62, 47, 0.15)" },
  amplitude: { fg: "#60A5FA", tint: "rgba(30, 97, 240, 0.15)" },
  mixpanel: { fg: "#A78BFA", tint: "rgba(120, 86, 255, 0.15)" },
  huggingface: { fg: "#FBBF24", tint: "rgba(255, 210, 30, 0.16)" },
  tavily: { fg: "#38BDF8", tint: "rgba(56, 189, 248, 0.15)" },
  deepwiki: { fg: "#22D3EE", tint: "rgba(34, 211, 238, 0.15)" },
  lapyme: { fg: "#38BDF8", tint: "rgba(56, 189, 248, 0.15)" },
  mercadopago: { fg: "#38BDF8", tint: "rgba(0, 177, 234, 0.16)" },
  wise: { fg: "#22C55E", tint: "rgba(34, 197, 94, 0.14)" },
  holded: { fg: "#FB7185", tint: "rgba(251, 113, 133, 0.15)" },
  paddle: { fg: "#EAB308", tint: "rgba(234, 179, 8, 0.15)" },
  orb: { fg: "#A78BFA", tint: "rgba(167, 139, 250, 0.15)" },
  chartmogul: { fg: "#38BDF8", tint: "rgba(56, 189, 248, 0.15)" },
  baremetrics: { fg: "#60A5FA", tint: "rgba(96, 165, 250, 0.15)" },
  remote: { fg: "#818CF8", tint: "rgba(129, 140, 248, 0.15)" },
  plaid: { fg: "#22D3EE", tint: "rgba(34, 211, 238, 0.15)" },
  mercury: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  ramp: { fg: "#EAB308", tint: "rgba(234, 179, 8, 0.15)" },
  expensify: { fg: "#4ADE80", tint: "rgba(74, 222, 128, 0.15)" },
  polar: { fg: "#38BDF8", tint: "rgba(56, 189, 248, 0.15)" },
  revenuecat: { fg: "#F87171", tint: "rgba(248, 113, 113, 0.15)" },
  mollie: { fg: "#60A5FA", tint: "rgba(96, 165, 250, 0.15)" },
  airwallex: { fg: "#FB7185", tint: "rgba(251, 113, 133, 0.15)" },
  gusto: { fg: "#FB7185", tint: "rgba(244, 93, 72, 0.15)" },
  deel: { fg: "#60A5FA", tint: "rgba(96, 165, 250, 0.15)" },
  tiendanube: { fg: "#38BDF8", tint: "rgba(56, 189, 248, 0.15)" },
  attio: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  clay: { fg: "#F472B6", tint: "rgba(244, 114, 182, 0.15)" },
  helpscout: { fg: "#38BDF8", tint: "rgba(18, 146, 238, 0.15)" },
  brevo: { fg: "#34D399", tint: "rgba(11, 153, 110, 0.16)" },
  customerio: { fg: "#4ADE80", tint: "rgba(74, 222, 128, 0.15)" },
  ahrefs: { fg: "#FB923C", tint: "rgba(251, 146, 60, 0.15)" },
  semrush: { fg: "#F97316", tint: "rgba(255, 100, 45, 0.16)" },
  make: { fg: "#C084FC", tint: "rgba(168, 85, 247, 0.15)" },
  pipedrive: { fg: "#4ADE80", tint: "rgba(38, 182, 92, 0.16)" },
  close: { fg: "#60A5FA", tint: "rgba(96, 165, 250, 0.15)" },
  apollo: { fg: "#FACC15", tint: "rgba(250, 204, 21, 0.15)" },
  pandadoc: { fg: "#4ADE80", tint: "rgba(71, 185, 114, 0.16)" },
  trello: { fg: "#38BDF8", tint: "rgba(0, 121, 191, 0.16)" },
  coda: { fg: "#FB7185", tint: "rgba(244, 106, 84, 0.15)" },
  tally: { fg: "#F472B6", tint: "rgba(244, 114, 182, 0.15)" },
  jotform: { fg: "#FB923C", tint: "rgba(255, 97, 0, 0.15)" },
  fireflies: { fg: "#A78BFA", tint: "rgba(167, 139, 250, 0.15)" },
  "read-ai": { fg: "#38BDF8", tint: "rgba(56, 189, 248, 0.15)" },
  basecamp: { fg: "#4ADE80", tint: "rgba(29, 179, 89, 0.16)" },
  bamboohr: { fg: "#4ADE80", tint: "rgba(115, 196, 29, 0.16)" },
  shortcut: { fg: "#818CF8", tint: "rgba(129, 140, 248, 0.15)" },
  productboard: { fg: "#60A5FA", tint: "rgba(59, 130, 246, 0.15)" },
  lucid: { fg: "#FB923C", tint: "rgba(249, 115, 22, 0.15)" },
  whimsical: { fg: "#C084FC", tint: "rgba(168, 85, 247, 0.15)" },
  wix: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  contentful: { fg: "#38BDF8", tint: "rgba(56, 189, 248, 0.15)" },
  cloudinary: { fg: "#60A5FA", tint: "rgba(52, 72, 197, 0.18)" },
  dovetail: { fg: "#A78BFA", tint: "rgba(167, 139, 250, 0.15)" },
  incidentio: { fg: "#F97316", tint: "rgba(249, 115, 22, 0.15)" },
  launchdarkly: { fg: "#60A5FA", tint: "rgba(64, 91, 255, 0.16)" },
  snyk: { fg: "#A78BFA", tint: "rgba(124, 58, 237, 0.16)" },
  axiom: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  betterstack: { fg: "#818CF8", tint: "rgba(129, 140, 248, 0.15)" },
  newrelic: { fg: "#2DD4BF", tint: "rgba(28, 231, 131, 0.15)" },
  circleci: { fg: "var(--ds-text-primary)", tint: "var(--ds-bg-hover)" },
  buildkite: { fg: "#34D399", tint: "rgba(20, 204, 128, 0.15)" },
  algolia: { fg: "#60A5FA", tint: "rgba(0, 61, 255, 0.16)" },
  jam: { fg: "#F472B6", tint: "rgba(244, 114, 182, 0.15)" },
  hex: { fg: "#F472B6", tint: "rgba(244, 114, 182, 0.15)" },
  flyio: { fg: "#A78BFA", tint: "rgba(167, 139, 250, 0.15)" },
};

export function getConnectorBrandTheme(iconKey: string): ConnectorBrandTheme {
  if (iconKey === "mcp-custom" || isCustomMcpConnectorId(iconKey)) {
    return CUSTOM_MCP_BRAND_THEME;
  }
  return CONNECTOR_BRAND_THEMES[iconKey] ?? DEFAULT_BRAND_THEME;
}

export function McpServerGlyph({ className = "h-4 w-4" }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.9"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className={className}
    >
      <circle cx="12" cy="5.5" r="2.2" />
      <circle cx="6" cy="17" r="2.2" />
      <circle cx="18" cy="17" r="2.2" />
      <path d="M10.8 7.5 7.2 15M13.2 7.5 16.8 15M8.2 17h7.6" />
    </svg>
  );
}

interface ConnectorIconProps {
  iconKey: string;
  className?: string;
  variant?: "mono" | "brand";
}

function renderBrandSvg(iconKey: string, className: string) {
  if (iconKey === "mcp-custom" || isCustomMcpConnectorId(iconKey)) {
    return <McpServerGlyph className={className} />;
  }
  switch (iconKey) {
    case "telegram":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M21.2 4.2 2.9 11.3c-1.2.5-1.2 1.2-.2 1.5l4.7 1.5 10.9-6.9c.5-.3 1-.1.6.2L10 15.6l-.3 4.8c.5 0 .7-.2 1-.5l2.3-2.2 4.8 3.5c.9.5 1.5.2 1.7-.8l3.1-14.6c.3-1.3-.5-1.9-1.4-1.6Z" />
        </svg>
      );
    case "slack":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.3"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <line x1="4" y1="9" x2="20" y2="9" />
          <line x1="4" y1="15" x2="20" y2="15" />
          <line x1="10" y1="3" x2="8" y2="21" />
          <line x1="16" y1="3" x2="14" y2="21" />
        </svg>
      );
    case "discord":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M20.3 4.4A19.7 19.7 0 0 0 15.4 3l-.6 1.2a18.2 18.2 0 0 0-5.6 0L8.6 3a19.7 19.7 0 0 0-4.9 1.4C.6 9-.2 13.5.2 18a19.9 19.9 0 0 0 6 3l1.3-2.1c-.7-.3-1.4-.6-2-1 .2-.1.3-.3.5-.4a14 14 0 0 0 12 0l.5.4c-.6.4-1.3.7-2 1l1.3 2.1a19.9 19.9 0 0 0 6-3c.5-5.2-.8-9.7-3.5-13.6ZM8.3 15.3c-1.2 0-2.1-1.1-2.1-2.4s.9-2.4 2.1-2.4 2.1 1.1 2.1 2.4c0 1.3-.9 2.4-2.1 2.4Zm7.4 0c-1.2 0-2.1-1.1-2.1-2.4s.9-2.4 2.1-2.4 2.1 1.1 2.1 2.4c0 1.3-.9 2.4-2.1 2.4Z" />
        </svg>
      );
    case "whatsapp":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12 2a10 10 0 0 0-8.6 15.1L2 22l5-1.3A10 10 0 1 0 12 2Zm5.5 14.1c-.2.6-1.3 1.2-1.8 1.3-.5.1-1.1.1-1.8-.1a14 14 0 0 1-5.8-3.8c-1.4-1.6-2-3.2-2.2-3.9-.2-.7 0-1.6.5-2.1.4-.4.9-.5 1.2-.5h.8c.3 0 .6.1.8.6.3.7 1 2.3 1.1 2.5.1.2.1.4 0 .7-.2.3-.4.5-.6.8-.2.2-.4.4-.2.8.2.4 1 1.6 2.1 2.6 1.4 1.3 2.6 1.7 3 1.9.4.2.6.1.9-.1.2-.3 1-1.2 1.3-1.6.3-.4.5-.3.9-.2.4.1 2.3 1.1 2.7 1.3.4.2.6.3.7.5.1.2.1 1.1-.1 1.7Z" />
        </svg>
      );
    case "linear":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="9" />
          <path d="M4.5 14.5 9.5 19.5M3.5 10.5 13.5 20.5M6 7 17 18" />
        </svg>
      );
    case "github":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12 2a10 10 0 0 0-3.2 19.5c.5.1.7-.2.7-.5v-1.8c-2.8.6-3.4-1.2-3.4-1.2-.5-1.1-1.1-1.4-1.1-1.4-.9-.6.1-.6.1-.6 1 .1 1.5 1 1.5 1 .9 1.5 2.3 1.1 2.9.8.1-.6.3-1.1.6-1.3-2.2-.2-4.6-1.1-4.6-5 0-1.1.4-2 1-2.7-.1-.2-.4-1.3.1-2.6 0 0 .8-.3 2.8 1a9.6 9.6 0 0 1 5 0c2-1.3 2.8-1 2.8-1 .5 1.3.2 2.4.1 2.6.6.7 1 1.6 1 2.7 0 3.9-2.4 4.8-4.6 5 .4.3.7.9.7 1.9V21c0 .3.2.6.7.5A10 10 0 0 0 12 2Z" />
        </svg>
      );
    case "sentry":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 4 3 19h5a8 8 0 0 0-2-5.3" />
          <path d="M12 4l9 15h-4a12 12 0 0 0-5-10" />
        </svg>
      );
    case "supabase":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M13.5 2 4 14h7.5L10.5 22 20 10h-7.5L13.5 2Z" />
        </svg>
      );
    case "google-workspace":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="3" y="5" width="18" height="14" rx="2" />
          <path d="m3 7 9 6 9-6" />
        </svg>
      );
    case "vercel":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12 4 22 20H2L12 4Z" />
        </svg>
      );
    case "notion":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M5 4.5 16.5 3.5l2.5 2v14.5l-12 1-2-2V4.5Zm3 4v8h1.8v-5.1l4.4 5.1H16v-8h-1.8v5l-4.3-5H8Z" />
        </svg>
      );
    case "figma":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          aria-hidden="true"
          className={className}
        >
          <circle cx="14.5" cy="12" r="2.5" />
          <path d="M9.5 15a2.5 2.5 0 1 0 2.5 2.5V15H9.5ZM12 4v5h2.5a2.5 2.5 0 0 0 0-5H12ZM9.5 4a2.5 2.5 0 0 0 0 5H12V4H9.5ZM9.5 9.5a2.5 2.5 0 0 0 0 5H12v-5H9.5Z" />
        </svg>
      );
    case "cloudflare":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M17.5 18H7a4 4 0 0 1-.6-7.9A5.5 5.5 0 0 1 17 10.6a3.7 3.7 0 0 1 .5 7.4Z" />
        </svg>
      );
    case "posthog":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.3"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M5 18v-5M10 18V9M15 18v-8M20 18V6" />
        </svg>
      );
    case "atlassian":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M8.5 11.4c-.4-.5-1.1-.4-1.4.2L3 19.5c-.2.5.1 1 .7 1h5.6c.4 0 .7-.2.8-.6 1.2-2.7.5-6.6-1.6-8.5Zm4.1-7.8c-1.8 2.8-2 6.5-.4 9.7l3.2 6.6c.2.4.5.6.9.6h5c.5 0 .9-.6.6-1L13.9 3.6c-.3-.6-1-.6-1.3 0Z" />
        </svg>
      );
    case "stripe":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M13.3 9.7c-1.6-.6-2.4-1-2.4-1.7 0-.6.5-1 1.5-1 1.3 0 2.7.5 3.8 1.1l.9-3.1A8.8 8.8 0 0 0 12.6 4C9.2 4 7 5.8 7 8.4c0 2.6 1.9 3.7 4.4 4.6 1.7.6 2.3 1.1 2.3 1.8 0 .7-.6 1.2-1.8 1.2-1.4 0-3-.6-4.3-1.4l-.9 3.2c1.2.7 3 1.2 4.9 1.2 3.6 0 6-1.7 6-4.5 0-2.6-1.7-3.8-4.3-4.8Z" />
        </svg>
      );
    case "hubspot":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="13.5" cy="12" r="3.8" />
          <circle cx="13.5" cy="4.5" r="1.5" fill="currentColor" />
          <circle cx="6" cy="17.5" r="1.8" fill="currentColor" />
          <circle cx="19.5" cy="16.5" r="1.3" fill="currentColor" />
          <path d="M13.5 6v2.2M10.4 14.3 7.4 16.4M16.8 14l1.7 1.4" />
        </svg>
      );
    case "intercom":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="3.5" y="3.5" width="17" height="17" rx="4" />
          <path d="M8 8.5v4.5M10.7 7.5v6M13.3 7.5v6M16 8.5v4.5M7.5 16c1.5 1.3 7.5 1.3 9 0" />
        </svg>
      );
    case "canva":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="9" />
          <path d="M15.3 9.2a4.3 4.3 0 1 0 .2 5.6" />
        </svg>
      );
    case "asana":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <circle cx="12" cy="7" r="3.4" />
          <circle cx="6.8" cy="16.2" r="3.4" />
          <circle cx="17.2" cy="16.2" r="3.4" />
        </svg>
      );
    case "zapier":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.4"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3.5v17M3.5 12h17M6 6l12 12M18 6 6 18" />
        </svg>
      );
    case "airtable":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12 3.5 3.5 7.4 12 11.2l8.5-3.8L12 3.5Zm-9 6v7.6l8 3.4v-7.5L3 9.5Zm18 0-8 3.5v7.5l8-3.4V9.5Z" />
        </svg>
      );
    case "clickup":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.4"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="m5.5 11.5 6.5-6 6.5 6" />
          <path d="M5.5 16.2c2.2 2.4 10.8 2.4 13 0" />
        </svg>
      );
    case "monday":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <rect x="4" y="8" width="4" height="10" rx="2" transform="rotate(-22 6 13)" />
          <rect x="10.2" y="8" width="4" height="10" rx="2" transform="rotate(-22 12.2 13)" />
          <circle cx="18.5" cy="15.8" r="2.4" />
        </svg>
      );
    case "todoist":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="3.5" y="3.5" width="17" height="17" rx="3.5" />
          <path d="m7 9.5 3.2 2 6.8-4.2M7 14l3.2 2 6.8-4.2" />
        </svg>
      );
    case "calendly":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="3.5" y="4.5" width="17" height="16" rx="3" />
          <path d="M8 2.8v3.4M16 2.8v3.4M3.5 9.5h17" />
          <path d="M14.2 13a2.6 2.6 0 1 0 0 3.6" />
        </svg>
      );
    case "granola":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M5 12a7 7 0 0 1 14 0v4.5a3.5 3.5 0 0 1-3.5 3.5h-7A3.5 3.5 0 0 1 5 16.5V12Z" />
          <path d="M9 12.5h6M9 15.8h4" />
        </svg>
      );
    case "dropbox":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M7.5 3.5 2 7l5.5 3.5L12 7 7.5 3.5Zm9 0L12 7l4.5 3.5L22 7l-5.5-3.5ZM2 14l5.5 3.5L12 14l-4.5-3.5L2 14Zm14.5-3.5L12 14l4.5 3.5L22 14l-5.5-3.5ZM12 15.4 7.5 18.8 12 21.5l4.5-2.7L12 15.4Z" />
        </svg>
      );
    case "box":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3 4 7.5v9L12 21l8-4.5v-9L12 3Z" />
          <path d="M4 7.5 12 12l8-4.5M12 12v9" />
        </svg>
      );
    case "miro":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M4 19V5h3.2l2.3 5.2L11.8 5H15l2.2 5.2L19.4 5H21v14h-3v-7.2L15.8 19h-2.4l-2.2-7.2L9 19H6.8L4 19Z" />
        </svg>
      );
    case "neon":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="4" y="4" width="16" height="16" rx="3.5" />
          <path d="M8.5 16V8l7 8V8" />
        </svg>
      );
    case "netlify":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3 21 12l-9 9-9-9 9-9Z" />
          <path d="m8 12 4-4 4 4-4 4-4-4Z" />
        </svg>
      );
    case "render":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12 3a9 9 0 1 0 9 9h-6a3 3 0 0 1-3 3v6a9 9 0 0 1 0-18Z" />
        </svg>
      );
    case "gitlab":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="m21.6 13.3-1.1-3.4-2.2-6.7c-.2-.5-.9-.5-1.1 0L15 9.9H9L6.8 3.2c-.2-.5-.9-.5-1.1 0L3.5 9.9l-1.1 3.4c-.2.5 0 1.1.4 1.4L12 21.3l9.2-6.6c.4-.3.6-.9.4-1.4Z" />
        </svg>
      );
    case "webflow":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M21 6.5 16.8 18h-3.6l-1.8-5.4L9.2 18H5.6L2.5 6.5h3.4l1.7 6.8 2.4-6.8h3.1l1.8 6.8 2.5-6.8H21Z" />
        </svg>
      );
    case "datadog":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M3.5 13h3.2l2.3-5.5 3.6 9 2.4-5.5h5.5" />
          <rect x="3.5" y="4" width="17" height="16" rx="3" />
        </svg>
      );
    case "honeycomb":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="m12 3.5 4.2 2.4v4.8L12 13.1 7.8 10.7V5.9L12 3.5Z" />
          <path d="m7.8 10.7 4.2 2.4v4.8l-4.2 2.4-4.2-2.4v-4.8l4.2-2.4Z" />
          <path d="m16.2 10.7 4.2 2.4v4.8l-4.2 2.4-4.2-2.4v-4.8l4.2-2.4Z" />
        </svg>
      );
    case "context7":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="3.5" y="4" width="17" height="16" rx="3" />
          <path d="M8 9h8l-4.2 7" />
        </svg>
      );
    case "firecrawl":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12.6 2.8c.4 3.1-1.9 4.7-2.8 6.4-.8 1.5-.2 2.9.8 3.6-.1-1.2.6-2.3 1.7-2.8.2 2 1.8 2.9 1.8 5a4.6 4.6 0 0 1-4.6 4.7c-2.8 0-5-2.1-5-5.1 0-3.3 2.5-6.4 4.3-8.6.9-1.1 2.2-2.3 3.8-3.2Zm3.9 5.5c1.6 1.6 3 4 3 6.6A7.3 7.3 0 0 1 12 22a7.5 7.5 0 0 1-7.5-7.4c0-1.1.2-2.2.6-3.1-.1 2.5 1.4 4.8 4 5.4a3.2 3.2 0 0 0 4-3.1c0-1.7-1.2-2.9-1.2-4.6 0-1 .3-1.8.8-2.5 1.3.4 2.7 1 3.8 1.6Z" />
        </svg>
      );
    case "exa":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="11" cy="11" r="6.5" />
          <path d="m16 16 4.5 4.5M8.5 11h5M11 8.5v5" />
        </svg>
      );
    case "calcom":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="3.5" y="4.5" width="17" height="16" rx="3" />
          <path d="M8 2.8v3.4M16 2.8v3.4M3.5 9.5h17M8.5 14.5h3M14.5 14.5h1.5" />
        </svg>
      );
    case "paypal":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M7.2 20H4.5l2.7-15.5h6.1c3 0 4.8 1.5 4.4 4.2-.4 2.9-2.5 4.5-5.6 4.5H9.6L8.4 20H7.2Zm3.1-9.4h1.9c1.5 0 2.5-.6 2.7-1.9.2-1.1-.5-1.7-1.9-1.7h-2l-.7 3.6Z" />
        </svg>
      );
    case "square":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          aria-hidden="true"
          className={className}
        >
          <rect x="3.5" y="3.5" width="17" height="17" rx="3.5" />
          <rect x="9" y="9" width="6" height="6" rx="1" fill="currentColor" />
        </svg>
      );
    case "klaviyo":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M3.5 6.5h17l-4.2 5.5 4.2 5.5h-17v-11Z" />
        </svg>
      );
    case "mailchimp":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="3.5" y="5.5" width="17" height="13" rx="2.5" />
          <path d="m4 7 8 5.5L20 7" />
        </svg>
      );
    case "framer":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M5 3.5h14v5.5h-7L5 3.5Zm0 5.5h7l7 5.5H5V9Zm0 5.5h7V21l-7-6.5Z" />
        </svg>
      );
    case "elevenlabs":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <rect x="7.5" y="4" width="3.2" height="16" rx="1" />
          <rect x="13.3" y="4" width="3.2" height="16" rx="1" />
        </svg>
      );
    case "mux":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M4 18V6h3l4.2 6.2L15.4 6H18l2 12h-2.8l-1-6.5-3.4 5h-1.6l-3.4-5-1 6.5H4Z" />
        </svg>
      );
    case "railway":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8.5" />
          <path d="M6.5 14h11M8 10.5h7.5a2 2 0 0 1 2 2V14H6.5v-1.5a2 2 0 0 1 1.5-2ZM8.5 17h7" />
        </svg>
      );
    case "clerk":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="3" fill="currentColor" />
          <path d="M17.5 6.5a7.8 7.8 0 1 0 0 11" />
        </svg>
      );
    case "resend":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M6 19V5h6.5a4 4 0 0 1 0 8H6" />
          <path d="m12.5 13 5.5 6" />
        </svg>
      );
    case "upstash":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M5 17a7 7 0 0 1 14 0" />
          <path d="M8.5 17a3.5 3.5 0 0 1 7 0" />
          <path d="M12 7V4" />
        </svg>
      );
    case "grafana":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8.5" />
          <path d="M12 7.5v4.5l3 2" />
          <path d="M8.5 15.5c1.5 1.2 5.5 1.2 7 0" />
        </svg>
      );
    case "digitalocean":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.4"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 4.5a7.5 7.5 0 1 1-7.5 7.5" />
          <rect x="7" y="13" width="3.5" height="3.5" rx="0.5" fill="currentColor" stroke="none" />
          <rect
            x="4"
            y="16.5"
            width="2.5"
            height="2.5"
            rx="0.4"
            fill="currentColor"
            stroke="none"
          />
        </svg>
      );
    case "prisma":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3 4.5 17.5 9.5 21 19.5 18 12 3Z" />
          <path d="M12 3 9.5 21" />
        </svg>
      );
    case "turso":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <ellipse cx="12" cy="6.5" rx="7" ry="3" />
          <path d="M5 6.5v11c0 1.7 3.1 3 7 3s7-1.3 7-3v-11" />
          <path d="M5 12c0 1.7 3.1 3 7 3s7-1.3 7-3" />
        </svg>
      );
    case "planetscale":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8.5" />
          <path d="m6.5 17.5 11-11" />
          <path d="M13 18.5 18.5 13" />
        </svg>
      );
    case "convex":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3.5a8.5 8.5 0 0 0-7.4 12.7" />
          <path d="M19.4 7.8A8.5 8.5 0 0 1 12 20.5" />
          <path d="M5.5 17.5A8.5 8.5 0 0 1 18.5 6.5" />
        </svg>
      );
    case "mongodb":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12.3 2.5C9.2 6.2 7.2 9.4 7.2 13c0 3 1.7 5.4 4.1 6.6l.7 1.9.7-1.9c2.4-1.2 4.1-3.6 4.1-6.6 0-3.6-2-6.8-4.5-10.5Zm-.3 15.1V8.5l.8 9.1h-.8Z" />
        </svg>
      );
    case "sanity":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.3"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M16.5 8c-.6-1.8-2.3-2.8-4.4-2.8-2.5 0-4.3 1.3-4.3 3.2 0 1.8 1.5 2.7 4.2 3.3 2.8.6 4.5 1.5 4.5 3.6 0 2.2-2 3.5-4.7 3.5-2.3 0-4.1-1-4.8-2.8" />
        </svg>
      );
    case "amplitude":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M3.5 15.5h3l2.2-6 3.1 8 2.8-10 2.4 8h3.5" />
        </svg>
      );
    case "mixpanel":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <circle cx="6.5" cy="12" r="3" />
          <circle cx="13.2" cy="12" r="2.2" />
          <circle cx="18.6" cy="12" r="1.5" />
        </svg>
      );
    case "huggingface":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8.5" />
          <circle cx="9.2" cy="10" r="1" fill="currentColor" />
          <circle cx="14.8" cy="10" r="1" fill="currentColor" />
          <path d="M8.5 14c1 1.6 6 1.6 7 0" />
        </svg>
      );
    case "tavily":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8.5" />
          <path d="M8 9h8M12 9v8" />
        </svg>
      );
    case "deepwiki":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M4.5 5.5A2.5 2.5 0 0 1 7 3h12.5v16.5H7a2.5 2.5 0 0 0-2.5 2.5V5.5Z" />
          <path d="M8.5 8h7M8.5 11.5h5" />
        </svg>
      );
    case "lapyme":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="4" y="3.5" width="16" height="17" rx="2.5" />
          <path d="M8 8.5h8M8 12.5h5M8 16.5h8" />
          <circle cx="15.8" cy="12.5" r="1.2" fill="currentColor" stroke="none" />
        </svg>
      );
    case "mercadopago":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <ellipse cx="12" cy="12" rx="9" ry="6.5" />
          <path d="M6.5 12c1.8-2 3.8-2 5.5 0s3.7 2 5.5 0" />
        </svg>
      );
    case "wise":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M7.5 4h11l-3.4 4.8L18 12H10.5l-1.3 2h7.3l-5.5 6H7.2l4.4-5.2H6.5l3.5-4.4L7.5 4Z" />
        </svg>
      );
    case "holded":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.4"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M6.5 5v14M17.5 5v14M6.5 12h11" />
        </svg>
      );
    case "paddle":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M7 19.5V4.5h6a4.5 4.5 0 0 1 0 9H7" />
        </svg>
      );
    case "orb":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8.5" />
          <circle cx="12" cy="12" r="4.2" />
          <circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none" />
        </svg>
      );
    case "chartmogul":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M4 17.5 9 11l4 3.5L20 6.5" />
          <path d="M15.5 6.5H20V11" />
        </svg>
      );
    case "baremetrics":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M5 19v-5M10 19v-9M15 19v-6.5M20 19V7" />
          <path d="M4 11.5 9.5 7l5 3 5.5-5" />
        </svg>
      );
    case "remote":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8.5" />
          <ellipse cx="12" cy="12" rx="3.8" ry="8.5" />
          <path d="M4 12h16" />
        </svg>
      );
    case "plaid":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="4" y="4" width="6.5" height="6.5" rx="1" />
          <rect x="13.5" y="4" width="6.5" height="6.5" rx="1" />
          <rect x="4" y="13.5" width="6.5" height="6.5" rx="1" />
          <rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1" />
        </svg>
      );
    case "mercury":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8" />
          <circle cx="12" cy="12" r="3.2" />
          <path d="M12 4v4.8M12 15.2V20" />
        </svg>
      );
    case "ramp":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M18.5 5H13c-.8 5.2-3.4 8.5-8.5 9.8V19h14V5Z" />
        </svg>
      );
    case "expensify":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M6 3.5h12v17l-2.5-1.8L13 20.5 11 18.7 8.5 20.5 6 18.7V3.5Z" />
          <path d="M9.5 8.5h5M9.5 12h4M9.5 15.5h5" />
        </svg>
      );
    case "polar":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8.5" />
          <ellipse cx="12" cy="12" rx="4" ry="8.5" transform="rotate(28 12 12)" />
        </svg>
      );
    case "revenuecat":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M5 10 6.5 4.5 10 7.5h4l3.5-3L19 10v4.5a6.5 6.5 0 0 1-14 0V10Z" />
          <circle cx="9.5" cy="12.5" r="1" fill="currentColor" stroke="none" />
          <circle cx="14.5" cy="12.5" r="1" fill="currentColor" stroke="none" />
        </svg>
      );
    case "mollie":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.3"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M4.5 17V9.5a3 3 0 0 1 6 0V17m0-7.5a3 3 0 0 1 6 0V17" />
          <circle cx="19.5" cy="16" r="1.4" fill="currentColor" stroke="none" />
        </svg>
      );
    case "airwallex":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M4 17.5 10.5 6l4.5 8 5-7.5" />
          <path d="M7.5 14h6.5" />
        </svg>
      );
    case "gusto":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M18.5 8.5A7.5 7.5 0 1 0 19.5 13h-7" />
        </svg>
      );
    case "deel":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.3"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="10.5" cy="14" r="4.5" />
          <path d="M15 4.5v14" />
          <circle cx="19" cy="17.5" r="1.4" fill="currentColor" stroke="none" />
        </svg>
      );
    case "tiendanube":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M7.5 16.5a4.5 4.5 0 1 1 2.2-8.4c1.2.7 2.2 2 3.3 3.4 1.1 1.4 2.1 2.7 3.3 3.4a4.5 4.5 0 1 0 0-7.8c-1.2.7-2.2 2-3.3 3.4-1.1 1.4-2.1 2.7-3.3 3.4a4.5 4.5 0 0 1-2.2 2.6Z" />
        </svg>
      );
    case "attio":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12 4 4.5 19.5h4.2l1.6-3.5h3.4l1.6 3.5h4.2L12 4Zm-1.2 9 1.2-2.8 1.2 2.8h-2.4Z" />
        </svg>
      );
    case "clay":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3.5 20 8l-8 4.5L4 8l8-4.5Z" />
          <path d="M4 12.5 12 17l8-4.5M4 16.5 12 21l8-4.5" />
        </svg>
      );
    case "helpscout":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.4"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M6.5 14 14 6.5M9.5 17l7.5-7.5M14 17.5l3.5-3.5" />
        </svg>
      );
    case "brevo":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M7 4.5h6a3.5 3.5 0 0 1 0 7H7V4.5Zm0 7h7a4 4 0 0 1 0 8H7v-8Z" />
        </svg>
      );
    case "customerio":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M16.5 7.5A6.8 6.8 0 1 0 16.5 16.5" />
          <circle cx="17.5" cy="12" r="2.2" fill="currentColor" stroke="none" />
        </svg>
      );
    case "ahrefs":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M5.5 19 12 4.5 18.5 19M8 14h8" />
        </svg>
      );
    case "semrush":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="14.5" cy="12" r="5.5" />
          <path d="M4 9.5h5M3.5 12.5h5.5M5 15.5h4.5" />
        </svg>
      );
    case "make":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <rect x="4" y="6" width="3.8" height="12" rx="1.2" transform="rotate(-14 5.9 12)" />
          <rect x="10.2" y="6" width="3.8" height="12" rx="1.2" transform="rotate(-14 12.1 12)" />
          <rect x="16.4" y="6" width="3.8" height="12" rx="1.2" transform="rotate(-14 18.3 12)" />
        </svg>
      );
    case "pipedrive":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.3"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12.5" cy="10" r="4.5" />
          <path d="M8 10v9.5" />
        </svg>
      );
    case "close":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="9.2" cy="12" r="4.8" />
          <circle cx="14.8" cy="12" r="4.8" />
        </svg>
      );
    case "apollo":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="4.2" />
          <path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M18.4 5.6l-2.1 2.1M7.7 16.3l-2.1 2.1" />
        </svg>
      );
    case "pandadoc":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M6 3.5h8.5L19 8v12.5H6V3.5Z" />
          <path d="m9.5 14 2 2 4-4.5" />
        </svg>
      );
    case "trello":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          aria-hidden="true"
          className={className}
        >
          <rect x="3.5" y="3.5" width="17" height="17" rx="3" />
          <rect x="7" y="7" width="3.8" height="9.5" rx="1" fill="currentColor" stroke="none" />
          <rect x="13.2" y="7" width="3.8" height="6" rx="1" fill="currentColor" stroke="none" />
        </svg>
      );
    case "coda":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M6 4h11v4.5a3.5 3.5 0 0 0 0 7V20H6V4Z" />
        </svg>
      );
    case "tally":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.3"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M6 6h12M12 6v13M7.5 19h9" />
        </svg>
      );
    case "jotform":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="m14.5 4.5 5 5-9.5 9.5H5v-5l9.5-9.5Z" />
          <path d="m12 7 5 5" />
        </svg>
      );
    case "fireflies":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M5 12v3M9 8v8M13 5v14M17 9v6M20.5 11v2" />
        </svg>
      );
    case "read-ai":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="4" y="4" width="16" height="16" rx="3.5" />
          <path d="M8 9h8M8 12.5h6M8 16h4" />
        </svg>
      );
    case "basecamp":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M3.5 17.5C4.5 10.5 8 5.5 12 5.5s7.5 5 8.5 12H3.5Z" />
          <path d="m8.5 14 2.5-2.5 2 2 2.5-3" />
        </svg>
      );
    case "bamboohr":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 4v16" />
          <path d="M12 9c2.8-2.5 5.5-2 6.5-1.5-.5 2.5-2.8 4-6.5 3.5" />
          <path d="M12 13.5c-2.8-2.2-5.5-1.8-6.5-1.2.5 2.4 2.8 3.7 6.5 3.2" />
        </svg>
      );
    case "shortcut":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="4" y="6" width="11" height="4.5" rx="1.5" />
          <rect x="9" y="13.5" width="11" height="4.5" rx="1.5" />
        </svg>
      );
    case "productboard":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12 3.5 20 8l-8 4.5L4 8l8-4.5Zm-8 8.3 8 4.5 8-4.5v4.2l-8 4.5-8-4.5v-4.2Z" />
        </svg>
      );
    case "lucid":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M6 4h4.5v11.5H19V20H6V4Z" />
        </svg>
      );
    case "whimsical":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="4" y="4.5" width="6" height="5" rx="1.2" />
          <rect x="14" y="4.5" width="6" height="5" rx="1.2" />
          <rect x="9" y="14.5" width="6" height="5" rx="1.2" />
          <path d="M7 9.5V12h10V9.5M12 12v2.5" />
        </svg>
      );
    case "wix":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="m3.5 7.5 3.2 9 3.3-6.5 3.3 6.5 3.2-9" />
          <path d="M20 7.5v9" />
        </svg>
      );
    case "contentful":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M16.5 7.5a6.5 6.5 0 1 0 0 9" />
          <circle cx="16.8" cy="7.2" r="2" fill="currentColor" stroke="none" />
          <circle cx="16.8" cy="16.8" r="2" fill="currentColor" stroke="none" />
        </svg>
      );
    case "cloudinary":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M7 18h10.5a3.5 3.5 0 0 0 .4-7 5 5 0 0 0-9.7-1.4A4 4 0 0 0 7 18Z" />
          <path d="M12 16v-5m0 0-2 2m2-2 2 2" />
        </svg>
      );
    case "dovetail":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M4.5 5.5 11.5 9v6l-7 3.5v-13Zm15 0-7 3.5v6l7 3.5v-13Z" />
        </svg>
      );
    case "incidentio":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="12" r="8.5" />
          <path d="M12 8v5" />
          <circle cx="12" cy="16.2" r="1.2" fill="currentColor" stroke="none" />
        </svg>
      );
    case "launchdarkly":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M6 4.5v15" />
          <path d="M6 5.5h11l-2.8 4.2L17 14H6" />
        </svg>
      );
    case "snyk":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3.5 5 6.5v5.5c0 4.5 3 7.5 7 8.5 4-1 7-4 7-8.5V6.5l-7-3Z" />
          <path d="m9 12 2 2 4-4" />
        </svg>
      );
    case "axiom":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M12 3.5 4 19.5h3.8l4.2-8.6 4.2 8.6H20L12 3.5Z" />
        </svg>
      );
    case "betterstack":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M4.5 7.5h15M4.5 12h15M4.5 16.5h10" />
          <circle cx="18.5" cy="16.5" r="1.5" fill="currentColor" stroke="none" />
        </svg>
      );
    case "newrelic":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3.5 19.5 7.8v8.4L12 20.5l-7.5-4.3V7.8L12 3.5Z" />
          <path d="M12 12v8.5M12 12 19.5 7.8M12 12 4.5 7.8" />
        </svg>
      );
    case "circleci":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.2"
          strokeLinecap="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M4.2 9.5a8.5 8.5 0 1 1 0 5" />
          <circle cx="12" cy="12" r="2.6" fill="currentColor" stroke="none" />
        </svg>
      );
    case "buildkite":
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
          <path d="M3.5 7 9.5 10v7l-6-3V7Zm6 3 6-3 5 2.5-5 2.5v5l-6-3v-4Z" />
        </svg>
      );
    case "algolia":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <circle cx="12" cy="13" r="7.5" />
          <path d="M10 3.5h4M12 13l3.5-3.5" />
        </svg>
      );
    case "jam":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <rect x="4" y="4.5" width="16" height="15" rx="3.5" />
          <path d="m10.5 9.2 4.5 2.8-4.5 2.8V9.2Z" fill="currentColor" stroke="none" />
        </svg>
      );
    case "hex":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3.5 19.5 7.8v8.4L12 20.5l-7.5-4.3V7.8L12 3.5Z" />
          <path d="M12 7.5 16 9.8v4.4L12 16.5l-4-2.3V9.8L12 7.5Z" />
        </svg>
      );
    case "flyio":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 3.5c4.2 0 7.5 3.1 7.5 7.2 0 3.8-3.4 6.5-7.5 9.8-4.1-3.3-7.5-6-7.5-9.8 0-4.1 3.3-7.2 7.5-7.2Z" />
          <circle cx="12" cy="10.5" r="2.2" />
        </svg>
      );
    default:
      return <Link2 className={className} strokeWidth={1.6} />;
  }
}

export function ConnectorIcon({
  iconKey,
  className = "h-4 w-4",
  variant = "mono",
}: ConnectorIconProps) {
  if (variant === "brand") {
    const theme = getConnectorBrandTheme(iconKey);
    return (
      <span
        className="inline-flex shrink-0 items-center justify-center"
        style={{ color: theme.fg }}
      >
        {renderBrandSvg(iconKey, className)}
      </span>
    );
  }
  return renderBrandSvg(iconKey, className);
}

export function SeriThreadGlyph({ className = "h-3.5 w-3.5" }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      aria-hidden="true"
      className={className}
    >
      <path d="M6 16a6 6 0 0 1 12 0" />
      <path d="M3 16h18" />
    </svg>
  );
}

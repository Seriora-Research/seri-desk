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

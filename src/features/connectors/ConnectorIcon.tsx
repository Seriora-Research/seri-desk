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
  telegram: {
    fg: "#38BDF8",
    tint: "rgba(56, 189, 248, 0.14)",
  },
  slack: {
    fg: "#E879F9",
    tint: "rgba(232, 121, 249, 0.14)",
  },
  discord: {
    fg: "#818CF8",
    tint: "rgba(129, 140, 248, 0.14)",
  },
  whatsapp: {
    fg: "#4ADE80",
    tint: "rgba(74, 222, 128, 0.14)",
  },
  linear: {
    fg: "#818CF8",
    tint: "rgba(129, 140, 248, 0.14)",
  },
  github: {
    fg: "var(--ds-text-primary)",
    tint: "var(--ds-bg-hover)",
  },
  sentry: {
    fg: "#C084FC",
    tint: "rgba(192, 132, 252, 0.14)",
  },
  supabase: {
    fg: "#34D399",
    tint: "rgba(52, 211, 153, 0.14)",
  },
  "google-workspace": {
    fg: "#F87171",
    tint: "rgba(248, 113, 113, 0.14)",
  },
  vercel: {
    fg: "var(--ds-text-primary)",
    tint: "var(--ds-bg-hover)",
  },
  notion: {
    fg: "var(--ds-text-primary)",
    tint: "var(--ds-bg-hover)",
  },
  figma: {
    fg: "#FB7185",
    tint: "rgba(251, 113, 133, 0.14)",
  },
  cloudflare: {
    fg: "#FB923C",
    tint: "rgba(251, 146, 60, 0.14)",
  },
  posthog: {
    fg: "#60A5FA",
    tint: "rgba(96, 165, 250, 0.14)",
  },
  atlassian: {
    fg: "#60A5FA",
    tint: "rgba(96, 165, 250, 0.14)",
  },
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

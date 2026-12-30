import { ArrowRight, Plus, ShieldCheck } from "lucide-react";
import {
  ConnectorIcon,
  getConnectorBrandTheme,
  SeriThreadGlyph,
} from "../connectors/ConnectorIcon";

interface IntegrationsBannerProps {
  connectedCount: number;
  customMcpCount: number;
  onExploreBridges: () => void;
  onAddCustomMcp: () => void;
}

const SPINE_PREVIEW_ITEMS = [
  {
    id: "telegram",
    iconKey: "telegram",
    label: "Telegram",
    meta: "Live 2-way",
    badgeTone: "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]",
  },
  {
    id: "linear",
    iconKey: "linear",
    label: "Linear",
    meta: "Scoped MCP",
    badgeTone: "bg-[var(--ds-bg-hover)] text-[var(--ds-text-secondary)]",
  },
  {
    id: "custom",
    iconKey: "mcp-custom",
    label: "postgres-ro",
    meta: "Custom MCP",
    badgeTone: "bg-[var(--ds-bg-hover)] text-[var(--ds-text-secondary)]",
  },
] as const;

export function IntegrationsBanner({
  connectedCount,
  customMcpCount,
  onExploreBridges,
  onAddCustomMcp,
}: IntegrationsBannerProps) {
  return (
    <section
      data-testid="integrations-featured-banner"
      aria-label="Seri Local-First Integrations"
      className="relative overflow-hidden rounded-[16px] bg-[var(--ds-bg-elevated)] px-6 py-6 sm:px-7 sm:py-7"
      style={{
        backgroundImage:
          "radial-gradient(65% 120% at 88% 15%, rgba(20, 184, 166, 0.11) 0%, rgba(99, 102, 241, 0.06) 45%, transparent 78%)",
      }}
    >
      <div className="relative z-10 flex flex-col justify-between gap-6 md:flex-row md:items-center">
        <div className="min-w-0 max-w-[500px] space-y-3">
          <div className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-1 text-[10.5px] font-medium tracking-[0.04em] text-[var(--ds-text-secondary)] uppercase">
            <ShieldCheck
              className="h-3 w-3 shrink-0 text-[var(--ds-status-green-mid)]"
              strokeWidth={1.9}
            />
            <span>Local-First · OS Keychain</span>
            {(connectedCount > 0 || customMcpCount > 0) && (
              <span className="text-[var(--ds-text-muted)]">
                · {connectedCount + customMcpCount} active
              </span>
            )}
          </div>

          <div className="space-y-1.5">
            <h2 className="text-[19px] leading-snug font-semibold tracking-[-0.025em] text-[var(--ds-text-primary)]">
              Connect your apps &amp; live chat bridges
            </h2>
            <p className="text-[12.5px] leading-relaxed text-[var(--ds-text-secondary)]">
              Attach built-in OAuth integrations, 2-way messaging bridges, and custom MCP servers
              directly to any conversation. Zero hosted proxy — every token stays on your device.
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2 pt-1">
            <button
              type="button"
              data-testid="integrations-banner-bridges-btn"
              onClick={onExploreBridges}
              className="ds-focus-ring inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-[8px] bg-[var(--ds-bg-inverted)] px-3.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
            >
              <span>Explore Chat Bridges</span>
              <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.8} />
            </button>
            <button
              type="button"
              data-testid="integrations-banner-add-mcp-btn"
              onClick={onAddCustomMcp}
              className="ds-focus-ring inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 text-[12px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
            >
              <Plus className="h-3.5 w-3.5" strokeWidth={1.8} />
              <span>Add Custom MCP</span>
            </button>
          </div>
        </div>

        {/* Original Seri Spine mini-preview */}
        <div
          aria-hidden="true"
          className="hidden w-[250px] shrink-0 flex-col rounded-[12px] bg-[var(--ds-bg-canvas)]/80 p-3.5 md:flex"
        >
          <div className="flex items-center justify-between gap-2 pb-2">
            <div className="flex items-center gap-2">
              <span className="inline-flex h-5 w-5 items-center justify-center rounded-[6px] bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]">
                <SeriThreadGlyph className="h-3 w-3" />
              </span>
              <span className="text-[12px] font-medium text-[var(--ds-text-primary)]">
                Launch v2
              </span>
            </div>
            <span className="inline-flex items-center gap-1 text-[10px] text-[var(--ds-text-muted)]">
              <span className="h-1.5 w-1.5 rounded-full bg-[var(--ds-status-green-mid)]" />
              Parent aware
            </span>
          </div>

          <div className="ml-2.5 flex flex-col gap-1.5 border-l-[1.5px] border-[var(--ds-border-color)] pl-3">
            {SPINE_PREVIEW_ITEMS.map((item) => {
              const theme = getConnectorBrandTheme(item.iconKey);
              return (
                <div
                  key={item.id}
                  className="flex items-center justify-between gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)]/85 px-2 py-1.5"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <span
                      className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-[5px]"
                      style={{ backgroundColor: theme.tint }}
                    >
                      <ConnectorIcon iconKey={item.iconKey} variant="brand" className="h-3 w-3" />
                    </span>
                    <span className="truncate text-[11.5px] font-medium text-[var(--ds-text-primary)]">
                      {item.label}
                    </span>
                  </div>
                  <span
                    className={`shrink-0 rounded-full px-1.5 py-0.5 text-[9.5px] font-medium ${item.badgeTone}`}
                  >
                    {item.meta}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </section>
  );
}

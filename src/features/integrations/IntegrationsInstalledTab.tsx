import { ArrowUpRight, Settings2 } from "lucide-react";
import { useMemo } from "react";
import type {
  ConnectorAccountView_Serialize,
  ConnectorBindingRecord,
  ConnectorDescriptor_Serialize,
} from "../../bindings/tauri";
import { Badge, Button } from "../../components/ui";
import { ConnectorIcon, getConnectorBrandTheme } from "../connectors/ConnectorIcon";
import { CustomMcpSection } from "./CustomMcpSection";
import { InstalledPluginsSection } from "./InstalledPluginsSection";

function statusDotColor(status: ConnectorAccountView_Serialize["status"]): string {
  switch (status) {
    case "connected":
      return "var(--ds-status-green-mid)";
    case "connecting":
    case "reconnecting":
      return "var(--ds-status-blue)";
    case "paused":
    case "reauth-required":
      return "var(--ds-status-orange)";
    case "error":
      return "var(--ds-status-red)";
    default:
      return "var(--ds-text-muted)";
  }
}

interface IntegrationsInstalledTabProps {
  descriptors: readonly ConnectorDescriptor_Serialize[];
  accounts: readonly ConnectorAccountView_Serialize[];
  bindings: readonly ConnectorBindingRecord[];
  openAddMcpNonce: number;
  refreshing: boolean;
  onRefreshAll: () => void;
  onConfigureAccount: (accountId: string) => void;
  onOpenManagedConnector: (connectorId: string) => void;
  onBrowseCatalog: () => void;
}

export function IntegrationsInstalledTab({
  descriptors,
  accounts,
  bindings,
  openAddMcpNonce,
  refreshing,
  onRefreshAll,
  onConfigureAccount,
  onOpenManagedConnector,
  onBrowseCatalog,
}: IntegrationsInstalledTabProps) {
  const descriptorById = useMemo(() => {
    const map = new Map<string, ConnectorDescriptor_Serialize>();
    for (const d of descriptors) map.set(d.id, d);
    return map;
  }, [descriptors]);

  return (
    <div data-testid="integrations-installed-tab" className="space-y-9">
      <section className="space-y-3" data-testid="connected-connectors-section">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-baseline gap-2">
            <h3 className="text-[14px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
              Connected Integrations
            </h3>
            <span className="text-[11.5px] text-[var(--ds-text-muted)]">{accounts.length}</span>
          </div>
          {accounts.length > 0 && (
            <button
              type="button"
              data-testid="installed-browse-catalog-btn"
              onClick={onBrowseCatalog}
              className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2 py-1 text-[11.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <span>Browse Catalog</span>
              <ArrowUpRight className="h-3 w-3" strokeWidth={1.7} />
            </button>
          )}
        </div>

        {accounts.length === 0 ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-recessed)]/65 px-4 py-3.5">
            <div className="min-w-0">
              <div className="text-[12.5px] font-medium text-[var(--ds-text-secondary)]">
                No built-in integrations connected yet
              </div>
              <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-muted)]">
                Connect Telegram, Slack, WhatsApp, Linear, GitHub, Vercel, or Supabase from the
                Catalog.
              </p>
            </div>
            <Button type="button" variant="secondary" size="sm" onClick={onBrowseCatalog}>
              Explore Catalog
            </Button>
          </div>
        ) : (
          <div className="flex flex-col gap-1.5">
            {accounts.map((acc) => {
              const desc = descriptorById.get(acc.connectorId);
              const activeBindings = bindings.filter(
                (b) => b.accountId === acc.id && b.enabled,
              ).length;
              const iconKey = desc?.iconKey ?? acc.connectorId;
              const theme = getConnectorBrandTheme(iconKey);

              return (
                <div
                  key={acc.id}
                  data-testid={`connector-account-row-${acc.id}`}
                  className="flex items-center justify-between gap-3 rounded-[11px] bg-[var(--ds-bg-recessed)]/70 px-3.5 py-3 transition-colors hover:bg-[var(--ds-bg-hover)]/75"
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <span
                      className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[10px]"
                      style={{ backgroundColor: theme.tint }}
                    >
                      <ConnectorIcon iconKey={iconKey} variant="brand" className="h-5 w-5" />
                    </span>
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate text-[13.5px] font-medium text-[var(--ds-text-primary)]">
                          {acc.label}
                        </span>
                        <Badge variant="default" dotColor={statusDotColor(acc.status)}>
                          {acc.status}
                        </Badge>
                      </div>
                      <div className="mt-0.5 truncate text-[11.5px] text-[var(--ds-text-muted)]">
                        {desc?.displayName ?? acc.connectorId}
                        {acc.maskedHint ? ` · ${acc.maskedHint}` : ""}
                        {` · ${activeBindings} active ${activeBindings === 1 ? "binding" : "bindings"}`}
                      </div>
                    </div>
                  </div>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    data-testid={`connector-configure-btn-${acc.id}`}
                    onClick={() => onConfigureAccount(acc.id)}
                  >
                    <Settings2 className="h-3.5 w-3.5" />
                    <span>Configure</span>
                  </Button>
                </div>
              );
            })}
          </div>
        )}
      </section>

      <section className="space-y-3" data-testid="installed-custom-mcp-section">
        <CustomMcpSection
          showIcons
          openFormNonce={openAddMcpNonce}
          onOpenManagedConnector={onOpenManagedConnector}
          onRefreshAll={onRefreshAll}
          refreshing={refreshing}
        />
      </section>

      <section className="space-y-3" data-testid="installed-plugins-section">
        <InstalledPluginsSection />
      </section>
    </div>
  );
}

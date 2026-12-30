import { ArrowUpRight, Plus, Search, Settings2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type {
  ConnectorAccountView_Serialize,
  ConnectorCategory,
  ConnectorDescriptor_Serialize,
} from "../../bindings/tauri";
import { Badge, Button } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorConfigureView } from "./ConnectorConfigureView";
import { ConnectorIcon } from "./ConnectorIcon";
import { SetupFlowRunner } from "./SetupFlowRunner";

type CategoryFilter = "all" | ConnectorCategory;

const CATEGORY_LABELS: Record<CategoryFilter, string> = {
  all: "All",
  messaging: "Messaging",
  "team-chat": "Team Chat",
  "issue-tracking": "Issues",
  knowledge: "Knowledge",
  "dev-ops": "DevOps",
  productivity: "Productivity",
  "custom-mcp": "MCP",
};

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

export function IntegrationsSettings() {
  const descriptors = useAppSelector((s) => s.connectorDescriptors);
  const accounts = useAppSelector((s) => s.connectorAccounts);
  const bindings = useAppSelector((s) => s.connectorBindings);
  const loading = useAppSelector((s) => s.connectorsLoading);
  const loadConnectorsOverview = useAppSelector((s) => s.loadConnectorsOverview);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);

  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<CategoryFilter>("all");
  const [setupConnectorId, setSetupConnectorId] = useState<string | null>(null);
  const [configureAccountId, setConfigureAccountId] = useState<string | null>(null);

  useEffect(() => {
    void loadConnectorsOverview();
  }, [loadConnectorsOverview]);

  const availableCategories = useMemo(() => {
    const present = new Set<ConnectorCategory>();
    for (const d of descriptors) present.add(d.category);
    return (["all", ...Array.from(present)] as CategoryFilter[]).filter(
      (c) => c === "all" || present.has(c),
    );
  }, [descriptors]);

  const filteredDescriptors = useMemo(() => {
    const q = query.trim().toLowerCase();
    return descriptors.filter((d) => {
      if (category !== "all" && d.category !== category) return false;
      if (!q) return true;
      return (
        d.displayName.toLowerCase().includes(q) ||
        d.tagline.toLowerCase().includes(q) ||
        d.id.toLowerCase().includes(q)
      );
    });
  }, [category, descriptors, query]);

  const descriptorById = useMemo(() => {
    const map = new Map<string, ConnectorDescriptor_Serialize>();
    for (const d of descriptors) map.set(d.id, d);
    return map;
  }, [descriptors]);

  if (setupConnectorId) {
    const desc = descriptorById.get(setupConnectorId);
    if (desc) {
      return (
        <SetupFlowRunner
          descriptor={desc}
          onBack={() => setSetupConnectorId(null)}
          onConnected={(account) => {
            setSetupConnectorId(null);
            setConfigureAccountId(account.id);
          }}
        />
      );
    }
  }

  if (configureAccountId) {
    const acc = accounts.find((a) => a.id === configureAccountId);
    if (acc) {
      return (
        <ConnectorConfigureView
          account={acc}
          descriptor={descriptorById.get(acc.connectorId) ?? null}
          onBack={() => setConfigureAccountId(null)}
        />
      );
    }
  }

  return (
    <div className="space-y-5" data-testid="integrations-settings">
      <p className="text-[12px] text-[var(--ds-text-secondary)]">
        Connect external tools and chat apps locally. Credentials stay in your OS Keychain and never
        pass through a hosted backend.
      </p>

      {accounts.length > 0 && (
        <section className="space-y-2" data-testid="connected-connectors-section">
          <div className="text-[11px] font-medium tracking-[0.05em] text-[var(--ds-text-muted)] uppercase">
            Connected ({accounts.length})
          </div>
          <div className="divide-y divide-[var(--ds-border-color)] rounded-[12px] bg-[var(--ds-bg-recessed)]">
            {accounts.map((acc) => {
              const desc = descriptorById.get(acc.connectorId);
              const activeBindings = bindings.filter(
                (b) => b.accountId === acc.id && b.enabled,
              ).length;
              return (
                <div
                  key={acc.id}
                  data-testid={`connector-account-row-${acc.id}`}
                  className="flex items-center justify-between gap-3 px-4 py-3"
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]">
                      <ConnectorIcon
                        iconKey={desc?.iconKey ?? acc.connectorId}
                        variant="brand"
                        className="h-4 w-4"
                      />
                    </span>
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="truncate text-[13px] font-medium text-[var(--ds-text-primary)]">
                          {acc.label}
                        </span>
                        <Badge variant="default" dotColor={statusDotColor(acc.status)}>
                          {acc.status}
                        </Badge>
                      </div>
                      <div className="truncate text-[11.5px] text-[var(--ds-text-muted)]">
                        {desc?.displayName ?? acc.connectorId}
                        {acc.maskedHint ? ` · ${acc.maskedHint}` : ""}
                        {` · ${activeBindings} active ${activeBindings === 1 ? "binding" : "bindings"}`}
                      </div>
                    </div>
                  </div>
                  <Button
                    type="button"
                    variant="secondary"
                    data-testid={`connector-configure-btn-${acc.id}`}
                    onClick={() => setConfigureAccountId(acc.id)}
                  >
                    <Settings2 className="h-3.5 w-3.5" />
                    Configure
                  </Button>
                </div>
              );
            })}
          </div>
        </section>
      )}

      <section className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="text-[11px] font-medium tracking-[0.05em] text-[var(--ds-text-muted)] uppercase">
            Available Connectors
          </div>
          <div className="ds-input flex w-56 items-center gap-2 px-2.5 py-1">
            <Search className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            <input
              type="text"
              data-testid="connector-catalog-search"
              aria-label="Filter integrations"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search integrations…"
              className="min-w-0 flex-1 bg-transparent text-[12px] text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
            />
          </div>
        </div>

        {availableCategories.length > 2 && (
          <div className="flex flex-wrap gap-1.5">
            {availableCategories.map((cat) => {
              const active = category === cat;
              return (
                <button
                  key={cat}
                  type="button"
                  data-testid={`connector-category-${cat}`}
                  onClick={() => setCategory(cat)}
                  className={`ds-focus-ring cursor-pointer rounded-full px-2.5 py-0.5 text-[11px] transition-colors ${
                    active
                      ? "bg-[var(--ds-bg-active)] font-medium text-[var(--ds-text-primary)]"
                      : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  }`}
                >
                  {CATEGORY_LABELS[cat]}
                </button>
              );
            })}
          </div>
        )}

        {loading && descriptors.length === 0 ? (
          <div className="py-8 text-center text-[12px] text-[var(--ds-text-muted)]">
            Loading integrations…
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            {filteredDescriptors.map((desc) => {
              const primaryMode = desc.authModes[0];
              const connectedCount = accounts.filter((a) => a.connectorId === desc.id).length;
              return (
                <div
                  key={desc.id}
                  data-testid={`connector-card-${desc.id}`}
                  className="flex flex-col justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-recessed)] p-4 transition-colors hover:bg-[var(--ds-bg-hover)]/75"
                >
                  <div className="space-y-2">
                    <div className="flex items-start justify-between gap-2">
                      <div className="flex items-center gap-2.5">
                        <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]">
                          <ConnectorIcon
                            iconKey={desc.iconKey}
                            variant="brand"
                            className="h-4 w-4"
                          />
                        </span>
                        <div>
                          <div className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                            {desc.displayName}
                          </div>
                          <div className="text-[11px] text-[var(--ds-text-muted)]">
                            {desc.capabilities.chatChannel && desc.capabilities.tools
                              ? "Chat Bridge · Tools"
                              : desc.capabilities.chatChannel
                                ? "Chat Bridge"
                                : "Agent Tools"}
                          </div>
                        </div>
                      </div>
                      {connectedCount > 0 ? (
                        <Badge variant="default" dotColor="var(--ds-status-green-mid)">
                          {connectedCount} linked
                        </Badge>
                      ) : primaryMode?.badge ? (
                        <Badge variant="default">{primaryMode.badge}</Badge>
                      ) : null}
                    </div>
                    <p className="text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
                      {desc.tagline}
                    </p>
                  </div>

                  <div className="flex items-center justify-between gap-2 pt-1">
                    <span className="text-[11px] text-[var(--ds-text-muted)]">
                      {primaryMode?.label ?? "Configure"}
                    </span>
                    <Button
                      type="button"
                      variant="secondary"
                      data-testid={`connector-connect-btn-${desc.id}`}
                      onClick={() => setSetupConnectorId(desc.id)}
                    >
                      <Plus className="h-3.5 w-3.5" />
                      {connectedCount > 0 ? "Add another" : "Connect"}
                    </Button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      <div
        data-testid="integrations-custom-mcp-row"
        className="flex flex-wrap items-center justify-between gap-3 border-t border-[var(--ds-border-color)] pt-4"
      >
        <div className="min-w-0">
          <div className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
            Custom MCP Server
          </div>
          <p className="text-[11.5px] text-[var(--ds-text-muted)]">
            Connect local stdio tools, private endpoints, or browse the MCP Registry.
          </p>
        </div>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          data-testid="integrations-open-custom-mcp-btn"
          onClick={() => setActiveSettingsSection("extensions", "plugins")}
        >
          <span>Manage Custom MCP</span>
          <ArrowUpRight className="h-3.5 w-3.5" strokeWidth={1.6} />
        </Button>
      </div>
    </div>
  );
}

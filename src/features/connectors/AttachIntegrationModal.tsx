import { Check, ExternalLink, Loader2, Lock, Plus, Search, ShieldCheck, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { ConnectorDescriptor_Serialize, McpServerStatusView } from "../../bindings/tauri";
import { Modal } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { catalogModelKey, formatProviderBadge } from "../arena/arenaModels";
import { SearchableModelPicker } from "../arena/SearchableModelPicker";
import { getAvailableCatalogModels, getVisibleCatalogModels } from "../chat/chatModels";
import { matchesCatalogQuery, matchesMcpServerQuery } from "../integrations/catalogShelves";
import {
  ConnectorIcon,
  CUSTOM_MCP_CONNECTOR_PREFIX,
  getConnectorBrandTheme,
  parseCustomMcpName,
} from "./ConnectorIcon";

const DEFAULT_SCOPE_SUGGESTIONS: Readonly<Record<string, string>> = {
  telegram: "Personal DM",
  slack: "#dev-alerts",
  discord: "#releases",
  whatsapp: "Personal Chat",
  linear: "Current Cycle",
  github: "Pull Requests",
  sentry: "Production Issues",
  supabase: "Database (RO)",
  "google-workspace": "Gmail & Calendar",
  vercel: "Deployments",
  notion: "Workspace Docs",
  figma: "Design Tokens",
  cloudflare: "Workers & Edge",
  posthog: "Product Analytics",
  atlassian: "Jira Board",
};

function formatMcpSubtitle(server: McpServerStatusView): string {
  const transport = server.transportKind === "stdio" ? "stdio" : "http";
  if (!server.enabled) {
    return `${transport} · Disabled in Settings`;
  }
  if (server.transportKind === "stdio" && !server.approvedStdio) {
    return `${transport} · Needs approval`;
  }
  if (server.toolCount > 0) {
    return `${transport} · ${server.toolCount} ${server.toolCount === 1 ? "tool" : "tools"}`;
  }
  return server.displayTarget ? `${transport} · ${server.displayTarget}` : transport;
}

function isEffectiveBridgeConnector(
  desc: ConnectorDescriptor_Serialize | null | undefined,
  account: { authKind: string } | null | undefined,
): boolean {
  if (!desc) return false;
  if (account) {
    const matchedMode = desc.authModes.find((mode) => mode.id === account.authKind);
    if (matchedMode) {
      return matchedMode.unlockedCapabilities.chatChannel;
    }
  }
  return desc.capabilities.chatChannel;
}

export function AttachIntegrationModal() {
  const parentSessionId = useAppSelector((s) => s.attachIntegrationModalParentId);
  const parentSession = useAppSelector((s) =>
    s.attachIntegrationModalParentId
      ? (s.sessionsById[s.attachIntegrationModalParentId] ?? null)
      : null,
  );
  const descriptors = useAppSelector((s) => s.connectorDescriptors);
  const accounts = useAppSelector((s) => s.connectorAccounts);
  const connectorBindings = useAppSelector((s) => s.connectorBindings);
  const connectorsLoading = useAppSelector((s) => s.connectorsLoading);
  const mcpServers = useAppSelector((s) => s.mcpServers);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const selectedEffort = useAppSelector((s) => s.selectedEffort);
  const closeModal = useAppSelector((s) => s.closeAttachIntegrationModal);
  const attachIntegrationThread = useAppSelector((s) => s.attachIntegrationThread);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);

  const availableModels = useMemo(() => {
    const avail = getAvailableCatalogModels(
      catalogModels,
      providerStatuses,
      subscriptionsOverview,
      credentialAccounts,
      localDiscoveries,
    );
    const visible = getVisibleCatalogModels(avail, modelVisibility);
    return visible.length > 0 ? visible : avail;
  }, [
    catalogModels,
    credentialAccounts,
    localDiscoveries,
    modelVisibility,
    providerStatuses,
    subscriptionsOverview,
  ]);

  const inheritedRouteSubtitle = useMemo(() => {
    if (parentSession?.modelProvider && parentSession.modelId) {
      const exact = availableModels.find(
        (m) =>
          m.providerId === parentSession.modelProvider &&
          m.modelId === parentSession.modelId &&
          (!parentSession.credentialKind || m.credentialKind === parentSession.credentialKind) &&
          (!parentSession.credentialId || m.credentialId === parentSession.credentialId),
      );
      if (exact) {
        return `${exact.displayName || exact.modelId} · ${formatProviderBadge(exact)}`;
      }
      return `${parentSession.modelId} (${parentSession.modelProvider})`;
    }
    if (selectedModel) {
      const active = availableModels.find(
        (m) =>
          m.providerId === selectedModel.providerId &&
          m.modelId === selectedModel.modelId &&
          m.credentialKind === selectedModel.credentialKind &&
          (m.credentialId ?? null) === (selectedModel.credentialId ?? null),
      );
      if (active) {
        return `Current · ${active.displayName || active.modelId} · ${formatProviderBadge(active)}`;
      }
    }
    return "Uses the parent conversation's model & account";
  }, [availableModels, parentSession, selectedModel]);

  const bridges = useMemo(
    () => descriptors.filter((d) => d.capabilities.chatChannel),
    [descriptors],
  );
  const toolConnectors = useMemo(
    () => descriptors.filter((d) => !d.capabilities.chatChannel),
    [descriptors],
  );
  const sortedMcpServers = useMemo(() => {
    return [...mcpServers].sort((a, b) => {
      if (a.enabled !== b.enabled) return a.enabled ? -1 : 1;
      return a.name.localeCompare(b.name);
    });
  }, [mcpServers]);

  const accountsByConnector = useMemo(() => {
    const map = new Map<string, typeof accounts>();
    for (const acc of accounts) {
      if (!acc.enabled) continue;
      const list = map.get(acc.connectorId);
      if (list) list.push(acc);
      else map.set(acc.connectorId, [acc]);
    }
    return map;
  }, [accounts]);

  const defaultTargetId = useMemo(() => {
    const firstConnected = descriptors.find(
      (d) => (accountsByConnector.get(d.id)?.length ?? 0) > 0,
    );
    if (firstConnected) return firstConnected.id;
    const firstReadyMcp = sortedMcpServers.find(
      (s) => s.enabled && (s.transportKind !== "stdio" || s.approvedStdio),
    );
    if (firstReadyMcp) return `${CUSTOM_MCP_CONNECTOR_PREFIX}${firstReadyMcp.name}`;
    return descriptors[0]?.id ?? "linear";
  }, [accountsByConnector, descriptors, sortedMcpServers]);

  const [searchQuery, setSearchQuery] = useState<string>("");
  const [pickedId, setPickedId] = useState<string>(defaultTargetId);
  const [scopeLabel, setScopeLabel] = useState<string>("");
  const [scopedToolsOnly, setScopedToolsOnly] = useState<boolean>(true);
  const [readOnly, setReadOnly] = useState<boolean>(false);
  const [watchIntervalMins, setWatchIntervalMins] = useState<number | null>(null);
  const [chosenModelKey, setChosenModelKey] = useState<string>("");
  const [externalChatId, setExternalChatId] = useState<string>("");
  const [submitting, setSubmitting] = useState<boolean>(false);
  const [userPicked, setUserPicked] = useState<boolean>(false);
  const lastOpenedParentRef = useRef<string | null>(null);

  const normalizedSearch = searchQuery.trim().toLowerCase();
  const filteredBridges = useMemo(
    () =>
      normalizedSearch
        ? bridges.filter((desc) => matchesCatalogQuery(desc, normalizedSearch))
        : bridges,
    [bridges, normalizedSearch],
  );
  const filteredToolConnectors = useMemo(
    () =>
      normalizedSearch
        ? toolConnectors.filter((desc) => matchesCatalogQuery(desc, normalizedSearch))
        : toolConnectors,
    [normalizedSearch, toolConnectors],
  );
  const filteredMcpServers = useMemo(
    () =>
      normalizedSearch
        ? sortedMcpServers.filter((srv) => matchesMcpServerQuery(srv, normalizedSearch))
        : sortedMcpServers,
    [normalizedSearch, sortedMcpServers],
  );

  useEffect(() => {
    if (!parentSessionId) {
      lastOpenedParentRef.current = null;
      return;
    }
    const isFreshOpen = lastOpenedParentRef.current !== parentSessionId;
    if (isFreshOpen) {
      lastOpenedParentRef.current = parentSessionId;
      setSearchQuery("");
      setUserPicked(false);
      setPickedId(defaultTargetId);
      const customName = parseCustomMcpName(defaultTargetId);
      if (customName) {
        setScopeLabel(customName);
        setScopedToolsOnly(true);
      } else {
        setScopeLabel(DEFAULT_SCOPE_SUGGESTIONS[defaultTargetId] ?? "");
        const desc = descriptors.find((d) => d.id === defaultTargetId);
        const defaultAcct = desc ? (accountsByConnector.get(desc.id)?.[0] ?? null) : null;
        setScopedToolsOnly(!isEffectiveBridgeConnector(desc, defaultAcct));
      }
      setReadOnly(false);
      setWatchIntervalMins(null);
      setChosenModelKey("");
      setExternalChatId("");
      setSubmitting(false);
      return;
    }
    if (!userPicked && descriptors.length > 0) {
      setPickedId(defaultTargetId);
      const customName = parseCustomMcpName(defaultTargetId);
      if (customName) {
        setScopeLabel(customName);
        setScopedToolsOnly(true);
      } else {
        setScopeLabel(DEFAULT_SCOPE_SUGGESTIONS[defaultTargetId] ?? "");
        const desc = descriptors.find((d) => d.id === defaultTargetId);
        const defaultAcct = desc ? (accountsByConnector.get(desc.id)?.[0] ?? null) : null;
        setScopedToolsOnly(!isEffectiveBridgeConnector(desc, defaultAcct));
      }
    }
  }, [accountsByConnector, defaultTargetId, descriptors, parentSessionId, userPicked]);

  if (!parentSessionId) {
    return null;
  }

  const pickedCustomMcpName = parseCustomMcpName(pickedId);
  const pickedMcpServer = pickedCustomMcpName
    ? (sortedMcpServers.find((s) => s.name === pickedCustomMcpName) ?? null)
    : null;
  const pickedDesc = pickedMcpServer
    ? null
    : (descriptors.find((d) => d.id === pickedId) ?? descriptors[0] ?? null);
  const pickedAccounts = pickedDesc ? (accountsByConnector.get(pickedDesc.id) ?? []) : [];
  const pickedAccount = pickedAccounts[0] ?? null;
  const isBridge = isEffectiveBridgeConnector(pickedDesc, pickedAccount);
  const pickedDisplayName = pickedMcpServer?.name ?? pickedDesc?.displayName ?? "";

  const bridgeTargetOptions: Array<{ id: string; label: string }> = [];
  if (isBridge && pickedAccount) {
    const binding = connectorBindings.find(
      (b) => b.accountId === pickedAccount.id && b.kind === "channel",
    );
    if (binding) {
      try {
        const parsed = JSON.parse(binding.routingPolicyJson) as {
          ownerDmChatId?: string | null;
          allowedChannelIds?: string[];
        };
        if (typeof parsed.ownerDmChatId === "string" && parsed.ownerDmChatId.trim()) {
          bridgeTargetOptions.push({
            id: parsed.ownerDmChatId.trim(),
            label: `Owner DM (${parsed.ownerDmChatId.trim()})`,
          });
        }
        if (Array.isArray(parsed.allowedChannelIds)) {
          for (const cid of parsed.allowedChannelIds) {
            if (
              typeof cid === "string" &&
              cid.trim() &&
              !bridgeTargetOptions.some((o) => o.id === cid.trim())
            ) {
              bridgeTargetOptions.push({ id: cid.trim(), label: `Channel (${cid.trim()})` });
            }
          }
        }
      } catch {
        // Ignore malformed policy JSON
      }
    }
  }

  const handleSelectConnector = (desc: ConnectorDescriptor_Serialize) => {
    setUserPicked(true);
    setPickedId(desc.id);
    setScopeLabel(DEFAULT_SCOPE_SUGGESTIONS[desc.id] ?? desc.displayName);
    const selectedAcct = accountsByConnector.get(desc.id)?.[0] ?? null;
    setScopedToolsOnly(!isEffectiveBridgeConnector(desc, selectedAcct));
    setExternalChatId("");
    if (desc.capabilities.chatChannel) {
      setReadOnly(false);
      setWatchIntervalMins(null);
    }
  };

  const handleSelectCustomMcp = (server: McpServerStatusView) => {
    setUserPicked(true);
    setPickedId(`${CUSTOM_MCP_CONNECTOR_PREFIX}${server.name}`);
    setScopeLabel(server.name);
    setScopedToolsOnly(true);
  };

  const chosenModel = chosenModelKey
    ? availableModels.find((m) => catalogModelKey(m) === chosenModelKey)
    : undefined;

  const handleAttach = async () => {
    if ((!pickedDesc && !pickedMcpServer) || submitting) return;
    setSubmitting(true);
    const routeOverride = chosenModel
      ? {
          modelProvider: chosenModel.providerId,
          modelId: chosenModel.modelId,
          credentialKind: chosenModel.credentialKind,
          credentialId: chosenModel.credentialId ?? null,
          reasoningEffort: selectedEffort ?? null,
        }
      : {
          modelProvider: null,
          modelId: null,
          credentialKind: null,
          credentialId: null,
          reasoningEffort: null,
        };
    try {
      if (pickedMcpServer) {
        await attachIntegrationThread({
          parentSessionId,
          connectorId: `${CUSTOM_MCP_CONNECTOR_PREFIX}${pickedMcpServer.name}`,
          accountId: null,
          scopeLabel: scopeLabel.trim() || pickedMcpServer.name,
          scopedToolsOnly,
          readOnly,
          watchIntervalMins,
          ...routeOverride,
        });
      } else if (pickedDesc) {
        const resolvedExternalChat = isBridge
          ? externalChatId.trim() || bridgeTargetOptions[0]?.id || null
          : null;
        await attachIntegrationThread({
          parentSessionId,
          connectorId: pickedDesc.id,
          accountId: pickedAccount?.id ?? null,
          scopeLabel: scopeLabel.trim() || pickedDesc.displayName,
          scopedToolsOnly: isBridge ? false : scopedToolsOnly,
          readOnly: isBridge ? false : readOnly,
          watchIntervalMins: isBridge ? null : watchIntervalMins,
          externalChatId: resolvedExternalChat,
          externalThreadId: null,
          ...routeOverride,
        });
      }
    } finally {
      setSubmitting(false);
    }
  };

  const handleOpenSettingsIntegrations = () => {
    closeModal();
    openIntegrations({ tab: "catalog", connectorId: pickedDesc?.id ?? null });
  };

  const handleOpenSettingsExtensions = () => {
    closeModal();
    openIntegrations({ tab: "installed", openAddMcp: sortedMcpServers.length === 0 });
  };

  const renderConnectorButton = (desc: ConnectorDescriptor_Serialize) => {
    const isSelected = !pickedMcpServer && pickedDesc?.id === desc.id;
    const isConnected = (accountsByConnector.get(desc.id)?.length ?? 0) > 0;
    const theme = getConnectorBrandTheme(desc.iconKey);
    return (
      <button
        key={desc.id}
        type="button"
        data-testid={`attach-connector-option-${desc.id}`}
        onClick={() => handleSelectConnector(desc)}
        className={`ds-focus-ring flex min-w-0 items-center gap-2.5 rounded-[10px] px-2.5 py-2 text-left transition-colors ${
          isSelected
            ? "bg-[var(--ds-bg-selected)]"
            : "bg-[var(--ds-bg-surface)] hover:bg-[var(--ds-bg-hover)]"
        }`}
      >
        <span
          className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px]"
          style={{
            backgroundColor: theme.tint,
          }}
        >
          <ConnectorIcon iconKey={desc.iconKey} variant="brand" className="h-3.5 w-3.5" />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex items-center justify-between gap-1.5">
            <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
              {desc.displayName}
            </span>
            <span className="flex shrink-0 items-center gap-1.5">
              {isConnected && (
                <span
                  title="Connected"
                  className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-status-green-mid)]"
                />
              )}
              {isSelected && (
                <Check className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={2.2} />
              )}
            </span>
          </div>
          <div className="truncate text-[10.5px] text-[var(--ds-text-muted)]">{desc.tagline}</div>
        </div>
      </button>
    );
  };

  const renderCustomMcpButton = (server: McpServerStatusView) => {
    const isSelected = pickedMcpServer?.name === server.name;
    const needsApproval = server.transportKind === "stdio" && !server.approvedStdio;
    const isReady = server.enabled && !needsApproval;
    const theme = getConnectorBrandTheme("mcp-custom");
    return (
      <button
        key={server.name}
        type="button"
        data-testid={`attach-mcp-option-${server.name}`}
        onClick={() => handleSelectCustomMcp(server)}
        className={`ds-focus-ring flex min-w-0 items-center gap-2.5 rounded-[10px] px-2.5 py-2 text-left transition-colors ${
          isSelected
            ? "bg-[var(--ds-bg-selected)]"
            : "bg-[var(--ds-bg-surface)] hover:bg-[var(--ds-bg-hover)]"
        }`}
      >
        <span
          className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px]"
          style={{
            backgroundColor: theme.tint,
          }}
        >
          <ConnectorIcon iconKey="mcp-custom" variant="brand" className="h-3.5 w-3.5" />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex items-center justify-between gap-1.5">
            <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
              {server.name}
            </span>
            <span className="flex shrink-0 items-center gap-1.5">
              <span
                title={
                  isReady
                    ? "Ready"
                    : needsApproval
                      ? "Needs approval in Settings"
                      : "Disabled in Settings"
                }
                className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                  isReady
                    ? "bg-[var(--ds-status-green-mid)]"
                    : needsApproval
                      ? "bg-[var(--ds-status-orange)]"
                      : "bg-[var(--ds-text-muted)]/50"
                }`}
              />
              {isSelected && (
                <Check className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={2.2} />
              )}
            </span>
          </div>
          <div className="truncate text-[10.5px] text-[var(--ds-text-muted)]">
            {formatMcpSubtitle(server)}
          </div>
        </div>
      </button>
    );
  };

  const customMcpNeedsApproval = Boolean(
    pickedMcpServer && pickedMcpServer.transportKind === "stdio" && !pickedMcpServer.approvedStdio,
  );
  const customMcpDisabled = Boolean(pickedMcpServer && !pickedMcpServer.enabled);
  const mcpTheme = getConnectorBrandTheme("mcp-custom");

  return (
    <Modal
      open={Boolean(parentSessionId)}
      onClose={closeModal}
      ariaLabel="Attach integration or MCP sub-thread"
      testId="attach-integration-modal"
      className="max-w-[640px]"
    >
      <div className="flex max-h-[86vh] flex-col">
        <div className="flex shrink-0 items-start justify-between gap-3 px-5 pt-4 pb-2.5">
          <div className="min-w-0">
            <h2 className="truncate text-[14px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
              Attach to {parentSession ? `"${parentSession.title}"` : "new conversation"}
            </h2>
            <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-muted)]">
              Open a focused sub-chat for a bridge, integration, or custom MCP server. Its summary
              syncs automatically to the parent.
            </p>
          </div>
          <button
            type="button"
            aria-label="Close attach integration modal"
            onClick={closeModal}
            className="ds-focus-ring inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.7} />
          </button>
        </div>

        <div className="shrink-0 px-5 pb-2.5">
          <div className="ds-input flex h-8 items-center gap-2 rounded-[8px] px-2.5 transition-shadow focus-within:shadow-[var(--ds-focus-input)]">
            <Search
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.65}
            />
            <input
              type="text"
              data-testid="attach-integration-search"
              aria-label="Search integrations by name or keyword"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape" && searchQuery.length > 0) {
                  e.stopPropagation();
                  setSearchQuery("");
                }
              }}
              placeholder="Search integrations, keywords (payments, errors, email…), or MCP…"
              className="min-w-0 flex-1 bg-transparent text-[12px] text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
            />
            {searchQuery.length > 0 && (
              <button
                type="button"
                data-testid="attach-integration-search-clear"
                aria-label="Clear integration search"
                onClick={() => setSearchQuery("")}
                className="ds-focus-ring inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3 w-3" strokeWidth={1.8} />
              </button>
            )}
          </div>
        </div>

        <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-5 py-2.5">
          {connectorsLoading && descriptors.length === 0 ? (
            <div className="flex items-center justify-center gap-2 py-10 text-[12px] text-[var(--ds-text-muted)]">
              <Loader2 className="h-4 w-4 animate-spin" />
              <span>Loading integrations…</span>
            </div>
          ) : normalizedSearch.length > 0 &&
            filteredBridges.length === 0 &&
            filteredToolConnectors.length === 0 &&
            filteredMcpServers.length === 0 ? (
            <div
              data-testid="attach-integration-search-empty"
              className="flex flex-col items-center justify-center gap-2 py-10 text-center"
            >
              <p className="text-[12.5px] text-[var(--ds-text-secondary)]">
                No integrations match "{searchQuery.trim()}"
              </p>
              <button
                type="button"
                onClick={() => setSearchQuery("")}
                className="ds-focus-ring rounded-[6px] bg-[var(--ds-bg-recessed)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
              >
                Clear search
              </button>
            </div>
          ) : (
            <>
              {filteredBridges.length > 0 && (
                <section>
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <div className="flex items-baseline gap-1.5">
                      <span className="text-[10.5px] font-semibold tracking-[0.06em] text-[var(--ds-text-muted)] uppercase">
                        Chat Bridges
                      </span>
                      <span className="text-[10.5px] text-[var(--ds-text-muted)]/80">
                        · Live 2-way sync
                      </span>
                    </div>
                    <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                      {filteredBridges.length}
                    </span>
                  </div>
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    {filteredBridges.map(renderConnectorButton)}
                  </div>
                </section>
              )}

              {filteredToolConnectors.length > 0 && (
                <section>
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <div className="flex items-baseline gap-1.5">
                      <span className="text-[10.5px] font-semibold tracking-[0.06em] text-[var(--ds-text-muted)] uppercase">
                        Integrations
                      </span>
                      <span className="text-[10.5px] text-[var(--ds-text-muted)]/80">
                        · Built-in tools
                      </span>
                    </div>
                    <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                      {filteredToolConnectors.length}
                    </span>
                  </div>
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    {filteredToolConnectors.map(renderConnectorButton)}
                  </div>
                </section>
              )}

              {(filteredMcpServers.length > 0 || normalizedSearch.length === 0) && (
                <section data-testid="attach-custom-mcp-section">
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <div className="flex items-baseline gap-1.5">
                      <span className="text-[10.5px] font-semibold tracking-[0.06em] text-[var(--ds-text-muted)] uppercase">
                        Custom MCP Servers
                      </span>
                      <span className="text-[10.5px] text-[var(--ds-text-muted)]/80">
                        · From Integrations
                      </span>
                    </div>
                    {filteredMcpServers.length > 0 && (
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          data-testid="attach-manage-mcp-btn"
                          onClick={handleOpenSettingsExtensions}
                          className="ds-focus-ring inline-flex items-center gap-1 rounded-[4px] px-1 py-0.5 text-[10.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                        >
                          <span>Manage</span>
                          <ExternalLink className="h-2.5 w-2.5" />
                        </button>
                        <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                          {filteredMcpServers.length}
                        </span>
                      </div>
                    )}
                  </div>

                  {filteredMcpServers.length > 0 ? (
                    <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                      {filteredMcpServers.map(renderCustomMcpButton)}
                    </div>
                  ) : (
                    <div
                      data-testid="attach-custom-mcp-empty"
                      className="flex items-center justify-between gap-3 rounded-[10px] bg-[var(--ds-bg-surface)] px-3 py-2.5"
                    >
                      <div className="flex min-w-0 items-center gap-2.5">
                        <span
                          className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px]"
                          style={{ backgroundColor: mcpTheme.tint }}
                        >
                          <ConnectorIcon
                            iconKey="mcp-custom"
                            variant="brand"
                            className="h-3.5 w-3.5"
                          />
                        </span>
                        <div className="min-w-0">
                          <div className="text-[12px] font-medium text-[var(--ds-text-secondary)]">
                            No custom MCP servers added yet
                          </div>
                          <div className="truncate text-[10.5px] text-[var(--ds-text-muted)]">
                            Install stdio or HTTP MCP servers in Integrations to attach them as
                            sub-chats.
                          </div>
                        </div>
                      </div>
                      <button
                        type="button"
                        data-testid="attach-open-extensions-btn"
                        onClick={handleOpenSettingsExtensions}
                        className="ds-focus-ring inline-flex shrink-0 items-center gap-1 rounded-[6px] bg-[var(--ds-bg-hover)] px-2.5 py-1 text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-active)]"
                      >
                        <span>Add MCP</span>
                        <ExternalLink className="h-3 w-3" />
                      </button>
                    </div>
                  )}
                </section>
              )}
            </>
          )}
        </div>

        {(pickedDesc || pickedMcpServer) && (
          <div className="shrink-0 px-5 pt-2 pb-4">
            <div className="space-y-2.5 rounded-[12px] bg-[var(--ds-bg-surface)] p-3">
              <div className="flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
                <span className="font-medium text-[var(--ds-text-secondary)]">
                  {isBridge
                    ? `Channel or DM label for ${pickedDisplayName}`
                    : `Sub-chat label for ${pickedDisplayName}`}
                </span>
                <span className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-success-bg)] px-2 py-0.5 text-[10px] font-medium text-[var(--ds-success-text)]">
                  <Check className="h-2.5 w-2.5" strokeWidth={2.2} />
                  Parent auto-aware
                </span>
              </div>

              <div className="flex items-center gap-2">
                <input
                  type="text"
                  data-testid="attach-integration-scope-input"
                  value={scopeLabel}
                  onChange={(e) => setScopeLabel(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      void handleAttach();
                    }
                  }}
                  placeholder={
                    pickedMcpServer
                      ? pickedMcpServer.name
                      : (DEFAULT_SCOPE_SUGGESTIONS[pickedDesc?.id ?? ""] ?? pickedDisplayName)
                  }
                  className="ds-input h-8 min-w-0 flex-1 px-2.5 text-[12.5px]"
                />
                <button
                  type="button"
                  disabled={submitting}
                  data-testid="attach-integration-confirm-btn"
                  onClick={() => void handleAttach()}
                  className="ds-focus-ring inline-flex h-8 shrink-0 items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-45"
                >
                  {submitting ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Plus className="h-3.5 w-3.5" strokeWidth={2} />
                  )}
                  <span>Add sub-chat</span>
                </button>
              </div>

              {availableModels.length > 0 && (
                <div className="flex items-center gap-2 pt-0.5">
                  <SearchableModelPicker
                    models={availableModels}
                    value={chosenModelKey}
                    onChange={setChosenModelKey}
                    prefixLabel="Model"
                    placement="top"
                    triggerClassName="h-8 bg-[var(--ds-bg-recessed)] py-1"
                    allowAutoOption={{
                      label: parentSession ? "Inherit from parent" : "Active model",
                      subtitle: inheritedRouteSubtitle,
                    }}
                    ariaLabel="Pin model and subscription account for sub-chat"
                    testId="attach-integration-model-picker"
                  />
                </div>
              )}

              {isBridge && pickedAccount && (
                <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5 text-[11px]">
                  {bridgeTargetOptions.length > 0 ? (
                    <label className="flex min-w-0 flex-1 items-center gap-2 text-[var(--ds-text-secondary)]">
                      <span className="shrink-0 font-medium">2-way link</span>
                      <select
                        data-testid="attach-bridge-target-select"
                        value={externalChatId || bridgeTargetOptions[0]?.id || ""}
                        onChange={(e) => setExternalChatId(e.target.value)}
                        className="ds-input h-7 min-w-0 flex-1 px-2 text-[11.5px] text-[var(--ds-text-primary)]"
                      >
                        {bridgeTargetOptions.map((opt) => (
                          <option key={opt.id} value={opt.id}>
                            {opt.label}
                          </option>
                        ))}
                      </select>
                    </label>
                  ) : (
                    <span
                      data-testid="attach-bridge-unpaired-hint"
                      className="text-[var(--ds-text-muted)]"
                    >
                      Pair owner DM in Integrations to activate automatic 2-way delivery.
                    </span>
                  )}
                </div>
              )}

              {!isBridge && (
                <div className="flex flex-wrap items-center gap-4 pt-0.5 text-[11.5px] text-[var(--ds-text-secondary)]">
                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      data-testid="attach-integration-scoped-toggle"
                      checked={scopedToolsOnly}
                      onChange={(e) => setScopedToolsOnly(e.target.checked)}
                      className="h-3.5 w-3.5 accent-[var(--ds-accent)]"
                    />
                    <ShieldCheck className="h-3 w-3 text-[var(--ds-text-muted)]" />
                    <span>Scoped to {pickedDisplayName} tools only</span>
                  </label>
                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      data-testid="attach-integration-readonly-toggle"
                      checked={readOnly}
                      onChange={(e) => setReadOnly(e.target.checked)}
                      className="h-3.5 w-3.5 accent-[var(--ds-accent)]"
                    />
                    <Lock className="h-3 w-3 text-[var(--ds-text-muted)]" />
                    <span>Read-only</span>
                  </label>
                  <label className="inline-flex items-center gap-1.5">
                    <span className="text-[var(--ds-text-muted)]">Watch</span>
                    <select
                      data-testid="attach-integration-watch-select"
                      value={watchIntervalMins ?? ""}
                      onChange={(e) => {
                        const raw = e.target.value;
                        setWatchIntervalMins(raw ? Number(raw) : null);
                      }}
                      className="ds-input h-6 px-1.5 text-[11px] text-[var(--ds-text-primary)]"
                    >
                      <option value="">Off</option>
                      <option value="15">Every 15m</option>
                      <option value="30">Every 30m</option>
                      <option value="60">Every 1h</option>
                      <option value="240">Every 4h</option>
                    </select>
                  </label>
                </div>
              )}

              {pickedDesc && !pickedAccount && (
                <div className="flex items-center justify-between gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-2.5 py-1.5 text-[11px] text-[var(--ds-text-muted)]">
                  <span>
                    {pickedDesc.displayName} is not connected yet — connect credentials in
                    Integrations to activate live calls.
                  </span>
                  <button
                    type="button"
                    data-testid="attach-integration-open-settings-btn"
                    onClick={handleOpenSettingsIntegrations}
                    className="ds-focus-ring inline-flex shrink-0 items-center gap-1 font-medium text-[var(--ds-accent)] hover:underline"
                  >
                    <span>Connect</span>
                    <ExternalLink className="h-3 w-3" />
                  </button>
                </div>
              )}

              {pickedMcpServer && (customMcpNeedsApproval || customMcpDisabled) && (
                <div className="flex items-center justify-between gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-2.5 py-1.5 text-[11px] text-[var(--ds-text-muted)]">
                  <span>
                    {customMcpDisabled
                      ? `${pickedMcpServer.name} is disabled in Integrations — enable it before running tools.`
                      : `${pickedMcpServer.name} needs one-time stdio approval in Integrations before its tools can run.`}
                  </span>
                  <button
                    type="button"
                    data-testid="attach-mcp-open-settings-btn"
                    onClick={handleOpenSettingsExtensions}
                    className="ds-focus-ring inline-flex shrink-0 items-center gap-1 font-medium text-[var(--ds-accent)] hover:underline"
                  >
                    <span>{customMcpDisabled ? "Enable" : "Approve"}</span>
                    <ExternalLink className="h-3 w-3" />
                  </button>
                </div>
              )}
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}

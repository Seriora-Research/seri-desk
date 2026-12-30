import { MessageCircle } from "lucide-react";
import { useMemo } from "react";
import { useAppSelector } from "../../stores/appStore";

export function BridgesHeaderPill() {
  const descriptors = useAppSelector((s) => s.connectorDescriptors);
  const accounts = useAppSelector((s) => s.connectorAccounts);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);

  const bridgeAccounts = useMemo(() => {
    const channelIds = new Set(
      descriptors.filter((d) => d.capabilities.chatChannel).map((d) => d.id),
    );
    return accounts.filter((a) => channelIds.has(a.connectorId));
  }, [accounts, descriptors]);

  if (bridgeAccounts.length === 0) {
    return null;
  }

  const connectedCount = bridgeAccounts.filter((a) => a.status === "connected" && a.enabled).length;
  const hasError = bridgeAccounts.some(
    (a) => a.status === "error" || a.status === "reauth-required",
  );
  const isTransitioning = bridgeAccounts.some(
    (a) => a.status === "connecting" || a.status === "reconnecting",
  );

  const dotClass = hasError
    ? "bg-[var(--ds-status-red)]"
    : isTransitioning
      ? "animate-pulse bg-[var(--ds-status-blue)]"
      : connectedCount > 0
        ? "bg-[var(--ds-status-green-mid)]"
        : "bg-[var(--ds-status-orange)]";

  const label =
    connectedCount === bridgeAccounts.length
      ? `${connectedCount} ${connectedCount === 1 ? "bridge" : "bridges"}`
      : `${connectedCount}/${bridgeAccounts.length} bridges`;

  return (
    <button
      type="button"
      data-testid="bridges-header-pill"
      title="Active chat bridges — click to manage Integrations"
      onClick={() => openIntegrations({ tab: "installed" })}
      className="ds-focus-ring mr-1.5 inline-flex cursor-pointer items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
    >
      <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${dotClass}`} />
      <MessageCircle
        className="h-3 w-3 shrink-0 text-[var(--ds-text-secondary)]"
        strokeWidth={1.6}
      />
      <span>{label}</span>
    </button>
  );
}

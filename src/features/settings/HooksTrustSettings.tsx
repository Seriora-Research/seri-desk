import { AlertCircle, RefreshCw, ShieldCheck } from "lucide-react";
import { useEffect, useState } from "react";
import type { HooksTrustStatus, HooksTrustStatusView_Serialize } from "../../bindings/tauri";
import { Button, InfoTooltip } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { HookReviewModal } from "./HookReviewModal";

function hookStatusMeta(status: HooksTrustStatus): {
  label: string;
  dotColor: string;
  className: string;
} {
  switch (status) {
    case "trusted":
      return {
        label: "Trusted",
        dotColor: "var(--ds-status-green-mid)",
        className: "text-[var(--ds-success-text)]",
      };
    case "modified":
      return {
        label: "Modified",
        dotColor: "var(--ds-status-orange)",
        className: "text-[var(--ds-warning-text)]",
      };
    case "untrusted":
      return {
        label: "Untrusted",
        dotColor: "var(--ds-status-red)",
        className: "text-[var(--ds-danger-text)]",
      };
  }
}

function truncateSha(sha: string): string {
  return sha.length > 12 ? `${sha.slice(0, 12)}…` : sha;
}

export interface HooksTrustSettingsProps {
  standalone?: boolean;
}

export function HooksTrustSettings({ standalone = false }: HooksTrustSettingsProps) {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const projectHooks = useAppSelector((s) => s.projectHooks);
  const hooksLoading = useAppSelector((s) => s.hooksLoading);

  const loadProjectHooks = useAppSelector((s) => s.loadProjectHooks);
  const approveHooksDir = useAppSelector((s) => s.approveHooksDir);
  const revokeHooksDir = useAppSelector((s) => s.revokeHooksDir);

  const [reviewingHook, setReviewingHook] = useState<HooksTrustStatusView_Serialize | null>(null);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    if (standalone) {
      void loadProjectHooks(activeProjectId);
    }
  }, [activeProjectId, loadProjectHooks, standalone]);

  const handleApproveHooks = async () => {
    if (!reviewingHook) return;
    setBusyKey(`hooks-approve:${reviewingHook.dirPath}`);
    setLocalError(null);
    try {
      await approveHooksDir(activeProjectId, reviewingHook.dirPath);
      setReviewingHook(null);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleRevokeHooks = async (dirPath: string) => {
    setBusyKey(`hooks-revoke:${dirPath}`);
    setLocalError(null);
    try {
      await revokeHooksDir(activeProjectId, dirPath);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  return (
    <div data-testid="hooks-trust-section" className="flex flex-col gap-3">
      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
            Hooks Trust
          </h4>
          <span className="text-[11px] text-[var(--ds-text-muted)]">{projectHooks.length}</span>
          <InfoTooltip
            label="Hooks Trust"
            text="Discovers hook directories in .seri/hooks/ and enabled plugins. Every script is SHA-256 content-pinned before execution."
          />
        </div>
        {standalone && (
          <Button
            type="button"
            variant="ghost"
            size="icon"
            disabled={hooksLoading}
            aria-label="Refresh hooks"
            title="Refresh hooks"
            onClick={() => void loadProjectHooks(activeProjectId)}
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${hooksLoading ? "animate-spin" : ""}`}
              strokeWidth={1.5}
            />
          </Button>
        )}
      </div>

      {projectHooks.length === 0 ? (
        <p className="py-2 text-xs text-[var(--ds-text-muted)]">No hooks discovered.</p>
      ) : (
        <div className="divide-y divide-[var(--ds-border-color)]">
          {projectHooks.map((hook, index) => {
            const status = hookStatusMeta(hook.status);
            return (
              <article
                key={hook.dirPath}
                data-testid={`hook-dir-card-${index}`}
                className="flex flex-wrap items-center justify-between gap-2 py-3 first:pt-1 last:pb-1"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2 text-[11.5px]">
                    <span
                      className={`inline-flex items-center gap-1.5 font-medium ${status.className}`}
                    >
                      <span
                        aria-hidden="true"
                        className="h-2 w-2 rounded-full"
                        style={{ backgroundColor: status.dotColor }}
                      />
                      <span>{status.label}</span>
                    </span>
                    <span className="text-[var(--ds-text-secondary)]">{hook.source}</span>
                    <span className="text-[var(--ds-text-muted)]">
                      · {hook.files.length} file{hook.files.length === 1 ? "" : "s"}
                    </span>
                    <span
                      title={hook.currentAggregateSha256}
                      className="font-mono text-[10.5px] text-[var(--ds-text-muted)]"
                    >
                      {truncateSha(hook.currentAggregateSha256)}
                    </span>
                  </div>
                  <p className="mt-0.5 truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                    {hook.dirPath}
                  </p>
                </div>

                <div className="flex items-center gap-1.5">
                  <Button
                    variant={hook.status === "trusted" ? "secondary" : "primary"}
                    size="sm"
                    data-testid={`hooks-review-btn-${index}`}
                    onClick={() => setReviewingHook(hook)}
                  >
                    <ShieldCheck className="h-3.5 w-3.5" strokeWidth={1.5} />
                    <span>Review &amp; Trust</span>
                  </Button>

                  {hook.status === "trusted" && (
                    <Button
                      variant="danger"
                      size="sm"
                      data-testid={`hooks-revoke-btn-${index}`}
                      disabled={busyKey === `hooks-revoke:${hook.dirPath}`}
                      onClick={() => void handleRevokeHooks(hook.dirPath)}
                    >
                      <span>Revoke</span>
                    </Button>
                  )}
                </div>
              </article>
            );
          })}
        </div>
      )}

      <HookReviewModal
        hook={reviewingHook}
        busy={reviewingHook ? busyKey === `hooks-approve:${reviewingHook.dirPath}` : false}
        onApprove={handleApproveHooks}
        onClose={() => setReviewingHook(null)}
      />
    </div>
  );
}

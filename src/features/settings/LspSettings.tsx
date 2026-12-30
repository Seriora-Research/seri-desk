import { AlertCircle, Check, Code2, RefreshCw, X } from "lucide-react";
import { useEffect, useState } from "react";
import type { LspLanguage, LspServerStatusView_Serialize } from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

function serverStatusBadge(server: LspServerStatusView_Serialize): {
  label: string;
  dotColor?: string;
  variant?: "default" | "muted" | "subtle";
} {
  if (server.activeInstances > 0) {
    return {
      label: `Running (${server.activeInstances})`,
      dotColor: "var(--ds-status-green-mid)",
    };
  }
  if (server.binaryFound) {
    return {
      label: "Detected",
      dotColor: "var(--ds-status-green)",
    };
  }
  return {
    label: "Not installed",
    variant: "muted",
  };
}

export function LspSettings() {
  const lspStatus = useAppSelector((s) => s.lspStatus);
  const lspLoading = useAppSelector((s) => s.lspLoading);
  const refreshLspStatus = useAppSelector((s) => s.refreshLspStatus);
  const updateLspConfig = useAppSelector((s) => s.updateLspConfig);

  const [editingLang, setEditingLang] = useState<LspLanguage | null>(null);
  const [pathDraft, setPathDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    void refreshLspStatus().catch((err) => {
      setError(formatError(err));
    });
  }, [refreshLspStatus]);

  const currentOverrides = (): Partial<Record<LspLanguage, string>> => {
    const map: Partial<Record<LspLanguage, string>> = {};
    for (const server of lspStatus?.servers ?? []) {
      if (server.customBinaryPath) {
        map[server.language] = server.customBinaryPath;
      }
    }
    return map;
  };

  const commitConfig = async (
    next: {
      enabled: boolean;
      autoDiagnostics: boolean;
      binaryOverrides: Partial<Record<LspLanguage, string>>;
    },
    successMessage?: string,
  ) => {
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      await updateLspConfig(next);
      if (successMessage) {
        setNotice(successMessage);
      }
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const handleToggleEnabled = () => {
    if (!lspStatus || saving) return;
    void commitConfig({
      enabled: !lspStatus.enabled,
      autoDiagnostics: lspStatus.autoDiagnostics,
      binaryOverrides: currentOverrides(),
    });
  };

  const handleToggleAutoDiagnostics = () => {
    if (!lspStatus || saving) return;
    void commitConfig({
      enabled: lspStatus.enabled,
      autoDiagnostics: !lspStatus.autoDiagnostics,
      binaryOverrides: currentOverrides(),
    });
  };

  const openPathEditor = (server: LspServerStatusView_Serialize) => {
    setEditingLang(server.language);
    setPathDraft(server.customBinaryPath ?? "");
    setError(null);
    setNotice(null);
  };

  const handleSaveCustomPath = async (lang: LspLanguage, value: string | null) => {
    if (!lspStatus || saving) return;
    const overrides = currentOverrides();
    const trimmed = value?.trim() ?? "";
    if (trimmed) {
      overrides[lang] = trimmed;
    } else {
      delete overrides[lang];
    }
    await commitConfig(
      {
        enabled: lspStatus.enabled,
        autoDiagnostics: lspStatus.autoDiagnostics,
        binaryOverrides: overrides,
      },
      trimmed ? "Saved custom language server path." : "Cleared custom language server path.",
    );
    setEditingLang(null);
  };

  const handleRefresh = async () => {
    setError(null);
    setNotice(null);
    try {
      await refreshLspStatus();
    } catch (err) {
      setError(formatError(err));
    }
  };

  const detectedCount = (lspStatus?.servers ?? []).filter((s) => s.binaryFound).length;
  const totalCount = lspStatus?.servers.length ?? 5;

  return (
    <div data-testid="lsp-settings" className="flex flex-col gap-6">
      <div className="flex items-center justify-between gap-4">
        <div className="flex items-center gap-2 text-[11.5px] text-[var(--ds-text-muted)]">
          <span>
            {detectedCount}/{totalCount} detected
          </span>
          <span>·</span>
          <span data-testid="lsp-active-count">
            {lspStatus?.activeServerCount ?? 0} running (lazy)
          </span>
          <InfoTooltip
            label="Code Intelligence"
            text="Attaches lazily to local language servers for compiler diagnostics and semantic symbol navigation. Zero processes start at boot; idle servers stop after 10 minutes."
          />
        </div>

        <Button
          variant="ghost"
          size="sm"
          disabled={lspLoading || saving}
          data-testid="lsp-refresh-button"
          onClick={() => void handleRefresh()}
        >
          <RefreshCw
            className={`h-3.5 w-3.5 ${lspLoading ? "animate-spin" : ""}`}
            strokeWidth={1.5}
          />
          Refresh
        </Button>
      </div>

      {error && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-[12px] text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span className="min-w-0 flex-1">{error}</span>
        </div>
      )}

      {notice && (
        <div className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-success-bg)] px-3 py-2 text-[12px] text-[var(--ds-success-text)]">
          <Check className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{notice}</span>
        </div>
      )}

      <section className="divide-y divide-[var(--ds-border-color)] rounded-[12px] bg-[var(--ds-bg-surface)] px-4">
        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Enable LSP Intelligence
            </span>
            <InfoTooltip
              label="Enable LSP Intelligence"
              text="Allow read-only semantic tools (diagnostics, definition, references, hover)."
            />
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={lspStatus?.enabled ?? true}
            aria-label="Enable LSP Intelligence"
            data-testid="lsp-enabled-toggle"
            disabled={!lspStatus || saving}
            onClick={handleToggleEnabled}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-50 ${
              (lspStatus?.enabled ?? true) ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                (lspStatus?.enabled ?? true) ? "translate-x-[16px]" : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Auto-diagnostics after edits
            </span>
            <InfoTooltip
              label="Auto-diagnostics after edits"
              text="Attach compiler errors and warnings directly to edit and write_file results (bounded 600 ms)."
            />
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={lspStatus?.autoDiagnostics ?? true}
            aria-label="Auto-diagnostics after edits"
            data-testid="lsp-auto-diagnostics-toggle"
            disabled={!lspStatus?.enabled || saving}
            onClick={handleToggleAutoDiagnostics}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
              (lspStatus?.autoDiagnostics ?? true) && (lspStatus?.enabled ?? true)
                ? "bg-[var(--ds-accent)]"
                : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                (lspStatus?.autoDiagnostics ?? true) && (lspStatus?.enabled ?? true)
                  ? "translate-x-[16px]"
                  : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>
      </section>

      <section className="space-y-2">
        <div className="flex items-center gap-2 text-[11px] font-medium tracking-wider text-[var(--ds-text-muted)] uppercase">
          <Code2 className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Language Servers</span>
        </div>

        <div className="divide-y divide-[var(--ds-border-color)]">
          {(lspStatus?.servers ?? []).map((server) => {
            const badge = serverStatusBadge(server);
            const isEditing = editingLang === server.language;
            return (
              <div
                key={server.language}
                data-testid={`lsp-server-row-${server.language}`}
                className="flex flex-col gap-2 py-3"
              >
                <div className="flex items-center justify-between gap-3">
                  <div className="min-w-0 flex-1 space-y-0.5">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                        {server.displayName}
                      </span>
                      <Badge variant={badge.variant} dotColor={badge.dotColor}>
                        {badge.label}
                      </Badge>
                      {server.version && (
                        <span className="truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                          {server.version}
                        </span>
                      )}
                    </div>
                    <p className="truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                      {server.binaryPath
                        ? server.binaryPath
                        : server.customBinaryPath
                          ? `Custom path not found: ${server.customBinaryPath}`
                          : server.installHint}
                    </p>
                  </div>

                  <button
                    type="button"
                    data-testid={`lsp-override-btn-${server.language}`}
                    onClick={() => (isEditing ? setEditingLang(null) : openPathEditor(server))}
                    className="ds-focus-ring shrink-0 cursor-pointer rounded-[6px] px-2 py-1 text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  >
                    {isEditing ? "Cancel" : server.customBinaryPath ? "Edit path" : "Custom path"}
                  </button>
                </div>

                {isEditing && (
                  <form
                    className="flex items-center gap-2 pt-1"
                    onSubmit={(event) => {
                      event.preventDefault();
                      void handleSaveCustomPath(server.language, pathDraft);
                    }}
                  >
                    <Input
                      value={pathDraft}
                      onChange={(e) => setPathDraft(e.target.value)}
                      placeholder={`Path to ${server.displayName} language server binary`}
                      data-testid={`lsp-override-input-${server.language}`}
                      className="flex-1 font-mono text-[12px]"
                    />
                    <Button
                      type="submit"
                      size="sm"
                      disabled={saving}
                      data-testid={`lsp-override-save-${server.language}`}
                    >
                      Save
                    </Button>
                    {server.customBinaryPath && (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        disabled={saving}
                        data-testid={`lsp-override-clear-${server.language}`}
                        onClick={() => void handleSaveCustomPath(server.language, null)}
                      >
                        <X className="h-3.5 w-3.5" strokeWidth={1.5} />
                        Clear
                      </Button>
                    )}
                  </form>
                )}
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}

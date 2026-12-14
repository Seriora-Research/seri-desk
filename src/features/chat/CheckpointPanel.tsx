import {
  AlertCircle,
  Check,
  History,
  RotateCcw,
  ShieldCheck,
  Trash2,
  Undo2,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { CheckpointRecord, RestoreOutcome, RestorePlan } from "../../bindings/tauri";
import { Badge, Button } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

export interface CheckpointPanelProps {
  sessionId: string;
  open: boolean;
  disabled?: boolean;
  onClose: () => void;
}

function formatRelativeTime(createdAtMs: number): string {
  const diffSec = Math.max(0, Math.floor((Date.now() - createdAtMs) / 1000));
  if (diffSec < 60) return "just now";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
  return new Date(createdAtMs).toLocaleDateString();
}

function formatOutcomeSummary(outcome: RestoreOutcome): string {
  const parts: string[] = [];
  if (outcome.restored.length > 0) parts.push(`${outcome.restored.length} restored`);
  if (outcome.deleted.length > 0) parts.push(`${outcome.deleted.length} deleted`);
  if (outcome.preserved.length > 0) parts.push(`${outcome.preserved.length} preserved`);
  return parts.length > 0 ? parts.join(" · ") : "Workspace already matched checkpoint";
}

export function CheckpointPanel({
  sessionId,
  open,
  disabled = false,
  onClose,
}: CheckpointPanelProps) {
  const checkpointsBySession = useAppSelector((s) => s.checkpointsBySession);
  const loadCheckpoints = useAppSelector((s) => s.loadCheckpoints);
  const previewRestore = useAppSelector((s) => s.previewRestore);
  const restoreCheckpoint = useAppSelector((s) => s.restoreCheckpoint);
  const undoLastCheckpoint = useAppSelector((s) => s.undoLastCheckpoint);

  const [selectedCheckpoint, setSelectedCheckpoint] = useState<CheckpointRecord | null>(null);
  const [plan, setPlan] = useState<RestorePlan | null>(null);
  const [busy, setBusy] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);
  const [lastOutcome, setLastOutcome] = useState<RestoreOutcome | null>(null);
  const lastSessionIdRef = useRef(sessionId);

  const checkpoints = checkpointsBySession[sessionId] ?? [];
  const ordered = [...checkpoints].sort((a, b) => b.seq - a.seq);
  const hasMutation = checkpoints.some((cp) => cp.kind === "mutation");

  useEffect(() => {
    if (!open) return;
    setLocalError(null);
    void loadCheckpoints(sessionId);
  }, [loadCheckpoints, open, sessionId]);

  useEffect(() => {
    if (lastSessionIdRef.current !== sessionId) {
      lastSessionIdRef.current = sessionId;
      setSelectedCheckpoint(null);
      setPlan(null);
      setLocalError(null);
      setLastOutcome(null);
    }
  }, [sessionId]);

  if (!open) {
    return null;
  }

  const handlePreview = async (cp: CheckpointRecord) => {
    setBusy(true);
    setLocalError(null);
    setLastOutcome(null);
    try {
      const nextPlan = await previewRestore(sessionId, cp.id);
      setSelectedCheckpoint(cp);
      setPlan(nextPlan);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmRestore = async () => {
    if (!selectedCheckpoint) return;
    setBusy(true);
    setLocalError(null);
    try {
      const outcome = await restoreCheckpoint(sessionId, selectedCheckpoint.id);
      setLastOutcome(outcome);
      setSelectedCheckpoint(null);
      setPlan(null);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleUndoLast = async () => {
    setBusy(true);
    setLocalError(null);
    setSelectedCheckpoint(null);
    setPlan(null);
    try {
      const outcome = await undoLastCheckpoint(sessionId);
      setLastOutcome(outcome);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <aside
      data-testid="checkpoint-panel"
      aria-label="Session checkpoints"
      className="border-b border-[var(--ds-border-color)] bg-[var(--ds-bg-elevated)] px-4 py-3"
    >
      <div className="mx-auto flex w-full max-w-3xl flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <History className="h-3.5 w-3.5 text-[var(--ds-text-secondary)]" strokeWidth={1.5} />
            <h3 className="text-xs font-medium text-[var(--ds-text-primary)]">Checkpoints</h3>
            <Badge variant="muted">{ordered.length}</Badge>
          </div>

          <div className="flex items-center gap-1.5">
            <Button
              variant="secondary"
              size="sm"
              data-testid="undo-last-btn"
              disabled={disabled || busy || !hasMutation}
              onClick={() => void handleUndoLast()}
            >
              <Undo2 className="h-3 w-3" strokeWidth={1.5} />
              <span>Undo last change</span>
            </Button>

            <Button
              variant="ghost"
              size="icon"
              aria-label="Close checkpoints panel"
              onClick={onClose}
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.5} />
            </Button>
          </div>
        </div>

        {localError && (
          <div
            role="alert"
            className="ds-border flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
          >
            <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
            <span>{localError}</span>
          </div>
        )}

        {lastOutcome && (
          <div
            data-testid="checkpoint-outcome"
            className="ds-border flex items-center gap-2 rounded-[6px] bg-[var(--ds-success-bg)] px-3 py-2 text-xs text-[var(--ds-success-text)]"
          >
            <Check className="h-3.5 w-3.5 shrink-0" strokeWidth={1.75} />
            <span>{formatOutcomeSummary(lastOutcome)}</span>
          </div>
        )}

        {plan && selectedCheckpoint && (
          <div
            data-testid="checkpoint-restore-preview"
            className="ds-border rounded-[12px] bg-[var(--ds-bg-canvas)] p-3"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="text-xs font-medium text-[var(--ds-text-primary)]">
                  Restore preview: {selectedCheckpoint.summary}
                </div>
                <div className="text-[11px] text-[var(--ds-text-muted)]">
                  A pre-undo checkpoint will be saved before modifying disk files.
                </div>
              </div>
              <div className="flex items-center gap-1.5">
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={busy}
                  onClick={() => {
                    setSelectedCheckpoint(null);
                    setPlan(null);
                  }}
                >
                  Cancel
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  data-testid="confirm-restore-btn"
                  disabled={disabled || busy}
                  onClick={() => void handleConfirmRestore()}
                >
                  <RotateCcw className="h-3 w-3" strokeWidth={1.5} />
                  <span>Restore</span>
                </Button>
              </div>
            </div>

            {plan.entries.length === 0 ? (
              <p className="mt-2.5 text-xs text-[var(--ds-text-muted)]">
                No file changes are required to match this checkpoint.
              </p>
            ) : (
              <ul className="mt-2.5 flex max-h-48 flex-col gap-1.5 overflow-y-auto">
                {plan.entries.map((entry) => {
                  const badge =
                    entry.action === "restore" ? (
                      <Badge className="bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]">
                        <RotateCcw className="h-2.5 w-2.5" strokeWidth={1.5} />
                        <span>Restore</span>
                      </Badge>
                    ) : entry.action === "delete" ? (
                      <Badge className="bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]">
                        <Trash2 className="h-2.5 w-2.5" strokeWidth={1.5} />
                        <span>Delete</span>
                      </Badge>
                    ) : (
                      <Badge className="bg-[var(--ds-warning-bg)] text-[var(--ds-warning-text)]">
                        <ShieldCheck className="h-2.5 w-2.5" strokeWidth={1.5} />
                        <span>Preserve</span>
                      </Badge>
                    );

                  return (
                    <li
                      key={`${entry.action}:${entry.path}`}
                      data-testid={`restore-entry-${entry.action}`}
                      className="ds-border flex flex-wrap items-center justify-between gap-2 rounded-[6px] bg-[var(--ds-bg-elevated)] px-2.5 py-1.5"
                    >
                      <div className="flex min-w-0 items-center gap-2">
                        {badge}
                        <span className="truncate font-mono text-[11px] text-[var(--ds-text-primary)]">
                          {entry.path}
                        </span>
                      </div>
                      <span className="text-[11px] text-[var(--ds-text-muted)]">
                        {entry.reason}
                      </span>
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        )}

        {ordered.length === 0 ? (
          <p className="py-1 text-xs text-[var(--ds-text-muted)]">
            No file checkpoints recorded in this session yet.
          </p>
        ) : (
          <ul className="flex max-h-52 flex-col gap-1.5 overflow-y-auto">
            {ordered.map((cp) => (
              <li
                key={cp.id}
                data-testid="checkpoint-item"
                className="ds-border flex flex-wrap items-center justify-between gap-2 rounded-[6px] bg-[var(--ds-bg-canvas)] px-3 py-2"
              >
                <div className="flex min-w-0 items-center gap-2">
                  <Badge variant={cp.kind === "pre-undo" ? "muted" : "default"}>{cp.kind}</Badge>
                  <span className="truncate font-mono text-xs text-[var(--ds-text-primary)]">
                    {cp.summary}
                  </span>
                  <span className="shrink-0 font-mono text-[10px] text-[var(--ds-text-muted)]">
                    {formatRelativeTime(cp.createdAtMs)}
                  </span>
                </div>

                {cp.kind !== "barrier" && (
                  <Button
                    variant="ghost"
                    size="sm"
                    data-testid="preview-restore-btn"
                    disabled={disabled || busy}
                    onClick={() => void handlePreview(cp)}
                    className="h-6 px-2 text-[11px]"
                  >
                    Preview restore
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>
    </aside>
  );
}

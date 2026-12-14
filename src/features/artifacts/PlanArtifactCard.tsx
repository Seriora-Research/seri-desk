import { Check, ChevronDown, ChevronRight, FileText, MessageSquareText, X } from "lucide-react";
import { useState } from "react";
import type { PlanRecord_Serialize, PlanStatus } from "../../bindings/tauri";
import { Badge, Button } from "../../components/ui";
import { MarkdownContent } from "../chat/MarkdownContent";

export interface PlanArtifactCardProps {
  plan: PlanRecord_Serialize;
  disabled?: boolean;
  onApprove: (plan: PlanRecord_Serialize) => Promise<void>;
  onRequestChanges: (plan: PlanRecord_Serialize, feedback: string) => Promise<void>;
  onDecline: (plan: PlanRecord_Serialize) => Promise<void>;
}

const STATUS_META: Record<PlanStatus, { label: string; dotClassName: string; className: string }> =
  {
    pending: {
      label: "Pending",
      dotClassName: "bg-[var(--ds-status-blue)]",
      className: "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)]",
    },
    approved: {
      label: "Approved",
      dotClassName: "bg-[var(--ds-status-green-mid)]",
      className: "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]",
    },
    declined: {
      label: "Declined",
      dotClassName: "bg-[var(--ds-status-red)]",
      className: "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]",
    },
    superseded: {
      label: "Superseded",
      dotClassName: "bg-[var(--ds-text-muted)]",
      className: "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)]",
    },
  };

export function PlanArtifactCard({
  plan,
  disabled = false,
  onApprove,
  onRequestChanges,
  onDecline,
}: PlanArtifactCardProps) {
  const [expanded, setExpanded] = useState(plan.status === "pending");
  const [requestingChanges, setRequestingChanges] = useState(false);
  const [feedback, setFeedback] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const statusMeta = STATUS_META[plan.status];
  const isPending = plan.status === "pending";

  const handleApprove = async () => {
    if (disabled || submitting) return;
    setSubmitting(true);
    try {
      await onApprove(plan);
    } finally {
      setSubmitting(false);
    }
  };

  const handleDecline = async () => {
    if (disabled || submitting) return;
    setSubmitting(true);
    try {
      setRequestingChanges(false);
      await onDecline(plan);
    } finally {
      setSubmitting(false);
    }
  };

  const handleSubmitFeedback = async () => {
    const trimmed = feedback.trim();
    if (disabled || submitting || trimmed.length === 0) return;
    setSubmitting(true);
    try {
      await onRequestChanges(plan, trimmed);
      setFeedback("");
      setRequestingChanges(false);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <section
      data-testid="plan-artifact-card"
      data-plan-id={plan.id}
      data-plan-status={plan.status}
      aria-label={`Plan artifact: ${plan.title}`}
      className="ds-border w-full overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)]"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ds-border-color)] bg-[var(--ds-bg-recessed)] px-4 py-2.5">
        <button
          type="button"
          onClick={() => setExpanded((prev) => !prev)}
          aria-expanded={expanded}
          className="ds-focus-ring flex min-w-0 flex-1 items-center gap-2 rounded-[6px] text-left"
        >
          {expanded ? (
            <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" />
          )}
          <FileText className="h-3.5 w-3.5 shrink-0 text-[var(--ds-accent)]" strokeWidth={1.5} />
          <span className="shrink-0 font-mono text-[10px] tracking-wide text-[var(--ds-text-muted)] uppercase">
            Plan Artifact
          </span>
          <span className="truncate text-xs font-medium text-[var(--ds-text-primary)]">
            {plan.title}
          </span>
        </button>

        <Badge className={statusMeta.className}>
          <span aria-hidden="true" className={`h-2 w-2 rounded-full ${statusMeta.dotClassName}`} />
          <span>{statusMeta.label}</span>
        </Badge>
      </div>

      {expanded && (
        <div className="px-4 py-3.5 text-sm">
          <MarkdownContent content={plan.markdown} />
        </div>
      )}

      {plan.feedback && (
        <div className="border-t border-[var(--ds-border-color)] bg-[var(--ds-bg-canvas)] px-4 py-2 text-xs text-[var(--ds-text-secondary)]">
          <span className="font-mono text-[10px] text-[var(--ds-text-muted)] uppercase">
            Feedback:{" "}
          </span>
          <span>{plan.feedback}</span>
        </div>
      )}

      {isPending && (
        <div className="border-t border-[var(--ds-border-color)] bg-[var(--ds-bg-canvas)] px-4 py-3">
          {requestingChanges && (
            <div className="mb-3 flex flex-col gap-2">
              <textarea
                rows={3}
                value={feedback}
                data-testid="plan-feedback-input"
                aria-label="Plan revision feedback"
                placeholder="Describe what should change in this plan..."
                disabled={disabled || submitting}
                onChange={(e) => setFeedback(e.target.value)}
                className="ds-input w-full resize-y px-3 py-2 text-xs"
              />
              <div className="flex items-center justify-end gap-2">
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={submitting}
                  onClick={() => {
                    setRequestingChanges(false);
                    setFeedback("");
                  }}
                >
                  Cancel
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  data-testid="plan-feedback-submit"
                  disabled={disabled || submitting || feedback.trim().length === 0}
                  onClick={() => void handleSubmitFeedback()}
                >
                  Send feedback
                </Button>
              </div>
            </div>
          )}

          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="primary"
              size="sm"
              data-testid="plan-approve-btn"
              disabled={disabled || submitting}
              onClick={() => void handleApprove()}
            >
              <Check className="h-3.5 w-3.5" strokeWidth={1.75} />
              <span>Approve &amp; Execute</span>
            </Button>

            <Button
              variant="secondary"
              size="sm"
              data-testid="plan-changes-btn"
              disabled={disabled || submitting}
              onClick={() => setRequestingChanges((prev) => !prev)}
            >
              <MessageSquareText className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Request Changes</span>
            </Button>

            <Button
              variant="danger"
              size="sm"
              data-testid="plan-decline-btn"
              disabled={disabled || submitting}
              onClick={() => void handleDecline()}
              className="ml-auto"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Decline</span>
            </Button>
          </div>
        </div>
      )}
    </section>
  );
}

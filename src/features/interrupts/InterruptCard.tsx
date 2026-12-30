import {
  Check,
  Clock,
  Globe,
  Hand,
  HelpCircle,
  ListChecks,
  Lock,
  Settings,
  Shield,
  ShieldAlert,
  Terminal,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import type {
  BrowserHandoffAction,
  InterruptRequest_Deserialize,
  InterruptResponse_Deserialize,
  PermissionDecisionKind,
  PlanQuestionAnswer_Deserialize,
  PlanQuestionPrompt,
  TerminalHandoffAction,
} from "../../bindings/tauri";
import { Badge, Button, Input } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";

export interface InterruptCardProps {
  request: InterruptRequest_Deserialize;
  onResolve: (interruptId: string, response: InterruptResponse_Deserialize) => Promise<void>;
  isGeneralWorkspace?: boolean;
  isRemote?: boolean;
  onOpenPermissions?: () => void;
  onFocusBrowser?: () => void;
  onFocusTerminal?: (terminalId: string) => void;
}

type PermissionApprovalReq = Extract<InterruptRequest_Deserialize, { kind: "permission-approval" }>;
type AskUserReq = Extract<InterruptRequest_Deserialize, { kind: "ask-user" }>;
type PlanQuestionsReq = Extract<InterruptRequest_Deserialize, { kind: "plan-questions" }>;
type BrowserHandoffReq = Extract<InterruptRequest_Deserialize, { kind: "browser-handoff" }>;
type TerminalHandoffReq = Extract<InterruptRequest_Deserialize, { kind: "terminal-handoff" }>;

function PermissionApprovalCard({
  request,
  onResolve,
  isGeneralWorkspace = false,
  isRemote = false,
  onOpenPermissions,
}: {
  request: PermissionApprovalReq;
  onResolve: InterruptCardProps["onResolve"];
  isGeneralWorkspace?: boolean;
  isRemote?: boolean;
  onOpenPermissions?: () => void;
}) {
  const [note, setNote] = useState("");
  const [noteOpen, setNoteOpen] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const lastInterruptIdRef = useRef(request.interruptId);

  const submitDecision = useCallback(
    async (decision: PermissionDecisionKind, grantedPrefix: string | null = null) => {
      if (submitting) return;
      setSubmitting(true);
      try {
        const trimmedNote = note.trim();
        await onResolve(request.interruptId, {
          kind: "permission-decision",
          decision,
          note: trimmedNote.length > 0 ? trimmedNote : null,
          grantedPrefix,
        });
      } finally {
        setSubmitting(false);
      }
    },
    [note, onResolve, request.interruptId, submitting],
  );

  useEffect(() => {
    if (lastInterruptIdRef.current !== request.interruptId) {
      lastInterruptIdRef.current = request.interruptId;
      setNote("");
      setNoteOpen(false);
      setSubmitting(false);
    }
  }, [request.interruptId]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing) return;
      if (document.querySelector('[role="dialog"]')) return;
      const target = event.target as HTMLElement | null;
      const isOtherButton = target instanceof HTMLButtonElement;
      if (event.key === "Escape") {
        event.preventDefault();
        void submitDecision("deny");
      } else if (event.key === "Enter" && !event.shiftKey && !isOtherButton) {
        event.preventDefault();
        void submitDecision("allow-once");
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [submitDecision]);

  const suggestedPrefix = request.suggestedShellPrefix?.trim() || null;
  const trimmedDetail = request.detail.trim();
  const showDetail = trimmedDetail.length > 0 && !request.summary.includes(trimmedDetail);
  const isShellDetail = request.toolName === "shell" || request.category === "shell";
  const isAutomationProposal =
    request.category === "automation" ||
    request.toolName === "create_automation" ||
    request.toolName === "update_automation" ||
    request.toolName === "delete_automation";

  if (isAutomationProposal) {
    const isDelete = request.toolName === "delete_automation";
    const isUpdate = request.toolName === "update_automation";
    const detailLines = trimmedDetail
      .split("\n")
      .map((line) => line.trim())
      .filter(Boolean);
    const primaryLabel = isDelete
      ? "Delete Automation"
      : isUpdate
        ? "Save Changes"
        : "Create & Turn On";

    return (
      <section
        data-testid="automation-proposal-card"
        aria-label="Automation confirmation"
        className="ds-border w-full rounded-[12px] border-l-2 border-l-[var(--ds-accent)] bg-[var(--ds-bg-elevated)] px-4 py-3"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex min-w-0 items-center gap-2">
            <Clock className="h-4 w-4 shrink-0 text-[var(--ds-accent)]" strokeWidth={1.7} />
            <span className="truncate text-[13.5px] font-semibold text-[var(--ds-text-primary)]">
              {request.summary}
            </span>
          </div>
          {!isDelete && (
            <Badge dotColor="var(--ds-status-green-mid)">
              <Shield className="h-2.5 w-2.5" strokeWidth={1.8} />
              <span>Read-only safe</span>
            </Badge>
          )}
        </div>

        {detailLines.length > 0 && (
          <div className="mt-2.5 flex flex-col gap-1.5 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2 text-[12px] text-[var(--ds-text-secondary)]">
            {detailLines.map((line) => {
              const colonIdx = line.indexOf(":");
              if (colonIdx > 0 && colonIdx < 24) {
                const label = line.slice(0, colonIdx);
                const val = line.slice(colonIdx + 1).trim();
                return (
                  <div key={line} className="flex flex-wrap items-baseline gap-1.5">
                    <span className="text-[11px] font-medium text-[var(--ds-text-muted)]">
                      {label}:
                    </span>
                    <span className="text-[var(--ds-text-primary)]">{val}</span>
                  </div>
                );
              }
              return (
                <p key={line} className="leading-relaxed text-[var(--ds-text-primary)]">
                  {line}
                </p>
              );
            })}
          </div>
        )}

        <div className="mt-3 flex flex-wrap items-center gap-2">
          <Button
            variant={isDelete ? "danger" : "primary"}
            size="sm"
            data-testid="interrupt-allow-once"
            disabled={submitting}
            onClick={() => void submitDecision("allow-once")}
          >
            <Check className="h-3.5 w-3.5" strokeWidth={1.9} />
            <span>{primaryLabel}</span>
          </Button>
          <Button
            variant="ghost"
            size="sm"
            data-testid="interrupt-deny"
            disabled={submitting}
            onClick={() => void submitDecision("deny")}
          >
            Decline
          </Button>
          <span className="ml-auto font-mono text-[10.5px] text-[var(--ds-text-muted)]">
            Enter · Esc
          </span>
        </div>
      </section>
    );
  }

  return (
    <section
      data-testid="interrupt-card"
      aria-label="Permission approval request"
      className="ds-border w-full rounded-[12px] border-l-2 border-l-[var(--ds-status-orange)] bg-[var(--ds-bg-elevated)] px-3.5 py-2.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          <ShieldAlert
            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-orange)]"
            strokeWidth={1.65}
          />
          <span className="truncate text-[13px] font-medium text-[var(--ds-text-primary)]">
            {request.summary}
          </span>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">Enter · Esc</span>
          {onOpenPermissions && (
            <button
              type="button"
              data-testid="interrupt-permissions-settings-btn"
              aria-label="Permission settings"
              title="Configure permissions"
              onClick={onOpenPermissions}
              className="ds-focus-ring inline-flex h-5 w-5 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <Settings className="h-3 w-3" strokeWidth={1.65} />
            </button>
          )}
        </div>
      </div>

      {showDetail &&
        (isShellDetail ? (
          <pre className="mt-2 max-h-32 overflow-auto rounded-[6px] bg-[var(--ds-bg-recessed)] px-2.5 py-1.5 font-mono text-[11.5px] leading-relaxed whitespace-pre-wrap break-all text-[var(--ds-text-secondary)]">
            {trimmedDetail}
          </pre>
        ) : (
          <p className="mt-1.5 text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
            {trimmedDetail}
          </p>
        ))}

      {noteOpen && (
        <div className="mt-2">
          <Input
            value={note}
            data-testid="interrupt-note-input"
            aria-label="Optional decision note"
            placeholder="Optional note or guidance..."
            disabled={submitting}
            onChange={(e) => setNote(e.target.value)}
            className="h-7 text-xs"
          />
        </div>
      )}

      <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
        <Button
          variant="primary"
          size="sm"
          data-testid="interrupt-allow-once"
          disabled={submitting}
          onClick={() => void submitDecision("allow-once")}
        >
          Allow once
        </Button>

        {!isRemote && request.allowProjectGrant && (
          <Button
            variant="secondary"
            size="sm"
            data-testid="interrupt-allow-project"
            title={
              isGeneralWorkspace
                ? "Always allow this tool in Conversations"
                : "Always allow this tool in this project"
            }
            disabled={submitting}
            onClick={() => void submitDecision("allow-project")}
          >
            {isGeneralWorkspace ? "Always allow" : "Allow for project"}
          </Button>
        )}

        {!isRemote && suggestedPrefix && (
          <Button
            variant="secondary"
            size="sm"
            data-testid="interrupt-allow-prefix"
            disabled={submitting}
            onClick={() => void submitDecision("allow-prefix", suggestedPrefix)}
          >
            Allow &ldquo;{suggestedPrefix}&rdquo;
          </Button>
        )}

        {!noteOpen && (
          <button
            type="button"
            data-testid="interrupt-add-note-btn"
            disabled={submitting}
            onClick={() => setNoteOpen(true)}
            className="ds-focus-ring rounded-[6px] px-2 py-1 text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-45"
          >
            + Note
          </button>
        )}

        <Button
          variant="danger"
          size="sm"
          data-testid="interrupt-deny"
          disabled={submitting}
          onClick={() => void submitDecision("deny")}
          className="ml-auto"
        >
          Deny
        </Button>
      </div>
    </section>
  );
}

function AskUserCard({
  request,
  onResolve,
}: {
  request: AskUserReq;
  onResolve: InterruptCardProps["onResolve"];
}) {
  const [selected, setSelected] = useState<string[]>([]);
  const [otherText, setOtherText] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const toggleOption = (option: string) => {
    if (request.multiSelect) {
      setSelected((prev) =>
        prev.includes(option) ? prev.filter((item) => item !== option) : [...prev, option],
      );
    } else {
      setSelected((prev) => (prev[0] === option ? [] : [option]));
      setOtherText("");
    }
  };

  const trimmedOther = otherText.trim();
  const canSubmit =
    !submitting && (selected.length > 0 || (request.allowOther && trimmedOther.length > 0));

  const handleSubmit = async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    try {
      await onResolve(request.interruptId, {
        kind: "ask-user-answer",
        selected,
        otherText: request.allowOther && trimmedOther.length > 0 ? trimmedOther : null,
        cancelled: false,
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleCancel = async () => {
    if (submitting) return;
    setSubmitting(true);
    try {
      await onResolve(request.interruptId, {
        kind: "ask-user-answer",
        selected: [],
        otherText: null,
        cancelled: true,
      });
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <section
      data-testid="ask-user-card"
      aria-label="Agent question"
      className="ds-border-medium w-full rounded-[12px] bg-[var(--ds-bg-elevated)] p-4"
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <HelpCircle className="h-4 w-4 text-[var(--ds-accent)]" strokeWidth={1.5} />
          <span className="font-mono text-[10px] tracking-wide text-[var(--ds-text-muted)] uppercase">
            Question
          </span>
          {request.multiSelect && <Badge variant="muted">Multi-select</Badge>}
        </div>
      </div>

      <p className="mt-2 text-xs font-medium text-[var(--ds-text-primary)]">{request.question}</p>

      <div className="mt-3 flex flex-wrap gap-2">
        {request.options.map((option) => {
          const active = selected.includes(option);
          return (
            <button
              key={option}
              type="button"
              disabled={submitting}
              aria-pressed={active}
              onClick={() => toggleOption(option)}
              className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[8px] px-3 py-1.5 text-xs transition-colors ${
                active
                  ? "bg-[var(--ds-bg-selected)] font-medium text-[var(--ds-text-primary)]"
                  : "bg-[var(--ds-bg-canvas)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              {active && <Check className="h-3 w-3 text-[var(--ds-accent)]" strokeWidth={2} />}
              <span>{option}</span>
            </button>
          );
        })}
      </div>

      {request.allowOther && (
        <div className="mt-3">
          <Input
            value={otherText}
            data-testid="ask-user-other-input"
            aria-label="Other response"
            placeholder="Other..."
            disabled={submitting}
            onChange={(e) => {
              const next = e.target.value;
              setOtherText(next);
              if (!request.multiSelect && next.trim().length > 0) {
                setSelected([]);
              }
            }}
            className="h-8 text-xs"
          />
        </div>
      )}

      <div className="mt-3.5 flex items-center gap-2">
        <Button
          variant="primary"
          size="sm"
          data-testid="ask-user-submit"
          disabled={!canSubmit}
          onClick={() => void handleSubmit()}
        >
          Submit
        </Button>
        <Button
          variant="ghost"
          size="sm"
          data-testid="ask-user-cancel"
          disabled={submitting}
          onClick={() => void handleCancel()}
        >
          Cancel
        </Button>
      </div>
    </section>
  );
}

interface QuestionDraft {
  selected: string[];
  otherText: string;
}

function PlanQuestionsCard({
  request,
  onResolve,
}: {
  request: PlanQuestionsReq;
  onResolve: InterruptCardProps["onResolve"];
}) {
  const [drafts, setDrafts] = useState<Record<string, QuestionDraft>>(() => {
    const initial: Record<string, QuestionDraft> = {};
    for (const q of request.questions) {
      initial[q.id] = { selected: [], otherText: "" };
    }
    return initial;
  });
  const [submitting, setSubmitting] = useState(false);

  const toggleOption = (prompt: PlanQuestionPrompt, option: string) => {
    setDrafts((prev) => {
      const current = prev[prompt.id] ?? { selected: [], otherText: "" };
      if (prompt.multiSelect) {
        const nextSelected = current.selected.includes(option)
          ? current.selected.filter((item) => item !== option)
          : [...current.selected, option];
        return { ...prev, [prompt.id]: { ...current, selected: nextSelected } };
      }
      const nextSelected = current.selected[0] === option ? [] : [option];
      return { ...prev, [prompt.id]: { selected: nextSelected, otherText: "" } };
    });
  };

  const setOtherText = (prompt: PlanQuestionPrompt, value: string) => {
    setDrafts((prev) => {
      const current = prev[prompt.id] ?? { selected: [], otherText: "" };
      const nextSelected = !prompt.multiSelect && value.trim().length > 0 ? [] : current.selected;
      return { ...prev, [prompt.id]: { selected: nextSelected, otherText: value } };
    });
  };

  const allAnswered = request.questions.every((q) => {
    const draft = drafts[q.id];
    if (!draft) return false;
    return draft.selected.length > 0 || (q.allowOther && draft.otherText.trim().length > 0);
  });

  const handleSubmit = async () => {
    if (submitting || !allAnswered) return;
    setSubmitting(true);
    try {
      const answers: PlanQuestionAnswer_Deserialize[] = request.questions.map((q) => {
        const draft = drafts[q.id] ?? { selected: [], otherText: "" };
        const trimmedOther = draft.otherText.trim();
        return {
          id: q.id,
          selected: draft.selected,
          otherText: q.allowOther && trimmedOther.length > 0 ? trimmedOther : null,
        };
      });
      await onResolve(request.interruptId, {
        kind: "plan-questions-answer",
        answers,
        cancelled: false,
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleCancel = async () => {
    if (submitting) return;
    setSubmitting(true);
    try {
      await onResolve(request.interruptId, {
        kind: "plan-questions-answer",
        answers: [],
        cancelled: true,
      });
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <section
      data-testid="plan-questions-card"
      aria-label="Planning questions"
      className="ds-border-medium w-full rounded-[12px] bg-[var(--ds-bg-elevated)] p-4"
    >
      <div className="flex items-center gap-2">
        <ListChecks className="h-4 w-4 text-[var(--ds-accent)]" strokeWidth={1.5} />
        <span className="font-mono text-[10px] tracking-wide text-[var(--ds-text-muted)] uppercase">
          Planning Questions
        </span>
        <Badge variant="muted">{request.questions.length}</Badge>
      </div>

      <div className="mt-3 flex flex-col gap-4">
        {request.questions.map((prompt, idx) => {
          const draft = drafts[prompt.id] ?? { selected: [], otherText: "" };
          return (
            <div
              key={prompt.id}
              data-testid={`plan-question-${prompt.id}`}
              className="rounded-[12px] bg-[var(--ds-bg-surface)] p-3"
            >
              <div className="flex items-center justify-between gap-2">
                <p className="text-xs font-medium text-[var(--ds-text-primary)]">
                  {idx + 1}. {prompt.question}
                </p>
                {prompt.multiSelect && <Badge variant="muted">Multi</Badge>}
              </div>

              <div className="mt-2.5 flex flex-wrap gap-1.5">
                {prompt.options.map((option) => {
                  const active = draft.selected.includes(option);
                  return (
                    <button
                      key={option}
                      type="button"
                      disabled={submitting}
                      aria-pressed={active}
                      onClick={() => toggleOption(prompt, option)}
                      className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[8px] px-2.5 py-1 text-xs transition-colors ${
                        active
                          ? "bg-[var(--ds-bg-selected)] font-medium text-[var(--ds-text-primary)]"
                          : "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      {active && (
                        <Check className="h-3 w-3 text-[var(--ds-accent)]" strokeWidth={2} />
                      )}
                      <span>{option}</span>
                    </button>
                  );
                })}
              </div>

              {prompt.allowOther && (
                <div className="mt-2.5">
                  <Input
                    value={draft.otherText}
                    data-testid={`plan-question-other-${prompt.id}`}
                    aria-label={`Custom answer for ${prompt.question}`}
                    placeholder="Other..."
                    disabled={submitting}
                    onChange={(e) => setOtherText(prompt, e.target.value)}
                    className="h-7 text-xs"
                  />
                </div>
              )}
            </div>
          );
        })}
      </div>

      <div className="mt-4 flex items-center gap-2">
        <Button
          variant="primary"
          size="sm"
          data-testid="plan-questions-submit"
          disabled={submitting || !allAnswered}
          onClick={() => void handleSubmit()}
        >
          Submit Answers
        </Button>
        <Button
          variant="ghost"
          size="sm"
          data-testid="plan-questions-cancel"
          disabled={submitting}
          onClick={() => void handleCancel()}
        >
          Cancel
        </Button>
      </div>
    </section>
  );
}

function BrowserHandoffCard({
  request,
  onResolve,
  onFocusBrowser,
}: {
  request: BrowserHandoffReq;
  onResolve: InterruptCardProps["onResolve"];
  onFocusBrowser?: () => void;
}) {
  const [note, setNote] = useState("");
  const [noteOpen, setNoteOpen] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  const submit = useCallback(
    async (action: BrowserHandoffAction) => {
      if (submitting) return;
      setSubmitting(true);
      try {
        const trimmed = note.trim();
        await onResolve(request.interruptId, {
          kind: "browser-handoff-decision",
          action,
          note: trimmed.length > 0 ? trimmed : null,
        });
      } finally {
        setSubmitting(false);
      }
    },
    [note, onResolve, request.interruptId, submitting],
  );

  return (
    <section
      data-testid="browser-handoff-card"
      aria-label="Browser human handoff request"
      className="ds-border w-full rounded-[12px] border-l-2 border-l-[var(--ds-text-primary)] bg-[var(--ds-bg-elevated)] px-3.5 py-3"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          <Hand className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" strokeWidth={1.65} />
          <span className="truncate text-[13px] font-medium text-[var(--ds-text-primary)]">
            {request.title}
          </span>
          <Badge variant="muted">{request.reason}</Badge>
        </div>
        {onFocusBrowser && (
          <button
            type="button"
            data-testid="browser-handoff-focus-btn"
            onClick={onFocusBrowser}
            className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2 py-0.5 text-[11px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <Globe className="h-3 w-3" strokeWidth={1.6} />
            <span>Open browser</span>
          </button>
        )}
      </div>

      <p className="mt-1.5 text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
        {request.instructions}
      </p>

      {noteOpen && (
        <div className="mt-2">
          <Input
            data-testid="browser-handoff-note-input"
            value={note}
            onChange={(e) => setNote(e.target.value)}
            placeholder="Optional note for the agent (e.g. 'picked delivery at 20:30')..."
            className="text-[12px]"
          />
        </div>
      )}

      <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <Button
            variant="primary"
            size="sm"
            data-testid="browser-handoff-card-continue"
            disabled={submitting}
            onClick={() => void submit("continue")}
          >
            <Check className="h-3.5 w-3.5" strokeWidth={2} />
            Done, continue
          </Button>
          {!noteOpen && (
            <button
              type="button"
              onClick={() => setNoteOpen(true)}
              className="ds-focus-ring cursor-pointer rounded-[6px] px-2 py-1 text-[11px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
            >
              + Note
            </button>
          )}
        </div>
        <Button
          variant="ghost"
          size="sm"
          data-testid="browser-handoff-card-cancel"
          disabled={submitting}
          onClick={() => void submit("cancel")}
        >
          Cancel
        </Button>
      </div>
    </section>
  );
}

function TerminalHandoffCard({
  request,
  onResolve,
  onFocusTerminal,
}: {
  request: TerminalHandoffReq;
  onResolve: InterruptCardProps["onResolve"];
  onFocusTerminal?: (terminalId: string) => void;
}) {
  const [note, setNote] = useState("");
  const [noteOpen, setNoteOpen] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  const isSecret = request.reason === "secret-prompt" || request.reason === "interactive-auth";

  const submit = useCallback(
    async (action: TerminalHandoffAction) => {
      if (submitting) return;
      setSubmitting(true);
      try {
        const trimmed = note.trim();
        await onResolve(request.interruptId, {
          kind: "terminal-handoff-decision",
          action,
          note: trimmed.length > 0 ? trimmed : null,
        });
      } finally {
        setSubmitting(false);
      }
    },
    [note, onResolve, request.interruptId, submitting],
  );

  return (
    <section
      data-testid="terminal-handoff-card"
      aria-label="Terminal human handoff request"
      className="ds-border w-full rounded-[12px] border-l-2 border-l-[var(--ds-status-orange)] bg-[var(--ds-bg-elevated)] px-3.5 py-3"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          {isSecret ? (
            <Lock
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-orange)]"
              strokeWidth={1.65}
            />
          ) : (
            <Terminal
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]"
              strokeWidth={1.65}
            />
          )}
          <span className="truncate text-[13px] font-medium text-[var(--ds-text-primary)]">
            {request.title}
          </span>
          <Badge variant="muted">{request.reason}</Badge>
        </div>
        {onFocusTerminal && (
          <button
            type="button"
            data-testid="terminal-handoff-open-btn"
            onClick={() => onFocusTerminal(request.terminalId)}
            className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
          >
            <Terminal className="h-3 w-3" strokeWidth={1.6} />
            <span>Open terminal</span>
          </button>
        )}
      </div>

      <p className="mt-1.5 text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
        {request.instructions}
      </p>

      {isSecret && (
        <p className="mt-1 text-[11px] text-[var(--ds-text-muted)]">
          Secret-blind quarantine active: what you type in the terminal stays hidden from the agent.
        </p>
      )}

      {noteOpen && (
        <div className="mt-2">
          <Input
            data-testid="terminal-handoff-note-input"
            value={note}
            onChange={(e) => setNote(e.target.value)}
            placeholder="Optional note for the agent (never paste secrets here)..."
            className="text-[12px]"
          />
        </div>
      )}

      <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <Button
            variant="primary"
            size="sm"
            data-testid="terminal-handoff-card-continue"
            disabled={submitting}
            onClick={() => void submit("continue")}
          >
            <Check className="h-3.5 w-3.5" strokeWidth={2} />
            Done, continue
          </Button>
          {!noteOpen && (
            <button
              type="button"
              onClick={() => setNoteOpen(true)}
              className="ds-focus-ring cursor-pointer rounded-[6px] px-2 py-1 text-[11px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
            >
              + Note
            </button>
          )}
        </div>
        <Button
          variant="ghost"
          size="sm"
          data-testid="terminal-handoff-card-cancel"
          disabled={submitting}
          onClick={() => void submit("cancel")}
        >
          Cancel
        </Button>
      </div>
    </section>
  );
}

export function InterruptCard({
  request,
  onResolve,
  isGeneralWorkspace = false,
  isRemote,
  onOpenPermissions,
  onFocusBrowser,
  onFocusTerminal,
}: InterruptCardProps) {
  const runtime = useAppSelector((s) => s.runtime);
  const effectiveRemote = isRemote ?? runtime === "remote";

  switch (request.kind) {
    case "permission-approval":
      return (
        <PermissionApprovalCard
          key={request.interruptId}
          request={request}
          onResolve={onResolve}
          isGeneralWorkspace={isGeneralWorkspace}
          isRemote={effectiveRemote}
          onOpenPermissions={onOpenPermissions}
        />
      );
    case "ask-user":
      return <AskUserCard key={request.interruptId} request={request} onResolve={onResolve} />;
    case "plan-questions":
      return (
        <PlanQuestionsCard key={request.interruptId} request={request} onResolve={onResolve} />
      );
    case "browser-handoff":
      if (effectiveRemote) {
        return (
          <section
            data-testid="interrupt-card"
            data-interrupt-kind="browser-handoff"
            className="rounded-[12px] bg-[var(--ds-bg-surface)] px-3.5 py-3 text-xs text-[var(--ds-text-secondary)]"
          >
            <p className="font-medium text-[var(--ds-text-primary)]">
              Browser action needed on your host computer
            </p>
            <p className="mt-1 text-[11.5px] text-[var(--ds-text-muted)]">
              Complete this login or verification step directly on your computer to continue.
            </p>
          </section>
        );
      }
      return (
        <BrowserHandoffCard
          key={request.interruptId}
          request={request}
          onResolve={onResolve}
          onFocusBrowser={onFocusBrowser}
        />
      );
    case "terminal-handoff":
      return (
        <TerminalHandoffCard
          key={request.interruptId}
          request={request}
          onResolve={onResolve}
          onFocusTerminal={onFocusTerminal}
        />
      );
    default:
      return null;
  }
}

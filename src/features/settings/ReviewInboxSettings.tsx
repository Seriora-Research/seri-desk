import {
  AlertCircle,
  AlertTriangle,
  Check,
  Edit3,
  RefreshCw,
  Save,
  Sparkles,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import type { ReviewProposalView_Serialize } from "../../bindings/tauri";
import { Badge, Button } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { DiffViewer } from "../artifacts/DiffViewer";

type ReviewTab = "pending" | "active";

function ProposalCard({
  view,
  onApprove,
  onReject,
}: {
  view: ReviewProposalView_Serialize;
  onApprove: (
    id: string,
    editedContent: string | null,
    expectedBaseSha256: string | null,
  ) => Promise<void>;
  onReject: (id: string) => Promise<void>;
}) {
  const { proposal } = view;
  const [editing, setEditing] = useState(false);
  const [draftContent, setDraftContent] = useState(proposal.proposedContent);
  const [busy, setBusy] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  const handleApprove = async () => {
    if (busy) return;
    setBusy(true);
    setLocalError(null);
    try {
      await onApprove(proposal.id, editing ? draftContent : null, proposal.baseSha256 ?? null);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleReject = async () => {
    if (busy) return;
    setBusy(true);
    setLocalError(null);
    try {
      await onReject(proposal.id);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <article
      data-testid={`review-proposal-${proposal.id}`}
      className="flex flex-col gap-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge
              className={
                proposal.kind === "memory"
                  ? "border-[#2c3a5e] bg-[#111726] text-[#93c5fd]"
                  : "border-[#3f3422] bg-[#1a1611] text-[#fcd34d]"
              }
            >
              {proposal.kind === "memory" ? "Memory" : "Skill"}
            </Badge>
            <Badge variant="muted">{proposal.scope}</Badge>
            {view.staleOnDisk && (
              <Badge
                data-testid={`review-stale-${proposal.id}`}
                className="border-[#5b4b31] bg-[#1a1611] text-[#fcd34d]"
              >
                <AlertTriangle className="h-2.5 w-2.5" strokeWidth={1.75} />
                <span>Changed on disk</span>
              </Badge>
            )}
          </div>
          <h4 className="mt-1.5 text-xs font-medium text-[var(--text-primary)]">
            {proposal.title}
          </h4>
          <p className="mt-0.5 truncate font-mono text-[10px] text-[var(--text-muted)]">
            {proposal.targetPath}
          </p>
        </div>
      </div>

      {view.staleOnDisk && (
        <div className="flex items-center gap-2 rounded-lg border border-[#3f3422] bg-[#1a1611] px-3 py-2 text-[11px] text-[#fcd34d]">
          <AlertTriangle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>
            Target file changed on disk after this proposal was staged. Approving with stale state
            will be rejected to prevent overwriting edits.
          </span>
        </div>
      )}

      <DiffViewer diff={view.diff} />

      {editing && (
        <div className="flex flex-col gap-1.5">
          <label
            htmlFor={`edit-proposal-${proposal.id}`}
            className="text-[11px] font-medium text-[var(--text-secondary)]"
          >
            Edit content before approving
          </label>
          <textarea
            id={`edit-proposal-${proposal.id}`}
            data-testid={`review-edit-input-${proposal.id}`}
            rows={6}
            value={draftContent}
            disabled={busy}
            onChange={(e) => setDraftContent(e.target.value)}
            className="w-full resize-y rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2 font-mono text-xs text-[var(--text-primary)] focus:border-[#3f3f4a] focus:outline-none"
          />
        </div>
      )}

      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-lg border border-[#3f2226] bg-[#1a1113] px-3 py-2 text-xs text-[#fca5a5]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="primary"
          size="sm"
          data-testid={`review-approve-${proposal.id}`}
          disabled={busy}
          onClick={() => void handleApprove()}
        >
          <Check className="h-3.5 w-3.5" strokeWidth={1.75} />
          <span>{editing ? "Save & Approve" : "Approve"}</span>
        </Button>

        <Button
          variant="secondary"
          size="sm"
          data-testid={`review-edit-toggle-${proposal.id}`}
          disabled={busy}
          onClick={() => {
            if (!editing) {
              setDraftContent(proposal.proposedContent);
            }
            setEditing((prev) => !prev);
          }}
        >
          <Edit3 className="h-3 w-3" strokeWidth={1.5} />
          <span>{editing ? "Cancel edit" : "Edit & Approve"}</span>
        </Button>

        <Button
          variant="danger"
          size="sm"
          data-testid={`review-reject-${proposal.id}`}
          disabled={busy}
          onClick={() => void handleReject()}
          className="ml-auto"
        >
          <X className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Reject</span>
        </Button>
      </div>
    </article>
  );
}

export function ReviewInboxSettings() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const projects = useAppSelector((s) => s.projects);
  const pendingReviews = useAppSelector((s) => s.pendingReviews);
  const reviewInboxLoading = useAppSelector((s) => s.reviewInboxLoading);
  const memoryContents = useAppSelector((s) => s.memoryContents);
  const archivistConfig = useAppSelector((s) => s.archivistConfig);
  const activeSkills = useAppSelector((s) => s.activeSkills);

  const loadPendingReviews = useAppSelector((s) => s.loadPendingReviews);
  const approveReviewProposal = useAppSelector((s) => s.approveReviewProposal);
  const rejectReviewProposal = useAppSelector((s) => s.rejectReviewProposal);
  const loadMemoryAndSkills = useAppSelector((s) => s.loadMemoryAndSkills);
  const saveMemoryContent = useAppSelector((s) => s.saveMemoryContent);
  const updateArchivistConfig = useAppSelector((s) => s.updateArchivistConfig);

  const [tab, setTab] = useState<ReviewTab>("pending");
  const [userDraft, setUserDraft] = useState("");
  const [globalDraft, setGlobalDraft] = useState("");
  const [projectDraft, setProjectDraft] = useState("");
  const [savingScope, setSavingScope] = useState<string | null>(null);
  const [memoryFeedback, setMemoryFeedback] = useState<string | null>(null);
  const [memoryError, setMemoryError] = useState<string | null>(null);

  const activeProject = projects.find((p) => p.id === activeProjectId) ?? projects[0];

  useEffect(() => {
    void loadPendingReviews();
    void loadMemoryAndSkills(activeProjectId);
  }, [activeProjectId, loadMemoryAndSkills, loadPendingReviews]);

  useEffect(() => {
    if (!memoryContents) return;
    setUserDraft(memoryContents.user);
    setGlobalDraft(memoryContents.global);
    setProjectDraft(memoryContents.project ?? "");
  }, [memoryContents]);

  const handleSaveMemory = async (scope: "user" | "global" | "project", content: string) => {
    setSavingScope(scope);
    setMemoryError(null);
    setMemoryFeedback(null);
    try {
      await saveMemoryContent(scope, scope === "project" ? activeProjectId : null, content);
      setMemoryFeedback(`Saved ${scope} memory.`);
    } catch (err) {
      setMemoryError(formatError(err));
    } finally {
      setSavingScope(null);
    }
  };

  const handleToggleArchivist = async (field: "enabled" | "approvalRequired") => {
    const base = archivistConfig ?? {
      enabled: true,
      approvalRequired: true,
      toolCountThreshold: 10,
    };
    try {
      await updateArchivistConfig({
        ...base,
        [field]: !base[field],
      });
    } catch (err) {
      setMemoryError(formatError(err));
    }
  };

  return (
    <section data-testid="review-inbox-settings" className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="inline-flex rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-0.5">
          <button
            type="button"
            data-testid="review-tab-pending"
            aria-pressed={tab === "pending"}
            onClick={() => setTab("pending")}
            className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
              tab === "pending"
                ? "bg-[var(--bg-elevated)] text-[var(--text-primary)]"
                : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
          >
            <span>Pending</span>
            <Badge variant={pendingReviews.length > 0 ? "subtle" : "muted"}>
              {pendingReviews.length}
            </Badge>
          </button>
          <button
            type="button"
            data-testid="review-tab-active"
            aria-pressed={tab === "active"}
            onClick={() => setTab("active")}
            className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
              tab === "active"
                ? "bg-[var(--bg-elevated)] text-[var(--text-primary)]"
                : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
          >
            <span>Active Memory &amp; Skills</span>
          </button>
        </div>

        <Button
          variant="ghost"
          size="sm"
          disabled={reviewInboxLoading}
          onClick={() => {
            void loadPendingReviews();
            void loadMemoryAndSkills(activeProjectId);
          }}
        >
          <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Refresh</span>
        </Button>
      </div>

      {tab === "pending" ? (
        pendingReviews.length === 0 ? (
          <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-6 text-center">
            <p className="text-xs font-medium text-[var(--text-primary)]">
              No pending memory or skill proposals.
            </p>
            <p className="mt-1 text-xs text-[var(--text-muted)]">
              Proposed updates from the Background Archivist will appear here with diffs for review
              before writing to disk.
            </p>
          </div>
        ) : (
          <div className="flex flex-col gap-4">
            {pendingReviews.map((view) => (
              <ProposalCard
                key={view.proposal.id}
                view={view}
                onApprove={approveReviewProposal}
                onReject={rejectReviewProposal}
              />
            ))}
          </div>
        )
      ) : (
        <div className="flex flex-col gap-5">
          {memoryError && (
            <div
              role="alert"
              className="flex items-center gap-2 rounded-lg border border-[#3f2226] bg-[#1a1113] px-3 py-2 text-xs text-[#fca5a5]"
            >
              <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
              <span>{memoryError}</span>
            </div>
          )}

          {memoryFeedback && (
            <div className="rounded-lg border border-[#254434] bg-[#102018] px-3 py-2 text-xs text-[#86efac]">
              {memoryFeedback}
            </div>
          )}

          <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4">
            <div className="flex items-center gap-2">
              <Sparkles className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
              <h4 className="text-xs font-medium text-[var(--text-primary)]">
                Background Archivist
              </h4>
            </div>
            <p className="mt-1 text-[11px] text-[var(--text-muted)]">
              Extracts durable preferences, workspace conventions, and recurring skills from long
              sessions.
            </p>

            <div className="mt-3 flex flex-wrap items-center gap-3">
              <button
                type="button"
                data-testid="archivist-enabled-toggle"
                aria-pressed={archivistConfig?.enabled ?? true}
                onClick={() => void handleToggleArchivist("enabled")}
                className={`inline-flex items-center gap-2 rounded-md border px-2.5 py-1.5 text-xs font-medium transition-colors ${
                  (archivistConfig?.enabled ?? true)
                    ? "border-[#254434] bg-[#102018] text-[#86efac]"
                    : "border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-muted)]"
                }`}
              >
                <span>Archivist: {(archivistConfig?.enabled ?? true) ? "ON" : "OFF"}</span>
              </button>

              <button
                type="button"
                data-testid="archivist-approval-toggle"
                aria-pressed={archivistConfig?.approvalRequired ?? true}
                onClick={() => void handleToggleArchivist("approvalRequired")}
                className={`inline-flex items-center gap-2 rounded-md border px-2.5 py-1.5 text-xs font-medium transition-colors ${
                  (archivistConfig?.approvalRequired ?? true)
                    ? "border-[#2c3a5e] bg-[#111726] text-[#93c5fd]"
                    : "border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-muted)]"
                }`}
              >
                <span>
                  Require approval: {(archivistConfig?.approvalRequired ?? true) ? "ON" : "OFF"}
                </span>
              </button>
            </div>
          </div>

          <div className="flex flex-col gap-4">
            {[
              {
                scope: "user" as const,
                label: "USER.md (Personal preferences)",
                value: userDraft,
                onChange: setUserDraft,
                cap: memoryContents?.userCap ?? 1375,
              },
              {
                scope: "global" as const,
                label: "MEMORY.md (Global environment)",
                value: globalDraft,
                onChange: setGlobalDraft,
                cap: memoryContents?.globalCap ?? 2200,
              },
              {
                scope: "project" as const,
                label: `${activeProject?.name ?? activeProjectId} MEMORY.md (Project scope)`,
                value: projectDraft,
                onChange: setProjectDraft,
                cap: memoryContents?.projectCap ?? 2200,
              },
            ].map((item) => (
              <div
                key={item.scope}
                className="flex flex-col gap-2 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
              >
                <div className="flex items-center justify-between gap-2">
                  <label
                    htmlFor={`memory-editor-${item.scope}`}
                    className="text-xs font-medium text-[var(--text-primary)]"
                  >
                    {item.label}
                  </label>
                  <span className="font-mono text-[10px] text-[var(--text-muted)]">
                    {item.value.length} / {item.cap} chars
                  </span>
                </div>
                <textarea
                  id={`memory-editor-${item.scope}`}
                  data-testid={`memory-editor-${item.scope}`}
                  rows={4}
                  value={item.value}
                  onChange={(e) => item.onChange(e.target.value)}
                  placeholder="No entries yet."
                  className="w-full resize-y rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2 font-mono text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[#3f3f4a] focus:outline-none"
                />
                <div className="flex justify-end">
                  <Button
                    variant="secondary"
                    size="sm"
                    data-testid={`memory-save-${item.scope}`}
                    disabled={savingScope === item.scope}
                    onClick={() => void handleSaveMemory(item.scope, item.value)}
                  >
                    <Save className="h-3 w-3" strokeWidth={1.5} />
                    <span>Save</span>
                  </Button>
                </div>
              </div>
            ))}
          </div>

          <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4">
            <div className="flex items-center justify-between gap-2">
              <h4 className="text-xs font-medium text-[var(--text-primary)]">
                Active Skills ({activeSkills.length})
              </h4>
              <span className="font-mono text-[10px] text-[var(--text-muted)]">
                {activeProject?.name ?? activeProjectId}
              </span>
            </div>

            {activeSkills.length === 0 ? (
              <p className="mt-2 text-xs text-[var(--text-muted)]">
                No skills discovered in this project or enabled plugins.
              </p>
            ) : (
              <ul className="mt-3 flex flex-col gap-2">
                {activeSkills.map((skill) => (
                  <li
                    key={skill.name}
                    className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2"
                  >
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="font-mono text-xs font-medium text-[var(--text-primary)]">
                        {skill.name}
                      </span>
                      {skill.argumentHint && (
                        <span className="font-mono text-[10px] text-[var(--text-muted)]">
                          {skill.argumentHint}
                        </span>
                      )}
                      <Badge variant="muted">{skill.author}</Badge>
                      {skill.disableModelInvocation && (
                        <Badge variant="muted">Manual only</Badge>
                      )}
                    </div>
                    {skill.description && (
                      <p className="mt-1 text-xs text-[var(--text-secondary)]">
                        {skill.description}
                      </p>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      )}
    </section>
  );
}

import {
  AlertCircle,
  Check,
  ChevronDown,
  ChevronRight,
  Lock,
  Plus,
  RotateCcw,
  Shield,
  ShieldAlert,
  ShieldCheck,
  X,
} from "lucide-react";
import { type FormEvent, useEffect, useRef, useState } from "react";
import type {
  CategoryAction,
  PermissionMode,
  PermissionPolicy_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

type PolicyScope = "global" | "project";

interface ModeSpec {
  id: PermissionMode;
  label: string;
  description: string;
  icon: typeof Lock;
}

const MODES: readonly ModeSpec[] = [
  {
    id: "read-only",
    label: "Read-Only",
    description: "Read workspace files only. Mutations, shell, web, and MCP are blocked.",
    icon: Lock,
  },
  {
    id: "ask",
    label: "Ask",
    description: "Ask before sensitive operations.",
    icon: Shield,
  },
  {
    id: "auto",
    label: "Auto",
    description: "Automatically decide from your category rules and safety rails.",
    icon: ShieldCheck,
  },
  {
    id: "turbo",
    label: "Turbo",
    description: "Run all tools without prompts while keeping catastrophic rails active.",
    icon: ShieldAlert,
  },
];

type PolicyCategoryField =
  | "outsideProjectRead"
  | "projectWrite"
  | "outsideProjectWrite"
  | "shell"
  | "webFetch"
  | "webSearch"
  | "mcp"
  | "connectorRead"
  | "connectorWrite";

interface CategoryRowSpec {
  id: string;
  field: PolicyCategoryField;
  label: string;
}

const CATEGORY_ROWS: readonly CategoryRowSpec[] = [
  { id: "outside-project-read", field: "outsideProjectRead", label: "Outside project read" },
  { id: "project-write", field: "projectWrite", label: "Project write" },
  { id: "outside-project-write", field: "outsideProjectWrite", label: "Outside project write" },
  { id: "shell", field: "shell", label: "Shell commands" },
  { id: "web-fetch", field: "webFetch", label: "Web fetch" },
  { id: "web-search", field: "webSearch", label: "Web search" },
  { id: "mcp", field: "mcp", label: "MCP tools" },
  { id: "connector-read", field: "connectorRead", label: "Connector read tools" },
  { id: "connector-write", field: "connectorWrite", label: "Connector write tools" },
];

const ACTIONS: readonly { id: CategoryAction; label: string }[] = [
  { id: "ask", label: "Ask" },
  { id: "allow", label: "Allow" },
  { id: "deny", label: "Deny" },
];

function stringArraysEqual(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

function policiesDiffer(a: PermissionPolicy_Serialize, b: PermissionPolicy_Serialize): boolean {
  if (a.mode !== b.mode) return true;
  for (const row of CATEGORY_ROWS) {
    if (a[row.field] !== b[row.field]) return true;
  }
  return (
    !stringArraysEqual(a.shellPrefixAllowlist, b.shellPrefixAllowlist) ||
    !stringArraysEqual(a.denyRules, b.denyRules) ||
    !stringArraysEqual(a.projectAllowedTools, b.projectAllowedTools)
  );
}

export function PermissionsSettings() {
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const globalPolicy = useAppSelector((s) => s.globalPermissionPolicy);
  const projectPolicies = useAppSelector((s) => s.projectPermissionPolicyByProject);
  const loadPermissionPolicy = useAppSelector((s) => s.loadPermissionPolicy);
  const savePermissionPolicy = useAppSelector((s) => s.savePermissionPolicy);
  const resetProjectPermissionPolicy = useAppSelector((s) => s.resetProjectPermissionPolicy);

  const activeProject = projects.find((p) => p.id === activeProjectId) ?? projects[0] ?? null;

  const [scope, setScope] = useState<PolicyScope>("global");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [prefixInput, setPrefixInput] = useState("");
  const [denyInput, setDenyInput] = useState("");
  const [saving, setSaving] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);
  const [statusNote, setStatusNote] = useState<string | null>(null);

  useEffect(() => {
    void loadPermissionPolicy(null);
    if (activeProject?.id) {
      void loadPermissionPolicy(activeProject.id);
    }
  }, [activeProject?.id, loadPermissionPolicy]);

  const targetProjectId = scope === "project" ? (activeProject?.id ?? null) : null;
  const activeProjectPolicy = activeProject ? projectPolicies[activeProject.id] : undefined;
  const activeProjectHasOverride =
    activeProjectPolicy !== undefined && policiesDiffer(activeProjectPolicy, globalPolicy);
  const activePolicy: PermissionPolicy_Serialize =
    scope === "project" && activeProject ? (activeProjectPolicy ?? globalPolicy) : globalPolicy;

  const inflightWritesRef = useRef(0);
  const lastScopeKeyRef = useRef(`${scope}:${targetProjectId ?? "global"}`);
  const latestPolicyRef = useRef<PermissionPolicy_Serialize>(activePolicy);
  const currentScopeKey = `${scope}:${targetProjectId ?? "global"}`;
  if (lastScopeKeyRef.current !== currentScopeKey || inflightWritesRef.current === 0) {
    lastScopeKeyRef.current = currentScopeKey;
    latestPolicyRef.current = activePolicy;
  }

  const commitPolicy = async (next: PermissionPolicy_Serialize, savedLabel?: string) => {
    inflightWritesRef.current += 1;
    setSaving(true);
    setLocalError(null);
    setStatusNote(null);
    try {
      const saved = await savePermissionPolicy(targetProjectId, next);
      if (inflightWritesRef.current <= 1) {
        latestPolicyRef.current = saved;
      }
      if (savedLabel) {
        setStatusNote(savedLabel);
      }
    } catch (err) {
      latestPolicyRef.current = activePolicy;
      setLocalError(formatError(err));
    } finally {
      inflightWritesRef.current = Math.max(0, inflightWritesRef.current - 1);
      if (inflightWritesRef.current === 0) {
        setSaving(false);
      }
    }
  };

  const handleModeChange = (mode: PermissionMode) => {
    const next = { ...latestPolicyRef.current, mode };
    latestPolicyRef.current = next;
    void commitPolicy(next);
  };

  const handleCategoryChange = (field: PolicyCategoryField, action: CategoryAction) => {
    const next = { ...latestPolicyRef.current, [field]: action };
    latestPolicyRef.current = next;
    void commitPolicy(next);
  };

  const handleAddPrefix = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = prefixInput.trim();
    if (!trimmed) return;
    setSaving(true);
    setLocalError(null);
    setStatusNote(null);
    try {
      const saved = await savePermissionPolicy(targetProjectId, {
        ...latestPolicyRef.current,
        shellPrefixAllowlist: [...latestPolicyRef.current.shellPrefixAllowlist, trimmed],
      });
      latestPolicyRef.current = saved;
      setPrefixInput("");
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const handleRemovePrefix = (prefix: string) => {
    const next = {
      ...latestPolicyRef.current,
      shellPrefixAllowlist: latestPolicyRef.current.shellPrefixAllowlist.filter(
        (item) => item !== prefix,
      ),
    };
    latestPolicyRef.current = next;
    void commitPolicy(next);
  };

  const handleAddDenyRule = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = denyInput.trim();
    if (!trimmed) return;
    setSaving(true);
    setLocalError(null);
    setStatusNote(null);
    try {
      const saved = await savePermissionPolicy(targetProjectId, {
        ...latestPolicyRef.current,
        denyRules: [...latestPolicyRef.current.denyRules, trimmed],
      });
      latestPolicyRef.current = saved;
      setDenyInput("");
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const handleRemoveDenyRule = (rule: string) => {
    const next = {
      ...latestPolicyRef.current,
      denyRules: latestPolicyRef.current.denyRules.filter((item) => item !== rule),
    };
    latestPolicyRef.current = next;
    void commitPolicy(next);
  };

  const handleRevokeProjectTool = (toolName: string) => {
    const next = {
      ...latestPolicyRef.current,
      projectAllowedTools: latestPolicyRef.current.projectAllowedTools.filter(
        (item) => item !== toolName,
      ),
    };
    latestPolicyRef.current = next;
    void commitPolicy(next);
  };

  const handleResetProject = async () => {
    if (!activeProject) return;
    setSaving(true);
    setLocalError(null);
    setStatusNote(null);
    try {
      await resetProjectPermissionPolicy(activeProject.id);
      setStatusNote(`Reset "${activeProject.name}" to global defaults.`);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const customCategoryCount = CATEGORY_ROWS.filter(
    (row) => activePolicy[row.field] !== "ask",
  ).length;
  const customRuleCount =
    customCategoryCount +
    activePolicy.shellPrefixAllowlist.length +
    activePolicy.denyRules.length +
    activePolicy.projectAllowedTools.length;
  const showAdvanced = advancedOpen;

  return (
    <div data-testid="permissions-settings" className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--ds-border-color)] pb-3">
        <div className="inline-flex items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5">
          <button
            type="button"
            data-testid="perm-scope-global"
            aria-pressed={scope === "global"}
            onClick={() => {
              setScope("global");
              setLocalError(null);
              setStatusNote(null);
            }}
            className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
              scope === "global"
                ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            Global defaults
          </button>
          {activeProject && (
            <button
              type="button"
              data-testid="perm-scope-project"
              aria-pressed={scope === "project"}
              onClick={() => {
                setScope("project");
                setLocalError(null);
                setStatusNote(null);
              }}
              className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
                scope === "project"
                  ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                  : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <span>Project: {activeProject.name}</span>
              {activeProjectHasOverride && (
                <span
                  data-testid="perm-project-override-dot"
                  aria-hidden="true"
                  title="Project has custom overrides"
                  className="h-1.5 w-1.5 rounded-full bg-[var(--ds-accent)]"
                />
              )}
            </button>
          )}
        </div>

        {scope === "project" && activeProject && (
          <Button
            variant="ghost"
            size="sm"
            data-testid="perm-reset-project"
            disabled={saving}
            onClick={() => void handleResetProject()}
          >
            <RotateCcw className="h-3 w-3" strokeWidth={1.5} />
            <span>Reset to global</span>
          </Button>
        )}
      </div>

      {scope === "global" && activeProject && activeProjectHasOverride && (
        <div
          data-testid="perm-project-override-notice"
          className="flex flex-wrap items-center justify-between gap-2 rounded-[6px] border border-[var(--ds-border-color)] bg-[var(--ds-bg-recessed)] px-3 py-2 text-xs text-[var(--ds-text-secondary)]"
        >
          <span>
            Project &ldquo;{activeProject.name}&rdquo; has custom overrides that take precedence
            over global defaults.
          </span>
          <button
            type="button"
            data-testid="perm-switch-to-project"
            onClick={() => {
              setScope("project");
              setLocalError(null);
              setStatusNote(null);
            }}
            className="ds-focus-ring shrink-0 rounded-[4px] font-medium text-[var(--ds-text-primary)] underline underline-offset-2 hover:opacity-80"
          >
            Edit project
          </button>
        </div>
      )}

      {localError && (
        <div
          role="alert"
          data-testid="permissions-error"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      {statusNote && (
        <div
          data-testid="permissions-status"
          className="rounded-[6px] bg-[var(--ds-bg-recessed)] px-3 py-2 text-xs text-[var(--ds-text-secondary)]"
        >
          {statusNote}
        </div>
      )}

      <section className="flex flex-col gap-2.5">
        <div className="flex items-center gap-1.5">
          <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
            Permission mode
          </h4>
          <InfoTooltip
            label="Permission mode"
            text="Catastrophic shell blocks, SSRF/IMDS containment, and symlink escape rails stay non-bypassable in every mode."
          />
        </div>
        <div className="flex flex-col gap-1.5">
          {MODES.map((mode) => {
            const Icon = mode.icon;
            const selected = activePolicy.mode === mode.id;
            return (
              <button
                key={mode.id}
                type="button"
                data-testid={`perm-mode-${mode.id}`}
                aria-pressed={selected}
                onClick={() => handleModeChange(mode.id)}
                className={`ds-focus-ring flex w-full items-start gap-3 rounded-[12px] px-3.5 py-2.5 text-left transition-colors ${
                  selected
                    ? "ds-border bg-[var(--ds-bg-hover)]"
                    : "ds-border bg-[var(--ds-bg-canvas)] hover:bg-[var(--ds-bg-hover)]"
                }`}
              >
                <Icon
                  className={`mt-0.5 h-4 w-4 shrink-0 ${
                    mode.id === "auto"
                      ? "text-[var(--ds-status-green-mid)]"
                      : mode.id === "turbo"
                        ? "text-[var(--ds-accent)]"
                        : mode.id === "read-only"
                          ? "text-[var(--ds-status-orange)]"
                          : "text-[var(--ds-text-secondary)]"
                  }`}
                  strokeWidth={1.65}
                />
                <div className="min-w-0 flex-1">
                  <div className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                    {mode.label}
                  </div>
                  <p className="mt-0.5 text-[11.5px] leading-snug text-[var(--ds-text-secondary)]">
                    {mode.description}
                  </p>
                </div>
                {selected && (
                  <Check
                    className="mt-0.5 h-4 w-4 shrink-0 text-[var(--ds-accent)]"
                    strokeWidth={2}
                  />
                )}
              </button>
            );
          })}
        </div>
      </section>

      <div className="flex flex-col gap-4 border-t border-[var(--ds-border-color)] pt-5">
        <button
          type="button"
          data-testid="perm-advanced-toggle"
          aria-expanded={showAdvanced}
          onClick={() => setAdvancedOpen((prev) => !prev)}
          className="ds-focus-ring flex w-full items-center justify-between gap-2 rounded-[6px] px-2 py-1.5 text-left transition-colors hover:bg-[var(--ds-bg-hover)]"
        >
          <div className="flex items-center gap-2">
            {showAdvanced ? (
              <ChevronDown className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.75} />
            ) : (
              <ChevronRight
                className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                strokeWidth={1.75}
              />
            )}
            <span className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              Advanced rules
            </span>
          </div>
          {customRuleCount > 0 && <Badge variant="muted">{customRuleCount} custom</Badge>}
        </button>

        {showAdvanced && (
          <div className="flex flex-col gap-6 pl-1">
            <section className="flex flex-col gap-3">
              <div className="flex items-center gap-1.5">
                <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                  Category rules
                </h4>
                <InfoTooltip
                  label="Category rules"
                  text="Evaluated after non-bypassable catastrophic blocks and explicit deny rules."
                />
              </div>

              <div className="divide-y divide-[var(--ds-border-color)]">
                {CATEGORY_ROWS.map((row) => {
                  const current = activePolicy[row.field];
                  return (
                    <div
                      key={row.id}
                      className="flex flex-wrap items-center justify-between gap-2 py-2.5 first:pt-0 last:pb-0"
                    >
                      <div className="min-w-0 text-xs font-medium text-[var(--ds-text-primary)]">
                        {row.label}
                      </div>
                      <div className="inline-flex rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5">
                        {ACTIONS.map((action) => {
                          const selected = current === action.id;
                          return (
                            <button
                              key={action.id}
                              type="button"
                              data-testid={`perm-cat-${row.id}-${action.id}`}
                              aria-pressed={selected}
                              onClick={() => handleCategoryChange(row.field, action.id)}
                              className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                                selected
                                  ? action.id === "deny"
                                    ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
                                    : action.id === "allow"
                                      ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                                      : "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                                  : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                              }`}
                            >
                              {action.label}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  );
                })}
              </div>
            </section>

            <section className="border-t border-[var(--ds-border-color)] pt-5">
              <div className="flex items-center justify-between gap-3">
                <div className="flex items-center gap-1.5">
                  <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                    Shell prefix allowlist
                  </h4>
                  <InfoTooltip
                    label="Shell prefix allowlist"
                    text="Allow specific safe command prefixes (e.g. cargo test, git status). Unrestricted permanent approval for generic shell execution is disabled."
                  />
                </div>
                <Badge variant="muted">Prefix only</Badge>
              </div>

              <form
                onSubmit={(e) => void handleAddPrefix(e)}
                className="mt-3 flex items-center gap-2"
              >
                <Input
                  value={prefixInput}
                  data-testid="shell-prefix-input"
                  placeholder="e.g. cargo test"
                  aria-label="Shell command prefix"
                  onChange={(e) => setPrefixInput(e.target.value)}
                  className="flex-1 font-mono text-xs"
                />
                <Button
                  type="submit"
                  variant="secondary"
                  size="sm"
                  data-testid="shell-prefix-add"
                  disabled={saving || prefixInput.trim().length === 0}
                >
                  <Plus className="h-3.5 w-3.5" strokeWidth={1.5} />
                  <span>Add</span>
                </Button>
              </form>

              {activePolicy.shellPrefixAllowlist.length > 0 && (
                <div className="mt-3 flex flex-wrap gap-1.5">
                  {activePolicy.shellPrefixAllowlist.map((prefix) => (
                    <span
                      key={prefix}
                      data-testid="shell-prefix-item"
                      className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-1 font-mono text-[11px] text-[var(--ds-text-primary)]"
                    >
                      <span>{prefix}</span>
                      <button
                        type="button"
                        aria-label={`Remove shell prefix ${prefix}`}
                        onClick={() => handleRemovePrefix(prefix)}
                        className="ds-focus-ring rounded-[4px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                      >
                        <X className="h-3 w-3" strokeWidth={1.5} />
                      </button>
                    </span>
                  ))}
                </div>
              )}
            </section>

            <section className="border-t border-[var(--ds-border-color)] pt-5">
              <div className="flex items-center justify-between gap-3">
                <div className="flex items-center gap-1.5">
                  <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                    Deny glob rules
                  </h4>
                  <InfoTooltip
                    label="Deny glob rules"
                    text="Block matching tool targets unconditionally using tool(glob) syntax, e.g. read_file(**/.env*)."
                  />
                </div>
                <Badge variant="muted">Hard deny</Badge>
              </div>

              <form
                onSubmit={(e) => void handleAddDenyRule(e)}
                className="mt-3 flex items-center gap-2"
              >
                <Input
                  value={denyInput}
                  data-testid="deny-rule-input"
                  placeholder="read_file(**/.env*)"
                  aria-label="Deny glob rule"
                  onChange={(e) => setDenyInput(e.target.value)}
                  className="flex-1 font-mono text-xs"
                />
                <Button
                  type="submit"
                  variant="secondary"
                  size="sm"
                  data-testid="deny-rule-add"
                  disabled={saving || denyInput.trim().length === 0}
                >
                  <Plus className="h-3.5 w-3.5" strokeWidth={1.5} />
                  <span>Add</span>
                </Button>
              </form>

              {activePolicy.denyRules.length > 0 && (
                <div className="mt-3 flex flex-wrap gap-1.5">
                  {activePolicy.denyRules.map((rule) => (
                    <span
                      key={rule}
                      data-testid="deny-rule-item"
                      className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-danger-bg)] px-2 py-1 font-mono text-[11px] text-[var(--ds-danger-text)]"
                    >
                      <span>{rule}</span>
                      <button
                        type="button"
                        aria-label={`Remove deny rule ${rule}`}
                        onClick={() => handleRemoveDenyRule(rule)}
                        className="ds-focus-ring rounded-[4px] opacity-75 transition-opacity hover:opacity-100"
                      >
                        <X className="h-3 w-3" strokeWidth={1.5} />
                      </button>
                    </span>
                  ))}
                </div>
              )}
            </section>

            {activePolicy.projectAllowedTools.length > 0 && (
              <section className="border-t border-[var(--ds-border-color)] pt-5">
                <div className="flex items-center gap-2">
                  <Shield className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
                  <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                    Granted project tools
                  </h4>
                </div>
                <div className="mt-2.5 flex flex-wrap gap-1.5">
                  {activePolicy.projectAllowedTools.map((tool) => (
                    <span
                      key={tool}
                      className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-1 font-mono text-[11px] text-[var(--ds-text-secondary)]"
                    >
                      <span>{tool}</span>
                      <button
                        type="button"
                        aria-label={`Revoke tool ${tool}`}
                        onClick={() => handleRevokeProjectTool(tool)}
                        className="ds-focus-ring rounded-[4px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                      >
                        <X className="h-3 w-3" strokeWidth={1.5} />
                      </button>
                    </span>
                  ))}
                </div>
              </section>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

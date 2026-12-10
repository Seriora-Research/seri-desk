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
  X,
} from "lucide-react";
import { type FormEvent, useEffect, useRef, useState } from "react";
import type {
  CategoryAction,
  PermissionMode,
  PermissionPolicy_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, Input } from "../../components/ui";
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
    description: "Prompt before mutating files, running shell commands, or crossing roots.",
    icon: Shield,
  },
  {
    id: "auto",
    label: "Auto",
    description: "Run allowed actions automatically while keeping catastrophic rails active.",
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
  | "mcp";

interface CategoryRowSpec {
  id: string;
  field: PolicyCategoryField;
  label: string;
  hint: string;
}

const CATEGORY_ROWS: readonly CategoryRowSpec[] = [
  {
    id: "outside-project-read",
    field: "outsideProjectRead",
    label: "Outside project read",
    hint: "Reading files outside mounted project roots",
  },
  {
    id: "project-write",
    field: "projectWrite",
    label: "Project write",
    hint: "Creating or editing files inside project roots",
  },
  {
    id: "outside-project-write",
    field: "outsideProjectWrite",
    label: "Outside project write",
    hint: "Writing files outside mounted project roots",
  },
  {
    id: "shell",
    field: "shell",
    label: "Shell commands",
    hint: "Executing commands inside the project workspace",
  },
  {
    id: "web-fetch",
    field: "webFetch",
    label: "Web fetch",
    hint: "Fetching external HTTP(S) URLs",
  },
  {
    id: "web-search",
    field: "webSearch",
    label: "Web search",
    hint: "Running web search queries",
  },
  {
    id: "mcp",
    field: "mcp",
    label: "MCP tools",
    hint: "Invoking tools exposed by MCP servers",
  },
];

const ACTIONS: readonly { id: CategoryAction; label: string }[] = [
  { id: "ask", label: "Ask" },
  { id: "allow", label: "Allow" },
  { id: "deny", label: "Deny" },
];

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
  const activePolicy: PermissionPolicy_Serialize =
    scope === "project" && activeProject
      ? (projectPolicies[activeProject.id] ?? globalPolicy)
      : globalPolicy;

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
  const showAdvanced = advancedOpen || customRuleCount > 0;

  return (
    <div data-testid="permissions-settings" className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.06] pb-3">
        <div className="inline-flex items-center gap-1 rounded-lg bg-white/[0.035] p-0.5">
          <button
            type="button"
            data-testid="perm-scope-global"
            aria-pressed={scope === "global"}
            onClick={() => {
              setScope("global");
              setLocalError(null);
              setStatusNote(null);
            }}
            className={`rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
              scope === "global"
                ? "bg-white/[0.1] text-[#FAFAFA]"
                : "text-[#71717A] hover:text-[#D4D4D8]"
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
              className={`rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                scope === "project"
                  ? "bg-white/[0.1] text-[#FAFAFA]"
                  : "text-[#71717A] hover:text-[#D4D4D8]"
              }`}
            >
              Project: {activeProject.name}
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

      {localError && (
        <div
          role="alert"
          data-testid="permissions-error"
          className="flex items-center gap-2 rounded-lg bg-[#241316] px-3 py-2 text-xs text-[#fca5a5]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      {statusNote && (
        <div
          data-testid="permissions-status"
          className="rounded-lg bg-white/[0.04] px-3 py-2 text-xs text-[#A1A1AA]"
        >
          {statusNote}
        </div>
      )}

      <section className="flex flex-col gap-2.5">
        <div>
          <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
            Permission mode
          </h4>
          <p className="mt-0.5 text-xs text-[#71717A]">
            Catastrophic shell blocks, SSRF/IMDS containment, and symlink escape rails stay
            non-bypassable in every mode.
          </p>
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
                className={`flex w-full items-start gap-3 rounded-xl px-3.5 py-2.5 text-left transition-colors ${
                  selected ? "bg-white/[0.08]" : "bg-white/[0.02] hover:bg-white/[0.045]"
                }`}
              >
                <Icon
                  className={`mt-0.5 h-4 w-4 shrink-0 ${
                    mode.id === "auto"
                      ? "text-[#4ADE80]"
                      : mode.id === "read-only"
                        ? "text-[#FCD34D]"
                        : "text-[#A1A1AA]"
                  }`}
                  strokeWidth={1.65}
                />
                <div className="min-w-0 flex-1">
                  <div className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                    {mode.label}
                  </div>
                  <p className="mt-0.5 text-[11.5px] leading-snug text-[#8E8E99]">
                    {mode.description}
                  </p>
                </div>
                {selected && (
                  <Check className="mt-0.5 h-4 w-4 shrink-0 text-[#FAFAFA]" strokeWidth={2} />
                )}
              </button>
            );
          })}
        </div>
      </section>

      <div className="flex flex-col gap-4 border-t border-white/[0.06] pt-5">
        <button
          type="button"
          data-testid="perm-advanced-toggle"
          aria-expanded={showAdvanced}
          onClick={() => setAdvancedOpen((prev) => !prev)}
          className="flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left transition-colors hover:bg-white/[0.035]"
        >
          <div className="flex items-center gap-2">
            {showAdvanced ? (
              <ChevronDown className="h-3.5 w-3.5 text-[#71717A]" strokeWidth={1.75} />
            ) : (
              <ChevronRight className="h-3.5 w-3.5 text-[#71717A]" strokeWidth={1.75} />
            )}
            <span className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
              Advanced rules
            </span>
            <span className="text-[11px] text-[#71717A]">
              Categories, shell prefix allowlist, deny globs
            </span>
          </div>
          {customRuleCount > 0 && <Badge variant="muted">{customRuleCount} custom</Badge>}
        </button>

        {showAdvanced && (
          <div className="flex flex-col gap-6 pl-1">
            <section className="flex flex-col gap-3">
              <div className="flex items-center justify-between">
                <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                  Category rules
                </h4>
                <span className="font-mono text-[10.5px] text-[#71717A]">
                  Evaluated after catastrophic &amp; deny rails
                </span>
              </div>

              <div className="divide-y divide-white/[0.06]">
                {CATEGORY_ROWS.map((row) => {
                  const current = activePolicy[row.field];
                  return (
                    <div
                      key={row.id}
                      className="flex flex-wrap items-center justify-between gap-2 py-2.5 first:pt-0 last:pb-0"
                    >
                      <div className="min-w-0">
                        <div className="text-xs font-medium text-[#FAFAFA]">{row.label}</div>
                        <div className="text-[11px] text-[#71717A]">{row.hint}</div>
                      </div>
                      <div className="inline-flex rounded-lg bg-white/[0.035] p-0.5">
                        {ACTIONS.map((action) => {
                          const selected = current === action.id;
                          return (
                            <button
                              key={action.id}
                              type="button"
                              data-testid={`perm-cat-${row.id}-${action.id}`}
                              aria-pressed={selected}
                              onClick={() => handleCategoryChange(row.field, action.id)}
                              className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors ${
                                selected
                                  ? action.id === "deny"
                                    ? "bg-[#241316] text-[#fca5a5]"
                                    : action.id === "allow"
                                      ? "bg-[#102018] text-[#86efac]"
                                      : "bg-white/[0.1] text-[#FAFAFA]"
                                  : "text-[#71717A] hover:text-[#D4D4D8]"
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

            <section className="border-t border-white/[0.06] pt-5">
              <div className="flex items-start justify-between gap-3">
                <div>
                  <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                    Shell prefix allowlist
                  </h4>
                  <p className="mt-0.5 text-xs text-[#71717A]">
                    Allow specific safe command prefixes (for example{" "}
                    <code className="font-mono text-[#A1A1AA]">cargo test</code> or{" "}
                    <code className="font-mono text-[#A1A1AA]">git status</code>). Unrestricted
                    permanent &ldquo;always&rdquo; approval on generic shell execution is disabled
                    by design.
                  </p>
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

              {activePolicy.shellPrefixAllowlist.length > 0 ? (
                <div className="mt-3 flex flex-wrap gap-1.5">
                  {activePolicy.shellPrefixAllowlist.map((prefix) => (
                    <span
                      key={prefix}
                      data-testid="shell-prefix-item"
                      className="inline-flex items-center gap-1.5 rounded-md bg-white/[0.05] px-2 py-1 font-mono text-[11px] text-[#FAFAFA]"
                    >
                      <span>{prefix}</span>
                      <button
                        type="button"
                        aria-label={`Remove shell prefix ${prefix}`}
                        onClick={() => handleRemovePrefix(prefix)}
                        className="text-[#71717A] transition-colors hover:text-[#FAFAFA]"
                      >
                        <X className="h-3 w-3" strokeWidth={1.5} />
                      </button>
                    </span>
                  ))}
                </div>
              ) : (
                <p className="mt-2.5 text-[11px] text-[#71717A]">
                  No shell command prefixes allowlisted.
                </p>
              )}
            </section>

            <section className="border-t border-white/[0.06] pt-5">
              <div className="flex items-start justify-between gap-3">
                <div>
                  <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                    Deny glob rules
                  </h4>
                  <p className="mt-0.5 text-xs text-[#71717A]">
                    Block matching tool targets unconditionally using{" "}
                    <code className="font-mono text-[#A1A1AA]">tool(glob)</code> syntax (for example{" "}
                    <code className="font-mono text-[#A1A1AA]">read_file(**/.env*)</code>).
                  </p>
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

              {activePolicy.denyRules.length > 0 ? (
                <div className="mt-3 flex flex-wrap gap-1.5">
                  {activePolicy.denyRules.map((rule) => (
                    <span
                      key={rule}
                      data-testid="deny-rule-item"
                      className="inline-flex items-center gap-1.5 rounded-md bg-[#241316] px-2 py-1 font-mono text-[11px] text-[#fca5a5]"
                    >
                      <span>{rule}</span>
                      <button
                        type="button"
                        aria-label={`Remove deny rule ${rule}`}
                        onClick={() => handleRemoveDenyRule(rule)}
                        className="text-[#fca5a5]/70 transition-colors hover:text-[#fca5a5]"
                      >
                        <X className="h-3 w-3" strokeWidth={1.5} />
                      </button>
                    </span>
                  ))}
                </div>
              ) : (
                <p className="mt-2.5 text-[11px] text-[#71717A]">No custom deny rules set.</p>
              )}
            </section>

            {activePolicy.projectAllowedTools.length > 0 && (
              <section className="border-t border-white/[0.06] pt-5">
                <div className="flex items-center gap-2">
                  <Shield className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
                  <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                    Granted project tools
                  </h4>
                </div>
                <div className="mt-2.5 flex flex-wrap gap-1.5">
                  {activePolicy.projectAllowedTools.map((tool) => (
                    <span
                      key={tool}
                      className="inline-flex items-center gap-1.5 rounded-md bg-white/[0.05] px-2 py-1 font-mono text-[11px] text-[#A1A1AA]"
                    >
                      <span>{tool}</span>
                      <button
                        type="button"
                        aria-label={`Revoke tool ${tool}`}
                        onClick={() => handleRevokeProjectTool(tool)}
                        className="text-[#71717A] transition-colors hover:text-[#FAFAFA]"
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

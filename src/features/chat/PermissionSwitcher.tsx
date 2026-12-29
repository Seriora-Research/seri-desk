import {
  Check,
  ChevronDown,
  Lock,
  Shield,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
} from "lucide-react";
import { memo, useEffect, useRef, useState } from "react";
import type { PermissionMode } from "../../bindings/tauri";
import { InfoTooltip } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";

export interface PermissionSwitcherProps {
  disabled?: boolean;
}

interface PermissionModeOption {
  id: PermissionMode;
  label: string;
  description: string;
  icon: typeof Lock;
}

const PERMISSION_MODE_OPTIONS: readonly PermissionModeOption[] = [
  {
    id: "read-only",
    label: "Read-Only",
    description: "Read workspace files only.",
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
    description: "Automatically decide from settings.",
    icon: ShieldCheck,
  },
  {
    id: "turbo",
    label: "Turbo",
    description: "Run all tools without prompts.",
    icon: ShieldAlert,
  },
];

function modeIconTone(mode: PermissionMode): string {
  if (mode === "auto") return "text-[var(--ds-status-green-mid)]";
  if (mode === "turbo") return "text-[var(--ds-accent)]";
  if (mode === "read-only") return "text-[var(--ds-status-orange)]";
  return "text-[var(--ds-text-secondary)]";
}

export const PermissionSwitcher = memo(function PermissionSwitcher({
  disabled = false,
}: PermissionSwitcherProps) {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const globalPermissionPolicy = useAppSelector((s) => s.globalPermissionPolicy);
  const projectPermissionPolicyByProject = useAppSelector(
    (s) => s.projectPermissionPolicyByProject,
  );
  const sessionPermissionModeBySession = useAppSelector((s) => s.sessionPermissionModeBySession);
  const draftPermissionMode = useAppSelector((s) => s.draftPermissionMode);
  const setConversationPermissionMode = useAppSelector((s) => s.setConversationPermissionMode);
  const openSettings = useAppSelector((s) => s.openSettings);

  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);

  const settingsDefaultMode: PermissionMode = (
    projectPermissionPolicyByProject[activeProjectId] ?? globalPermissionPolicy
  ).mode;
  const conversationOverride = activeSessionId
    ? (sessionPermissionModeBySession[activeSessionId] ?? null)
    : draftPermissionMode;
  const activeMode: PermissionMode = conversationOverride ?? settingsDefaultMode;
  const activeSpec: PermissionModeOption = PERMISSION_MODE_OPTIONS.find(
    (item) => item.id === activeMode,
  ) ?? {
    id: "ask",
    label: "Ask",
    description: "Ask before sensitive operations.",
    icon: Shield,
  };
  const ActiveIcon = activeSpec.icon;

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (
        containerRef.current &&
        event.target instanceof Node &&
        !containerRef.current.contains(event.target)
      ) {
        setOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  const iconTone = modeIconTone(activeMode);

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        disabled={disabled}
        data-testid="permission-switcher-btn"
        data-permission-mode={activeMode}
        aria-expanded={open}
        aria-haspopup="listbox"
        title={`Permission mode: ${activeSpec.label}`}
        onClick={() => setOpen((prev) => !prev)}
        className="ds-focus-ring inline-flex h-7 items-center gap-1.5 rounded-[6px] px-2 text-[12px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:pointer-events-none disabled:opacity-45"
      >
        <ActiveIcon className={`h-3.5 w-3.5 shrink-0 ${iconTone}`} strokeWidth={1.65} />
        <span>{activeSpec.label}</span>
        <ChevronDown className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.75} />
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Select permission mode"
          data-testid="permission-switcher-popover"
          className="ds-menu ds-animate-popover absolute right-0 bottom-full z-40 mb-2 w-[316px] overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)]"
        >
          <div className="flex items-center gap-1.5 px-3 pt-2.5 pb-1 text-[11px] font-medium text-[var(--ds-text-muted)]">
            <span>This Conversation</span>
            <InfoTooltip
              label="This Conversation"
              text="Only this conversation uses this preset."
            />
          </div>

          <div role="listbox" aria-label="Permission modes" className="flex flex-col gap-0.5 p-1.5">
            {PERMISSION_MODE_OPTIONS.map((option) => {
              const Icon = option.icon;
              const selected = option.id === activeMode;
              const isFromSettings = option.id === settingsDefaultMode;
              return (
                <button
                  key={option.id}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  data-testid={`perm-switcher-option-${option.id}`}
                  onClick={() => {
                    setOpen(false);
                    void setConversationPermissionMode(option.id);
                  }}
                  className={`ds-focus-ring flex w-full items-start gap-2.5 rounded-[6px] px-2.5 py-2 text-left transition-colors ${
                    selected ? "bg-[var(--ds-bg-active)]" : "hover:bg-[var(--ds-bg-hover)]"
                  }`}
                >
                  <Icon
                    className={`mt-0.5 h-4 w-4 shrink-0 ${modeIconTone(option.id)}`}
                    strokeWidth={1.65}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      <span className="text-[13px] font-medium tracking-[-0.01em] text-[var(--ds-text-primary)]">
                        {option.label}
                      </span>
                      {isFromSettings && (
                        <span
                          data-testid={`perm-from-settings-${option.id}`}
                          className="rounded-full bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 text-[10.5px] font-normal text-[var(--ds-text-secondary)]"
                        >
                          From settings
                        </span>
                      )}
                    </div>
                    <p className="mt-0.5 truncate text-[11.5px] leading-snug text-[var(--ds-text-secondary)]">
                      {option.description}
                    </p>
                  </div>
                  {selected && (
                    <Check
                      className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-accent)]"
                      strokeWidth={2}
                    />
                  )}
                </button>
              );
            })}
          </div>

          <div className="flex items-center justify-between border-t border-[var(--ds-border-color)] bg-[var(--ds-bg-canvas)] px-3 py-1.5">
            <button
              type="button"
              data-testid="perm-switcher-settings-btn"
              onClick={() => {
                setOpen(false);
                openSettings("permissions");
              }}
              className="ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] text-[11px] text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
            >
              <SlidersHorizontal className="h-3 w-3" strokeWidth={1.5} />
              <span>Permission rules</span>
            </button>
          </div>
        </div>
      )}
    </div>
  );
});

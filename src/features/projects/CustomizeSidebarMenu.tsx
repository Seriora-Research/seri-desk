import {
  Check,
  CheckCheck,
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  ChevronUp,
  RotateCcw,
} from "lucide-react";
import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  countActiveFilters,
  DEFAULT_SIDEBAR_FILTERS,
  GROUP_BY_LABELS,
  type SidebarFilters,
  type SidebarGroupBy,
  type SidebarPreferences,
  type SidebarSortBy,
  SORT_BY_LABELS,
} from "./sidebarPreferences";

export interface CustomizeSidebarMenuProps {
  open: boolean;
  anchorRect: { top: number; bottom: number; left: number; right: number } | null;
  prefs: SidebarPreferences;
  onClose: () => void;
  onChangePrefs: (next: SidebarPreferences) => void;
  onMarkAllRead: () => void;
  onExpandAllProjects: () => void;
  onCollapseAllProjects: () => void;
  onResetView: () => void;
}

type ActiveSubmenu = "group" | "sort" | "filters" | null;

const GROUP_OPTIONS: readonly SidebarGroupBy[] = ["project", "none", "status"];
const SORT_OPTIONS: readonly SidebarSortBy[] = [
  "updated",
  "lastMessage",
  "created",
  "alphabetical",
  "manual",
];
const FILTER_OPTIONS: ReadonlyArray<{ key: keyof SidebarFilters; label: string }> = [
  { key: "unreadOnly", label: "Unread" },
  { key: "pinnedOnly", label: "Pinned" },
  { key: "activeOnly", label: "Active / Running" },
  { key: "withIntegrationsOnly", label: "With Integrations" },
];

const ROW_CLS =
  "ds-focus-ring flex w-full items-center justify-between gap-3 rounded-[7px] px-2.5 py-1.5 text-left text-[12.5px] font-normal text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]";

export const CustomizeSidebarMenu = memo(function CustomizeSidebarMenu({
  open,
  anchorRect,
  prefs,
  onClose,
  onChangePrefs,
  onMarkAllRead,
  onExpandAllProjects,
  onCollapseAllProjects,
  onResetView,
}: CustomizeSidebarMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);
  const groupTriggerRef = useRef<HTMLButtonElement>(null);
  const sortTriggerRef = useRef<HTMLButtonElement>(null);
  const filtersTriggerRef = useRef<HTMLButtonElement>(null);

  const [coords, setCoords] = useState<{ top: number; left: number }>({ top: 0, left: 0 });
  const [activeSubmenu, setActiveSubmenu] = useState<ActiveSubmenu>(null);
  const [submenuCoords, setSubmenuCoords] = useState<{ top: number; left: number }>({
    top: 0,
    left: 0,
  });
  const [advancedOpen, setAdvancedOpen] = useState(false);

  useLayoutEffect(() => {
    if (!open || !anchorRect) return;
    const width = menuRef.current?.offsetWidth ?? 236;
    const height = menuRef.current?.offsetHeight ?? 230;
    const pad = 10;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;

    const left = Math.max(pad, Math.min(anchorRect.left, vw - width - pad));
    const top = Math.max(pad, Math.min(anchorRect.bottom + 6, vh - height - pad));
    setCoords({ top, left });
  }, [open, anchorRect]);

  useLayoutEffect(() => {
    if (!open || !activeSubmenu) return;
    const triggerEl =
      activeSubmenu === "group"
        ? groupTriggerRef.current
        : activeSubmenu === "sort"
          ? sortTriggerRef.current
          : filtersTriggerRef.current;
    if (!triggerEl) return;

    const rect = triggerEl.getBoundingClientRect();
    const subWidth = 188;
    const subHeight = 190;
    const pad = 10;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;

    let left = rect.right + 6;
    if (left + subWidth + pad > vw) {
      left = Math.max(pad, rect.left - subWidth - 6);
    }
    const top = Math.max(pad, Math.min(rect.top - 4, vh - subHeight - pad));
    setSubmenuCoords({ top, left });
  }, [open, activeSubmenu]);

  useEffect(() => {
    if (!open) {
      setActiveSubmenu(null);
      setAdvancedOpen(false);
      return;
    }
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (menuRef.current && target && menuRef.current.contains(target)) {
        return;
      }
      onClose();
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [open, onClose]);

  if (!open || !anchorRect || typeof document === "undefined") {
    return null;
  }

  const activeFilterCount = countActiveFilters(prefs.filters);
  const hasNonDefaultPrefs =
    prefs.groupBy !== "project" ||
    prefs.sortBy !== "updated" ||
    prefs.archivedOnly ||
    activeFilterCount > 0;

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      aria-label="Customize sidebar"
      data-testid="customize-sidebar-menu"
      style={{ top: coords.top, left: coords.left }}
      className="ds-menu ds-animate-popover fixed z-[90] min-w-[236px] rounded-[12px] bg-[var(--ds-bg-elevated)] p-1.5"
    >
      <button
        ref={groupTriggerRef}
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={activeSubmenu === "group"}
        data-testid="customize-group-trigger"
        onMouseEnter={() => setActiveSubmenu("group")}
        onClick={() => setActiveSubmenu((prev) => (prev === "group" ? null : "group"))}
        className={`${ROW_CLS} ${activeSubmenu === "group" ? "bg-[var(--ds-bg-hover)]" : ""}`}
      >
        <span>Group By</span>
        <span className="flex items-center gap-1 text-[12px] text-[var(--ds-text-muted)]">
          <span>{GROUP_BY_LABELS[prefs.groupBy]}</span>
          <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
        </span>
      </button>

      <button
        ref={sortTriggerRef}
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={activeSubmenu === "sort"}
        data-testid="customize-sort-trigger"
        onMouseEnter={() => setActiveSubmenu("sort")}
        onClick={() => setActiveSubmenu((prev) => (prev === "sort" ? null : "sort"))}
        className={`${ROW_CLS} ${activeSubmenu === "sort" ? "bg-[var(--ds-bg-hover)]" : ""}`}
      >
        <span>Sort By</span>
        <span className="flex items-center gap-1 text-[12px] text-[var(--ds-text-muted)]">
          <span>{SORT_BY_LABELS[prefs.sortBy]}</span>
          <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
        </span>
      </button>

      <button
        ref={filtersTriggerRef}
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={activeSubmenu === "filters"}
        data-testid="customize-filters-trigger"
        onMouseEnter={() => setActiveSubmenu("filters")}
        onClick={() => setActiveSubmenu((prev) => (prev === "filters" ? null : "filters"))}
        className={`${ROW_CLS} ${activeSubmenu === "filters" ? "bg-[var(--ds-bg-hover)]" : ""}`}
      >
        <span>Filters</span>
        <span className="flex items-center gap-1 text-[12px] text-[var(--ds-text-muted)]">
          {activeFilterCount > 0 && (
            <span className="inline-flex min-w-[16px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1 font-mono text-[10px] font-medium text-[var(--ds-accent)]">
              {activeFilterCount}
            </span>
          )}
          <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
        </span>
      </button>

      <button
        type="button"
        role="switch"
        aria-checked={prefs.archivedOnly}
        aria-label="Archived Only"
        data-testid="customize-archived-only-toggle"
        onMouseEnter={() => setActiveSubmenu(null)}
        onClick={() => onChangePrefs({ ...prefs, archivedOnly: !prefs.archivedOnly })}
        className={ROW_CLS}
      >
        <span>Archived Only</span>
        <span
          aria-hidden="true"
          className={`relative inline-flex h-[18px] w-[32px] shrink-0 items-center rounded-full transition-colors duration-150 ${
            prefs.archivedOnly ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
          }`}
        >
          <span
            className={`inline-block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform duration-150 ${
              prefs.archivedOnly ? "translate-x-[16px]" : "translate-x-[2px]"
            }`}
          />
        </span>
      </button>

      <div className="my-1.5 h-px bg-[var(--ds-border-color)]" />

      <button
        type="button"
        role="menuitem"
        aria-expanded={advancedOpen}
        data-testid="customize-advanced-toggle"
        onMouseEnter={() => setActiveSubmenu(null)}
        onClick={() => setAdvancedOpen((prev) => !prev)}
        className={ROW_CLS}
      >
        <span className="text-[var(--ds-text-secondary)]">Advanced</span>
        {advancedOpen ? (
          <ChevronUp className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
        ) : (
          <ChevronDown className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
        )}
      </button>

      {advancedOpen && (
        <div className="mt-0.5 flex flex-col gap-0.5 pl-1">
          <button
            type="button"
            role="menuitem"
            data-testid="customize-mark-all-read"
            onClick={() => {
              onMarkAllRead();
              onClose();
            }}
            className={ROW_CLS}
          >
            <span className="flex items-center gap-2">
              <CheckCheck className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
              <span>Mark All as Read</span>
            </span>
          </button>

          {prefs.groupBy === "project" && (
            <>
              <button
                type="button"
                role="menuitem"
                data-testid="customize-expand-all"
                onClick={() => {
                  onExpandAllProjects();
                  onClose();
                }}
                className={ROW_CLS}
              >
                <span className="flex items-center gap-2">
                  <ChevronsUpDown
                    className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                    strokeWidth={1.6}
                  />
                  <span>Expand All Projects</span>
                </span>
              </button>
              <button
                type="button"
                role="menuitem"
                data-testid="customize-collapse-all"
                onClick={() => {
                  onCollapseAllProjects();
                  onClose();
                }}
                className={ROW_CLS}
              >
                <span className="flex items-center gap-2">
                  <ChevronsDownUp
                    className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                    strokeWidth={1.6}
                  />
                  <span>Collapse All Projects</span>
                </span>
              </button>
            </>
          )}

          {hasNonDefaultPrefs && (
            <button
              type="button"
              role="menuitem"
              data-testid="customize-reset-view"
              onClick={() => {
                onResetView();
                onClose();
              }}
              className={ROW_CLS}
            >
              <span className="flex items-center gap-2 text-[var(--ds-text-secondary)]">
                <RotateCcw className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
                <span>Reset View</span>
              </span>
            </button>
          )}
        </div>
      )}

      {activeSubmenu === "group" && (
        <div
          role="menu"
          data-testid="customize-group-submenu"
          style={{ top: submenuCoords.top, left: submenuCoords.left }}
          className="ds-menu ds-animate-popover fixed z-[95] min-w-[172px] rounded-[11px] bg-[var(--ds-bg-elevated)] p-1.5"
        >
          {GROUP_OPTIONS.map((opt) => {
            const active = prefs.groupBy === opt;
            return (
              <button
                key={opt}
                type="button"
                role="menuitemradio"
                aria-checked={active}
                data-testid={`customize-group-${opt}`}
                onClick={() => {
                  onChangePrefs({ ...prefs, groupBy: opt });
                  onClose();
                }}
                className={`${ROW_CLS} ${active ? "font-medium" : ""}`}
              >
                <span>{opt === "none" ? "None (Flat)" : GROUP_BY_LABELS[opt]}</span>
                {active && (
                  <Check className="h-3.5 w-3.5 text-[var(--ds-text-primary)]" strokeWidth={2} />
                )}
              </button>
            );
          })}
        </div>
      )}

      {activeSubmenu === "sort" && (
        <div
          role="menu"
          data-testid="customize-sort-submenu"
          style={{ top: submenuCoords.top, left: submenuCoords.left }}
          className="ds-menu ds-animate-popover fixed z-[95] min-w-[180px] rounded-[11px] bg-[var(--ds-bg-elevated)] p-1.5"
        >
          {SORT_OPTIONS.map((opt) => {
            const active = prefs.sortBy === opt;
            return (
              <button
                key={opt}
                type="button"
                role="menuitemradio"
                aria-checked={active}
                data-testid={`customize-sort-${opt}`}
                onClick={() => {
                  onChangePrefs({ ...prefs, sortBy: opt });
                  onClose();
                }}
                className={`${ROW_CLS} ${active ? "font-medium" : ""}`}
              >
                <span>{SORT_BY_LABELS[opt]}</span>
                {active && (
                  <Check className="h-3.5 w-3.5 text-[var(--ds-text-primary)]" strokeWidth={2} />
                )}
              </button>
            );
          })}
        </div>
      )}

      {activeSubmenu === "filters" && (
        <div
          role="menu"
          data-testid="customize-filters-submenu"
          style={{ top: submenuCoords.top, left: submenuCoords.left }}
          className="ds-menu ds-animate-popover fixed z-[95] min-w-[188px] rounded-[11px] bg-[var(--ds-bg-elevated)] p-1.5"
        >
          {FILTER_OPTIONS.map(({ key, label }) => {
            const active = prefs.filters[key];
            return (
              <button
                key={key}
                type="button"
                role="menuitemcheckbox"
                aria-checked={active}
                data-testid={`customize-filter-${key}`}
                onClick={() =>
                  onChangePrefs({
                    ...prefs,
                    filters: { ...prefs.filters, [key]: !active },
                  })
                }
                className={`${ROW_CLS} ${active ? "font-medium" : ""}`}
              >
                <span>{label}</span>
                {active && (
                  <Check className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={2} />
                )}
              </button>
            );
          })}
          {activeFilterCount > 0 && (
            <>
              <div className="my-1 h-px bg-[var(--ds-border-color)]" />
              <button
                type="button"
                role="menuitem"
                data-testid="customize-filters-clear"
                onClick={() =>
                  onChangePrefs({
                    ...prefs,
                    filters: { ...DEFAULT_SIDEBAR_FILTERS },
                  })
                }
                className="ds-focus-ring w-full rounded-[7px] px-2.5 py-1.5 text-left text-[12px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                Clear Filters
              </button>
            </>
          )}
        </div>
      )}
    </div>,
    document.body,
  );
});

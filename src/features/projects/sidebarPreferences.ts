import type { SessionSummary } from "../../bindings/tauri";

export type SidebarGroupBy = "project" | "none" | "status";

export type SidebarSortBy = "updated" | "lastMessage" | "created" | "alphabetical" | "manual";

export interface SidebarFilters {
  unreadOnly: boolean;
  pinnedOnly: boolean;
  activeOnly: boolean;
  withIntegrationsOnly: boolean;
}

export interface SidebarPreferences {
  groupBy: SidebarGroupBy;
  sortBy: SidebarSortBy;
  archivedOnly: boolean;
  filters: SidebarFilters;
}

export interface SessionLiveFlags {
  isWorking: boolean;
  isWaitingApproval: boolean;
}

const STORAGE_KEY = "seri.sidebar.prefs.v1";

export const DEFAULT_SIDEBAR_FILTERS: SidebarFilters = {
  unreadOnly: false,
  pinnedOnly: false,
  activeOnly: false,
  withIntegrationsOnly: false,
};

export const DEFAULT_SIDEBAR_PREFERENCES: SidebarPreferences = {
  groupBy: "project",
  sortBy: "updated",
  archivedOnly: false,
  filters: { ...DEFAULT_SIDEBAR_FILTERS },
};

export const GROUP_BY_LABELS: Record<SidebarGroupBy, string> = {
  project: "Project",
  none: "None",
  status: "Status",
};

export const SORT_BY_LABELS: Record<SidebarSortBy, string> = {
  updated: "Last Updated",
  lastMessage: "Last Message",
  created: "Created",
  alphabetical: "Alphabetical",
  manual: "Manual Order",
};

export function loadSidebarPreferences(): SidebarPreferences {
  if (typeof window === "undefined" || !window.localStorage) {
    return {
      ...DEFAULT_SIDEBAR_PREFERENCES,
      filters: { ...DEFAULT_SIDEBAR_FILTERS },
    };
  }
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      return {
        ...DEFAULT_SIDEBAR_PREFERENCES,
        filters: { ...DEFAULT_SIDEBAR_FILTERS },
      };
    }
    const parsed = JSON.parse(raw) as Partial<SidebarPreferences>;
    const groupBy: SidebarGroupBy =
      parsed.groupBy === "project" || parsed.groupBy === "none" || parsed.groupBy === "status"
        ? parsed.groupBy
        : "project";
    const sortBy: SidebarSortBy =
      parsed.sortBy === "updated" ||
      parsed.sortBy === "lastMessage" ||
      parsed.sortBy === "created" ||
      parsed.sortBy === "alphabetical" ||
      parsed.sortBy === "manual"
        ? parsed.sortBy
        : "updated";
    const archivedOnly = Boolean(parsed.archivedOnly);
    const filters: SidebarFilters = {
      unreadOnly: Boolean(parsed.filters?.unreadOnly),
      pinnedOnly: Boolean(parsed.filters?.pinnedOnly),
      activeOnly: Boolean(parsed.filters?.activeOnly),
      withIntegrationsOnly: Boolean(parsed.filters?.withIntegrationsOnly),
    };
    return { groupBy, sortBy, archivedOnly, filters };
  } catch {
    return {
      ...DEFAULT_SIDEBAR_PREFERENCES,
      filters: { ...DEFAULT_SIDEBAR_FILTERS },
    };
  }
}

export function saveSidebarPreferences(prefs: SidebarPreferences): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // Ignore storage quota errors in restricted webviews.
  }
}

export function countActiveFilters(filters: SidebarFilters): number {
  let count = 0;
  if (filters.unreadOnly) count += 1;
  if (filters.pinnedOnly) count += 1;
  if (filters.activeOnly) count += 1;
  if (filters.withIntegrationsOnly) count += 1;
  return count;
}

export function sessionBranchHasUnread(
  session: SessionSummary,
  children: readonly SessionSummary[] = [],
): boolean {
  if (
    session.markedUnread ||
    (session.unreadMailCount ?? 0) > 0 ||
    (session.integrationThread?.unreadCount ?? 0) > 0
  ) {
    return true;
  }
  for (const child of children) {
    if (
      child.markedUnread ||
      (child.unreadMailCount ?? 0) > 0 ||
      (child.integrationThread?.unreadCount ?? 0) > 0
    ) {
      return true;
    }
  }
  return false;
}

export function matchesSidebarFilters(
  session: SessionSummary,
  children: readonly SessionSummary[],
  live: SessionLiveFlags,
  filters: SidebarFilters,
): boolean {
  if (filters.unreadOnly && !sessionBranchHasUnread(session, children)) {
    return false;
  }
  if (filters.pinnedOnly && !session.pinned) {
    return false;
  }
  if (filters.activeOnly && !live.isWorking && !live.isWaitingApproval) {
    return false;
  }
  if (filters.withIntegrationsOnly && children.length === 0 && !session.integrationThread) {
    return false;
  }
  return true;
}

export type SidebarStatusBucket = "active" | "unread" | "idle";

export function classifySessionStatusBucket(
  session: SessionSummary,
  children: readonly SessionSummary[],
  live: SessionLiveFlags,
): SidebarStatusBucket {
  if (live.isWorking || live.isWaitingApproval) {
    return "active";
  }
  if (sessionBranchHasUnread(session, children)) {
    return "unread";
  }
  return "idle";
}

export function sortTopLevelSessions(
  sessions: readonly SessionSummary[],
  sortBy: SidebarSortBy,
): SessionSummary[] {
  const copy = [...sessions];
  copy.sort((a, b) => {
    const pinDiff = Number(Boolean(b.pinned)) - Number(Boolean(a.pinned));
    if (pinDiff !== 0) return pinDiff;

    if (sortBy === "manual") {
      const aOrd = a.sortOrder ?? Number.MAX_SAFE_INTEGER;
      const bOrd = b.sortOrder ?? Number.MAX_SAFE_INTEGER;
      if (aOrd !== bOrd) return aOrd - bOrd;
      return b.updatedAtMs - a.updatedAtMs;
    }
    if (sortBy === "lastMessage") {
      const aTs = a.lastMessageAtMs ?? a.updatedAtMs;
      const bTs = b.lastMessageAtMs ?? b.updatedAtMs;
      if (bTs !== aTs) return bTs - aTs;
      return b.updatedAtMs - a.updatedAtMs;
    }
    if (sortBy === "created") {
      if (b.createdAtMs !== a.createdAtMs) return b.createdAtMs - a.createdAtMs;
      return b.updatedAtMs - a.updatedAtMs;
    }
    if (sortBy === "alphabetical") {
      const titleCmp = a.title.localeCompare(b.title, undefined, { sensitivity: "base" });
      if (titleCmp !== 0) return titleCmp;
      return b.updatedAtMs - a.updatedAtMs;
    }
    if (b.updatedAtMs !== a.updatedAtMs) return b.updatedAtMs - a.updatedAtMs;
    return b.createdAtMs - a.createdAtMs;
  });
  return copy;
}

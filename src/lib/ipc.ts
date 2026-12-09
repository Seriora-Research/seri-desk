import { open } from "@tauri-apps/plugin-dialog";
import {
  type AppInfo,
  type CreateProjectInput,
  type CreateSessionInput_Deserialize,
  commands,
  type MessageSearchHit,
  type Project,
  type SessionSummary,
  type UpdateProjectInput_Deserialize,
} from "../bindings/tauri";

export const GENERAL_PROJECT_ID = "general";

export type RuntimeMode = "desktop" | "preview";

export interface DesktopClient {
  readonly mode: RuntimeMode;
  appInfo(): Promise<AppInfo>;
  listProjects(includeArchived: boolean): Promise<Project[]>;
  createProject(input: CreateProjectInput): Promise<Project>;
  updateProject(id: string, input: UpdateProjectInput_Deserialize): Promise<Project>;
  deleteProject(id: string): Promise<void>;
  listSessions(projectId: string): Promise<SessionSummary[]>;
  createSession(input: CreateSessionInput_Deserialize): Promise<SessionSummary>;
  deleteSession(id: string): Promise<void>;
  searchMessages(
    projectId: string | null,
    query: string,
    limit?: number | null,
  ): Promise<MessageSearchHit[]>;
  pickFolders(): Promise<string[]>;
}

export interface PreviewMessageSeed {
  sessionId: string;
  projectId: string;
  seq: number;
  text: string;
  createdAtMs?: number;
}

export interface PreviewSeed {
  appInfo?: AppInfo;
  projects?: Project[];
  sessions?: SessionSummary[];
  messages?: PreviewMessageSeed[];
  pickFoldersResult?: string[];
}

const DEFAULT_PREVIEW_INFO: AppInfo = {
  name: "Seri",
  version: "0.1.0",
  platform: "web",
};

const DEFAULT_SESSION_TITLE = "New session";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function formatError(err: unknown): string {
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message;
  }
  if (typeof err === "string" && err.trim().length > 0) {
    return err;
  }
  return "An unexpected error occurred.";
}

export function dedupeRoots(roots: readonly string[]): string[] {
  const seen = new Set<string>();
  const normalized: string[] = [];
  for (const raw of roots) {
    const trimmed = raw.trim();
    if (trimmed.length === 0 || seen.has(trimmed)) {
      continue;
    }
    seen.add(trimmed);
    normalized.push(trimmed);
  }
  return normalized;
}

export function createTauriClient(): DesktopClient {
  return {
    mode: "desktop",
    appInfo: () => commands.appInfo(),
    listProjects: (includeArchived) => commands.listProjects(includeArchived),
    createProject: (input) => commands.createProject(input),
    updateProject: (id, input) => commands.updateProject(id, input),
    deleteProject: async (id) => {
      await commands.deleteProject(id);
    },
    listSessions: (projectId) => commands.listSessions(projectId),
    createSession: (input) => commands.createSession(input),
    deleteSession: async (id) => {
      await commands.deleteSession(id);
    },
    searchMessages: (projectId, query, limit = 50) =>
      commands.searchMessages(projectId, query, limit ?? null),
    pickFolders: async () => {
      const selected = await open({ directory: true, multiple: true });
      if (selected === null) {
        return [];
      }
      return Array.isArray(selected) ? selected : [selected];
    },
  };
}

function makeSnippet(text: string, query: string): string {
  const lowerText = text.toLowerCase();
  const lowerQuery = query.toLowerCase();
  const matchIdx = lowerText.indexOf(lowerQuery);
  if (matchIdx === -1) {
    return text.slice(0, 120);
  }
  const start = Math.max(0, matchIdx - 32);
  const end = Math.min(text.length, matchIdx + query.length + 64);
  const prefix = start > 0 ? "..." : "";
  const suffix = end < text.length ? "..." : "";
  return `${prefix}${text.slice(start, end)}${suffix}`;
}

export function createPreviewClient(seed: PreviewSeed = {}): DesktopClient {
  const info: AppInfo = seed.appInfo ?? DEFAULT_PREVIEW_INFO;
  let clock = Date.now();
  const nextTimestamp = () => {
    clock += 1;
    return clock;
  };
  let counter = 0;
  const nextId = (prefix: string) => {
    counter += 1;
    return `${prefix}-${counter}`;
  };

  const baseNow = nextTimestamp();
  const projects = new Map<string, Project>();
  const generalProject: Project = {
    id: GENERAL_PROJECT_ID,
    name: "General",
    kind: "general",
    roots: [],
    archived: false,
    createdAtMs: baseNow,
    updatedAtMs: baseNow,
  };
  projects.set(generalProject.id, generalProject);
  for (const project of seed.projects ?? []) {
    projects.set(project.id, { ...project, roots: [...project.roots] });
  }

  const sessions = new Map<string, SessionSummary>();
  for (const session of seed.sessions ?? []) {
    sessions.set(session.id, { ...session });
  }

  const messages: PreviewMessageSeed[] = (seed.messages ?? []).map((msg) => ({ ...msg }));

  return {
    mode: "preview",
    async appInfo() {
      return { ...info };
    },
    async listProjects(includeArchived) {
      return Array.from(projects.values())
        .filter((project) => includeArchived || !project.archived)
        .sort((a, b) => {
          if (a.kind === "general" && b.kind !== "general") return -1;
          if (a.kind !== "general" && b.kind === "general") return 1;
          if (b.updatedAtMs !== a.updatedAtMs) return b.updatedAtMs - a.updatedAtMs;
          return b.createdAtMs - a.createdAtMs;
        })
        .map((project) => ({ ...project, roots: [...project.roots] }));
    },
    async createProject(input) {
      const name = input.name.trim();
      if (name.length === 0) {
        throw new Error("Project name cannot be empty.");
      }
      const now = nextTimestamp();
      const project: Project = {
        id: nextId("proj"),
        name,
        kind: "workspace",
        roots: dedupeRoots(input.roots),
        archived: false,
        createdAtMs: now,
        updatedAtMs: now,
      };
      projects.set(project.id, project);
      return { ...project, roots: [...project.roots] };
    },
    async updateProject(id, input) {
      const existing = projects.get(id);
      if (!existing) {
        throw new Error(`Project '${id}' not found.`);
      }
      const isGeneral = existing.id === GENERAL_PROJECT_ID || existing.kind === "general";
      if (isGeneral) {
        if (input.archived === true) {
          throw new Error("The default General project cannot be archived.");
        }
        if (input.roots && dedupeRoots(input.roots).length > 0) {
          throw new Error("The default General project cannot bind workspace roots.");
        }
      }

      const nextName =
        input.name !== undefined && input.name !== null ? input.name.trim() : existing.name;
      if (nextName.length === 0) {
        throw new Error("Project name cannot be empty.");
      }

      const updated: Project = {
        ...existing,
        name: nextName,
        roots:
          input.roots !== undefined && input.roots !== null
            ? dedupeRoots(input.roots)
            : [...existing.roots],
        archived:
          input.archived !== undefined && input.archived !== null
            ? input.archived
            : existing.archived,
        updatedAtMs: nextTimestamp(),
      };
      projects.set(id, updated);
      return { ...updated, roots: [...updated.roots] };
    },
    async deleteProject(id) {
      const existing = projects.get(id);
      if (!existing) {
        throw new Error(`Project '${id}' not found.`);
      }
      if (existing.id === GENERAL_PROJECT_ID || existing.kind === "general") {
        throw new Error("The default General project cannot be deleted.");
      }
      projects.delete(id);
      for (const [sessionId, session] of sessions.entries()) {
        if (session.projectId === id) {
          sessions.delete(sessionId);
        }
      }
      for (let idx = messages.length - 1; idx >= 0; idx -= 1) {
        if (messages[idx]?.projectId === id) {
          messages.splice(idx, 1);
        }
      }
    },
    async listSessions(projectId) {
      return Array.from(sessions.values())
        .filter((session) => session.projectId === projectId)
        .sort((a, b) => {
          if (b.updatedAtMs !== a.updatedAtMs) return b.updatedAtMs - a.updatedAtMs;
          return b.createdAtMs - a.createdAtMs;
        })
        .map((session) => ({ ...session }));
    },
    async createSession(input) {
      if (!projects.has(input.projectId)) {
        throw new Error(`Project '${input.projectId}' not found.`);
      }
      const trimmedTitle = input.title?.trim() ?? "";
      const title = trimmedTitle.length > 0 ? trimmedTitle : DEFAULT_SESSION_TITLE;
      const now = nextTimestamp();
      const session: SessionSummary = {
        id: nextId("sess"),
        projectId: input.projectId,
        parentSessionId: null,
        forkFromSeq: null,
        title,
        modelProvider: null,
        modelId: null,
        credentialKind: null,
        reasoningEffort: null,
        createdAtMs: now,
        updatedAtMs: now,
      };
      sessions.set(session.id, session);
      return { ...session };
    },
    async deleteSession(id) {
      sessions.delete(id);
      for (let idx = messages.length - 1; idx >= 0; idx -= 1) {
        if (messages[idx]?.sessionId === id) {
          messages.splice(idx, 1);
        }
      }
    },
    async searchMessages(projectId, query, limit = 50) {
      const trimmed = query.trim();
      if (trimmed.length === 0) {
        return [];
      }
      const needle = trimmed.toLowerCase();
      const maxHits = limit && limit > 0 ? limit : 50;
      const hits: MessageSearchHit[] = [];

      for (const msg of messages) {
        if (projectId !== null && msg.projectId !== projectId) {
          continue;
        }
        const session = sessions.get(msg.sessionId);
        if (!session) {
          continue;
        }
        if (msg.text.toLowerCase().includes(needle)) {
          hits.push({
            sessionId: msg.sessionId,
            projectId: msg.projectId,
            sessionTitle: session.title,
            seq: msg.seq,
            snippet: makeSnippet(msg.text, trimmed),
            createdAtMs: msg.createdAtMs ?? session.updatedAtMs,
          });
        }
      }

      if (hits.length === 0) {
        for (const session of sessions.values()) {
          if (projectId !== null && session.projectId !== projectId) {
            continue;
          }
          if (session.title.toLowerCase().includes(needle)) {
            hits.push({
              sessionId: session.id,
              projectId: session.projectId,
              sessionTitle: session.title,
              seq: 0,
              snippet: session.title,
              createdAtMs: session.updatedAtMs,
            });
          }
        }
      }

      hits.sort((a, b) => b.createdAtMs - a.createdAtMs);
      return hits.slice(0, maxHits);
    },
    async pickFolders() {
      return seed.pickFoldersResult ? [...seed.pickFoldersResult] : [];
    },
  };
}

export function createDesktopClient(): DesktopClient {
  return isTauriRuntime() ? createTauriClient() : createPreviewClient();
}

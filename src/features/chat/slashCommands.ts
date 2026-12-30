import type { PermissionMode, SkillSummaryView_Serialize } from "../../bindings/tauri";

export type SlashCommandAccent = "indigo" | "sky" | "emerald" | "amber" | "violet";

export type SlashCommandIcon =
  | "plan"
  | "ask"
  | "auto"
  | "turbo"
  | "readonly"
  | "compact"
  | "undo"
  | "new"
  | "agent"
  | "evolve"
  | "reflex"
  | "schedule"
  | "arena"
  | "persistent"
  | "swarm"
  | "skill";

export interface SlashCommandDef {
  name: string;
  command: string;
  description: string;
  takesArgs: boolean;
  accent: SlashCommandAccent;
  colorClass: string;
  icon: SlashCommandIcon;
  kind: "builtin" | "skill";
  permissionMode?: PermissionMode;
}

export interface ParsedSlashInput {
  token: string;
  command: SlashCommandDef | null;
  rawRest: string;
  args: string;
  isTypingCommand: boolean;
}

export const BUILTIN_SLASH_COMMANDS: readonly SlashCommandDef[] = [
  {
    name: "plan",
    command: "/plan",
    description: "Plan carefully before executing a task.",
    takesArgs: true,
    accent: "indigo",
    colorClass: "text-[var(--ds-accent)]",
    icon: "plan",
    kind: "builtin",
  },
  {
    name: "ask",
    command: "/ask",
    description: "Ask before modifying files or running commands.",
    takesArgs: true,
    accent: "sky",
    colorClass: "text-[var(--ds-status-teal)]",
    icon: "ask",
    kind: "builtin",
    permissionMode: "ask",
  },
  {
    name: "auto",
    command: "/auto",
    description: "Automatically decide from settings in this conversation.",
    takesArgs: true,
    accent: "emerald",
    colorClass: "text-[var(--ds-status-green)]",
    icon: "auto",
    kind: "builtin",
    permissionMode: "auto",
  },
  {
    name: "turbo",
    command: "/turbo",
    description: "Run all tools without prompts in this conversation.",
    takesArgs: true,
    accent: "indigo",
    colorClass: "text-[var(--ds-accent)]",
    icon: "turbo",
    kind: "builtin",
    permissionMode: "turbo",
  },
  {
    name: "readonly",
    command: "/readonly",
    description: "Inspect files in read-only mode.",
    takesArgs: true,
    accent: "amber",
    colorClass: "text-[var(--ds-status-orange)]",
    icon: "readonly",
    kind: "builtin",
    permissionMode: "read-only",
  },
  {
    name: "compact",
    command: "/compact",
    description: "Compact conversation history to free up context.",
    takesArgs: false,
    accent: "violet",
    colorClass: "text-[var(--ds-status-purple)]",
    icon: "compact",
    kind: "builtin",
  },
  {
    name: "undo",
    command: "/undo",
    description: "Undo the last checkpoint change.",
    takesArgs: false,
    accent: "violet",
    colorClass: "text-[var(--ds-status-purple)]",
    icon: "undo",
    kind: "builtin",
  },
  {
    name: "new",
    command: "/new",
    description: "Start a new chat session.",
    takesArgs: false,
    accent: "violet",
    colorClass: "text-[var(--ds-status-purple)]",
    icon: "new",
    kind: "builtin",
  },
  {
    name: "agent",
    command: "/agent",
    description: "Create a specialist agent session with custom role, model, or Git worktree.",
    takesArgs: false,
    accent: "sky",
    colorClass: "text-[var(--ds-accent)]",
    icon: "agent",
    kind: "builtin",
  },
  {
    name: "evolve",
    command: "/evolve",
    description: "Evolve global harness policy from past sessions.",
    takesArgs: false,
    accent: "emerald",
    colorClass: "text-[var(--ds-status-green)]",
    icon: "evolve",
    kind: "builtin",
  },
  {
    name: "schedule",
    command: "/schedule",
    description: "Create or manage a recurring automation right from this chat.",
    takesArgs: true,
    accent: "sky",
    colorClass: "text-[var(--ds-accent)]",
    icon: "schedule",
    kind: "builtin",
  },
  {
    name: "automate",
    command: "/automate",
    description: "Alias for /schedule — create a recurring automation from this chat.",
    takesArgs: true,
    accent: "sky",
    colorClass: "text-[var(--ds-accent)]",
    icon: "schedule",
    kind: "builtin",
  },
  {
    name: "reflex",
    command: "/reflex",
    description: "Open or compile deterministic 0-token Reflex procedures.",
    takesArgs: false,
    accent: "emerald",
    colorClass: "text-[var(--ds-status-green)]",
    icon: "reflex",
    kind: "builtin",
  },
  {
    name: "arena",
    command: "/arena",
    description: "Race saved models inline in a dedicated Arena chat (or /arena to configure).",
    takesArgs: true,
    accent: "indigo",
    colorClass: "text-[var(--ds-accent)]",
    icon: "arena",
    kind: "builtin",
  },
  {
    name: "persistent",
    command: "/persistent",
    description: "Run an autonomous multi-cycle goal inline with verification and self-audit.",
    takesArgs: true,
    accent: "violet",
    colorClass: "text-[var(--ds-status-purple)]",
    icon: "persistent",
    kind: "builtin",
  },
  {
    name: "swarm",
    command: "/swarm",
    description: "Split a complex task across coordinated parallel workers sharing a mailbox.",
    takesArgs: true,
    accent: "sky",
    colorClass: "text-[var(--ds-status-teal)]",
    icon: "swarm",
    kind: "builtin",
  },
];

const BUILTIN_NAMES = new Set(BUILTIN_SLASH_COMMANDS.map((cmd) => cmd.name));

export function buildSlashCommands(
  activeSkills: readonly SkillSummaryView_Serialize[],
): SlashCommandDef[] {
  const result: SlashCommandDef[] = [...BUILTIN_SLASH_COMMANDS];
  const seen = new Set<string>(BUILTIN_NAMES);

  for (const skill of activeSkills) {
    const normalized = skill.name.trim().toLowerCase();
    if (!normalized || seen.has(normalized)) {
      continue;
    }
    seen.add(normalized);
    result.push({
      name: skill.name,
      command: `/${skill.name}`,
      description: skill.description || "Run workspace skill.",
      takesArgs: true,
      accent: "violet",
      colorClass: "text-[var(--ds-status-purple)]",
      icon: "skill",
      kind: "skill",
    });
  }

  return result;
}

export function parseSlashInput(
  draft: string,
  commands: readonly SlashCommandDef[],
): ParsedSlashInput {
  if (!draft.startsWith("/")) {
    return {
      token: "",
      command: null,
      rawRest: draft,
      args: "",
      isTypingCommand: false,
    };
  }

  const match = /^(\/[^\s]*)([\s\S]*)$/.exec(draft);
  const token = match?.[1] ?? "/";
  const rawRest = match?.[2] ?? "";
  const normalizedToken = token.toLowerCase();
  const matched = commands.find((cmd) => cmd.command.toLowerCase() === normalizedToken) ?? null;

  return {
    token,
    command: matched,
    rawRest,
    args: rawRest.trim(),
    isTypingCommand: rawRest.length === 0,
  };
}

export function filterSlashCommands(
  commands: readonly SlashCommandDef[],
  token: string,
): SlashCommandDef[] {
  const query = token.replace(/^\//, "").trim().toLowerCase();
  if (query.length === 0) {
    return [...commands];
  }
  const prefixMatches: SlashCommandDef[] = [];
  const substringMatches: SlashCommandDef[] = [];

  for (const cmd of commands) {
    const lowerName = cmd.name.toLowerCase();
    if (lowerName.startsWith(query)) {
      prefixMatches.push(cmd);
    } else if (lowerName.includes(query) || cmd.description.toLowerCase().includes(query)) {
      substringMatches.push(cmd);
    }
  }

  return [...prefixMatches, ...substringMatches];
}

export function isStandaloneBuiltinSlash(parsed: ParsedSlashInput): boolean {
  if (parsed.command?.kind !== "builtin") {
    return false;
  }
  if (!parsed.command.takesArgs) {
    return true;
  }
  return parsed.args.length === 0;
}

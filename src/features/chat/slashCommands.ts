import type { PermissionMode, SkillSummaryView_Serialize } from "../../bindings/tauri";

export type SlashCommandAccent = "indigo" | "sky" | "emerald" | "amber" | "violet";

export interface SlashCommandDef {
  name: string;
  command: string;
  description: string;
  argHint?: string;
  takesArgs: boolean;
  accent: SlashCommandAccent;
  colorClass: string;
  dotClass: string;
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
    description: "Toggle Plan Mode or plan a prompt inline",
    argHint: "[prompt]",
    takesArgs: true,
    accent: "indigo",
    colorClass: "text-[#93c5fd]",
    dotClass: "bg-[#93c5fd]",
    kind: "builtin",
  },
  {
    name: "ask",
    command: "/ask",
    description: "Permission mode: Ask before mutating",
    argHint: "[prompt]",
    takesArgs: true,
    accent: "sky",
    colorClass: "text-[#67e8f9]",
    dotClass: "bg-[#67e8f9]",
    kind: "builtin",
    permissionMode: "ask",
  },
  {
    name: "auto",
    command: "/auto",
    description: "Permission mode: Auto-approve safe actions",
    argHint: "[prompt]",
    takesArgs: true,
    accent: "emerald",
    colorClass: "text-[#86efac]",
    dotClass: "bg-[#86efac]",
    kind: "builtin",
    permissionMode: "auto",
  },
  {
    name: "readonly",
    command: "/readonly",
    description: "Permission mode: Read-Only",
    argHint: "[prompt]",
    takesArgs: true,
    accent: "amber",
    colorClass: "text-[#fcd34d]",
    dotClass: "bg-[#fcd34d]",
    kind: "builtin",
    permissionMode: "read-only",
  },
  {
    name: "compact",
    command: "/compact",
    description: "Compact conversation context",
    takesArgs: false,
    accent: "violet",
    colorClass: "text-[#c4b5fd]",
    dotClass: "bg-[#c4b5fd]",
    kind: "builtin",
  },
  {
    name: "undo",
    command: "/undo",
    description: "Undo last checkpoint",
    takesArgs: false,
    accent: "violet",
    colorClass: "text-[#c4b5fd]",
    dotClass: "bg-[#c4b5fd]",
    kind: "builtin",
  },
  {
    name: "new",
    command: "/new",
    description: "Start a new chat",
    takesArgs: false,
    accent: "violet",
    colorClass: "text-[#c4b5fd]",
    dotClass: "bg-[#c4b5fd]",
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
      description: skill.description || "Run workspace skill",
      argHint: skill.argumentHint ?? undefined,
      takesArgs: true,
      accent: "violet",
      colorClass: "text-[#c4b5fd]",
      dotClass: "bg-[#c4b5fd]",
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

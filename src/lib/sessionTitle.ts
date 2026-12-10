const MAX_INITIAL_TITLE_CHARS = 56;

const LEADING_FILLER_PATTERNS: readonly RegExp[] = [
  /^(?:hola|buenas|hey|hi|hello|che|oye)[,!.\s]+/i,
  /^(?:por favor|please|pls)[,!.\s]+/i,
  /^(?:podes|podés|puedes|podrias|podrías|can you|could you|would you|please)\s+/i,
  /^(?:necesito que|quiero que|me gustaria que|me gustaría que|i need you to|i want you to|help me)\s+/i,
];

function stripMarkdownNoise(text: string): string {
  return text
    .replace(/^\/[a-z0-9_-]+\s+/i, "")
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/^[#>*\-\s]+/, "")
    .replace(/[*_~]+/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

function stripLeadingFillers(text: string): string {
  let current = text;
  for (let pass = 0; pass < 3; pass += 1) {
    let changed = false;
    for (const pattern of LEADING_FILLER_PATTERNS) {
      const next = current.replace(pattern, "").trim();
      if (next !== current && next.length >= 4) {
        current = next;
        changed = true;
      }
    }
    if (!changed) break;
  }
  return current;
}

function capitalizeFirst(text: string): string {
  if (text.length === 0) return text;
  const first = text.slice(0, 1);
  return `${first.toUpperCase()}${text.slice(1)}`;
}

export function deriveInitialSessionTitle(text: string, attachmentCount = 0): string {
  const firstParagraph =
    text
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find((line) => line.length > 0) ?? text;

  const cleaned = stripMarkdownNoise(firstParagraph);
  if (cleaned.length === 0) {
    return attachmentCount > 0 ? "Image conversation" : "New session";
  }

  const concise = stripLeadingFillers(cleaned)
    .replace(/[?!.:;,\s]+$/, "")
    .trim();
  const candidate = capitalizeFirst(concise.length > 0 ? concise : cleaned);

  if (candidate.length <= MAX_INITIAL_TITLE_CHARS) {
    return candidate;
  }

  const slice = candidate.slice(0, MAX_INITIAL_TITLE_CHARS);
  const lastSpace = slice.lastIndexOf(" ");
  if (lastSpace >= 16) {
    return `${slice.slice(0, lastSpace).trimEnd()}…`;
  }
  return `${slice.slice(0, MAX_INITIAL_TITLE_CHARS - 1).trimEnd()}…`;
}

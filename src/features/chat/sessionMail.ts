export interface ParsedSessionMailBlock {
  from: string;
  kind: string;
  hop: number;
  body: string;
  contextRefs: string[];
}

const SESSION_MAIL_REGEX =
  /<session_mail\s+from="([^"]+)"\s+kind="([^"]+)"\s+hop="(\d+)">\s*([\s\S]*?)\s*<\/session_mail>/g;

export function parseSessionMailBlocks(text: string): {
  mailBlocks: ParsedSessionMailBlock[];
  remainingText: string;
} {
  if (!text.includes("<session_mail ")) {
    return { mailBlocks: [], remainingText: text };
  }

  const mailBlocks: ParsedSessionMailBlock[] = [];
  const remaining = text
    .replace(
      SESSION_MAIL_REGEX,
      (_match, from: string, kind: string, hopRaw: string, inner: string) => {
        const trimmedInner = inner.trim();
        const refSplit = trimmedInner.split(/\ncontext_refs:\n/);
        const body = (refSplit[0] ?? "").trim();
        const contextRefs = (refSplit[1] ?? "")
          .split("\n")
          .map((line) => line.trim().replace(/^-\s*/, ""))
          .filter((line) => line.length > 0);
        mailBlocks.push({
          from: from.trim(),
          kind: kind.trim(),
          hop: Number.parseInt(hopRaw, 10) || 0,
          body,
          contextRefs,
        });
        return "";
      },
    )
    .trim();

  return { mailBlocks, remainingText: remaining };
}

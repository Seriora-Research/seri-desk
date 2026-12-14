import type { ReasoningEffort, SendSessionMailRequest_Deserialize } from "../../bindings/tauri";
import { effortToRequestParam, type SelectedModel } from "./chatModels";

export interface ParsedSessionMailBlock {
  from: string;
  kind: string;
  hop: number;
  body: string;
  contextRefs: string[];
}

const SESSION_MAIL_REGEX = /<session_mail\s+([^>]+)>([\s\S]*?)<\/session_mail>/g;

function extractAttr(attrs: string, name: string): string | null {
  const match = new RegExp(`\\b${name}="([^"]*)"`).exec(attrs);
  return match?.[1] ?? null;
}

export function parseSessionMailBlocks(text: string): {
  mailBlocks: ParsedSessionMailBlock[];
  remainingText: string;
} {
  if (!text.includes("<session_mail")) {
    return { mailBlocks: [], remainingText: text };
  }

  const mailBlocks: ParsedSessionMailBlock[] = [];
  const remaining = text
    .replace(SESSION_MAIL_REGEX, (fullMatch, attrs: string, inner: string) => {
      const from = extractAttr(attrs, "from")?.trim();
      const kind = extractAttr(attrs, "kind")?.trim();
      if (!from || !kind) {
        return fullMatch;
      }
      const hopRaw = extractAttr(attrs, "hop") ?? "0";
      const trimmedInner = inner.trim();
      const refSplit = trimmedInner.split(/\ncontext_refs:\n/);
      const body = (refSplit[0] ?? "").trim();
      const contextRefs = (refSplit[1] ?? "")
        .split("\n")
        .map((line) => line.trim().replace(/^-\s*/, ""))
        .filter((line) => line.length > 0);
      mailBlocks.push({
        from,
        kind,
        hop: Number.parseInt(hopRaw, 10) || 0,
        body,
        contextRefs,
      });
      return "";
    })
    .trim();

  return { mailBlocks, remainingText: remaining };
}

export function buildFallbackMailRoute(
  selectedModel: SelectedModel | null,
  selectedEffort: ReasoningEffort,
): Pick<
  SendSessionMailRequest_Deserialize,
  | "fallbackProviderId"
  | "fallbackModelId"
  | "fallbackCredentialKind"
  | "fallbackCredentialId"
  | "fallbackReasoningEffort"
> {
  if (!selectedModel) {
    return {};
  }
  const effort = effortToRequestParam(selectedModel.reasoning, selectedEffort);
  return {
    fallbackProviderId: selectedModel.providerId,
    fallbackModelId: selectedModel.modelId,
    fallbackCredentialKind: selectedModel.credentialKind,
    fallbackCredentialId: selectedModel.credentialId ?? null,
    fallbackReasoningEffort: effort,
  };
}

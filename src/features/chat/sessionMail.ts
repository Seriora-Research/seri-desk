import type { ReasoningEffort, SendSessionMailRequest_Deserialize } from "../../bindings/tauri";
import { effortToRequestParam, type SelectedModel } from "./chatModels";

export interface ParsedSessionMailBlock {
  from: string;
  kind: string;
  hop: number;
  body: string;
  contextRefs: string[];
}

export interface ParsedSessionMailReply {
  from: string;
  sessionId: string;
  body: string;
}

export interface ParsedExternalMessage {
  connector: string;
  sender: string;
  chat: string | null;
  body: string;
}

const SESSION_MAIL_REGEX = /<session_mail\s+([^>]+)>([\s\S]*?)<\/session_mail>/g;
const SESSION_MAIL_REPLY_REGEX =
  /^\s*<session_mail_reply\s+([^>]+)>([\s\S]*?)<\/session_mail_reply>\s*$/;
const EXTERNAL_MESSAGE_REGEX = /<external_message\s+([^>]+)>([\s\S]*?)<\/external_message>/;

export function parseExternalMessage(text: string): ParsedExternalMessage | null {
  if (!text.includes("<external_message")) {
    return null;
  }
  const match = EXTERNAL_MESSAGE_REGEX.exec(text);
  if (!match) {
    return null;
  }
  const attrs = match[1] ?? "";
  const inner = (match[2] ?? "").replace(/<\\\/external_message>/g, "</external_message>").trim();
  const connector = extractAttr(attrs, "connector")?.trim();
  if (!connector) {
    return null;
  }
  const sender = extractAttr(attrs, "sender")?.trim() || "External sender";
  const chat = extractAttr(attrs, "chat")?.trim() || null;
  return {
    connector,
    sender,
    chat,
    body: inner,
  };
}

function extractAttr(attrs: string, name: string): string | null {
  const match = new RegExp(`\\b${name}="([^"]*)"`).exec(attrs);
  return match?.[1] ?? null;
}

export function parseSessionMailReply(text: string): ParsedSessionMailReply | null {
  if (!text.includes("<session_mail_reply")) {
    return null;
  }
  const match = SESSION_MAIL_REPLY_REGEX.exec(text);
  if (!match) {
    return null;
  }
  const attrs = match[1] ?? "";
  const inner = match[2] ?? "";
  const from = extractAttr(attrs, "from")?.trim();
  const sessionId = extractAttr(attrs, "session_id")?.trim();
  if (!from || !sessionId) {
    return null;
  }
  return {
    from,
    sessionId,
    body: inner.trim(),
  };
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

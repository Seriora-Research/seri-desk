import type { ChatMessageView_Serialize, MessagePartView_Serialize } from "../../bindings/tauri";
import type { ToolActivityItem, TurnMetadata } from "./chatModels";

export type TranscriptRenderItem =
  | {
      kind: "user";
      key: string;
      firstSeq: number;
      message: ChatMessageView_Serialize;
    }
  | {
      kind: "assistant-turn";
      key: string;
      firstSeq: number;
      primaryMessage: ChatMessageView_Serialize;
      mergedText: string;
      mergedImages: { sha256: string; mime: string; url: string }[];
      mergedToolActivities: ToolActivityItem[];
      turnMeta?: TurnMetadata;
      workDurationMs: number | null;
    };

function extractToolActivitiesFromMessages(
  group: readonly ChatMessageView_Serialize[],
  toolResultsByCallId: ReadonlyMap<
    string,
    Extract<MessagePartView_Serialize, { type: "toolResult" }>
  >,
): ToolActivityItem[] {
  const items: ToolActivityItem[] = [];
  for (const msg of group) {
    for (const part of msg.parts) {
      if (part.type === "toolCall") {
        const result = toolResultsByCallId.get(part.id);
        const isDenied =
          Boolean(result?.isError) &&
          Boolean(result?.content && /^Permission denied|^User denied/i.test(result.content));
        items.push({
          callId: part.id,
          name: part.name,
          argumentsJson: part.argumentsJson,
          status: !result ? "ok" : isDenied ? "denied" : result.isError ? "error" : "ok",
          outputPreview: result ? (result.content.split("\n")[0] ?? result.content) : null,
          outputContent: result?.content ?? null,
          diff: result?.diff ?? null,
          mcpApp: result?.mcpApp ?? null,
          denialKind: null,
          denialReason: isDenied ? (result?.content ?? null) : null,
        });
      } else if (msg.role === "tool" && part.type === "toolResult") {
        items.push({
          callId: part.toolCallId,
          name: "tool",
          argumentsJson: "{}",
          status: part.isError ? "error" : "ok",
          outputPreview: part.content.split("\n")[0] ?? part.content,
          outputContent: part.content,
          diff: part.diff ?? null,
          mcpApp: part.mcpApp ?? null,
          denialKind: null,
          denialReason: null,
        });
      }
    }
  }
  return items;
}

function partsEqual(
  a: readonly MessagePartView_Serialize[],
  b: readonly MessagePartView_Serialize[],
): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const pa = a[i];
    const pb = b[i];
    if (!pa || !pb || pa.type !== pb.type) return false;
    if (pa.type === "text" && pb.type === "text") {
      if (pa.text !== pb.text) return false;
    } else if (pa.type === "artifactImage" && pb.type === "artifactImage") {
      if (pa.sha256 !== pb.sha256 || pa.url !== pb.url || pa.mime !== pb.mime) return false;
    } else if (pa.type === "toolCall" && pb.type === "toolCall") {
      if (pa.id !== pb.id || pa.name !== pb.name || pa.argumentsJson !== pb.argumentsJson) {
        return false;
      }
    } else if (pa.type === "toolResult" && pb.type === "toolResult") {
      if (
        pa.toolCallId !== pb.toolCallId ||
        pa.isError !== pb.isError ||
        pa.content !== pb.content ||
        pa.diff?.path !== pb.diff?.path ||
        pa.diff?.added !== pb.diff?.added ||
        pa.diff?.removed !== pb.diff?.removed ||
        pa.diff?.hunks.length !== pb.diff?.hunks.length ||
        pa.mcpApp?.id !== pb.mcpApp?.id ||
        pa.mcpApp?.resultJson !== pb.mcpApp?.resultJson
      ) {
        return false;
      }
    }
  }
  return true;
}

function messagesEqual(a: ChatMessageView_Serialize, b: ChatMessageView_Serialize): boolean {
  if (a === b) return true;
  return (
    a.seq === b.seq &&
    a.role === b.role &&
    a.createdAtMs === b.createdAtMs &&
    partsEqual(a.parts, b.parts)
  );
}

function imagesEqual(
  a: readonly { sha256: string; mime: string; url: string }[],
  b: readonly { sha256: string; mime: string; url: string }[],
): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const ia = a[i];
    const ib = b[i];
    if (!ia || !ib || ia.sha256 !== ib.sha256 || ia.url !== ib.url || ia.mime !== ib.mime) {
      return false;
    }
  }
  return true;
}

function toolActivitiesEqual(
  a: readonly ToolActivityItem[],
  b: readonly ToolActivityItem[],
): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const ta = a[i];
    const tb = b[i];
    if (
      !ta ||
      !tb ||
      ta.callId !== tb.callId ||
      ta.name !== tb.name ||
      ta.argumentsJson !== tb.argumentsJson ||
      ta.status !== tb.status ||
      ta.outputPreview !== tb.outputPreview ||
      ta.outputContent !== tb.outputContent ||
      ta.denialKind !== tb.denialKind ||
      ta.denialReason !== tb.denialReason ||
      ta.diff?.path !== tb.diff?.path ||
      ta.diff?.added !== tb.diff?.added ||
      ta.diff?.removed !== tb.diff?.removed ||
      ta.diff?.hunks.length !== tb.diff?.hunks.length ||
      ta.mcpApp?.id !== tb.mcpApp?.id ||
      ta.mcpApp?.resultJson !== tb.mcpApp?.resultJson
    ) {
      return false;
    }
  }
  return true;
}

function turnMetaEqual(a: TurnMetadata | undefined, b: TurnMetadata | undefined): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return (
    a.modelId === b.modelId &&
    a.modelDisplayName === b.modelDisplayName &&
    a.providerId === b.providerId &&
    a.credentialKind === b.credentialKind &&
    a.credentialId === b.credentialId &&
    a.accountLabel === b.accountLabel &&
    a.servedProvider === b.servedProvider &&
    a.latencyMs === b.latencyMs &&
    a.reasoning === b.reasoning &&
    a.doneReason === b.doneReason &&
    a.usage?.inputTokens === b.usage?.inputTokens &&
    a.usage?.outputTokens === b.usage?.outputTokens &&
    a.cost?.amountUsd === b.cost?.amountUsd &&
    a.cost?.status === b.cost?.status
  );
}

export function buildMergedTranscriptItems(
  messages: readonly ChatMessageView_Serialize[],
  sessionTurnMeta: Readonly<Record<number, TurnMetadata>>,
  previousItems?: readonly TranscriptRenderItem[],
): {
  visibleMessages: ChatMessageView_Serialize[];
  transcriptItems: TranscriptRenderItem[];
} {
  const prevByKey =
    previousItems && previousItems.length > 0
      ? new Map(previousItems.map((item) => [item.key, item]))
      : null;

  const pairedCallIds = new Set<string>();
  const toolResultsByCallId = new Map<
    string,
    Extract<MessagePartView_Serialize, { type: "toolResult" }>
  >();

  for (const msg of messages) {
    for (const part of msg.parts) {
      if (part.type === "toolCall") {
        pairedCallIds.add(part.id);
      } else if (part.type === "toolResult") {
        toolResultsByCallId.set(part.toolCallId, part);
      }
    }
  }

  const visibleMessages = messages.filter((msg) => {
    if (msg.role !== "tool") return true;
    return msg.parts.some(
      (part) => part.type !== "toolResult" || !pairedCallIds.has(part.toolCallId),
    );
  });

  const out: TranscriptRenderItem[] = [];
  let pendingAssistantRun: ChatMessageView_Serialize[] = [];
  let prevUserTimestampMs: number | null = null;

  const flushAssistantRun = () => {
    if (pendingAssistantRun.length === 0) return;
    const first = pendingAssistantRun[0];
    const last = pendingAssistantRun[pendingAssistantRun.length - 1];
    if (!first || !last) {
      pendingAssistantRun = [];
      return;
    }

    const textChunks: string[] = [];
    const images: { sha256: string; mime: string; url: string }[] = [];
    let mergedMeta: TurnMetadata | undefined;
    const reasoningParts: string[] = [];

    for (const msg of pendingAssistantRun) {
      if (msg.role === "assistant") {
        for (const part of msg.parts) {
          if (part.type === "text" && part.text.trim().length > 0) {
            textChunks.push(part.text);
          } else if (part.type === "artifactImage") {
            images.push(part);
          }
        }
      }
      const meta = sessionTurnMeta[msg.seq];
      if (meta) {
        mergedMeta = meta;
        if (meta.reasoning.trim().length > 0) {
          reasoningParts.push(meta.reasoning.trim());
        }
      }
    }

    if (mergedMeta && reasoningParts.length > 1) {
      mergedMeta = { ...mergedMeta, reasoning: reasoningParts.join("\n\n") };
    }

    const startMs =
      prevUserTimestampMs !== null && last.createdAtMs >= prevUserTimestampMs
        ? prevUserTimestampMs
        : first.createdAtMs;
    const wallSpanMs = last.createdAtMs > startMs ? last.createdAtMs - startMs : 0;
    const metaLatencyMs = mergedMeta?.latencyMs ?? 0;
    const workDurationMs = Math.max(wallSpanMs, metaLatencyMs) || null;
    const key = `turn-${first.seq}-${last.seq}`;
    const mergedText = textChunks.join("\n\n");
    const mergedToolActivities = extractToolActivitiesFromMessages(
      pendingAssistantRun,
      toolResultsByCallId,
    );

    const prev = prevByKey?.get(key);
    if (
      prev &&
      prev.kind === "assistant-turn" &&
      prev.firstSeq === first.seq &&
      messagesEqual(prev.primaryMessage, last) &&
      prev.mergedText === mergedText &&
      prev.workDurationMs === workDurationMs &&
      turnMetaEqual(prev.turnMeta, mergedMeta) &&
      imagesEqual(prev.mergedImages, images) &&
      toolActivitiesEqual(prev.mergedToolActivities, mergedToolActivities)
    ) {
      out.push(prev);
      pendingAssistantRun = [];
      return;
    }

    out.push({
      kind: "assistant-turn",
      key,
      firstSeq: first.seq,
      primaryMessage: last,
      mergedText,
      mergedImages: images,
      mergedToolActivities,
      turnMeta: mergedMeta,
      workDurationMs,
    });
    pendingAssistantRun = [];
  };

  for (const msg of visibleMessages) {
    if (msg.role === "user") {
      flushAssistantRun();
      prevUserTimestampMs = msg.createdAtMs;
      const key = `user-${msg.seq}`;
      const prev = prevByKey?.get(key);
      if (prev && prev.kind === "user" && messagesEqual(prev.message, msg)) {
        out.push(prev);
      } else {
        out.push({
          kind: "user",
          key,
          firstSeq: msg.seq,
          message: msg,
        });
      }
    } else {
      pendingAssistantRun.push(msg);
    }
  }
  flushAssistantRun();

  return { visibleMessages, transcriptItems: out };
}

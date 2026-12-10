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
          denialKind: null,
          denialReason: null,
        });
      }
    }
  }
  return items;
}

export function buildMergedTranscriptItems(
  messages: readonly ChatMessageView_Serialize[],
  sessionTurnMeta: Readonly<Record<number, TurnMetadata>>,
): {
  visibleMessages: ChatMessageView_Serialize[];
  transcriptItems: TranscriptRenderItem[];
} {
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
      for (const part of msg.parts) {
        if (part.type === "text" && part.text.trim().length > 0) {
          textChunks.push(part.text);
        } else if (part.type === "artifactImage") {
          images.push(part);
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

    out.push({
      kind: "assistant-turn",
      key: `turn-${first.seq}-${last.seq}`,
      firstSeq: first.seq,
      primaryMessage: last,
      mergedText: textChunks.join("\n\n"),
      mergedImages: images,
      mergedToolActivities: extractToolActivitiesFromMessages(
        pendingAssistantRun,
        toolResultsByCallId,
      ),
      turnMeta: mergedMeta,
      workDurationMs,
    });
    pendingAssistantRun = [];
  };

  for (const msg of visibleMessages) {
    if (msg.role === "user") {
      flushAssistantRun();
      prevUserTimestampMs = msg.createdAtMs;
      out.push({
        kind: "user",
        key: `user-${msg.seq}`,
        firstSeq: msg.seq,
        message: msg,
      });
    } else {
      pendingAssistantRun.push(msg);
    }
  }
  flushAssistantRun();

  return { visibleMessages, transcriptItems: out };
}

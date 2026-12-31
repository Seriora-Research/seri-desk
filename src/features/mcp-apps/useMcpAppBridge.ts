import { useCallback } from "react";
import type { McpAppViewSummary_Serialize } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
import type { McpAppDisplayMode, McpAppToolCallResultPayload } from "./McpAppHostFrame";

function formatModelContextPayload(params: {
  content?: unknown[];
  structuredContent?: unknown;
}): string {
  const sections: string[] = [];
  if (Array.isArray(params.content)) {
    const textBlocks = params.content
      .map((item) => {
        if (typeof item === "string") return item.trim();
        if (
          item &&
          typeof item === "object" &&
          typeof (item as { text?: unknown }).text === "string"
        ) {
          return (item as { text: string }).text.trim();
        }
        return "";
      })
      .filter(Boolean);
    if (textBlocks.length > 0) {
      sections.push(textBlocks.join("\n"));
    }
  }
  if (params.structuredContent !== undefined && params.structuredContent !== null) {
    try {
      sections.push(JSON.stringify(params.structuredContent));
    } catch {
      // Ignore unserializable structured payloads.
    }
  }
  return sections.join("\n").trim();
}

export function useMcpAppBridge(view: McpAppViewSummary_Serialize) {
  const callMcpAppTool = useAppSelector((s) => s.callMcpAppTool);
  const updateMcpAppModelContext = useAppSelector((s) => s.updateMcpAppModelContext);
  const sanitizeMcpAppMessage = useAppSelector((s) => s.sanitizeMcpAppMessage);
  const sendMessage = useAppSelector((s) => s.sendMessage);
  const openMcpAppSplit = useAppSelector((s) => s.openMcpAppSplit);
  const closeMcpAppSplit = useAppSelector((s) => s.closeMcpAppSplit);

  const onToolCall = useCallback(
    async (
      toolName: string,
      args: Record<string, unknown>,
    ): Promise<McpAppToolCallResultPayload> => {
      const response = await callMcpAppTool(view.id, toolName, JSON.stringify(args ?? {}));
      const content = Array.isArray(response.content)
        ? response.content
        : response.content !== undefined && response.content !== null
          ? [response.content]
          : [];
      return {
        content,
        ...(response.structuredContent !== undefined && response.structuredContent !== null
          ? { structuredContent: response.structuredContent }
          : {}),
        ...(response._meta && typeof response._meta === "object"
          ? { _meta: response._meta as Record<string, unknown> }
          : {}),
        isError: response.isError,
      };
    },
    [callMcpAppTool, view.id],
  );

  const onUpdateModelContext = useCallback(
    async (params: { content?: unknown[]; structuredContent?: unknown }) => {
      const serialized = formatModelContextPayload(params);
      await updateMcpAppModelContext(view.id, serialized);
    },
    [updateMcpAppModelContext, view.id],
  );

  const onSendMessage = useCallback(
    async (text: string) => {
      const sanitized = await sanitizeMcpAppMessage(view.id, text);
      if (sanitized.trim().length > 0) {
        await sendMessage(sanitized);
      }
    },
    [sanitizeMcpAppMessage, sendMessage, view.id],
  );

  const onRequestDisplayMode = useCallback(
    (mode: McpAppDisplayMode) => {
      if (mode === "inline") {
        closeMcpAppSplit();
      } else {
        openMcpAppSplit(view);
      }
    },
    [closeMcpAppSplit, openMcpAppSplit, view],
  );

  return {
    onToolCall,
    onUpdateModelContext,
    onSendMessage,
    onRequestDisplayMode,
  };
}

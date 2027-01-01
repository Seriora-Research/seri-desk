import { AppWindow, ChevronDown, ChevronRight, Maximize2, Minimize2, RotateCw } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { McpAppViewSummary_Serialize } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon } from "../connectors/ConnectorIcon";

export type McpAppDisplayMode = "inline" | "panel" | "fullscreen";

export interface McpAppToolCallResultPayload {
  content: unknown[];
  structuredContent?: unknown;
  _meta?: Record<string, unknown>;
  isError?: boolean;
}

export interface McpAppHostFrameProps {
  view: McpAppViewSummary_Serialize;
  displayMode?: McpAppDisplayMode;
  onToolCall?: (
    toolName: string,
    args: Record<string, unknown>,
  ) => Promise<McpAppToolCallResultPayload>;
  onUpdateModelContext?: (params: {
    content?: unknown[];
    structuredContent?: unknown;
  }) => Promise<void>;
  onSendMessage?: (text: string) => Promise<void>;
  onRequestDisplayMode?: (mode: McpAppDisplayMode) => void;
}

const MIN_INLINE_HEIGHT = 160;
const DEFAULT_INLINE_HEIGHT = 340;
const MAX_INLINE_HEIGHT = 680;
const MCP_APP_PROTOCOL_VERSION = "2026-01-26";

function detectThemeMode(): "dark" | "light" {
  if (typeof document === "undefined") return "light";
  const root = document.documentElement;
  const attr = root.getAttribute("data-theme")?.toLowerCase();
  if (attr === "dark" || root.classList.contains("dark")) {
    return "dark";
  }
  return "light";
}

function readHostThemeVariables(): Record<string, string> {
  const isDark = detectThemeMode() === "dark";
  if (typeof window === "undefined" || typeof document === "undefined") {
    return {};
  }
  const style = window.getComputedStyle(document.documentElement);
  const pick = (name: string, fallback: string) => {
    const val = style.getPropertyValue(name).trim();
    return val || fallback;
  };
  return {
    "--color-background-primary": pick("--ds-bg-elevated", isDark ? "#151512" : "#faf8f3"),
    "--color-background-secondary": pick("--ds-bg-surface", isDark ? "#0e0e0c" : "#ebe7de"),
    "--color-background-tertiary": pick("--ds-bg-recessed", isDark ? "#1d1d19" : "#e4dfd4"),
    "--color-text-primary": pick("--ds-text-primary", isDark ? "#f4f1ea" : "#181715"),
    "--color-text-secondary": pick("--ds-text-secondary", isDark ? "#a39e94" : "#524f48"),
    "--color-text-tertiary": pick("--ds-text-muted", isDark ? "#6a665d" : "#827d72"),
    "--color-border-primary": pick(
      "--ds-border-strong",
      isDark ? "rgba(244,241,234,0.12)" : "rgba(24,23,21,0.12)",
    ),
    "--color-accent": pick("--ds-accent", isDark ? "#e46030" : "#c84318"),
    "--font-sans": pick("--font-sans", "Inter, system-ui, sans-serif"),
    "--font-mono": pick("--font-mono", "ui-monospace, SFMono-Regular, monospace"),
    "--border-radius-md": "10px",
  };
}

function buildHostContext(displayMode: McpAppDisplayMode, heightPx: number) {
  return {
    theme: detectThemeMode(),
    displayMode: displayMode === "panel" ? "fullscreen" : displayMode,
    availableDisplayModes: ["inline", "fullscreen"],
    locale: typeof navigator !== "undefined" ? navigator.language || "en-US" : "en-US",
    platform: "desktop",
    styles: {
      variables: readHostThemeVariables(),
    },
    containerDimensions:
      displayMode === "inline"
        ? { maxHeight: MAX_INLINE_HEIGHT, height: heightPx }
        : { height: heightPx },
  };
}

function safeParseJson<T>(raw: string, fallback: T): T {
  try {
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

interface JsonRpcRequest {
  jsonrpc?: string;
  id?: string | number | null;
  method?: string;
  params?: Record<string, unknown>;
}

export const McpAppHostFrame = memo(function McpAppHostFrame({
  view,
  displayMode = "inline",
  onToolCall,
  onUpdateModelContext,
  onSendMessage,
  onRequestDisplayMode,
}: McpAppHostFrameProps) {
  const openMcpAppLink = useAppSelector((s) => s.openMcpAppLink);
  const iframeRef = useRef<HTMLIFrameElement>(null);
  const [collapsed, setCollapsed] = useState(false);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [heightPx, setHeightPx] = useState(DEFAULT_INLINE_HEIGHT);
  const [statusNote, setStatusNote] = useState<string | null>(null);
  const initializedRef = useRef(false);

  const parsedInput = useMemo(
    () => safeParseJson<Record<string, unknown>>(view.inputJson, {}),
    [view.inputJson],
  );
  const parsedResult = useMemo(
    () =>
      safeParseJson<Record<string, unknown>>(view.resultJson, {
        content: [],
        isError: view.isError,
      }),
    [view.isError, view.resultJson],
  );

  const postToApp = useCallback((payload: Record<string, unknown>) => {
    const win = iframeRef.current?.contentWindow;
    if (!win) return;
    win.postMessage({ jsonrpc: "2.0", ...payload }, "*");
  }, []);

  const pushInitialToolData = useCallback(() => {
    postToApp({
      method: "ui/notifications/tool-input",
      params: { arguments: parsedInput },
    });
    postToApp({
      method: "ui/notifications/tool-result",
      params: parsedResult,
    });
  }, [parsedInput, parsedResult, postToApp]);

  const frameSrc = reloadNonce === 0 ? view.frameUrl : `${view.frameUrl}?r=${reloadNonce}`;

  useEffect(() => {
    if (frameSrc) {
      initializedRef.current = false;
    }
  }, [frameSrc]);

  useEffect(() => {
    if (initializedRef.current) {
      pushInitialToolData();
    }
  }, [pushInitialToolData]);

  useEffect(() => {
    if (typeof window === "undefined") return;

    const handleMessage = (event: MessageEvent) => {
      const targetWin = iframeRef.current?.contentWindow;
      if (!targetWin || event.source !== targetWin) {
        return;
      }
      const data = event.data as JsonRpcRequest | null;
      if (!data || typeof data !== "object" || data.jsonrpc !== "2.0" || !data.method) {
        return;
      }

      const id = data.id;
      const params =
        data.params && typeof data.params === "object"
          ? (data.params as Record<string, unknown>)
          : {};

      const replyOk = (result: unknown) => {
        if (id === undefined || id === null) return;
        postToApp({ id, result });
      };
      const replyErr = (code: number, message: string) => {
        if (id === undefined || id === null) return;
        postToApp({ id, error: { code, message } });
      };

      switch (data.method) {
        case "ui/initialize": {
          replyOk({
            protocolVersion: MCP_APP_PROTOCOL_VERSION,
            hostInfo: { name: "Seri Desktop", version: "0.10.1" },
            hostCapabilities: {
              openLinks: {},
              ...(onToolCall ? { serverTools: {} } : {}),
              ...(onUpdateModelContext ? { updateModelContext: { text: {} } } : {}),
              ...(onSendMessage ? { message: { text: {} } } : {}),
            },
            hostContext: buildHostContext(displayMode, heightPx),
          });
          break;
        }
        case "ui/notifications/initialized": {
          initializedRef.current = true;
          pushInitialToolData();
          break;
        }
        case "ui/notifications/size-changed": {
          const rawHeight =
            typeof params.height === "number"
              ? params.height
              : typeof (params.size as Record<string, unknown> | undefined)?.height === "number"
                ? ((params.size as Record<string, unknown>).height as number)
                : null;
          if (rawHeight !== null && Number.isFinite(rawHeight) && displayMode === "inline") {
            const clamped = Math.max(
              MIN_INLINE_HEIGHT,
              Math.min(MAX_INLINE_HEIGHT, Math.ceil(rawHeight)),
            );
            setHeightPx(clamped);
          }
          break;
        }
        case "ui/open-link": {
          const url = typeof params.url === "string" ? params.url : "";
          if (!url) {
            replyErr(-32602, "Missing url parameter");
            break;
          }
          void openMcpAppLink(url)
            .then(() => replyOk({}))
            .catch((err: unknown) => {
              const msg = err instanceof Error ? err.message : String(err);
              setStatusNote(msg);
              replyErr(-32000, msg);
            });
          break;
        }
        case "ui/request-display-mode": {
          const requested =
            params.mode === "fullscreen" || params.mode === "panel"
              ? (params.mode as McpAppDisplayMode)
              : "inline";
          if (onRequestDisplayMode) {
            onRequestDisplayMode(requested);
            replyOk({ mode: requested });
          } else {
            replyOk({ mode: displayMode });
          }
          break;
        }
        case "tools/call": {
          if (!onToolCall) {
            replyErr(-32601, "Interactive tool calls are not enabled for this host view.");
            break;
          }
          const name = typeof params.name === "string" ? params.name.trim() : "";
          const args =
            params.arguments &&
            typeof params.arguments === "object" &&
            !Array.isArray(params.arguments)
              ? (params.arguments as Record<string, unknown>)
              : {};
          if (!name) {
            replyErr(-32602, "tools/call requires a non-empty tool name");
            break;
          }
          void onToolCall(name, args)
            .then((res) => replyOk(res))
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              setStatusNote(msg);
              replyErr(-32000, msg);
            });
          break;
        }
        case "ui/update-model-context": {
          if (!onUpdateModelContext) {
            replyErr(-32601, "Model context updates are not enabled for this host view.");
            break;
          }
          const content = Array.isArray(params.content) ? params.content : undefined;
          const structuredContent = params.structuredContent;
          void onUpdateModelContext({ content, structuredContent })
            .then(() => replyOk({}))
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              setStatusNote(msg);
              replyErr(-32000, msg);
            });
          break;
        }
        case "ui/message": {
          if (!onSendMessage) {
            replyErr(-32601, "Follow-up messages are not enabled for this host view.");
            break;
          }
          let text = "";
          if (typeof params.content === "string") {
            text = params.content;
          } else if (Array.isArray(params.content)) {
            text = params.content
              .map((part) =>
                part &&
                typeof part === "object" &&
                typeof (part as { text?: unknown }).text === "string"
                  ? (part as { text: string }).text
                  : "",
              )
              .filter(Boolean)
              .join("\n");
          } else if (
            params.content &&
            typeof params.content === "object" &&
            typeof (params.content as { text?: unknown }).text === "string"
          ) {
            text = (params.content as { text: string }).text;
          }
          if (!text.trim()) {
            replyErr(-32602, "ui/message requires non-empty text content");
            break;
          }
          void onSendMessage(text.trim())
            .then(() => replyOk({}))
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              setStatusNote(msg);
              replyErr(-32000, msg);
            });
          break;
        }
        default: {
          if (id !== undefined && id !== null) {
            replyErr(-32601, `Unsupported MCP App method '${data.method}'`);
          }
        }
      }
    };

    window.addEventListener("message", handleMessage);
    return () => window.removeEventListener("message", handleMessage);
  }, [
    displayMode,
    heightPx,
    onRequestDisplayMode,
    onSendMessage,
    onToolCall,
    onUpdateModelContext,
    openMcpAppLink,
    postToApp,
    pushInitialToolData,
  ]);

  // Propagate live Seri theme switches into the sandboxed MCP App.
  useEffect(() => {
    if (typeof MutationObserver === "undefined" || typeof document === "undefined") {
      return;
    }
    const observer = new MutationObserver(() => {
      if (!initializedRef.current) return;
      postToApp({
        method: "ui/notifications/host-context-changed",
        params: buildHostContext(displayMode, heightPx),
      });
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["class", "data-theme"],
    });
    return () => observer.disconnect();
  }, [displayMode, heightPx, postToApp]);

  const isExpandedPane = displayMode !== "inline";

  return (
    <div
      data-testid={`mcp-app-card-${view.toolCallId}`}
      data-mcp-app-id={view.id}
      className={`w-full overflow-hidden rounded-[12px] bg-[var(--ds-bg-recessed)] ${
        view.prefersBorder || isExpandedPane ? "ds-border" : ""
      } ${isExpandedPane ? "flex h-full flex-col rounded-none border-0" : ""}`}
    >
      <div
        data-testid="mcp-app-header"
        className="flex items-center justify-between gap-2 border-b border-[var(--ds-border-color)] px-3 py-1.5"
      >
        <div className="flex min-w-0 items-center gap-2">
          {!isExpandedPane && (
            <button
              type="button"
              data-testid="mcp-app-collapse-btn"
              aria-label={collapsed ? "Expand MCP App" : "Collapse MCP App"}
              onClick={() => setCollapsed((c) => !c)}
              className="ds-focus-ring rounded-[5px] p-0.5 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              {collapsed ? (
                <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.7} />
              ) : (
                <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.7} />
              )}
            </button>
          )}
          {view.connectorId ? (
            <ConnectorIcon
              iconKey={view.connectorId}
              variant="brand"
              className="h-3.5 w-3.5 shrink-0"
            />
          ) : (
            <AppWindow
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
            />
          )}
          <span
            className="truncate text-[12px] font-medium text-[var(--ds-text-primary)]"
            title={view.resourceUri}
          >
            {view.title}
          </span>
          <span className="shrink-0 rounded-full bg-[var(--ds-bg-hover)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--ds-text-muted)]">
            MCP App
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          <button
            type="button"
            data-testid="mcp-app-reload-btn"
            aria-label="Reload MCP App"
            title="Reload MCP App"
            onClick={() => {
              setStatusNote(null);
              setReloadNonce((n) => n + 1);
            }}
            className="ds-focus-ring rounded-[6px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <RotateCw className="h-3 w-3" strokeWidth={1.7} />
          </button>
          {onRequestDisplayMode && (
            <button
              type="button"
              data-testid="mcp-app-expand-btn"
              aria-label={isExpandedPane ? "Return inline" : "Open in Split Pane"}
              title={isExpandedPane ? "Return inline" : "Open in Split Pane"}
              onClick={() => onRequestDisplayMode(isExpandedPane ? "inline" : "panel")}
              className="ds-focus-ring rounded-[6px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              {isExpandedPane ? (
                <Minimize2 className="h-3 w-3" strokeWidth={1.7} />
              ) : (
                <Maximize2 className="h-3 w-3" strokeWidth={1.7} />
              )}
            </button>
          )}
        </div>
      </div>

      {statusNote && (
        <div
          data-testid="mcp-app-status-note"
          className="border-b border-[var(--ds-border-color)] bg-[var(--ds-warning-bg)] px-3 py-1 text-[11px] text-[var(--ds-warning-text)]"
        >
          {statusNote}
        </div>
      )}

      {!collapsed && (
        <iframe
          key={`${view.id}-${reloadNonce}`}
          ref={iframeRef}
          data-testid="mcp-app-iframe"
          title={view.title}
          src={frameSrc}
          sandbox="allow-scripts allow-forms"
          referrerPolicy="no-referrer"
          style={isExpandedPane ? undefined : { height: `${heightPx}px` }}
          className={`w-full border-0 bg-transparent ${isExpandedPane ? "min-h-0 flex-1" : "block"}`}
        />
      )}
    </div>
  );
});

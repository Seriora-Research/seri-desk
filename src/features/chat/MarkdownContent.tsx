import {
  ArrowUpRight,
  Check,
  Copy,
  Download,
  FileCode2,
  Globe,
  Image as ImageIcon,
  Maximize2,
} from "lucide-react";
import {
  isValidElement,
  memo,
  type ReactNode,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import ReactMarkdown, { type Components, defaultUrlTransform } from "react-markdown";
import remarkGfm from "remark-gfm";
import type { WorkspaceFilePreview } from "../../bindings/tauri";
import { ArtifactPreviewModal, isSeriArtifactUrl } from "../../components/ArtifactPreviewModal";
import {
  fileAccentDotClass,
  formatFileSize,
  formatLineRangeSuffix,
  isImageFilePath,
  type ParsedFileLink,
  parseFileUriLink,
  parseInlineFileReference,
} from "../../lib/fileLinks";
import { AppStoreContext } from "../../stores/appStore";
import { healIncompleteMarkdownBlock } from "./streamingMarkdown";

const REMARK_PLUGINS = [remarkGfm];

const KEYWORD_SET = new Set([
  "async",
  "await",
  "break",
  "case",
  "catch",
  "class",
  "const",
  "continue",
  "def",
  "default",
  "elif",
  "else",
  "enum",
  "export",
  "extends",
  "false",
  "fn",
  "for",
  "from",
  "function",
  "if",
  "impl",
  "import",
  "in",
  "interface",
  "let",
  "loop",
  "match",
  "mod",
  "mut",
  "new",
  "null",
  "pub",
  "return",
  "self",
  "static",
  "struct",
  "switch",
  "throw",
  "trait",
  "true",
  "try",
  "type",
  "undefined",
  "use",
  "var",
  "where",
  "while",
]);

const HIGHLIGHTABLE_LANGS = new Set([
  "ts",
  "tsx",
  "typescript",
  "js",
  "jsx",
  "javascript",
  "rs",
  "rust",
  "py",
  "python",
  "json",
  "sh",
  "bash",
  "zsh",
  "sql",
  "go",
  "java",
  "c",
  "cpp",
  "css",
  "toml",
  "yaml",
  "yml",
  "powershell",
  "ps1",
  "html",
  "md",
]);

export interface CodeToken {
  kind: "plain" | "comment" | "string" | "keyword" | "number";
  text: string;
  offset: number;
}

const TOKEN_COLORS: Record<CodeToken["kind"], string> = {
  plain: "text-[var(--ds-text-primary)]",
  comment: "text-[var(--ds-text-muted)] italic",
  string: "text-[var(--ds-success-text)]",
  keyword: "text-[var(--ds-status-blue)]",
  number: "text-[var(--ds-warning-text)]",
};

const EMPTY_TOKENS: readonly CodeToken[] = [];
const TOKENIZE_CACHE_MAX = 2_000;
const TOKENIZE_CACHE_MAX_LINE_LENGTH = 4_096;
const tokenizeLineCache = new Map<string, readonly CodeToken[]>();

export function __clearTokenizeLineCacheForTests(): void {
  tokenizeLineCache.clear();
}

export function __getTokenizeLineCacheSizeForTests(): number {
  return tokenizeLineCache.size;
}

function pushToken(
  tokens: CodeToken[],
  kind: CodeToken["kind"],
  text: string,
  offset: number,
): void {
  if (kind === "plain" && tokens.length > 0) {
    const prev = tokens[tokens.length - 1];
    if (prev && prev.kind === "plain") {
      prev.text += text;
      return;
    }
  }
  tokens.push({ kind, text, offset });
}

export function tokenizeLine(line: string, lang: string): readonly CodeToken[] {
  if (line.length === 0) {
    return EMPTY_TOKENS;
  }

  const normalizedLang = lang.toLowerCase();
  const canCache = line.length <= TOKENIZE_CACHE_MAX_LINE_LENGTH;
  const cacheKey = canCache ? `${normalizedLang}\0${line}` : "";

  if (canCache) {
    const cached = tokenizeLineCache.get(cacheKey);
    if (cached !== undefined) {
      tokenizeLineCache.delete(cacheKey);
      tokenizeLineCache.set(cacheKey, cached);
      return cached;
    }
  }

  let tokens: CodeToken[];
  if (!HIGHLIGHTABLE_LANGS.has(normalizedLang)) {
    tokens = [{ kind: "plain", text: line, offset: 0 }];
  } else {
    tokens = [];
    const pattern =
      /(\/\/.*$|#.*$|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\b\d+(?:\.\d+)?\b|\b[A-Za-z_][A-Za-z0-9_]*\b)/g;

    let lastIndex = 0;
    let match: RegExpExecArray | null = pattern.exec(line);
    while (match !== null) {
      if (match.index > lastIndex) {
        pushToken(tokens, "plain", line.slice(lastIndex, match.index), lastIndex);
      }
      const raw = match[0];
      if (
        raw.startsWith("//") ||
        (raw.startsWith("#") &&
          (normalizedLang === "py" ||
            normalizedLang === "python" ||
            normalizedLang === "sh" ||
            normalizedLang === "bash" ||
            normalizedLang === "zsh" ||
            normalizedLang === "toml" ||
            normalizedLang === "yaml" ||
            normalizedLang === "yml" ||
            normalizedLang === "powershell" ||
            normalizedLang === "ps1"))
      ) {
        pushToken(tokens, "comment", raw, match.index);
      } else if (raw.startsWith('"') || raw.startsWith("'") || raw.startsWith("`")) {
        pushToken(tokens, "string", raw, match.index);
      } else if (/^\d/.test(raw)) {
        pushToken(tokens, "number", raw, match.index);
      } else if (KEYWORD_SET.has(raw)) {
        pushToken(tokens, "keyword", raw, match.index);
      } else {
        pushToken(tokens, "plain", raw, match.index);
      }
      lastIndex = match.index + raw.length;
      match = pattern.exec(line);
    }
    if (lastIndex < line.length) {
      pushToken(tokens, "plain", line.slice(lastIndex), lastIndex);
    }
  }

  if (canCache) {
    if (tokenizeLineCache.size >= TOKENIZE_CACHE_MAX) {
      const oldestKey = tokenizeLineCache.keys().next().value;
      if (oldestKey !== undefined) {
        tokenizeLineCache.delete(oldestKey);
      }
    }
    tokenizeLineCache.set(cacheKey, tokens);
  }

  return tokens;
}

const HighlightedCodeLine = memo(function HighlightedCodeLine({
  text,
  language,
}: {
  text: string;
  language: string;
}) {
  const tokens = useMemo(() => tokenizeLine(text, language), [text, language]);
  return (
    <span className="block">
      {tokens.length === 0
        ? "\u00A0"
        : tokens.map((token) =>
            token.kind === "plain" ? (
              token.text
            ) : (
              <span key={token.offset} className={TOKEN_COLORS[token.kind]}>
                {token.text}
              </span>
            ),
          )}
    </span>
  );
});

const CODE_CHUNK_LINES = 32;

const CodeLineChunk = memo(function CodeLineChunk({
  chunkText,
  language,
}: {
  chunkText: string;
  language: string;
}) {
  const lines = useMemo(() => chunkText.split("\n"), [chunkText]);
  return (
    <>
      {lines.map((text, idx) => (
        // Line index keys stay stable within each fixed-size chunk during streaming.
        // biome-ignore lint/suspicious/noArrayIndexKey: monotonic line positions in code chunk
        <HighlightedCodeLine key={idx} text={text} language={language} />
      ))}
    </>
  );
});

interface CodeChunksCache {
  code: string;
  frozenChunks: string[];
  tailStartOffset: number;
  chunks: string[];
}

function splitCodeIntoChunksIncremental(
  code: string,
  prev: CodeChunksCache | null,
): CodeChunksCache {
  if (prev && prev.code === code) {
    return prev;
  }

  const canExtend =
    prev !== null &&
    prev.code.length > 0 &&
    code.length > prev.code.length &&
    code.startsWith(prev.code);

  let frozenChunks = canExtend ? prev.frozenChunks : [];
  let clonedFrozen = false;
  let chunkStart = canExtend ? prev.tailStartOffset : 0;
  let pos = chunkStart;
  let linesInChunk = 0;

  while (pos <= code.length) {
    const nl = code.indexOf("\n", pos);
    if (nl < 0) {
      break;
    }
    linesInChunk += 1;
    if (linesInChunk === CODE_CHUNK_LINES) {
      if (!clonedFrozen && canExtend) {
        frozenChunks = frozenChunks.slice();
        clonedFrozen = true;
      }
      frozenChunks.push(code.slice(chunkStart, nl));
      chunkStart = nl + 1;
      linesInChunk = 0;
    }
    pos = nl + 1;
  }

  const tail = code.slice(chunkStart);
  const chunks = frozenChunks.length > 0 ? [...frozenChunks, tail] : [tail];
  return {
    code,
    frozenChunks,
    tailStartOffset: chunkStart,
    chunks,
  };
}

const CompletedCodeLines = memo(function CompletedCodeLines({
  code,
  language,
}: {
  code: string;
  language: string;
}) {
  const cacheRef = useRef<CodeChunksCache | null>(null);
  const chunks = useMemo(() => {
    const next = splitCodeIntoChunksIncremental(code, cacheRef.current);
    cacheRef.current = next;
    return next.chunks;
  }, [code]);

  return (
    <>
      {chunks.map((chunkText, chunkIdx) => (
        // Chunk index keys stay stable as 32-line chunks append monotonically during streaming.
        // biome-ignore lint/suspicious/noArrayIndexKey: monotonic chunk positions in code blocks
        <CodeLineChunk key={chunkIdx} chunkText={chunkText} language={language} />
      ))}
    </>
  );
});

const CodeBlock = memo(function CodeBlock({
  language,
  code,
  streaming = false,
}: {
  language: string;
  code: string;
  streaming?: boolean;
}) {
  const [copied, setCopied] = useState(false);
  const copyTimerRef = useRef<number | null>(null);
  const prevStreamSplitRef = useRef<{
    code: string;
    lastNewline: number;
    completedCode: string | null;
  }>({ code: "", lastNewline: -1, completedCode: null });

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null && typeof window !== "undefined") {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const handleCopy = async () => {
    try {
      await navigator.clipboard?.writeText(code);
      setCopied(true);
      if (copyTimerRef.current !== null && typeof window !== "undefined") {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        copyTimerRef.current = null;
        setCopied(false);
      }, 1500);
    } catch {
      setCopied(false);
    }
  };

  let completedCode: string | null = null;
  let trailingLine: string | null = null;

  if (streaming) {
    const lastNewline = code.lastIndexOf("\n");
    if (lastNewline >= 0) {
      const prev = prevStreamSplitRef.current;
      if (
        prev.lastNewline === lastNewline &&
        prev.completedCode !== null &&
        code.length >= prev.code.length &&
        code.startsWith(prev.code)
      ) {
        completedCode = prev.completedCode;
      } else {
        completedCode = code.slice(0, lastNewline);
      }
      prevStreamSplitRef.current = { code, lastNewline, completedCode };
      const tail = code.slice(lastNewline + 1);
      trailingLine = tail.length > 0 ? tail : null;
    } else {
      prevStreamSplitRef.current = { code, lastNewline: -1, completedCode: null };
      trailingLine = code;
    }
  } else {
    completedCode = code.endsWith("\n") ? code.slice(0, -1) : code;
  }

  return (
    <div className="ds-border my-3 w-full max-w-full overflow-hidden rounded-[12px] bg-[var(--ds-bg-recessed)]">
      <div className="flex items-center justify-between border-b border-[var(--ds-border-color)] bg-[var(--ds-bg-elevated)] px-3 py-1.5">
        <span className="truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
          {language || "text"}
        </span>
        <button
          type="button"
          onClick={() => void handleCopy()}
          aria-label="Copy code"
          className="ds-focus-ring inline-flex shrink-0 items-center gap-1 rounded-[6px] px-1.5 py-0.5 text-[11px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          {copied ? (
            <>
              <Check className="h-3 w-3 text-[var(--ds-success-text)]" strokeWidth={1.75} />
              <span>Copied</span>
            </>
          ) : (
            <>
              <Copy className="h-3 w-3" strokeWidth={1.5} />
              <span>Copy</span>
            </>
          )}
        </button>
      </div>
      <pre className="m-0 max-w-full overflow-x-auto p-3 font-mono text-[12.5px] leading-relaxed">
        <code className="text-[var(--ds-text-primary)]">
          {completedCode !== null && (
            <CompletedCodeLines code={completedCode} language={language} />
          )}
          {trailingLine !== null && (
            <span data-testid="streaming-code-tail" className="block">
              {trailingLine.length > 0 ? trailingLine : "\u00A0"}
            </span>
          )}
        </code>
      </pre>
    </div>
  );
});

function extractText(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") {
    return String(node);
  }
  if (Array.isArray(node)) {
    return node.map(extractText).join("");
  }
  if (isValidElement<{ children?: ReactNode }>(node)) {
    return extractText(node.props.children);
  }
  return "";
}

interface ParsedExternalUrl {
  href: string;
  hostname: string;
  displayPath: string;
}

function parseExternalHttpUrl(rawHref: string | undefined): ParsedExternalUrl | null {
  if (!rawHref) return null;
  const trimmed = rawHref.trim();
  if (!/^https?:\/\//i.test(trimmed)) return null;
  try {
    const url = new URL(trimmed);
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    const hostname = url.hostname.replace(/^www\./i, "");
    const cleanPath = url.pathname && url.pathname !== "/" ? url.pathname.replace(/\/+$/, "") : "";
    const displayPath = cleanPath ? `${hostname}${cleanPath}` : hostname;
    return { href: url.href, hostname, displayPath };
  } catch {
    return null;
  }
}

interface HastLikeNode {
  type?: string;
  tagName?: string;
  value?: string;
  properties?: Record<string, unknown>;
  children?: HastLikeNode[];
}

function extractStandaloneExternalHref(node: unknown): ParsedExternalUrl | null {
  const hast = node as HastLikeNode | undefined;
  if (!hast || !Array.isArray(hast.children)) return null;
  const meaningful = hast.children.filter(
    (child) => !(child.type === "text" && (!child.value || child.value.trim().length === 0)),
  );
  if (meaningful.length !== 1) return null;
  const only = meaningful[0];
  if (only?.type !== "element" || only.tagName !== "a") return null;
  const rawHref = typeof only.properties?.href === "string" ? only.properties.href : undefined;
  return parseExternalHttpUrl(rawHref);
}

const ExternalLinkCard = memo(function ExternalLinkCard({
  parsed,
  label,
}: {
  parsed: ParsedExternalUrl;
  label: string;
}) {
  const trimmedLabel = label.trim();
  const isBareUrl =
    !trimmedLabel ||
    trimmedLabel === parsed.href ||
    trimmedLabel === parsed.href.replace(/\/+$/, "");
  const displayTitle = isBareUrl ? parsed.displayPath : trimmedLabel;

  return (
    <a
      href={parsed.href}
      target="_blank"
      rel="noreferrer noopener"
      data-testid="chat-external-link-card"
      title={parsed.href}
      className="ds-focus-ring group/link my-2 flex w-full max-w-[420px] items-center gap-3 rounded-[14px] border border-[var(--ds-border-subtle)] bg-[var(--ds-bg-elevated)]/85 p-2.5 pr-3 text-left no-underline transition-all duration-150 hover:border-[var(--ds-border-strong)]/60 hover:bg-[var(--ds-bg-elevated)]"
    >
      <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] border border-[var(--ds-border-subtle)] bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] transition-colors group-hover/link:text-[var(--ds-text-primary)]">
        <Globe className="h-4 w-4" strokeWidth={1.6} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-[13px] font-medium leading-snug tracking-[-0.01em] text-[var(--ds-text-primary)]">
          {displayTitle}
        </span>
        <span className="truncate text-[11.5px] leading-snug text-[var(--ds-text-muted)]">
          {parsed.hostname}
        </span>
      </span>
      <ArrowUpRight
        aria-hidden="true"
        className="h-4 w-4 shrink-0 text-[var(--ds-text-muted)] transition-transform duration-150 group-hover/link:translate-x-[1px] group-hover/link:-translate-y-[1px] group-hover/link:text-[var(--ds-text-primary)]"
        strokeWidth={1.65}
      />
    </a>
  );
});

const LOCAL_IMAGE_PREVIEW_CACHE_MAX = 64;
const localImagePreviewCache = new Map<string, WorkspaceFilePreview>();

export function __clearLocalImagePreviewCacheForTests(): void {
  localImagePreviewCache.clear();
}

function formatImageSubtitle(
  preview: WorkspaceFilePreview | null,
  fileName: string,
  label: string,
): string {
  const parts: string[] = [];
  if (preview?.imageMime) {
    const shortType = preview.imageMime.replace(/^image\//i, "").toUpperCase();
    parts.push(shortType === "JPEG" ? "JPG" : shortType);
  } else {
    const ext = fileName.includes(".") ? fileName.split(".").pop()?.toUpperCase() : null;
    if (ext) parts.push(ext);
  }
  if (preview && preview.sizeBytes > 0) {
    parts.push(formatFileSize(preview.sizeBytes));
  } else if (label.trim().toLowerCase() !== fileName.trim().toLowerCase()) {
    parts.push(fileName);
  }
  return parts.join(" · ") || "Image";
}

const InlineImageFileCard = memo(function InlineImageFileCard({
  parsed,
  label,
  onPreview,
}: {
  parsed: ParsedFileLink;
  label: string;
  onPreview: (info: {
    url: string;
    title: string;
    downloadSource: string;
    suggestedFileName: string;
  }) => void;
}) {
  const store = useContext(AppStoreContext);
  const [preview, setPreview] = useState<WorkspaceFilePreview | null>(
    () => localImagePreviewCache.get(parsed.path) ?? null,
  );
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const savedTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (savedTimerRef.current !== null && typeof window !== "undefined") {
        window.clearTimeout(savedTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    const cached = localImagePreviewCache.get(parsed.path);
    if (cached) {
      setPreview(cached);
      return;
    }
    if (!store) return;
    let cancelled = false;
    const state = store.getState();
    void state
      .readWorkspaceFilePreview(state.activeProjectId, parsed.path)
      .then((loaded) => {
        if (cancelled) return;
        if (localImagePreviewCache.size >= LOCAL_IMAGE_PREVIEW_CACHE_MAX) {
          const oldest = localImagePreviewCache.keys().next().value;
          if (oldest !== undefined) localImagePreviewCache.delete(oldest);
        }
        localImagePreviewCache.set(parsed.path, loaded);
        setPreview(loaded);
      })
      .catch(() => {
        // Keep soft fallback icon card if the file is unavailable or moved.
      });
    return () => {
      cancelled = true;
    };
  }, [parsed.path, store]);

  const handleOpenPreview = () => {
    if (preview?.imageDataUrl) {
      onPreview({
        url: preview.imageDataUrl,
        title: label || parsed.fileName,
        downloadSource: preview.path || parsed.path,
        suggestedFileName: parsed.fileName,
      });
      return;
    }
    store?.getState().openCodeFile(parsed.path);
  };

  const handleDownload = async () => {
    if (!store || saving) return;
    setSaving(true);
    try {
      const state = store.getState();
      const dest = await state.saveLocalFileAs(
        state.activeProjectId,
        preview?.path ?? parsed.path,
        parsed.fileName,
      );
      if (dest) {
        setSaved(true);
        if (savedTimerRef.current !== null && typeof window !== "undefined") {
          window.clearTimeout(savedTimerRef.current);
        }
        savedTimerRef.current = window.setTimeout(() => {
          savedTimerRef.current = null;
          setSaved(false);
        }, 2000);
      }
    } catch {
      store.getState().openCodeFile(parsed.path);
    } finally {
      setSaving(false);
    }
  };

  const subtitle = formatImageSubtitle(preview, parsed.fileName, label);

  return (
    <span
      data-testid="chat-image-file-card"
      data-file-path={parsed.path}
      className="my-1.5 inline-flex w-full max-w-[420px] items-center gap-3 rounded-[14px] border border-[var(--ds-border-subtle)] bg-[var(--ds-bg-elevated)]/85 p-2 pr-2.5 align-middle transition-all duration-150 hover:border-[var(--ds-border-strong)]/60 hover:bg-[var(--ds-bg-elevated)]"
    >
      <button
        type="button"
        data-testid="chat-image-file-preview-btn"
        title={parsed.path}
        onClick={(e) => {
          e.preventDefault();
          handleOpenPreview();
        }}
        className="ds-focus-ring flex min-w-0 flex-1 cursor-pointer items-center gap-3 rounded-[10px] text-left"
      >
        <span className="relative flex h-12 w-12 shrink-0 items-center justify-center overflow-hidden rounded-[10px] border border-[var(--ds-border-subtle)] bg-[var(--ds-bg-recessed)]">
          {preview?.imageDataUrl ? (
            <img
              src={preview.imageDataUrl}
              alt={label || parsed.fileName}
              className="h-full w-full object-cover"
            />
          ) : (
            <ImageIcon className="h-5 w-5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          )}
        </span>
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate text-[13px] font-medium leading-snug tracking-[-0.01em] text-[var(--ds-text-primary)]">
            {label || parsed.fileName}
          </span>
          <span className="truncate text-[11.5px] leading-snug text-[var(--ds-text-muted)]">
            {subtitle}
          </span>
        </span>
      </button>

      <span className="flex shrink-0 items-center gap-1">
        {preview?.imageDataUrl && (
          <button
            type="button"
            aria-label="Open in split viewer"
            title="Open in side panel"
            onClick={(e) => {
              e.preventDefault();
              store?.getState().openCodeFile(parsed.path);
            }}
            className="ds-focus-ring inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-[9px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <Maximize2 className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        )}
        <button
          type="button"
          data-testid="chat-image-download-btn"
          aria-label={`Download ${parsed.fileName}`}
          title="Save a copy"
          disabled={saving}
          onClick={(e) => {
            e.preventDefault();
            void handleDownload();
          }}
          className="ds-focus-ring inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-[9px] bg-[var(--ds-bg-recessed)] px-2.5 text-[12px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-50"
        >
          {saved ? (
            <>
              <Check className="h-3.5 w-3.5 text-[var(--ds-success-text)]" strokeWidth={1.8} />
              <span>Saved</span>
            </>
          ) : (
            <>
              <Download className="h-3.5 w-3.5" strokeWidth={1.65} />
              <span>Save</span>
            </>
          )}
        </button>
      </span>
    </span>
  );
});

const InlineFileChip = memo(function InlineFileChip({
  parsed,
  label,
}: {
  parsed: ParsedFileLink;
  label: string;
}) {
  const store = useContext(AppStoreContext);
  const lineSuffix = formatLineRangeSuffix(parsed.startLine, parsed.endLine);
  const cleanLabel =
    lineSuffix && label.endsWith(lineSuffix) ? label.slice(0, -lineSuffix.length) : label;
  const tooltip = lineSuffix ? `${parsed.path}${lineSuffix}` : parsed.path;

  return (
    <button
      type="button"
      data-testid="chat-file-link"
      data-file-path={parsed.path}
      title={tooltip}
      onClick={(e) => {
        e.preventDefault();
        store?.getState().openCodeFile(parsed.path, parsed.startLine, parsed.endLine);
      }}
      className="ds-focus-ring mx-0.5 inline-flex max-w-full cursor-pointer items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] px-1.5 py-[1px] align-baseline font-mono text-[12px] leading-[1.4] text-[var(--ds-text-primary)] transition-colors duration-150 hover:bg-[var(--ds-bg-hover)]"
    >
      <FileCode2
        className={`h-3 w-3 shrink-0 ${fileAccentDotClass(parsed.language)}`}
        strokeWidth={1.7}
      />
      <span className="truncate">{cleanLabel}</span>
      {lineSuffix && (
        <span className="shrink-0 text-[10.5px] text-[var(--ds-text-muted)]">{lineSuffix}</span>
      )}
    </button>
  );
});

const MARKDOWN_COMPONENTS: Components = {
  pre({ children }) {
    if (isValidElement<{ className?: string; children?: ReactNode }>(children)) {
      const className = children.props.className ?? "";
      const match = /language-([^\s]+)/.exec(className);
      const language = match?.[1] ?? "";
      const code = extractText(children.props.children);
      return <CodeBlock language={language} code={code} />;
    }
    return <CodeBlock language="" code={extractText(children)} />;
  },
  code({ className, children, ...rest }) {
    if (!className && typeof children === "string") {
      const parsed = parseInlineFileReference(children);
      if (parsed) {
        return <InlineFileChip parsed={parsed} label={parsed.fileName} />;
      }
    }
    return (
      <code
        className={`break-words rounded-[6px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[12.5px] text-[var(--ds-text-primary)] ${className ?? ""}`}
        {...rest}
      >
        {children}
      </code>
    );
  },
  p({ node, children }) {
    const standaloneLink = extractStandaloneExternalHref(node);
    if (standaloneLink) {
      return <ExternalLinkCard parsed={standaloneLink} label={extractText(children)} />;
    }
    return <p className="my-2.5 leading-[1.68] first:mt-0 last:mb-0">{children}</p>;
  },
  h1({ children }) {
    return (
      <h1 className="mt-5 mb-2 text-lg font-semibold tracking-[-0.025em] text-[var(--ds-text-primary)] first:mt-0">
        {children}
      </h1>
    );
  },
  h2({ children }) {
    return (
      <h2 className="mt-4 mb-2 text-base font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)] first:mt-0">
        {children}
      </h2>
    );
  },
  h3({ children }) {
    return (
      <h3 className="mt-3 mb-1.5 text-[14.5px] font-semibold tracking-[-0.014em] text-[var(--ds-text-primary)] first:mt-0">
        {children}
      </h3>
    );
  },
  ul({ children }) {
    return <ul className="my-2.5 list-disc space-y-1 pl-5">{children}</ul>;
  },
  ol({ children }) {
    return <ol className="my-2.5 list-decimal space-y-1 pl-5">{children}</ol>;
  },
  li({ children }) {
    return <li className="leading-[1.68]">{children}</li>;
  },
  blockquote({ children }) {
    return (
      <blockquote className="my-3 border-l-2 border-[var(--ds-border-strong)] pl-3 text-[var(--ds-text-secondary)]">
        {children}
      </blockquote>
    );
  },
  a({ href, children }) {
    const parsedFile = parseFileUriLink(href);
    if (parsedFile) {
      const textLabel = extractText(children).trim();
      return <InlineFileChip parsed={parsedFile} label={textLabel || parsedFile.fileName} />;
    }
    return (
      <a
        href={href}
        target="_blank"
        rel="noreferrer noopener"
        data-testid="chat-inline-link"
        className="rounded-[4px] font-medium text-[var(--ds-text-primary)] underline decoration-[var(--ds-text-muted)]/55 underline-offset-[3px] transition-colors hover:decoration-[var(--ds-text-primary)] [&_code]:bg-transparent [&_code]:px-0.5 [&_code]:text-inherit"
      >
        {children}
        <ArrowUpRight
          aria-hidden="true"
          className="ml-0.5 inline h-3 w-3 align-[-1px] text-[var(--ds-text-muted)]"
          strokeWidth={1.7}
        />
      </a>
    );
  },
  hr() {
    return <hr className="my-4 border-t border-[var(--ds-border-color)]" />;
  },
  table({ children }) {
    return (
      <div className="ds-border my-3 w-full max-w-full overflow-x-auto rounded-[12px] bg-[var(--ds-bg-elevated)]">
        <table className="w-full border-collapse text-left text-xs">{children}</table>
      </div>
    );
  },
  thead({ children }) {
    return (
      <thead className="border-b border-[var(--ds-border-color)] bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)]">
        {children}
      </thead>
    );
  },
  th({ children }) {
    return <th className="px-3 py-2 font-medium">{children}</th>;
  },
  td({ children }) {
    return (
      <td className="border-t border-[var(--ds-border-color)] px-3 py-2 text-[var(--ds-text-primary)]">
        {children}
      </td>
    );
  },
};

export interface MarkdownContentProps {
  content: string;
  streaming?: boolean;
}

function transformMarkdownUrl(url: string): string {
  if (isSeriArtifactUrl(url) || /^file:\/\//i.test(url.trim())) {
    return url.trim();
  }
  return defaultUrlTransform(url);
}

const REFERENCE_LINK_DEF_RE = /^\s{0,3}\[[^\]]+\]:\s+/m;

export interface MarkdownBlockEntry {
  key: string;
  text: string;
}

export function splitMarkdownBlocks(content: string): string[] {
  if (!content || REFERENCE_LINK_DEF_RE.test(content)) {
    return [content];
  }
  const lines = content.split("\n");
  const blocks: string[] = [];
  let current: string[] = [];
  let fenceMarker: string | null = null;

  for (const line of lines) {
    const trimmed = line.trimStart();
    if (fenceMarker === null) {
      if (trimmed.startsWith("```")) {
        fenceMarker = "```";
      } else if (trimmed.startsWith("~~~")) {
        fenceMarker = "~~~";
      }
    } else if (trimmed.startsWith(fenceMarker)) {
      fenceMarker = null;
    }

    if (fenceMarker === null && line.trim() === "") {
      if (current.length > 0) {
        blocks.push(current.join("\n"));
        current = [];
      }
      continue;
    }
    current.push(line);
  }
  if (current.length > 0) {
    blocks.push(current.join("\n"));
  }
  return blocks.length > 0 ? blocks : [content];
}

interface IncrementalBlocksCache {
  content: string;
  hasRefDef: boolean;
  scannedPos: number;
  fenceMarker: "```" | "~~~" | null;
  openBlockStart: number;
  openBlockEnd: number;
  nextKeyOffset: number;
  completedEntries: MarkdownBlockEntry[];
  entries: MarkdownBlockEntry[];
}

function isBlankRange(str: string, start: number, end: number): boolean {
  for (let i = start; i < end; i += 1) {
    const ch = str.charCodeAt(i);
    if (ch === 32 || ch === 9 || ch === 13 || ch === 11 || ch === 12) {
      continue;
    }
    if (ch > 127) {
      return str.slice(i, end).trim().length === 0;
    }
    return false;
  }
  return true;
}

function detectFenceMarker(str: string, start: number, end: number): "```" | "~~~" | null {
  let i = start;
  while (i < end) {
    const ch = str.charCodeAt(i);
    if (ch === 32 || ch === 9 || ch === 13 || ch === 11 || ch === 12) {
      i += 1;
      continue;
    }
    if (ch > 127) {
      const trimmed = str.slice(i, end).trimStart();
      if (trimmed.startsWith("```")) return "```";
      if (trimmed.startsWith("~~~")) return "~~~";
      return null;
    }
    break;
  }
  if (i + 2 >= end) {
    return null;
  }
  const c0 = str.charCodeAt(i);
  if (c0 === 96 && str.charCodeAt(i + 1) === 96 && str.charCodeAt(i + 2) === 96) {
    return "```";
  }
  if (c0 === 126 && str.charCodeAt(i + 1) === 126 && str.charCodeAt(i + 2) === 126) {
    return "~~~";
  }
  return null;
}

function splitMarkdownBlockEntriesIncremental(
  content: string,
  prev: IncrementalBlocksCache | null,
): IncrementalBlocksCache {
  if (prev && prev.content === content) {
    return prev;
  }
  if (!content) {
    return {
      content,
      hasRefDef: false,
      scannedPos: 0,
      fenceMarker: null,
      openBlockStart: -1,
      openBlockEnd: 0,
      nextKeyOffset: 0,
      completedEntries: [],
      entries: [{ key: "blk-0", text: content }],
    };
  }

  const canExtend = prev !== null && prev.content.length > 0 && content.startsWith(prev.content);
  if (canExtend && prev.hasRefDef) {
    return {
      ...prev,
      content,
      entries: [{ key: "blk-0", text: content }],
    };
  }

  if (canExtend) {
    if (REFERENCE_LINK_DEF_RE.test(content.slice(prev.scannedPos))) {
      return {
        content,
        hasRefDef: true,
        scannedPos: content.length,
        fenceMarker: null,
        openBlockStart: -1,
        openBlockEnd: 0,
        nextKeyOffset: 0,
        completedEntries: [],
        entries: [{ key: "blk-0", text: content }],
      };
    }
  } else if (REFERENCE_LINK_DEF_RE.test(content)) {
    return {
      content,
      hasRefDef: true,
      scannedPos: content.length,
      fenceMarker: null,
      openBlockStart: -1,
      openBlockEnd: 0,
      nextKeyOffset: 0,
      completedEntries: [],
      entries: [{ key: "blk-0", text: content }],
    };
  }

  let pos = canExtend ? prev.scannedPos : 0;
  let fenceMarker: "```" | "~~~" | null = canExtend ? prev.fenceMarker : null;
  let openBlockStart = canExtend ? prev.openBlockStart : -1;
  let openBlockEnd = canExtend ? prev.openBlockEnd : 0;
  let nextKeyOffset = canExtend ? prev.nextKeyOffset : 0;
  let completedEntries = canExtend ? prev.completedEntries : [];
  let clonedCompleted = false;

  const len = content.length;
  while (pos <= len) {
    const nl = content.indexOf("\n", pos);
    if (nl < 0) {
      break;
    }
    const marker = detectFenceMarker(content, pos, nl);
    if (fenceMarker === null) {
      if (marker !== null) {
        fenceMarker = marker;
      }
    } else if (marker === fenceMarker) {
      fenceMarker = null;
    }

    if (fenceMarker === null && isBlankRange(content, pos, nl)) {
      if (openBlockStart >= 0) {
        if (!clonedCompleted && canExtend) {
          completedEntries = completedEntries.slice();
          clonedCompleted = true;
        }
        const text = content.slice(openBlockStart, openBlockEnd);
        completedEntries.push({ key: `blk-${nextKeyOffset}`, text });
        nextKeyOffset += text.length + 2;
        openBlockStart = -1;
      }
    } else {
      if (openBlockStart < 0) {
        openBlockStart = pos;
      }
      openBlockEnd = nl;
    }
    pos = nl + 1;
  }

  const scannedPos = pos;
  let tailFence = fenceMarker;
  let tailStart = openBlockStart;
  let tailEnd = openBlockEnd;
  const tailMarker = detectFenceMarker(content, scannedPos, len);
  if (tailFence === null) {
    if (tailMarker !== null) {
      tailFence = tailMarker;
    }
  } else if (tailMarker === tailFence) {
    tailFence = null;
  }

  if (tailFence !== null || !isBlankRange(content, scannedPos, len)) {
    if (tailStart < 0) {
      tailStart = scannedPos;
    }
    tailEnd = len;
  }

  let entries: MarkdownBlockEntry[];
  if (tailStart >= 0) {
    const tailText = content.slice(tailStart, tailEnd);
    const tailEntry: MarkdownBlockEntry = { key: `blk-${nextKeyOffset}`, text: tailText };
    entries = completedEntries.length > 0 ? [...completedEntries, tailEntry] : [tailEntry];
  } else if (completedEntries.length > 0) {
    entries = completedEntries;
  } else {
    entries = [{ key: "blk-0", text: content }];
  }

  return {
    content,
    hasRefDef: false,
    scannedPos,
    fenceMarker,
    openBlockStart,
    openBlockEnd,
    nextKeyOffset,
    completedEntries,
    entries,
  };
}

function isClosingFenceLine(
  block: string,
  lineStart: number,
  lineEnd: number,
  fenceCharCode: number,
  minFenceLen: number,
): boolean {
  let i = lineStart;
  let spaces = 0;
  while (i < lineEnd && spaces < 3 && block.charCodeAt(i) === 32) {
    i += 1;
    spaces += 1;
  }
  let count = 0;
  while (i < lineEnd && block.charCodeAt(i) === fenceCharCode) {
    i += 1;
    count += 1;
  }
  if (count < minFenceLen) {
    return false;
  }
  while (i < lineEnd) {
    const ch = block.charCodeAt(i);
    if (ch !== 32 && ch !== 9) {
      return false;
    }
    i += 1;
  }
  return true;
}

function parseStandaloneCodeFence(
  block: string,
): { language: string; code: string; streaming: boolean } | null {
  const len = block.length;
  if (len < 3) {
    return null;
  }
  const firstNl = block.indexOf("\n");
  const firstLineEnd = firstNl >= 0 ? firstNl : len;

  let i = 0;
  let spaces = 0;
  while (i < firstLineEnd && spaces < 3 && block.charCodeAt(i) === 32) {
    i += 1;
    spaces += 1;
  }
  if (i >= firstLineEnd) {
    return null;
  }
  const fenceCharCode = block.charCodeAt(i);
  if (fenceCharCode !== 96 && fenceCharCode !== 126) {
    return null;
  }
  let fenceLen = 0;
  while (i < firstLineEnd && block.charCodeAt(i) === fenceCharCode) {
    i += 1;
    fenceLen += 1;
  }
  if (fenceLen < 3) {
    return null;
  }

  const infoString = block.slice(i, firstLineEnd);
  if (fenceCharCode === 96 && infoString.includes("`")) {
    return null;
  }

  const language = infoString.trim().split(/\s+/)[0] ?? "";

  if (firstNl >= 0) {
    let pos = firstNl + 1;
    while (pos <= len) {
      const nl = block.indexOf("\n", pos);
      const lineEnd = nl >= 0 ? nl : len;
      if (
        lineEnd - pos >= fenceLen &&
        isClosingFenceLine(block, pos, lineEnd, fenceCharCode, fenceLen)
      ) {
        if (nl >= 0 && !isBlankRange(block, nl + 1, len)) {
          return null;
        }
        return {
          language,
          code: block.slice(firstNl + 1, pos),
          streaming: false,
        };
      }
      if (nl < 0) {
        break;
      }
      pos = nl + 1;
    }
  }

  const code = firstNl >= 0 ? block.slice(firstNl + 1) : "";
  return { language, code, streaming: true };
}

const MarkdownBlock = memo(function MarkdownBlock({
  block,
  components,
  animateIn = false,
}: {
  block: string;
  components: Components;
  animateIn?: boolean;
}) {
  const codeFence = parseStandaloneCodeFence(block);
  const rendered =
    codeFence !== null ? (
      <CodeBlock
        language={codeFence.language}
        code={codeFence.code}
        streaming={codeFence.streaming}
      />
    ) : (
      <ReactMarkdown
        remarkPlugins={REMARK_PLUGINS}
        urlTransform={transformMarkdownUrl}
        components={components}
      >
        {block}
      </ReactMarkdown>
    );

  if (animateIn) {
    return <div className="ds-stream-block">{rendered}</div>;
  }
  return rendered;
});

export const MarkdownContent = memo(function MarkdownContent({
  content,
  streaming = false,
}: MarkdownContentProps) {
  const [previewArtifact, setPreviewArtifact] = useState<{
    url: string;
    title?: string;
    downloadSource?: string;
    suggestedFileName?: string;
  } | null>(null);
  const blocksCacheRef = useRef<IncrementalBlocksCache | null>(null);

  const components = useMemo<Components>(
    () => ({
      ...MARKDOWN_COMPONENTS,
      a({ href, children }) {
        if (href && isSeriArtifactUrl(href)) {
          const title = typeof children === "string" ? children : undefined;
          return (
            <button
              type="button"
              data-testid="markdown-artifact-link"
              onClick={() => setPreviewArtifact({ url: href, title })}
              className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[8px] border border-[var(--ds-border-subtle)] bg-[var(--ds-bg-elevated)]/85 px-2.5 py-1 text-left text-[12.5px] font-medium text-[var(--ds-text-primary)] transition-colors hover:border-[var(--ds-border-strong)]/60 hover:bg-[var(--ds-bg-elevated)]"
            >
              <ImageIcon
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.6}
              />
              <span>{children}</span>
            </button>
          );
        }
        const parsedFile = parseFileUriLink(href);
        if (parsedFile) {
          const textLabel = extractText(children).trim();
          if (isImageFilePath(parsedFile.path)) {
            return (
              <InlineImageFileCard
                parsed={parsedFile}
                label={textLabel || parsedFile.fileName}
                onPreview={(info) => setPreviewArtifact(info)}
              />
            );
          }
          return <InlineFileChip parsed={parsedFile} label={textLabel || parsedFile.fileName} />;
        }
        return (
          <a
            href={href}
            target="_blank"
            rel="noreferrer noopener"
            data-testid="chat-inline-link"
            className="rounded-[4px] font-medium text-[var(--ds-text-primary)] underline decoration-[var(--ds-text-muted)]/55 underline-offset-[3px] transition-colors hover:decoration-[var(--ds-text-primary)] [&_code]:bg-transparent [&_code]:px-0.5 [&_code]:text-inherit"
          >
            {children}
            <ArrowUpRight
              aria-hidden="true"
              className="ml-0.5 inline h-3 w-3 align-[-1px] text-[var(--ds-text-muted)]"
              strokeWidth={1.7}
            />
          </a>
        );
      },
      img({ src, alt }) {
        if (!src) {
          return null;
        }
        const parsedFile = parseFileUriLink(src);
        if (parsedFile && isImageFilePath(parsedFile.path)) {
          return (
            <InlineImageFileCard
              parsed={parsedFile}
              label={alt?.trim() || parsedFile.fileName}
              onPreview={(info) => setPreviewArtifact(info)}
            />
          );
        }
        return (
          <button
            type="button"
            data-testid="markdown-image-preview"
            onClick={() => setPreviewArtifact({ url: src, title: alt || undefined })}
            className="ds-border ds-focus-ring my-2 block max-w-full cursor-pointer overflow-hidden rounded-[12px] bg-[var(--ds-bg-recessed)] transition-opacity hover:opacity-95"
            title="Click to enlarge"
          >
            <img
              src={src}
              alt={alt || "Image"}
              className="max-h-72 max-w-full rounded-[12px] object-contain"
            />
          </button>
        );
      },
    }),
    [],
  );

  const blocks = useMemo(() => {
    const next = splitMarkdownBlockEntriesIncremental(content, blocksCacheRef.current);
    blocksCacheRef.current = next;
    return next.entries;
  }, [content]);

  return (
    <div className="w-full min-w-0 max-w-full break-words text-[14.5px] leading-[1.68] tracking-[-0.006em] text-[var(--ds-text-primary)]">
      {blocks.map((entry, index) => {
        const isStreamingTail = streaming && index === blocks.length - 1;
        const blockText = isStreamingTail ? healIncompleteMarkdownBlock(entry.text) : entry.text;
        return (
          <MarkdownBlock
            key={entry.key}
            block={blockText}
            components={components}
            animateIn={streaming}
          />
        );
      })}
      {previewArtifact && (
        <ArtifactPreviewModal
          url={previewArtifact.url}
          title={previewArtifact.title}
          downloadSource={previewArtifact.downloadSource}
          suggestedFileName={previewArtifact.suggestedFileName}
          onClose={() => setPreviewArtifact(null)}
        />
      )}
    </div>
  );
});

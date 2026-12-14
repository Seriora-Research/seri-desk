import { Check, Copy, Image as ImageIcon } from "lucide-react";
import { isValidElement, memo, type ReactNode, useMemo, useState } from "react";
import ReactMarkdown, { type Components, defaultUrlTransform } from "react-markdown";
import remarkGfm from "remark-gfm";
import { ArtifactPreviewModal, isSeriArtifactUrl } from "../../components/ArtifactPreviewModal";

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
]);

interface CodeToken {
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

function tokenizeLine(line: string, lang: string): CodeToken[] {
  if (!HIGHLIGHTABLE_LANGS.has(lang.toLowerCase())) {
    return [{ kind: "plain", text: line, offset: 0 }];
  }

  const tokens: CodeToken[] = [];
  const pattern =
    /(\/\/.*$|#.*$|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\b\d+(?:\.\d+)?\b|\b[A-Za-z_][A-Za-z0-9_]*\b)/g;

  let lastIndex = 0;
  let match: RegExpExecArray | null = pattern.exec(line);
  while (match !== null) {
    if (match.index > lastIndex) {
      tokens.push({ kind: "plain", text: line.slice(lastIndex, match.index), offset: lastIndex });
    }
    const raw = match[0];
    if (
      raw.startsWith("//") ||
      (raw.startsWith("#") &&
        (lang === "py" || lang === "python" || lang === "sh" || lang === "bash" || lang === "zsh"))
    ) {
      tokens.push({ kind: "comment", text: raw, offset: match.index });
    } else if (raw.startsWith('"') || raw.startsWith("'") || raw.startsWith("`")) {
      tokens.push({ kind: "string", text: raw, offset: match.index });
    } else if (/^\d/.test(raw)) {
      tokens.push({ kind: "number", text: raw, offset: match.index });
    } else if (KEYWORD_SET.has(raw)) {
      tokens.push({ kind: "keyword", text: raw, offset: match.index });
    } else {
      tokens.push({ kind: "plain", text: raw, offset: match.index });
    }
    lastIndex = match.index + raw.length;
    match = pattern.exec(line);
  }
  if (lastIndex < line.length) {
    tokens.push({ kind: "plain", text: line.slice(lastIndex), offset: lastIndex });
  }
  return tokens;
}

function buildCodeLines(code: string, language: string) {
  const rawLines = code.replace(/\n$/, "").split("\n");
  let offset = 0;
  return rawLines.map((text) => {
    const lineOffset = offset;
    offset += text.length + 1;
    return {
      offset: lineOffset,
      tokens: tokenizeLine(text, language),
    };
  });
}

const CodeBlock = memo(function CodeBlock({ language, code }: { language: string; code: string }) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard?.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };

  const lines = useMemo(() => buildCodeLines(code, language), [code, language]);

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
        <code>
          {lines.map((line) => (
            <span key={line.offset} className="block">
              {line.tokens.length === 0 ? "\u00A0" : null}
              {line.tokens.map((token) => (
                <span key={token.offset} className={TOKEN_COLORS[token.kind]}>
                  {token.text}
                </span>
              ))}
            </span>
          ))}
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
    return (
      <code
        className={`ds-border break-words rounded-[6px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[12.5px] text-[var(--ds-text-primary)] ${className ?? ""}`}
        {...rest}
      >
        {children}
      </code>
    );
  },
  p({ children }) {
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
    return (
      <a
        href={href}
        target="_blank"
        rel="noreferrer noopener"
        className="text-[var(--ds-accent)] underline decoration-[var(--ds-accent)]/40 underline-offset-4 transition-colors hover:text-[var(--ds-accent-hover)] hover:decoration-[var(--ds-accent-hover)]"
      >
        {children}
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
}

function transformMarkdownUrl(url: string): string {
  if (isSeriArtifactUrl(url)) {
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

function splitMarkdownBlockEntries(content: string): MarkdownBlockEntry[] {
  const blocks = splitMarkdownBlocks(content);
  let offset = 0;
  return blocks.map((text) => {
    const start = offset;
    offset += text.length + 2;
    return { key: `blk-${start}`, text };
  });
}

const MarkdownBlock = memo(function MarkdownBlock({
  block,
  components,
}: {
  block: string;
  components: Components;
}) {
  return (
    <ReactMarkdown
      remarkPlugins={REMARK_PLUGINS}
      urlTransform={transformMarkdownUrl}
      components={components}
    >
      {block}
    </ReactMarkdown>
  );
});

export const MarkdownContent = memo(function MarkdownContent({ content }: MarkdownContentProps) {
  const [previewArtifact, setPreviewArtifact] = useState<{ url: string; title?: string } | null>(
    null,
  );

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
              className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-1 py-0.5 text-left text-[var(--ds-accent)] underline decoration-[var(--ds-accent)]/40 underline-offset-4 transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-accent-hover)]"
            >
              <ImageIcon
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-accent)]"
                strokeWidth={1.6}
              />
              <span>{children}</span>
            </button>
          );
        }
        return (
          <a
            href={href}
            target="_blank"
            rel="noreferrer noopener"
            className="text-[var(--ds-accent)] underline decoration-[var(--ds-accent)]/40 underline-offset-4 transition-colors hover:text-[var(--ds-accent-hover)] hover:decoration-[var(--ds-accent-hover)]"
          >
            {children}
          </a>
        );
      },
      img({ src, alt }) {
        if (!src) {
          return null;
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

  const blocks = useMemo(() => splitMarkdownBlockEntries(content), [content]);

  return (
    <div className="w-full min-w-0 max-w-full break-words text-[14.5px] leading-[1.68] tracking-[-0.006em] text-[var(--ds-text-primary)]">
      {blocks.map((entry) => (
        <MarkdownBlock key={entry.key} block={entry.text} components={components} />
      ))}
      {previewArtifact && (
        <ArtifactPreviewModal
          url={previewArtifact.url}
          title={previewArtifact.title}
          onClose={() => setPreviewArtifact(null)}
        />
      )}
    </div>
  );
});

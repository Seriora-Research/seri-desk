export interface ParsedFileLink {
  path: string;
  fileName: string;
  startLine?: number;
  endLine?: number;
  language: string;
}

export const IMAGE_FILE_EXTENSIONS = new Set(["png", "jpg", "jpeg", "webp", "gif"]);

const KNOWN_FILE_EXTENSIONS = new Set([
  "rs",
  "ts",
  "tsx",
  "mts",
  "cts",
  "js",
  "jsx",
  "mjs",
  "cjs",
  "py",
  "pyi",
  "go",
  "java",
  "kt",
  "swift",
  "c",
  "cc",
  "cpp",
  "cxx",
  "h",
  "hpp",
  "cs",
  "rb",
  "php",
  "zig",
  "lua",
  "json",
  "jsonc",
  "toml",
  "yaml",
  "yml",
  "md",
  "mdx",
  "css",
  "scss",
  "less",
  "html",
  "htm",
  "xml",
  "svg",
  "png",
  "jpg",
  "jpeg",
  "webp",
  "gif",
  "sql",
  "sh",
  "bash",
  "zsh",
  "ps1",
  "psm1",
  "dockerfile",
  "lock",
  "txt",
  "env",
  "ini",
  "cfg",
  "conf",
  "svelte",
  "vue",
  "astro",
  "graphql",
  "proto",
]);

const KNOWN_EXTENSIONLESS_FILES = new Set([
  "Dockerfile",
  "Makefile",
  "Procfile",
  "Justfile",
  "Cargo.lock",
  "AGENTS.md",
]);

export function inferLanguageFromPath(rawPath: string): string {
  const normalized = rawPath.replace(/\\/g, "/");
  const fileName = normalized.split("/").pop() ?? rawPath;
  const lowerName = fileName.toLowerCase();
  if (lowerName === "dockerfile" || lowerName.startsWith("dockerfile.")) return "bash";
  if (lowerName === "cargo.toml" || lowerName === "cargo.lock") return "toml";
  const dotIdx = lowerName.lastIndexOf(".");
  if (dotIdx <= 0) return "text";
  const ext = lowerName.slice(dotIdx + 1);
  switch (ext) {
    case "rs":
      return "rust";
    case "ts":
    case "mts":
    case "cts":
      return "ts";
    case "tsx":
      return "tsx";
    case "js":
    case "mjs":
    case "cjs":
      return "js";
    case "jsx":
      return "jsx";
    case "py":
    case "pyi":
      return "python";
    case "json":
    case "jsonc":
      return "json";
    case "toml":
      return "toml";
    case "yaml":
    case "yml":
      return "yaml";
    case "md":
    case "mdx":
      return "md";
    case "css":
    case "scss":
    case "less":
      return "css";
    case "html":
    case "htm":
    case "xml":
    case "svg":
      return "html";
    case "sql":
      return "sql";
    case "sh":
    case "bash":
    case "zsh":
      return "bash";
    case "ps1":
    case "psm1":
      return "powershell";
    case "go":
      return "go";
    case "java":
      return "java";
    case "c":
    case "h":
      return "c";
    case "cpp":
    case "cc":
    case "cxx":
    case "hpp":
      return "cpp";
    case "png":
    case "jpg":
    case "jpeg":
    case "webp":
    case "gif":
      return "image";
    default:
      return "text";
  }
}

export function isImageFilePath(rawPath: string | null | undefined): boolean {
  if (!rawPath) return false;
  const cleaned = rawPath.split("#")[0]?.split("?")[0] ?? rawPath;
  const normalized = cleaned.replace(/\\/g, "/");
  const fileName = normalized.split("/").pop() ?? normalized;
  const dotIdx = fileName.lastIndexOf(".");
  if (dotIdx <= 0) return false;
  return IMAGE_FILE_EXTENSIONS.has(fileName.slice(dotIdx + 1).toLowerCase());
}

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb < 10 ? kb.toFixed(1) : Math.round(kb)} KB`;
  const mb = kb / 1024;
  return `${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB`;
}

export function extractFileName(rawPath: string): string {
  const normalized = rawPath.replace(/\\/g, "/").replace(/\/+$/, "");
  const parts = normalized.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? rawPath;
}

function parseLineRangeFragment(raw: string): { startLine?: number; endLine?: number } {
  const match = /^L?(\d+)(?:-L?(\d+))?$/i.exec(raw.trim());
  if (!match) return {};
  const start = Number.parseInt(match[1] ?? "", 10);
  if (!Number.isFinite(start) || start <= 0) return {};
  const endRaw = match[2] ? Number.parseInt(match[2], 10) : Number.NaN;
  const end = Number.isFinite(endRaw) && endRaw >= start ? endRaw : undefined;
  return { startLine: start, endLine: end };
}

export function parseFileUriLink(rawHref: string | undefined): ParsedFileLink | null {
  if (!rawHref) return null;
  const trimmed = rawHref.trim();
  if (!/^file:\/\//i.test(trimmed)) return null;

  let body = trimmed.replace(/^file:\/\//i, "");
  let startLine: number | undefined;
  let endLine: number | undefined;

  const hashIdx = body.indexOf("#");
  if (hashIdx >= 0) {
    const fragment = body.slice(hashIdx + 1);
    body = body.slice(0, hashIdx);
    const parsed = parseLineRangeFragment(fragment);
    startLine = parsed.startLine;
    endLine = parsed.endLine;
  }

  let decoded: string;
  try {
    decoded = decodeURIComponent(body);
  } catch {
    decoded = body;
  }

  // Strip trailing :line or :start-end when embedded in path instead of #L fragment
  if (startLine === undefined) {
    const colonRange = /:(\d+)(?:-(\d+))?$/.exec(decoded);
    if (colonRange && colonRange.index > 2) {
      const parsed = parseLineRangeFragment(
        colonRange[2] ? `${colonRange[1]}-${colonRange[2]}` : (colonRange[1] ?? ""),
      );
      startLine = parsed.startLine;
      endLine = parsed.endLine;
      decoded = decoded.slice(0, colonRange.index);
    }
  }

  // Normalize Windows file:///C:/... -> C:/...
  if (/^\/[A-Za-z]:\//.test(decoded)) {
    decoded = decoded.slice(1);
  }

  const cleanPath = decoded.trim();
  if (!cleanPath || cleanPath.includes("\0")) return null;

  return {
    path: cleanPath,
    fileName: extractFileName(cleanPath),
    startLine,
    endLine,
    language: inferLanguageFromPath(cleanPath),
  };
}

export function parseInlineFileReference(rawText: string): ParsedFileLink | null {
  const trimmed = rawText.trim();
  if (!trimmed || trimmed.length > 260 || /\s/.test(trimmed)) return null;
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(trimmed)) return null;
  if (
    trimmed.startsWith("http:") ||
    trimmed.startsWith("https:") ||
    trimmed.startsWith("mailto:")
  ) {
    return null;
  }

  let pathPart = trimmed;
  let startLine: number | undefined;
  let endLine: number | undefined;

  const hashMatch = /#(L?\d+(?:-L?\d+)?)$/i.exec(pathPart);
  if (hashMatch) {
    const parsed = parseLineRangeFragment(hashMatch[1] ?? "");
    startLine = parsed.startLine;
    endLine = parsed.endLine;
    pathPart = pathPart.slice(0, hashMatch.index);
  } else {
    // Allow :line or :line:col or :start-end (avoid matching Windows drive letter C:\)
    const colonMatch = /:(\d+)(?:-(\d+)|:(\d+))?$/.exec(pathPart);
    if (colonMatch && colonMatch.index > 2) {
      const start = Number.parseInt(colonMatch[1] ?? "", 10);
      const end = colonMatch[2] ? Number.parseInt(colonMatch[2], 10) : Number.NaN;
      if (Number.isFinite(start) && start > 0) {
        startLine = start;
        if (Number.isFinite(end) && end >= start) {
          endLine = end;
        }
        pathPart = pathPart.slice(0, colonMatch.index);
      }
    }
  }

  if (!pathPart || pathPart.endsWith("/") || pathPart.endsWith("\\")) return null;
  // Reject flags, globs, or template placeholders
  if (/[*?<>|"'`{}]/.test(pathPart) || pathPart.startsWith("-")) return null;

  const hasSeparator = pathPart.includes("/") || pathPart.includes("\\");
  const fileName = extractFileName(pathPart);
  if (!fileName || (fileName.startsWith(".") && !hasSeparator)) return null;

  const dotIdx = fileName.lastIndexOf(".");
  const ext = dotIdx > 0 ? fileName.slice(dotIdx + 1).toLowerCase() : "";

  const isKnownFile = KNOWN_EXTENSIONLESS_FILES.has(fileName) || KNOWN_FILE_EXTENSIONS.has(ext);
  if (!isKnownFile) return null;

  // Bare filenames without a path separator (e.g. "package.json" or "prompt.rs") are only
  // auto-linked when they include a separator OR an explicit line reference, OR are unambiguous
  // relative workspace paths so ordinary identifiers aren't falsely turned into links.
  if (!hasSeparator && startLine === undefined) return null;

  return {
    path: pathPart,
    fileName,
    startLine,
    endLine,
    language: inferLanguageFromPath(pathPart),
  };
}

export function formatLineRangeSuffix(startLine?: number, endLine?: number): string | null {
  if (!startLine || startLine <= 0) return null;
  if (endLine && endLine > startLine) {
    return `:${startLine}-${endLine}`;
  }
  return `:${startLine}`;
}

export function fileAccentDotClass(language: string): string {
  switch (language) {
    case "rust":
      return "text-orange-400/85";
    case "ts":
    case "tsx":
      return "text-sky-400/85";
    case "js":
    case "jsx":
      return "text-amber-300/85";
    case "python":
      return "text-emerald-400/85";
    case "json":
    case "toml":
    case "yaml":
      return "text-amber-400/80";
    case "css":
      return "text-indigo-400/85";
    case "html":
      return "text-rose-400/85";
    case "md":
      return "text-[var(--ds-text-secondary)]";
    default:
      return "text-[var(--ds-text-muted)]";
  }
}

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::ToolError;

pub const DEFAULT_POST_EDIT_DIAGNOSTIC_WAIT_MS: u64 = 600;
pub const MAX_DIAGNOSTICS_PER_FILE: usize = 20;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "lowercase")]
pub enum LspLanguage {
    Rust,
    TypeScript,
    Python,
    Go,
    Cpp,
}

impl LspLanguage {
    pub const ALL: [Self; 5] = [
        Self::Rust,
        Self::TypeScript,
        Self::Python,
        Self::Go,
        Self::Cpp,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Python => "python",
            Self::Go => "go",
            Self::Cpp => "cpp",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::TypeScript => "TypeScript / JavaScript",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Cpp => "C / C++",
        }
    }

    pub const fn default_binaries(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &["rust-analyzer"],
            Self::TypeScript => &["typescript-language-server"],
            Self::Python => &["basedpyright-langserver", "pyright-langserver"],
            Self::Go => &["gopls"],
            Self::Cpp => &["clangd"],
        }
    }

    pub const fn default_args(self) -> &'static [&'static str] {
        match self {
            Self::Rust | Self::Go | Self::Cpp => &[],
            Self::TypeScript | Self::Python => &["--stdio"],
        }
    }

    pub const fn install_hint(self) -> &'static str {
        match self {
            Self::Rust => "Install via `rustup component add rust-analyzer`.",
            Self::TypeScript => {
                "Install via `npm install -g typescript-language-server typescript`."
            }
            Self::Python => "Install via `pip install basedpyright` or `npm install -g pyright`.",
            Self::Go => "Install via `go install golang.org/x/tools/gopls@latest`.",
            Self::Cpp => "Install `clangd` via LLVM / Xcode CLT / OS package manager.",
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "rs" => Some(Self::Rust),
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => Some(Self::TypeScript),
            "py" | "pyi" => Some(Self::Python),
            "go" => Some(Self::Go),
            "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hxx" | "hh" => Some(Self::Cpp),
            _ => None,
        }
    }

    pub fn lsp_language_id(self, path: &Path) -> &'static str {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        match (self, ext.as_deref()) {
            (Self::Rust, _) => "rust",
            (Self::TypeScript, Some("tsx")) => "typescriptreact",
            (Self::TypeScript, Some("jsx")) => "javascriptreact",
            (Self::TypeScript, Some("js" | "mjs" | "cjs")) => "javascript",
            (Self::TypeScript, _) => "typescript",
            (Self::Python, _) => "python",
            (Self::Go, _) => "go",
            (Self::Cpp, Some("c")) => "c",
            (Self::Cpp, _) => "cpp",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "lowercase")]
pub enum LspSeverity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

impl LspSeverity {
    pub fn from_lsp_number(n: u64) -> Self {
        match n {
            1 => Self::Error,
            2 => Self::Warning,
            3 => Self::Information,
            _ => Self::Hint,
        }
    }

    pub const fn as_label(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Information => "info",
            Self::Hint => "hint",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LspDiagnostic {
    pub line: u32,
    pub character: u32,
    pub end_line: u32,
    pub end_character: u32,
    pub severity: LspSeverity,
    pub code: Option<String>,
    pub source: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LspLocation {
    pub path: String,
    pub line: u32,
    pub character: u32,
    pub end_line: u32,
    pub end_character: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LspConfig {
    pub enabled: bool,
    pub auto_diagnostics: bool,
    #[serde(default)]
    pub binary_overrides: BTreeMap<LspLanguage, String>,
}

impl Default for LspConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_diagnostics: true,
            binary_overrides: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LspServerStatusView {
    pub language: LspLanguage,
    pub display_name: String,
    pub binary_found: bool,
    pub binary_path: Option<String>,
    pub custom_binary_path: Option<String>,
    pub version: Option<String>,
    pub active_instances: u32,
    pub install_hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LspStatusOverview {
    pub enabled: bool,
    pub auto_diagnostics: bool,
    pub active_server_count: u32,
    pub servers: Vec<LspServerStatusView>,
}

pub fn path_to_file_uri(path: &Path) -> Result<String, ToolError> {
    if !path.is_absolute() {
        return Err(ToolError::InvalidInput(format!(
            "LSP path '{}' must be absolute",
            path.display()
        )));
    }
    let abs = strip_windows_verbatim_prefix(path);
    Url::from_file_path(&abs)
        .map(|u| u.to_string())
        .map_err(|()| {
            ToolError::InvalidInput(format!(
                "failed converting path '{}' to file:// URI",
                abs.display()
            ))
        })
}

pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    Url::parse(uri)
        .ok()
        .and_then(|u| u.to_file_path().ok())
        .map(|p| strip_windows_verbatim_prefix(&p))
}

pub fn normalize_uri_key(uri: &str) -> String {
    if let Some(path) = file_uri_to_path(uri) {
        let s = path.to_string_lossy().replace('\\', "/");
        #[cfg(windows)]
        {
            s.to_ascii_lowercase()
        }
        #[cfg(not(windows))]
        {
            s
        }
    } else {
        uri.to_string()
    }
}

fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if let Some(stripped) = raw.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{stripped}"));
        }
        if let Some(stripped) = raw.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    path.to_path_buf()
}

fn escape_lsp_xml_attr(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn format_diagnostics_block(
    display_path: &str,
    server_name: &str,
    diagnostics: &[LspDiagnostic],
    max_items: usize,
) -> Option<String> {
    let important: Vec<&LspDiagnostic> = diagnostics
        .iter()
        .filter(|d| matches!(d.severity, LspSeverity::Error | LspSeverity::Warning))
        .collect();
    if important.is_empty() {
        return None;
    }

    let cap = max_items.max(1);
    let shown = important.len().min(cap);
    let mut lines = Vec::with_capacity(shown + 3);
    lines.push(format!(
        "<lsp_diagnostics file=\"{}\" server=\"{}\">",
        escape_lsp_xml_attr(display_path),
        escape_lsp_xml_attr(server_name),
    ));
    for diag in important.iter().take(shown) {
        let code_part = diag
            .code
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .map(|c| format!(" ({c})"))
            .unwrap_or_default();
        let clean_msg = diag
            .message
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .replace("</lsp_diagnostics>", "<\\/lsp_diagnostics>");
        lines.push(format!(
            "- [{}] line {}:{}{}: {}",
            diag.severity.as_label(),
            diag.line,
            diag.character,
            code_part,
            clean_msg
        ));
    }
    if important.len() > shown {
        lines.push(format!(
            "- ... and {} more diagnostic(s) omitted",
            important.len() - shown
        ));
    }
    lines.push("</lsp_diagnostics>".to_string());
    Some(lines.join("\n"))
}

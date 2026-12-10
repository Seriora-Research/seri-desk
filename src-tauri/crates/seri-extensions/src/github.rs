use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use flate2::read::GzDecoder;
use seri_storage::Database;
use tar::{Archive, EntryType};
use url::Url;

use crate::error::ExtensionError;
use crate::plugins::{PluginManager, PluginSummary};

pub const MAX_GITHUB_TARBALL_BYTES: usize = 25 * 1024 * 1024;
const MAX_EXTRACTED_BYTES: u64 = 50 * 1024 * 1024;
const MAX_EXTRACTED_FILES: usize = 2_000;
const GITHUB_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(20);
const GITHUB_USER_AGENT: &str = "seri-desk";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubPluginSource {
    pub owner: String,
    pub repo: String,
    pub git_ref: Option<String>,
    pub subpath: Option<String>,
}

impl GitHubPluginSource {
    pub fn canonical_url(&self) -> String {
        let base = format!("https://github.com/{}/{}", self.owner, self.repo);
        match (&self.git_ref, &self.subpath) {
            (Some(git_ref), Some(subpath)) => format!("{base}/tree/{git_ref}/{subpath}"),
            (Some(git_ref), None) => format!("{base}/tree/{git_ref}"),
            (None, Some(subpath)) => format!("{base}/tree/HEAD/{subpath}"),
            (None, None) => base,
        }
    }

    pub fn tarball_url(&self) -> Result<Url, ExtensionError> {
        let mut url = Url::parse("https://api.github.com")
            .map_err(|err| ExtensionError::InvalidInput(err.to_string()))?;
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|()| ExtensionError::InvalidInput("invalid GitHub API base URL".into()))?;
            segments.push("repos");
            segments.push(&self.owner);
            segments.push(&self.repo);
            segments.push("tarball");
            if let Some(git_ref) = &self.git_ref {
                segments.push(git_ref);
            }
        }
        Ok(url)
    }
}

fn validate_owner_or_repo(
    segment: &str,
    label: &str,
    max_len: usize,
) -> Result<(), ExtensionError> {
    if segment.is_empty() || segment.len() > max_len {
        return Err(ExtensionError::InvalidInput(format!(
            "invalid GitHub {label} '{segment}'"
        )));
    }
    if segment == "." || segment == ".." || segment.starts_with('.') || segment.ends_with('.') {
        return Err(ExtensionError::InvalidInput(format!(
            "invalid GitHub {label} '{segment}'"
        )));
    }
    if !segment
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(ExtensionError::InvalidInput(format!(
            "invalid GitHub {label} '{segment}'"
        )));
    }
    Ok(())
}

fn validate_git_ref(git_ref: &str) -> Result<String, ExtensionError> {
    let trimmed = git_ref.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed.starts_with('/')
        || trimmed.ends_with('/')
        || trimmed.contains("..")
        || trimmed.contains('\\')
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
    {
        return Err(ExtensionError::InvalidInput(format!(
            "invalid GitHub ref '{git_ref}'"
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_subpath(segments: &[&str]) -> Result<Option<String>, ExtensionError> {
    if segments.is_empty() {
        return Ok(None);
    }
    let mut cleaned = Vec::with_capacity(segments.len());
    for seg in segments {
        if seg.is_empty() || *seg == "." || *seg == ".." || seg.contains('\\') || seg.contains('\0')
        {
            return Err(ExtensionError::InvalidInput(format!(
                "invalid GitHub plugin subpath segment '{seg}'"
            )));
        }
        cleaned.push(*seg);
    }
    Ok(Some(cleaned.join("/")))
}

pub fn parse_github_plugin_source(raw: &str) -> Result<GitHubPluginSource, ExtensionError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ExtensionError::InvalidInput(
            "GitHub plugin source cannot be empty.".to_string(),
        ));
    }

    if trimmed.contains("://") {
        let lower = trimmed.to_ascii_lowercase();
        if trimmed.contains("..")
            || trimmed.contains('\\')
            || lower.contains("%2e")
            || lower.contains("%2f")
            || lower.contains("%5c")
        {
            return Err(ExtensionError::InvalidInput(
                "GitHub plugin URL contains unsafe path traversal segments.".to_string(),
            ));
        }
        let parsed = Url::parse(trimmed).map_err(|err| {
            ExtensionError::InvalidInput(format!("invalid GitHub plugin URL: {err}"))
        })?;
        if parsed.scheme() != "https" {
            return Err(ExtensionError::InvalidInput(
                "GitHub plugin URL must use https://.".to_string(),
            ));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(ExtensionError::InvalidInput(
                "GitHub plugin URL must not embed credentials.".to_string(),
            ));
        }
        if parsed.query().is_some() || parsed.fragment().is_some() {
            return Err(ExtensionError::InvalidInput(
                "GitHub plugin URL must not include query parameters or fragments.".to_string(),
            ));
        }
        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        if host != "github.com" && host != "www.github.com" {
            return Err(ExtensionError::InvalidInput(
                "Only https://github.com repositories are supported.".to_string(),
            ));
        }

        let segments: Vec<&str> = parsed
            .path_segments()
            .map(|iter| iter.filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        if segments.len() < 2 {
            return Err(ExtensionError::InvalidInput(
                "GitHub URL must include owner and repository (https://github.com/owner/repo)."
                    .to_string(),
            ));
        }

        let owner = segments[0];
        let raw_repo = segments[1].strip_suffix(".git").unwrap_or(segments[1]);
        validate_owner_or_repo(owner, "owner", 64)?;
        validate_owner_or_repo(raw_repo, "repository", 100)?;

        let (git_ref, subpath) = if segments.len() == 2 {
            (None, None)
        } else if segments[2] == "tree" && segments.len() >= 4 {
            let git_ref = validate_git_ref(segments[3])?;
            let subpath = validate_subpath(&segments[4..])?;
            (Some(git_ref), subpath)
        } else {
            return Err(ExtensionError::InvalidInput(
                "Unsupported GitHub URL path. Use https://github.com/owner/repo or .../tree/<ref>[/<subpath>]."
                    .to_string(),
            ));
        };

        return Ok(GitHubPluginSource {
            owner: owner.to_string(),
            repo: raw_repo.to_string(),
            git_ref,
            subpath,
        });
    }

    if trimmed.starts_with('/')
        || trimmed.starts_with('.')
        || trimmed.starts_with('~')
        || trimmed.contains('\\')
        || trimmed.contains(':')
    {
        return Err(ExtensionError::InvalidInput(
            "Expected a GitHub shorthand (owner/repo[@ref]) or https://github.com/... URL."
                .to_string(),
        ));
    }

    let (repo_part, ref_part) = match trimmed.split_once('@') {
        Some((left, right)) => (left, Some(validate_git_ref(right)?)),
        None => (trimmed, None),
    };

    let mut parts = repo_part.split('/');
    let owner = parts.next().unwrap_or_default();
    let raw_repo = parts.next().unwrap_or_default();
    if parts.next().is_some() || owner.is_empty() || raw_repo.is_empty() {
        return Err(ExtensionError::InvalidInput(
            "Expected GitHub shorthand 'owner/repo' or 'owner/repo@ref'.".to_string(),
        ));
    }
    let repo = raw_repo.strip_suffix(".git").unwrap_or(raw_repo);
    validate_owner_or_repo(owner, "owner", 64)?;
    validate_owner_or_repo(repo, "repository", 100)?;

    Ok(GitHubPluginSource {
        owner: owner.to_string(),
        repo: repo.to_string(),
        git_ref: ref_part,
        subpath: None,
    })
}

pub async fn download_github_tarball(
    http_client: &reqwest::Client,
    source: &GitHubPluginSource,
) -> Result<Vec<u8>, ExtensionError> {
    let url = source.tarball_url()?;
    let mut response = http_client
        .get(url)
        .timeout(GITHUB_DOWNLOAD_TIMEOUT)
        .header("User-Agent", GITHUB_USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|err| {
            ExtensionError::InvalidInput(format!("Failed to download GitHub repository: {err}"))
        })?;

    let status = response.status();
    if !status.is_success() {
        let code = status.as_u16();
        let detail = match code {
            404 => format!(
                "GitHub repository or ref not found ({}/{})",
                source.owner, source.repo
            ),
            403 | 429 => format!("GitHub API access denied or rate-limited (HTTP {code})."),
            _ => format!("GitHub returned HTTP {code}."),
        };
        return Err(ExtensionError::InvalidInput(detail));
    }

    if let Some(content_len) = response.content_length() {
        if content_len > MAX_GITHUB_TARBALL_BYTES as u64 {
            return Err(ExtensionError::InvalidInput(format!(
                "GitHub repository archive exceeds the {} MiB limit.",
                MAX_GITHUB_TARBALL_BYTES / (1024 * 1024)
            )));
        }
    }

    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|err| {
        ExtensionError::InvalidInput(format!("Failed reading GitHub archive stream: {err}"))
    })? {
        if bytes.len().saturating_add(chunk.len()) > MAX_GITHUB_TARBALL_BYTES {
            return Err(ExtensionError::InvalidInput(format!(
                "GitHub repository archive exceeds the {} MiB limit.",
                MAX_GITHUB_TARBALL_BYTES / (1024 * 1024)
            )));
        }
        bytes.extend_from_slice(&chunk);
    }

    if bytes.is_empty() {
        return Err(ExtensionError::InvalidInput(
            "GitHub returned an empty archive.".to_string(),
        ));
    }

    Ok(bytes)
}

fn sanitize_archive_relative_path(raw_path: &Path) -> Result<Option<PathBuf>, ExtensionError> {
    let mut normal_parts = Vec::new();
    for component in raw_path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => normal_parts.push(part),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ExtensionError::InvalidInput(format!(
                    "Archive contains unsafe path '{}'.",
                    raw_path.display()
                )));
            }
        }
    }

    // GitHub tarballs wrap all repository files inside a single `<owner>-<repo>-<sha>/` root.
    if normal_parts.len() <= 1 {
        return Ok(None);
    }

    let mut stripped = PathBuf::new();
    for part in normal_parts.into_iter().skip(1) {
        stripped.push(part);
    }
    Ok(Some(stripped))
}

pub fn extract_github_tarball(
    tarball_bytes: &[u8],
    dest_root: &Path,
) -> Result<(), ExtensionError> {
    fs::create_dir_all(dest_root)?;

    let decoder = GzDecoder::new(tarball_bytes);
    let mut archive = Archive::new(decoder);
    let entries = archive.entries().map_err(|err| {
        ExtensionError::InvalidInput(format!("Failed to read GitHub tarball: {err}"))
    })?;

    let mut extracted_files = 0usize;
    let mut extracted_bytes = 0u64;

    for entry_result in entries {
        let entry = entry_result.map_err(|err| {
            ExtensionError::InvalidInput(format!("Corrupt entry in GitHub tarball: {err}"))
        })?;
        let entry_type = entry.header().entry_type();

        if matches!(
            entry_type,
            EntryType::XGlobalHeader
                | EntryType::XHeader
                | EntryType::GNULongName
                | EntryType::GNULongLink
        ) {
            continue;
        }

        let entry_path = entry
            .path()
            .map_err(|err| ExtensionError::InvalidInput(format!("Invalid archive path: {err}")))?;
        let Some(rel_path) = sanitize_archive_relative_path(&entry_path)? else {
            continue;
        };

        // Never materialize symlinks, hardlinks, or special device files from untrusted archives.
        if !matches!(entry_type, EntryType::Regular | EntryType::Directory) {
            continue;
        }

        let out_path = dest_root.join(&rel_path);
        if entry_type == EntryType::Directory {
            fs::create_dir_all(&out_path)?;
            continue;
        }

        extracted_files += 1;
        if extracted_files > MAX_EXTRACTED_FILES {
            return Err(ExtensionError::InvalidInput(format!(
                "Archive exceeds the {MAX_EXTRACTED_FILES} file limit."
            )));
        }

        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let remaining = MAX_EXTRACTED_BYTES.saturating_sub(extracted_bytes);
        let mut limited = entry.take(remaining.saturating_add(1));
        let mut out_file = fs::File::create(&out_path)?;
        let copied = io::copy(&mut limited, &mut out_file)?;
        extracted_bytes = extracted_bytes.saturating_add(copied);
        if extracted_bytes > MAX_EXTRACTED_BYTES {
            return Err(ExtensionError::InvalidInput(format!(
                "Archive exceeds the {} MiB uncompressed size limit.",
                MAX_EXTRACTED_BYTES / (1024 * 1024)
            )));
        }
    }

    if extracted_files == 0 {
        return Err(ExtensionError::InvalidInput(
            "GitHub archive did not contain any files.".to_string(),
        ));
    }

    Ok(())
}

impl PluginManager {
    pub fn install_from_github_tarball(
        &self,
        db: &Database,
        source: &GitHubPluginSource,
        tarball_bytes: &[u8],
    ) -> Result<PluginSummary, ExtensionError> {
        let staging = tempfile::tempdir()?;
        extract_github_tarball(tarball_bytes, staging.path())?;

        let plugin_dir = match &source.subpath {
            Some(subpath) => {
                let candidate = staging.path().join(subpath);
                if !candidate.is_dir() {
                    return Err(ExtensionError::InvalidInput(format!(
                        "Subpath '{subpath}' was not found in {}/{}.",
                        source.owner, source.repo
                    )));
                }
                let canon_root = staging.path().canonicalize()?;
                let canon_candidate = candidate.canonicalize()?;
                if !canon_candidate.starts_with(&canon_root) {
                    return Err(ExtensionError::InvalidInput(format!(
                        "Subpath '{subpath}' escapes the repository root."
                    )));
                }
                canon_candidate
            }
            None => staging.path().to_path_buf(),
        };

        self.install_from_folder_with_source(db, &plugin_dir, Some(source.canonical_url()))
    }
}

#[cfg(test)]
mod tests {
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use tar::{Builder, Header};

    use super::*;

    fn build_tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut builder = Builder::new(&mut gz);
            for (path, content) in entries {
                let mut header = Header::new_gnu();
                header.set_size(content.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();
                builder.append_data(&mut header, *path, *content).unwrap();
            }
            builder.finish().unwrap();
        }
        gz.finish().unwrap()
    }

    #[test]
    fn parses_valid_github_shorthand_and_urls() {
        let simple = parse_github_plugin_source("Seriora-Research/demo-plugin").unwrap();
        assert_eq!(simple.owner, "Seriora-Research");
        assert_eq!(simple.repo, "demo-plugin");
        assert_eq!(simple.git_ref, None);
        assert_eq!(simple.subpath, None);
        assert_eq!(
            simple.canonical_url(),
            "https://github.com/Seriora-Research/demo-plugin"
        );
        assert_eq!(
            simple.tarball_url().unwrap().as_str(),
            "https://api.github.com/repos/Seriora-Research/demo-plugin/tarball"
        );

        let pinned = parse_github_plugin_source("org/bundle@v1.2.3").unwrap();
        assert_eq!(pinned.git_ref.as_deref(), Some("v1.2.3"));
        assert_eq!(
            pinned.tarball_url().unwrap().as_str(),
            "https://api.github.com/repos/org/bundle/tarball/v1.2.3"
        );

        let url_git = parse_github_plugin_source("https://github.com/acme/tools.git").unwrap();
        assert_eq!(url_git.owner, "acme");
        assert_eq!(url_git.repo, "tools");

        let sub = parse_github_plugin_source(
            "https://github.com/acme/monorepo/tree/main/plugins/git-helper",
        )
        .unwrap();
        assert_eq!(sub.git_ref.as_deref(), Some("main"));
        assert_eq!(sub.subpath.as_deref(), Some("plugins/git-helper"));
        assert_eq!(
            sub.canonical_url(),
            "https://github.com/acme/monorepo/tree/main/plugins/git-helper"
        );
    }

    #[test]
    fn rejects_invalid_and_ssrf_github_sources() {
        for bad in [
            "",
            "   ",
            "http://github.com/org/repo",
            "https://evil.example/org/repo",
            "https://github.com.evil.example/org/repo",
            "https://user:pass@github.com/org/repo",
            "https://github.com/org/repo?foo=bar",
            "https://github.com/org/repo/blob/main/plugin.json",
            "https://github.com/org/repo/tree/main/../etc",
            "../local/folder",
            "/abs/local/folder",
            "C:\\Users\\demo\\plugin",
            "only-one-segment",
        ] {
            assert!(
                parse_github_plugin_source(bad).is_err(),
                "expected error for source '{bad}'"
            );
        }
    }

    #[test]
    fn installs_github_tarball_with_subpath_and_preserves_trust_review() {
        let temp = tempfile::tempdir().unwrap();
        let db = Database::open(&temp.path().join("seri.db")).unwrap();
        let manager = PluginManager::new(temp.path().join("plugins"));

        let manifest = serde_json::json!({
            "id": "gh-bundle",
            "name": "GitHub Demo Bundle",
            "version": "0.2.0",
            "description": "Installed from GitHub tarball",
            "provides": {
                "skills": ["skills/**/SKILL.md"],
                "hooks": "hooks"
            }
        })
        .to_string();

        let skill = "---\nname: hello\ndescription: Say hi\n---\nHello from GitHub!\n";
        let hooks = "hooks: []\n";

        let tarball = build_tar_gz(&[
            (
                "acme-mono-deadbeef/bundles/demo/plugin.json",
                manifest.as_bytes(),
            ),
            (
                "acme-mono-deadbeef/bundles/demo/skills/hello/SKILL.md",
                skill.as_bytes(),
            ),
            (
                "acme-mono-deadbeef/bundles/demo/hooks/hooks.yaml",
                hooks.as_bytes(),
            ),
        ]);

        let source =
            parse_github_plugin_source("https://github.com/acme/mono/tree/main/bundles/demo")
                .unwrap();
        let summary = manager
            .install_from_github_tarball(&db, &source, &tarball)
            .unwrap();

        assert_eq!(summary.id, "gh-bundle");
        assert_eq!(
            summary.source_url.as_deref(),
            Some("https://github.com/acme/mono/tree/main/bundles/demo")
        );
        assert_eq!(summary.skill_count, 1);
        assert!(summary.has_hooks);
        assert!(summary.requires_trust_review);
        assert!(!summary.global_enabled);
    }

    #[test]
    fn rejects_tarball_with_path_traversal() {
        let mut raw_header = Header::new_gnu();
        let content = b"pwned";
        raw_header.set_size(content.len() as u64);
        raw_header.set_mode(0o644);
        // Write traversal path bytes directly into GNU header name field.
        let bad_path = b"acme-repo-123/../../escape.txt";
        raw_header.as_gnu_mut().unwrap().name[..bad_path.len()].copy_from_slice(bad_path);
        raw_header.set_cksum();

        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut builder = Builder::new(&mut gz);
            builder.append(&raw_header, &content[..]).unwrap();
            builder.finish().unwrap();
        }
        let tarball = gz.finish().unwrap();

        let dest = tempfile::tempdir().unwrap();
        let err = extract_github_tarball(&tarball, dest.path()).unwrap_err();
        assert!(err.to_string().contains("unsafe path"));
    }
}

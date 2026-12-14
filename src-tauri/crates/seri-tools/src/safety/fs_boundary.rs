use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use globset::GlobBuilder;

pub const MAX_SYMLINK_HOPS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DualPathForms {
    pub target: PathBuf,
    pub namespace: PathBuf,
    pub hop_limit_exceeded: bool,
}

pub const fn folds_case() -> bool {
    cfg!(any(target_os = "windows", target_os = "macos"))
}

pub(crate) fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

pub(crate) fn to_posix_string(path: &Path) -> String {
    strip_windows_verbatim_prefix(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn fold_string(s: &str, case_insensitive: bool) -> String {
    if case_insensitive {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

#[cfg(windows)]
mod win32 {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFinalPathNameByHandleW, GetShortPathNameW, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_NAME_NORMALIZED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    use super::strip_windows_verbatim_prefix;

    struct HandleGuard(HANDLE);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide_null(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub(super) fn short_path(path: &Path) -> Option<PathBuf> {
        let wide = to_wide_null(path);
        let required = unsafe { GetShortPathNameW(wide.as_ptr(), std::ptr::null_mut(), 0) };
        if required == 0 {
            return None;
        }
        let mut buf = vec![0u16; required as usize];
        let written = unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), required) };
        if written == 0 || written >= required {
            return None;
        }
        let os = OsString::from_wide(&buf[..written as usize]);
        Some(strip_windows_verbatim_prefix(Path::new(&os)))
    }

    pub(super) fn final_path(path: &Path) -> Option<PathBuf> {
        let wide = to_wide_null(path);
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return None;
        }
        let _guard = HandleGuard(handle);

        let required = unsafe {
            GetFinalPathNameByHandleW(handle, std::ptr::null_mut(), 0, FILE_NAME_NORMALIZED)
        };
        if required == 0 {
            return None;
        }
        let mut buf = vec![0u16; required as usize];
        let written = unsafe {
            GetFinalPathNameByHandleW(handle, buf.as_mut_ptr(), required, FILE_NAME_NORMALIZED)
        };
        if written == 0 || written >= required {
            return None;
        }
        let os = OsString::from_wide(&buf[..written as usize]);
        Some(strip_windows_verbatim_prefix(Path::new(&os)))
    }
}

pub fn windows_short_path(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        win32::short_path(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

fn realpath_existing(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(finalized) = win32::final_path(path) {
            return Some(finalized);
        }
    }
    fs::canonicalize(path)
        .ok()
        .map(|p| strip_windows_verbatim_prefix(&p))
}

fn is_absolute_or_drive(path: &Path) -> bool {
    if path.is_absolute() {
        return true;
    }
    let raw = path.to_string_lossy();
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

pub fn normalize_lexical(path: &Path) -> PathBuf {
    let cleaned = strip_windows_verbatim_prefix(path);
    let mut prefix: Option<std::ffi::OsString> = None;
    let mut has_root = false;
    let mut parts: Vec<std::ffi::OsString> = Vec::new();

    for comp in cleaned.components() {
        match comp {
            Component::Prefix(p) => prefix = Some(p.as_os_str().to_os_string()),
            Component::RootDir => has_root = true,
            Component::CurDir => {}
            Component::ParentDir => {
                if let Some(last) = parts.last() {
                    if last != ".." {
                        parts.pop();
                    } else if !has_root && prefix.is_none() {
                        parts.push(comp.as_os_str().to_os_string());
                    }
                } else if !has_root && prefix.is_none() {
                    parts.push(comp.as_os_str().to_os_string());
                }
            }
            Component::Normal(seg) => parts.push(seg.to_os_string()),
        }
    }

    let mut out = PathBuf::new();
    if let Some(p) = prefix {
        out.push(p);
    }
    if has_root {
        out.push(std::path::MAIN_SEPARATOR_STR);
    }
    for part in parts {
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

pub fn resolve_against_root(root: &Path, path: &Path) -> PathBuf {
    if is_absolute_or_drive(path) {
        normalize_lexical(path)
    } else {
        normalize_lexical(&root.join(path))
    }
}

fn pop_keeping_root(path: &Path) -> PathBuf {
    let mut prefix: Option<std::ffi::OsString> = None;
    let mut has_root = false;
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => prefix = Some(p.as_os_str().to_os_string()),
            Component::RootDir => has_root = true,
            Component::Normal(seg) => parts.push(seg.to_os_string()),
            Component::CurDir | Component::ParentDir => {}
        }
    }
    parts.pop();
    let mut out = PathBuf::new();
    if let Some(p) = prefix {
        out.push(p);
    }
    if has_root {
        out.push(std::path::MAIN_SEPARATOR_STR);
    }
    for part in parts {
        out.push(part);
    }
    out
}

pub fn is_reparse_link(path: &Path, meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return fs::read_link(path).is_ok();
        }
    }
    let _ = path;
    false
}

fn walk_path_inner(path: &Path, depth: usize, max_hops: usize) -> (PathBuf, bool) {
    let cleaned = strip_windows_verbatim_prefix(path);
    let mut current = PathBuf::new();
    let mut rest_components: Vec<Component<'_>> = Vec::new();

    for comp in cleaned.components() {
        match comp {
            Component::Prefix(p) => current.push(p.as_os_str()),
            Component::RootDir => current.push(std::path::MAIN_SEPARATOR_STR),
            other => rest_components.push(other),
        }
    }

    if !current.as_os_str().is_empty() {
        if let Some(real_root) = realpath_existing(&current) {
            current = real_root;
        }
    }

    for (idx, comp) in rest_components.iter().enumerate() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                current = pop_keeping_root(&current);
            }
            Component::Normal(seg) => {
                let next = current.join(seg);
                match fs::symlink_metadata(&next) {
                    Ok(meta) if is_reparse_link(&next, &meta) => {
                        if depth >= max_hops {
                            let mut truncated = next;
                            for tail in &rest_components[idx + 1..] {
                                truncated.push(tail.as_os_str());
                            }
                            return (truncated, true);
                        }
                        if let Ok(link_target) = fs::read_link(&next) {
                            let link_target = strip_windows_verbatim_prefix(&link_target);
                            let mut expanded = if is_absolute_or_drive(&link_target) {
                                link_target
                            } else {
                                current.join(link_target)
                            };
                            for tail in &rest_components[idx + 1..] {
                                expanded.push(tail.as_os_str());
                            }
                            return walk_path_inner(&expanded, depth + 1, max_hops);
                        }
                        current = next;
                    }
                    Ok(_) => {
                        current = realpath_existing(&next).unwrap_or(next);
                    }
                    Err(_) => {
                        current = next;
                    }
                }
            }
            Component::Prefix(_) | Component::RootDir => {}
        }
    }

    (strip_windows_verbatim_prefix(&current), false)
}

pub fn walk_symlink_dual(path: &Path, max_hops: usize) -> DualPathForms {
    let normalized = normalize_lexical(path);
    let (target, target_exceeded) = walk_path_inner(&normalized, 0, max_hops);

    let (namespace, parent_exceeded) = match (normalized.parent(), normalized.file_name()) {
        (Some(parent), Some(base)) if !parent.as_os_str().is_empty() => {
            let (walked_parent, exceeded) = walk_path_inner(parent, 0, max_hops);
            let entry = walked_parent.join(base);
            let is_link = fs::symlink_metadata(&entry)
                .map(|m| is_reparse_link(&entry, &m))
                .unwrap_or(false);
            if is_link {
                (entry, exceeded)
            } else {
                (target.clone(), exceeded)
            }
        }
        _ => (target.clone(), false),
    };

    DualPathForms {
        target,
        namespace,
        hop_limit_exceeded: target_exceeded || parent_exceeded,
    }
}

pub fn canonicalize_against_root(root: &Path, path: &Path) -> PathBuf {
    let abs = resolve_against_root(root, path);
    walk_symlink_dual(&abs, MAX_SYMLINK_HOPS).target
}

pub fn canonicalize_entry_against_root(root: &Path, path: &Path) -> PathBuf {
    let abs = resolve_against_root(root, path);
    walk_symlink_dual(&abs, MAX_SYMLINK_HOPS).namespace
}

fn normalized_components(path: &Path, case_insensitive: bool) -> Vec<String> {
    let posix = to_posix_string(&normalize_lexical(path));
    let trimmed = posix.trim_end_matches('/');
    if trimmed.is_empty() {
        return vec!["/".to_string()];
    }
    let mut parts = Vec::new();
    if trimmed.starts_with("//") {
        parts.push("//".to_string());
    } else if trimmed.starts_with('/') {
        parts.push("/".to_string());
    }
    for segment in trimmed.split('/').filter(|s| !s.is_empty()) {
        parts.push(fold_string(segment, case_insensitive));
    }
    parts
}

pub fn path_is_contained(root: &Path, candidate: &Path, case_insensitive: bool) -> bool {
    let root_parts = normalized_components(root, case_insensitive);
    let cand_parts = normalized_components(candidate, case_insensitive);
    if cand_parts.len() < root_parts.len() {
        return false;
    }
    cand_parts[..root_parts.len()] == root_parts[..]
}

pub fn paths_equal(a: &Path, b: &Path, case_insensitive: bool) -> bool {
    normalized_components(a, case_insensitive) == normalized_components(b, case_insensitive)
}

fn resolve_against_roots(path: &Path, roots: &[PathBuf]) -> PathBuf {
    if is_absolute_or_drive(path) {
        normalize_lexical(path)
    } else if let Some(primary) = roots.first() {
        resolve_against_root(primary, path)
    } else {
        normalize_lexical(path)
    }
}

fn canonical_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots
        .iter()
        .map(|root| walk_symlink_dual(root, MAX_SYMLINK_HOPS).target)
        .collect()
}

pub fn is_inside_roots(path: &Path, roots: &[PathBuf]) -> bool {
    if roots.is_empty() {
        return false;
    }
    let abs = resolve_against_roots(path, roots);
    let forms = walk_symlink_dual(&abs, MAX_SYMLINK_HOPS);
    if forms.hop_limit_exceeded {
        return false;
    }
    let canon_roots = canonical_roots(roots);
    let fold = folds_case();
    let target_inside = canon_roots
        .iter()
        .any(|root| path_is_contained(root, &forms.target, fold));
    let namespace_inside = canon_roots
        .iter()
        .any(|root| path_is_contained(root, &forms.namespace, fold));
    target_inside && namespace_inside
}

pub fn is_entry_inside_roots(path: &Path, roots: &[PathBuf]) -> bool {
    if roots.is_empty() {
        return false;
    }
    let abs = resolve_against_roots(path, roots);
    let forms = walk_symlink_dual(&abs, MAX_SYMLINK_HOPS);
    if forms.hop_limit_exceeded {
        return false;
    }
    let canon_roots = canonical_roots(roots);
    let fold = folds_case();
    if forms.namespace != forms.target {
        return canon_roots
            .iter()
            .any(|root| path_is_contained(root, &forms.namespace, fold));
    }
    canon_roots
        .iter()
        .any(|root| path_is_contained(root, &forms.target, fold))
}

fn match_candidates(path: &Path, roots: &[PathBuf]) -> Vec<PathBuf> {
    let lexical = resolve_against_roots(path, roots);
    let forms = walk_symlink_dual(&lexical, MAX_SYMLINK_HOPS);
    let mut out = Vec::with_capacity(6);
    for form in [lexical, forms.target, forms.namespace] {
        if let Some(short) = windows_short_path(&form) {
            out.push(short);
        }
        out.push(form);
    }
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(to_posix_string(p)));
    out
}

fn has_glob_meta(pattern: &str) -> bool {
    pattern.contains('*') || pattern.contains('?') || pattern.contains('[') || pattern.contains('{')
}

fn covers(denial_base: &str, is_tree: bool, candidate: &str) -> bool {
    let base = denial_base.trim_end_matches('/');
    let cand = candidate.trim_end_matches('/');
    if cand == base {
        return true;
    }
    is_tree && cand.starts_with(&format!("{base}/"))
}

fn denial_bases(pattern_base: &str, roots: &[PathBuf], case_insensitive: bool) -> Vec<String> {
    let raw_path = Path::new(pattern_base);
    let mut raw_forms = Vec::new();

    if is_absolute_or_drive(raw_path) || roots.is_empty() {
        let lexical = normalize_lexical(raw_path);
        let walked = walk_symlink_dual(&lexical, MAX_SYMLINK_HOPS).target;
        raw_forms.push(lexical);
        raw_forms.push(walked);
    } else {
        for root in roots {
            let lexical = resolve_against_root(root, raw_path);
            let walked = walk_symlink_dual(&lexical, MAX_SYMLINK_HOPS).target;
            raw_forms.push(lexical);
            raw_forms.push(walked);
        }
    }

    let mut expanded = Vec::new();
    for form in raw_forms {
        if let Some(short) = windows_short_path(&form) {
            expanded.push(short);
        }
        expanded.push(form);
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for form in expanded {
        let folded = fold_string(&to_posix_string(&form), case_insensitive);
        if seen.insert(folded.clone()) {
            out.push(folded);
        }
    }
    out
}

pub fn match_path_denial(pattern: &str, path: &Path, roots: &[PathBuf]) -> bool {
    match_path_denial_with_case(pattern, path, roots, folds_case())
}

pub(crate) fn match_path_denial_with_case(
    pattern: &str,
    path: &Path,
    roots: &[PathBuf],
    case_insensitive: bool,
) -> bool {
    let normalized_pattern = pattern.trim().replace('\\', "/");
    if normalized_pattern.is_empty() {
        return false;
    }

    let candidates: Vec<String> = match_candidates(path, roots)
        .into_iter()
        .map(|p| fold_string(&to_posix_string(&p), case_insensitive))
        .collect();

    let is_tree = normalized_pattern.ends_with("/**");
    let base = if is_tree {
        &normalized_pattern[..normalized_pattern.len() - 3]
    } else {
        normalized_pattern.as_str()
    };

    if has_glob_meta(base) {
        let mut patterns_to_try = vec![normalized_pattern.clone()];
        let is_abs_pattern = is_absolute_or_drive(Path::new(&normalized_pattern))
            || normalized_pattern.starts_with('/');
        if !is_abs_pattern && !normalized_pattern.starts_with("**/") {
            for root in roots {
                let canon_root = walk_symlink_dual(root, MAX_SYMLINK_HOPS).target;
                for root_form in [root.clone(), canon_root] {
                    let root_posix = to_posix_string(&root_form);
                    let trimmed = root_posix.trim_end_matches('/');
                    patterns_to_try.push(format!("{trimmed}/{normalized_pattern}"));
                    if let Some(short_root) = windows_short_path(&root_form) {
                        let short_posix = to_posix_string(&short_root);
                        let short_trimmed = short_posix.trim_end_matches('/');
                        patterns_to_try.push(format!("{short_trimmed}/{normalized_pattern}"));
                    }
                }
            }
        }

        for pat in patterns_to_try {
            let folded_pat = fold_string(&pat, case_insensitive);
            let Ok(glob) = GlobBuilder::new(&folded_pat)
                .case_insensitive(case_insensitive)
                .build()
            else {
                // Fail closed on malformed glob syntax.
                return true;
            };
            let matcher = glob.compile_matcher();
            if candidates.iter().any(|cand| matcher.is_match(cand)) {
                return true;
            }
        }
        return false;
    }

    let bases = denial_bases(base, roots, case_insensitive);
    for cand in &candidates {
        if bases.iter().any(|b| covers(b, is_tree, cand)) {
            return true;
        }
        if roots.is_empty() && !is_absolute_or_drive(Path::new(base)) {
            let folded_base = fold_string(base.trim_matches('/'), case_insensitive);
            if cand == &folded_base
                || cand.ends_with(&format!("/{folded_base}"))
                || (is_tree && cand.contains(&format!("/{folded_base}/")))
            {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn create_file_symlink(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(target, link).is_ok()
        }
    }

    fn create_dir_symlink(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_dir(target, link).is_ok()
        }
    }

    #[test]
    fn multi_root_boundary_prevents_prefix_collision_and_allows_authorized_roots() {
        let root_a = TempDir::new().unwrap();
        let root_b = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();

        let file_a = root_a.path().join("src").join("main.rs");
        fs::create_dir_all(file_a.parent().unwrap()).unwrap();
        fs::write(&file_a, "fn main() {}").unwrap();

        let file_b = root_b.path().join("lib.rs");
        fs::write(&file_b, "pub fn hi() {}").unwrap();

        let outside_file = outside.path().join("secret.txt");
        fs::write(&outside_file, "secret").unwrap();

        let roots = vec![root_a.path().to_path_buf(), root_b.path().to_path_buf()];

        assert!(is_inside_roots(&file_a, &roots));
        assert!(is_inside_roots(&file_b, &roots));
        assert!(is_inside_roots(Path::new("src/main.rs"), &roots));
        assert!(!is_inside_roots(&outside_file, &roots));
        assert!(!is_inside_roots(Path::new("../outside.txt"), &roots));
        assert!(!is_inside_roots(&file_a, &[]));

        let sibling_prefix =
            PathBuf::from(format!("{}-evil", root_a.path().display())).join("a.rs");
        assert!(!is_inside_roots(&sibling_prefix, &roots));
    }

    #[test]
    fn dual_form_symlink_blocks_escape_dangling_and_outside_overwrite() {
        let workspace = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let root_b = TempDir::new().unwrap();

        let outside_secret = outside.path().join("secret.txt");
        fs::write(&outside_secret, "top-secret").unwrap();

        let inside_file = workspace.path().join("inside.txt");
        fs::write(&inside_file, "ok").unwrap();

        let root_b_file = root_b.path().join("shared.rs");
        fs::write(&root_b_file, "pub const X: i32 = 1;").unwrap();

        let escape_link = workspace.path().join("escape.txt");
        if !create_file_symlink(&outside_secret, &escape_link) {
            // Windows without Developer Mode / SeCreateSymbolicLinkPrivilege skips symlink creation.
            return;
        }

        let dangling_target = outside.path().join("does-not-exist-yet.txt");
        let dangling_link = workspace.path().join("dangling.txt");
        assert!(create_file_symlink(&dangling_target, &dangling_link));

        let overwrite_link = outside.path().join("points-inside.txt");
        assert!(create_file_symlink(&inside_file, &overwrite_link));

        let cross_root_link = workspace.path().join("to-root-b.rs");
        assert!(create_file_symlink(&root_b_file, &cross_root_link));

        let single_root = vec![workspace.path().to_path_buf()];
        let multi_roots = vec![workspace.path().to_path_buf(), root_b.path().to_path_buf()];

        // Escape symlink: namespace is inside, target is outside -> MUST be rejected by is_inside_roots.
        let escape_forms = walk_symlink_dual(&escape_link, MAX_SYMLINK_HOPS);
        assert_ne!(escape_forms.target, escape_forms.namespace);
        assert!(!is_inside_roots(&escape_link, &single_root));
        // Removing the symlink entry itself is allowed because namespace is inside workspace.
        assert!(is_entry_inside_roots(&escape_link, &single_root));

        // Dangling symlink pointing outside: MUST be rejected by is_inside_roots.
        assert!(!is_inside_roots(&dangling_link, &single_root));

        // Outside symlink pointing inside: target is inside, namespace is outside -> MUST be rejected!
        let overwrite_forms = walk_symlink_dual(&overwrite_link, MAX_SYMLINK_HOPS);
        assert_ne!(overwrite_forms.target, overwrite_forms.namespace);
        assert!(!is_inside_roots(&overwrite_link, &single_root));
        assert!(!is_entry_inside_roots(&overwrite_link, &single_root));

        // Cross-root symlink: namespace in root A, target in authorized root B -> allowed in multi-root!
        assert!(!is_inside_roots(&cross_root_link, &single_root));
        assert!(is_inside_roots(&cross_root_link, &multi_roots));

        // Symlink loop fails closed when hop limit is exceeded.
        let loop_a = workspace.path().join("loop_a");
        let loop_b = workspace.path().join("loop_b");
        if create_dir_symlink(&loop_b, &loop_a) && create_dir_symlink(&loop_a, &loop_b) {
            let loop_forms = walk_symlink_dual(&loop_a.join("file.txt"), 8);
            assert!(loop_forms.hop_limit_exceeded);
            assert!(!is_inside_roots(&loop_a.join("file.txt"), &single_root));
        }
    }

    #[test]
    fn match_path_denial_supports_globs_trees_case_folding_and_windows_short_paths() {
        let workspace = TempDir::new().unwrap();
        let roots = vec![workspace.path().to_path_buf()];

        let env_file = workspace.path().join(".env.local");
        fs::write(&env_file, "SECRET=1").unwrap();

        let nested_pem = workspace.path().join("certs").join("prod.pem");
        fs::create_dir_all(nested_pem.parent().unwrap()).unwrap();
        fs::write(&nested_pem, "KEY").unwrap();

        let long_secret_dir = workspace.path().join("Very Long Secret Directory Name");
        fs::create_dir_all(&long_secret_dir).unwrap();
        let long_secret_file = long_secret_dir.join("production-credentials.env");
        fs::write(&long_secret_file, "TOKEN=abc").unwrap();

        assert!(match_path_denial("**/.env*", &env_file, &roots));
        assert!(match_path_denial("**/*.pem", &nested_pem, &roots));
        assert!(match_path_denial("certs/**", &nested_pem, &roots));
        assert!(!match_path_denial(
            "**/.env*",
            &workspace.path().join("src").join("main.rs"),
            &roots
        ));

        let upper_env = workspace.path().join(".ENV.PRODUCTION");
        assert!(match_path_denial_with_case(
            "**/.env*", &upper_env, &roots, true
        ));
        assert!(!match_path_denial_with_case(
            "**/.env*", &upper_env, &roots, false
        ));

        #[cfg(windows)]
        {
            let short = windows_short_path(&long_secret_file)
                .expect("GetShortPathNameW should succeed on existing file");
            assert!(match_path_denial(
                "Very Long Secret Directory Name/**",
                &short,
                &roots
            ));
            assert!(match_path_denial("**/*.env", &short, &roots));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_ntfs_junction_exercises_dual_form_escape_dangling_and_overwrite() {
        use std::process::Command;

        fn create_junction(target: &Path, link: &Path) {
            let output = Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    &link.to_string_lossy(),
                    &target.to_string_lossy(),
                ])
                .output()
                .expect("mklink /J should execute");
            assert!(
                output.status.success(),
                "mklink /J failed for {}: {}",
                link.display(),
                String::from_utf8_lossy(&output.stderr)
            );
        }

        let workspace = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let root_b = TempDir::new().unwrap();

        let outside_dir = outside.path().join("secret_dir");
        fs::create_dir_all(&outside_dir).unwrap();
        fs::write(outside_dir.join("key.txt"), "top-secret").unwrap();

        let inside_dir = workspace.path().join("inside_dir");
        fs::create_dir_all(&inside_dir).unwrap();
        fs::write(inside_dir.join("ok.txt"), "ok").unwrap();

        let root_b_dir = root_b.path().join("shared_dir");
        fs::create_dir_all(&root_b_dir).unwrap();
        fs::write(root_b_dir.join("mod.rs"), "pub fn ok() {}").unwrap();

        // 1. Escape junction inside workspace pointing to outside dir.
        let escape_junc = workspace.path().join("escape_junc");
        create_junction(&outside_dir, &escape_junc);

        // 2. Dangling junction inside workspace pointing to non-existent outside dir.
        let dangling_target = outside.path().join("missing_dir");
        let dangling_junc = workspace.path().join("dangling_junc");
        create_junction(&dangling_target, &dangling_junc);

        // 3. Outside junction pointing inside workspace (overwrite protection).
        let overwrite_junc = outside.path().join("points_inside_junc");
        create_junction(&inside_dir, &overwrite_junc);

        // 4. Cross-root junction from root A to authorized root B.
        let cross_junc = workspace.path().join("to_root_b");
        create_junction(&root_b_dir, &cross_junc);

        let single_root = vec![workspace.path().to_path_buf()];
        let multi_roots = vec![workspace.path().to_path_buf(), root_b.path().to_path_buf()];

        let escape_forms = walk_symlink_dual(&escape_junc, MAX_SYMLINK_HOPS);
        assert_ne!(escape_forms.target, escape_forms.namespace);
        assert!(!is_inside_roots(&escape_junc, &single_root));
        assert!(!is_inside_roots(&escape_junc.join("key.txt"), &single_root));
        assert!(is_entry_inside_roots(&escape_junc, &single_root));

        assert!(!is_inside_roots(&dangling_junc, &single_root));
        assert!(!is_inside_roots(
            &dangling_junc.join("future.txt"),
            &single_root
        ));

        let overwrite_forms = walk_symlink_dual(&overwrite_junc, MAX_SYMLINK_HOPS);
        assert_ne!(overwrite_forms.target, overwrite_forms.namespace);
        assert!(!is_inside_roots(&overwrite_junc, &single_root));
        assert!(!is_entry_inside_roots(&overwrite_junc, &single_root));

        assert!(!is_inside_roots(&cross_junc.join("mod.rs"), &single_root));
        assert!(is_inside_roots(&cross_junc.join("mod.rs"), &multi_roots));
        assert!(is_inside_roots(&cross_junc, &multi_roots));

        // 5. Junction loop fails closed when hop limit is exceeded.
        let loop_a = workspace.path().join("jloop_a");
        let loop_b = workspace.path().join("jloop_b");
        create_junction(&loop_b, &loop_a);
        create_junction(&loop_a, &loop_b);
        let loop_forms = walk_symlink_dual(&loop_a.join("file.txt"), 8);
        assert!(loop_forms.hop_limit_exceeded);
        assert!(!is_inside_roots(&loop_a.join("file.txt"), &single_root));
    }
}

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::browser::types::BrowserKind;

const BROWSER_DETECT_CACHE_TTL: Duration = Duration::from_secs(60);

struct CachedBrowserDetection {
    detected: Option<(BrowserKind, PathBuf)>,
    checked_at: Instant,
}

static AUTO_DETECT_CACHE: LazyLock<Mutex<Option<CachedBrowserDetection>>> =
    LazyLock::new(|| Mutex::new(None));

#[cfg(test)]
pub(crate) fn clear_browser_detect_cache() {
    if let Ok(mut guard) = AUTO_DETECT_CACHE.lock() {
        *guard = None;
    }
}

pub fn install_hint_for_platform() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "Install Microsoft Edge, Google Chrome, or Brave, or configure a custom Chromium binary path in Settings → Browser."
    }
    #[cfg(target_os = "macos")]
    {
        "Install Google Chrome, Microsoft Edge, Brave, or Chromium in /Applications, or set a custom binary path in Settings → Browser."
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        "Install google-chrome, microsoft-edge, brave-browser, or chromium, or set a custom binary path in Settings → Browser."
    }
}

pub fn detect_chromium_browser(custom_override: Option<&str>) -> Option<(BrowserKind, PathBuf)> {
    if let Some(custom) = custom_override.map(str::trim).filter(|s| !s.is_empty()) {
        let path = PathBuf::from(custom);
        return path.is_file().then_some((BrowserKind::Custom, path));
    }

    if let Ok(guard) = AUTO_DETECT_CACHE.lock() {
        if let Some(entry) = guard.as_ref() {
            if entry.checked_at.elapsed() < BROWSER_DETECT_CACHE_TTL {
                return entry.detected.clone();
            }
        }
    }

    let detected = probe_default_chromium_browser();
    if let Ok(mut guard) = AUTO_DETECT_CACHE.lock() {
        *guard = Some(CachedBrowserDetection {
            detected: detected.clone(),
            checked_at: Instant::now(),
        });
    }
    detected
}

fn probe_default_chromium_browser() -> Option<(BrowserKind, PathBuf)> {
    for (kind, path) in standard_candidate_paths() {
        if path.is_file() {
            return Some((kind, path));
        }
    }

    for (kind, bin_name) in path_binary_candidates() {
        if let Some(found) = find_in_path(bin_name) {
            return Some((*kind, found));
        }
    }

    None
}

#[cfg(target_os = "windows")]
fn standard_candidate_paths() -> Vec<(BrowserKind, PathBuf)> {
    let mut out = Vec::new();
    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let program_files_x86 = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from);
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);

    let roots: Vec<PathBuf> = [program_files_x86, program_files, local_app_data]
        .into_iter()
        .flatten()
        .collect();

    let suffixes: &[(BrowserKind, &[&str])] = &[
        (
            BrowserKind::Edge,
            &["Microsoft", "Edge", "Application", "msedge.exe"],
        ),
        (
            BrowserKind::Chrome,
            &["Google", "Chrome", "Application", "chrome.exe"],
        ),
        (
            BrowserKind::Brave,
            &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"],
        ),
        (
            BrowserKind::Chromium,
            &["Chromium", "Application", "chrome.exe"],
        ),
    ];

    for (kind, segs) in suffixes {
        for root in &roots {
            let mut p = root.clone();
            for seg in *segs {
                p.push(seg);
            }
            out.push((*kind, p));
        }
    }

    out
}

#[cfg(target_os = "macos")]
fn standard_candidate_paths() -> Vec<(BrowserKind, PathBuf)> {
    vec![
        (
            BrowserKind::Chrome,
            PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
        ),
        (
            BrowserKind::Edge,
            PathBuf::from("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
        ),
        (
            BrowserKind::Brave,
            PathBuf::from("/Applications/Brave Browser.app/Contents/MacOS/Brave Browser"),
        ),
        (
            BrowserKind::Chromium,
            PathBuf::from("/Applications/Chromium.app/Contents/MacOS/Chromium"),
        ),
    ]
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn standard_candidate_paths() -> Vec<(BrowserKind, PathBuf)> {
    vec![
        (BrowserKind::Chrome, PathBuf::from("/usr/bin/google-chrome")),
        (
            BrowserKind::Chrome,
            PathBuf::from("/usr/bin/google-chrome-stable"),
        ),
        (BrowserKind::Edge, PathBuf::from("/usr/bin/microsoft-edge")),
        (
            BrowserKind::Edge,
            PathBuf::from("/usr/bin/microsoft-edge-stable"),
        ),
        (BrowserKind::Brave, PathBuf::from("/usr/bin/brave-browser")),
        (BrowserKind::Chromium, PathBuf::from("/usr/bin/chromium")),
        (
            BrowserKind::Chromium,
            PathBuf::from("/usr/bin/chromium-browser"),
        ),
    ]
}

fn path_binary_candidates() -> &'static [(BrowserKind, &'static str)] {
    #[cfg(target_os = "windows")]
    {
        &[
            (BrowserKind::Edge, "msedge"),
            (BrowserKind::Chrome, "chrome"),
            (BrowserKind::Brave, "brave"),
        ]
    }
    #[cfg(not(target_os = "windows"))]
    {
        &[
            (BrowserKind::Chrome, "google-chrome"),
            (BrowserKind::Chrome, "google-chrome-stable"),
            (BrowserKind::Edge, "microsoft-edge"),
            (BrowserKind::Brave, "brave-browser"),
            (BrowserKind::Chromium, "chromium"),
            (BrowserKind::Chromium, "chromium-browser"),
        ]
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let variants = [format!("{name}.exe"), name.to_string()];
    #[cfg(not(windows))]
    let variants = [name.to_string()];

    let path_os = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_os) {
        for variant in &variants {
            let candidate = dir.join(variant);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

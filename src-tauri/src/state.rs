use std::path::PathBuf;
use std::sync::Arc;

use seri_storage::artifacts::ArtifactStore;
use seri_storage::db::Database;
use seri_storage::secrets::{OsKeychainStore, SecretStore};
use seri_storage::StorageError;
use tauri::http::{header, Response, StatusCode};
use tauri::Manager;

pub const SERI_DATA_DIR_ENV: &str = "SERI_DATA_DIR";

pub struct AppState {
    pub db: Database,
    pub artifacts: ArtifactStore,
    pub secrets: Arc<dyn SecretStore>,
    pub data_dir: PathBuf,
}

impl AppState {
    pub fn init(data_dir: PathBuf) -> Result<Self, StorageError> {
        let db = Database::open(&data_dir.join("seri.db"))?;
        let artifacts = ArtifactStore::new(data_dir.join("artifacts"));
        let secrets: Arc<dyn SecretStore> = Arc::new(OsKeychainStore::new());
        Ok(Self {
            db,
            artifacts,
            secrets,
            data_dir,
        })
    }
}

pub fn resolve_data_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    if let Some(raw) = std::env::var_os(SERI_DATA_DIR_ENV) {
        if let Some(trimmed) = raw.to_str().map(str::trim) {
            if !trimmed.is_empty() {
                return Ok(PathBuf::from(trimmed));
            }
        } else if !raw.is_empty() {
            return Ok(PathBuf::from(raw));
        }
    }

    app.path()
        .app_data_dir()
        .map_err(|err| format!("failed to resolve app data dir: {err}"))
}

pub fn parse_artifact_uri(uri: &str) -> Option<(&str, &str)> {
    let without_fragment = uri.split('#').next()?;
    let without_query = without_fragment.split('?').next()?;

    let remainder = without_query
        .strip_prefix("seri-artifact://")
        .map(|rest| rest.strip_prefix("localhost/").unwrap_or(rest))
        .or_else(|| without_query.strip_prefix("http://seri-artifact.localhost/"))
        .or_else(|| without_query.strip_prefix("https://seri-artifact.localhost/"))?;

    let mut parts = remainder.split('/');
    let session_id = parts.next()?;
    let sha256 = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    if !is_safe_uri_segment(session_id) || !is_safe_uri_segment(sha256) {
        return None;
    }

    Some((session_id, sha256))
}

fn is_safe_uri_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains('%')
        && !segment.contains('\\')
        && !segment.bytes().any(|b| b.is_ascii_whitespace())
}

pub fn handle_artifact_request(state: &AppState, uri: &str) -> Response<Vec<u8>> {
    let Some((session_id, sha256)) = parse_artifact_uri(uri) else {
        return text_response(StatusCode::BAD_REQUEST, "invalid artifact URI");
    };

    match state.artifacts.read_artifact(&state.db, session_id, sha256) {
        Ok((mime, bytes)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
            .body(bytes)
            .unwrap_or_else(|_| {
                text_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "failed to build artifact response",
                )
            }),
        Err(StorageError::InvalidArtifactPath(_)) => {
            text_response(StatusCode::BAD_REQUEST, "invalid artifact path")
        }
        Err(StorageError::NotFound(_)) => {
            text_response(StatusCode::NOT_FOUND, "artifact not found")
        }
        Err(_) => text_response(StatusCode::INTERNAL_SERVER_ERROR, "failed to read artifact"),
    }
}

fn text_response(status: StatusCode, body: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(body.as_bytes().to_vec())
        .expect("static text response builds")
}

#[cfg(test)]
mod tests {
    use super::*;
    use seri_storage::models::{CreateSessionInput, GENERAL_PROJECT_ID};
    use tempfile::tempdir;

    #[test]
    fn parse_artifact_uri_handles_unix_windows_and_rejects_malformed_uris() {
        let sha = "a".repeat(64);

        let unix = format!("seri-artifact://session-1/{sha}");
        assert_eq!(parse_artifact_uri(&unix), Some(("session-1", sha.as_str())));

        let win_custom = format!("seri-artifact://localhost/session-1/{sha}");
        assert_eq!(
            parse_artifact_uri(&win_custom),
            Some(("session-1", sha.as_str()))
        );

        let win_http = format!("http://seri-artifact.localhost/session-1/{sha}?v=1#top");
        assert_eq!(
            parse_artifact_uri(&win_http),
            Some(("session-1", sha.as_str()))
        );

        let win_https = format!("https://seri-artifact.localhost/session-1/{sha}");
        assert_eq!(
            parse_artifact_uri(&win_https),
            Some(("session-1", sha.as_str()))
        );

        let invalid_uris = [
            "http://example.com/session-1/abcd",
            "seri-artifact://only-one-segment",
            "seri-artifact://localhost/only-one-segment",
            "seri-artifact://session-1/sha/extra",
            "seri-artifact://../etc/passwd",
            "seri-artifact://localhost/../etc/passwd",
            "seri-artifact://session-1/%2e%2e",
            "seri-artifact://session-1/abc\\def",
            "seri-artifact:///",
            "",
        ];

        for invalid in invalid_uris {
            assert_eq!(
                parse_artifact_uri(invalid),
                None,
                "expected None for '{invalid}'"
            );
        }
    }

    #[test]
    fn handle_artifact_request_serves_200_400_and_404_appropriately() {
        let dir = tempdir().unwrap();
        let state = AppState::init(dir.path().to_path_buf()).unwrap();

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Protocol test".to_string()),
            })
            .unwrap();

        let payload = b"hello binary artifact";
        let record = state
            .artifacts
            .store_bytes(&state.db, &session.id, "image/png", payload)
            .unwrap();

        let unix_resp = handle_artifact_request(
            &state,
            &format!("seri-artifact://{}/{}", session.id, record.sha256),
        );
        assert_eq!(unix_resp.status(), StatusCode::OK);
        assert_eq!(
            unix_resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/png"
        );
        assert_eq!(unix_resp.body(), payload);

        let win_resp = handle_artifact_request(
            &state,
            &format!("seri-artifact://localhost/{}/{}", session.id, record.sha256),
        );
        assert_eq!(win_resp.status(), StatusCode::OK);
        assert_eq!(win_resp.body(), payload);

        let bad_resp = handle_artifact_request(&state, "seri-artifact://localhost/../etc/passwd");
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

        let bad_sha_resp =
            handle_artifact_request(&state, &format!("seri-artifact://{}/not-a-sha", session.id));
        assert_eq!(bad_sha_resp.status(), StatusCode::BAD_REQUEST);

        let missing_resp = handle_artifact_request(
            &state,
            &format!("seri-artifact://{}/{}", session.id, "0".repeat(64)),
        );
        assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);
    }
}

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::multipart::{Form, Part};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_storage::secrets::{SecretKey, SecretStore};
use tokio::sync::Mutex;

use crate::error::SyncError;
use crate::transport::{BoxFuture, SyncTransport};

use super::{validate_relative_key, SyncTransportCredentials, SYNC_TRANSPORT_CRED_ID};

const DEFAULT_DRIVE_API_BASE: &str = "https://www.googleapis.com";
const DEFAULT_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const TOKEN_REFRESH_SKEW_MS: i64 = 60_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDriveConfig {
    #[serde(default)]
    pub account_email: Option<String>,
    #[serde(default)]
    pub api_base_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDriveSecret {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub token_url: Option<String>,
}

/// Zero-knowledge encrypted object store backed by Google Drive's private hidden `appDataFolder`.
/// Users never see raw `.seg.enc` files cluttering their Drive, and Google cannot read ciphertext.
#[derive(Clone)]
pub struct GoogleDriveTransport {
    client: Client,
    api_base: String,
    secrets: Arc<dyn SecretStore>,
    token_state: Arc<Mutex<GoogleDriveSecret>>,
    id_cache: Arc<Mutex<HashMap<String, String>>>,
}

impl GoogleDriveTransport {
    pub fn new(
        client: Client,
        config: GoogleDriveConfig,
        secret: GoogleDriveSecret,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, SyncError> {
        if secret.access_token.trim().is_empty()
            && secret
                .refresh_token
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            return Err(SyncError::InvalidInput(
                "Google Drive sign-in is required.".to_string(),
            ));
        }
        let api_base = config
            .api_base_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_DRIVE_API_BASE)
            .trim_end_matches('/')
            .to_string();
        Ok(Self {
            client,
            api_base,
            secrets,
            token_state: Arc::new(Mutex::new(secret)),
            id_cache: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    async fn valid_access_token(&self) -> Result<String, SyncError> {
        let mut guard = self.token_state.lock().await;
        let now = now_ms();
        let needs_refresh = guard.access_token.trim().is_empty()
            || guard
                .expires_at_ms
                .map(|exp| now + TOKEN_REFRESH_SKEW_MS >= exp)
                .unwrap_or(false);

        if !needs_refresh {
            return Ok(guard.access_token.clone());
        }

        let Some(refresh_token) = guard.refresh_token.clone().filter(|s| !s.trim().is_empty())
        else {
            if !guard.access_token.trim().is_empty() {
                return Ok(guard.access_token.clone());
            }
            return Err(SyncError::Transport(
                "Google Drive session expired. Please reconnect Google Drive in Settings -> Devices."
                    .to_string(),
            ));
        };
        let Some(client_id) = guard.client_id.clone().filter(|s| !s.trim().is_empty()) else {
            return Err(SyncError::Transport(
                "Google Drive OAuth client ID is missing for token refresh.".to_string(),
            ));
        };
        let token_url = guard
            .token_url
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_TOKEN_URL.to_string());

        let mut form_fields: Vec<(&str, String)> = vec![
            ("grant_type", "refresh_token".to_string()),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
        ];
        if let Some(cs) = guard.client_secret.clone().filter(|s| !s.trim().is_empty()) {
            form_fields.push(("client_secret", cs));
        }

        let resp = self
            .client
            .post(&token_url)
            .form(&form_fields)
            .send()
            .await
            .map_err(|err| SyncError::Transport(format!("Google token refresh failed: {err}")))?;
        if !resp.status().is_success() {
            return Err(SyncError::Transport(format!(
                "Google token refresh returned {}. Please reconnect Google Drive.",
                resp.status()
            )));
        }
        let body: Value = resp.json().await.map_err(|err| {
            SyncError::Transport(format!("Invalid Google token refresh payload: {err}"))
        })?;
        let next_access = body
            .get("access_token")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                SyncError::Transport(
                    "Google token refresh response missing access_token.".to_string(),
                )
            })?
            .to_string();
        let next_expires = body
            .get("expires_in")
            .and_then(Value::as_i64)
            .map(|secs| now_ms() + secs.saturating_mul(1_000));
        if let Some(next_refresh) = body
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            guard.refresh_token = Some(next_refresh.to_string());
        }
        guard.access_token = next_access.clone();
        guard.expires_at_ms = next_expires;

        // Best-effort persist refreshed token back to OS Keychain.
        if let Ok(key) = SecretKey::sync_transport_cred(SYNC_TRANSPORT_CRED_ID) {
            if let Ok(serialized) =
                serde_json::to_string(&SyncTransportCredentials::GoogleDrive(guard.clone()))
            {
                let _ = self.secrets.set(&key, &serialized);
            }
        }
        Ok(next_access)
    }

    async fn find_file_id(&self, key: &str) -> Result<Option<String>, SyncError> {
        if let Some(cached) = self.id_cache.lock().await.get(key).cloned() {
            return Ok(Some(cached));
        }
        let token = self.valid_access_token().await?;
        let escaped = escape_drive_query(key);
        let q = format!("'appDataFolder' in parents and name = '{escaped}' and trashed = false");
        let resp = self
            .client
            .get(format!("{}/drive/v3/files", self.api_base))
            .bearer_auth(&token)
            .query(&[
                ("spaces", "appDataFolder"),
                ("fields", "files(id,name)"),
                ("pageSize", "1"),
                ("q", q.as_str()),
            ])
            .send()
            .await
            .map_err(|err| SyncError::Transport(format!("Google Drive lookup failed: {err}")))?;
        if !resp.status().is_success() {
            return Err(SyncError::Transport(format!(
                "Google Drive lookup returned {}",
                resp.status()
            )));
        }
        let body: Value = resp.json().await.map_err(|err| {
            SyncError::Transport(format!("Google Drive lookup JSON error: {err}"))
        })?;
        let id = body
            .get("files")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|f| f.get("id"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        if let Some(ref found_id) = id {
            self.id_cache
                .lock()
                .await
                .insert(key.to_string(), found_id.clone());
        }
        Ok(id)
    }
}

impl SyncTransport for GoogleDriveTransport {
    fn put_if_absent(&self, key: String, bytes: Vec<u8>) -> BoxFuture<Result<bool, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let clean = validate_relative_key(&key)?;
            if this.find_file_id(&clean).await?.is_some() {
                return Ok(false);
            }
            let token = this.valid_access_token().await?;
            let metadata = json!({
                "name": clean,
                "parents": ["appDataFolder"],
            })
            .to_string();
            let form = Form::new()
                .part(
                    "metadata",
                    Part::text(metadata)
                        .mime_str("application/json; charset=UTF-8")
                        .map_err(|err| SyncError::Transport(err.to_string()))?,
                )
                .part(
                    "file",
                    Part::bytes(bytes)
                        .mime_str("application/octet-stream")
                        .map_err(|err| SyncError::Transport(err.to_string()))?,
                );
            let resp = this
                .client
                .post(format!("{}/upload/drive/v3/files", this.api_base))
                .bearer_auth(&token)
                .query(&[("uploadType", "multipart"), ("fields", "id,name")])
                .multipart(form)
                .send()
                .await
                .map_err(|err| {
                    SyncError::Transport(format!("Google Drive upload failed: {err}"))
                })?;
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(SyncError::Transport(format!(
                    "Google Drive upload returned {status}: {}",
                    body.chars().take(200).collect::<String>()
                )));
            }
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(id) = val.get("id").and_then(Value::as_str) {
                    this.id_cache.lock().await.insert(clean, id.to_string());
                }
            }
            Ok(true)
        })
    }

    fn list_prefix(&self, prefix: String) -> BoxFuture<Result<Vec<String>, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let clean_prefix = prefix.trim_start_matches('/').to_string();
            let token = this.valid_access_token().await?;
            let q = if clean_prefix.is_empty() {
                "'appDataFolder' in parents and trashed = false".to_string()
            } else {
                format!(
                    "'appDataFolder' in parents and name contains '{}' and trashed = false",
                    escape_drive_query(&clean_prefix)
                )
            };

            let mut results = Vec::new();
            let mut page_token: Option<String> = None;

            for _ in 0..64 {
                let mut params: Vec<(&str, String)> = vec![
                    ("spaces", "appDataFolder".to_string()),
                    ("fields", "nextPageToken,files(id,name)".to_string()),
                    ("pageSize", "1000".to_string()),
                    ("q", q.clone()),
                ];
                if let Some(pt) = &page_token {
                    params.push(("pageToken", pt.clone()));
                }
                let resp = this
                    .client
                    .get(format!("{}/drive/v3/files", this.api_base))
                    .bearer_auth(&token)
                    .query(&params)
                    .send()
                    .await
                    .map_err(|err| {
                        SyncError::Transport(format!("Google Drive list failed: {err}"))
                    })?;
                if !resp.status().is_success() {
                    return Err(SyncError::Transport(format!(
                        "Google Drive list returned {}",
                        resp.status()
                    )));
                }
                let body: Value = resp.json().await.map_err(|err| {
                    SyncError::Transport(format!("Google Drive list JSON error: {err}"))
                })?;
                if let Some(files) = body.get("files").and_then(Value::as_array) {
                    let mut cache = this.id_cache.lock().await;
                    for file in files {
                        if let (Some(id), Some(name)) = (
                            file.get("id").and_then(Value::as_str),
                            file.get("name").and_then(Value::as_str),
                        ) {
                            cache.insert(name.to_string(), id.to_string());
                            if name.starts_with(&clean_prefix) {
                                results.push(name.to_string());
                            }
                        }
                    }
                }
                let next = body
                    .get("nextPageToken")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .filter(|s| !s.is_empty());
                if next.is_some() {
                    page_token = next;
                } else {
                    break;
                }
            }

            results.sort();
            results.dedup();
            Ok(results)
        })
    }

    fn get(&self, key: String) -> BoxFuture<Result<Option<Vec<u8>>, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let clean = validate_relative_key(&key)?;
            let Some(file_id) = this.find_file_id(&clean).await? else {
                return Ok(None);
            };
            let token = this.valid_access_token().await?;
            let resp = this
                .client
                .get(format!("{}/drive/v3/files/{file_id}", this.api_base))
                .bearer_auth(&token)
                .query(&[("alt", "media")])
                .send()
                .await
                .map_err(|err| {
                    SyncError::Transport(format!("Google Drive download failed: {err}"))
                })?;
            if resp.status() == StatusCode::NOT_FOUND {
                this.id_cache.lock().await.remove(&clean);
                return Ok(None);
            }
            if !resp.status().is_success() {
                return Err(SyncError::Transport(format!(
                    "Google Drive download returned {}",
                    resp.status()
                )));
            }
            let bytes = resp.bytes().await.map_err(|err| {
                SyncError::Transport(format!("Google Drive download body error: {err}"))
            })?;
            Ok(Some(bytes.to_vec()))
        })
    }

    fn delete(&self, key: String) -> BoxFuture<Result<bool, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let clean = validate_relative_key(&key)?;
            let Some(file_id) = this.find_file_id(&clean).await? else {
                return Ok(false);
            };
            let token = this.valid_access_token().await?;
            let resp = this
                .client
                .delete(format!("{}/drive/v3/files/{file_id}", this.api_base))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|err| {
                    SyncError::Transport(format!("Google Drive delete failed: {err}"))
                })?;
            this.id_cache.lock().await.remove(&clean);
            if resp.status() == StatusCode::NOT_FOUND {
                return Ok(false);
            }
            if !resp.status().is_success() {
                return Err(SyncError::Transport(format!(
                    "Google Drive delete returned {}",
                    resp.status()
                )));
            }
            Ok(true)
        })
    }

    fn health_check(&self) -> BoxFuture<Result<(), SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let token = this.valid_access_token().await?;
            let resp = this
                .client
                .get(format!("{}/drive/v3/files", this.api_base))
                .bearer_auth(&token)
                .query(&[
                    ("spaces", "appDataFolder"),
                    ("fields", "files(id)"),
                    ("pageSize", "1"),
                ])
                .send()
                .await
                .map_err(|err| {
                    SyncError::Transport(format!("Google Drive connection check failed: {err}"))
                })?;
            if !resp.status().is_success() {
                return Err(SyncError::Transport(format!(
                    "Google Drive check returned {}. Try reconnecting Google Drive.",
                    resp.status()
                )));
            }
            Ok(())
        })
    }
}

fn escape_drive_query(input: &str) -> String {
    input.replace('\\', "\\\\").replace('\'', "\\'")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use seri_storage::secrets::MemorySecretStore;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn google_drive_transport_refreshes_expired_token_and_lists_appdata() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let refreshes = Arc::new(AtomicUsize::new(0));
        let refreshes_srv = Arc::clone(&refreshes);

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let refreshes_srv = Arc::clone(&refreshes_srv);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 32_768];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");
                    let resp = if first.starts_with("POST /token") {
                        refreshes_srv.fetch_add(1, Ordering::SeqCst);
                        let body = r#"{"access_token":"fresh-tok","expires_in":3600}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                            body.len(),
                            body
                        )
                    } else if first.starts_with("GET /drive/v3/files")
                        && req.contains("Bearer fresh-tok")
                    {
                        let body =
                            r#"{"files":[{"id":"f-1","name":"vault/v1/segments/d1/001.seg.enc"}]}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                            body.len(),
                            body
                        )
                    } else {
                        "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n".to_string()
                    };
                    let _ = socket.write_all(resp.as_bytes()).await;
                });
            }
        });

        let secrets = Arc::new(MemorySecretStore::new());
        let transport = GoogleDriveTransport::new(
            Client::new(),
            GoogleDriveConfig {
                account_email: Some("user@example.com".to_string()),
                api_base_override: Some(format!("http://{addr}")),
            },
            GoogleDriveSecret {
                access_token: "stale-tok".to_string(),
                refresh_token: Some("ref-tok".to_string()),
                expires_at_ms: Some(1), // already expired
                client_id: Some("client-123".to_string()),
                client_secret: None,
                token_url: Some(format!("http://{addr}/token")),
            },
            secrets.clone(),
        )
        .unwrap();

        let keys = transport
            .list_prefix("vault/v1/".to_string())
            .await
            .unwrap();
        assert_eq!(keys, vec!["vault/v1/segments/d1/001.seg.enc"]);
        assert_eq!(refreshes.load(Ordering::SeqCst), 1);

        // Verify refreshed token persisted to secret store.
        let cred_key = SecretKey::sync_transport_cred(SYNC_TRANSPORT_CRED_ID).unwrap();
        let persisted = secrets.get(&cred_key).unwrap().unwrap();
        assert!(persisted.contains("fresh-tok"));

        server.abort();
    }
}

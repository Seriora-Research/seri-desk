use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::SyncError;
use crate::transport::{BoxFuture, SyncTransport};

use super::s3::{extract_xml_tag_values, xml_unescape};
use super::validate_relative_key;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavTransportConfig {
    pub base_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavSecret {
    pub password: String,
}

/// WebDAV object store transport for Nextcloud, OwnCloud, Synology NAS, or self-hosted WebDAV.
#[derive(Clone)]
pub struct WebDavTransport {
    client: Client,
    base_url: Url,
    prefix: String,
    auth_header: Option<String>,
}

impl WebDavTransport {
    pub fn new(
        client: Client,
        config: WebDavTransportConfig,
        secret: WebDavSecret,
    ) -> Result<Self, SyncError> {
        let base_url = Url::parse(config.base_url.trim())
            .map_err(|err| SyncError::InvalidInput(format!("Invalid WebDAV URL: {err}")))?;
        let is_loopback = matches!(
            base_url.host_str(),
            Some("127.0.0.1") | Some("localhost") | Some("[::1]") | Some("::1")
        );
        if base_url.scheme() != "https" && !is_loopback {
            return Err(SyncError::InvalidInput(
                "WebDAV URL must use HTTPS (HTTP is only allowed for localhost).".to_string(),
            ));
        }
        let username = config.username.trim();
        let password = secret.password.trim();
        let auth_header = if !username.is_empty() || !password.is_empty() {
            Some(format!(
                "Basic {}",
                STANDARD.encode(format!("{username}:{password}"))
            ))
        } else {
            None
        };
        let prefix = config.prefix.trim().trim_matches('/').to_string();
        Ok(Self {
            client,
            base_url,
            prefix,
            auth_header,
        })
    }

    fn base_path_prefix(&self) -> String {
        let p = self.base_url.path().trim_end_matches('/');
        if self.prefix.is_empty() {
            p.to_string()
        } else {
            format!("{p}/{}", self.prefix)
        }
    }

    fn full_url_for_rel(&self, rel: &str) -> String {
        let host = match self.base_url.port() {
            Some(port) => format!("{}:{port}", self.base_url.host_str().unwrap_or("localhost")),
            None => self.base_url.host_str().unwrap_or("localhost").to_string(),
        };
        let base = self.base_path_prefix();
        if rel.is_empty() {
            format!("{}://{}{}/", self.base_url.scheme(), host, base)
        } else {
            format!("{}://{}{}/{}", self.base_url.scheme(), host, base, rel)
        }
    }

    async fn ensure_collections(&self, rel_key: &str) -> Result<(), SyncError> {
        let parts: Vec<&str> = rel_key.split('/').collect();
        if parts.len() <= 1 {
            return Ok(());
        }
        let mkcol = Method::from_bytes(b"MKCOL")
            .map_err(|err| SyncError::Transport(format!("MKCOL method error: {err}")))?;
        let mut acc = String::new();
        for dir in &parts[..parts.len() - 1] {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(dir);
            let url = format!("{}/", self.full_url_for_rel(&acc));
            let mut req = self.client.request(mkcol.clone(), &url);
            if let Some(auth) = &self.auth_header {
                req = req.header("Authorization", auth);
            }
            let resp = req
                .send()
                .await
                .map_err(|err| SyncError::Transport(format!("WebDAV MKCOL failed: {err}")))?;
            let status = resp.status();
            // 201 Created, 405 Method Not Allowed (already exists), 301/409 tolerable during parent creation.
            if !status.is_success()
                && status != StatusCode::METHOD_NOT_ALLOWED
                && status != StatusCode::MOVED_PERMANENTLY
                && status != StatusCode::CONFLICT
            {
                return Err(SyncError::Transport(format!(
                    "WebDAV MKCOL '{acc}' returned {status}"
                )));
            }
        }
        Ok(())
    }
}

impl SyncTransport for WebDavTransport {
    fn put_if_absent(&self, key: String, bytes: Vec<u8>) -> BoxFuture<Result<bool, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let clean = validate_relative_key(&key)?;
            this.ensure_collections(&clean).await?;
            let url = this.full_url_for_rel(&clean);
            let mut req = this
                .client
                .put(&url)
                .header("Content-Type", "application/octet-stream")
                .header("If-None-Match", "*")
                .body(bytes);
            if let Some(auth) = &this.auth_header {
                req = req.header("Authorization", auth);
            }
            let resp = req
                .send()
                .await
                .map_err(|err| SyncError::Transport(format!("WebDAV PUT failed: {err}")))?;
            if resp.status() == StatusCode::PRECONDITION_FAILED
                || resp.status() == StatusCode::CONFLICT
            {
                return Ok(false);
            }
            if !resp.status().is_success() {
                return Err(SyncError::Transport(format!(
                    "WebDAV PUT returned {}",
                    resp.status()
                )));
            }
            Ok(true)
        })
    }

    fn list_prefix(&self, prefix: String) -> BoxFuture<Result<Vec<String>, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let clean_prefix = prefix.trim_start_matches('/').to_string();
            let dir_part = match clean_prefix.rfind('/') {
                Some(idx) => &clean_prefix[..idx],
                None => "",
            };
            let target_url = this.full_url_for_rel(dir_part);
            let propfind = Method::from_bytes(b"PROPFIND")
                .map_err(|err| SyncError::Transport(format!("PROPFIND method error: {err}")))?;
            let mut req = this
                .client
                .request(propfind, &target_url)
                .header("Depth", "infinity")
                .header("Content-Type", "application/xml; charset=utf-8")
                .body(r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#);
            if let Some(auth) = &this.auth_header {
                req = req.header("Authorization", auth);
            }
            let resp = req
                .send()
                .await
                .map_err(|err| SyncError::Transport(format!("WebDAV PROPFIND failed: {err}")))?;
            if resp.status() == StatusCode::NOT_FOUND {
                return Ok(Vec::new());
            }
            if !resp.status().is_success() && resp.status().as_u16() != 207 {
                return Err(SyncError::Transport(format!(
                    "WebDAV PROPFIND returned {}",
                    resp.status()
                )));
            }
            let xml = resp.text().await.map_err(|err| {
                SyncError::Transport(format!("WebDAV PROPFIND body error: {err}"))
            })?;
            let base_prefix = format!("{}/", this.base_path_prefix().trim_end_matches('/'));
            let mut results = Vec::new();
            for raw_href in extract_xml_tag_values(&xml, "href") {
                let unescaped = xml_unescape(raw_href.trim());
                let path_only = Url::parse(&unescaped)
                    .map(|u| u.path().to_string())
                    .unwrap_or(unescaped);
                if path_only.ends_with('/') {
                    continue;
                }
                if let Some(rel) = path_only.strip_prefix(&base_prefix) {
                    if rel.starts_with(&clean_prefix) && !rel.is_empty() {
                        results.push(rel.to_string());
                    }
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
            let url = this.full_url_for_rel(&clean);
            let mut req = this.client.get(&url);
            if let Some(auth) = &this.auth_header {
                req = req.header("Authorization", auth);
            }
            let resp = req
                .send()
                .await
                .map_err(|err| SyncError::Transport(format!("WebDAV GET failed: {err}")))?;
            if resp.status() == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !resp.status().is_success() {
                return Err(SyncError::Transport(format!(
                    "WebDAV GET returned {}",
                    resp.status()
                )));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|err| SyncError::Transport(format!("WebDAV GET body error: {err}")))?;
            Ok(Some(bytes.to_vec()))
        })
    }

    fn delete(&self, key: String) -> BoxFuture<Result<bool, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let clean = validate_relative_key(&key)?;
            let url = this.full_url_for_rel(&clean);
            let mut req = this.client.delete(&url);
            if let Some(auth) = &this.auth_header {
                req = req.header("Authorization", auth);
            }
            let resp = req
                .send()
                .await
                .map_err(|err| SyncError::Transport(format!("WebDAV DELETE failed: {err}")))?;
            if resp.status() == StatusCode::NOT_FOUND {
                return Ok(false);
            }
            if !resp.status().is_success() {
                return Err(SyncError::Transport(format!(
                    "WebDAV DELETE returned {}",
                    resp.status()
                )));
            }
            Ok(true)
        })
    }

    fn health_check(&self) -> BoxFuture<Result<(), SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let url = this.full_url_for_rel("");
            let propfind = Method::from_bytes(b"PROPFIND")
                .map_err(|err| SyncError::Transport(format!("PROPFIND method error: {err}")))?;
            let mut req = this.client.request(propfind, &url).header("Depth", "0");
            if let Some(auth) = &this.auth_header {
                req = req.header("Authorization", auth);
            }
            let resp = req
                .send()
                .await
                .map_err(|err| SyncError::Transport(format!("WebDAV connection failed: {err}")))?;
            let status = resp.status();
            if !status.is_success() && status.as_u16() != 207 && status != StatusCode::NOT_FOUND {
                return Err(SyncError::Transport(format!(
                    "WebDAV server returned {status}. Check URL and credentials."
                )));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn webdav_transport_roundtrips_against_local_mock() {
        let store: Arc<Mutex<BTreeMap<String, Vec<u8>>>> = Arc::new(Mutex::new(BTreeMap::new()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let store_srv = Arc::clone(&store);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let store_srv = Arc::clone(&store_srv);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65_536];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let header_end = req.find("\r\n\r\n").unwrap_or(n);
                    let headers_str = &req[..header_end];
                    let body = &buf[header_end + 4..n];
                    let first_line = headers_str.lines().next().unwrap_or("");
                    let mut parts = first_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let target = parts.next().unwrap_or("/");

                    let resp = match method {
                        "MKCOL" => b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n".to_vec(),
                        "PUT" => {
                            let mut map = store_srv.lock().unwrap();
                            map.insert(target.to_string(), body.to_vec());
                            b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n".to_vec()
                        }
                        "PROPFIND" => {
                            let map = store_srv.lock().unwrap();
                            let mut xml = String::from(
                                r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">"#,
                            );
                            for k in map.keys() {
                                xml.push_str(&format!(
                                    "<d:response><d:href>{k}</d:href></d:response>"
                                ));
                            }
                            xml.push_str("</d:multistatus>");
                            format!(
                                "HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\n\r\n{}",
                                xml.len(),
                                xml
                            )
                            .into_bytes()
                        }
                        "GET" => {
                            let map = store_srv.lock().unwrap();
                            if let Some(data) = map.get(target) {
                                let mut out = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                                    data.len()
                                )
                                .into_bytes();
                                out.extend_from_slice(data);
                                out
                            } else {
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec()
                            }
                        }
                        "DELETE" => {
                            let mut map = store_srv.lock().unwrap();
                            map.remove(target);
                            b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n".to_vec()
                        }
                        _ => {
                            b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n".to_vec()
                        }
                    };
                    let _ = socket.write_all(&resp).await;
                });
            }
        });

        let transport = WebDavTransport::new(
            Client::new(),
            WebDavTransportConfig {
                base_url: format!("http://{addr}/remote.php/dav/files/user"),
                username: "user".to_string(),
                prefix: "SeriSync".to_string(),
            },
            WebDavSecret {
                password: "app-password".to_string(),
            },
        )
        .unwrap();

        transport.health_check().await.unwrap();
        assert!(transport
            .put_if_absent(
                "vault/v1/blobs/abc.blob.enc".to_string(),
                b"enc-blob".to_vec()
            )
            .await
            .unwrap());
        let listed = transport
            .list_prefix("vault/v1/".to_string())
            .await
            .unwrap();
        assert_eq!(listed, vec!["vault/v1/blobs/abc.blob.enc"]);
        assert_eq!(
            transport
                .get("vault/v1/blobs/abc.blob.enc".to_string())
                .await
                .unwrap(),
            Some(b"enc-blob".to_vec())
        );
        assert!(transport
            .delete("vault/v1/blobs/abc.blob.enc".to_string())
            .await
            .unwrap());

        server.abort();
    }
}

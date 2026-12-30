use chrono::Utc;
use hmac::{Hmac, Mac};
use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::error::SyncError;
use crate::transport::{BoxFuture, SyncTransport};

use super::validate_relative_key;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct S3TransportConfig {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    #[serde(default)]
    pub prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct S3Secret {
    pub access_key_id: String,
    pub secret_access_key: String,
}

/// Lightweight S3-compatible object store transport using AWS Signature Version 4.
/// Supports Cloudflare R2, AWS S3, Backblaze B2, and MinIO over standard HTTPS.
#[derive(Clone)]
pub struct S3CompatibleTransport {
    client: Client,
    endpoint: Url,
    bucket: String,
    region: String,
    prefix: String,
    access_key_id: String,
    secret_access_key: String,
}

impl S3CompatibleTransport {
    pub fn new(
        client: Client,
        config: S3TransportConfig,
        secret: S3Secret,
    ) -> Result<Self, SyncError> {
        let endpoint = Url::parse(config.endpoint.trim())
            .map_err(|err| SyncError::InvalidInput(format!("Invalid S3 endpoint URL: {err}")))?;
        if endpoint.scheme() != "https" && !is_loopback_host(&endpoint) {
            return Err(SyncError::InvalidInput(
                "S3 endpoint must use HTTPS (HTTP is only allowed for localhost testing)."
                    .to_string(),
            ));
        }
        let bucket = config.bucket.trim().trim_matches('/').to_string();
        if bucket.is_empty() || bucket.contains('/') {
            return Err(SyncError::InvalidInput(
                "S3 bucket name cannot be empty or contain slashes.".to_string(),
            ));
        }
        let region = {
            let r = config.region.trim();
            if r.is_empty() {
                "auto".to_string()
            } else {
                r.to_string()
            }
        };
        let access_key_id = secret.access_key_id.trim().to_string();
        let secret_access_key = secret.secret_access_key.trim().to_string();
        if access_key_id.is_empty() || secret_access_key.is_empty() {
            return Err(SyncError::InvalidInput(
                "S3 Access Key ID and Secret Access Key are required.".to_string(),
            ));
        }
        let prefix = config.prefix.trim().trim_matches('/').to_string();
        Ok(Self {
            client,
            endpoint,
            bucket,
            region,
            prefix,
            access_key_id,
            secret_access_key,
        })
    }

    fn full_key(&self, key: &str) -> Result<String, SyncError> {
        let clean = validate_relative_key(key)?;
        if self.prefix.is_empty() {
            Ok(clean)
        } else {
            Ok(format!("{}/{clean}", self.prefix))
        }
    }

    fn strip_prefix<'a>(&self, full: &'a str) -> Option<&'a str> {
        let trimmed = full.trim_start_matches('/');
        if self.prefix.is_empty() {
            Some(trimmed)
        } else {
            trimmed
                .strip_prefix(&self.prefix)
                .and_then(|rest| rest.strip_prefix('/'))
        }
    }

    fn host_header(&self) -> String {
        let host = self.endpoint.host_str().unwrap_or("localhost");
        match self.endpoint.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_string(),
        }
    }

    fn build_object_url(&self, full_key: &str) -> (String, String) {
        let base_path = self.endpoint.path().trim_end_matches('/');
        let encoded_key: String = full_key
            .split('/')
            .map(aws_uri_encode)
            .collect::<Vec<_>>()
            .join("/");
        let canonical_uri = format!(
            "{}/{}/{}",
            base_path,
            aws_uri_encode(&self.bucket),
            encoded_key
        );
        let url = format!(
            "{}://{}{}",
            self.endpoint.scheme(),
            self.host_header(),
            canonical_uri
        );
        (url, canonical_uri)
    }

    fn build_bucket_url(&self, query_params: &[(String, String)]) -> (String, String, String) {
        let base_path = self.endpoint.path().trim_end_matches('/');
        let canonical_uri = format!("{}/{}", base_path, aws_uri_encode(&self.bucket));
        let mut sorted: Vec<(String, String)> = query_params
            .iter()
            .map(|(k, v)| (aws_uri_encode(k), aws_uri_encode(v)))
            .collect();
        sorted.sort();
        let canonical_query = sorted
            .into_iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");
        let url = if canonical_query.is_empty() {
            format!(
                "{}://{}{}",
                self.endpoint.scheme(),
                self.host_header(),
                canonical_uri
            )
        } else {
            format!(
                "{}://{}{}?{}",
                self.endpoint.scheme(),
                self.host_header(),
                canonical_uri,
                canonical_query
            )
        };
        (url, canonical_uri, canonical_query)
    }

    fn sign_request(
        &self,
        method: &Method,
        canonical_uri: &str,
        canonical_query: &str,
        body: &[u8],
        extra_headers: &[(&str, &str)],
    ) -> Result<Vec<(String, String)>, SyncError> {
        let now = Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date_stamp = now.format("%Y%m%d").to_string();
        let payload_hash = hex_encode(&Sha256::digest(body));
        let host = self.host_header();

        let mut headers: Vec<(String, String)> = vec![
            ("host".to_string(), host),
            ("x-amz-content-sha256".to_string(), payload_hash.clone()),
            ("x-amz-date".to_string(), amz_date.clone()),
        ];
        for (k, v) in extra_headers {
            headers.push((k.to_ascii_lowercase(), v.trim().to_string()));
        }
        headers.sort_by(|a, b| a.0.cmp(&b.0));

        let canonical_headers = headers
            .iter()
            .map(|(k, v)| format!("{k}:{v}\n"))
            .collect::<String>();
        let signed_headers = headers
            .iter()
            .map(|(k, _)| k.as_str())
            .collect::<Vec<_>>()
            .join(";");

        let canonical_request = format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            method.as_str(),
            canonical_uri,
            canonical_query,
            canonical_headers,
            signed_headers,
            payload_hash
        );
        let canonical_request_hash = hex_encode(&Sha256::digest(canonical_request.as_bytes()));
        let credential_scope = format!("{}/{}/s3/aws4_request", date_stamp, self.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{}\n{}\n{}",
            amz_date, credential_scope, canonical_request_hash
        );

        let k_date = hmac_sha256(
            format!("AWS4{}", self.secret_access_key).as_bytes(),
            date_stamp.as_bytes(),
        )?;
        let k_region = hmac_sha256(&k_date, self.region.as_bytes())?;
        let k_service = hmac_sha256(&k_region, b"s3")?;
        let k_signing = hmac_sha256(&k_service, b"aws4_request")?;
        let signature = hex_encode(&hmac_sha256(&k_signing, string_to_sign.as_bytes())?);

        let auth_header = format!(
            "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
            self.access_key_id, credential_scope, signed_headers, signature
        );

        let mut out = vec![
            ("x-amz-date".to_string(), amz_date),
            ("x-amz-content-sha256".to_string(), payload_hash),
            ("authorization".to_string(), auth_header),
        ];
        for (k, v) in extra_headers {
            out.push(((*k).to_string(), (*v).to_string()));
        }
        Ok(out)
    }
}

impl SyncTransport for S3CompatibleTransport {
    fn put_if_absent(&self, key: String, bytes: Vec<u8>) -> BoxFuture<Result<bool, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let full = this.full_key(&key)?;
            let (url, canonical_uri) = this.build_object_url(&full);
            let headers = this.sign_request(
                &Method::PUT,
                &canonical_uri,
                "",
                &bytes,
                &[
                    ("content-type", "application/octet-stream"),
                    ("if-none-match", "*"),
                ],
            )?;
            let mut req = this.client.put(&url).body(bytes);
            for (k, v) in headers {
                req = req.header(k, v);
            }
            let resp = req
                .send()
                .await
                .map_err(|err| SyncError::Transport(format!("S3 PUT failed: {err}")))?;
            if resp.status() == StatusCode::PRECONDITION_FAILED
                || resp.status() == StatusCode::CONFLICT
            {
                return Ok(false);
            }
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(SyncError::Transport(format!(
                    "S3 PUT returned {status}: {}",
                    body.chars().take(200).collect::<String>()
                )));
            }
            Ok(true)
        })
    }

    fn list_prefix(&self, prefix: String) -> BoxFuture<Result<Vec<String>, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let clean_prefix = prefix.trim_start_matches('/');
            let full_prefix = if this.prefix.is_empty() {
                clean_prefix.to_string()
            } else if clean_prefix.is_empty() {
                format!("{}/", this.prefix)
            } else {
                format!("{}/{clean_prefix}", this.prefix)
            };

            let mut results = Vec::new();
            let mut continuation: Option<String> = None;

            for _ in 0..64 {
                let mut params = vec![
                    ("list-type".to_string(), "2".to_string()),
                    ("prefix".to_string(), full_prefix.clone()),
                ];
                if let Some(token) = &continuation {
                    params.push(("continuation-token".to_string(), token.clone()));
                }
                let (url, canonical_uri, canonical_query) = this.build_bucket_url(&params);
                let headers =
                    this.sign_request(&Method::GET, &canonical_uri, &canonical_query, b"", &[])?;
                let mut req = this.client.get(&url);
                for (k, v) in headers {
                    req = req.header(k, v);
                }
                let resp = req
                    .send()
                    .await
                    .map_err(|err| SyncError::Transport(format!("S3 LIST failed: {err}")))?;
                if !resp.status().is_success() {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    return Err(SyncError::Transport(format!(
                        "S3 LIST returned {status}: {}",
                        body.chars().take(200).collect::<String>()
                    )));
                }
                let xml = resp
                    .text()
                    .await
                    .map_err(|err| SyncError::Transport(format!("S3 LIST read failed: {err}")))?;
                for raw_key in extract_xml_tag_values(&xml, "Key") {
                    let decoded = xml_unescape(&raw_key);
                    if let Some(stripped) = this.strip_prefix(&decoded) {
                        if stripped.starts_with(clean_prefix) {
                            results.push(stripped.to_string());
                        }
                    }
                }
                let next_token = extract_xml_tag_values(&xml, "NextContinuationToken")
                    .into_iter()
                    .next()
                    .map(|t| xml_unescape(&t))
                    .filter(|t| !t.is_empty());
                if next_token.is_some() {
                    continuation = next_token;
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
            let full = this.full_key(&key)?;
            let (url, canonical_uri) = this.build_object_url(&full);
            let headers = this.sign_request(&Method::GET, &canonical_uri, "", b"", &[])?;
            let mut req = this.client.get(&url);
            for (k, v) in headers {
                req = req.header(k, v);
            }
            let resp = req
                .send()
                .await
                .map_err(|err| SyncError::Transport(format!("S3 GET failed: {err}")))?;
            if resp.status() == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(SyncError::Transport(format!(
                    "S3 GET returned {status}: {}",
                    body.chars().take(200).collect::<String>()
                )));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|err| SyncError::Transport(format!("S3 GET body failed: {err}")))?;
            Ok(Some(bytes.to_vec()))
        })
    }

    fn delete(&self, key: String) -> BoxFuture<Result<bool, SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let full = this.full_key(&key)?;
            let (url, canonical_uri) = this.build_object_url(&full);
            let headers = this.sign_request(&Method::DELETE, &canonical_uri, "", b"", &[])?;
            let mut req = this.client.delete(&url);
            for (k, v) in headers {
                req = req.header(k, v);
            }
            let resp = req
                .send()
                .await
                .map_err(|err| SyncError::Transport(format!("S3 DELETE failed: {err}")))?;
            if resp.status() == StatusCode::NOT_FOUND {
                return Ok(false);
            }
            if !resp.status().is_success() {
                let status = resp.status();
                return Err(SyncError::Transport(format!("S3 DELETE returned {status}")));
            }
            Ok(true)
        })
    }

    fn health_check(&self) -> BoxFuture<Result<(), SyncError>> {
        let this = self.clone();
        Box::pin(async move {
            let params = vec![
                ("list-type".to_string(), "2".to_string()),
                ("max-keys".to_string(), "1".to_string()),
            ];
            let (url, canonical_uri, canonical_query) = this.build_bucket_url(&params);
            let headers =
                this.sign_request(&Method::GET, &canonical_uri, &canonical_query, b"", &[])?;
            let mut req = this.client.get(&url);
            for (k, v) in headers {
                req = req.header(k, v);
            }
            let resp = req.send().await.map_err(|err| {
                SyncError::Transport(format!("S3 connection check failed: {err}"))
            })?;
            if !resp.status().is_success() {
                let status = resp.status();
                return Err(SyncError::Transport(format!(
                    "S3 bucket check returned {status}. Check endpoint, bucket, and credentials."
                )));
            }
            Ok(())
        })
    }
}

fn is_loopback_host(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some("127.0.0.1") | Some("localhost") | Some("[::1]") | Some("::1")
    )
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Result<Vec<u8>, SyncError> {
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|err| SyncError::Crypto(format!("HMAC key init failed: {err}")))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn aws_uri_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

pub(crate) fn extract_xml_tag_values(xml: &str, tag_local_name: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut rest = xml;
    while let Some(open_pos) = rest.find('<') {
        rest = &rest[open_pos + 1..];
        let Some(gt_pos) = rest.find('>') else {
            break;
        };
        let header = &rest[..gt_pos];
        rest = &rest[gt_pos + 1..];
        if header.starts_with('/') || header.starts_with('?') || header.ends_with('/') {
            continue;
        }
        let full_name = header.split_whitespace().next().unwrap_or("");
        let local_name = full_name.rsplit(':').next().unwrap_or(full_name);
        if !local_name.eq_ignore_ascii_case(tag_local_name) {
            continue;
        }
        let close_tag = format!("</{full_name}>");
        if let Some(close_pos) = rest.find(&close_tag) {
            values.push(rest[..close_pos].to_string());
            rest = &rest[close_pos + close_tag.len()..];
        }
    }
    values
}

pub(crate) fn xml_unescape(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn s3_transport_signs_and_roundtrips_against_local_mock() {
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
                    let has_sigv4 = headers_str
                        .to_ascii_lowercase()
                        .contains("authorization: aws4-hmac-sha256");

                    if !has_sigv4 {
                        let _ = socket
                            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                            .await;
                        return;
                    }

                    let (path, query) = target.split_once('?').unwrap_or((target, ""));
                    let key = path.trim_start_matches("/seri-bucket/");
                    let resp = match method {
                        "PUT" => {
                            let mut map = store_srv.lock().unwrap();
                            if map.contains_key(key) {
                                b"HTTP/1.1 412 Precondition Failed\r\nContent-Length: 0\r\n\r\n"
                                    .to_vec()
                            } else {
                                map.insert(key.to_string(), body.to_vec());
                                b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec()
                            }
                        }
                        "GET" if query.contains("list-type=2") => {
                            let map = store_srv.lock().unwrap();
                            let mut xml = String::from("<ListBucketResult>");
                            for k in map.keys() {
                                xml.push_str(&format!("<Contents><Key>{k}</Key></Contents>"));
                            }
                            xml.push_str("</ListBucketResult>");
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\n\r\n{}",
                                xml.len(),
                                xml
                            )
                            .into_bytes()
                        }
                        "GET" => {
                            let map = store_srv.lock().unwrap();
                            if let Some(data) = map.get(key) {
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
                            map.remove(key);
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

        let transport = S3CompatibleTransport::new(
            Client::new(),
            S3TransportConfig {
                endpoint: format!("http://{addr}"),
                bucket: "seri-bucket".to_string(),
                region: "auto".to_string(),
                prefix: "sync-root".to_string(),
            },
            S3Secret {
                access_key_id: "AKIA_TEST".to_string(),
                secret_access_key: "SECRET_TEST".to_string(),
            },
        )
        .unwrap();

        transport.health_check().await.unwrap();
        assert!(transport
            .put_if_absent(
                "vault/v1/segments/d1/001.seg.enc".to_string(),
                b"cipher".to_vec()
            )
            .await
            .unwrap());
        assert!(!transport
            .put_if_absent(
                "vault/v1/segments/d1/001.seg.enc".to_string(),
                b"cipher2".to_vec()
            )
            .await
            .unwrap());
        let listed = transport
            .list_prefix("vault/v1/".to_string())
            .await
            .unwrap();
        assert_eq!(listed, vec!["vault/v1/segments/d1/001.seg.enc"]);
        assert_eq!(
            transport
                .get("vault/v1/segments/d1/001.seg.enc".to_string())
                .await
                .unwrap(),
            Some(b"cipher".to_vec())
        );
        assert!(transport
            .delete("vault/v1/segments/d1/001.seg.enc".to_string())
            .await
            .unwrap());
        assert_eq!(
            transport
                .get("vault/v1/segments/d1/001.seg.enc".to_string())
                .await
                .unwrap(),
            None
        );

        server.abort();
    }
}

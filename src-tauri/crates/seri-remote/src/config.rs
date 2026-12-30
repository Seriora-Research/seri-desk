use std::net::{IpAddr, SocketAddr, UdpSocket};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::RemoteError;

pub const DEFAULT_REMOTE_PORT: u16 = 47892;
pub const REMOTE_HOST_CONFIG_SETTING_KEY: &str = "remote.companion.config";
const MAX_HOST_NAME_CHARS: usize = 64;

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum RemoteBindMode {
    #[default]
    Lan,
    Loopback,
}

impl RemoteBindMode {
    pub fn bind_ip(self) -> &'static str {
        match self {
            Self::Lan => "0.0.0.0",
            Self::Loopback => "127.0.0.1",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHostConfig {
    pub enabled: bool,
    pub bind_mode: RemoteBindMode,
    pub port: u16,
    pub host_name: String,
    #[serde(default)]
    pub public_base_url: Option<String>,
}

impl Default for RemoteHostConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            bind_mode: RemoteBindMode::Lan,
            port: DEFAULT_REMOTE_PORT,
            host_name: default_host_name(),
            public_base_url: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRemoteConfigInput {
    pub enabled: Option<bool>,
    pub bind_mode: Option<RemoteBindMode>,
    pub port: Option<u16>,
    pub host_name: Option<String>,
    /// Set to `Some("")` to clear the custom URL.
    pub public_base_url: Option<String>,
}

impl RemoteHostConfig {
    pub fn apply_update(&mut self, input: UpdateRemoteConfigInput) -> Result<(), RemoteError> {
        if let Some(enabled) = input.enabled {
            self.enabled = enabled;
        }
        if let Some(bind_mode) = input.bind_mode {
            self.bind_mode = bind_mode;
        }
        if let Some(port) = input.port {
            if port > 0 && port < 1024 {
                return Err(RemoteError::InvalidConfig(
                    "Port must be 1024 or higher.".to_string(),
                ));
            }
            self.port = port;
        }
        if let Some(name) = input.host_name {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(RemoteError::InvalidConfig(
                    "Device name cannot be empty.".to_string(),
                ));
            }
            self.host_name = trimmed.chars().take(MAX_HOST_NAME_CHARS).collect();
        }
        if let Some(raw_url) = input.public_base_url {
            self.public_base_url = normalize_public_base_url(&raw_url)?;
        }
        Ok(())
    }

    pub fn bind_addr(&self) -> Result<SocketAddr, RemoteError> {
        let addr_str = format!("{}:{}", self.bind_mode.bind_ip(), self.port);
        addr_str
            .parse::<SocketAddr>()
            .map_err(|err| RemoteError::InvalidConfig(format!("invalid bind address: {err}")))
    }
}

pub fn default_host_name() -> String {
    for var in ["COMPUTERNAME", "HOSTNAME"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.chars().take(MAX_HOST_NAME_CHARS).collect();
            }
        }
    }
    "This computer".to_string()
}

pub fn normalize_public_base_url(raw: &str) -> Result<Option<String>, RemoteError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let parsed = Url::parse(trimmed).map_err(|err| {
        RemoteError::InvalidConfig(format!("Custom address must be a valid URL: {err}"))
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(RemoteError::InvalidConfig(
            "Custom address must start with http:// or https://.".to_string(),
        ));
    }
    if parsed.host_str().is_none() {
        return Err(RemoteError::InvalidConfig(
            "Custom address must include a hostname.".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(RemoteError::InvalidConfig(
            "Custom address must not include embedded credentials.".to_string(),
        ));
    }
    let cleaned = trimmed.trim_end_matches('/').to_string();
    Ok(Some(cleaned))
}

pub fn detect_primary_lan_ipv4() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("1.1.1.1:80").ok()?;
    let addr = socket.local_addr().ok()?.ip();
    if addr.is_loopback() || addr.is_unspecified() {
        return None;
    }
    Some(addr)
}

pub fn detect_connect_urls(
    bound_port: u16,
    bind_mode: RemoteBindMode,
    public_base_url: Option<&str>,
) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(custom) = public_base_url {
        let trimmed = custom.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            urls.push(trimmed.to_string());
        }
    }
    if bind_mode == RemoteBindMode::Lan {
        if let Some(lan_ip) = detect_primary_lan_ipv4() {
            let lan_url = format!("http://{lan_ip}:{bound_port}");
            if !urls.contains(&lan_url) {
                urls.push(lan_url);
            }
        }
    }
    let local_url = format!("http://127.0.0.1:{bound_port}");
    if !urls.contains(&local_url) {
        urls.push(local_url);
    }
    urls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_public_base_url_validates_scheme_and_strips_trailing_slash() {
        assert_eq!(normalize_public_base_url("   ").unwrap(), None);
        assert_eq!(
            normalize_public_base_url("https://my-mac.tail123.ts.net/").unwrap(),
            Some("https://my-mac.tail123.ts.net".to_string())
        );
        assert!(normalize_public_base_url("ftp://example.com").is_err());
        assert!(normalize_public_base_url("https://user:pass@example.com").is_err());
    }

    #[test]
    fn detect_connect_urls_prioritizes_public_base_url() {
        let urls = detect_connect_urls(
            47892,
            RemoteBindMode::Loopback,
            Some("https://my-host.ts.net/"),
        );
        assert_eq!(urls[0], "https://my-host.ts.net");
        assert!(urls.contains(&"http://127.0.0.1:47892".to_string()));
    }
}

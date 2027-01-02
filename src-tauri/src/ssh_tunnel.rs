use std::collections::{BTreeMap, HashMap};
use std::net::TcpListener as StdTcpListener;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_core::{ProcessTreeGuard, TurnEvent};
use seri_remote::{HostHealthResponse, WsClientFrame, WsServerFrame, DEFAULT_REMOTE_PORT};
use seri_storage::secrets::SecretKey;
use specta_typescript::Number;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use uuid::Uuid;

use crate::chat::{SendChatInput, SessionTranscriptView};
use crate::state::AppState;

pub const SERI_SSH_CONFIG_PATH_ENV: &str = "SERI_SSH_CONFIG_PATH";
const TUNNEL_STARTUP_TIMEOUT: Duration = Duration::from_secs(8);
const TUNNEL_HEALTH_POLL_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SshHostOption {
    pub host_alias: String,
    #[serde(default)]
    pub hostname: Option<String>,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub ssh_port: Option<u16>,
    pub daemon_port: u16,
    pub connected: bool,
    #[serde(default)]
    pub local_tunnel_port: Option<u16>,
    pub has_daemon_token: bool,
    #[serde(default)]
    pub remote_host_name: Option<String>,
    #[serde(default)]
    #[specta(type = Option<Number>)]
    pub last_used_at_ms: Option<i64>,
    #[serde(default)]
    pub from_ssh_config: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureSshHostInput {
    pub host_alias: String,
    #[serde(default)]
    pub daemon_port: Option<u16>,
    /// Optional `seri-daemon` device token stored strictly in OS Keychain (`Some("")` clears it).
    #[serde(default)]
    pub daemon_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SshTunnelConnectionStatus {
    pub host_alias: String,
    pub connected: bool,
    pub local_port: u16,
    pub daemon_port: u16,
    #[serde(default)]
    pub remote_host_name: Option<String>,
    #[serde(default)]
    pub remote_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSshHostEntry {
    pub alias: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
}

struct ActiveSshTunnel {
    host_alias: String,
    local_port: u16,
    daemon_port: u16,
    remote_host_name: Option<String>,
    remote_version: Option<String>,
    child: Child,
    _guard: Option<ProcessTreeGuard>,
}

#[derive(Default)]
pub struct SshTunnelManager {
    tunnels: Mutex<HashMap<String, ActiveSshTunnel>>,
}

impl SshTunnelManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn status_snapshot(&self) -> HashMap<String, (u16, u16, Option<String>)> {
        let mut guard = self.tunnels.lock().await;
        let mut dead = Vec::new();
        let mut active = HashMap::new();
        for (alias, tunnel) in guard.iter_mut() {
            match tunnel.child.try_wait() {
                Ok(Some(_)) => dead.push(alias.clone()),
                _ => {
                    active.insert(
                        alias.clone(),
                        (
                            tunnel.local_port,
                            tunnel.daemon_port,
                            tunnel.remote_host_name.clone(),
                        ),
                    );
                }
            }
        }
        for alias in dead {
            guard.remove(&alias);
        }
        active
    }

    pub async fn ensure_connected(
        &self,
        host_alias: &str,
        daemon_port: u16,
    ) -> Result<SshTunnelConnectionStatus, String> {
        let alias = validate_ssh_host_alias(host_alias)?;
        if daemon_port < 1024 {
            return Err("seri-daemon port must be 1024 or higher.".to_string());
        }

        // Reuse live tunnel if already connected to the requested daemon port.
        {
            let mut guard = self.tunnels.lock().await;
            if let Some(existing) = guard.get_mut(&alias) {
                let alive = matches!(existing.child.try_wait(), Ok(None));
                if alive && existing.daemon_port == daemon_port {
                    return Ok(SshTunnelConnectionStatus {
                        host_alias: existing.host_alias.clone(),
                        connected: true,
                        local_port: existing.local_port,
                        daemon_port: existing.daemon_port,
                        remote_host_name: existing.remote_host_name.clone(),
                        remote_version: existing.remote_version.clone(),
                    });
                }
                let _ = existing.child.kill().await;
                guard.remove(&alias);
            }
        }

        let local_port = allocate_ephemeral_loopback_port()?;
        let forward_spec = format!("127.0.0.1:{local_port}:127.0.0.1:{daemon_port}");

        let mut cmd = Command::new("ssh");
        cmd.args([
            "-N",
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ServerAliveInterval=30",
            "-o",
            "ServerAliveCountMax=3",
            "-L",
            &forward_spec,
            "--",
            &alias,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .map_err(|err| format!("Failed launching ssh client for '{alias}': {err}"))?;
        let proc_guard = ProcessTreeGuard::attach(&child);

        let health = match wait_for_tunneled_daemon_health(
            &mut child,
            local_port,
            &alias,
            daemon_port,
        )
        .await
        {
            Ok(h) => h,
            Err(err) => {
                let _ = child.kill().await;
                drop(proc_guard);
                return Err(err);
            }
        };

        let status = SshTunnelConnectionStatus {
            host_alias: alias.clone(),
            connected: true,
            local_port,
            daemon_port,
            remote_host_name: Some(health.host_name.clone()),
            remote_version: Some(health.version.clone()),
        };

        let mut guard = self.tunnels.lock().await;
        if let Some(mut prev) = guard.insert(
            alias.clone(),
            ActiveSshTunnel {
                host_alias: alias,
                local_port,
                daemon_port,
                remote_host_name: Some(health.host_name),
                remote_version: Some(health.version),
                child,
                _guard: proc_guard,
            },
        ) {
            let _ = prev.child.kill().await;
        }

        Ok(status)
    }

    pub async fn disconnect(&self, host_alias: &str) -> bool {
        let mut guard = self.tunnels.lock().await;
        if let Some(mut active) = guard.remove(host_alias.trim()) {
            let _ = active.child.kill().await;
            return true;
        }
        false
    }

    pub async fn shutdown_all(&self) {
        let mut guard = self.tunnels.lock().await;
        for (_, mut active) in guard.drain() {
            let _ = active.child.kill().await;
        }
    }
}

pub fn validate_ssh_host_alias(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err("SSH host alias must be between 1 and 128 characters.".to_string());
    }
    if trimmed.starts_with('-') {
        return Err("SSH host alias cannot start with '-'.".to_string());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(
            "SSH host alias may only contain letters, digits, '.', '_', and '-'.".to_string(),
        );
    }
    Ok(trimmed.to_string())
}

fn allocate_ephemeral_loopback_port() -> Result<u16, String> {
    let listener = StdTcpListener::bind("127.0.0.1:0")
        .map_err(|err| format!("Failed allocating loopback tunnel port: {err}"))?;
    let port = listener
        .local_addr()
        .map_err(|err| format!("Failed reading loopback tunnel port: {err}"))?
        .port();
    drop(listener);
    Ok(port)
}

async fn wait_for_tunneled_daemon_health(
    child: &mut Child,
    local_port: u16,
    alias: &str,
    daemon_port: u16,
) -> Result<HostHealthResponse, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|err| err.to_string())?;
    let health_url = format!("http://127.0.0.1:{local_port}/api/health");
    let deadline = tokio::time::Instant::now() + TUNNEL_STARTUP_TIMEOUT;

    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(exit)) = child.try_wait() {
            let mut stderr_text = String::new();
            if let Some(mut err_pipe) = child.stderr.take() {
                use tokio::io::AsyncReadExt;
                let mut buf = Vec::new();
                let _ = err_pipe.read_to_end(&mut buf).await;
                stderr_text = String::from_utf8_lossy(&buf).trim().to_string();
            }
            let detail = if stderr_text.is_empty() {
                format!("ssh exited with status {exit}")
            } else {
                stderr_text
            };
            return Err(format!(
                "Could not open SSH tunnel to '{alias}' (port {daemon_port}): {detail}"
            ));
        }

        if let Ok(resp) = client.get(&health_url).send().await {
            if resp.status().is_success() {
                if let Ok(health) = resp.json::<HostHealthResponse>().await {
                    if health.ok {
                        return Ok(health);
                    }
                }
            }
        }
        tokio::time::sleep(TUNNEL_HEALTH_POLL_INTERVAL).await;
    }

    Err(format!(
        "SSH tunnel to '{alias}' opened, but seri-daemon did not respond on remote 127.0.0.1:{daemon_port}. Start seri-daemon on '{alias}' and retry."
    ))
}

fn resolve_ssh_config_path() -> Option<PathBuf> {
    if let Ok(override_path) = std::env::var(SERI_SSH_CONFIG_PATH_ENV) {
        let trimmed = override_path.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    seri_core::detect_user_home_dir().map(|home| home.join(".ssh").join("config"))
}

/// Lazily parses `~/.ssh/config` host aliases without making any network connections.
pub fn parse_ssh_config_str(content: &str) -> Vec<ParsedSshHostEntry> {
    let mut entries: Vec<ParsedSshHostEntry> = Vec::new();
    let mut current_indices: Vec<usize> = Vec::new();

    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, |c: char| c.is_whitespace() || c == '=');
        let key = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let value = parts
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('=')
            .trim();
        if value.is_empty() {
            continue;
        }

        match key.as_str() {
            "host" => {
                current_indices.clear();
                for token in value.split_whitespace() {
                    if token.contains('*') || token.contains('?') || token.starts_with('!') {
                        continue;
                    }
                    if let Ok(valid) = validate_ssh_host_alias(token) {
                        if let Some(pos) = entries.iter().position(|e| e.alias == valid) {
                            current_indices.push(pos);
                        } else {
                            entries.push(ParsedSshHostEntry {
                                alias: valid,
                                hostname: None,
                                user: None,
                                port: None,
                            });
                            current_indices.push(entries.len() - 1);
                        }
                    }
                }
            }
            "match" => {
                current_indices.clear();
            }
            "hostname" => {
                for &idx in &current_indices {
                    if entries[idx].hostname.is_none() {
                        entries[idx].hostname = Some(value.to_string());
                    }
                }
            }
            "user" => {
                for &idx in &current_indices {
                    if entries[idx].user.is_none() {
                        entries[idx].user = Some(value.to_string());
                    }
                }
            }
            "port" => {
                if let Ok(port) = value.parse::<u16>() {
                    for &idx in &current_indices {
                        if entries[idx].port.is_none() {
                            entries[idx].port = Some(port);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    entries
}

pub fn discover_ssh_config_hosts() -> Vec<ParsedSshHostEntry> {
    let Some(path) = resolve_ssh_config_path() else {
        return Vec::new();
    };
    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_ssh_config_str(&content)
}

fn secret_key_for_ssh_host(host_alias: &str) -> Result<SecretKey, String> {
    let valid = validate_ssh_host_alias(host_alias)?;
    SecretKey::ssh_daemon_token(valid).map_err(|err| err.to_string())
}

pub async fn list_ssh_hosts_impl(state: &AppState) -> Result<Vec<SshHostOption>, String> {
    let parsed = tokio::task::spawn_blocking(discover_ssh_config_hosts)
        .await
        .map_err(|err| err.to_string())?;
    let profiles = state
        .db
        .list_ssh_host_profiles()
        .map_err(|err| err.to_string())?;
    let active_tunnels = state.ssh_tunnels.status_snapshot().await;

    let mut by_alias: BTreeMap<String, SshHostOption> = BTreeMap::new();

    for entry in parsed {
        let has_token = secret_key_for_ssh_host(&entry.alias)
            .ok()
            .and_then(|k| state.secrets.has(&k).ok())
            .unwrap_or(false);
        let active = active_tunnels.get(&entry.alias);
        by_alias.insert(
            entry.alias.clone(),
            SshHostOption {
                host_alias: entry.alias,
                hostname: entry.hostname,
                user: entry.user,
                ssh_port: entry.port,
                daemon_port: active.map(|(_, dp, _)| *dp).unwrap_or(DEFAULT_REMOTE_PORT),
                connected: active.is_some(),
                local_tunnel_port: active.map(|(lp, _, _)| *lp),
                has_daemon_token: has_token,
                remote_host_name: active.and_then(|(_, _, name)| name.clone()),
                last_used_at_ms: None,
                from_ssh_config: true,
            },
        );
    }

    for profile in profiles {
        let has_token = secret_key_for_ssh_host(&profile.host_alias)
            .ok()
            .and_then(|k| state.secrets.has(&k).ok())
            .unwrap_or(false);
        let active = active_tunnels.get(&profile.host_alias);
        by_alias
            .entry(profile.host_alias.clone())
            .and_modify(|item| {
                item.daemon_port = profile.daemon_port;
                item.last_used_at_ms = profile.last_used_at_ms;
                item.has_daemon_token = has_token;
            })
            .or_insert_with(|| SshHostOption {
                host_alias: profile.host_alias,
                hostname: None,
                user: None,
                ssh_port: None,
                daemon_port: profile.daemon_port,
                connected: active.is_some(),
                local_tunnel_port: active.map(|(lp, _, _)| *lp),
                has_daemon_token: has_token,
                remote_host_name: active.and_then(|(_, _, name)| name.clone()),
                last_used_at_ms: profile.last_used_at_ms,
                from_ssh_config: false,
            });
    }

    let mut list: Vec<SshHostOption> = by_alias.into_values().collect();
    list.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.last_used_at_ms.cmp(&a.last_used_at_ms))
            .then_with(|| a.host_alias.cmp(&b.host_alias))
    });
    Ok(list)
}

pub async fn configure_ssh_host_impl(
    state: &AppState,
    input: ConfigureSshHostInput,
) -> Result<SshHostOption, String> {
    let alias = validate_ssh_host_alias(&input.host_alias)?;
    let daemon_port = input.daemon_port.unwrap_or(DEFAULT_REMOTE_PORT);
    state
        .db
        .upsert_ssh_host_profile(&alias, daemon_port, false)
        .map_err(|err| err.to_string())?;

    if let Some(raw_token) = input.daemon_token {
        let key = secret_key_for_ssh_host(&alias)?;
        let trimmed = raw_token.trim();
        if trimmed.is_empty() {
            state.secrets.delete(&key).map_err(|err| err.to_string())?;
        } else {
            state
                .secrets
                .set(&key, trimmed)
                .map_err(|err| err.to_string())?;
        }
    }

    let list = list_ssh_hosts_impl(state).await?;
    list.into_iter()
        .find(|item| item.host_alias == alias)
        .ok_or_else(|| format!("SSH host '{alias}' could not be loaded."))
}

pub async fn connect_ssh_host_impl(
    state: &AppState,
    host_alias: &str,
) -> Result<SshTunnelConnectionStatus, String> {
    let alias = validate_ssh_host_alias(host_alias)?;
    let daemon_port = state
        .db
        .get_ssh_host_profile(&alias)
        .map_err(|err| err.to_string())?
        .map(|p| p.daemon_port)
        .unwrap_or(DEFAULT_REMOTE_PORT);
    let status = state
        .ssh_tunnels
        .ensure_connected(&alias, daemon_port)
        .await?;
    let _ = state.db.upsert_ssh_host_profile(&alias, daemon_port, true);
    Ok(status)
}

pub async fn disconnect_ssh_host_impl(state: &AppState, host_alias: &str) -> bool {
    state.ssh_tunnels.disconnect(host_alias).await
}

/// Streams a chat turn over an authenticated SSH-tunneled `seri-daemon` WebSocket connection.
pub async fn route_turn_over_ssh_daemon<F>(
    state: &AppState,
    host_alias: &str,
    input: &SendChatInput,
    on_event: &mut F,
) -> Result<SessionTranscriptView, String>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    let alias = validate_ssh_host_alias(host_alias)?;
    let key = secret_key_for_ssh_host(&alias)?;
    let token = state
        .secrets
        .get(&key)
        .map_err(|err| err.to_string())?
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| {
            format!(
                "No seri-daemon device token configured for SSH host '{alias}'. Add the paired token under SSH Host settings in the Environment menu."
            )
        })?;

    let status = connect_ssh_host_impl(state, &alias).await?;
    let ws_url = format!("ws://127.0.0.1:{}/ws", status.local_port);

    let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .map_err(|err| format!("Failed connecting to tunneled seri-daemon on '{alias}': {err}"))?;
    let (mut write, mut read) = ws_stream.split();

    let auth_frame =
        serde_json::to_string(&WsClientFrame::Auth { token }).map_err(|err| err.to_string())?;
    write
        .send(WsMessage::Text(auth_frame.into()))
        .await
        .map_err(|err| format!("Failed sending SSH daemon auth: {err}"))?;

    // Wait for AuthOk before launching StreamStart.
    loop {
        let Some(msg) = read.next().await else {
            return Err(format!(
                "SSH daemon on '{alias}' closed connection during authentication."
            ));
        };
        let text = match msg.map_err(|err| err.to_string())? {
            WsMessage::Text(t) => t.to_string(),
            WsMessage::Close(_) => {
                return Err(format!("SSH daemon on '{alias}' rejected authentication."));
            }
            _ => continue,
        };
        match serde_json::from_str::<WsServerFrame>(&text) {
            Ok(WsServerFrame::AuthOk { .. }) => break,
            Ok(WsServerFrame::AuthError { message }) => {
                return Err(format!("SSH daemon auth failed on '{alias}': {message}"));
            }
            _ => continue,
        }
    }

    let stream_id = Uuid::new_v4().to_string();
    let start_frame = serde_json::to_string(&WsClientFrame::StreamStart {
        id: stream_id.clone(),
        method: "send_chat_message".to_string(),
        params: json!({ "input": input }),
    })
    .map_err(|err| err.to_string())?;
    write
        .send(WsMessage::Text(start_frame.into()))
        .await
        .map_err(|err| format!("Failed sending turn to SSH daemon '{alias}': {err}"))?;

    while let Some(msg) = read.next().await {
        let text = match msg.map_err(|err| err.to_string())? {
            WsMessage::Text(t) => t.to_string(),
            WsMessage::Close(_) => break,
            _ => continue,
        };
        let Ok(frame) = serde_json::from_str::<WsServerFrame>(&text) else {
            continue;
        };
        match frame {
            WsServerFrame::StreamEvent { id, event } if id == stream_id => {
                if let Ok(turn_ev) = serde_json::from_value::<TurnEvent>(event) {
                    on_event(turn_ev);
                }
            }
            WsServerFrame::StreamEnd {
                id,
                ok,
                result,
                error,
            } if id == stream_id => {
                if ok {
                    let val = result.unwrap_or(Value::Null);
                    let transcript: SessionTranscriptView =
                        serde_json::from_value(val).map_err(|err| {
                            format!("Invalid transcript returned from SSH daemon '{alias}': {err}")
                        })?;
                    return Ok(transcript);
                }
                return Err(
                    error.unwrap_or_else(|| format!("Remote turn failed on SSH daemon '{alias}'."))
                );
            }
            _ => {}
        }
    }

    Err(format!(
        "SSH daemon '{alias}' closed stream before completing turn."
    ))
}

#[allow(dead_code)]
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ssh_config_aliases_and_skips_wildcards_and_flags() {
        let sample = r#"
# Personal hosts
Host mac-mini-24x7
    HostName 100.64.0.10
    User lionel
    Port 22

Host vps-prod vps-staging *
    HostName 100.64.0.20
    User deploy

Host *.internal !excluded
    User ignoreme

Host -oProxyCommand=evil
    HostName 1.2.3.4
"#;
        let entries = parse_ssh_config_str(sample);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].alias, "mac-mini-24x7");
        assert_eq!(entries[0].hostname.as_deref(), Some("100.64.0.10"));
        assert_eq!(entries[0].user.as_deref(), Some("lionel"));
        assert_eq!(entries[0].port, Some(22));
        assert_eq!(entries[1].alias, "vps-prod");
        assert_eq!(entries[2].alias, "vps-staging");
    }

    #[test]
    fn rejects_invalid_or_option_injecting_ssh_aliases() {
        assert!(validate_ssh_host_alias("").is_err());
        assert!(validate_ssh_host_alias("-oProxyCommand=calc").is_err());
        assert!(validate_ssh_host_alias("host with space").is_err());
        assert!(validate_ssh_host_alias("host;whoami").is_err());
        assert_eq!(
            validate_ssh_host_alias("vps-prod.ts").unwrap(),
            "vps-prod.ts"
        );
    }
}

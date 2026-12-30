use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use qrcode::QrCode;
use seri_remote::{RemoteBindMode, UpdateRemoteConfigInput};
use seri_storage::secrets::{
    load_headless_vault_passphrase, EncryptedFileSecretStore, MemorySecretStore, OsKeychainStore,
    SecretStore, SERI_VAULT_PASSPHRASE_ENV,
};
use tokio_util::sync::CancellationToken;

use crate::automation::spawn_headless_scheduler_loop;
use crate::remote::{
    confirm_remote_pairing_impl, reject_remote_pairing_impl, should_forward_event_to_remote,
    start_remote_pairing_impl, update_remote_host_config_impl, AppRemoteHostBridge,
};
use crate::state::{AppState, SERI_DATA_DIR_ENV};
use crate::sync::{
    get_sync_status_impl, list_trusted_p2p_peers_impl, pair_with_computer_impl, run_sync_now_impl,
    shutdown_p2p_node, spawn_sync_loop, start_computer_pairing_impl, start_p2p_if_configured,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretStoreMode {
    Auto,
    Keychain,
    EncryptedFile,
}

#[derive(Debug, Clone)]
pub struct HeadlessDaemonOptions {
    pub data_dir: PathBuf,
    pub port: Option<u16>,
    pub bind_mode: Option<RemoteBindMode>,
    pub host_name: Option<String>,
    pub public_base_url: Option<String>,
    pub secret_store_mode: SecretStoreMode,
    pub vault_passphrase: Option<String>,
    pub enable_remote_host: bool,
    pub start_background_loops: bool,
}

impl Default for HeadlessDaemonOptions {
    fn default() -> Self {
        Self {
            data_dir: resolve_headless_data_dir(),
            port: None,
            bind_mode: None,
            host_name: None,
            public_base_url: None,
            secret_store_mode: SecretStoreMode::Auto,
            vault_passphrase: None,
            enable_remote_host: true,
            start_background_loops: true,
        }
    }
}

pub struct HeadlessDaemonHandle {
    pub state: AppState,
    cancel: CancellationToken,
}

impl HeadlessDaemonHandle {
    pub async fn start(opts: HeadlessDaemonOptions) -> Result<Self, String> {
        std::fs::create_dir_all(&opts.data_dir).map_err(|err| {
            format!(
                "Failed creating data directory '{}': {err}",
                opts.data_dir.display()
            )
        })?;
        let secrets = build_headless_secret_store(
            &opts.data_dir,
            opts.secret_store_mode,
            opts.vault_passphrase.as_deref(),
        )?;
        let state = AppState::init_with_secrets(opts.data_dir, secrets)?;

        let remote_bridge = AppRemoteHostBridge::new(state.clone(), None);
        state.remote.set_bridge(remote_bridge);

        let remote_for_events = Arc::clone(&state.remote);
        state.set_ui_event_emitter(Arc::new(move |event_name, payload| {
            if should_forward_event_to_remote(event_name) {
                remote_for_events.broadcast_event(event_name, payload);
            }
        }));

        if opts.enable_remote_host
            || opts.port.is_some()
            || opts.bind_mode.is_some()
            || opts.host_name.is_some()
            || opts.public_base_url.is_some()
        {
            update_remote_host_config_impl(
                &state,
                UpdateRemoteConfigInput {
                    enabled: if opts.enable_remote_host {
                        Some(true)
                    } else {
                        None
                    },
                    bind_mode: opts.bind_mode,
                    port: opts.port,
                    host_name: opts.host_name,
                    public_base_url: opts.public_base_url,
                },
            )
            .await?;
        }

        let cancel = state.scheduler_cancel.clone();
        if opts.start_background_loops {
            state.trajectories.ensure_background_writer();
            start_p2p_if_configured(&state).await;
            spawn_sync_loop(state.clone(), cancel.clone());
            state.reconcile_connectors().await;
            spawn_headless_scheduler_loop(state.clone(), cancel.clone());
        }

        Ok(Self { state, cancel })
    }

    pub async fn shutdown(self) {
        self.cancel.cancel();
        if let Some(sup) = self.state.connectors_supervisor() {
            sup.shutdown_all().await;
        }
        self.state.remote.stop_server().await;
        shutdown_p2p_node(&self.state).await;
        self.state.voice.shutdown().await;
        self.state.trajectories.shutdown().await;
        self.state.acp.shutdown().await;
        self.state.lsp.shutdown_all().await;
        self.state.browser.shutdown_all().await;
        self.state.terminals.shutdown_all().await;
    }
}

pub fn resolve_headless_data_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var(SERI_DATA_DIR_ENV) {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(app_data) = std::env::var("APPDATA") {
            return PathBuf::from(app_data).join("com.seriora.seri");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("com.seriora.seri");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("com.seriora.seri");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("com.seriora.seri");
    }
    PathBuf::from(".seri-daemon-data")
}

fn build_headless_secret_store(
    data_dir: &Path,
    mode: SecretStoreMode,
    explicit_passphrase: Option<&str>,
) -> Result<Arc<dyn SecretStore>, String> {
    if std::env::var(crate::state::SERI_TEST_MEMORY_SECRETS_ENV)
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        return Ok(Arc::new(MemorySecretStore::new()));
    }

    let resolved_pass = match explicit_passphrase.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => Some(p.to_string()),
        None => load_headless_vault_passphrase().map_err(|err| err.to_string())?,
    };

    let vault_path = data_dir.join("secrets.vault.enc");

    match mode {
        SecretStoreMode::Keychain => Ok(Arc::new(OsKeychainStore::new())),
        SecretStoreMode::EncryptedFile => {
            let pass = resolved_pass.ok_or_else(|| {
                format!(
                    "Encrypted file secret store requires {SERI_VAULT_PASSPHRASE_ENV}, SERI_VAULT_PASSPHRASE_FILE, or systemd credential 'seri-vault-passphrase'."
                )
            })?;
            let store = EncryptedFileSecretStore::open(&vault_path, &pass)
                .map_err(|err| err.to_string())?;
            Ok(Arc::new(store))
        }
        SecretStoreMode::Auto => {
            if let Some(pass) = resolved_pass {
                let store = EncryptedFileSecretStore::open(&vault_path, &pass)
                    .map_err(|err| err.to_string())?;
                return Ok(Arc::new(store));
            }
            if vault_path.is_file() {
                return Err(format!(
                    "Encrypted secret vault '{}' exists, but no passphrase was provided. Set {SERI_VAULT_PASSPHRASE_ENV} or SERI_VAULT_PASSPHRASE_FILE.",
                    vault_path.display()
                ));
            }
            Ok(Arc::new(OsKeychainStore::new()))
        }
    }
}

/// Renders a compact Unicode half-block QR code for SSH terminals.
pub fn render_terminal_qr(content: &str) -> Result<String, String> {
    let code = QrCode::new(content.as_bytes()).map_err(|err| format!("QR error: {err}"))?;
    let w = code.width();
    let quiet = 2usize;
    let total = w + quiet * 2;
    let is_dark = |x: usize, y: usize| -> bool {
        if x < quiet || y < quiet || x >= quiet + w || y >= quiet + w {
            return false;
        }
        code[(x - quiet, y - quiet)] == qrcode::Color::Dark
    };

    let mut out = String::new();
    let mut y = 0;
    while y < total {
        for x in 0..total {
            let top = is_dark(x, y);
            let bottom = if y + 1 < total {
                is_dark(x, y + 1)
            } else {
                false
            };
            // Inverted modules (light background blocks around dark ink) scan reliably on dark terminals.
            let ch = match (top, bottom) {
                (true, true) => ' ',
                (true, false) => '▄',
                (false, true) => '▀',
                (false, false) => '█',
            };
            out.push(ch);
        }
        out.push('\n');
        y += 2;
    }
    Ok(out)
}

fn print_usage() {
    println!(
        "seri-daemon {} — Headless 24/7 host for Seri Desktop\n\n\
USAGE:\n\
  seri-daemon [serve] [OPTIONS]\n\
  seri-daemon pair [OPTIONS]\n\
  seri-daemon link-computer [OPTIONS]\n\
  seri-daemon join-computer <seri-peer://v1/...> [OPTIONS]\n\
  seri-daemon sync [OPTIONS]\n\
  seri-daemon status [OPTIONS]\n\n\
OPTIONS:\n\
  --data-dir <PATH>          Data directory (default: SERI_DATA_DIR or OS app data)\n\
  --port <PORT>              Companion host port (default: 47892)\n\
  --bind <lan|loopback>      Network bind mode (default: lan)\n\
  --host-name <NAME>         Friendly computer name shown on phones & laptops\n\
  --public-url <URL>         Optional external URL (e.g. https://mac-mini.tail.ts.net)\n\
  --static-dir <PATH>        Path to built dist/ directory for serving the mobile PWA\n\
  --secret-store <MODE>      auto | keychain | encrypted-file (default: auto)\n\
  -h, --help                 Show this help message\n\n\
HEADLESS SECRETS:\n\
  On Linux servers without a desktop keyring, set SERI_VAULT_PASSPHRASE,\n\
  SERI_VAULT_PASSPHRASE_FILE, or systemd LoadCredentialEncrypted=seri-vault-passphrase.\n",
        env!("CARGO_PKG_VERSION")
    );
}

#[derive(Debug, Clone)]
enum DaemonCommand {
    Serve,
    Pair,
    LinkComputer,
    JoinComputer(String),
    Sync,
    Status,
    Help,
}

fn parse_cli_args(args: &[String]) -> Result<(DaemonCommand, HeadlessDaemonOptions), String> {
    let mut opts = HeadlessDaemonOptions::default();
    let mut command = DaemonCommand::Serve;
    let mut i = 0usize;

    if let Some(first) = args.first() {
        match first.as_str() {
            "serve" => {
                command = DaemonCommand::Serve;
                i = 1;
            }
            "pair" => {
                command = DaemonCommand::Pair;
                i = 1;
            }
            "link-computer" => {
                command = DaemonCommand::LinkComputer;
                i = 1;
            }
            "join-computer" => {
                let code = args
                    .get(1)
                    .cloned()
                    .ok_or_else(|| "Missing pairing code after 'join-computer'.".to_string())?;
                command = DaemonCommand::JoinComputer(code);
                i = 2;
            }
            "sync" => {
                command = DaemonCommand::Sync;
                i = 1;
            }
            "status" => {
                command = DaemonCommand::Status;
                i = 1;
            }
            "-h" | "--help" | "help" => return Ok((DaemonCommand::Help, opts)),
            other if !other.starts_with('-') => {
                return Err(format!(
                    "Unknown command '{other}'. Run 'seri-daemon --help' for usage."
                ));
            }
            _ => {}
        }
    }

    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => return Ok((DaemonCommand::Help, opts)),
            "--data-dir" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --data-dir".to_string())?;
                opts.data_dir = PathBuf::from(val);
            }
            "--port" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --port".to_string())?;
                let port: u16 = val.parse().map_err(|_| format!("Invalid --port '{val}'"))?;
                opts.port = Some(port);
            }
            "--bind" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --bind".to_string())?;
                opts.bind_mode = Some(match val.to_ascii_lowercase().as_str() {
                    "lan" => RemoteBindMode::Lan,
                    "loopback" | "localhost" => RemoteBindMode::Loopback,
                    _ => return Err(format!("Invalid --bind '{val}' (expected lan or loopback)")),
                });
            }
            "--host-name" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --host-name".to_string())?;
                opts.host_name = Some(val.clone());
            }
            "--public-url" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --public-url".to_string())?;
                opts.public_base_url = Some(val.clone());
            }
            "--static-dir" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --static-dir".to_string())?;
                std::env::set_var("SERI_REMOTE_STATIC_DIR", val);
            }
            "--secret-store" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --secret-store".to_string())?;
                opts.secret_store_mode = match val.to_ascii_lowercase().as_str() {
                    "auto" => SecretStoreMode::Auto,
                    "keychain" => SecretStoreMode::Keychain,
                    "encrypted-file" | "file" => SecretStoreMode::EncryptedFile,
                    _ => {
                        return Err(format!(
                            "Invalid --secret-store '{val}' (expected auto, keychain, or encrypted-file)"
                        ))
                    }
                };
            }
            other => return Err(format!("Unknown flag '{other}'. Run 'seri-daemon --help'.")),
        }
        i += 1;
    }

    Ok((command, opts))
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

pub async fn run_cli_from_env() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, mut opts) = parse_cli_args(&args)?;

    match command {
        DaemonCommand::Help => {
            print_usage();
            Ok(())
        }
        DaemonCommand::Status => {
            opts.enable_remote_host = false;
            opts.start_background_loops = false;
            let handle = HeadlessDaemonHandle::start(opts).await?;
            let sync = get_sync_status_impl(&handle.state)?;
            let remote = handle.state.remote.status();
            let peers = list_trusted_p2p_peers_impl(&handle.state);
            println!("Seri Daemon Status");
            println!("  Data dir       : {}", handle.state.data_dir.display());
            println!(
                "  Device         : {} ({})",
                sync.device_name, sync.device_id
            );
            println!(
                "  Sync vault     : {}",
                sync.vault_id.as_deref().unwrap_or("not configured")
            );
            println!(
                "  Sync transport : {}",
                sync.transport_label.as_deref().unwrap_or("off")
            );
            println!("  Linked phones  : {}", remote.paired_devices.len());
            println!("  Linked peers   : {}", peers.len());
            handle.shutdown().await;
            Ok(())
        }
        DaemonCommand::Sync => {
            opts.enable_remote_host = false;
            opts.start_background_loops = false;
            let handle = HeadlessDaemonHandle::start(opts).await?;
            let report = run_sync_now_impl(&handle.state).await?;
            println!(
                "Sync complete: pushed_segment={}, pushed_ops={}, pulled_segments={}, applied_ops={}, auto_forked={}",
                report.pushed_segment,
                report.pushed_ops,
                report.pulled_segments,
                report.applied_ops,
                report.auto_forked_sessions
            );
            handle.shutdown().await;
            Ok(())
        }
        DaemonCommand::JoinComputer(code) => {
            opts.enable_remote_host = false;
            opts.start_background_loops = false;
            let handle = HeadlessDaemonHandle::start(opts).await?;
            let res = pair_with_computer_impl(&handle.state, &code, true).await?;
            println!(
                "Linked computer successfully! Vault: {} (pulled {} segments, {} ops)",
                res.status.vault_id.as_deref().unwrap_or("-"),
                res.report.pulled_segments,
                res.report.applied_ops
            );
            handle.shutdown().await;
            Ok(())
        }
        DaemonCommand::LinkComputer => {
            opts.enable_remote_host = false;
            opts.start_background_loops = false;
            let handle = HeadlessDaemonHandle::start(opts).await?;
            let invite = start_computer_pairing_impl(&handle.state, true).await?;
            let qr = render_terminal_qr(&invite.code)?;
            println!("\n{qr}");
            println!("Paste this one-time code on your other computer (Settings -> Devices -> Link another computer):");
            println!("  {}\n", invite.code);
            println!("Waiting for your other computer to connect... (Press Ctrl+C to stop)");
            let initial_count = list_trusted_p2p_peers_impl(&handle.state).len();
            loop {
                tokio::select! {
                    _ = wait_for_shutdown_signal() => break,
                    _ = tokio::time::sleep(Duration::from_millis(800)) => {
                        let peers = list_trusted_p2p_peers_impl(&handle.state);
                        if peers.len() > initial_count {
                            if let Some(latest) = peers.last() {
                                println!("Connected to {}! Waiting 3s for initial sync...", latest.name);
                                tokio::time::sleep(Duration::from_secs(3)).await;
                            }
                            break;
                        }
                    }
                }
            }
            handle.shutdown().await;
            Ok(())
        }
        DaemonCommand::Pair => {
            opts.enable_remote_host = true;
            opts.start_background_loops = false;
            let handle = HeadlessDaemonHandle::start(opts).await?;
            let challenge = start_remote_pairing_impl(&handle.state).await?;
            let qr = render_terminal_qr(&challenge.pair_url)?;
            println!("\n{qr}");
            println!("Scan this QR code with your phone camera (or open this link):");
            println!("  {}", challenge.pair_url);
            println!("Confirmation code: {}\n", challenge.confirmation_code);
            println!("Waiting for phone request... (Press Ctrl+C to cancel)");

            loop {
                let pending = handle.state.remote.status().pending_pairings;
                if let Some(req) = pending.into_iter().next() {
                    print!(
                        "\n{} ({}) wants to connect [code {}]. Allow? [y/N]: ",
                        req.device_name, req.platform, req.confirmation_code
                    );
                    let _ = io::stdout().flush();
                    let answer = tokio::task::spawn_blocking(|| {
                        let mut line = String::new();
                        let _ = io::stdin().read_line(&mut line);
                        line
                    })
                    .await
                    .unwrap_or_default();
                    if answer.trim().eq_ignore_ascii_case("y")
                        || answer.trim().eq_ignore_ascii_case("yes")
                    {
                        let device =
                            confirm_remote_pairing_impl(&handle.state, &req.request_id, None)?;
                        println!(
                            "Approved! {} is now linked. Keep `seri-daemon` running to stay reachable.",
                            device.name
                        );
                        // Brief grace period so phone's poll receives the approved token cleanly.
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        break;
                    } else {
                        let _ = reject_remote_pairing_impl(&handle.state, &req.request_id);
                        println!("Declined pairing request.");
                    }
                }
                tokio::select! {
                    _ = wait_for_shutdown_signal() => break,
                    _ = tokio::time::sleep(Duration::from_millis(600)) => {}
                }
            }
            handle.shutdown().await;
            Ok(())
        }
        DaemonCommand::Serve => {
            opts.enable_remote_host = true;
            opts.start_background_loops = true;
            let handle = HeadlessDaemonHandle::start(opts).await?;
            let remote_status = handle.state.remote.status();
            let sync_status = get_sync_status_impl(&handle.state)?;
            println!(
                "Seri Daemon v{} running headless",
                env!("CARGO_PKG_VERSION")
            );
            println!("  Host name : {}", remote_status.config.host_name);
            println!(
                "  Listening : {}",
                remote_status.bound_addr.as_deref().unwrap_or("off")
            );
            for url in &remote_status.connect_urls {
                println!("  URL       : {url}");
            }
            println!(
                "  Sync      : {}",
                sync_status.transport_label.as_deref().unwrap_or("off")
            );
            println!("Press Ctrl+C (or send SIGTERM) to shut down cleanly.");
            wait_for_shutdown_signal().await;
            println!("Shutting down Seri Daemon...");
            handle.shutdown().await;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use seri_storage::secrets::SecretKey;
    use tempfile::TempDir;

    use super::*;

    #[tokio::test]
    async fn headless_daemon_boots_with_encrypted_vault_serves_health_pairs_and_restarts() {
        let dir = TempDir::new().unwrap();
        let passphrase = "daemon-test-passphrase-2026";

        let handle = HeadlessDaemonHandle::start(HeadlessDaemonOptions {
            data_dir: dir.path().to_path_buf(),
            port: Some(0), // Ephemeral port for deterministic CI tests!
            bind_mode: Some(RemoteBindMode::Loopback),
            host_name: Some("Mac Mini 24/7".to_string()),
            public_base_url: None,
            secret_store_mode: SecretStoreMode::EncryptedFile,
            vault_passphrase: Some(passphrase.to_string()),
            enable_remote_host: true,
            start_background_loops: false,
        })
        .await
        .unwrap();

        // Persist a secret inside the encrypted file vault and verify it is NOT plaintext on disk.
        let api_key = SecretKey::provider_api_key("anthropic").unwrap();
        handle
            .state
            .secrets
            .set(&api_key, "sk-ant-api03-daemon-secret-777")
            .unwrap();
        let vault_raw = std::fs::read(dir.path().join("secrets.vault.enc")).unwrap();
        assert!(!String::from_utf8_lossy(&vault_raw).contains("sk-ant-api03-daemon-secret-777"));

        let status = handle.state.remote.status();
        assert!(status.running);
        let bound_addr = status.bound_addr.expect("expected bound address");
        let base_url = format!("http://{bound_addr}");
        let http = reqwest::Client::new();

        // 1. Live /api/health
        let health: serde_json::Value = http
            .get(format!("{base_url}/api/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["ok"], json!(true));
        assert_eq!(health["hostName"], json!("Mac Mini 24/7"));

        // 2. Pair via headless pairing flow + terminal QR
        let challenge = start_remote_pairing_impl(&handle.state).await.unwrap();
        let ascii_qr = render_terminal_qr(&challenge.pair_url).unwrap();
        assert!(ascii_qr.contains('█'));

        let pair_token = url::Url::parse(&challenge.pair_url)
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == "pair")
            .map(|(_, v)| v.to_string())
            .unwrap();

        let req_resp: serde_json::Value = http
            .post(format!("{base_url}/api/pair/request"))
            .json(&json!({
                "pairToken": pair_token,
                "deviceName": "Vacation iPhone",
                "platform": "iOS"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let request_id = req_resp["requestId"].as_str().unwrap();

        confirm_remote_pairing_impl(&handle.state, request_id, None).unwrap();

        let poll_resp: serde_json::Value = http
            .post(format!("{base_url}/api/pair/poll"))
            .json(&json!({
                "requestId": request_id,
                "pairToken": pair_token
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(poll_resp["status"], json!("approved"));
        let device_token = poll_resp["deviceToken"].as_str().unwrap();

        // 3. Authenticated RPC returns projects cleanly.
        let rpc_resp: serde_json::Value = http
            .post(format!("{base_url}/api/rpc"))
            .bearer_auth(device_token)
            .json(&json!({
                "method": "list_projects",
                "params": { "includeArchived": false }
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rpc_resp["ok"], json!(true));
        assert!(!rpc_resp["result"].as_array().unwrap().is_empty());

        handle.shutdown().await;

        // 4. Restart daemon with same passphrase -> encrypted secret & paired device persist!
        let restarted = HeadlessDaemonHandle::start(HeadlessDaemonOptions {
            data_dir: dir.path().to_path_buf(),
            port: Some(0),
            bind_mode: Some(RemoteBindMode::Loopback),
            host_name: None,
            public_base_url: None,
            secret_store_mode: SecretStoreMode::EncryptedFile,
            vault_passphrase: Some(passphrase.to_string()),
            enable_remote_host: false,
            start_background_loops: false,
        })
        .await
        .unwrap();
        assert_eq!(
            restarted.state.secrets.get(&api_key).unwrap().as_deref(),
            Some("sk-ant-api03-daemon-secret-777")
        );
        assert_eq!(restarted.state.remote.status().paired_devices.len(), 1);
        restarted.shutdown().await;
    }
}

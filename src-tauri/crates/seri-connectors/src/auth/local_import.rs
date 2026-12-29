use tokio::process::Command;

use crate::error::ConnectorError;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct LocalImportOutcome {
    pub token: String,
    pub display_name: Option<String>,
}

async fn run_cli_capture(program: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .await
        .map_err(|err| format!("Could not run `{program}`: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "`{program} {}` failed: {}",
            args.join(" "),
            stderr.trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if stdout.is_empty() {
        return Err(format!("`{program}` returned empty output"));
    }
    Ok(stdout)
}

/// Imports an already-authenticated GitHub CLI token via `gh auth token` (Tier 0 1-click flow).
pub async fn import_github_cli_token() -> Result<LocalImportOutcome, ConnectorError> {
    let token = run_cli_capture("gh", &["auth", "token"])
        .await
        .map_err(|err| {
            ConnectorError::Auth(format!(
                "{err}. Install `gh` and run `gh auth login`, or use 1-Click OAuth."
            ))
        })?;

    Ok(LocalImportOutcome {
        token,
        display_name: Some("GitHub CLI".to_string()),
    })
}

/// Imports an already-authenticated Google Workspace CLI (`gws`) or `gcloud` ADC access token.
pub async fn import_google_workspace_cli_token() -> Result<LocalImportOutcome, ConnectorError> {
    // 1. Try official `@googleworkspace/cli` (`gws auth print-access-token`).
    if let Ok(token) = run_cli_capture("gws", &["auth", "print-access-token"]).await {
        return Ok(LocalImportOutcome {
            token,
            display_name: Some("Google Workspace CLI (gws)".to_string()),
        });
    }

    // 2. Fallback to Google Cloud CLI Application Default Credentials (`gcloud`).
    #[cfg(windows)]
    let gcloud_bins = ["gcloud.cmd", "gcloud"];
    #[cfg(not(windows))]
    let gcloud_bins = ["gcloud"];

    for bin in gcloud_bins {
        if let Ok(token) =
            run_cli_capture(bin, &["auth", "application-default", "print-access-token"]).await
        {
            return Ok(LocalImportOutcome {
                token,
                display_name: Some("Google Cloud ADC".to_string()),
            });
        }
    }

    Err(ConnectorError::Auth(
        "Could not import credentials from `gws` or `gcloud`. Run `gws auth login` or use 1-Click Sign in with Google."
            .to_string(),
    ))
}

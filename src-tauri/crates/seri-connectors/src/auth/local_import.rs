use tokio::process::Command;

use crate::error::ConnectorError;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct LocalImportOutcome {
    pub token: String,
    pub display_name: Option<String>,
}

/// Imports an already-authenticated GitHub CLI token via `gh auth token` (Tier 0 1-click flow).
pub async fn import_github_cli_token() -> Result<LocalImportOutcome, ConnectorError> {
    let mut cmd = Command::new("gh");
    cmd.args(["auth", "token"]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await.map_err(|err| {
        ConnectorError::Auth(format!(
            "Could not run GitHub CLI (`gh auth token`): {err}. Install `gh` and run `gh auth login`, or use 1-Click OAuth."
        ))
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ConnectorError::Auth(format!(
            "GitHub CLI is not signed in (`gh auth token` failed): {}",
            stderr.trim()
        )));
    }

    let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if token.is_empty() {
        return Err(ConnectorError::Auth(
            "GitHub CLI returned an empty token. Run `gh auth login` first.".to_string(),
        ));
    }

    Ok(LocalImportOutcome {
        token,
        display_name: Some("GitHub CLI".to_string()),
    })
}

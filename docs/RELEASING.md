# Releasing Seri Desktop

This guide covers signing key setup, GitHub Actions secrets, and cutting Beta or GA releases for `Seriora-Research/seri-desk`.

## 1. Generate Minisign Updater Keys (One-Time)

Tauri's in-client updater verifies every downloaded bundle against a Minisign public key. Generate a keypair once and store the private key securely outside the repository (never commit it):

```bash
pnpm tauri signer generate -w ~/.tauri/seri-desk.key
```

This creates:

- `~/.tauri/seri-desk.key` — private signing key (encrypted with your chosen password).
- `~/.tauri/seri-desk.key.pub` — public key embedded into signed release builds.

## 2. Configure GitHub Repository Secrets

In **GitHub → Settings → Secrets and variables → Actions**, add:

| Secret | Value |
| --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | Full contents of `~/.tauri/seri-desk.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Password entered when generating the key (leave unset/empty only if passwordless) |
| `TAURI_UPDATER_PUBKEY` | Single-line contents of `~/.tauri/seri-desk.key.pub` |

If `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_UPDATER_PUBKEY` are both set, `.github/workflows/release.yml` injects a temporary `src-tauri/tauri.updater.override.json` with `bundle.createUpdaterArtifacts: true` and `plugins.updater.pubkey` so signed updater bundles and `latest.json` are generated automatically.

If those secrets are not set, the workflow still builds and uploads unsigned beta installers without failing, and the app reports the updater as `unconfigured`.

## 3. Bump Version Consistently

Before tagging a Beta (e.g., `0.1.0-beta.2`) or GA (e.g., `0.1.0`) release, keep the version identical across all three manifests:

1. `package.json` (`"version"`)
2. `src-tauri/Cargo.toml` (`[workspace.package] version`)
3. `src-tauri/tauri.conf.json` (`"version"`)

Run `cargo test -p seri-desk --lib app_info_returns_package_metadata` from `src-tauri/` to refresh `src-tauri/Cargo.lock` and verify the compiled package version, then merge the version bump PR into `main`.

## 4. Cut a Release Tag

From an up-to-date `main` checkout:

```bash
git checkout main
git pull --ff-only origin main
git tag v0.1.0-beta.1
git push origin v0.1.0-beta.1
```

You can also trigger `.github/workflows/release.yml` manually via **Actions → Release → Run workflow** (`workflow_dispatch`).

## 5. Review and Publish the Draft Release

The workflow builds installers for:

- **macOS:** Apple Silicon (`aarch64-apple-darwin`) and Intel (`x86_64-apple-darwin`) — `.dmg` / `.app`
- **Windows:** x64 — NSIS `.exe`
- **Linux:** x64 — `.deb` and `.AppImage`

All artifacts upload to a **draft** GitHub Release (`releaseDraft: true`, `prerelease: false`).

1. Open the draft release on GitHub Releases and verify every platform installer (plus `latest.json` and `.sig` files when signing secrets are configured).
2. Edit the release notes if needed.
3. Click **Publish release**.

Because `prerelease` is `false`, publishing the release makes `https://github.com/Seriora-Research/seri-desk/releases/latest/download/latest.json` resolve automatically for in-client auto-updates.

> Note: Until Windows Authenticode and Apple Developer ID notarization are configured, users installing beta builds will see standard Windows SmartScreen or macOS Gatekeeper prompts on first launch.

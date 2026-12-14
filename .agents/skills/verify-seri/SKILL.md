---
name: verify-seri
description: Launch, doctor, drive, and capture evidence from the real Seri Desktop (Tauri v2 + WebView2 + Rust SQLite) application using an isolated SERI_DATA_DIR and CDP. Use when verifying UI, Projects, Sessions, Settings, or end-of-phase behavior in Seriora-Research/seri-desk.
---

# Verify Seri Desktop

This skill drives the real native Seri Desktop application (`seri-desk`) backed by its real Rust SQLite state (`SERI_DATA_DIR`), without sharing or mutating user data.

Read [features/README.md](./features/README.md) before driving a feature so you follow the maintained user journeys and proof standards.

## Launch

Build the Tauri debug binary once per Rust change (from `src-tauri/` with MSVC `vcvars64.bat` on PATH on Windows):

```powershell
cmd /c 'call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul && cd /d src-tauri && cargo build --bin seri-desk'
```

Launch an isolated verification instance with a unique `--run <id>` (starts Vite on `127.0.0.1:1420` and spawns `seri-desk` with a fresh `SERI_DATA_DIR`, isolated WebView2 profile, and CDP on port `9229`):

```powershell
node .agents/skills/verify-seri/scripts/drive-seri.mjs start --run phase1-check
```

`start` fails closed if port `1420` or the chosen `--cdp-port` is already occupied, refusing to drive an unrelated running instance. It returns JSON only after Vite responds, the WebView2 target `"Seri"` is reachable over CDP, `window.__TAURI_INTERNALS__` is present, and `[data-testid="project-selector"]` has mounted from an empty data directory.

When running from an environment that reaps child processes at shell command exit (such as Windows Job Object runners or CI steps), use the single-process `exec` mode instead of separate `start`/`click`/`stop` shell invocations:

```powershell
node .agents/skills/verify-seri/scripts/drive-seri.mjs exec --run phase1-check --steps <steps.json>
```

`exec` runs `start`, `doctor`, every step in `<steps.json>` (including `restart-app`, `snapshot`, and `screenshot`), and always executes `stop` inside `finally`.

## Doctor

Run this read-only health check before driving any feature or whenever a run behaves unexpectedly:

```powershell
node .agents/skills/verify-seri/scripts/drive-seri.mjs doctor --run phase1-check
```

Healthy output returns `"ok": true` and confirms:

- Both `vitePid` and `tauriPid` are alive.
- The CDP target title is `Seri` at `http://localhost:1420/`.
- `hasTauriInternals` is `true` and `previewBadgePresent` is `false` (proving real Rust IPC, not browser preview mode).
- `seri.db` exists inside `.seri-verify-tmp/runs/<run-id>/data/`.

## Drive

Drive user interactions through `drive-seri.mjs` using stable `data-testid` or `aria-label` handles from the feature map:

- Click a control: `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid <testid>` (or `--aria "<label>"` / `--text "<text>"`)
- Fill an input: `node .agents/skills/verify-seri/scripts/drive-seri.mjs fill --run <id> --testid <testid> --value "<text>"`
- Wait for state: `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid <testid>` (add `--absent` to assert removal)
- Read visible text: `node .agents/skills/verify-seri/scripts/drive-seri.mjs text --run <id> --testid <testid>`
- Prove SQLite persistence across app restarts: `node .agents/skills/verify-seri/scripts/drive-seri.mjs restart-app --run <id>`

## Evidence

Store proof artifacts under `.seri-verify-tmp/evidence/<run-id>/` (gitignored and preserved across teardown):

- Structured DOM/ARIA snapshot: `node .agents/skills/verify-seri/scripts/drive-seri.mjs snapshot --run <id> --out .seri-verify-tmp/evidence/<id>/<name>.json`
- Native desktop PNG screenshot: `node .agents/skills/verify-seri/scripts/drive-seri.mjs screenshot --run <id> --out .seri-verify-tmp/evidence/<id>/<name>.png`

Proof standards:

- Exercise the real desktop user path through WebView2 + Rust IPC, never internal store setters or preview mode.
- Capture both the action and the resulting state.
- For persistence claims, run `restart-app` against the same `SERI_DATA_DIR` and confirm the mutated project or session reloads from SQLite.
- Report any skipped path (for example native OS folder dialog interaction) honestly instead of claiming it passed through another path.

## Cleanup

Always tear down the exact PIDs started by the run, even after a failed check:

```powershell
node .agents/skills/verify-seri/scripts/drive-seri.mjs stop --run phase1-check
```

`stop` kills only the `tauriPid` and `vitePid` recorded in `.seri-verify-tmp/runs/<run-id>/state.json` and deletes the disposable `runs/<run-id>/` directory. It never deletes `.seri-verify-tmp/evidence/<run-id>/`. Confirm `evidenceExists: true` in the `stop` output.

## Helpers

- [scripts/drive-seri.mjs](./scripts/drive-seri.mjs): Zero-dependency Node 24 CDP launcher, doctor, UI driver, restart verifier, screenshot/snapshot capturer, and PID-scoped teardown script. Invoke as `node .agents/skills/verify-seri/scripts/drive-seri.mjs <subcommand> --run <id> [flags]`.

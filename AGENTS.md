# AGENTS.md

Working rules and engineering invariants for AI agents and contributors in `Seriora-Research/seri-desk`.

## Architecture and roadmap

Seri Desktop is a local-first desktop AI agent built with Tauri v2 (Rust) and React (TypeScript).
Read [docs/00-architecture.md](./docs/00-architecture.md) for the crate layout and invariants, and [docs/ROADMAP.md](./docs/ROADMAP.md) for active phases.
Do not restate design docs here. Update the owning doc when architecture changes.

## Git, branching, and PR discipline

- `main` receives changes only through pull requests with green CI. Never push directly to `main` after initial bootstrap.
- `dev` is the working branch derived from `main`.
- Build every feature on its own branch off `dev` (for example `feat/workspace-scaffold` or `fix/redact-jwt`).
- Open one PR per feature. A PR may contain multiple small, ordered commits. Never combine multiple features into one PR.
- Every PR must be atomic, verifiable on its own, and opened ready for review (never draft).
- Stack dependent PRs by base branch when a follow-up builds on an unmerged PR.
- Use PR titles in `type(scope): subject` format. Keep PR bodies under 40 lines with headings `## Why`, `## What changed`, `## Scope`, `## Tradeoffs`, `## Blast Radius`, and `## Verification` (drop empty sections).
- Never merge a PR or force-push a shared branch without explicit approval from the operator.

## Engineering invariants

- **Rust-first core.** Business logic, agent loop, providers, security gate, tools, checkpoints, and SQLite live in `src-tauri/crates/*`. Keep `src/` focused on React UI and state rendering.
- **Generated bindings only.** Export shared Rust types and IPC commands to `src/bindings/tauri.ts` via `tauri-specta`. Never hand-write duplicate TypeScript types for backend structs.
- **Zero hosted stack and zero user accounts.** Do not add Seri cloud accounts, login screens, or billing plans. Organize user work under local `Project` entities (plus the default `General` workspace).
- **Single primitive per concern.** Never duplicate `atomic_write`, `OAuthSessionManager`, `ProviderRegistry`, `shell_analyzer`, `InterruptGate`, `ReviewInbox`, SQLite connection handling, or frontend state reducers.
- **No process-global mutable state.** Pass `project_id`, `workspace_roots`, and per-turn `CancellationToken` explicitly. Never rely on `std::env::current_dir()` or global signal singletons.
- **Security invariants.**
  - Never silently fall back from a failed consumer subscription (Grok or ChatGPT) to a metered API key.
  - Never grant unrestricted permanent `"always"` approval to generic shell execution.
  - Keep catastrophic and containment rails non-bypassable in every permission mode.
  - Store API keys and OAuth tokens in the OS Keychain, never in plaintext config files. Redact secrets before writing to SQLite.
  - Guard checkpoint undo and restore with the Write Ledger so user-created or externally modified files are never deleted.

## Code quality and style

- Name the core data shape before writing logic. Prefer state machines, typed registries, and branded primitives over scattered conditionals.
- Validate untrusted input at system boundaries and trust typed domain models internally.
- Strip narrating comments, dead compatibility paths, and unrelated edits before every commit.
- Keep UI styling minimal and dark (Vercel, Grok, and Antigravity aesthetic). Avoid decorative clutter.

## Required checks and end-of-phase verification

Run these checks before opening or updating any PR:

- Rust: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (from `src-tauri/`).
- Frontend: `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build` (from repo root).
- CI (`.github/workflows/ci.yml`) must pass on Windows, macOS, and Linux before merging.

### End-of-phase verification rule

Unit and integration tests alone do not close a roadmap phase.
At the end of every phase:

1. Exercise the real application beyond unit tests.
2. Once the app has a runnable UI or CLI entry point, maintain and run the project verification skill at `.agents/skills/verify-seri/` (created with `/create-verification-skill`).
3. Verify the UI manually or through the verification skill, capture concrete evidence, and report a concise summary of what was implemented and what was tested before starting the next phase.

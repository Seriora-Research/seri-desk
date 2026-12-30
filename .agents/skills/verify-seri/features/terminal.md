# Native Integrated Terminals

Seri Desktop provides a native, cross-OS integrated terminal in a mutually exclusive right-split pane backed by ConPTY on Windows and POSIX PTYs on macOS/Linux. It stays completely hidden and unmounted at cold startup (loading 0 KB of xterm) and opens only on explicit user action.

## Sub-features

- `term-explicit-only`: Cold launch keeps `terminal-split-pane` absent and loads zero `xterm` assets until explicitly opened.
- `term-right-split-live`: Clicking `header-terminal-toggle-btn` opens the right-split terminal, spawns the OS default shell, renders live output in `@xterm/xterm`, and accepts real keyboard commands.
- `term-shell-picker-multitab`: Opening `+ ▾` (`terminal-shell-picker-btn`) lists real detected host shells (`PowerShell`, `Git Bash`, `Command Prompt`, `WSL`, `zsh`, `bash`, `fish`, etc.), spawns a second tab, and preserves a single active WebGL canvas across tab switches.
- `term-burst-responsiveness`: Running a 5,000-line stdout burst in the active terminal keeps `chat-composer-input` responsive with zero React re-render stalls.
- `term-settings-diagnostics`: `Settings → Tools → Terminal` persists shell/profile/containment toggles to SQLite across `restart-app`, and `Settings → Diagnostics` reports `native-terminal` as healthy.

## How to get to it (user POV)

- Click the quiet Terminal button (`header-terminal-toggle-btn`) in the top header bar.
- Press `Ctrl+\`` (Windows/Linux) or `Cmd+J` (macOS) to toggle, or `Ctrl+Shift+\`` to open a new tab.
- Open `Command Palette` (`Ctrl+K`) and run `Toggle Terminal`, `New Terminal Tab`, or `Terminal Settings`.
- Click `Open in Terminal` on a background process in `bg-processes-popover`, an inline `terminal_*` tool card, or a `TerminalHandoffCard`.
- Open `Settings → Tools → Terminal` to configure detected OS shells, clean agent profile mode, WSL allowance, OS containment, and custom shell profiles.

## Driving it with drive-seri

Preconditions: Fresh `drive-seri.mjs exec --run phase17-terminal-e2e --steps <steps.json>` run against the compiled `seri-desk` debug binary with an isolated `SERI_DATA_DIR`.

- Cold boot check: `wait --testid header-terminal-toggle-btn`, `wait --testid terminal-split-pane --absent`, `eval-assert` confirming zero `xterm` resources loaded, then `screenshot`.
- Explicit open & live command: `click --testid header-terminal-toggle-btn`, `wait --testid terminal-split-pane`, `type-text --testid terminal-xterm-stage --text "echo SERI_E2E_OK_2026" --enter`, open search (`click --testid terminal-search-toggle-btn`) + `fill --testid terminal-search-input --value "SERI_E2E_OK_2026"` -> `terminal-search-status` shows `Match`, then `screenshot`.
- OS shell picker & multi-tab: `click --testid terminal-shell-picker-btn`, `wait --testid terminal-shell-picker-menu`, capture `screenshot`, spawn a second shell tab, assert `<= 1` active WebGL canvas inside `terminal-xterm-stage`.
- Burst responsiveness: `type-text` running a 5,000-line echo loop while filling `chat-composer-input`, confirming immediate text entry and zero UI freeze, capture `screenshot`.
- Settings & Diagnostics persistence: open `Settings → Tools → Terminal`, toggle `terminal-load-profile-toggle`, open `Diagnostics` and verify `native-terminal` is `ok`, capture `screenshot`, close terminal pane (`terminal-split-hide-btn`), `restart-app`, verify `terminal-split-pane` stays absent and `terminal-load-profile-toggle` persists `aria-checked="true"`.

## Gotchas

- Always switch Seri to dark mode (`localStorage.setItem("seri.theme", "dark")` or via Settings) when validating dark theme contrast in screenshots, or test both light and dark.
- Give the first ConPTY shell spawn ~1.5–2.5s before sending `type-text` so the shell prompt finishes initializing cleanly.
- Always run through `exec` mode on Windows so `stop` kills both Vite and `seri-desk` PIDs inside `finally`.

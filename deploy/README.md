# Running Seri 24/7 (`seri-daemon`)

`seri-daemon` runs the full Seri backend (Remote Companion Host for phones/laptops, E2EE multi-computer sync, WhatsApp/Telegram/Slack/Discord bridges, and scheduled automations) **without opening a GUI window**.

## 1. Build `seri-daemon` + mobile PWA assets

```bash
pnpm build
cd src-tauri && cargo build --release --bin seri-daemon
```

The binary is at `src-tauri/target/release/seri-daemon` and the mobile PWA static bundle is at `dist/`.

## 2. Mac Mini / macOS 24/7 (`launchd`)

1. Copy `seri-daemon` to `/usr/local/bin/seri-daemon` and `dist/` to `/usr/local/share/seri/dist`.
2. Link it to your desktop Seri vault (zero cloud required):
   ```bash
   seri-daemon join-computer "seri-peer://v1/..."
   ```
3. Pair your phone from Terminal (prints a scannable QR code + confirmation code):
   ```bash
   seri-daemon pair --static-dir /usr/local/share/seri/dist --public-url https://mac-mini.your-tailnet.ts.net
   ```
4. Install the LaunchAgent so it starts automatically on reboot:
   ```bash
   cp deploy/com.seriora.seri-daemon.plist ~/Library/LaunchAgents/
   launchctl load -w ~/Library/LaunchAgents/com.seriora.seri-daemon.plist
   ```

## 3. Linux VPS / Mini PC (`systemd` + Tailscale HTTPS)

1. Encrypt a vault passphrase with `systemd-creds` (no plaintext secrets on disk):
   ```bash
   printf 'choose-a-strong-passphrase' | sudo systemd-creds encrypt \
     --name=seri-vault-passphrase - /etc/credstore.encrypted/seri-vault-passphrase
   ```
2. Expose port `47892` privately over Tailscale HTTPS (required for iOS/Android "Add to Home Screen" PWA):
   ```bash
   tailscale serve --bg https / http://127.0.0.1:47892
   ```
3. Copy `deploy/seri-daemon.service` to `/etc/systemd/system/seri-daemon@.service`, enable it, and pair your phone via `seri-daemon pair`.

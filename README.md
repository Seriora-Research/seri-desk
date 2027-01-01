# Seri Desktop

Seri es una aplicación de escritorio **local-first** para conversar con modelos de IA y trabajar con proyectos locales. Está construida con **Tauri v2, Rust, React y TypeScript**. No requiere una cuenta de Seri ni un servicio alojado: la aplicación guarda sus datos localmente y usa el almacén seguro del sistema operativo para las API keys y los tokens OAuth.

Versión actual **`v0.11.0`** (pre-1.0 en desarrollo activo). Algunas funciones necesitan un proveedor, un modelo local o una herramienta externa configurada por el usuario.

## Descarga (Beta)

Los instaladores precompilados para Windows (`.exe`), macOS (`.dmg`) y Linux (`.deb` / `.AppImage`) se publican en [GitHub Releases](https://github.com/Seriora-Research/seri-desk/releases).

> Nota: Las compilaciones beta aún no cuentan con firma OS (Windows Authenticode / Apple Developer ID), por lo que SmartScreen o Gatekeeper pueden mostrar una advertencia en el primer inicio.

## Capacidades principales

- **Proyectos, sesiones e hilos integrados (Rail × Spine):** organiza conversaciones y carpetas raíz por proyecto (más `General`), adjunta integraciones o servidores MCP custom como sub-hilos con delegación activa y sandboxing real (`Scoped tools only`) — ahora también proponibles directamente desde el chat padre mediante `InterruptGate` con tarjeta editable inline —, guarda **Blueprints** reutilizables de árboles de agentes, personaliza el Sidebar (agrupación, orden, filtros, menú contextual y tarjeta de estado) y conserva borradores por conversación.
- **Diseño global borderless (`Obsidian Deep` & `Paper Exact`):** paleta cálida unificada en modo oscuro (`#060605`) y modo papel claro (`#f4f1ea`) sin bordes decorativos en toda la aplicación, incluyendo la ventana de arranque/updater, Settings, modales, Sidebar y hubs.
- **Chat:** streaming, cambio de modelo, imágenes adjuntas (tira compacta superior derecha y vista previa/descarga de imágenes locales en el visor integrado), búsqueda de historial, compactación, fork de sesiones y cola de mensajes con steering cooperativo.
- **Trabajo con código y terminal nativa integrada (``Ctrl+` `` / `⌘J`):** lectura, búsqueda, creación y edición de archivos con diffs; ejecución controlada de shell; panel dividido derecho `@xterm/xterm` con carga diferida (0 KB al inicio), detección de shells del SO (`pwsh`, PowerShell, Git Bash, `cmd`, WSL, `zsh`, `bash`, `fish` y perfiles custom), 8 herramientas `terminal_*` unificadas con `bg_*`, handoff zero-knowledge para contraseñas/2FA, contención OS (Windows Job Objects, macOS Seatbelt SBPL y Linux Landlock), checkpoints y `/undo`.
- **Acceso móvil, sincronización E2EE y daemon 24/7 (`Settings → Devices`):** Companion Host opcional (0 puertos abiertos por defecto) con PWA móvil por QR + código de confirmación de 6 caracteres, sincronización E2EE (`XChaCha20-Poly1305`) entre computadoras vía carpeta sincronizada, Google Drive `appDataFolder`, S3/R2, WebDAV o P2P directo (`iroh`), conexión en vivo a un host siempre encendido y binario headless `seri-daemon` (bóveda cifrada Argon2id + XChaCha20-Poly1305 y plantillas `systemd`/`launchd`).
- **Permisos:** modos `Read-Only`, `Ask`, `Auto` y `Turbo` (con presets por conversación), y reglas separadas para archivos, shell, red, MCP y conectores (`Connector Read` / `Connector Write`).
- **Modelos (`Settings → Models & Accounts`):** pestañas `Subscriptions`, `API Keys` (con Smart Paste que detecta el proveedor por prefijo), `Local & Custom` y `Model Catalog`; suscripciones vía runtimes oficiales locales — ChatGPT por Codex App Server (`codex`), Grok Build por ACP (`grok`) y Google Antigravity (`agy`) — con cuentas Personal/Work aisladas; agregadores y endpoints locales compatibles con OpenAI.
- **MCP Apps:** las herramientas MCP que declaran UI interactiva (`ui://`) se renderizan como tarjetas dentro del chat o en un panel dividido, aisladas en un iframe `seri-mcp-app://` con CSP por recurso y sin acceso al IPC de Tauri.
- **Voz y dictado:** dictado local con Whisper o remoto BYOK (OpenAI, Groq, Gemini o endpoint compatible), reutilizado también para transcribir notas de voz entrantes desde mensajería.
- **Workspace de Integraciones (`Sidebar → Integrations`, 125 conectores nativos, Remote MCP y Public MCP):**
  - **120 apps SaaS en 1 click (OAuth 2.1 CIMD + DCR y Public MCP sin auth):** catálogo paginado por categorías con búsqueda bilingüe (ES/EN) por nombre y palabras clave cubriendo **Finance & Billing (22)** (La Pyme ERP/ARCA-AFIP, Mercado Pago, Stripe, PayPal, Square, Wise, Mercury, Ramp, Holded, Expensify, Paddle, Polar, RevenueCat, Mollie, Airwallex, Orb, ChartMogul, Baremetrics, Gusto, Remote, Plaid y **Deel** por Public MCP sin credenciales), **Business, Sales & Support (19)** (Tiendanube, HubSpot, Pipedrive, Attio, Close, Apollo.io, Clay, Intercom, Help Scout, Zapier, Make, Calendly, Cal.com, Klaviyo, Mailchimp, Brevo, Customer.io, Ahrefs, Semrush), **Productivity & Knowledge (21 + Google Workspace)** (Linear, Notion, Atlassian Jira/Confluence, Asana, ClickUp, monday.com, Airtable, Todoist, Granola, Dropbox, Box, PandaDoc, Trello, Coda, Tally, Jotform, Fireflies.ai, Read AI, Basecamp, BambooHR, Shortcut), **Product & Design (14)** (Figma, Canva, Miro, Webflow, Framer, ElevenLabs, Mux, Productboard, Dovetail, Lucid, Whimsical, Wix, Contentful, Cloudinary), **Developer & Cloud (38)** (GitHub, GitLab, Sentry, Vercel, Cloudflare, Supabase, Neon, Netlify, Render, Railway, DigitalOcean, Upstash, Clerk, Resend, Prisma, Turso, PlanetScale, Convex, MongoDB Atlas, Sanity, Grafana, Datadog, Honeycomb, PostHog, Amplitude, Mixpanel, incident.io, LaunchDarkly, Snyk, Axiom, Better Stack, New Relic, CircleCI, Buildkite, Algolia, Jam, Hex, Fly.io) y **Research & Docs (6)** (Context7, Firecrawl, Exa, Hugging Face, Tavily y **DeepWiki** por Public MCP sin credenciales) — sin backend alojado.
  - **Google Workspace (`Gmail`, `Calendar`, `Drive`, `Tasks`):** OAuth 2.0 PKCE local en 1 click (con toggle Read-Only, importación local desde `gws`/`gcloud` y override BYO), borradores seguros en Gmail (nunca auto-envía) y refresh automático en el llavero del SO.
  - **Chat Bridges bidireccionales:** **Telegram** *(long-polling outbound)*, **Slack** *(Socket Mode + App Manifest 1-click + Block Kit o Slack MCP)*, **Discord** *(Gateway WSS v10 + botones nativos)* y **WhatsApp** *(WhatsApp Agent Platform oficial)* — con pairing en DM o canales de servidor/grupo (*Paired Channels*), política de permisos configurable (*Follow chat permissions*), auto-vinculación de sub-hilos 2-way, enrutamiento por proyecto y switchboard de 1 bot, todos outbound sin webhooks ni puertos abiertos.
  - **Aprobaciones remotas, notas de voz y cero duplicación MCP:** chatea desde el móvil, envía notas de voz y resuelve aprobaciones puntuales (`Allow Once` / `Deny`) en DM; `Plugins & Custom MCP` detecta automáticamente endpoints ya cubiertos por `Integrations` (incluyendo subdominios `*.mcp.*` y los 8 endpoints oficiales `*.googleapis.com/mcp/v1`) para evitar duplicar herramientas.
- **Automations Hub (`Sidebar → Automations` y `/schedule`):** creación en lenguaje natural en cualquier idioma (drafter LLM-first con validación determinista en Rust, título editable inline y fallback offline instantáneo), plantillas, selector visual de horarios, entrega proactiva a Seri Inbox / Telegram / WhatsApp / Slack, soporte read-only para conectores y Custom MCP aprobados, mutaciones en espera vía **Review Inbox** con aprobación en 1 click, watchers de integraciones a 0 tokens, paridad con Reflexes y bandeja del sistema activa por defecto con recuperación ante suspensión.
- **Planificación y extensiones:** `/plan`, Todo List, artifacts, skills, memoria, hooks, plugins y Custom MCP.
- **Sesiones avanzadas:** `/arena`, `/persistent`, `/swarm` y `/reflex`.
- **Herramientas opcionales:** LSP para diagnósticos y símbolos, navegador mediante CDP, búsqueda web, Google Antigravity mediante `agy acp` y notificaciones/tray del sistema.

Las funciones de red usan el proveedor que se configure. Un modelo local no se sustituye silenciosamente por un proveedor en la nube si falla.

## Requisitos de desarrollo

- Windows, macOS o Linux.
- **Node.js 20.19 o posterior**, o Node.js 22.12 o posterior.
- **pnpm 12.21.0**. La versión está fijada en `package.json`.
- **Rust estable** y Cargo.
- Dependencias del sistema de [Tauri v2](https://v2.tauri.app/start/prerequisites/), incluido el WebView correspondiente a tu sistema.

Para las funciones opcionales, instala además solo lo que vayas a usar:

| Función | Requisito y configuración |
| --- | --- |
| API de un proveedor | Añade la API key en `Settings → Providers`. No la guardes en archivos `.env` ni en el repositorio. |
| OpenRouter o Vercel AI Gateway | Configura la credencial y el proveedor en `Settings → Providers`. |
| ChatGPT (Codex) o Grok Build por suscripción | Instala el CLI oficial (`npm i -g @openai/codex` para `codex`, o `grok`) y conecta una o más cuentas en `Settings → Models & Accounts → Subscriptions`. Cada cuenta usa un perfil aislado (`CODEX_HOME` / `GROK_HOME`). No se usa una API key como sustituto silencioso. |
| Modelos locales | Ejecuta Ollama, LM Studio, llama.cpp u otro servidor compatible y añádelo en `Settings → Local Models`. Ejemplos: `http://127.0.0.1:11434`, `http://127.0.0.1:1234/v1` o `http://127.0.0.1:8000/v1`, según el servidor. |
| Google AI Ultra / Antigravity | Instala el CLI oficial `agy`, inicia sesión con `agy acp --login` y deja `agy` en `PATH`, o indica su ruta en `Settings → Models & Accounts → Subscriptions`. |
| LSP | Instala el servidor del lenguaje que quieras analizar y configúralo en `Settings → LSP`. La compatibilidad incluye Rust, TypeScript, Python, Go y C/C++. |
| Navegador CDP | Instala Chrome, Edge, Brave o Chromium y configura el navegador en `Settings → Browser`. Seri se conecta al navegador instalado; no descarga otro. |
| Búsqueda web | Configura el proveedor disponible en `Settings → Models & Accounts` (por ejemplo, Tavily, Brave o una instancia SearXNG). |
| Integraciones SaaS (120 apps Remote & Public MCP) | Conéctalas en `Sidebar → Integrations` con OAuth 2.1 en el navegador, Public MCP sin credenciales (DeepWiki y Deel) o `gh auth token` / API Key donde aplique. Los tokens se guardan en el llavero del SO. |
| Terminal nativa integrada | Detección automática de shells del SO (`pwsh`, PowerShell, Git Bash, `cmd`, WSL, `zsh`, `bash`, `fish`) o perfil custom en `Settings → Extensions & Tools → Terminal`. |
| Acceso móvil, sync E2EE y `seri-daemon` 24/7 | Opt-in en `Settings → Devices` (QR para PWA móvil, carpeta sincronizada, Google Drive `appDataFolder`, S3/R2, WebDAV o P2P `iroh`) o compila `seri-daemon` con `cargo build --release --bin seri-daemon` (ver `deploy/`). |
| Google Workspace (Gmail, Calendar, Drive, Tasks) | Conéctalo en `Sidebar → Integrations` con *Sign in with Google* (OAuth 2.0 PKCE local) o importa tu sesión de `gws` / `gcloud` CLI en 1 click. |
| Chat Bridges (Telegram, Slack, Discord, WhatsApp) | Configúralos en `Sidebar → Integrations` sin abrir puertos ni webhooks: token de `@BotFather` (Telegram), App Manifest + Socket Mode (Slack), Bot Token sobre Gateway WSS (Discord) o API key de *WhatsApp → Settings → Agents* (beta oficial de Meta). |
| Voz y notas de voz | Configura Whisper local o STT BYOK (OpenAI, Groq, Gemini o Custom) en `Settings → Extensions & Tools → Voice`. |
| Plugins y Custom MCP | Añade servidores MCP `stdio`/HTTP custom, plugins y skills en `Settings → Extensions & Tools → Plugins & Custom MCP` y revisa sus permisos antes de activarlos. |

## Instalación y ejecución

Desde la raíz del repositorio:

```bash
pnpm install
pnpm tauri dev
```

`pnpm tauri dev` inicia Vite mediante la configuración de Tauri y abre la aplicación de escritorio. Para usar solo el frontend en el navegador:

```bash
pnpm dev
```

Después de abrir Seri:

1. Ve a `Settings` y configura un proveedor o un modelo local.
2. Crea un proyecto y selecciona sus carpetas raíz.
3. Elige el modo de permisos. `Ask` es el punto de partida más prudente.
4. Escribe una tarea en el chat o usa un comando slash.

## Comandos slash disponibles

- `/plan <tarea>`: prepara un plan antes de ejecutar cambios.
- `/ask <tarea>`, `/auto <tarea>`, `/turbo <tarea>` y `/readonly <tarea>`: ejecutan la tarea con el modo de permisos indicado.
- `/schedule <descripción>` y `/automate <descripción>`: diseñan y proponen una automatización desde el chat.
- `/agent`: crea una sesión de agente con `@handle`, modelo dedicado o aislamiento en Git worktree.
- `/compact`: compacta el historial de la conversación.
- `/undo`: intenta deshacer el último cambio registrado en un checkpoint.
- `/new`: crea una sesión nueva.
- `/evolve`: abre la evolución de la política a partir de sesiones anteriores.
- `/reflex`: abre o compila procedimientos Reflex.
- `/arena <tarea>`: compara modelos configurados en un entorno aislado.
- `/persistent <objetivo>`: ejecuta un objetivo en varios ciclos con verificación.
- `/swarm <tarea>`: divide la tarea entre workers coordinados.

La disponibilidad real de cada flujo depende de los modelos, permisos e integraciones configurados.

## Scripts del proyecto

Estos scripts están definidos en `package.json`:

| Comando | Uso |
| --- | --- |
| `pnpm dev` | Inicia el servidor de desarrollo de Vite. |
| `pnpm build` | Genera el build del frontend. |
| `pnpm typecheck` | Comprueba TypeScript sin emitir archivos. |
| `pnpm lint` | Ejecuta Biome sobre `src`. |
| `pnpm test` | Ejecuta Vitest una vez. |
| `pnpm tauri dev` | Ejecuta la aplicación Tauri en desarrollo. |
| `pnpm tauri build` | Construye los paquetes de escritorio de Tauri. |

Comprobaciones del backend Rust, desde `src-tauri`:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Comprobación completa del frontend:

```bash
pnpm typecheck
pnpm lint
pnpm test
pnpm build
```

## Seguridad y datos locales

- Las credenciales y tokens OAuth se guardan exclusivamente en el almacén seguro del sistema operativo (o en `secrets.vault.enc` cifrado con Argon2id + XChaCha20-Poly1305 en servidores headless con `seri-daemon`); SQLite recibe datos redactados.
- Outbound DLP bloquea o redacta secretos antes de enviar argumentos a conectores externos, respuestas hacia chats o RPCs remotos.
- Los Chat Bridges aplican `default-deny` por ID inmutable de plataforma (con confirmación local en Desktop), aislamiento contra prompt injection y aprobaciones remotas limitadas a DM 1:1 (`Allow Once` / `Deny` con nonce de un solo uso).
- Los permisos de shell y terminal nativa no conceden una aprobación global e ilimitada por defecto; las terminales del agente aplican contención a nivel de SO (Windows Job Objects, macOS Seatbelt SBPL y Linux Landlock) y cuarentena zero-knowledge en prompts de contraseñas.
- Los rails contra borrados destructivos, escape del proyecto, túneles inversos y acceso a metadatos de nube permanecen activos también en `Auto`.
- `/undo` usa checkpoints y un Write Ledger para evitar borrar cambios externos al registro de Seri.
- Revisa las solicitudes de permisos, las propuestas de memoria/skills, los hooks, plugins, integraciones y servidores MCP antes de aprobarlos.

## Estructura del proyecto

- `src/`: interfaz React/TypeScript y tipos generados en `src/bindings/tauri.ts`.
- `src-tauri/`: aplicación Tauri (`seri-desk`), binario headless (`seri-daemon`) y crates Rust (`seri-core`, `seri-providers`, `seri-tools`, `seri-terminal`, `seri-storage`, `seri-extensions`, `seri-voice`, `seri-connectors`, `seri-remote` y `seri-sync`).

Los bindings de `src/bindings/tauri.ts` son generados desde Rust; no deben editarse manualmente.

## Licencia

Distribuido bajo la licencia MIT. Consulta [LICENSE](LICENSE) para más detalles.

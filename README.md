# Seri Desktop

Seri es una aplicación de escritorio **local-first** para conversar con modelos de IA y trabajar con proyectos locales. Está construida con **Tauri v2, Rust, React y TypeScript**. No requiere una cuenta de Seri ni un servicio alojado: la aplicación guarda sus datos localmente y usa el almacén seguro del sistema operativo para las API keys y los tokens OAuth.

Versión actual **`v0.6.0`** (pre-1.0 en desarrollo activo). Algunas funciones necesitan un proveedor, un modelo local o una herramienta externa configurada por el usuario.

## Descarga (Beta)

Los instaladores precompilados para Windows (`.exe`), macOS (`.dmg`) y Linux (`.deb` / `.AppImage`) se publican en [GitHub Releases](https://github.com/Seriora-Research/seri-desk/releases).

> Nota: Las compilaciones beta aún no cuentan con firma OS (Windows Authenticode / Apple Developer ID), por lo que SmartScreen o Gatekeeper pueden mostrar una advertencia en el primer inicio.

## Capacidades principales

- **Proyectos y sesiones:** organiza conversaciones y carpetas raíz por proyecto; también incluye el proyecto `General`.
- **Chat:** streaming, cambio de modelo, imágenes cuando el proveedor las admite, búsqueda de historial, compactación y fork de sesiones.
- **Trabajo con código:** lectura, búsqueda, creación y edición de archivos con diffs; ejecución controlada de shell; checkpoints y `/undo`.
- **Permisos:** modos `Read-Only`, `Ask` y `Auto`, con reglas separadas para archivos, shell, red, MCP y conectores (`Connector Read` / `Connector Write`).
- **Modelos:** API keys, agregadores, suscripciones OAuth y endpoints locales compatibles con OpenAI.
- **Voz y dictado:** dictado local con Whisper o remoto BYOK (OpenAI, Groq, Gemini o endpoint compatible), reutilizado también para transcribir notas de voz entrantes desde mensajería.
- **Integraciones externas (`Settings → Integrations`, 15 conectores nativos y Remote MCP):**
  - **Apps SaaS Remote MCP en 1 click (OAuth 2.1 CIMD + DCR):** **Linear** *(Read-Only + API Key)*, **Notion**, **GitHub** *(import 1-click desde `gh auth token` o OAuth)*, **Sentry**, **Vercel**, **Cloudflare**, **Supabase** *(Read-Only)*, **PostHog** *(EU + API Key)*, **Figma** y **Atlassian** *(Jira + Confluence)* — sin backend alojado.
  - **Google Workspace (`Gmail`, `Calendar`, `Drive`, `Tasks`):** OAuth 2.0 PKCE local en 1 click (con toggle Read-Only, importación local desde `gws`/`gcloud` y override BYO), borradores seguros en Gmail (nunca auto-envía) y refresh automático en el llavero del SO.
  - **Chat Bridges bidireccionales:** **Telegram** *(long-polling outbound)*, **Slack** *(Socket Mode + App Manifest 1-click + Block Kit o Slack MCP)*, **Discord** *(Gateway WSS v10 + botones nativos)* y **WhatsApp** *(WhatsApp Agent Platform oficial)* — todos outbound, sin webhooks ni puertos abiertos.
  - **Aprobaciones remotas, notas de voz y cero duplicación MCP:** chatea desde el móvil, envía notas de voz y resuelve aprobaciones puntuales (`Allow Once` / `Deny`) en DM; `Plugins & Custom MCP` detecta automáticamente endpoints ya cubiertos por `Integrations` (incluyendo subdominios `*.mcp.*` y los 8 endpoints oficiales `*.googleapis.com/mcp/v1`) para evitar duplicar herramientas.
- **Planificación y automatización:** `/plan`, Todo List, artifacts, skills, memoria, hooks, tareas programadas (incluyendo consultas `read-only` a conectores), plugins y MCP.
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
| ChatGPT/Codex o Grok por suscripción | Conecta la suscripción en `Settings → Subscriptions`. No se usa una API key como sustituto silencioso. |
| Modelos locales | Ejecuta Ollama, LM Studio, llama.cpp u otro servidor compatible y añádelo en `Settings → Local Models`. Ejemplos: `http://127.0.0.1:11434`, `http://127.0.0.1:1234/v1` o `http://127.0.0.1:8000/v1`, según el servidor. |
| Google AI Ultra / Antigravity | Instala el CLI oficial `agy`, inicia sesión con `agy acp --login` y deja `agy` en `PATH`, o indica su ruta en `Settings → Subscriptions`. |
| LSP | Instala el servidor del lenguaje que quieras analizar y configúralo en `Settings → LSP`. La compatibilidad incluye Rust, TypeScript, Python, Go y C/C++. |
| Navegador CDP | Instala Chrome, Edge, Brave o Chromium y configura el navegador en `Settings → Browser`. Seri se conecta al navegador instalado; no descarga otro. |
| Búsqueda web | Configura el proveedor disponible en `Settings → Models & Accounts` (por ejemplo, Tavily, Brave o una instancia SearXNG). |
| Integraciones SaaS (Linear, Notion, GitHub, Sentry, Vercel, Cloudflare, Supabase, PostHog, Figma, Atlassian) | Conéctalas en `Settings → Integrations` con OAuth 2.1 en el navegador (o `gh auth token` para GitHub). Los tokens se guardan en el llavero del SO. |
| Google Workspace (Gmail, Calendar, Drive, Tasks) | Conéctalo en `Settings → Integrations` con *Sign in with Google* (OAuth 2.0 PKCE local) o importa tu sesión de `gws` / `gcloud` CLI en 1 click. |
| Chat Bridges (Telegram, Slack, Discord, WhatsApp) | Configúralos en `Settings → Integrations` sin abrir puertos ni webhooks: token de `@BotFather` (Telegram), App Manifest + Socket Mode (Slack), Bot Token sobre Gateway WSS (Discord) o API key de *WhatsApp → Settings → Agents* (beta oficial de Meta). |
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
- `/ask <tarea>`, `/auto <tarea>` y `/readonly <tarea>`: ejecutan la tarea con el modo de permisos indicado.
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

- Las credenciales y tokens OAuth se guardan exclusivamente en el almacén seguro del sistema operativo; SQLite recibe datos redactados.
- Outbound DLP bloquea o redacta secretos antes de enviar argumentos a conectores externos o respuestas hacia chats.
- Los Chat Bridges aplican `default-deny` por ID inmutable de plataforma (con confirmación local en Desktop), aislamiento contra prompt injection y aprobaciones remotas limitadas a DM 1:1 (`Allow Once` / `Deny` con nonce de un solo uso).
- Los permisos de shell no conceden una aprobación global e ilimitada por defecto.
- Los rails contra borrados destructivos, escape del proyecto, túneles inversos y acceso a metadatos de nube permanecen activos también en `Auto`.
- `/undo` usa checkpoints y un Write Ledger para evitar borrar cambios externos al registro de Seri.
- Revisa las solicitudes de permisos, las propuestas de memoria/skills, los hooks, plugins, integraciones y servidores MCP antes de aprobarlos.

## Estructura del proyecto

- `src/`: interfaz React/TypeScript y tipos generados en `src/bindings/tauri.ts`.
- `src-tauri/`: aplicación Tauri y crates Rust (`seri-core`, `seri-providers`, `seri-tools`, `seri-storage`, `seri-extensions`, `seri-voice` y `seri-connectors`).

Los bindings de `src/bindings/tauri.ts` son generados desde Rust; no deben editarse manualmente.

## Licencia

Distribuido bajo la licencia MIT. Consulta [LICENSE](LICENSE) para más detalles.

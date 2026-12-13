# Fase 11 — Browser Nativo vía Chrome DevTools Protocol (CDP)

## 1. Objetivo

Dar a Seri Desktop capacidad real de **navegación, inspección visual e interacción web** (al nivel de Antigravity y Claude Computer Use), tanto para **auto-verificación visual de apps locales (`localhost`)** como para **tareas de asistente personal en sitios JS-rendered**, manteniendo el binario nativo liviano y bajo control humano estricto:

* **Sin bundlear 400 MB de Playwright/Chromium:** Rust descubre y controla el navegador basado en Chromium ya instalado en la máquina (**Microsoft Edge**, **Google Chrome**, **Brave** o **Chromium**) hablando **Chrome DevTools Protocol (CDP)** directo por WebSocket.
* **Perfil aislado efímero:** cada sesión de browser arranca con un `--user-data-dir` temporal aislado (destruido al cerrar la sesión o la app), protegiendo las cookies, sesiones bancarias y contraseñas del perfil personal del usuario.
* **Accessibility Tree (`AXTree`) primero:** en vez de devolver cientos de kilobytes de HTML crudo, `browser_snapshot` serializa un árbol de accesibilidad compacto con referencias cortas (`[e1]`, `[e2]`, …) para que el agente haga click/type con precisión y mínimo consumo de tokens, complementado con `browser_screenshot` almacenado en `ArtifactStore` para modelos con visión.

---

## 2. Invariantes de Seguridad y Compliance (Fail-Closed)

Reutilizando las primitivas de seguridad existentes en `seri-tools` y `seri-extensions`:

1. **Rails de red no desactivables:**
   * Bloqueo duro en todo modo de permisos de esquemas peligrosos (`file://`, `chrome://`, `edge://`, `about:`, `javascript:`, `data:`) y hosts de metadata cloud (`169.254.169.254`, `metadata.google.internal`, `metadata.goog`, `metadata.azure.com`, `instance-data`).
   * Validación DNS + IPs privadas heredada de `seri-tools::tools::web::is_blocked_ip`, con soporte explícito y controlado para **`localhost` / `127.0.0.1` / `[::1]`** únicamente cuando el usuario lo habilita (por defecto permitido para desarrollo local, con aviso claro en permisos).
2. **Permisos por nivel de riesgo vía `InterruptGate`:**
   * **Navegación / lectura (`browser_open`, `browser_snapshot`, `browser_screenshot`, `browser_scroll`):** sigue la política de categoría `web` (en `Ask` pide permiso por dominio; en `Auto` fluye sin fricción sobre dominios permitidos).
   * **Interacción mutante (`browser_click`, `browser_type`):** exige aprobación humana según política y nunca se auto-aprueba en páginas de pago/login sensible.
   * **Freno explícito ante CAPTCHA / anti-bot / pagos:** Seri nunca intenta resolver ni evadir CAPTCHAs, desafíos Cloudflare/Turnstile ni pantallas de pago; el agente se detiene y entrega el control al usuario en modo visible (`headed`).
3. **Defensa contra Prompt Injection web:** todo texto extraído del `AXTree` pasa por `seri_extensions::scan_for_injection` y se envuelve en delimitadores explícitos `<browser_page_content origin="..." untrusted="true">` + redacción de secretos antes de persistirse en SQLite.
4. **0 procesos de browser en reposo:** lazy launch en el primer `browser_open`, idle reaper a los 5 min, limpieza garantizada del proceso + `--user-data-dir` efímero al cancelar, cerrar sesión o salir de la app (`ProcessTreeGuard`).

---

## 3. Diseño Técnico

### 3.1 Motor CDP en Rust (`seri-tools::browser`)

* **Dependencia mínima:** `tokio-tungstenite` (WebSocket puro en Rust sobre Tokio, ~150 KB, cero Node/Playwright).
* **Módulo `seri-tools/src/browser/`:**
  * `detect.rs`: descubre ejecutables oficiales de Edge, Chrome, Brave o Chromium en rutas estándar de Windows, macOS y Linux (+ override de ruta personalizada en Settings).
  * `cdp.rs`: cliente WebSocket JSON-RPC 2.0 sobre `http://127.0.0.1:<ephemeral_port>/json/version` → `webSocketDebuggerUrl` con soporte para `Page`, `Runtime`, `DOM`, `Accessibility`, `Input` y `Emulation`.
  * `snapshot.rs`: convierte `Accessibility.getFullAXTree` en un árbol textual compacto (capado a presupuesto de tokens) asignando IDs estables de turno (`e1`, `e2`, …) mapeados a `backendDOMNodeId` para clicks/inputs exactos.
  * `manager.rs`: `BrowserManager` (`Arc` en `AppState`) con una sesión de browser aislada por `session_id` (máx. 2 instancias concurrentes), soporte `headless` (por defecto) o `headed` (visible para login/verificación humana), idle reaper de 5 min y borrado automático del perfil temporal.

### 3.2 Herramientas Nativas de Browser (`ToolSuite`)

| Tool | Read-only | Descripción |
| --- | --- | --- |
| `browser_open` | No (navega) | Abre/navega a una URL validada (`http`/`https`) esperando carga y devolviendo título + URL final + resumen compacto. |
| `browser_snapshot` | Sí | Captura el árbol de accesibilidad compacto con referencias `[e1]`, `[e2]` de botones, links, inputs y texto visible (escaneado por `scan_for_injection`). |
| `browser_click` | No | Hace click en una referencia `[eN]` del último snapshot usando coordenadas reales del `backendDOMNodeId` vía `Input.dispatchMouseEvent`. |
| `browser_type` | No | Enfoca `[eN]`, escribe texto (con opción `submit: true`) y devuelve el nuevo estado resumido. |
| `browser_scroll` | Sí | Desplaza la vista (`up`/`down`, delta acotado) y devuelve la posición actual. |
| `browser_screenshot` | Sí | Captura PNG del viewport, lo persiste como `ArtifactRecord` en `ArtifactStore` (`seri-artifact://`) y lo adjunta al turno para modelos con visión y vista previa inline en el chat. |
| `browser_close` | No | Cierra el navegador de la sesión y elimina el perfil temporal. |

### 3.3 IPC y UI Minimalista

* **Comandos IPC tipados (`tauri-specta`):**
  * `get_browser_runtime_status`: browser detectado (Edge/Chrome/Brave/Chromium), ruta, modo (`headless`/`headed`), `allow_localhost`, sesiones activas y errores recientes (nunca lanza el browser).
  * `update_browser_config`: guarda `enabled`, `headless`, `allow_localhost` y `custom_binary_path` en SQLite.
  * `close_session_browser`: botón de 1 click desde el header para cerrar el browser activo de una sesión.
* **UI Minimalista:**
  * En `ChatHeader`: pill sutil `Browser` con punto verde + botón `×` solo cuando la sesión tiene un browser abierto.
  * En `Worked for Ns >`: miniatura clicable cuando `browser_screenshot` produce un `seri-artifact://`.
  * En `Settings → Browser` (o sección dentro de Tools/Capabilities): estado del navegador detectado, switch `Headless / Visible`, toggle `Allow localhost` y ruta personalizada opcional.
  * En `Diagnostics`: chequeo no bloqueante `"browser-cdp"`.

---

## 4. Plan de PRs Atómicos (Fase 11)

### PR 1 — `feat/cdp-browser-engine` (Motor CDP WebSocket + Detección + AXTree)
* `seri-tools/src/browser/` (`detect.rs`, `cdp.rs`, `snapshot.rs`, `manager.rs`, `mod.rs`).
* Detección cross-platform de Edge/Chrome/Brave/Chromium, spawn con perfil efímero aislado + `ProcessTreeGuard`, cliente CDP WebSocket (`tokio-tungstenite`), parser de `AXTree` con refs `[eN]` y tests unitarios/integración con servidor WebSocket CDP mock determinístico.

### PR 2 — `feat/browser-tools-and-safety` (7 Tools + Rails + `ArtifactStore` + IPC)
* 7 tools (`browser_open`, `browser_snapshot`, `browser_click`, `browser_type`, `browser_scroll`, `browser_screenshot`, `browser_close`) integradas en `ToolSuite` + `PermissionGate` + `InterruptGate` + `scan_for_injection`.
* `BrowserManager` en `AppState` (lazy, 0 procesos al inicio, reaper 5 min, cleanup en delete session / quit).
* Comandos IPC `get_browser_runtime_status`, `update_browser_config`, `close_session_browser`, actualización de `src/bindings/tauri.ts` y chequeo `"browser-cdp"` en `Diagnostics`.

### PR 3 — `feat/browser-ui-and-settings` (UI Minimalista + Verificación Real)
* Sección minimalista de Browser en Settings, pill activa en `ChatHeader` para cerrar browser en 1 click, preview inline de screenshots en actividad de tools y tests Vitest.
* Verificación end-to-end en app desktop real (`verify-seri` con `SERI_DATA_DIR` aislado) abriendo una página HTTP local real desde el browser CDP, capturando `AXTree` + `browser_screenshot`, verificando bloqueo de `169.254.169.254`/`file://` y limpieza total del perfil temporal al cerrar.

---

## 5. Criterio de Done (End-of-Phase)

* **Checks obligatorios:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`.
* **Performance y limpieza:** 0 procesos de browser al inicio, perfil temporal 100 % eliminado al cerrar sesión/app, bundle inicial `< 450 kB` raw.
* **Verificación en app desktop real (`verify-seri`):** navegación real sobre Edge/Chrome local en perfil efímero, snapshot `AXTree`, screenshot persistido en `ArtifactStore` y rails SSRF/metadata verificados fail-closed.

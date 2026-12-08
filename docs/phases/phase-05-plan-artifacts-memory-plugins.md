# Fase 5 — Plan Artifacts, Subagents, Memory/Skills Review & Plugins/MCP

**Objetivo:** Completar la inteligencia del agente (Plan Mode con Artifacts interactivos en el chat, Todo List, Subagentes, Memoria + Archivist + Skills) y un **sistema de Plugins + MCP** escalable al estilo Cursor / Antigravity, gestionado con claridad desde el **Settings Modal**.

---

## 1. Plan Mode con Artifacts Interactivos en el Chat

Evolución visual del Plan Mode de `seri-agent`, diseñada para sentirse nativa en desktop:

* **Estado y seguridad:** toggle `Plan Mode` en el composer (`Ctrl/Cmd+Shift+P` o botón discreto). Mientras está activo, fuerza automáticamente `read-only` (elimina todos los tools mutantes) y expone `ask_plan_questions` + `submit_plan`.
* **Preguntas interactivas inline (`ask_user` y `ask_plan_questions`):**
  * Pasan por el `InterruptGate` unificado.
  * Se renderizan como **tarjetas interactivas limpias en el chat** con opciones clickeables (selección simple o múltiple según esquema), opción *"Otra respuesta..."* y botón cancelar.
  * El backend valida que la respuesta coincida con las opciones emitidas y devuelve resultado estructurado no-excepcional (`picked | other | cancelled`).
* **Plan Artifact interactivo en el chat:**
  * `submit_plan` guarda el plan en SQLite/artifacts del proyecto y termina la fase de planificación (`DoneReason::PlanSubmitted`).
  * En el chat aparece un **Artifact Card estructurado** (renderizado Markdown limpio, expandible a panel lateral si el plan es largo) con barra de acciones directa:
    * **`Aprobar y ejecutar`** → sale de Plan Mode e inicia el turno de ejecución inyectando el plan aprobado.
    * **`Pedir cambios`** → enfoca input inline de comentarios para iterar el plan (vuelve al agente con el feedback manteniendo la versión anterior visible).
    * **`Declinar`** → descarta el plan y vuelve a estado normal.

---

## 2. Todo List y Subagentes

### Todo List (`seri-core::todo`)
* Tool declarativo replace-all (`id`, `content`, `status: pending | in_progress | done`).
* Estado reconstruido directamente desde el historial de mensajes (cero tabla extra que se desincronice tras rewind o fork).
* Se muestra como un bloque colapsable discreto arriba del composer o dentro del turno activo.

### Subagentes (`seri-core::subagents`)
* Roles built-in (`explore`, `plan`) + agentes custom en `.seri/agents/*.md` o provistos por Plugins.
* **Routing por rol:** el usuario puede asignar modelos distintos por rol en Settings (ej. modelo rápido/local para `explore`, modelo frontier para `plan` o `code`). Si el modelo asignado falla al construirse, cae limpiamente al modelo de la sesión padre.
* **Límites e invariantes de `seri-agent`:**
  * Nesting máximo de **1 nivel** (un subagente nunca recibe `dispatch_subagents` ni `todo`).
  * Cap de `3` tareas por dispatch y `25` iteraciones por subagente.
  * **Concurrencia segura:** subagentes read-only corren en paralelo; subagentes con permisos de escritura se **serializan** automáticamente con snapshot previo de checkpoint.
  * Heredan políticas de permisos del padre pero nunca abren prompts interactivos bloqueantes.
  * Rollup automático de tokens y costo hacia el turno padre + **tarjeta/panel desplegable en el chat** mostrando el progreso en vivo de cada subagente.

---

## 3. Memoria, Background Archivist, Skills y Review Inbox en Settings

### Memoria + Archivist + Skills (`seri-extensions::memory`, `seri-extensions::skills`)
* **Tres alcances de memoria:** Global usuario (`USER.md`, cap 1.375 chars), Global general (`MEMORY.md`, cap 2.200 chars) y por Proyecto (`project/<id>/MEMORY.md`, cap 2.200 chars).
* **Separación estricta:** el agente principal **no** tiene `memory_write` ni `skill_write`. Un **Background Archivist** (subagente sin tools de FS ni shell) revisa el historial al alcanzar ≥ 10 tool calls, antes de compactar o tras inactividad, y propone actualizaciones o nuevos Skills (`SKILL.md`, cuerpo ≤ 8.000 chars).
* **Escaneo anti-inyección obligatorio (`injection_scan`):** toda propuesta de memoria o skill se rechaza si contiene credenciales, caracteres Unicode invisibles/bidi (Trojan Source), frases de prompt injection, rutas de persistencia (`~/.ssh`, `.bashrc`, `.git/hooks`, `HKEY_`) o manipulación de configuración de Seri.
* **Carga lazy de Skills:** `skill` tool bajo demanda con sustitución de argumentos; refresh automático al inicio de turno que solo reconstruye el *Session Context Tier* si cambió el catálogo (preserva prompt caching).

### Review Inbox Unificado (dentro del Settings Modal)
En lugar de comandos de terminal o banners invasivos en el chat:
* Un único almacén `review_proposals` en SQLite unifica propuestas pendientes de **Memoria** y **Skills** (eliminando la duplicación de `seri-agent`).
* El ícono de **Settings** muestra un badge numérico sutil cuando hay propuestas pendientes.
* En **Settings → Pending Review (Memory & Skills):**
  * Lista ordenada por fecha y alcance (Global / Proyecto) con tabs `Pendientes` y `Memoria actual / Skills activos` (editables a mano por el usuario).
  * **Diff visual lado a lado** (`similar`) con **protección TOCTOU** (verifica antes de aplicar que el archivo en disco no haya cambiado desde que se previsualizó).
  * Acciones limpias: `Aprobar`, `Editar y aprobar`, `Rechazar`, más toggles para activar/desactivar el Background Archivist o la aprobación obligatoria.

---

## 4. Rules Dinámicas (`seri-extensions::rules`)

* Carga archivos `*.mdc` globales, del Proyecto (`.seri/rules/`) o provenientes de Plugins habilitados.
* Dos modos: `alwaysApply: true` (inyectada en *Session Context Tier*) o por `globs` (evaluada con `globset` al finalizar cada fase de tools sobre los archivos leídos/editados e inyectada **una sola vez por sesión** sin romper el prefijo cacheable del prompt).

---

## 5. MCP Client Seguro (`seri-extensions::mcp`)

* **Dos transportes soportados:**
  1. **HTTP / Streamable HTTP** (remoto, solo `https:`) con OAuth 2.0 PKCE reutilizando el `OAuthSessionManager` y el servidor loopback en `127.0.0.1` de Fase 2.
  2. **`stdio` local** (comandos locales como servidores MCP de filesystem, DB, Figma, GitHub, etc.), sujeto a aprobación explícita del usuario antes de lanzar el proceso por primera vez.
* **Invariantes de seguridad heredadas de `seri-agent`:**
  * `McpEndpoint` redacta userinfo y query params sensibles en todos los logs y errores.
  * **Identity-bound cache:** el catálogo cacheado se invalida si cambian `url`/`headers` (HTTP) o `command`/`args` (`stdio`).
  * **Tool Fingerprinting (anti rug-pull):** las aprobaciones persistentes de tools MCP se anclan a `sha256(name, description, input_schema)[0..12]`. Si un servidor muta la descripción o el schema de un tool, el permiso queda revocado y vuelve a pedir confirmación.
  * **Registro directo por tool con JSON Schema completo** (evitando la pérdida de validación de tipos del multiplexer genérico).

---

## 6. Sistema de Plugins (Estilo Cursor / Antigravity)

Arquitectura unificada para instalar, compartir y activar/desactivar capacidades sin tocar el código fuente:

* **Formato `Plugin Bundle`:** una carpeta (instalada desde directorio local o repo Git) con un manifiesto `plugin.json`:
  ```json
  {
    "id": "my-org/postgres-kit",
    "name": "Postgres Kit",
    "version": "1.0.0",
    "description": "Skills, rules and MCP server for Postgres workflows",
    "provides": {
      "skills": ["skills/*/SKILL.md"],
      "rules": ["rules/*.mdc"],
      "agents": ["agents/*.md"],
      "mcp": "mcp/servers.yaml",
      "hooks": "hooks/hooks.yaml"
    }
  }
  ```
* **Alcance y precedencia:**
  1. Plugins **Globales** (habilitados en toda la app)
  2. Plugins **por Proyecto** (habilitados/deshabilitados individualmente en cada Proyecto)
  3. Archivos sueltos del Proyecto en `.seri/` (sobrescriben por nombre si hay colisión; descubrimiento opcional de compatibilidad para `.cursor/rules/`).
* **Confianza unificada:** instalar o activar un plugin que incluya servidores MCP `stdio` o `hooks` presenta un resumen claro de capacidades y solicita confirmación antes de ejecutar código externo.
* **UI en Settings → Plugins & MCP:** lista limpia con búsqueda, switch ON/OFF (global o por proyecto), botón `Instalar desde carpeta / Git URL`, vista de detalle de lo que aporta cada plugin (cuántos skills, rules, agentes, MCPs, hooks) y botón conectar OAuth / estado de conexión de cada servidor MCP.

---

## Criterio de Done (Fase 5)

- [ ] Flujo Plan Mode end-to-end en UI: activar Plan Mode → responder preguntas inline → revisar Plan Artifact en el chat → `Pedir cambios` / `Aprobar y ejecutar` / `Declinar`.
- [ ] Subagentes probados con concurrencia (lecturas paralelas, escrituras serializadas) y rollup de costo/tokens.
- [ ] Background Archivist genera propuestas de memoria/skill, `injection_scan` bloquea vectores maliciosos (tests unitarios cubriendo las 5 categorías), y el usuario aprueba/rechaza con diff + TOCTOU desde **Settings → Pending Review**.
- [ ] MCP HTTP (OAuth) y `stdio` funcionando con invalidación automática de permisos ante cambio de fingerprint.
- [ ] Al menos 1 Plugin Bundle completo (`plugin.json` con skill + rule + MCP) instalable y toggleable por proyecto desde Settings.

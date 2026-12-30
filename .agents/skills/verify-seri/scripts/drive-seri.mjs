#!/usr/bin/env node
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const ROOT = process.cwd();
const VERIFY_ROOT = path.join(ROOT, ".seri-verify-tmp");
const RUNS_ROOT = path.join(VERIFY_ROOT, "runs");
const EVIDENCE_ROOT = path.join(VERIFY_ROOT, "evidence");
const VITE_PORT = 1420;
const VITE_URL = `http://127.0.0.1:${VITE_PORT}`;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function parseArgs(argv) {
  const [command, ...rest] = argv;
  const flags = {};
  for (let i = 0; i < rest.length; i += 1) {
    const token = rest[i];
    if (!token.startsWith("--")) continue;
    const key = token.slice(2);
    const next = rest[i + 1];
    if (!next || next.startsWith("--")) {
      flags[key] = true;
    } else {
      flags[key] = next;
      i += 1;
    }
  }
  return { command, flags };
}

function requireRunId(flags) {
  const runId = flags.run;
  if (!runId || typeof runId !== "string" || !/^[a-zA-Z0-9._-]+$/.test(runId)) {
    throw new Error("Missing or invalid --run <id> (allowed: [a-zA-Z0-9._-])");
  }
  return runId;
}

function runDirFor(runId) {
  return path.join(RUNS_ROOT, runId);
}

function statePathFor(runId) {
  return path.join(runDirFor(runId), "state.json");
}

function loadState(runId) {
  const file = statePathFor(runId);
  if (!fs.existsSync(file)) {
    throw new Error(`No active verification run '${runId}' at ${file}`);
  }
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

function saveState(runId, state) {
  fs.mkdirSync(runDirFor(runId), { recursive: true });
  fs.writeFileSync(statePathFor(runId), JSON.stringify(state, null, 2));
}

function binaryPath() {
  const binName = process.platform === "win32" ? "seri-desk.exe" : "seri-desk";
  return path.join(ROOT, "src-tauri", "target", "debug", binName);
}

function isPidAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    return err && err.code === "EPERM";
  }
}

function killPidTree(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" });
  } else {
    try {
      process.kill(-pid, "SIGKILL");
    } catch {
      try {
        process.kill(pid, "SIGKILL");
      } catch {}
    }
  }
}

async function isUrlUp(url) {
  try {
    const res = await fetch(url);
    return res.ok;
  } catch {
    return false;
  }
}

async function waitForUrl(url, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(url);
      if (res.ok) return res;
    } catch {}
    await sleep(200);
  }
  throw new Error(`Timed out waiting for ${url}`);
}

async function getPageTarget(cdpPort) {
  const res = await fetch(`http://127.0.0.1:${cdpPort}/json/list`);
  if (!res.ok) {
    throw new Error(`CDP endpoint failed with HTTP ${res.status}`);
  }
  const targets = await res.json();
  const page = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
  if (!page) {
    throw new Error(`No page target found on CDP port ${cdpPort}`);
  }
  return page;
}

async function withCdp(cdpPort, fn) {
  const target = await getPageTarget(cdpPort);
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", (err) => reject(new Error(`CDP WebSocket error: ${err.message ?? err}`)), {
      once: true,
    });
  });

  let nextId = 0;
  const pending = new Map();
  ws.addEventListener("message", (event) => {
    const msg = JSON.parse(String(event.data));
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) {
        reject(new Error(`CDP ${msg.error.code}: ${msg.error.message}`));
      } else {
        resolve(msg.result);
      }
    }
  });

  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      nextId += 1;
      const id = nextId;
      pending.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });

  try {
    return await fn(send, target);
  } finally {
    ws.close();
  }
}

async function evalJs(cdpPort, expression) {
  return withCdp(cdpPort, async (send) => {
    const result = await send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (result.exceptionDetails) {
      const text =
        result.exceptionDetails.exception?.description ??
        result.exceptionDetails.text ??
        "Runtime evaluation failed";
      throw new Error(text);
    }
    return result.result?.value;
  });
}

function buildLocatorExpr(flags) {
  if (flags.testid) {
    return `document.querySelector('[data-testid=' + JSON.stringify(${JSON.stringify(flags.testid)}) + ']')`;
  }
  if (flags.aria) {
    return `document.querySelector('[aria-label=' + JSON.stringify(${JSON.stringify(flags.aria)}) + ']')`;
  }
  if (flags.selector) {
    return `document.querySelector(${JSON.stringify(flags.selector)})`;
  }
  if (flags.text) {
    const needle = JSON.stringify(flags.text);
    return `(() => {
      const needle = ${needle};
      const candidates = Array.from(document.querySelectorAll('button, a, [role="option"], [role="menuitem"], [role="tab"], li, h1, h2, h3, span, p'));
      return candidates.find((el) => el.offsetParent !== null && (el.textContent || '').trim() === needle)
        || candidates.find((el) => el.offsetParent !== null && (el.textContent || '').includes(needle))
        || null;
    })()`;
  }
  throw new Error("Provide one of --testid, --aria, --selector, or --text");
}

function spawnDetached(command, args, env, logFile) {
  const outFd = fs.openSync(logFile, "a");
  const child = spawn(command, args, {
    cwd: ROOT,
    env,
    detached: true,
    stdio: ["ignore", outFd, outFd],
    windowsHide: false,
  });
  child.unref();
  fs.closeSync(outFd);
  return child.pid;
}

function launchTauriBinary(bin, dataDir, webviewDir, cdpPort, logFile) {
  return spawnDetached(
    bin,
    [],
    {
      ...process.env,
      SERI_DATA_DIR: dataDir,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${cdpPort}`,
      WEBVIEW2_USER_DATA_FOLDER: webviewDir,
    },
    logFile,
  );
}

async function waitForAppReady(cdpPort, timeoutMs = 20000) {
  await waitForUrl(`http://127.0.0.1:${cdpPort}/json/list`, timeoutMs);
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const ready = await evalJs(
        cdpPort,
        `Boolean(window.__TAURI_INTERNALS__ && document.querySelector('[data-testid="workspace-project-name"], [data-testid="settings-btn"], [data-testid="project-selector"]'))`,
      );
      if (ready) return;
    } catch {}
    await sleep(250);
  }
  throw new Error("Timed out waiting for Seri Tauri UI to mount");
}

async function cmdStart(flags) {
  const runId = requireRunId(flags);
  const cdpPort = Number(flags["cdp-port"] ?? 9229);
  const bin = binaryPath();
  if (!fs.existsSync(bin)) {
    throw new Error(`Tauri debug binary not found at ${bin}. Build it first with cargo build --bin seri-desk.`);
  }
  if (fs.existsSync(statePathFor(runId))) {
    throw new Error(`Run '${runId}' already exists. Stop it first with stop --run ${runId}.`);
  }
  if (await isUrlUp(VITE_URL)) {
    throw new Error(`Port ${VITE_PORT} is already in use. Refusing to share an existing dev server.`);
  }
  if (await isUrlUp(`http://127.0.0.1:${cdpPort}/json/version`)) {
    throw new Error(`CDP port ${cdpPort} is already in use. Pass a free --cdp-port.`);
  }

  const runDir = runDirFor(runId);
  const dataDir = path.join(runDir, "data");
  const webviewDir = path.join(runDir, "webview2");
  const evidenceDir = path.join(EVIDENCE_ROOT, runId);
  fs.mkdirSync(dataDir, { recursive: true });
  fs.mkdirSync(webviewDir, { recursive: true });
  fs.mkdirSync(evidenceDir, { recursive: true });

  const viteBin = path.join(ROOT, "node_modules", "vite", "bin", "vite.js");
  if (!fs.existsSync(viteBin)) {
    throw new Error(`Vite CLI not found at ${viteBin}. Run pnpm install first.`);
  }

  const viteLog = path.join(runDir, "vite.log");
  const tauriLog = path.join(runDir, "tauri.log");
  const vitePid = spawnDetached(
    process.execPath,
    [viteBin, "--host", "127.0.0.1", "--port", String(VITE_PORT), "--strictPort"],
    process.env,
    viteLog,
  );

  let tauriPid = null;
  try {
    await waitForUrl(VITE_URL, 15000);
    tauriPid = launchTauriBinary(bin, dataDir, webviewDir, cdpPort, tauriLog);
    await waitForAppReady(cdpPort, 20000);
  } catch (err) {
    killPidTree(tauriPid);
    killPidTree(vitePid);
    fs.rmSync(runDir, { recursive: true, force: true });
    throw err;
  }

  const state = {
    runId,
    cdpPort,
    vitePort: VITE_PORT,
    vitePid,
    tauriPid,
    dataDir,
    webviewDir,
    evidenceDir,
    startedAt: new Date().toISOString(),
  };
  saveState(runId, state);
  console.log(JSON.stringify({ ok: true, ...state }, null, 2));
}

async function cmdDoctor(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  const viteAlive = isPidAlive(state.vitePid);
  const tauriAlive = isPidAlive(state.tauriPid);
  const dbPath = path.join(state.dataDir, "seri.db");
  const dbExists = fs.existsSync(dbPath);
  const page = await getPageTarget(state.cdpPort);
  const probe = await evalJs(
    state.cdpPort,
    `(() => ({
      title: document.title,
      url: location.href,
      hasTauriInternals: typeof window.__TAURI_INTERNALS__ !== "undefined",
      previewBadgePresent: Boolean(Array.from(document.querySelectorAll('span')).find((el) => el.textContent?.trim() === 'Preview')),
      projectSelectorText: document.querySelector('[data-testid="workspace-project-name"], [data-testid="project-selector"]')?.textContent?.trim() ?? null,
    }))()`,
  );

  const ok =
    viteAlive &&
    tauriAlive &&
    dbExists &&
    probe.hasTauriInternals &&
    !probe.previewBadgePresent &&
    probe.title === "Seri";

  const report = {
    ok,
    runId,
    viteAlive,
    tauriAlive,
    cdpTarget: { title: page.title, url: page.url },
    dbPath,
    dbExists,
    probe,
  };
  console.log(JSON.stringify(report, null, 2));
  if (!ok) {
    process.exitCode = 1;
  }
}

async function cmdClick(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  const locator = buildLocatorExpr(flags);
  const clicked = await evalJs(
    state.cdpPort,
    `(() => {
      const el = ${locator};
      if (!el) return null;
      el.scrollIntoView({ block: "center" });
      el.click();
      return { tag: el.tagName, text: (el.textContent || "").trim().slice(0, 120) };
    })()`,
  );
  if (!clicked) {
    throw new Error(`Element not found for click: ${JSON.stringify(flags)}`);
  }
  console.log(JSON.stringify({ ok: true, clicked }));
}

async function cmdFill(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  if (typeof flags.value !== "string") {
    throw new Error("Missing --value <string>");
  }
  const locator = buildLocatorExpr(flags);
  const val = JSON.stringify(flags.value);
  const filled = await evalJs(
    state.cdpPort,
    `(() => {
      const el = ${locator};
      if (!el) return null;
      el.focus();
      const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
      if (setter) setter.call(el, ${val});
      else el.value = ${val};
      el.dispatchEvent(new Event("input", { bubbles: true }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
      return { tag: el.tagName, value: el.value };
    })()`,
  );
  if (!filled) {
    throw new Error(`Element not found for fill: ${JSON.stringify(flags)}`);
  }
  console.log(JSON.stringify({ ok: true, filled }));
}

async function cmdWait(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  const locator = buildLocatorExpr(flags);
  const wantAbsent = Boolean(flags.absent);
  const timeoutMs = Number(flags.timeout ?? 5000);
  const deadline = Date.now() + timeoutMs;

  while (Date.now() < deadline) {
    const present = await evalJs(state.cdpPort, `Boolean(${locator})`);
    if (wantAbsent ? !present : present) {
      console.log(JSON.stringify({ ok: true, present }));
      return;
    }
    await sleep(100);
  }
  throw new Error(`Timed out waiting for element (${wantAbsent ? "absent" : "present"}): ${JSON.stringify(flags)}`);
}

async function cmdText(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  const locator = buildLocatorExpr(flags);
  const text = await evalJs(
    state.cdpPort,
    `(() => {
      const el = ${locator};
      return el ? (el.textContent || "").trim() : null;
    })()`,
  );
  if (text === null) {
    throw new Error(`Element not found for text: ${JSON.stringify(flags)}`);
  }
  console.log(JSON.stringify({ ok: true, text }));
}

async function cmdSnapshot(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  const outPath = flags.out
    ? path.resolve(flags.out)
    : path.join(state.evidenceDir, "snapshot.json");
  fs.mkdirSync(path.dirname(outPath), { recursive: true });

  const snapshot = await evalJs(
    state.cdpPort,
    `(() => {
      const visible = (el) => el && el.offsetParent !== null;
      return {
        capturedAt: new Date().toISOString(),
        title: document.title,
        runtimeDesktop: typeof window.__TAURI_INTERNALS__ !== "undefined",
        headings: Array.from(document.querySelectorAll("h1, h2, h3"))
          .filter(visible)
          .map((el) => ({ tag: el.tagName, text: (el.textContent || "").trim() })),
        testIds: Array.from(document.querySelectorAll("[data-testid]"))
          .filter(visible)
          .map((el) => ({
            testId: el.getAttribute("data-testid"),
            tag: el.tagName,
            text: (el.textContent || "").trim().slice(0, 160),
          })),
        dialogs: Array.from(document.querySelectorAll('[role="dialog"]'))
          .map((el) => ({
            label: el.getAttribute("aria-label"),
            testId: el.getAttribute("data-testid"),
          })),
        alerts: Array.from(document.querySelectorAll('[role="alert"]'))
          .map((el) => (el.textContent || "").trim()),
      };
    })()`,
  );

  fs.writeFileSync(outPath, JSON.stringify(snapshot, null, 2));
  console.log(JSON.stringify({ ok: true, outPath }));
}

async function cmdScreenshot(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  const outPath = flags.out
    ? path.resolve(flags.out)
    : path.join(state.evidenceDir, "screen.png");
  fs.mkdirSync(path.dirname(outPath), { recursive: true });

  const { data } = await withCdp(state.cdpPort, (send) =>
    send("Page.captureScreenshot", { format: "png" }),
  );
  fs.writeFileSync(outPath, Buffer.from(data, "base64"));
  console.log(JSON.stringify({ ok: true, outPath, bytes: fs.statSync(outPath).size }));
}

async function cmdTypeText(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  const text = flags.text;
  if (typeof text !== "string") {
    throw new Error("Missing --text <string>");
  }
  if (flags.testid || flags.aria || flags.selector) {
    const locator = buildLocatorExpr(flags);
    await evalJs(
      state.cdpPort,
      `(() => {
        const el = ${locator};
        if (el) {
          el.scrollIntoView({ block: "center" });
          const inner = el.querySelector('textarea, input, [tabindex]') || el;
          inner.focus();
        }
      })()`,
    );
  }
  await withCdp(state.cdpPort, async (send) => {
    await send("Input.insertText", { text });
    if (flags.enter) {
      await send("Input.dispatchKeyEvent", {
        type: "keyDown",
        key: "Enter",
        code: "Enter",
        windowsVirtualKeyCode: 13,
        nativeVirtualKeyCode: 13,
        text: "\r",
      });
      await send("Input.dispatchKeyEvent", {
        type: "keyUp",
        key: "Enter",
        code: "Enter",
        windowsVirtualKeyCode: 13,
        nativeVirtualKeyCode: 13,
      });
    }
  });
  console.log(JSON.stringify({ ok: true, typedLength: text.length, enter: Boolean(flags.enter) }));
}

async function cmdEvalAssert(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  const expr = flags.expr;
  if (typeof expr !== "string" || !expr.trim()) {
    throw new Error("Missing --expr <js>");
  }
  const value = await evalJs(state.cdpPort, expr);
  if (flags.truthy && !value) {
    throw new Error(`eval-assert failed (expected truthy): ${flags.label ?? expr} -> ${JSON.stringify(value)}`);
  }
  console.log(JSON.stringify({ ok: true, label: flags.label ?? null, value }));
}

async function cmdRestartApp(flags) {
  const runId = requireRunId(flags);
  const state = loadState(runId);
  const bin = binaryPath();
  killPidTree(state.tauriPid);
  await sleep(600);

  const tauriLog = path.join(runDirFor(runId), "tauri.log");
  const newPid = launchTauriBinary(bin, state.dataDir, state.webviewDir, state.cdpPort, tauriLog);
  state.tauriPid = newPid;
  saveState(runId, state);
  await waitForAppReady(state.cdpPort, 20000);
  console.log(JSON.stringify({ ok: true, restartedTauriPid: newPid, dataDir: state.dataDir }));
}

async function cmdStop(flags) {
  const runId = requireRunId(flags);
  const file = statePathFor(runId);
  if (!fs.existsSync(file)) {
    console.log(JSON.stringify({ ok: true, alreadyStopped: true, runId }));
    return;
  }
  const state = JSON.parse(fs.readFileSync(file, "utf8"));
  killPidTree(state.tauriPid);
  killPidTree(state.vitePid);
  await sleep(600);
  fs.rmSync(runDirFor(runId), { recursive: true, force: true });
  console.log(
    JSON.stringify({
      ok: true,
      stoppedRunId: runId,
      evidencePreservedAt: state.evidenceDir,
      evidenceExists: fs.existsSync(state.evidenceDir),
    }),
  );
}

async function cmdExec(flags) {
  const runId = requireRunId(flags);
  const stepsPath = flags.steps;
  if (!stepsPath || typeof stepsPath !== "string") {
    throw new Error("Missing --steps <path-to-json-array>");
  }
  const steps = JSON.parse(fs.readFileSync(path.resolve(stepsPath), "utf8"));
  if (!Array.isArray(steps)) {
    throw new Error("Steps file must contain a JSON array of { cmd, ...flags } objects");
  }

  await cmdStart(flags);
  try {
    await cmdDoctor(flags);
    for (const step of steps) {
      const { cmd, ...stepFlags } = step;
      if (cmd === "sleep") {
        await sleep(Number(stepFlags.ms ?? 250));
        continue;
      }
      const handler = handlers[cmd];
      if (!handler || cmd === "start" || cmd === "stop" || cmd === "exec") {
        throw new Error(`Unsupported step cmd '${cmd}'`);
      }
      await handler({ ...stepFlags, run: runId });
    }
  } finally {
    await cmdStop({ run: runId });
  }
}

const { command, flags } = parseArgs(process.argv.slice(2));
const handlers = {
  start: cmdStart,
  doctor: cmdDoctor,
  click: cmdClick,
  fill: cmdFill,
  wait: cmdWait,
  text: cmdText,
  "type-text": cmdTypeText,
  "eval-assert": cmdEvalAssert,
  snapshot: cmdSnapshot,
  screenshot: cmdScreenshot,
  "restart-app": cmdRestartApp,
  stop: cmdStop,
  exec: cmdExec,
};

if (!command || !handlers[command]) {
  console.error(`Usage: node drive-seri.mjs <${Object.keys(handlers).join("|")}> --run <id> [flags]`);
  process.exit(1);
}

handlers[command](flags).catch((err) => {
  console.error(err instanceof Error ? err.message : String(err));
  process.exit(1);
});

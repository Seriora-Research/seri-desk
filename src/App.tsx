import { useEffect, useState } from "react";
import { type AppInfo, commands } from "./bindings/tauri";

type RuntimeState =
  | { status: "loading" }
  | { status: "ready"; runtime: "desktop" | "web"; info: AppInfo };

const WEB_FALLBACK_INFO: AppInfo = {
  name: "Seri",
  version: "0.1.0",
  platform: "web",
};

export function App() {
  const [state, setState] = useState<RuntimeState>({ status: "loading" });

  useEffect(() => {
    let active = true;

    commands
      .appInfo()
      .then((info) => {
        if (active) {
          setState({ status: "ready", runtime: "desktop", info });
        }
      })
      .catch(() => {
        if (active) {
          setState({ status: "ready", runtime: "web", info: WEB_FALLBACK_INFO });
        }
      });

    return () => {
      active = false;
    };
  }, []);

  const info = state.status === "ready" ? state.info : WEB_FALLBACK_INFO;

  return (
    <main className="flex min-h-screen items-center justify-center bg-[var(--bg-primary)] px-6 text-[var(--text-primary)]">
      <section className="w-full max-w-md rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-8">
        <div className="flex items-center justify-between gap-4">
          <h1 className="text-xl font-medium tracking-tight text-[var(--text-primary)]">
            {info.name}
          </h1>
          <span className="rounded-md border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-2 py-0.5 font-mono text-xs text-[var(--text-secondary)]">
            v{info.version}
          </span>
        </div>

        <p className="mt-3 text-sm leading-relaxed text-[var(--text-secondary)]">
          Local-first desktop agent workspace.
        </p>

        <dl className="mt-6 grid grid-cols-2 gap-3 border-t border-[var(--border-hairline)] pt-5 text-xs">
          <div>
            <dt className="text-[var(--text-muted)]">Platform</dt>
            <dd className="mt-1 font-mono text-[var(--text-secondary)]" data-testid="app-platform">
              {state.status === "loading" ? "detecting..." : info.platform}
            </dd>
          </div>
          <div>
            <dt className="text-[var(--text-muted)]">Runtime</dt>
            <dd className="mt-1 font-mono text-[var(--text-secondary)]" data-testid="app-runtime">
              {state.status === "loading" ? "connecting..." : state.runtime}
            </dd>
          </div>
        </dl>
      </section>
    </main>
  );
}

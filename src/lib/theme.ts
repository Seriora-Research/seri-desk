import { useEffect, useState } from "react";

export type ThemePreference = "light" | "dark" | "system";
export type ResolvedTheme = "light" | "dark";

const THEME_STORAGE_KEY = "seri.theme";
const listeners = new Set<() => void>();

export function readThemePreference(): ThemePreference {
  if (typeof window === "undefined") {
    return "light";
  }
  try {
    const raw = window.localStorage.getItem(THEME_STORAGE_KEY);
    if (raw === "light" || raw === "dark" || raw === "system") {
      return raw;
    }
  } catch {
    // Ignore storage read failures in restricted environments.
  }
  return "light";
}

export function resolveTheme(pref: ThemePreference): ResolvedTheme {
  if (pref !== "system") {
    return pref;
  }
  if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
    return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  return "light";
}

export function applyThemeToDocument(pref: ThemePreference): ResolvedTheme {
  const resolved = resolveTheme(pref);
  if (typeof document !== "undefined") {
    document.documentElement.dataset.theme = resolved;
    document.documentElement.classList.toggle("dark", resolved === "dark");
  }
  return resolved;
}

export function setThemePreference(next: ThemePreference): ResolvedTheme {
  if (typeof window !== "undefined") {
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, next);
    } catch {
      // Ignore storage write failures.
    }
  }
  const resolved = applyThemeToDocument(next);
  for (const listener of listeners) {
    listener();
  }
  return resolved;
}

export function toggleLightDarkTheme(): ResolvedTheme {
  const current = resolveTheme(readThemePreference());
  return setThemePreference(current === "light" ? "dark" : "light");
}

export function useTheme(): {
  preference: ThemePreference;
  resolved: ResolvedTheme;
  setPreference: (next: ThemePreference) => void;
  toggle: () => void;
} {
  const [preference, setPrefState] = useState<ThemePreference>(() => readThemePreference());
  const [resolved, setResolvedState] = useState<ResolvedTheme>(() =>
    applyThemeToDocument(readThemePreference()),
  );

  useEffect(() => {
    const sync = () => {
      const pref = readThemePreference();
      setPrefState(pref);
      setResolvedState(applyThemeToDocument(pref));
    };
    listeners.add(sync);

    let media: MediaQueryList | null = null;
    if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
      media = window.matchMedia("(prefers-color-scheme: dark)");
      media.addEventListener?.("change", sync);
    }
    return () => {
      listeners.delete(sync);
      media?.removeEventListener?.("change", sync);
    };
  }, []);

  return {
    preference,
    resolved,
    setPreference: (next) => {
      setThemePreference(next);
    },
    toggle: () => {
      toggleLightDarkTheme();
    },
  };
}

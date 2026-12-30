(() => {
  try {
    const saved = window.localStorage.getItem("seri.theme");
    const pref = saved === "dark" || saved === "light" || saved === "system" ? saved : "light";
    const resolved =
      pref === "system"
        ? window.matchMedia("(prefers-color-scheme: dark)").matches
          ? "dark"
          : "light"
        : pref;
    document.documentElement.dataset.theme = resolved;
  } catch {
    document.documentElement.dataset.theme = "light";
  }

  let pendingStatus = null;

  function applySplashStatus(payload) {
    if (!payload || typeof payload !== "object") {
      return;
    }
    const statusEl = document.getElementById("splash-status");
    const barEl = document.getElementById("splash-bar");
    const trackEl = document.getElementById("splash-track");
    if (!statusEl || !barEl || !trackEl) {
      pendingStatus = payload;
      return;
    }
    pendingStatus = null;

    const phase = typeof payload.phase === "string" ? payload.phase : "loading";
    const baseMessage = typeof payload.message === "string" ? payload.message.trim() : "";
    const hasPercent = typeof payload.percent === "number" && Number.isFinite(payload.percent);
    const pct = hasPercent ? Math.max(0, Math.min(100, Math.round(payload.percent))) : null;

    if (phase === "downloading" && pct !== null) {
      const label = baseMessage.replace(/\.\.\.$/, "") || "Downloading update";
      statusEl.textContent = `${label} · ${pct}%`;
    } else {
      statusEl.textContent = baseMessage;
    }

    if (pct !== null) {
      barEl.classList.add("determinate");
      barEl.style.width = `${pct}%`;
      trackEl.setAttribute("aria-valuenow", String(pct));
    } else if (phase === "installing") {
      barEl.classList.add("determinate");
      barEl.style.width = "100%";
      trackEl.setAttribute("aria-valuenow", "100");
    } else {
      barEl.classList.remove("determinate");
      barEl.style.width = "";
      trackEl.removeAttribute("aria-valuenow");
    }

    if (baseMessage) {
      trackEl.setAttribute("aria-label", baseMessage);
    } else {
      trackEl.setAttribute("aria-label", "Loading Seri");
    }
  }

  window.__seriSplashStatus = applySplashStatus;

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => {
      if (pendingStatus) {
        applySplashStatus(pendingStatus);
      }
    });
  }
})();

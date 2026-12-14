(() => {
  try {
    const saved = window.localStorage.getItem("seri.theme");
    const pref = saved === "dark" || saved === "light" || saved === "system" ? saved : "dark";
    const resolved =
      pref === "system"
        ? window.matchMedia("(prefers-color-scheme: dark)").matches
          ? "dark"
          : "light"
        : pref;
    document.documentElement.dataset.theme = resolved;
  } catch {
    document.documentElement.dataset.theme = "dark";
  }
})();

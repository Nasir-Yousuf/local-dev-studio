import { useEffect, useState } from "react";

export type ThemeMode = "light" | "dark" | "system";

export function useTheme() {
  const [themeMode, setThemeMode] = useState<ThemeMode>(() => {
    try {
      const saved = localStorage.getItem("localdev.theme");
      if (saved === "light" || saved === "dark" || saved === "system") return saved;
    } catch {
      /* ignore storage errors */
    }
    return "light";
  });
  const [isDarkEffective, setIsDarkEffective] = useState<boolean>(themeMode === "dark");

  useEffect(() => {
    const mq =
      typeof window !== "undefined" && typeof window.matchMedia === "function"
        ? window.matchMedia("(prefers-color-scheme: dark)")
        : null;
    const apply = () => {
      const effectiveDark =
        themeMode === "dark" || (themeMode === "system" && Boolean(mq?.matches));
      setIsDarkEffective(effectiveDark);
      document.documentElement.classList.toggle("dark", effectiveDark);
    };
    apply();
    try {
      localStorage.setItem("localdev.theme", themeMode);
    } catch {
      /* ignore storage errors */
    }
    if (themeMode === "system" && mq) {
      mq.addEventListener("change", apply);
      return () => mq.removeEventListener("change", apply);
    }
  }, [themeMode]);

  return { themeMode, setThemeMode, isDarkEffective };
}

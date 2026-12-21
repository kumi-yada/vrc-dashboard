const STORAGE_KEY = "vrc-dashboard-theme";

export const THEMES = [
  "green",
  "blue",
  "orange",
  "red",
  "yellow",
  "black",
  "white",
] as const;
export type Theme = (typeof THEMES)[number];

// Swatch colors shown in the picker.
export const THEME_SWATCHES: Record<Theme, string> = {
  green: "#4caf50",
  blue: "#2196f3",
  orange: "#ff9800",
  red: "#f44336",
  yellow: "#fdd835",
  black: "#000000",
  white: "#ffffff",
};

function load(): Theme {
  try {
    const raw =
      typeof localStorage === "undefined"
        ? null
        : localStorage.getItem(STORAGE_KEY);
    if (raw && (THEMES as readonly string[]).includes(raw)) return raw as Theme;
  } catch {
    // ignore
  }
  return "green";
}

function apply(theme: Theme): void {
  if (typeof document === "undefined") return;
  if (theme === "green") {
    document.documentElement.removeAttribute("data-theme");
  } else {
    document.documentElement.setAttribute("data-theme", theme);
  }
}

let current = $state<Theme>(load());

export function getTheme() {
  return {
    get theme() {
      return current;
    },
  };
}

export function initializeTheme(): void {
  apply(current);
}

export function setTheme(next: Theme): void {
  current = next;
  try {
    localStorage.setItem(STORAGE_KEY, next);
  } catch {
    // ignore
  }
  apply(next);
}

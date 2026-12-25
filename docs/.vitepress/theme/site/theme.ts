import { ref } from "vue";

const KEY = "f1mm-docs-theme";

export const themes = [
  { id: "peach", icon: "feather", label: "Peach theme" },
  { id: "ocean", icon: "umbrella", label: "Ocean theme" },
  { id: "dark", icon: "moon", label: "Dark theme" },
];
export const theme = ref("peach");

// config.ts puts the saved theme's class on <html> before the first paint; this only reads it back.
export function loadTheme() {
  const found = themes.find((t) => document.documentElement.classList.contains(`flash-theme-${t.id}`));
  if (found) theme.value = found.id;
}

export function pickTheme(id: string) {
  const root = document.documentElement;
  for (const t of themes) root.classList.remove(`flash-theme-${t.id}`);
  root.classList.add(`flash-theme-${id}`);
  theme.value = id;
  try {
    localStorage.setItem(KEY, id);
  } catch {}
}

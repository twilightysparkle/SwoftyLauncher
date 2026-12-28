export function sentence(e) {
  const text = e instanceof Error ? e.message : String(e);
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}${/[.!?]$/.test(text) ? "" : "."}`;
}

export const ROLE = "Swofty Addon Creator role";

import { reactive } from "vue";

const VIEWS = ["overview", "addons", "modpacks", "publish", "profile", "members", "new-publisher"];
const TABS = ["overview", "versions", "description", "gallery", "publishers"];

export function readRoute() {
  const raw = decodeURIComponent(window.location.hash.replace(/^#\/?/, ""));
  if (raw.startsWith("addon-")) return { view: "addon", id: raw.slice(6), tab: "overview" };
  if (raw.startsWith("addon/")) {
    const [, id = "", tab = ""] = raw.split("/");
    return { view: "addon", id, tab: TABS.includes(tab) ? tab : "overview" };
  }
  if (raw === "your-addons") return { view: "addons", id: "", tab: "overview" };
  if (raw === "profile-editor") return { view: "profile", id: "", tab: "overview" };
  if (raw === "invitations") return { view: "overview", id: "", tab: "invitations" };
  return { view: VIEWS.includes(raw) ? raw : "overview", id: "", tab: "overview" };
}

export function useHashRoute() {
  return { route: reactive(readRoute()) };
}

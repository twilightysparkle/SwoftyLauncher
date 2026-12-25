export const DEFAULT_GAME = "f1_25";
export const GAME_KEY = "swofty-publish-game";

export const MARKDOWN = "/reference/addons/publishing.html#markdown";

export const GAMES = {
  f1_25: {
    id: "f1_25",
    name: "F1 25",
    home: "/",
    docs: "/reference/addons/publishing.html",
    docsName: "Packaging and publishing",
    docsTitle: "Packaging and publishing F1 25 addons",
    needs: "launcher",
    needsName: "Launcher",
    kinds: true,
    codeTag: "Native code",
  },
  overcooked_2: {
    id: "overcooked_2",
    name: "Overcooked 2",
    home: "/overcooked-2/",
    docs: "/overcooked-2/addons/",
    docsName: "Your first addon",
    docsTitle: "Making and publishing Overcooked 2 addons",
    content: "/overcooked-2/std/content.html",
    needs: "std",
    needsName: "Std lib",
    kinds: false,
    codeTag: "C# code",
  },
  f1_manager_24: {
    id: "f1_manager_24",
    name: "F1 Manager 2024",
    home: "/f1-manager-2024/",
    docs: "/f1-manager-2024/addons/",
    docsName: "Your first addon",
    docsTitle: "Making and publishing F1 Manager 2024 addons",
    needs: "std",
    needsName: "Std lib",
    kinds: true,
    codeTag: "Native code",
  },
};

export function knownGame(id) {
  return typeof id === "string" && Object.hasOwn(GAMES, id) ? id : null;
}

export function startGame(search, saved) {
  return knownGame(new URLSearchParams(search).get("game")) ?? knownGame(saved) ?? DEFAULT_GAME;
}

export function addonGame(addon) {
  return addon?.game || addon?.latest?.game || addon?.versions?.[0]?.game || DEFAULT_GAME;
}

export function manifestGame(manifest) {
  const game = manifest?.compat?.game;
  return typeof game === "string" && game ? game : DEFAULT_GAME;
}

export function gameName(id) {
  return GAMES[id]?.name ?? id;
}

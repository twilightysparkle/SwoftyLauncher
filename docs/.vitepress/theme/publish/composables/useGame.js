import { computed, ref, watch } from "vue";
import { GAME_KEY, GAMES, startGame } from "../games.js";

function savedGame() {
  try {
    return localStorage.getItem(GAME_KEY);
  } catch {
    return null;
  }
}

export function useGame() {
  const game = ref(startGame(window.location.search, savedGame()));

  watch(
    game,
    (id) => {
      const url = new URL(window.location.href);
      if (url.searchParams.get("game") !== id) {
        url.searchParams.set("game", id);
        history.replaceState(history.state, "", url);
      }
      try {
        localStorage.setItem(GAME_KEY, id);
      } catch {}
    },
    { immediate: true },
  );

  const gameInfo = computed(() => GAMES[game.value]);
  return { game, gameInfo };
}

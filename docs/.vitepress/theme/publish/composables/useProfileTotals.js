import { ref } from "vue";

export function useProfileTotals({ call, me, game, acting }) {
  const totals = ref(null);
  let ticket = 0;

  async function load() {
    if (!me.value?.publisher) return;
    const mine = ++ticket;
    let found = null;
    try {
      const out = await call(`/v1/publishers/${encodeURIComponent(acting.id.value)}?game=${encodeURIComponent(game.value)}`, {
        cache: "no-store",
      });
      found = out?.totals ?? null;
    } catch {}
    if (mine === ticket) totals.value = found;
  }

  function clear() {
    ticket++;
    totals.value = null;
  }

  return { totals, load, clear };
}

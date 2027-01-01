import { ref, watch } from "vue";

export function useAddonProfile({ call, route, state, me, acting }) {
  const finding = ref(false);
  let ticket = 0;

  async function follow() {
    const mine = ++ticket;
    finding.value = false;
    if (state.value !== "ready" || route.view !== "addon" || acting.profiles.value.length < 2) return;
    const id = route.id;
    if (me.value.addons.includes(id)) return;
    finding.value = true;
    const addon = await call(`/v1/addons/${encodeURIComponent(id)}`).catch(() => null);
    if (mine !== ticket) return;
    const publishers = new Set((addon?.publishers ?? []).map((p) => p.id));
    const owner = acting.profiles.value.find((p) => publishers.has(p.id));
    if (owner) await acting.switchTo(owner.id, { stay: true });
    if (mine === ticket) finding.value = false;
  }

  watch(() => [state.value, route.view, route.id], follow);

  return { finding };
}

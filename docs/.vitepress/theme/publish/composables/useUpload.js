import { computed, ref } from "vue";
import { addonGame, knownGame, manifestGame } from "../games.js";
import { SERVER_READ_MAX, UPLOAD_MAX } from "../parts.js";
import { size } from "../format.js";
import { readAddon } from "../zipread.js";
import { json, message } from "./registry.js";

function localInfo(text, fallback) {
  try {
    const m = JSON.parse(text);
    return { name: typeof m?.name === "string" && m.name.trim() ? m.name.trim() : fallback, game: manifestGame(m) };
  } catch {
    return null;
  }
}

export function useUpload({ call, send, me, game, store, acting }) {
  const input = ref(null);
  const file = ref(null);
  const preview = ref(null);
  const phase = ref("idle");
  const error = ref("");
  const otherProfile = ref(null);
  const changelog = ref("");
  const rights = ref(false);
  const picked = ref([]);
  const subOpen = ref(false);
  const subError = ref("");
  const dragging = ref(false);
  const published = ref(null);
  const uploaded = ref(0);
  const fileInfo = ref(null);
  let ticket = 0;

  const subAsk = computed(
    () => subOpen.value || Boolean(preview.value?.subcategories_missing || preview.value?.subcategories?.length),
  );
  const maxUpload = computed(() => me.value?.max_upload ?? UPLOAD_MAX);
  const manifest = computed(() => preview.value?.manifest ?? null);
  const rightsText = computed(() => me.value?.rights_by_game?.[game.value] ?? me.value?.rights ?? "");
  const previewGame = computed(() => knownGame(fileInfo.value?.game));
  const wrongGame = computed(() => previewGame.value !== null && previewGame.value !== game.value);
  const existing = computed(
    () => store.addons.value.find((a) => addonGame(a) === game.value && a.id === manifest.value?.id) ?? null,
  );

  function reset() {
    ticket++;
    file.value = null;
    preview.value = null;
    fileInfo.value = null;
    phase.value = "idle";
    error.value = "";
    otherProfile.value = null;
    changelog.value = "";
    rights.value = false;
    picked.value = [];
    subOpen.value = false;
    subError.value = "";
    if (input.value) input.value.value = "";
  }

  function clear() {
    reset();
    published.value = null;
  }

  function pickSubcategories(ids) {
    picked.value = ids;
    subError.value = "";
  }

  async function check(chosen, mine) {
    let listed = null;
    try {
      listed = await readAddon(chosen);
    } catch (e) {
      if (chosen.size > SERVER_READ_MAX) throw e;
    }
    if (listed?.level && !listed.manifest) {
      throw new Error(
        "this is an Overcooked 2 level (level.json), not an addon. Upload levels from the level editor in the launcher.",
      );
    }
    if (listed && mine === ticket) fileInfo.value = localInfo(listed.manifest, chosen.name);
    if (listed) {
      return call(acting.publishPath("/v1/publish?dry_run=1"), json({ names: listed.names, size: chosen.size, manifest: listed.manifest }));
    }
    const form = new FormData();
    form.append("file", chosen);
    return call(acting.publishPath("/v1/publish?dry_run=1"), { method: "POST", body: form });
  }

  async function choose(chosen) {
    if (!chosen) return;
    clear();
    file.value = chosen;
    if (!/\.(zip|swoftyaddon)$/i.test(chosen.name)) {
      error.value = `${chosen.name} isn't a .zip. Zip the addon folder with swofty.json at its root, then drop the zip here.`;
      return;
    }
    if (chosen.size > maxUpload.value) {
      error.value = `${size(chosen.size)} is over the ${size(maxUpload.value)} limit for one addon.`;
      return;
    }
    const mine = ticket;
    phase.value = "checking";
    try {
      const out = await check(chosen, mine);
      if (mine !== ticket) return;
      preview.value = out;
      picked.value = [...(out.subcategories ?? [])];
      fileInfo.value = { name: out.manifest.name, game: manifestGame(out.manifest) };
      phase.value = "preview";
    } catch (e) {
      if (mine !== ticket) return;
      refuse(e);
      phase.value = "idle";
    }
  }

  function refuse(e) {
    error.value = message(e);
    if (e.body?.code === "other_profile") otherProfile.value = e.body.publisher;
  }

  async function publishAsOther() {
    const chosen = file.value;
    if (await acting.switchTo(otherProfile.value.id)) await choose(chosen);
  }

  const pick = (event) => choose(event.target.files?.[0]);

  function dragOver(event) {
    if (!event.dataTransfer?.types.includes("Files")) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "copy";
    dragging.value = true;
  }

  function dragLeave(event) {
    const next = event.relatedTarget;
    if (!next || !event.currentTarget.contains(next)) dragging.value = false;
  }

  function drop(event) {
    event.preventDefault();
    dragging.value = false;
    choose(event.dataTransfer?.files?.[0]);
  }

  async function publish() {
    if (!file.value || !preview.value || !rights.value || (subAsk.value && !picked.value.length)) return;
    const mine = ticket;
    phase.value = "publishing";
    error.value = "";
    subError.value = "";
    uploaded.value = 0;
    const form = new FormData();
    form.append("changelog", changelog.value.trim());
    form.append("rights", rightsText.value);
    if (subAsk.value) form.append("subcategories", JSON.stringify(picked.value));
    form.append("file", file.value);
    try {
      const out = await send(acting.publishPath("/v1/publish"), form, (done) => {
        if (mine === ticket) uploaded.value = done;
      });
      if (mine !== ticket) return;
      reset();
      published.value = out;
      if (me.value && !me.value.addons.includes(out.addon.id)) me.value.addons.push(out.addon.id);
      store.upsert(out.addon);
      store.refresh(out.addon.id).catch(() => {});
    } catch (e) {
      if (mine !== ticket) return;
      if (e.body?.code === "subcategories") {
        subError.value = message(e);
        subOpen.value = true;
      } else {
        refuse(e);
      }
      phase.value = "preview";
    }
  }

  return {
    input, file, preview, phase, error, changelog, rights, picked, subError, dragging, published, uploaded, fileInfo,
    subAsk, maxUpload, manifest, rightsText, previewGame, wrongGame, existing,
    reset, clear, pickSubcategories, pick, dragOver, dragLeave, drop, publish, otherProfile, publishAsOther,
  };
}

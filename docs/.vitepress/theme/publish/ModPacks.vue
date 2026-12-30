<script>
import { reactive } from "vue";

const sessions = reactive(new Map());
const fresh = () => ({ draft: null, busy: false, problem: "", done: "", refused: [], missing: [] });
</script>

<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, toRefs } from "vue";
import { read } from "../site/api";
import { Icon, chars, plural } from "./parts.js";
import {
  PACK_GAME,
  changeModPack,
  createModPack,
  deleteModPack,
  features,
  listModPack,
  withdrawModPack,
} from "./modpacksApi.js";

const props = defineProps({
  mine: { type: Object, required: true },
  me: { type: Object, required: true },
  call: { type: Function, required: true },
  reload: { type: Function, required: true },
});

const uid = props.me.user.id;
if (!sessions.has(uid)) sessions.set(uid, fresh());
const { draft, busy, problem, done, refused, missing } = toRefs(sessions.get(uid));
const tried = ref(false);
const form = ref(null);
const alert = ref(null);
const query = ref("");
const iconError = ref("");
const catalogue = ref([]);
const catalogueError = ref("");
const catalogueReady = ref(false);
const heading = ref(null);

const limits = computed(() => props.mine.limits);
const byId = computed(() => new Map(catalogue.value.map((a) => [a.id, a])));
const addonName = (id) => byId.value.get(id)?.name ?? id;
const author = (a) => a.publisher?.name ?? a.author ?? "";
const full = computed(() => !props.me.admin && props.mine.packs.length >= (limits.value.packs ?? Infinity));
const denial = (pack) => (!pack.pending && pack.last?.state === "denied" ? pack.last : null);

const rows = computed(() =>
  props.mine.packs.map((pack) => {
    const shown = pack.live ?? pack.pending ?? pack.last;
    return {
      pack,
      shown,
      state: stateOf(pack),
      note: denial(pack)?.note ?? "",
      order: (shown?.addons ?? []).map(addonName).join(", "),
      update: pack.live && pack.pending ? pack.pending.addons.map(addonName).join(", ") : "",
      unlisted: unlistedNote(pack),
    };
  }),
);

function stateOf(pack) {
  if (pack.hidden_by === "team") return "Hidden by the Swofty team.";
  if (!pack.live) return pack.pending ? "Waiting for review." : "Not accepted.";
  const hidden = pack.hidden_by === "you";
  const lead = hidden ? "Hidden." : pack.listed === false ? "Not in Discover for now." : "Live.";
  if (pack.pending) return `${lead} Your update is waiting for review.`;
  if (denial(pack)) return `${lead} Your last update was not accepted.`;
  return hidden ? "Hidden from Discover." : lead;
}

const off = (id) => id !== "swofty.core" && catalogueReady.value && !byId.value.has(id);

function unlistedNote(pack) {
  const gone = (pack.live?.addons ?? []).filter(off);
  const out = gone.length ? `Not in Discover right now, so players don't get it: ${gone.join(", ")}.` : "";
  const short = pack.live && pack.listed === false && !pack.hidden_by;
  return short ? `${out} The pack is not in Discover until it has two addons again.`.trim() : out;
}

const matches = computed(() => {
  const words = query.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length || !draft.value) return [];
  const taken = new Set(draft.value.addons);
  return catalogue.value
    .filter((a) => !taken.has(a.id))
    .filter((a) => {
      const text = `${a.name} ${a.id} ${author(a)}`.toLowerCase();
      return words.every((w) => text.includes(w));
    })
    .sort((a, b) => (b.downloads ?? 0) - (a.downloads ?? 0))
    .slice(0, 8);
});

const chosen = computed(() =>
  (draft.value?.addons ?? []).map((id) => {
    const addon = byId.value.get(id);
    let note = "";
    if (refused.value.includes(id) || off(id)) {
      note = "Not in Discover right now. Take it out to send the pack.";
    }
    return { id, addon, note };
  }),
);

const errors = computed(() => {
  const d = draft.value;
  if (!d) return {};
  const l = limits.value;
  const out = {};
  const length = (value) => chars(value.trim());
  const over = (value, max) => (max && length(value) > max ? `Keep it to ${max} characters.` : "");
  if (!d.name.trim()) out.name = "Give the pack a name.";
  else if (over(d.name, l.name)) out.name = over(d.name, l.name);
  if (!d.icon) out.icon = "Add an icon.";
  if (!d.summary.trim()) out.summary = "Say what the pack is in one line.";
  else if (over(d.summary, l.summary)) out.summary = over(d.summary, l.summary);
  if (!features(d.features).length) out.features = "Add at least one feature.";
  else if (over(d.features, l.description)) out.features = over(d.features, l.description);
  if (d.addons.length < (l.addons_min ?? 1)) out.addons = `Add at least ${plural(l.addons_min ?? 1, "addon")}.`;
  else if (l.addons_max && d.addons.length > l.addons_max) out.addons = `A pack holds at most ${l.addons_max} addons.`;
  else if (chosen.value.some((c) => c.note)) out.addons = "Take out the addons marked above.";
  if (!props.me.admin && length(d.reason) < (l.reason_min ?? 0)) {
    out.reason = `Say why you picked these addons, in at least ${plural(l.reason_min, "character")}.`;
  } else if (over(d.reason, l.reason)) out.reason = over(d.reason, l.reason);
  return out;
});

const error = (key) => (tried.value ? (errors.value[key] ?? "") : "");

async function loadCatalogue() {
  catalogueError.value = "";
  try {
    const out = await read(`/v1/addons?game=${PACK_GAME}`);
    catalogue.value = Array.isArray(out) ? out : (out.addons ?? []);
    catalogueReady.value = true;
  } catch (e) {
    catalogueError.value = e.message;
  }
}

function clear() {
  problem.value = done.value = "";
  refused.value = [];
  missing.value = [];
}

async function open(pack) {
  const from = pack ? (pack.pending ?? denial(pack) ?? pack.live) : null;
  draft.value = {
    id: pack?.id ?? "",
    live: Boolean(pack?.live),
    name: from?.name ?? "",
    summary: from?.summary ?? "",
    features: features(from?.description).join("\n"),
    addons: [...(from?.addons ?? [])],
    reason: from?.reason ?? "",
    icon: (pack?.pending ?? pack?.live ?? from)?.icon ?? "",
    lostIcon: Boolean(pack?.live && denial(pack)?.icon && denial(pack).icon !== pack.live.icon),
    iconData: "",
    changed: false,
  };
  tried.value = false;
  clear();
  iconError.value = query.value = "";
  await nextTick();
  heading.value?.focus();
}

function close() {
  if (draft.value.changed && !window.confirm("Leave without sending? Your changes are lost.")) return;
  draft.value = null;
  clear();
}

function touched() {
  if (draft.value) draft.value.changed = true;
}

function add(id) {
  draft.value.addons.push(id);
  query.value = "";
  touched();
}

function addMissing() {
  const list = draft.value.addons;
  list.unshift(...missing.value.filter((id) => !list.includes(id)));
  clear();
  touched();
}

function move(i, step) {
  const list = draft.value.addons;
  const [id] = list.splice(i, 1);
  list.splice(i + step, 0, id);
  touched();
  nextTick(() => {
    const row = form.value.querySelectorAll(".mp-chosen li")[i + step];
    const same = row.querySelector(`[data-act="${step < 0 ? "up" : "down"}"]`);
    (same.disabled ? row.querySelector(`[data-act="${step < 0 ? "down" : "up"}"]`) : same).focus();
  });
}

function drop(i) {
  draft.value.addons.splice(i, 1);
  touched();
  nextTick(() => {
    const rows = form.value.querySelectorAll(".mp-chosen li");
    (rows[Math.min(i, rows.length - 1)]?.querySelector("[data-act=out]") ?? form.value.querySelector("#mp-search")).focus();
  });
}

async function pickIcon(event) {
  const file = event.target.files?.[0];
  event.target.value = "";
  if (!file) return;
  const l = limits.value;
  iconError.value = "";
  if (file.type !== "image/png") return void (iconError.value = "The icon has to be a PNG.");
  if (l.icon_bytes && file.size > l.icon_bytes) {
    return void (iconError.value = `The icon has to be ${megabytes(l.icon_bytes)} or less.`);
  }
  const url = await new Promise((resolve) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result);
    reader.onerror = () => resolve("");
    reader.readAsDataURL(file);
  });
  const size = await new Promise((resolve) => {
    const image = new Image();
    image.onload = () => resolve([image.naturalWidth, image.naturalHeight]);
    image.onerror = () => resolve(null);
    image.src = url;
  });
  if (!size) return void (iconError.value = "That file could not be read as a picture.");
  const min = l.icon_side_min ?? 1;
  const max = l.icon_side_max ?? Infinity;
  if (size.some((side) => side < min || side > max)) {
    return void (iconError.value = `The icon has to be ${min} to ${max} pixels a side.`);
  }
  draft.value.icon = url;
  draft.value.iconData = url.slice(url.indexOf(",") + 1);
  touched();
}

const FIELDS = { name: "name", icon: "icon-file", summary: "summary", features: "features", addons: "search", reason: "why" };
const megabytes = (bytes) => `${Math.round(bytes / (1024 * 1024))} MB`;

async function act(run, said) {
  if (busy.value) return false;
  busy.value = true;
  clear();
  try {
    const out = await run();
    await props.reload();
    done.value = typeof said === "function" ? said(out) : said;
    return true;
  } catch (e) {
    problem.value = e.status === 401 ? "" : e.message;
    if (e.body?.code === "addons") refused.value = e.body.addons ?? [];
    if (e.body?.code === "requires") missing.value = e.body.addons ?? [];
    await nextTick();
    alert.value?.focus();
    return false;
  } finally {
    busy.value = false;
  }
}

function sentText(out) {
  const waiting = out?.pending;
  const order = (waiting ?? out?.live)?.addons ?? [];
  const lead = !waiting
    ? "Live now."
    : draft.value?.live
      ? "Sent for review. The live pack stays as it is until we accept the update."
      : "Sent for review. It shows up in the launcher once we accept it.";
  return order.length ? `${lead} Install order: ${order.map(addonName).join(", ")}.` : lead;
}

async function submit() {
  tried.value = true;
  const wrong = Object.keys(errors.value)[0];
  if (wrong) return void form.value.querySelector(`#mp-${FIELDS[wrong]}`)?.focus();
  const d = draft.value;
  const sent = await act(() => (d.id ? changeModPack(props.call, d) : createModPack(props.call, d)), sentText);
  if (!sent || draft.value !== d) return;
  draft.value = null;
  await nextTick();
  heading.value?.focus();
}

function withdraw({ pack }) {
  const question = pack.live ? "Take back this update? The live pack stays." : "Take back this pack?";
  if (window.confirm(question)) act(() => withdrawModPack(props.call, pack.id), "Taken back.");
}

function setListed({ pack }, listed) {
  act(() => listModPack(props.call, pack.id, listed), listed ? "Back in Discover." : "Hidden from Discover.");
}

function remove({ pack, shown }) {
  const question = `Delete ${shown.name} for good? Players who installed it keep their copy. This can't be undone.`;
  if (window.confirm(question)) act(() => deleteModPack(props.call, pack.id), "Deleted.");
}

function hold(event) {
  if (!draft.value?.changed) return;
  event.preventDefault();
  event.returnValue = "";
}

onMounted(() => {
  window.addEventListener("beforeunload", hold);
  loadCatalogue();
});
onBeforeUnmount(() => {
  window.removeEventListener("beforeunload", hold);
  if (!busy.value) clear();
});

const linked = (key) => ({
  "aria-invalid": error(key) ? "true" : undefined,
  "aria-describedby": error(key) ? `mp-${FIELDS[key]}-error` : undefined,
});
</script>

<template>
  <header class="dash-head">
    <div>
      <p class="dash-kicker">F1 25 · Mod packs</p>
      <h1 ref="heading" class="dash-title" tabindex="-1">
        {{ draft ? (draft.id ? "Edit mod pack" : "New mod pack") : "Your mod packs" }}
      </h1>
      <p class="dash-lede">
        {{
          draft
            ? "We review every new pack and every update before players see it."
            : "A mod pack installs several addons together, into one folder in the launcher."
        }}
      </p>
    </div>
    <button v-if="!draft && mine.may" type="button" class="pub-btn pub-btn--primary" :disabled="full || busy" @click="open(null)">
      <Icon name="plus" /><span>New mod pack</span>
    </button>
    <button v-else-if="draft" type="button" class="pub-text-btn" :disabled="busy" @click="close">
      <Icon name="left" /><span>Your mod packs</span>
    </button>
  </header>

  <p v-if="done" class="pub-ok" role="status"><Icon name="check" />{{ done }}</p>
  <p v-if="problem && !draft" class="pub-field-error" role="alert"><Icon name="alert" /><span>{{ problem }}</span></p>

  <template v-if="!draft">
    <p v-if="!mine.may && mine.why" class="pub-quiet">{{ mine.why }}</p>
    <p v-if="mine.may && full" class="pub-quiet">You have {{ limits.packs }} mod packs, which is the most. Delete one to make another.</p>
    <p v-if="!rows.length" class="pub-quiet">You haven't made a mod pack yet.</p>
    <ul v-else class="mp-list">
      <li v-for="row in rows" :key="row.pack.id" class="mp-pack">
        <img v-if="row.shown.icon" class="mp-icon" :src="row.shown.icon" alt="" width="56" height="56" />
        <span v-else class="mp-icon" aria-hidden="true"></span>
        <div class="mp-pack-body">
          <h2 class="mp-name">{{ row.shown.name }}</h2>
          <p class="pub-quiet">{{ row.shown.summary }}</p>
          <p class="mp-state">{{ row.state }}</p>
          <p v-if="row.note" class="mp-reason">Why: {{ row.note }}</p>
          <p v-if="row.unlisted" class="mp-reason">{{ row.unlisted }}</p>
          <p class="pub-quiet">Installs {{ row.order }}.</p>
          <p v-if="row.update" class="pub-quiet">The waiting update installs {{ row.update }}.</p>
          <div class="mp-actions">
            <button v-if="mine.may" type="button" class="pub-text-btn" :disabled="busy" @click="open(row.pack)">Edit</button>
            <button v-if="row.pack.pending" type="button" class="pub-text-btn" :disabled="busy" @click="withdraw(row)">
              {{ row.pack.live ? "Take back update" : "Take back" }}
            </button>
            <template v-if="row.pack.live && row.pack.hidden_by !== 'team'">
              <button v-if="row.pack.hidden_by === 'you'" type="button" class="pub-text-btn" :disabled="busy" @click="setListed(row, true)">
                Show
              </button>
              <button v-else type="button" class="pub-text-btn" :disabled="busy" @click="setListed(row, false)">Hide</button>
            </template>
            <button type="button" class="pub-text-btn" :disabled="busy" @click="remove(row)">Delete</button>
          </div>
        </div>
      </li>
    </ul>
    <p v-if="rows.length" class="pub-hint">Packs are featured with /feature, like addons.</p>
  </template>

  <form v-else ref="form" class="mp-form" novalidate @submit.prevent="submit" @input="touched">
    <p v-if="draft.live" class="pub-hint">The live pack stays as it is until we accept this update.</p>

    <section class="mp-field">
      <label class="pub-label" for="mp-name">Name</label>
      <input id="mp-name" v-bind="linked('name')" v-model="draft.name" class="pub-input" type="text" :maxlength="limits.name" />
      <p v-if="error('name')" id="mp-name-error" class="pub-field-error"><Icon name="alert" /><span>{{ error("name") }}</span></p>
    </section>

    <section class="mp-field">
      <span class="pub-label">Icon</span>
      <p class="pub-hint">A square PNG<template v-if="limits.icon_bytes">, up to {{ megabytes(limits.icon_bytes) }}</template>.</p>
      <div class="mp-icon-row">
        <img v-if="draft.icon" class="mp-icon" :src="draft.icon" alt="" width="56" height="56" />
        <label class="pub-text-btn mp-file">
          {{ draft.icon ? "Choose another" : "Choose a picture" }}
          <input id="mp-icon-file" v-bind="linked('icon')" type="file" accept="image/png" class="pub-sr" @change="pickIcon" />
        </label>
      </div>
      <p v-if="draft.lostIcon && !draft.iconData" class="pub-hint">
        The picture from the update we didn't accept isn't kept. This one stays unless you choose it again.
      </p>
      <p v-if="iconError || error('icon')" id="mp-icon-file-error" class="pub-field-error" role="alert">
        <Icon name="alert" /><span>{{ iconError || error("icon") }}</span>
      </p>
    </section>

    <section class="mp-field">
      <label class="pub-label" for="mp-summary">Summary</label>
      <p class="pub-hint">One short line.</p>
      <input id="mp-summary" v-bind="linked('summary')" v-model="draft.summary" class="pub-input" type="text" :maxlength="limits.summary" />
      <p v-if="error('summary')" id="mp-summary-error" class="pub-field-error"><Icon name="alert" /><span>{{ error("summary") }}</span></p>
    </section>

    <section class="mp-field">
      <label class="pub-label" for="mp-features">Features</label>
      <p class="pub-hint">One per line. Say what the pack does, not the names of the addons in it.</p>
      <textarea id="mp-features" v-bind="linked('features')" v-model="draft.features" class="pub-textarea pub-textarea--plain" rows="5"></textarea>
      <p v-if="error('features')" id="mp-features-error" class="pub-field-error"><Icon name="alert" /><span>{{ error("features") }}</span></p>
    </section>

    <section class="mp-field">
      <label class="pub-label" for="mp-search">Addons</label>
      <p class="pub-hint">
        In the order they load. The order is adjusted when an addon needs another one first.
      </p>
      <ol v-if="chosen.length" class="mp-chosen">
        <li v-for="(c, i) in chosen" :key="c.id">
          <span class="mp-position">{{ i + 1 }}</span>
          <span class="mp-chosen-text">
            <span class="mp-chosen-name">{{ c.addon?.name ?? c.id }}</span>
            <span v-if="c.addon" class="pub-quiet">{{ author(c.addon) }}</span>
            <span v-if="c.note" class="mp-reason">{{ c.note }}</span>
          </span>
          <button type="button" class="pub-text-btn" data-act="up" :aria-label="'Move ' + (c.addon?.name ?? c.id) + ' up'" :disabled="i === 0" @click="move(i, -1)">Up</button>
          <button type="button" class="pub-text-btn" data-act="down" :aria-label="'Move ' + (c.addon?.name ?? c.id) + ' down'" :disabled="i === chosen.length - 1" @click="move(i, 1)">Down</button>
          <button type="button" class="pub-text-btn" data-act="out" :aria-label="'Take out ' + (c.addon?.name ?? c.id)" @click="drop(i)">
            Take out
          </button>
        </li>
      </ol>
      <input
        id="mp-search"
        v-bind="linked('addons')"
        v-model="query"
        class="pub-input"
        type="search"
        spellcheck="false"
        placeholder="Search Discover by name or creator"
        @input.stop
        @keydown.enter.prevent="matches.length && add(matches[0].id)"
      />
      <p v-if="catalogueError" class="pub-field-error">
        <Icon name="alert" /><span>{{ catalogueError }}</span>
        <button type="button" class="pub-text-btn" @click="loadCatalogue">Try again</button>
      </p>
      <ul v-if="matches.length" class="mp-matches">
        <li v-for="a in matches" :key="a.id">
          <button type="button" class="mp-match" @click="add(a.id)">
            <span class="mp-chosen-name">{{ a.name }}</span>
            <span class="pub-quiet">{{ author(a) }}</span>
          </button>
        </li>
      </ul>
      <p v-else-if="query.trim() && catalogueReady" class="pub-quiet">Nothing in Discover matches.</p>
      <p v-if="error('addons')" id="mp-search-error" class="pub-field-error"><Icon name="alert" /><span>{{ error("addons") }}</span></p>
    </section>

    <section class="mp-field">
      <label class="pub-label" for="mp-why">Why these addons?</label>
      <p class="pub-hint">Only the people reviewing the pack read this.<template v-if="me.admin"> You can leave it empty.</template></p>
      <textarea id="mp-why" v-bind="linked('reason')" v-model="draft.reason" class="pub-textarea pub-textarea--plain" rows="5"></textarea>
      <p v-if="error('reason')" id="mp-why-error" class="pub-field-error"><Icon name="alert" /><span>{{ error("reason") }}</span></p>
    </section>

    <div v-if="problem" ref="alert" class="mp-problem" role="alert" tabindex="-1">
      <p class="pub-field-error"><Icon name="alert" /><span>{{ problem }}</span></p>
      <p v-if="missing.length" class="mp-missing">
        <span>Needed: {{ missing.map(addonName).join(", ") }}.</span>
        <button type="button" class="pub-text-btn" @click="addMissing">
          Add {{ missing.length === 1 ? "it" : "them" }}
        </button>
      </p>
    </div>

    <div class="mp-actions">
      <button type="submit" class="pub-btn pub-btn--primary" :disabled="busy">
        {{ busy ? "Sending..." : draft.live ? "Send update for review" : "Send for review" }}
      </button>
      <button type="button" class="pub-text-btn" :disabled="busy" @click="close">Cancel</button>
    </div>
  </form>
</template>

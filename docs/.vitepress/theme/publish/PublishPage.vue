<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import SiteFooter from "../site/SiteFooter.vue";
import SiteHeader from "../site/SiteHeader.vue";
import Waves from "../site/Waves.vue";
import Byline from "../site/Byline.vue";
import Invitations from "./Invitations.vue";
import Publishers from "./Publishers.vue";
import ModPacks from "./ModPacks.vue";
import { PACK_GAME, loadModPacks } from "./modpacksApi.js";
import { askSignIn, session } from "../site/account";
import { ACCOUNT_API } from "../site/api";
import { useLinks } from "../links";
import Subcategories from "./Subcategories.vue";
import { addonGame, DEFAULT_GAME, GAME_KEY, GAMES, gameName, knownGame, MARKDOWN as markdown, manifestGame, startGame } from "./games.js";
import { ApiError, BIO_MAX, HOST_NAMES, Icon, LABEL_MAX, LINKS_MAX, MEDIA_LIMITS, Markdown, NAME_MAX, NAME_MIN, SERVER_READ_MAX, Spark, Trend, UPLOAD_MAX, URL_MAX, VERSIONS_SHOWN, chars, count, dayFormat, hostOf, hueOf, mediaType, monthYear, plural, posterOf } from "./parts.js";
import { readAddon } from "./zipread.js";

const discord = "https://discord.swofty.net";
const { asset, to: link } = useLinks();
const art = { f1_25: "/games/f1-25.png", overcooked_2: "/games/overcooked-2.png", f1_manager_24: "/games/f1-manager-2024.png" };

function savedGame() {
  try {
    return localStorage.getItem(GAME_KEY);
  } catch {
    return null;
  }
}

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

const VIEWS = ["overview", "addons", "modpacks", "publish", "profile"];
const TABS = ["overview", "versions", "description", "gallery", "publishers"];
const VIEW_TITLES = { overview: "Overview", addons: "Addons", publish: "Publish", profile: "Creator profile", modpacks: "Mod packs" };

function readRoute() {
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

const gameInfo = computed(() => GAMES[game.value]);
const otherInfo = computed(() => Object.values(GAMES).find((g) => g.id !== game.value));
const state = ref("loading");
const offlineError = ref("");
const me = ref(null);

async function call(path, init = {}) {
  let res;
  try {
    res = await fetch(ACCOUNT_API + path, { ...init, credentials: "include" });
  } catch {
    throw new ApiError(0, "Couldn't reach the addon registry.");
  }
  const body = res.status === 204 ? null : await res.json().catch(() => null);
  if (!res.ok) {
    if (res.status === 401) state.value = "signed-out";
    const error = new ApiError(res.status, body?.error ?? `The registry answered ${res.status} ${res.statusText}`.trim());
    error.body = body;
    throw error;
  }
  return body;
}

function message(e) {
  if (e instanceof ApiError && e.status === 401) return "You're signed out. Sign in again to continue.";
  return e instanceof Error ? e.message : String(e);
}

const json = (body) => ({ headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });

const discordName = computed(() => me.value?.user.name ?? "");
const emailAccount = computed(() => me.value?.account?.kind === "email");
const baseName = computed(() => (emailAccount.value ? "account name" : "Discord name"));
const displayName = computed(() => me.value?.profile?.name || discordName.value);
const initial = computed(() => (displayName.value.trim()[0] ?? "?").toUpperCase());

const pdraft = reactive({ name: "", bio: "", links: [] });
const psaved = ref({ name: "", bio: "", links: [] });
const ptouched = reactive({});
const profileTried = ref(false);
const profileSaving = ref(false);
const profileError = ref("");
const profileSavedNote = ref(false);
const profileTotals = ref(null);
const profileEl = ref(null);
const route = reactive(readRoute());
const avatarBroken = ref(false);
let linkKey = 0;

function formOf(profile) {
  return {
    name: profile?.custom_name ? profile.name : "",
    bio: profile?.bio ?? "",
    links: (profile?.links ?? []).map((l) => ({ label: l.label, url: l.url })),
  };
}

function fillProfile(profile) {
  const form = formOf(profile);
  psaved.value = form;
  pdraft.name = form.name;
  pdraft.bio = form.bio;
  pdraft.links = form.links.map((l) => ({ ...l, key: ++linkKey }));
  for (const key of Object.keys(ptouched)) delete ptouched[key];
  profileTried.value = false;
  profileError.value = "";
}

const profileDirty = computed(() => {
  const draft = {
    name: pdraft.name,
    bio: pdraft.bio,
    links: pdraft.links.map((l) => ({ label: l.label, url: l.url })),
  };
  return JSON.stringify(draft) !== JSON.stringify(psaved.value);
});
const profileAway = computed(() => profileDirty.value && route.view !== "profile");
const filledLinks = computed(() => pdraft.links.filter((l) => l.label.trim() || l.url.trim()));
const bioLength = computed(() => chars(pdraft.bio));

const profileErrors = computed(() => {
  const out = { links: {} };
  const name = chars(pdraft.name.trim());
  if (name && name < NAME_MIN) out.name = `Use at least 2 characters, or leave it empty to use your ${baseName.value}.`;
  if (name > NAME_MAX) out.name = `Use at most ${NAME_MAX} characters. This is ${name}.`;
  if (bioLength.value > BIO_MAX)
    out.bio = `Shorten the bio by ${plural(bioLength.value - BIO_MAX, "character")}. It can be up to ${BIO_MAX}.`;
  for (const l of filledLinks.value) {
    const label = chars(l.label.trim());
    const url = l.url.trim();
    const errors = {};
    if (!label) errors.label = "Add a label, like YouTube.";
    else if (label > LABEL_MAX) errors.label = `Keep the label to ${LABEL_MAX} characters. This one is ${label}.`;
    if (!url) errors.url = "Add the address the link goes to.";
    else if (!url.startsWith("https://")) errors.url = "Use an https:// address.";
    else if (url.length === "https://".length) errors.url = "Add the rest of the address after https://.";
    else if (chars(url) > URL_MAX) errors.url = `The address is longer than ${URL_MAX} characters.`;
    if (errors.label || errors.url) out.links[l.key] = errors;
  }
  return out;
});

function shown(key) {
  return profileTried.value || Boolean(ptouched[key]);
}

function touch(key) {
  ptouched[key] = true;
}

function fieldError(key) {
  return shown(key) ? profileErrors.value[key] : undefined;
}

function linkError(link, part) {
  return shown(`${part}-${link.key}`) ? profileErrors.value.links[link.key]?.[part] : undefined;
}

function fixUrl(link) {
  const url = link.url.trim();
  if (url && !/^[a-z][a-z0-9+.-]*:/i.test(url) && /^[^\s/]+\.[^\s/]+/.test(url)) link.url = `https://${url}`;
  touch(`url-${link.key}`);
}

async function addLink() {
  if (pdraft.links.length >= LINKS_MAX) return;
  const key = ++linkKey;
  pdraft.links.push({ key, label: "", url: "" });
  profileSavedNote.value = false;
  await nextTick();
  document.getElementById(`link-label-${key}`)?.focus();
}

async function removeLink(i) {
  pdraft.links.splice(i, 1);
  profileSavedNote.value = false;
  await nextTick();
  const next = pdraft.links[i] ?? pdraft.links[i - 1];
  document.getElementById(next ? `link-remove-${next.key}` : "link-add")?.focus();
}

async function useDiscordName() {
  pdraft.name = "";
  profileSavedNote.value = false;
  await nextTick();
  document.getElementById("profile-name")?.focus();
}

function discardProfile() {
  fillProfile(me.value?.profile);
  profileSavedNote.value = false;
}

async function backToProfile() {
  if (route.view !== "profile") window.location.hash = "profile";
  await nextTick();
  const target = profileEl.value?.querySelector("[aria-invalid='true']") ?? document.getElementById("profile-name");
  target?.focus({ preventScroll: true });
}

async function saveProfile() {
  profileTried.value = true;
  profileError.value = "";
  profileSavedNote.value = false;
  const e = profileErrors.value;
  if (e.name || e.bio || Object.keys(e.links).length) {
    await backToProfile();
    return;
  }
  profileSaving.value = true;
  try {
    const out = await call("/v1/me/profile", {
      method: "PATCH",
      ...json({
        name: pdraft.name.trim() || null,
        bio: pdraft.bio,
        links: filledLinks.value.map((l) => ({ label: l.label.trim(), url: l.url.trim() })),
      }),
    });
    if (me.value) me.value.profile = out;
    fillProfile(out);
    profileSavedNote.value = true;
  } catch (err) {
    const text = message(err);
    profileError.value = `${text.charAt(0).toUpperCase()}${text.slice(1)}${/[.!?]$/.test(text) ? "" : "."}`;
    if (profileAway.value) await backToProfile();
  } finally {
    profileSaving.value = false;
  }
}

let totalsTicket = 0;

async function loadProfileTotals() {
  if (!me.value?.publisher) return;
  const mine = ++totalsTicket;
  let totals = null;
  try {
    const out = await call(
      `/v1/publishers/${encodeURIComponent(me.value.user.id)}?game=${encodeURIComponent(game.value)}`,
    );
    totals = out?.totals ?? null;
  } catch {}
  if (mine === totalsTicket) profileTotals.value = totals;
}

const author = computed(() => {
  const hue = hueOf(me.value?.user.id ?? "");
  const name = pdraft.name.trim() || discordName.value;
  const joined = me.value?.profile?.joined ? new Date(me.value.profile.joined) : new Date();
  return {
    name,
    initial: (name[0] ?? "?").toUpperCase(),
    tint: { backgroundColor: `hsl(${hue} 38% 32%)`, color: `hsl(${hue} 90% 86%)` },
    avatar: avatarBroken.value ? null : (me.value?.profile?.avatar ?? me.value?.user.avatar ?? null),
    joined: monthYear.format(Number.isNaN(joined.getTime()) ? new Date() : joined),
    bio: pdraft.bio.trim(),
    links: filledLinks.value.map((l) => {
      const url = l.url.trim();
      const ok = url.startsWith("https://") && url.length > "https://".length;
      return { key: l.key, label: l.label.trim() || (ok ? hostOf(url) : ""), url: ok ? url : null };
    }),
  };
});

const addons = ref([]);
const addonsLoading = ref(false);
const drafts = reactive({});
const savedText = reactive({});
const saving = reactive({});
const savedNote = reactive({});
const addonErrors = reactive({});
const yanking = reactive({});
const listing = reactive({});
const captions = reactive({});
const savedCaptions = reactive({});
const mediaBusy = reactive({});
const mediaStatus = reactive({});
const mediaErrors = reactive({});
const mediaLinks = reactive({});
const galleryOpen = reactive({});
const mediaDragging = ref(null);
const limits = computed(() => ({ ...MEDIA_LIMITS, ...(me.value?.media_limits ?? {}) }));

function liveMedia(addon) {
  return (addon.media ?? []).filter((m) => m.status !== "removed");
}

function mediaKind(m) {
  if (m.kind === "image") return "Picture";
  if (m.kind === "video") return "Video";
  return HOST_NAMES[m.host] ?? "Link";
}

function mediaPicture(m) {
  if (m.status === "removed") return null;
  return m.kind === "image" ? m.url : m.thumb;
}

function galleryPeek(addon) {
  const live = liveMedia(addon).length;
  return live
    ? `${plural(live, "item")} of ${limits.value.items_max}`
    : "Empty: add pictures, videos and video links";
}

function setMedia(addon, media) {
  upsert({ ...addon, media });
}

async function mediaCall(addon, run) {
  mediaBusy[addon.id] = true;
  mediaErrors[addon.id] = "";
  try {
    await run();
  } catch (e) {
    mediaErrors[addon.id] = message(e);
  } finally {
    mediaBusy[addon.id] = false;
  }
}

function mediaPath(addon, mid = "") {
  return `/v1/addons/${encodeURIComponent(addon.id)}/media${mid ? `/${mid}` : ""}`;
}

function current(addon) {
  return addons.value.find((a) => a.id === addon.id) ?? addon;
}

async function uploadMedia(addon, files) {
  const list = [...files];
  if (!list.length || mediaBusy[addon.id]) return;
  const failed = [];
  mediaBusy[addon.id] = true;
  mediaErrors[addon.id] = "";
  for (const [i, file] of list.entries()) {
    const type = mediaType(file);
    const video = limits.value.video_types.includes(type);
    const picture = limits.value.image_types.includes(type);
    const prefix = list.length > 1 ? `${i + 1} of ${list.length}: ` : "";
    if (!video && !picture) {
      failed.push(`${file.name}: use a PNG, JPEG or WebP picture, or an MP4 or WebM video.`);
      continue;
    }
    const max = video ? limits.value.video_max : limits.value.image_max;
    if (file.size > max) {
      failed.push(`${file.name}: ${size(file.size)} is over the ${size(max)} limit.`);
      continue;
    }
    if (liveMedia(current(addon)).length >= limits.value.items_max) {
      failed.push(`${file.name}: the gallery is full.`);
      continue;
    }
    const form = new FormData();
    if (video) {
      mediaStatus[addon.id] = `${prefix}Making a poster for ${file.name}...`;
      const poster = await posterOf(file);
      if (poster) form.append("poster", poster, "poster.jpg");
    }
    form.append("file", file, file.name);
    mediaStatus[addon.id] = `${prefix}Uploading ${file.name}...`;
    try {
      const out = await send(mediaPath(addon), form, (done) => {
        mediaStatus[addon.id] =
          done < 1
            ? `${prefix}Uploading ${file.name} ${Math.floor(done * 100)}%...`
            : `${prefix}Checking ${file.name}...`;
      });
      setMedia(current(addon), out.media);
    } catch (e) {
      failed.push(`${file.name}: ${message(e)}`);
    }
  }
  mediaBusy[addon.id] = false;
  mediaErrors[addon.id] = failed.join(" ");
}

function onMediaPick(addon, event) {
  uploadMedia(addon, event.target.files ?? []);
  event.target.value = "";
}

function onMediaDragOver(addon, event) {
  if (!event.dataTransfer?.types.includes("Files")) return;
  event.preventDefault();
  event.dataTransfer.dropEffect = "copy";
  mediaDragging.value = addon.id;
}

function onMediaDragLeave(event) {
  const next = event.relatedTarget;
  if (!next || !event.currentTarget.contains(next)) mediaDragging.value = null;
}

function onMediaDrop(addon, event) {
  event.preventDefault();
  mediaDragging.value = null;
  uploadMedia(addon, event.dataTransfer?.files ?? []);
}

async function addMediaLink(addon) {
  const url = (mediaLinks[addon.id] ?? "").trim();
  if (!url) return;
  await mediaCall(addon, async () => {
    const out = await call(mediaPath(addon), { method: "POST", ...json({ kind: "link", url }) });
    mediaLinks[addon.id] = "";
    setMedia(current(addon), out.media);
  });
}

async function saveCaption(addon, m) {
  const text = (captions[m.id] ?? "").trim();
  if (text === (m.caption ?? "")) return;
  await mediaCall(addon, async () => {
    const out = await call(mediaPath(addon, m.id), { method: "PATCH", ...json({ caption: text }) });
    savedCaptions[m.id] = text;
    captions[m.id] = text;
    setMedia(current(addon), out.media);
  });
}

async function moveMedia(addon, m, step) {
  const order = liveMedia(addon).map((x) => x.id);
  const from = order.indexOf(m.id);
  const to = from + step;
  if (from < 0 || to < 0 || to >= order.length) return;
  [order[from], order[to]] = [order[to], order[from]];
  await mediaCall(addon, async () => {
    const out = await call(mediaPath(addon), { method: "PUT", ...json({ order }) });
    setMedia(current(addon), out.media);
  });
}

async function deleteMedia(addon, m) {
  const noun = { image: "picture", video: "video" }[m.kind] ?? "video link";
  if (!window.confirm(`Delete this ${noun} from the gallery?`)) return;
  await mediaCall(addon, async () => {
    const out = await call(mediaPath(addon, m.id), { method: "DELETE" });
    setMedia(current(addon), out.media);
  });
}

async function load() {
  state.value = "loading";
  try {
    me.value = await call("/v1/me");
  } catch (e) {
    me.value = null;
    if (e instanceof ApiError && e.status === 401) {
      state.value = "signed-out";
    } else {
      offlineError.value = message(e);
      state.value = "offline";
    }
    return;
  }
  state.value = "ready";
  if (!me.value.publisher) return;
  fillProfile(me.value.profile);
  await Promise.all([loadAddons(), loadProfileTotals(), reloadModPacks()]);
}

const modPacks = ref(null);
const hasModPacks = computed(
  () => game.value === PACK_GAME && Boolean(modPacks.value?.may || modPacks.value?.packs.length),
);

async function reloadModPacks() {
  const next = await loadModPacks(call);
  if (next.error && modPacks.value && !modPacks.value.error) return;
  modPacks.value = next;
}

function track(addon) {
  const prev = savedText[addon.id];
  if (drafts[addon.id] === undefined || drafts[addon.id] === prev) drafts[addon.id] = addon.description ?? "";
  savedText[addon.id] = addon.description ?? "";
  for (const m of addon.media ?? []) {
    if (captions[m.id] === undefined || captions[m.id] === savedCaptions[m.id]) captions[m.id] = m.caption ?? "";
    savedCaptions[m.id] = m.caption ?? "";
  }
}

function sortAddons(list) {
  list.sort((a, b) => b.updated_at.localeCompare(a.updated_at));
  return list;
}

function upsert(addon) {
  track(addon);
  const list = addons.value.filter((a) => a.id !== addon.id);
  list.push(addon);
  addons.value = sortAddons(list);
}

async function loadAddons() {
  const ids = me.value?.addons ?? [];
  addonsLoading.value = true;
  const found = await Promise.all(
    ids.map((id) => call(`/v1/addons/${encodeURIComponent(id)}`).catch(() => null)),
  );
  const list = found.filter((a) => a !== null);
  list.forEach(track);
  addons.value = sortAddons(list);
  addonsLoading.value = false;
}

const left = ref("");
const addonsTitle = ref(null);

async function joined() {
  try {
    me.value = await call("/v1/me");
  } catch {
    return;
  }
  if (me.value.publisher) await Promise.all([loadAddons(), loadProfileTotals(), reloadModPacks()]);
}

function reread(id) {
  refresh(id).catch(() => {});
}

const copublish = computed(() => me.value?.publisher_invites !== undefined);

async function dropAddon(gone, said) {
  addons.value = addons.value.filter((a) => a.id !== gone.id);
  if (me.value) me.value.addons = me.value.addons.filter((id) => id !== gone.id);
  loadProfileTotals();
  const here = route.view === "addon" && route.id === gone.id;
  if (here || route.view === "addons") left.value = said;
  if (!here) return;
  window.location.hash = "addons";
  Object.assign(route, readRoute());
  await nextTick();
  addonsTitle.value?.focus();
}

function leftAddon(gone) {
  dropAddon(gone, `You left ${gone.name}.`);
}

async function lostAddon(gone) {
  await joined();
  if (me.value && !me.value.addons.includes(gone.id)) await dropAddon(gone, `You're no longer a publisher of ${gone.name}.`);
}

function creatorHref(id) {
  return `${link("/addons/")}?creator=${encodeURIComponent(id)}`;
}

async function refresh(id) {
  upsert(await call(`/v1/addons/${encodeURIComponent(id)}`));
}

async function saveDescription(addon) {
  saving[addon.id] = true;
  addonErrors[addon.id] = "";
  savedNote[addon.id] = false;
  try {
    const text = drafts[addon.id] ?? "";
    const out = await call(`/v1/addons/${encodeURIComponent(addon.id)}`, {
      method: "PATCH",
      ...json({ description: text }),
    });
    drafts[addon.id] = out.description ?? "";
    upsert(out);
    savedNote[addon.id] = true;
  } catch (e) {
    addonErrors[addon.id] = message(e);
  } finally {
    saving[addon.id] = false;
  }
}

async function setYanked(addon, v, yanked) {
  const key = `${addon.id}@${v.version}`;
  yanking[key] = true;
  addonErrors[addon.id] = "";
  try {
    await call(`/v1/addons/${encodeURIComponent(addon.id)}/versions/${encodeURIComponent(v.version)}/yank`, {
      method: "POST",
      ...json({ yanked }),
    });
    await refresh(addon.id);
  } catch (e) {
    addonErrors[addon.id] = message(e);
  } finally {
    yanking[key] = false;
  }
}

async function setUnlisted(addon, unlisted) {
  listing[addon.id] = true;
  addonErrors[addon.id] = "";
  try {
    const out = await call(`/v1/addons/${encodeURIComponent(addon.id)}`, {
      method: "PATCH",
      ...json({ unlisted }),
    });
    upsert(out);
  } catch (e) {
    addonErrors[addon.id] = message(e);
  } finally {
    listing[addon.id] = false;
  }
}

const input = ref(null);
const file = ref(null);
const preview = ref(null);
const phase = ref("idle");
const publishError = ref("");
const changelog = ref("");
const rights = ref(false);
const subPicked = ref([]);
const subOpen = ref(false);
const subError = ref("");
const subAsk = computed(
  () => subOpen.value || Boolean(preview.value?.subcategories_missing || preview.value?.subcategories?.length),
);

const subDraft = reactive({});
const subSaving = reactive({});
const subSaved = reactive({});
const subErrors = reactive({});
const subStored = (addon) => addon.subcategories ?? [];
const subChoice = (addon) => subDraft[addon.id] ?? subStored(addon);
const subDirty = (addon) => subChoice(addon).join() !== subStored(addon).join();
const hasSubcategories = (addon) => Array.isArray(addon.subcategories) && ["cars", "liveries"].includes(addon.category);

function pickUpload(ids) {
  subPicked.value = ids;
  subError.value = "";
}

function pickSubcategories(addon, ids) {
  subDraft[addon.id] = ids;
  subSaved[addon.id] = false;
  subErrors[addon.id] = "";
}

async function saveSubcategories(addon) {
  subSaving[addon.id] = true;
  subErrors[addon.id] = "";
  try {
    const out = await call(`/v1/addons/${encodeURIComponent(addon.id)}`, {
      method: "PATCH",
      ...json({ subcategories: subChoice(addon) }),
    });
    upsert(out);
    delete subDraft[addon.id];
    subSaved[addon.id] = true;
  } catch (e) {
    subErrors[addon.id] = message(e);
  } finally {
    subSaving[addon.id] = false;
  }
}

const dragging = ref(false);
const published = ref(null);
const uploaded = ref(0);
const fileInfo = ref(null);
const maxUpload = computed(() => me.value?.max_upload ?? UPLOAD_MAX);
let ticket = 0;

function resetPublish() {
  ticket++;
  file.value = null;
  preview.value = null;
  fileInfo.value = null;
  phase.value = "idle";
  publishError.value = "";
  changelog.value = "";
  rights.value = false;
  subPicked.value = [];
  subOpen.value = false;
  subError.value = "";
  if (input.value) input.value.value = "";
}

async function choose(chosen) {
  if (!chosen) return;
  resetPublish();
  published.value = null;
  file.value = chosen;
  if (!/\.(zip|swoftyaddon)$/i.test(chosen.name)) {
    publishError.value = `${chosen.name} isn't a .zip. Zip the addon folder with swofty.json at its root, then drop the zip here.`;
    return;
  }
  if (chosen.size > maxUpload.value) {
    publishError.value = `${size(chosen.size)} is over the ${size(maxUpload.value)} limit for one addon.`;
    return;
  }
  const mine = ticket;
  phase.value = "checking";
  try {
    const out = await check(chosen, mine);
    if (mine !== ticket) return;
    preview.value = out;
    subPicked.value = [...(out.subcategories ?? [])];
    fileInfo.value = { name: out.manifest.name, game: manifestGame(out.manifest) };
    phase.value = "preview";
  } catch (e) {
    if (mine !== ticket) return;
    publishError.value = message(e);
    phase.value = "idle";
  }
}

function localInfo(text, fallback) {
  try {
    const m = JSON.parse(text);
    return { name: typeof m?.name === "string" && m.name.trim() ? m.name.trim() : fallback, game: manifestGame(m) };
  } catch {
    return null;
  }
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
    return call("/v1/publish?dry_run=1", {
      method: "POST",
      ...json({ names: listed.names, size: chosen.size, manifest: listed.manifest }),
    });
  }
  const form = new FormData();
  form.append("file", chosen);
  return call("/v1/publish?dry_run=1", { method: "POST", body: form });
}

function send(path, form, progress) {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", ACCOUNT_API + path);
    xhr.withCredentials = true;
    xhr.upload.onprogress = (event) => {
      if (event.lengthComputable && event.total) progress(Math.min(event.loaded / event.total, 0.999));
    };
    xhr.upload.onload = () => progress(1);
    xhr.onerror = () => reject(new ApiError(0, "Couldn't reach the addon registry."));
    xhr.onload = () => {
      let body = null;
      try {
        body = xhr.responseText ? JSON.parse(xhr.responseText) : null;
      } catch {
        body = null;
      }
      if (xhr.status >= 200 && xhr.status < 300) {
        resolve(body);
        return;
      }
      if (xhr.status === 401) state.value = "signed-out";
      const error = new ApiError(xhr.status, body?.error ?? `The registry answered ${xhr.status} ${xhr.statusText}`.trim());
      error.body = body;
      reject(error);
    };
    xhr.send(form);
  });
}

function onPick(event) {
  choose(event.target.files?.[0]);
}

function onDragOver(event) {
  if (!event.dataTransfer?.types.includes("Files")) return;
  event.preventDefault();
  event.dataTransfer.dropEffect = "copy";
  dragging.value = true;
}

function onDragLeave(event) {
  const next = event.relatedTarget;
  if (!next || !event.currentTarget.contains(next)) dragging.value = false;
}

function onDrop(event) {
  event.preventDefault();
  dragging.value = false;
  choose(event.dataTransfer?.files?.[0]);
}

async function publish() {
  if (!file.value || !preview.value || !rights.value || (subAsk.value && !subPicked.value.length)) return;
  const mine = ticket;
  phase.value = "publishing";
  publishError.value = "";
  subError.value = "";
  uploaded.value = 0;
  const form = new FormData();
  form.append("changelog", changelog.value.trim());
  form.append("rights", rightsText.value);
  if (subAsk.value) form.append("subcategories", JSON.stringify(subPicked.value));
  form.append("file", file.value);
  try {
    const out = await send("/v1/publish", form, (done) => {
      if (mine === ticket) uploaded.value = done;
    });
    if (mine !== ticket) return;
    resetPublish();
    published.value = out;
    if (me.value && !me.value.addons.includes(out.addon.id)) me.value.addons.push(out.addon.id);
    upsert(out.addon);
    refresh(out.addon.id).catch(() => {});
  } catch (e) {
    if (mine !== ticket) return;
    if (e.body?.code === "subcategories") {
      subError.value = message(e);
      subOpen.value = true;
    } else {
      publishError.value = message(e);
    }
    phase.value = "preview";
  }
}

const manifest = computed(() => preview.value?.manifest ?? null);
const namespaceList = computed(() => {
  const ns = me.value?.namespaces;
  if (!ns) return [];
  return ns.username && !ns.own.includes(ns.username) ? [...ns.own, ns.username] : ns.own;
});
const gameAddons = computed(() => addons.value.filter((a) => addonGame(a) === game.value));
const rightsText = computed(() => me.value?.rights_by_game?.[game.value] ?? me.value?.rights ?? "");
const otherAddons = computed(() => addons.value.filter((a) => addonGame(a) === otherInfo.value.id));
const previewGame = computed(() => knownGame(fileInfo.value?.game));
const wrongGame = computed(() => previewGame.value !== null && previewGame.value !== game.value);
const existing = computed(() => gameAddons.value.find((a) => a.id === manifest.value?.id) ?? null);

function statusOf(v) {
  return v?.status === "pending" || v?.status === "rejected" ? v.status : "approved";
}

function waiting(a) {
  return a.versions.filter((v) => statusOf(v) === "pending").length;
}

function reviewedLine(v) {
  const by = typeof v.reviewed_by === "object" ? v.reviewed_by?.name : v.reviewed_by;
  const who = by ? `by ${by}` : "";
  const when = v.reviewed_at ? date(v.reviewed_at) : "";
  return ["Reviewed", who, when && `on ${when}`].filter(Boolean).join(" ");
}

function reviewTitle(v) {
  if (statusOf(v) === "pending") return "Swofty reviews each version before players get it";
  return v.reviewed_by || v.reviewed_at ? reviewedLine(v) : undefined;
}

function number(n) {
  return count.format(n ?? 0);
}

function size(bytes) {
  const short = (n) => n.toFixed(1).replace(/\.0$/, "");
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${short(bytes / 1024)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${short(bytes / 1024 / 1024)} MB`;
  return `${short(bytes / 1024 / 1024 / 1024)} GB`;
}

function date(iso) {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : dayFormat.format(d);
}

function iconUrl(addon) {
  if (!addon.icon) return null;
  const v = addon.latest?.version ?? addon.updated_at;
  return `${addon.icon}${addon.icon.includes("?") ? "&" : "?"}v=${encodeURIComponent(v)}`;
}

function peek(text) {
  const line = (text ?? "").split("\n").find((l) => l.trim()) ?? "";
  return line ? line.replace(/^[#>*\-\s]+/, "").slice(0, 90) : "Not set yet";
}

function launcher(req) {
  return req ? req : "Any version";
}

const allVersions = reactive({});
const addonQuery = ref("");
const addonSort = ref("updated");

const SORTS = {
  updated: (a, b) => (b.latest?.published_at ?? b.updated_at ?? "").localeCompare(a.latest?.published_at ?? a.updated_at ?? ""),
  recent: (a, b) => (b.downloads_30d ?? 0) - (a.downloads_30d ?? 0),
  downloads: (a, b) => (b.downloads ?? 0) - (a.downloads ?? 0),
  stars: (a, b) => (b.stars ?? 0) - (a.stars ?? 0),
  name: (a, b) => a.name.localeCompare(b.name),
};

const listedAddons = computed(() => {
  const q = addonQuery.value.trim().toLowerCase();
  const list = q
    ? gameAddons.value.filter((a) => a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q))
    : [...gameAddons.value];
  return list.sort(SORTS[addonSort.value] ?? SORTS.updated);
});

const addon = computed(() => (route.view === "addon" ? (gameAddons.value.find((a) => a.id === route.id) ?? null) : null));

function addonHref(a, tab = "overview") {
  return `#addon/${a.id}${tab === "overview" ? "" : `/${tab}`}`;
}

function openRow(a, event) {
  if (event.target.closest("a, button, input")) return;
  window.location.hash = addonHref(a);
}

const elsewhere = computed(() =>
  Object.values(GAMES)
    .filter((g) => g.id !== game.value)
    .map((g) => ({ id: g.id, name: g.name, count: addons.value.filter((a) => addonGame(a) === g.id).length }))
    .filter((g) => g.count > 0),
);

const sums = computed(() => {
  const out = { downloads: 0, d30: 0, stars: 0, listed: 0, waiting: 0 };
  for (const a of gameAddons.value) {
    out.downloads += a.downloads ?? 0;
    out.d30 += a.downloads_30d ?? 0;
    out.stars += a.stars ?? 0;
    if (!a.unlisted) out.listed += 1;
    out.waiting += waiting(a);
  }
  return out;
});

const totalTrend = computed(() => {
  const byDay = new Map();
  for (const a of gameAddons.value) {
    (a.trend?.days ?? []).forEach((d, i) => byDay.set(d, (byDay.get(d) ?? 0) + (a.trend.downloads?.[i] ?? 0)));
  }
  const days = [...byDay.keys()].sort();
  return { days, downloads: days.map((d) => byDay.get(d)) };
});

const week = computed(() => {
  const v = totalTrend.value.downloads;
  const now = v.slice(-7).reduce((a, b) => a + b, 0);
  const before = v.slice(-14, -7).reduce((a, b) => a + b, 0);
  return { now, change: before > 0 ? Math.round(((now - before) / before) * 100) : null };
});

const topAddons = computed(() => [...gameAddons.value].sort(SORTS.recent).slice(0, 5));

function share(a) {
  const top = topAddons.value[0]?.downloads_30d ?? 0;
  return top > 0 ? Math.max(2, Math.round(((a.downloads_30d ?? 0) / top) * 100)) : 0;
}

const recentVersions = computed(() =>
  gameAddons.value
    .flatMap((a) => a.versions.map((version) => ({ addon: a, version })))
    .sort((x, y) => (y.version.published_at ?? "").localeCompare(x.version.published_at ?? ""))
    .slice(0, 6),
);

function reviewNotes(a) {
  return a.versions.filter(
    (v) =>
      statusOf(v) === "pending" ||
      (statusOf(v) === "rejected" && (!a.latest || (v.published_at ?? "") > (a.latest.published_at ?? ""))),
  );
}

const attention = computed(() => {
  const out = [];
  for (const a of gameAddons.value) {
    for (const v of reviewNotes(a)) {
      const pending = statusOf(v) === "pending";
      out.push({
        key: `${a.id}@${v.version}`,
        tone: pending ? "warn" : "bad",
        icon: pending ? "clock" : "alert",
        title: pending ? `${a.name} ${v.version} is waiting for review` : `${a.name} ${v.version} was rejected`,
        text: pending ? `Submitted ${date(v.published_at)}.` : v.review_note || "No reason given.",
        href: addonHref(a, "versions"),
      });
    }
    if (a.unlisted && a.unlisted_by === "swofty") {
      out.push({
        key: `${a.id}-unlisted`,
        tone: "bad",
        icon: "eye-off",
        title: `Swofty unlisted ${a.name}`,
        text: a.delisted_reason === "no_icon" ? "It has no icon. Publish a version with one to list it again." : "Ask Swofty to list it again.",
        href: addonHref(a),
      });
    }
  }
  if (!psaved.value.bio) {
    out.push({
      key: "bio",
      tone: "info",
      icon: "user",
      title: "Your creator profile has no bio",
      text: "Add a line or two so players know who makes these addons.",
      href: "#profile",
    });
  }
  return out;
});

const nav = computed(() => [
  { id: "overview", label: "Overview", icon: "grid", on: route.view === "overview", count: attention.value.length || null, tone: "warn" },
  { id: "addons", label: "Addons", icon: "box", on: route.view === "addons" || route.view === "addon", count: gameAddons.value.length || null },
  ...(hasModPacks.value ? [{ id: "modpacks", label: "Mod packs", icon: "layers", on: route.view === "modpacks" }] : []),
  { id: "publish", label: "Publish", icon: "upload", on: route.view === "publish" },
  { id: "profile", label: "Creator profile", icon: "user", on: route.view === "profile", dot: profileDirty.value },
]);

const addonTabs = computed(() =>
  addon.value
    ? [
        { id: "overview", label: "Overview", icon: "grid" },
        { id: "versions", label: "Versions", icon: "layers", count: addon.value.versions.length },
        { id: "description", label: "Description", icon: "pencil" },
        { id: "gallery", label: "Gallery", icon: "image", count: liveMedia(addon.value).length || null },
        ...(copublish.value
          ? [{ id: "publishers", label: "Publishers", icon: "user", count: addon.value.publishers?.length || null }]
          : []),
      ]
    : [],
);

function rejectedCount(a) {
  return a.versions.filter((v) => statusOf(v) === "rejected").length;
}

function shownVersions(a) {
  if (allVersions[a.id] || a.versions.length <= VERSIONS_SHOWN) return a.versions;
  return a.versions.filter((v, i) => i < VERSIONS_SHOWN || statusOf(v) !== "approved");
}

function hiddenVersions(a) {
  return a.versions.length - shownVersions(a).length;
}

function changelogLine(v) {
  const lines = (v.changelog ?? "").split("\n").map((l) => l.trim());
  const line = lines.find((l) => l && !/^#+\s/.test(l) && !/^[A-Za-z ]+:$/.test(l)) ?? "";
  return line.replace(/^[-*>\s]+/, "").replace(/\*\*|__|`/g, "").slice(0, 160);
}



function followHash() {
  const next = readRoute();
  const moved = next.view !== route.view || next.id !== route.id;
  Object.assign(route, next);
  if (moved && next.view !== "addons") left.value = "";
  const found = next.view === "addon" ? addons.value.find((a) => a.id === next.id) : null;
  if (found) game.value = addonGame(found);
  if (moved) window.scrollTo({ top: 0 });
}

watch(
  () => [route.view, addon.value?.name, state.value],
  () => {
    const name = route.view === "addon" ? (addon.value?.name ?? route.id) : VIEW_TITLES[route.view];
    document.title = state.value === "ready" && me.value?.publisher ? `${name} · Publishing · Swofty Launcher` : "Publishing · Swofty Launcher";
  },
  { immediate: true },
);

watch(addonsLoading, (busy, was) => {
  if (!was || busy || route.view !== "addon" || addon.value) return;
  const found = addons.value.find((a) => a.id === route.id);
  if (found) game.value = addonGame(found);
});

watch(game, (g) => {
  if (route.view === "addon") {
    const found = addons.value.find((a) => a.id === route.id);
    if (found && addonGame(found) !== g) window.location.hash = "addons";
  }
});

watch(game, () => {
  loadProfileTotals();
});

watch(
  () => [state.value, copublish.value, route.tab],
  () => {
    if (state.value === "ready" && !copublish.value && route.tab === "publishers") route.tab = "overview";
  },
);

function holdPage(event) {
  if (!profileDirty.value && phase.value !== "publishing") return;
  event.preventDefault();
  event.returnValue = "";
}

function signedOut() {
  me.value = null;
  addons.value = [];
  modPacks.value = null;
  fillProfile(null);
  profileTotals.value = null;
  resetPublish();
  published.value = null;
  state.value = "signed-out";
}

onMounted(() => {
  window.addEventListener("hashchange", followHash);
  window.addEventListener("beforeunload", holdPage);
  session.leaving = () =>
    !profileDirty.value || window.confirm("Sign out and lose the unsaved changes to your creator profile?");
  load();
});

onBeforeUnmount(() => {
  window.removeEventListener("hashchange", followHash);
  window.removeEventListener("beforeunload", holdPage);
  session.leaving = null;
});

watch(
  () => [session.state, session.me],
  ([now]) => {
    if (now === "out" && me.value) signedOut();
    else if (now === "in" && state.value === "signed-out") load();
  },
);
const bioMax = BIO_MAX;
const linksMax = LINKS_MAX;
const versionsShown = VERSIONS_SHOWN;
</script>

<template>
  <div class="sw pub-page">
    <Waves />
    <SiteHeader />
    <main class="pub-main pub">
      <nav class="pub-games" aria-label="Game">
        <button v-for="g in GAMES" :key="g.id" type="button" :aria-pressed="g.id === game" @click="game = g.id">
          <img :src="asset(art[g.id])" alt="" width="28" height="28" />{{ g.name }}
        </button>
      </nav>
      <p v-if="state === 'loading'" class="pub-quiet pub-loading">Checking whether you're signed in...</p>

      <div v-else-if="state === 'offline'" class="custom-block danger pub-block">
        <p class="pub-line"><Icon name="alert" /><span>{{ offlineError }} Check your connection and try again.</span></p>
        <button type="button" class="pub-btn" @click="load">Try again</button>
      </div>

      <div v-else-if="state === 'signed-out'" class="pub-welcome">
        <section class="pub-signin" aria-labelledby="sign-in-title">
          <h1 id="sign-in-title" class="dash-title">Publish your addons</h1>
          <p>
            Players find them in Discover in the launcher and install them in a click. Publishing needs the
            <span class="pub-role">Swofty Addon Creator</span> role in the
            <a :href="discord" rel="noopener">Swofty Developments Discord</a>. Swofty gives it to email accounts too.
          </p>
          <button type="button" class="sw-btn sw-btn--go pub-signin-go" @click="askSignIn">Sign in to publish</button>
        </section>

        <ol class="pub-steps" aria-label="How publishing works">
          <li>
            <span class="pub-step-n" aria-hidden="true">1</span>
            <span class="pub-step-icon"><Icon name="box" /></span>
            <h3>Zip your addon</h3>
            <p>
              Zip your {{ gameInfo.name }} addon folder with <code>swofty.json</code> at its root. See
              <a :href="gameInfo.docs">{{ gameInfo.docsName }}</a>.
            </p>
          </li>
          <li>
            <span class="pub-step-n" aria-hidden="true">2</span>
            <span class="pub-step-icon"><Icon name="upload" /></span>
            <h3>Drop it here</h3>
            <p>Check what the registry read from it: the id, version, what it needs and whether it runs code.</p>
          </li>
          <li>
            <span class="pub-step-n" aria-hidden="true">3</span>
            <span class="pub-step-icon"><Icon name="check" /></span>
            <h3>Swofty reviews it</h3>
            <p>Once it's approved, it's in Discover, and players who have the addon get the update offered.</p>
          </li>
        </ol>
      </div>

      <template v-else-if="me">

        <Invitations v-if="!me.publisher && copublish" :call="call" :target="route.tab === 'invitations'" :accepted="joined" />

        <div v-if="!me.publisher" class="custom-block warning pub-block pub-norole">
          <p v-if="emailAccount">
            <strong>Publishing needs the Swofty Addon Creator role.</strong> Swofty turns it on for email accounts. Ask for it
            in the Swofty Developments Discord with the email you signed in with, <span class="pub-strong">{{ me.account.email }}</span>,
            then reload this page.
          </p>
          <p v-else>
            <strong>Publishing needs the Swofty Addon Creator role.</strong> Your Discord account doesn't have it in the
            Swofty Developments Discord. Ask for it there, then sign out and sign in again.
          </p>
          <div class="pub-actions">
            <a class="pub-btn pub-btn--primary" :href="discord" rel="noopener">
              <Icon name="discord" />
              <span>Open discord.swofty.net</span>
            </a>
          </div>
        </div>

        <div v-else class="dash">
          <aside class="dash-side">
            <nav class="dash-nav" aria-label="Publishing">
              <a
                v-for="n in nav"
                :key="n.id"
                class="dash-link"
                :class="{ on: n.on }"
                :href="'#' + n.id"
                :aria-current="n.on ? 'page' : undefined"
              >
                <Icon :name="n.icon" />
                <span class="dash-link-text">{{ n.label }}</span>
                <span v-if="n.count" class="dash-link-count" :class="n.tone && 'dash-link-count--' + n.tone">{{ n.count }}</span>
                <span v-if="n.dot" class="dash-link-dot" title="Unsaved changes"></span>
              </a>
            </nav>
            <div class="dash-side-card">
              <img v-if="author.avatar" class="pub-avatar" :src="author.avatar" alt="" width="40" height="40" @error="avatarBroken = true" />
              <span v-else class="pub-avatar" :style="author.tint" aria-hidden="true">{{ author.initial }}</span>
              <span class="dash-side-who">
                <span class="dash-side-name">{{ author.name }}</span>
                <span class="dash-side-role"><Icon name="check" />Addon Creator</span>
              </span>
            </div>
            <a class="dash-side-doc" :href="gameInfo.docs">
              <Icon name="book" /><span>{{ gameInfo.docsName }}</span><Icon name="external" />
            </a>
          </aside>

          <div class="dash-main">
            <template v-if="route.view === 'overview'">
              <Invitations v-if="copublish" :call="call" :target="route.tab === 'invitations'" :accepted="joined" />

              <header class="dash-head">
                <div>
                  <p class="dash-kicker">{{ gameInfo.name }} · Overview</p>
                  <h1 class="dash-title">Welcome back, {{ author.name }}</h1>
                </div>
                <a class="pub-btn pub-btn--primary" href="#publish"><Icon name="upload" /><span>Publish</span></a>
              </header>

              <p v-if="addonsLoading && !addons.length" class="pub-card pub-quiet">Loading your addons...</p>

              <section v-else-if="!gameAddons.length" class="pub-card dash-start">
                <span class="dash-start-icon"><Icon name="box" /></span>
                <h2 class="dash-card-title">Publish your first {{ gameInfo.name }} addon</h2>
                <p class="dash-card-text">
                  Zip your addon folder with <code>swofty.json</code> at its root and drop it on the Publish page. Swofty
                  reviews it, then it's in Discover. See <a :href="gameInfo.docs">{{ gameInfo.docsName }}</a>.
                </p>
                <div class="pub-actions">
                  <a class="pub-btn pub-btn--primary" href="#publish"><Icon name="upload" /><span>Publish an addon</span></a>
                </div>
                <p v-if="elsewhere.length" class="pub-hint dash-elsewhere">
                  You have
                  <template v-for="(g, i) in elsewhere" :key="g.id"
                    ><template v-if="i">{{ i === elsewhere.length - 1 ? " and " : ", " }}</template
                    ><button type="button" class="pub-text-btn" @click="game = g.id">{{ plural(g.count, g.name + " addon") }}</button></template
                  >.
                </p>
              </section>

              <template v-else>
                <div class="dash-kpis">
                  <div class="dash-kpi">
                    <span class="dash-kpi-label"><Icon name="download" />Downloads</span>
                    <span class="dash-kpi-value">{{ number(sums.downloads) }}</span>
                    <span class="dash-kpi-sub">{{ number(sums.d30) }} in the last 30 days</span>
                  </div>
                  <div class="dash-kpi">
                    <span class="dash-kpi-label"><Icon name="trend" />Last 7 days</span>
                    <span class="dash-kpi-value">{{ number(week.now) }}</span>
                    <span v-if="week.change !== null" class="dash-kpi-sub" :class="week.change >= 0 ? 'dash-up' : 'dash-down'">
                      {{ week.change >= 0 ? "Up" : "Down" }} {{ Math.abs(week.change) }}% on the week before
                    </span>
                    <span v-else class="dash-kpi-sub">No downloads the week before</span>
                  </div>
                  <div class="dash-kpi">
                    <span class="dash-kpi-label"><Icon name="star" />Stars</span>
                    <span class="dash-kpi-value">{{ number(sums.stars) }}</span>
                    <span class="dash-kpi-sub">across {{ plural(gameAddons.length, "addon") }}</span>
                  </div>
                  <div class="dash-kpi">
                    <span class="dash-kpi-label"><Icon name="box" />Addons</span>
                    <span class="dash-kpi-value">{{ number(gameAddons.length) }}</span>
                    <span class="dash-kpi-sub">
                      {{ sums.listed }} listed<template v-if="sums.waiting"> · {{ sums.waiting }} waiting for review</template>
                    </span>
                  </div>
                </div>

                <div class="dash-grid">
                  <section class="pub-card dash-chart">
                    <div class="dash-card-head">
                      <div>
                        <h2 class="dash-card-title">Downloads by day</h2>
                        <p class="dash-card-sub">All your {{ gameInfo.name }} addons, last {{ totalTrend.days.length }} days</p>
                      </div>
                      <span class="dash-card-num">{{ number(sums.d30) }}</span>
                    </div>
                    <Trend v-if="totalTrend.days.length" :trend="totalTrend" :width="640" :height="150" />
                    <p v-else class="pub-quiet">No downloads yet.</p>
                  </section>

                  <section class="pub-card dash-attention">
                    <div class="dash-card-head">
                      <h2 class="dash-card-title">Needs your attention</h2>
                      <span v-if="attention.length" class="dash-link-count dash-link-count--warn">{{ attention.length }}</span>
                    </div>
                    <ul v-if="attention.length" class="dash-list">
                      <li v-for="t in attention" :key="t.key">
                        <a class="dash-todo" :class="'dash-todo--' + t.tone" :href="t.href">
                          <span class="dash-todo-icon"><Icon :name="t.icon" /></span>
                          <span class="dash-todo-body">
                            <span class="dash-todo-title">{{ t.title }}</span>
                            <span class="dash-todo-text">{{ t.text }}</span>
                          </span>
                          <Icon name="chevron" class="dash-todo-go" />
                        </a>
                      </li>
                    </ul>
                    <p v-else class="dash-clear"><Icon name="check" /><span>Nothing needs you right now.</span></p>
                  </section>
                </div>

                <div class="dash-grid dash-grid--even">
                  <section class="pub-card">
                    <div class="dash-card-head">
                      <div>
                        <h2 class="dash-card-title">Top addons</h2>
                        <p class="dash-card-sub">Downloads in the last 30 days</p>
                      </div>
                      <a class="pub-text-btn" href="#addons"><span>All addons</span><Icon name="arrow" /></a>
                    </div>
                    <ol class="dash-list dash-top">
                      <li v-for="(a, i) in topAddons" :key="a.id">
                        <a class="dash-row" :href="addonHref(a)">
                          <span class="dash-rank">{{ i + 1 }}</span>
                          <img v-if="iconUrl(a)" class="dash-row-icon" :src="iconUrl(a)" alt="" width="36" height="36" loading="lazy" />
                          <span v-else class="dash-row-icon pub-addon-icon--blank" aria-hidden="true"><Icon name="box" /></span>
                          <span class="dash-row-main">
                            <span class="dash-row-name">{{ a.name }}</span>
                            <span class="dash-bar"><i :style="{ width: share(a) + '%' }"></i></span>
                          </span>
                          <span class="dash-row-num">{{ number(a.downloads_30d ?? 0) }}</span>
                        </a>
                      </li>
                    </ol>
                  </section>

                  <section class="pub-card">
                    <div class="dash-card-head">
                      <div>
                        <h2 class="dash-card-title">Recent versions</h2>
                        <p class="dash-card-sub">The latest on your addons</p>
                      </div>
                    </div>
                    <ol class="dash-list">
                      <li v-for="r in recentVersions" :key="r.addon.id + '@' + r.version.version">
                        <a class="dash-row" :href="addonHref(r.addon, 'versions')">
                          <img v-if="iconUrl(r.addon)" class="dash-row-icon" :src="iconUrl(r.addon)" alt="" width="36" height="36" loading="lazy" />
                          <span v-else class="dash-row-icon pub-addon-icon--blank" aria-hidden="true"><Icon name="box" /></span>
                          <span class="dash-row-main">
                            <span class="dash-row-name">{{ r.addon.name }} <code>{{ r.version.version }}</code></span>
                            <span class="dash-row-sub">{{ changelogLine(r.version) || "No changelog" }}</span>
                          </span>
                          <span class="dash-row-side">
                            <span v-if="statusOf(r.version) === 'pending'" class="pub-status pub-status--warn">Pending</span>
                            <span v-else-if="statusOf(r.version) === 'rejected'" class="pub-status pub-status--bad">Rejected</span>
                            <span v-else-if="r.version.yanked" class="pub-status pub-status--warn">Yanked</span>
                            <span v-else class="pub-status pub-status--good">Approved</span>
                            <span class="dash-row-date">{{ date(r.version.published_at) }}</span>
                          </span>
                        </a>
                      </li>
                    </ol>
                  </section>
                </div>
              </template>
            </template>

            <template v-else-if="route.view === 'addons'">
              <header class="dash-head">
                <div>
                  <p class="dash-kicker">{{ gameInfo.name }}</p>
                  <h1 ref="addonsTitle" class="dash-title" tabindex="-1">
                    Addons<span v-if="gameAddons.length" class="pub-heading-count">{{ number(gameAddons.length) }}</span>
                  </h1>
                </div>
                <a class="pub-btn pub-btn--primary" href="#publish"><Icon name="plus" /><span>New addon or version</span></a>
              </header>

              <p v-if="left" class="pub-ok" role="status"><Icon name="check" />{{ left }}</p>
              <p v-if="addonsLoading && !addons.length" class="pub-card pub-quiet">Loading your addons...</p>
              <p v-else-if="!gameAddons.length" class="pub-empty">
                <Icon name="box" /><span>{{ gameInfo.name }} addons you publish show up here.</span>
              </p>
              <template v-else>
                <div class="dash-toolbar">
                  <label class="pub-search">
                    <Icon name="search" />
                    <span class="pub-sr">Find one of your addons</span>
                    <input v-model="addonQuery" class="pub-input" type="search" spellcheck="false" placeholder="Find an addon by name or id" />
                  </label>
                  <label class="dash-sort">
                    <span>Sort by</span>
                    <select v-model="addonSort" class="pub-input">
                      <option value="updated">Recently updated</option>
                      <option value="recent">Last 30 days</option>
                      <option value="downloads">Downloads</option>
                      <option value="stars">Stars</option>
                      <option value="name">Name</option>
                    </select>
                  </label>
                </div>
                <p v-if="!listedAddons.length" class="pub-quiet">No addon of yours matches "{{ addonQuery.trim() }}".</p>
                <div v-else class="pub-card dash-table-card">
                  <table class="dash-table">
                    <thead>
                      <tr>
                        <th>Addon</th>
                        <th class="dash-col-status">Status</th>
                        <th class="dash-col-version">Version</th>
                        <th class="num">Last 30 days</th>
                        <th class="num dash-col-total">Downloads</th>
                        <th class="num dash-col-stars">Stars</th>
                        <th class="dash-col-updated">Updated</th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr v-for="a in listedAddons" :key="a.id" @click="openRow(a, $event)">
                        <td>
                          <a class="dash-addon" :href="addonHref(a)">
                            <img v-if="iconUrl(a)" class="dash-row-icon" :src="iconUrl(a)" alt="" width="40" height="40" loading="lazy" />
                            <span v-else class="dash-row-icon pub-addon-icon--blank" aria-hidden="true"><Icon name="box" /></span>
                            <span class="dash-addon-text">
                              <span class="dash-row-name">{{ a.name }}</span>
                              <code>{{ a.id }}</code>
                            </span>
                          </a>
                          <Byline v-if="a.publishers?.length > 1" class="dash-byline" :people="a.publishers" :href="creatorHref" :more="addonHref(a, 'publishers')" />
                        </td>
                        <td class="dash-col-status">
                          <span class="dash-tags">
                            <span v-if="a.unlisted" class="pub-status pub-status--muted">{{ a.unlisted_by === "swofty" ? "Unlisted by Swofty" : "Unlisted" }}</span>
                            <span v-else class="pub-status pub-status--good">Listed</span>
                            <span v-if="waiting(a)" class="pub-tag pub-tag--warn">{{ waiting(a) }} in review</span>
                            <span v-if="rejectedCount(a)" class="pub-tag pub-tag--bad">{{ rejectedCount(a) }} rejected</span>
                          </span>
                        </td>
                        <td class="dash-col-version"><code>{{ a.latest ? a.latest.version : "None" }}</code></td>
                        <td class="num">
                          <span class="dash-num-spark">
                            <Spark :values="a.trend?.downloads ?? []" />
                            <span>{{ number(a.downloads_30d ?? 0) }}</span>
                          </span>
                        </td>
                        <td class="num dash-col-total">{{ number(a.downloads) }}</td>
                        <td class="num dash-col-stars">{{ number(a.stars) }}</td>
                        <td class="dash-col-updated">{{ a.latest ? date(a.latest.published_at) : "Never" }}</td>
                      </tr>
                    </tbody>
                  </table>
                </div>
              </template>
              <p v-if="!addonsLoading && elsewhere.length" class="pub-hint dash-elsewhere">
                You also have
                <template v-for="(g, i) in elsewhere" :key="g.id"
                  ><template v-if="i">{{ i === elsewhere.length - 1 ? " and " : ", " }}</template
                  ><button type="button" class="pub-text-btn" @click="game = g.id">{{ plural(g.count, g.name + " addon") }}</button></template
                >.
              </p>
            </template>

            <template v-else-if="route.view === 'addon'">
              <nav class="dash-crumbs" aria-label="Breadcrumb">
                <a href="#addons">Addons</a>
                <Icon name="chevron" />
                <span aria-current="page">{{ addon?.name ?? route.id }}</span>
              </nav>

              <p v-if="!addon && addonsLoading" class="pub-card pub-quiet">Loading {{ route.id }}...</p>
              <p v-else-if="!addon" class="pub-empty">
                <Icon name="box" />
                <span>None of your {{ gameInfo.name }} addons is <code>{{ route.id }}</code>. <a href="#addons">See your addons</a>.</span>
              </p>

              <template v-else>
                <header class="pub-card dash-addon-head">
                  <img v-if="iconUrl(addon)" class="dash-addon-icon" :src="iconUrl(addon)" alt="" width="80" height="80" />
                  <span v-else class="dash-addon-icon pub-addon-icon--blank" aria-hidden="true"><Icon name="box" /></span>
                  <div class="dash-addon-title">
                    <h1 class="dash-title">{{ addon.name }}</h1>
                    <p class="dash-addon-meta">
                      <code>{{ addon.id }}</code>
                      <span>{{ addon.latest ? "v" + addon.latest.version : "No live version" }}</span>
                      <span v-if="addon.latest">Updated {{ date(addon.latest.published_at) }}</span>
                      <span v-if="addon.unlisted" class="pub-status pub-status--muted">{{ addon.unlisted_by === "swofty" ? "Unlisted by Swofty" : "Unlisted" }}</span>
                      <span v-else class="pub-status pub-status--good">Listed</span>
                      <span v-if="waiting(addon)" class="pub-tag pub-tag--warn">{{ waiting(addon) }} waiting for review</span>
                      <span v-if="addon.level_content" class="pub-tag pub-tag--level">Level content</span>
                      <span v-if="addon.latest?.native" class="pub-tag pub-tag--native">{{ gameInfo.codeTag }}</span>
                    </p>
                    <p v-if="addon.publishers?.length > 1" class="dash-addon-summary">
                      <Byline :people="addon.publishers" :size="24" :href="creatorHref" :more="addonHref(addon, 'publishers')" />
                    </p>
                    <p v-if="addon.summary" class="dash-addon-summary">{{ addon.summary }}</p>
                  </div>
                  <div class="dash-addon-actions">
                    <a class="pub-btn pub-btn--primary" href="#publish"><Icon name="upload" /><span>Publish a version</span></a>
                  </div>
                </header>

                <nav class="dash-tabs" aria-label="Addon">
                  <a
                    v-for="t in addonTabs"
                    :key="t.id"
                    class="dash-tab"
                    :class="{ on: route.tab === t.id }"
                    :href="addonHref(addon, t.id)"
                    :aria-current="route.tab === t.id ? 'page' : undefined"
                  >
                    <Icon :name="t.icon" /><span>{{ t.label }}</span><span v-if="t.count" class="dash-tab-count">{{ t.count }}</span>
                  </a>
                </nav>

                <p v-if="addonErrors[addon.id]" class="pub-error" role="alert">
                  <Icon name="alert" /><span>{{ addonErrors[addon.id] }}</span>
                </p>

                <template v-if="route.tab === 'overview'">
                  <div class="dash-kpis">
                    <div class="dash-kpi">
                      <span class="dash-kpi-label"><Icon name="download" />Downloads</span>
                      <span class="dash-kpi-value">{{ number(addon.downloads) }}</span>
                    </div>
                    <div class="dash-kpi">
                      <span class="dash-kpi-label"><Icon name="clock" />Last 30 days</span>
                      <span class="dash-kpi-value">{{ number(addon.downloads_30d ?? 0) }}</span>
                    </div>
                    <div class="dash-kpi">
                      <span class="dash-kpi-label"><Icon name="star" />Stars</span>
                      <span class="dash-kpi-value">{{ number(addon.stars) }}</span>
                    </div>
                    <div class="dash-kpi">
                      <span class="dash-kpi-label"><Icon name="layers" />Versions</span>
                      <span class="dash-kpi-value">{{ number(addon.versions.length) }}</span>
                    </div>
                  </div>

                  <div class="dash-grid">
                    <section class="pub-card dash-chart">
                      <div class="dash-card-head">
                        <div>
                          <h2 class="dash-card-title">Downloads by day</h2>
                          <p class="dash-card-sub">Last {{ addon.trend?.days?.length ?? 30 }} days</p>
                        </div>
                      </div>
                      <Trend v-if="addon.trend?.downloads?.length" :trend="addon.trend" :width="640" :height="150" />
                      <p v-else class="pub-quiet">No downloads yet.</p>
                    </section>

                    <div class="dash-stack">
                      <section class="pub-card">
                        <h2 class="dash-card-title">Discover</h2>
                        <div class="pub-listing" :class="{ off: addon.unlisted }">
                          <span class="pub-listing-dot" aria-hidden="true"></span>
                          <p v-if="addon.unlisted_by === 'swofty' && addon.delisted_reason === 'no_icon' && !me?.admin" class="pub-quiet">
                            Swofty took this addon out of Discover because it has no icon. Players who have it keep it.
                            Publish a version whose swofty.json "icon" names a PNG, JPG or WebP file in the zip, and the addon is
                            listed again when that version is approved.
                          </p>
                          <p v-else-if="addon.unlisted_by === 'swofty' && !me?.admin" class="pub-quiet">
                            Swofty took this addon out of Discover. Players who have it keep it. Ask Swofty to list it
                            again.
                          </p>
                          <p v-else class="pub-quiet">
                            {{
                              addon.unlisted
                                ? addon.uncounted
                                  ? "Hidden from Discover. Players who have it keep it, and its stars still count. Its downloads don't count."
                                  : "Hidden from Discover. Players who have it keep it, and its downloads and stars still count."
                                : addon.uncounted
                                  ? "Shown in Discover. Its downloads don't count."
                                  : "Shown in Discover."
                            }}
                          </p>
                        </div>
                        <button
                          v-if="!(addon.unlisted_by === 'swofty' && !me?.admin)"
                          type="button"
                          class="pub-btn pub-btn--small"
                          :disabled="listing[addon.id]"
                          :title="addon.unlisted ? 'Show this addon in Discover again' : 'Hide this addon from Discover'"
                          @click="setUnlisted(addon, !addon.unlisted)"
                        >
                          <Icon :name="addon.unlisted ? 'eye' : 'eye-off'" />
                          <span>{{ addon.unlisted ? "List again" : "Unlist" }}</span>
                        </button>
                      </section>

                      <section v-if="hasSubcategories(addon)" class="pub-card">
                        <h2 class="dash-card-title">Subcategories</h2>
                        <p class="dash-card-sub">Where players find it under Cars. One to three; Misc goes on its own.</p>
                        <Subcategories :model-value="subChoice(addon)" :disabled="subSaving[addon.id]" @update:model-value="pickSubcategories(addon, $event)" />
                        <p v-if="subErrors[addon.id]" class="pub-error" role="alert"><Icon name="alert" /><span>{{ subErrors[addon.id] }}</span></p>
                        <div class="pub-actions">
                          <button
                            type="button"
                            class="pub-btn pub-btn--small"
                            :disabled="subSaving[addon.id] || !subDirty(addon) || !subChoice(addon).length"
                            @click="saveSubcategories(addon)"
                          >
                            <span>{{ subSaving[addon.id] ? "Saving..." : "Save" }}</span>
                          </button>
                          <span v-if="subSaved[addon.id]" class="pub-quiet" role="status">Saved.</span>
                        </div>
                      </section>

                      <section v-if="addon.latest" class="pub-card">
                        <div class="dash-card-head">
                          <h2 class="dash-card-title">Live version</h2>
                          <a class="pub-text-btn" :href="addonHref(addon, 'versions')"><span>All versions</span><Icon name="arrow" /></a>
                        </div>
                        <dl class="dash-facts">
                          <div><dt>Version</dt><dd><code>{{ addon.latest.version }}</code></dd></div>
                          <div><dt>Published</dt><dd>{{ date(addon.latest.published_at) }}</dd></div>
                          <div><dt>{{ gameInfo.needsName }}</dt><dd>{{ launcher(addon.latest[gameInfo.needs]) }}</dd></div>
                          <div><dt>Size</dt><dd>{{ size(addon.latest.size) }}</dd></div>
                        </dl>
                        <p v-if="changelogLine(addon.latest)" class="dash-card-text dash-clamp">{{ changelogLine(addon.latest) }}</p>
                      </section>
                    </div>
                  </div>

                  <section v-if="reviewNotes(addon).length" class="pub-card dash-notes">
                    <h2 class="dash-card-title">From review</h2>
                    <ul class="dash-list">
                      <li v-for="v in reviewNotes(addon)" :key="v.version" class="pub-review-note">
                        <Icon :name="statusOf(v) === 'pending' ? 'clock' : 'alert'" />
                        <span v-if="statusOf(v) === 'pending'">
                          <span class="pub-review-head pub-review-head--warn">{{ v.version }} is waiting for review.</span>
                          Submitted {{ date(v.published_at) }}. Swofty reviews each version before players get it.
                        </span>
                        <span v-else>
                          <span class="pub-review-head">Why {{ v.version }} was rejected:</span>
                          {{ v.review_note || "No reason given." }}
                          <span v-if="v.reviewed_by || v.reviewed_at" class="pub-review-by">{{ reviewedLine(v) }}.</span>
                        </span>
                      </li>
                    </ul>
                  </section>
                </template>

                <Publishers
                  v-else-if="route.tab === 'publishers'"
                  :key="addon.id"
                  :addon="addon"
                  :me="me"
                  :call="call"
                  :changed="(a) => reread(a.id)"
                  :left="leftAddon"
                  :lost="lostAddon"
                />

                <section v-else-if="route.tab === 'versions'" class="pub-card dash-table-card">
                  <div class="table-wrap pub-versions">
                    <table>
                      <thead>
                        <tr>
                          <th>Version</th>
                          <th>Status</th>
                          <th>Published</th>
                          <th>{{ gameInfo.needsName }}</th>
                          <th>Size</th>
                          <th>Changelog</th>
                          <th><span class="pub-sr">Actions</span></th>
                        </tr>
                      </thead>
                      <tbody>
                        <template v-for="v in shownVersions(addon)" :key="v.version">
                          <tr :class="{ yanked: v.yanked }">
                            <td class="short">
                              <code>{{ v.version }}</code>
                              <span v-if="v.yanked" class="pub-tag pub-tag--warn">Yanked</span>
                              <span v-else-if="addon.latest?.version === v.version" class="pub-tag pub-tag--good">Live</span>
                            </td>
                            <td class="short" :title="reviewTitle(v)">
                              <span v-if="statusOf(v) === 'pending'" class="pub-status pub-status--warn">Pending review</span>
                              <span v-else-if="statusOf(v) === 'rejected'" class="pub-status pub-status--bad">Rejected</span>
                              <span v-else class="pub-status pub-status--good">Approved</span>
                            </td>
                            <td class="short">{{ date(v.published_at) }}</td>
                            <td class="short">{{ launcher(v[gameInfo.needs]) }}</td>
                            <td class="short">{{ size(v.size) }}</td>
                            <td class="pub-changelog-cell" :title="v.changelog || undefined">
                              <div class="pub-changelog" :class="{ 'pub-quiet': !changelogLine(v) }">{{ changelogLine(v) || "None" }}</div>
                            </td>
                            <td class="short">
                              <button
                                v-if="statusOf(v) === 'approved'"
                                type="button"
                                class="pub-btn pub-btn--small pub-btn--ghost"
                                :disabled="yanking[addon.id + '@' + v.version]"
                                :aria-label="(v.yanked ? 'Unyank ' : 'Yank ') + v.version"
                                :title="v.yanked ? 'Offer this version to players again' : 'Stop offering this version to players'"
                                @click="setYanked(addon, v, !v.yanked)"
                              >
                                {{ v.yanked ? "Unyank" : "Yank" }}
                              </button>
                            </td>
                          </tr>
                          <tr v-if="statusOf(v) === 'rejected'" class="pub-note-row">
                            <td colspan="7">
                              <div class="pub-review-note">
                                <Icon name="alert" />
                                <span>
                                  <span class="pub-review-head">Why {{ v.version }} was rejected:</span>
                                  {{ v.review_note || "No reason given." }}
                                  <span v-if="v.reviewed_by || v.reviewed_at" class="pub-review-by">{{ reviewedLine(v) }}.</span>
                                </span>
                              </div>
                            </td>
                          </tr>
                        </template>
                      </tbody>
                    </table>
                  </div>
                  <div v-if="addon.versions.length > versionsShown" class="dash-table-foot">
                    <span class="pub-quiet">Showing {{ shownVersions(addon).length }} of {{ addon.versions.length }}</span>
                    <button v-if="hiddenVersions(addon)" type="button" class="pub-text-btn" @click="allVersions[addon.id] = true">
                      <span>Show all {{ addon.versions.length }} versions</span>
                    </button>
                    <button v-else type="button" class="pub-text-btn" @click="allVersions[addon.id] = false">
                      <span>Show the latest {{ versionsShown }}</span>
                    </button>
                  </div>
                </section>

                <section v-else-if="route.tab === 'description'" class="pub-card">
                  <div class="dash-card-head">
                    <div>
                      <h2 class="dash-card-title">Description</h2>
                      <p class="dash-card-sub">
                        <a :href="markdown">Markdown</a>, with tables and columns. Discover shows it on the addon's
                        page; the preview shows it the way the launcher does.
                      </p>
                    </div>
                  </div>
                  <div class="pub-editor">
                    <div class="pub-editor-pane">
                      <label class="pub-pane-label" :for="'desc-' + addon.id">Write</label>
                      <textarea
                        :id="'desc-' + addon.id"
                        v-model="drafts[addon.id]"
                        class="pub-textarea"
                        rows="18"
                        placeholder="What the addon does, how to use it, what it needs."
                        @input="savedNote[addon.id] = false"
                      ></textarea>
                    </div>
                    <div class="pub-editor-pane">
                      <span class="pub-pane-label">Preview</span>
                      <Markdown :text="drafts[addon.id] ?? ''" empty="The description is empty." />
                    </div>
                  </div>
                  <div class="pub-actions">
                    <button
                      type="button"
                      class="pub-btn pub-btn--primary"
                      :disabled="saving[addon.id] || drafts[addon.id] === savedText[addon.id]"
                      @click="saveDescription(addon)"
                    >
                      {{ saving[addon.id] ? "Saving..." : "Save description" }}
                    </button>
                    <button
                      v-if="drafts[addon.id] !== savedText[addon.id]"
                      type="button"
                      class="pub-btn"
                      :disabled="saving[addon.id]"
                      @click="drafts[addon.id] = savedText[addon.id]"
                    >
                      Discard changes
                    </button>
                    <span v-if="savedNote[addon.id] && drafts[addon.id] === savedText[addon.id]" class="pub-ok">
                      <Icon name="check" />Saved
                    </span>
                  </div>
                </section>

                <section v-else-if="route.tab === 'gallery'" class="pub-card">
                  <div class="dash-card-head">
                    <div>
                      <h2 class="dash-card-title">Gallery</h2>
                      <p class="dash-card-sub">
                        Pictures, videos and video links on the addon's page in Discover, in this order. PNG, JPEG or
                        WebP pictures up to {{ size(limits.image_max) }}, MP4 or WebM videos up to {{ size(limits.video_max) }},
                        and YouTube, Vimeo or Streamable links.
                      </p>
                    </div>
                    <span class="dash-card-num dash-card-num--small">{{ liveMedia(addon).length }} / {{ limits.items_max }}</span>
                  </div>
                  <ul v-if="(addon.media ?? []).length" class="pub-media-list">
                    <li v-for="(m, i) in addon.media" :key="m.id" class="pub-media" :class="{ removed: m.status === 'removed' }">
                      <a class="pub-media-thumb" :href="m.status === 'removed' ? null : m.url" target="_blank" rel="noopener noreferrer" :title="m.status === 'removed' ? null : 'Open ' + m.url">
                        <img v-if="mediaPicture(m)" :src="mediaPicture(m)" alt="" loading="lazy" />
                        <span v-else class="pub-media-blank"><Icon :name="m.kind === 'image' ? 'image' : 'play'" /></span>
                        <span class="pub-media-kind"><Icon v-if="m.kind !== 'image'" name="play" />{{ mediaKind(m) }}</span>
                      </a>
                      <p v-if="m.status === 'removed'" class="pub-review-note">
                        <Icon name="alert" />
                        <span><span class="pub-review-head">Removed by {{ m.removed_by || "a reviewer" }}:</span> {{ m.removed_note }}</span>
                      </p>
                      <template v-else>
                        <label class="pub-sr" :for="'caption-' + m.id">Caption of item {{ i + 1 }}</label>
                        <input
                          :id="'caption-' + m.id"
                          v-model="captions[m.id]"
                          class="pub-input pub-media-caption"
                          type="text"
                          :maxlength="limits.caption_max"
                          placeholder="Caption"
                          :disabled="mediaBusy[addon.id]"
                          @keydown.enter.prevent="$event.target.blur()"
                          @blur="saveCaption(addon, m)"
                        />
                        <div class="pub-media-actions">
                          <button type="button" class="pub-btn pub-btn--icon" :disabled="i === 0 || mediaBusy[addon.id]" :aria-label="'Move item ' + (i + 1) + ' earlier'" title="Move earlier" @click="moveMedia(addon, m, -1)">
                            <Icon name="left" />
                          </button>
                          <button type="button" class="pub-btn pub-btn--icon" :disabled="i >= liveMedia(addon).length - 1 || mediaBusy[addon.id]" :aria-label="'Move item ' + (i + 1) + ' later'" title="Move later" @click="moveMedia(addon, m, 1)">
                            <Icon name="chevron" />
                          </button>
                          <button type="button" class="pub-btn pub-btn--icon" :disabled="mediaBusy[addon.id]" :aria-label="'Delete item ' + (i + 1)" title="Delete" @click="deleteMedia(addon, m)">
                            <Icon name="trash" />
                          </button>
                        </div>
                      </template>
                    </li>
                  </ul>
                  <div v-if="liveMedia(addon).length < limits.items_max" class="dash-gallery-add">
                    <label
                      class="pub-drop pub-drop--small"
                      :class="{ dragging: mediaDragging === addon.id, busy: mediaBusy[addon.id] }"
                      @dragenter="onMediaDragOver(addon, $event)"
                      @dragover="onMediaDragOver(addon, $event)"
                      @dragleave="onMediaDragLeave"
                      @drop="onMediaDrop(addon, $event)"
                    >
                      <input
                        class="pub-sr"
                        type="file"
                        multiple
                        accept=".png,.jpg,.jpeg,.webp,.mp4,.webm,image/png,image/jpeg,image/webp,video/mp4,video/webm"
                        :disabled="mediaBusy[addon.id]"
                        @change="onMediaPick(addon, $event)"
                      />
                      <span class="pub-drop-icon"><Icon name="image" /></span>
                      <span class="pub-drop-title">{{ mediaBusy[addon.id] ? mediaStatus[addon.id] : "Drop pictures or videos here" }}</span>
                      <span v-if="!mediaBusy[addon.id]" class="pub-drop-sub">or <span class="pub-drop-link">choose files</span></span>
                    </label>
                    <form class="pub-media-link" @submit.prevent="addMediaLink(addon)">
                      <label class="pub-sr" :for="'media-link-' + addon.id">Video link</label>
                      <input
                        :id="'media-link-' + addon.id"
                        v-model="mediaLinks[addon.id]"
                        class="pub-input"
                        type="url"
                        inputmode="url"
                        spellcheck="false"
                        placeholder="A YouTube, Vimeo or Streamable link"
                        :disabled="mediaBusy[addon.id]"
                      />
                      <button type="submit" class="pub-btn" :disabled="!(mediaLinks[addon.id] ?? '').trim() || mediaBusy[addon.id]">
                        <Icon name="plus" /><span>Add link</span>
                      </button>
                    </form>
                  </div>
                  <p v-else class="pub-quiet">The gallery is full. Delete an item to add another.</p>
                  <p v-if="mediaErrors[addon.id]" class="pub-error" role="alert">
                    <Icon name="alert" /><span>{{ mediaErrors[addon.id] }}</span>
                  </p>
                </section>
              </template>
            </template>

            <template v-else-if="route.view === 'modpacks'">
              <ModPacks v-if="hasModPacks" :mine="modPacks" :me="me" :call="call" :reload="reloadModPacks" />
              <p v-else-if="game === PACK_GAME && modPacks?.error" class="pub-field-error" role="alert">
                <Icon name="alert" /><span>{{ modPacks.error }}</span>
                <button type="button" class="pub-text-btn" @click="reloadModPacks">Try again</button>
              </p>
              <p v-else-if="modPacks" class="pub-quiet">Mod packs are made by Headline Creators, for F1 25.</p>
            </template>

            <template v-else-if="route.view === 'publish'">
              <header class="dash-head">
                <div>
                  <p class="dash-kicker">{{ gameInfo.name }}</p>
                  <h1 class="dash-title">Publish</h1>
                  <p class="dash-lede">A new addon, or a new version of one of yours.</p>
                </div>
              </header>

              <div class="dash-split">
                <div class="dash-split-main">
                  <div v-if="published && statusOf(published.version) === 'pending'" class="custom-block info pub-block" role="status">
                    <p class="pub-line">
                      <Icon name="clock" />
                      <span>
                        Submitted <span class="pub-strong">{{ published.addon.name }} {{ published.version.version }}</span> for
                        review.<template v-if="!emailAccount"> You'll get a message on Discord when it's reviewed, and it</template
                        ><template v-else> It</template> shows in Discover once it's approved.
                        <a :href="addonHref(published.addon, 'versions')">See its versions</a>.
                      </span>
                    </p>
                  </div>
                  <div v-else-if="published" class="custom-block tip pub-block" role="status">
                    <p class="pub-line">
                      <Icon name="check" />
                      <span>
                        Published <span class="pub-strong">{{ published.addon.name }} {{ published.version.version }}</span>.
                        It's in Discover now, and players who have the addon get it offered in the launcher.
                        <a :href="addonHref(published.addon)">Open the addon</a>.
                      </span>
                    </p>
                  </div>

                  <label
                    v-if="phase === 'idle' || phase === 'checking'"
                    class="pub-drop"
                    :class="{ dragging, busy: phase === 'checking' }"
                    @dragenter="onDragOver"
                    @dragover="onDragOver"
                    @dragleave="onDragLeave"
                    @drop="onDrop"
                  >
                    <input
                      ref="input"
                      class="pub-sr"
                      type="file"
                      accept=".zip,.swoftyaddon,application/zip"
                      :disabled="phase === 'checking'"
                      @change="onPick"
                    />
                    <span class="pub-drop-icon"><Icon name="upload" /></span>
                    <span v-if="phase === 'checking'" class="pub-drop-title">Reading {{ file?.name }}...</span>
                    <template v-else>
                      <span class="pub-drop-title">Drop your {{ gameInfo.name }} addon .zip here</span>
                      <span class="pub-drop-sub">or <span class="pub-drop-link">choose a file</span> (up to {{ size(maxUpload) }})</span>
                    </template>
                  </label>

                  <p v-if="publishError" class="pub-error" role="alert">
                    <Icon name="alert" />
                    <span><template v-if="file">{{ file.name }}: </template>{{ publishError }}</span>
                  </p>

                  <div
                    v-if="wrongGame && (phase === 'preview' || phase === 'idle')"
                    class="custom-block warning pub-block pub-wrong-game"
                    role="alert"
                  >
                    <p class="pub-line">
                      <Icon name="alert" />
                      <span>
                        <strong>{{ fileInfo.name }} is an {{ gameName(previewGame) }} addon, and this is {{ gameInfo.name }}.</strong>
                        <template v-if="previewGame === 'f1_25'">
                          Its <code>swofty.json</code> doesn't set <code>compat.game</code> to <code>"{{ game }}"</code>, so the
                          registry publishes it for F1 25.
                        </template>
                        <template v-else>
                          Its <code>swofty.json</code> sets <code>compat.game</code> to <code>"{{ previewGame }}"</code>.
                        </template>
                        Publish it from {{ gameName(previewGame) }}.
                      </span>
                    </p>
                    <div class="pub-actions">
                      <button type="button" class="pub-btn pub-btn--primary" @click="game = previewGame">
                        <span>Switch to {{ gameName(previewGame) }}</span>
                      </button>
                      <button type="button" class="pub-btn" @click="resetPublish">Choose another file</button>
                    </div>
                  </div>

                  <div
                    v-if="manifest && preview && (phase === 'publishing' || (phase === 'preview' && !wrongGame))"
                    class="pub-card pub-preview"
                  >
                    <header class="pub-preview-head">
                      <img v-if="existing && iconUrl(existing)" class="pub-addon-icon" :src="iconUrl(existing)" alt="" width="56" height="56" />
                      <span v-else class="pub-addon-icon pub-addon-icon--blank" aria-hidden="true"><Icon name="box" /></span>
                      <div class="pub-addon-title">
                        <h2 class="pub-addon-name-text">{{ manifest.name }}</h2>
                        <p class="pub-addon-meta"><code>{{ manifest.id }}</code></p>
                      </div>
                      <span v-if="manifest.level_content" class="pub-tag pub-tag--level">Level content</span>
                      <span v-if="preview.new_addon" class="pub-tag pub-tag--good">New addon</span>
                      <span v-else class="pub-tag">Update from {{ preview.latest }}</span>
                    </header>

                    <p v-if="manifest.description" class="pub-addon-summary">{{ manifest.description }}</p>

                    <dl class="pub-facts">
                      <div>
                        <dt>Version</dt>
                        <dd>
                          <code>{{ manifest.version }}</code>
                          <span v-if="!preview.new_addon && preview.latest" class="pub-quiet"> (was {{ preview.latest }})</span>
                        </dd>
                      </div>
                      <div>
                        <dt>Author</dt>
                        <dd>{{ manifest.author }}</dd>
                      </div>
                      <div>
                        <dt>{{ gameInfo.needsName }}</dt>
                        <dd>{{ launcher(manifest.compat?.[gameInfo.needs]) }}</dd>
                      </div>
                      <div v-if="gameInfo.kinds && manifest.kind?.length">
                        <dt>Kind</dt>
                        <dd>{{ manifest.kind.join(", ") }}</dd>
                      </div>
                      <div v-if="manifest.category">
                        <dt>Category</dt>
                        <dd>{{ manifest.category }}</dd>
                      </div>
                      <div v-if="preview.namespace" class="pub-facts-wide">
                        <dt>Namespace</dt>
                        <dd>
                          <code>{{ preview.namespace.name }}</code>
                          <span v-if="preview.namespace.claim" class="pub-quiet">
                            (publishing claims it for your account; only you can publish new ids in it)</span
                          >
                        </dd>
                      </div>
                      <div class="pub-facts-wide">
                        <dt>File</dt>
                        <dd>{{ file?.name }}, {{ size(preview.size) }}</dd>
                      </div>
                    </dl>

                    <p v-if="manifest.level_content" class="pub-hint pub-level-note">
                      Map makers can use its content in custom levels, and a level that does lists this addon and version. See
                      <a :href="gameInfo.content">Level content</a>.
                    </p>

                    <div v-if="preview.native" class="custom-block danger pub-block pub-native">
                      <p class="pub-line">
                        <Icon name="alert" />
                        <span v-if="game === 'overcooked_2'">
                          <strong>This addon runs code inside players' games.</strong> Its <code>.dll</code> is a .NET assembly
                          that Swofty Core loads into Overcooked 2 on every PC that installs it, with the same access as the game.
                          Only publish code you built and trust.
                        </span>
                        <span v-else>
                          <strong>This addon runs code inside players' games.</strong> The zip has native code (a
                          <code>.dll</code> or <code>.so</code>) that loads into {{ gameInfo.name }} on every PC that installs it,
                          with the same access as the game. Only publish code you built and trust.
                        </span>
                      </p>
                    </div>

                    <Subcategories v-if="subAsk" titled :model-value="subPicked" :disabled="phase === 'publishing'" @update:model-value="pickUpload">
                      <p class="pub-hint">Where players find it under Cars. Pick one to three. Misc goes on its own.</p>
                      <p v-if="subError" class="pub-error" role="alert"><Icon name="alert" /><span>{{ subError }}</span></p>
                    </Subcategories>

                    <label class="pub-label" for="pub-changelog">Changelog</label>
                    <p class="pub-hint">
                      <a :href="markdown">Markdown</a>. Players see it when the launcher offers them this version.
                    </p>
                    <textarea
                      id="pub-changelog"
                      v-model="changelog"
                      class="pub-textarea"
                      rows="5"
                      :placeholder="preview.new_addon ? 'First release.' : 'What changed since ' + preview.latest + '.'"
                      :disabled="phase === 'publishing'"
                    ></textarea>

                    <label v-if="me?.rights" class="pub-rights">
                      <input v-model="rights" type="checkbox" :disabled="phase === 'publishing'" />
                      <span>{{ rightsText }}</span>
                    </label>

                    <div class="pub-actions">
                      <button
                        type="button"
                        class="pub-btn pub-btn--primary"
                        :disabled="phase === 'publishing' || !rights || (subAsk && !subPicked.length)"
                        @click="publish"
                      >
                        <Icon name="upload" />
                        <span>{{ phase === "publishing" ? (uploaded < 1 ? "Uploading " + Math.floor(uploaded * 100) + "%..." : "Publishing...") : "Publish " + manifest.version }}</span>
                      </button>
                      <button type="button" class="pub-btn" :disabled="phase === 'publishing'" @click="resetPublish">
                        Choose another file
                      </button>
                    </div>
                  </div>
                </div>

                <aside class="dash-split-side">
                  <section class="pub-card dash-mini">
                    <h2 class="dash-card-title">How it works</h2>
                    <ol class="dash-steps">
                      <li>
                        <span class="dash-step-n">1</span>
                        <span>
                          <strong>Zip your addon</strong> with <code>swofty.json</code> at its root. See
                          <a :href="gameInfo.docs">{{ gameInfo.docsName }}</a>.
                        </span>
                      </li>
                      <li>
                        <span class="dash-step-n">2</span>
                        <span><strong>Drop it here</strong> and check what the registry read: the id, version, what it needs and whether it runs code.</span>
                      </li>
                      <li>
                        <span class="dash-step-n">3</span>
                        <span><strong>Swofty reviews it.</strong> Once it's approved, it's in Discover and players who have it get the update offered.</span>
                      </li>
                    </ol>
                  </section>
                  <section v-if="me?.namespaces" class="pub-card dash-mini">
                    <h2 class="dash-card-title">Namespaces</h2>
                    <p class="dash-card-text">
                      New addon ids are <code>namespace.name</code>.
                      <template v-if="namespaceList.length">
                        Yours: <template v-for="(n, i) in namespaceList" :key="n"><template v-if="i">, </template><code>{{ n }}</code></template>.
                      </template>
                      <template v-if="me.namespaces.claims_left">
                        You can claim {{ plural(me.namespaces.claims_left, "more namespace", "more namespaces") }} for a team or
                        brand name.
                      </template>
                    </p>
                  </section>
                </aside>
              </div>
            </template>

            <template v-else-if="route.view === 'profile'">
              <header class="dash-head">
                <div>
                  <p class="dash-kicker">All games</p>
                  <h1 class="dash-title">Creator profile</h1>
                  <p class="dash-lede">
                    Players see it in Discover in the launcher: on your author page, and in the "More from" list on each of
                    your addons.
                  </p>
                </div>
              </header>

              <div class="dash-split dash-split--profile">
                <section ref="profileEl" class="pub-card dash-profile-form" aria-label="Edit your creator profile" @input="profileSavedNote = false">
                  <div class="pub-field-head">
                    <label class="pub-label" for="profile-name">Display name</label>
                    <button v-if="pdraft.name" type="button" class="pub-text-btn" @click="useDiscordName">
                      <Icon name="undo" /><span>Use my {{ baseName }}</span>
                    </button>
                  </div>
                  <p id="profile-name-hint" class="pub-hint">
                    2 to 32 characters. Leave it empty to use your {{ baseName }},
                    <span class="pub-strong">{{ discordName }}</span>.
                  </p>
                  <input
                    id="profile-name"
                    v-model="pdraft.name"
                    class="pub-input"
                    :class="{ invalid: fieldError('name') }"
                    type="text"
                    autocomplete="nickname"
                    spellcheck="false"
                    :placeholder="discordName"
                    :aria-invalid="fieldError('name') ? 'true' : undefined"
                    :aria-describedby="fieldError('name') ? 'profile-name-hint profile-name-error' : 'profile-name-hint'"
                    @blur="touch('name')"
                  />
                  <p v-if="fieldError('name')" id="profile-name-error" class="pub-field-error">
                    <Icon name="alert" /><span>{{ fieldError("name") }}</span>
                  </p>

                  <label class="pub-label" for="profile-bio">Bio</label>
                  <p id="profile-bio-hint" class="pub-hint">Plain text. Line breaks show the way you type them.</p>
                  <textarea
                    id="profile-bio"
                    v-model="pdraft.bio"
                    class="pub-textarea pub-textarea--plain"
                    :class="{ invalid: profileErrors.bio }"
                    rows="5"
                    placeholder="What you make, and what you're working on next."
                    :aria-invalid="profileErrors.bio ? 'true' : undefined"
                    aria-describedby="profile-bio-hint profile-bio-count"
                  ></textarea>
                  <div class="pub-field-foot">
                    <p v-if="profileErrors.bio" class="pub-field-error">
                      <Icon name="alert" /><span>{{ profileErrors.bio }}</span>
                    </p>
                    <span
                      id="profile-bio-count"
                      class="pub-counter"
                      :class="{ near: bioLength > bioMax - 50, over: bioLength > bioMax }"
                    >
                      {{ number(bioLength) }} / {{ bioMax }}
                    </span>
                  </div>

                  <div class="pub-field-head">
                    <span id="profile-links" class="pub-label">Links</span>
                    <span class="pub-quiet pub-field-count">{{ pdraft.links.length }} of {{ linksMax }}</span>
                  </div>
                  <p class="pub-hint">
                    Your YouTube channel, Discord server, Patreon and so on. Each needs a short label and an https:// address.
                  </p>
                  <ul v-if="pdraft.links.length" class="pub-link-rows" aria-labelledby="profile-links">
                    <li v-for="(l, i) in pdraft.links" :key="l.key" class="pub-link-row">
                      <div class="pub-link-label">
                        <label class="pub-sr" :for="'link-label-' + l.key">Link {{ i + 1 }} label</label>
                        <input
                          :id="'link-label-' + l.key"
                          v-model="l.label"
                          class="pub-input"
                          :class="{ invalid: linkError(l, 'label') }"
                          type="text"
                          placeholder="Label, like YouTube"
                          :aria-invalid="linkError(l, 'label') ? 'true' : undefined"
                          @blur="touch('label-' + l.key)"
                        />
                      </div>
                      <div class="pub-link-url">
                        <label class="pub-sr" :for="'link-url-' + l.key">Link {{ i + 1 }} address</label>
                        <input
                          :id="'link-url-' + l.key"
                          v-model="l.url"
                          class="pub-input"
                          :class="{ invalid: linkError(l, 'url') }"
                          type="url"
                          inputmode="url"
                          autocomplete="url"
                          spellcheck="false"
                          placeholder="https://youtube.com/@you"
                          :aria-invalid="linkError(l, 'url') ? 'true' : undefined"
                          @blur="fixUrl(l)"
                        />
                      </div>
                      <button
                        :id="'link-remove-' + l.key"
                        type="button"
                        class="pub-btn pub-btn--icon"
                        :aria-label="'Remove link ' + (i + 1) + (l.label.trim() ? ', ' + l.label.trim() : '')"
                        title="Remove this link"
                        @click="removeLink(i)"
                      >
                        <Icon name="x" />
                      </button>
                      <p v-if="linkError(l, 'label') || linkError(l, 'url')" class="pub-field-error pub-link-error">
                        <Icon name="alert" />
                        <span>{{ [linkError(l, "label"), linkError(l, "url")].filter(Boolean).join(" ") }}</span>
                      </p>
                    </li>
                  </ul>
                  <button
                    id="link-add"
                    type="button"
                    class="pub-btn pub-btn--small pub-link-add"
                    :disabled="pdraft.links.length >= linksMax"
                    @click="addLink"
                  >
                    <Icon name="plus" />
                    <span>{{ pdraft.links.length >= linksMax ? linksMax + " links is the most" : "Add link" }}</span>
                  </button>

                  <p v-if="profileError" class="pub-error" role="alert"><Icon name="alert" /><span>{{ profileError }}</span></p>

                  <div class="pub-actions dash-form-actions">
                    <button
                      type="button"
                      class="pub-btn pub-btn--primary"
                      :disabled="profileSaving || !profileDirty"
                      @click="saveProfile"
                    >
                      {{ profileSaving ? "Saving..." : "Save profile" }}
                    </button>
                    <button v-if="profileDirty" type="button" class="pub-btn" :disabled="profileSaving" @click="discardProfile">
                      Discard changes
                    </button>
                    <span v-if="profileSavedNote && !profileDirty" class="pub-ok" role="status">
                      <Icon name="check" />Saved. Discover shows it the next time it refreshes.
                    </span>
                  </div>
                </section>

                <aside class="dash-split-side">
                  <p class="dash-side-label">What players see</p>
                  <div class="pub-card pub-author-card">
                    <div class="pub-author-top">
                      <img v-if="author.avatar" class="pub-author-avatar" :src="author.avatar" alt="" width="72" height="72" @error="avatarBroken = true" />
                      <span v-else class="pub-author-avatar" :style="author.tint" aria-hidden="true">{{ author.initial }}</span>
                      <div>
                        <p class="pub-author-name">{{ author.name }}</p>
                        <p class="pub-author-joined">Joined {{ author.joined }}</p>
                      </div>
                    </div>
                    <p v-if="author.bio" class="pub-author-bio">{{ author.bio }}</p>
                    <p v-else class="pub-author-bio pub-author-empty">No bio yet. Add a line or two so players know who makes these addons.</p>
                    <ul v-if="author.links.length" class="pub-author-links">
                      <li v-for="l in author.links" :key="l.key">
                        <a v-if="l.url" class="pub-chip" :href="l.url" target="_blank" rel="noopener noreferrer">
                          <Icon name="link" /><span>{{ l.label }}</span>
                        </a>
                        <span v-else class="pub-chip pub-chip--off" title="This link needs an https:// address">
                          <Icon name="link" /><span>{{ l.label || "Untitled link" }}</span>
                        </span>
                      </li>
                    </ul>
                    <dl v-if="profileTotals" class="pub-author-totals" :title="'Totals for your listed ' + gameInfo.name + ' addons'">
                      <div>
                        <dt>Addons</dt>
                        <dd>{{ number(profileTotals.addons) }}</dd>
                      </div>
                      <div>
                        <dt>Downloads</dt>
                        <dd>{{ number(profileTotals.downloads) }}</dd>
                      </div>
                      <div>
                        <dt>Stars</dt>
                        <dd>{{ number(profileTotals.stars) }}</dd>
                      </div>
                    </dl>
                  </div>
                </aside>
              </div>
            </template>
          </div>
        </div>

        <div v-if="profileAway" class="pub-unsaved" role="status">
          <Icon name="alert" />
          <span>Your creator profile has unsaved changes.</span>
          <span class="pub-unsaved-actions">
            <a class="pub-btn pub-btn--small" href="#profile">Back to profile</a>
            <button
              type="button"
              class="pub-btn pub-btn--small pub-btn--primary"
              :disabled="profileSaving"
              @click="saveProfile"
            >
              {{ profileSaving ? "Saving..." : "Save" }}
            </button>
          </span>
        </div>
      </template>
    </main>
    <SiteFooter />
  </div>
</template>

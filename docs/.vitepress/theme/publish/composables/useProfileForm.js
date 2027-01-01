import { computed, nextTick, reactive, ref } from "vue";
import { BIO_MAX, LABEL_MAX, LINKS_MAX, NAME_MAX, NAME_MIN, URL_MAX, chars, plural } from "../parts.js";
import { json, message } from "./registry.js";

function formOf(profile, group) {
  return {
    name: group || profile?.custom_name ? (profile?.name ?? "") : "",
    bio: profile?.bio ?? "",
    links: (profile?.links ?? []).map((l) => ({ label: l.label, url: l.url })),
  };
}

export function useProfileForm({ call, me, route, baseName, acting }) {
  const draft = reactive({ name: "", bio: "", links: [] });
  const saved = ref({ name: "", bio: "", links: [] });
  const touched = reactive({});
  const tried = ref(false);
  const saving = ref(false);
  const error = ref("");
  const savedNote = ref(false);
  const element = ref(null);
  let linkKey = 0;

  function fill(profile) {
    const form = formOf(profile, acting.isGroup.value);
    saved.value = form;
    draft.name = form.name;
    draft.bio = form.bio;
    draft.links = form.links.map((l) => ({ ...l, key: ++linkKey }));
    for (const key of Object.keys(touched)) delete touched[key];
    tried.value = false;
    error.value = "";
    savedNote.value = false;
  }

  const dirty = computed(() => {
    const now = {
      name: draft.name,
      bio: draft.bio,
      links: draft.links.map((l) => ({ label: l.label, url: l.url })),
    };
    return JSON.stringify(now) !== JSON.stringify(saved.value);
  });
  const away = computed(() => dirty.value && route.view !== "profile");
  const filledLinks = computed(() => draft.links.filter((l) => l.label.trim() || l.url.trim()));
  const bioLength = computed(() => chars(draft.bio));

  const errors = computed(() => {
    const out = { links: {} };
    const name = chars(draft.name.trim());
    const fallback = acting.isGroup.value ? "." : `, or leave it empty to use your ${baseName.value}.`;
    if (acting.isGroup.value && !name) out.name = "Give the publisher a name.";
    if (name && name < NAME_MIN) out.name = `Use at least 2 characters${fallback}`;
    if (name > NAME_MAX) out.name = `Use at most ${NAME_MAX} characters. This is ${name}.`;
    if (bioLength.value > BIO_MAX)
      out.bio = `Shorten the bio by ${plural(bioLength.value - BIO_MAX, "character")}. It can be up to ${BIO_MAX}.`;
    for (const l of filledLinks.value) {
      const label = chars(l.label.trim());
      const url = l.url.trim();
      const found = {};
      if (!label) found.label = "Add a label, like YouTube.";
      else if (label > LABEL_MAX) found.label = `Keep the label to ${LABEL_MAX} characters. This one is ${label}.`;
      if (!url) found.url = "Add the address the link goes to.";
      else if (!url.startsWith("https://")) found.url = "Use an https:// address.";
      else if (url.length === "https://".length) found.url = "Add the rest of the address after https://.";
      else if (chars(url) > URL_MAX) found.url = `The address is longer than ${URL_MAX} characters.`;
      if (found.label || found.url) out.links[l.key] = found;
    }
    return out;
  });

  const shown = (key) => tried.value || Boolean(touched[key]);
  const touch = (key) => {
    touched[key] = true;
  };
  const fieldError = (key) => (shown(key) ? errors.value[key] : undefined);
  const linkError = (link, part) => (shown(`${part}-${link.key}`) ? errors.value.links[link.key]?.[part] : undefined);

  function fixUrl(link) {
    const url = link.url.trim();
    if (url && !/^[a-z][a-z0-9+.-]*:/i.test(url) && /^[^\s/]+\.[^\s/]+/.test(url)) link.url = `https://${url}`;
    touch(`url-${link.key}`);
  }

  async function addLink() {
    if (draft.links.length >= LINKS_MAX) return;
    const key = ++linkKey;
    draft.links.push({ key, label: "", url: "" });
    savedNote.value = false;
    await nextTick();
    document.getElementById(`link-label-${key}`)?.focus();
  }

  async function removeLink(i) {
    draft.links.splice(i, 1);
    savedNote.value = false;
    await nextTick();
    const next = draft.links[i] ?? draft.links[i - 1];
    document.getElementById(next ? `link-remove-${next.key}` : "link-add")?.focus();
  }

  async function clearName() {
    draft.name = "";
    savedNote.value = false;
    await nextTick();
    document.getElementById("profile-name")?.focus();
  }

  function discard() {
    fill(me.value?.profile);
    savedNote.value = false;
  }

  async function goToForm() {
    if (route.view !== "profile") window.location.hash = "profile";
    await nextTick();
    const target = element.value?.querySelector("[aria-invalid='true']") ?? document.getElementById("profile-name");
    target?.focus({ preventScroll: true });
  }

  async function save() {
    tried.value = true;
    error.value = "";
    savedNote.value = false;
    const e = errors.value;
    if (e.name || e.bio || Object.keys(e.links).length) {
      await goToForm();
      return;
    }
    saving.value = true;
    try {
      const out = await call(
        acting.path("/v1/me/profile"),
        json(
          {
            name: draft.name.trim() || null,
            bio: draft.bio,
            links: filledLinks.value.map((l) => ({ label: l.label.trim(), url: l.url.trim() })),
          },
          "PATCH",
        ),
      );
      if (me.value) me.value.profile = out;
      if (acting.isGroup.value) acting.update({ name: out.name });
      fill(out);
      savedNote.value = true;
    } catch (err) {
      const text = message(err);
      error.value = `${text.charAt(0).toUpperCase()}${text.slice(1)}${/[.!?]$/.test(text) ? "" : "."}`;
      if (away.value) await goToForm();
    } finally {
      saving.value = false;
    }
  }

  return {
    draft, saved, saving, error, savedNote, element, dirty, away, filledLinks, bioLength, errors,
    fill, discard, touch, fieldError, linkError, fixUrl, addLink, removeLink, clearName, save,
  };
}

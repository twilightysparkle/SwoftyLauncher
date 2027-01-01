import { computed, reactive, ref } from "vue";
import { HOST_NAMES, MEDIA_LIMITS, mediaType, posterOf } from "../parts.js";
import { size } from "../format.js";
import { json, message } from "./registry.js";
import { any, forget } from "./state.js";

export const liveMedia = (addon) => (addon.media ?? []).filter((m) => m.status !== "removed");

export function mediaKind(m) {
  if (m.kind === "image") return "Picture";
  if (m.kind === "video") return "Video";
  return HOST_NAMES[m.host] ?? "Link";
}

export function mediaPicture(m) {
  if (m.status === "removed") return null;
  return m.kind === "image" ? m.url : m.thumb;
}

function mediaPath(addon, mid = "") {
  return `/v1/addons/${encodeURIComponent(addon.id)}/media${mid ? `/${mid}` : ""}`;
}

export function useGallery({ call, send, me, store }) {
  const captions = reactive({});
  const savedCaptions = reactive({});
  const busy = reactive({});
  const status = reactive({});
  const errors = reactive({});
  const links = reactive({});
  const dragging = ref(null);
  const limits = computed(() => ({ ...MEDIA_LIMITS, ...(me.value?.media_limits ?? {}) }));

  store.onTrack((addon) => {
    for (const m of addon.media ?? []) {
      if (captions[m.id] === undefined || captions[m.id] === savedCaptions[m.id]) captions[m.id] = m.caption ?? "";
      savedCaptions[m.id] = m.caption ?? "";
    }
  });

  const setMedia = (addon, media) => store.upsert({ ...addon, media });

  async function run(addon, task) {
    busy[addon.id] = true;
    errors[addon.id] = "";
    try {
      await task();
    } catch (e) {
      errors[addon.id] = message(e);
    } finally {
      busy[addon.id] = false;
    }
  }

  async function upload(addon, files) {
    const list = [...files];
    if (!list.length || busy[addon.id]) return;
    const failed = [];
    busy[addon.id] = true;
    errors[addon.id] = "";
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
      if (liveMedia(store.current(addon)).length >= limits.value.items_max) {
        failed.push(`${file.name}: the gallery is full.`);
        continue;
      }
      const form = new FormData();
      if (video) {
        status[addon.id] = `${prefix}Making a poster for ${file.name}...`;
        const poster = await posterOf(file);
        if (poster) form.append("poster", poster, "poster.jpg");
      }
      form.append("file", file, file.name);
      status[addon.id] = `${prefix}Uploading ${file.name}...`;
      try {
        const out = await send(mediaPath(addon), form, (done) => {
          status[addon.id] =
            done < 1
              ? `${prefix}Uploading ${file.name} ${Math.floor(done * 100)}%...`
              : `${prefix}Checking ${file.name}...`;
        });
        setMedia(store.current(addon), out.media);
      } catch (e) {
        failed.push(`${file.name}: ${message(e)}`);
      }
    }
    busy[addon.id] = false;
    errors[addon.id] = failed.join(" ");
  }

  function pick(addon, event) {
    upload(addon, event.target.files ?? []);
    event.target.value = "";
  }

  function dragOver(addon, event) {
    if (!event.dataTransfer?.types.includes("Files")) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "copy";
    dragging.value = addon.id;
  }

  function dragLeave(event) {
    const next = event.relatedTarget;
    if (!next || !event.currentTarget.contains(next)) dragging.value = null;
  }

  function drop(addon, event) {
    event.preventDefault();
    dragging.value = null;
    upload(addon, event.dataTransfer?.files ?? []);
  }

  async function addLink(addon) {
    const url = (links[addon.id] ?? "").trim();
    if (!url) return;
    await run(addon, async () => {
      const out = await call(mediaPath(addon), json({ kind: "link", url }));
      links[addon.id] = "";
      setMedia(store.current(addon), out.media);
    });
  }

  async function saveCaption(addon, m) {
    const text = (captions[m.id] ?? "").trim();
    if (text === (m.caption ?? "")) return;
    await run(addon, async () => {
      const out = await call(mediaPath(addon, m.id), json({ caption: text }, "PATCH"));
      savedCaptions[m.id] = text;
      captions[m.id] = text;
      setMedia(store.current(addon), out.media);
    });
  }

  async function move(addon, m, step) {
    const order = liveMedia(addon).map((x) => x.id);
    const from = order.indexOf(m.id);
    const to = from + step;
    if (from < 0 || to < 0 || to >= order.length) return;
    [order[from], order[to]] = [order[to], order[from]];
    await run(addon, async () => {
      const out = await call(mediaPath(addon), json({ order }, "PUT"));
      setMedia(store.current(addon), out.media);
    });
  }

  async function remove(addon, m) {
    const noun = { image: "picture", video: "video" }[m.kind] ?? "video link";
    if (!window.confirm(`Delete this ${noun} from the gallery?`)) return;
    await run(addon, async () => {
      const out = await call(mediaPath(addon, m.id), { method: "DELETE" });
      setMedia(store.current(addon), out.media);
    });
  }

  const unsaved = () =>
    Object.keys(captions).some((id) => captions[id] !== savedCaptions[id]) || Object.values(links).some((url) => url?.trim());
  const uploading = () => any(busy);
  const clear = () => forget(captions, savedCaptions, busy, status, errors, links);

  return {
    captions, savedCaptions, busy, status, errors, links, dragging, limits,
    pick, dragOver, dragLeave, drop, addLink, saveCaption, move, remove, unsaved, uploading, clear,
  };
}

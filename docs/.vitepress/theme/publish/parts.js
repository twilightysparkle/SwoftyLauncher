import { computed, h, ref } from "vue";
import { parse } from "./markdown.js";

export const PATHS = {
  upload: '<path d="M12 15.5v-11"/><path d="m7 9 5-5 5 5"/><path d="M4.5 19.5h15"/>',
  download: '<path d="M12 3.5v11"/><path d="m7 10 5 5 5-5"/><path d="M4.5 19.5h15"/>',
  "log-out":
    '<path d="M9.5 20.5h-4A1.5 1.5 0 0 1 4 19V5a1.5 1.5 0 0 1 1.5-1.5h4"/><path d="m15.5 16.5 4.5-4.5-4.5-4.5"/><path d="M20 12H9"/>',
  discord:
    '<path fill="currentColor" stroke="none" d="M20.317 4.37a19.791 19.791 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.864-.608 1.25a18.27 18.27 0 0 0-5.487 0 12.64 12.64 0 0 0-.617-1.25.077.077 0 0 0-.079-.037A19.736 19.736 0 0 0 3.677 4.37a.07.07 0 0 0-.032.027C.533 9.046-.32 13.58.099 18.057a.082.082 0 0 0 .031.057 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028c.462-.63.874-1.295 1.226-1.994a.076.076 0 0 0-.041-.106 13.107 13.107 0 0 1-1.872-.892.077.077 0 0 1-.008-.128c.126-.094.252-.192.372-.291a.074.074 0 0 1 .077-.01c3.928 1.793 8.18 1.793 12.062 0a.074.074 0 0 1 .078.01c.12.098.246.198.373.292a.077.077 0 0 1-.006.127 12.299 12.299 0 0 1-1.873.892.077.077 0 0 0-.041.107c.36.698.772 1.362 1.225 1.993a.076.076 0 0 0 .084.028 19.839 19.839 0 0 0 6.002-3.03.077.077 0 0 0 .032-.054c.5-5.177-.838-9.674-3.549-13.66a.061.061 0 0 0-.031-.03zM8.02 15.33c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.956-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.956 2.418-2.157 2.418zm7.975 0c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.955-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.946 2.418-2.157 2.418z"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  mail: '<rect x="3.5" y="5.5" width="17" height="13" rx="1.5"/><path d="m4 7 8 6 8-6"/>',
  box: '<path d="M12 3 20 7.5v9L12 21l-8-4.5v-9Z"/><path d="m4 7.5 8 4.5 8-4.5"/><path d="M12 12v9"/>',
  alert: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5v5.5"/><path d="M12 16.5h.01"/>',
  chevron: '<path d="m9 6 6 6-6 6"/>',
  clock: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>',
  star: '<path d="m12 3.5 2.6 5.3 5.9.9-4.25 4.1 1 5.85L12 16.9l-5.25 2.75 1-5.85L3.5 9.7l5.9-.9Z"/>',
  link: '<path d="M10 13.5a4 4 0 0 0 6 .5l3-3a4 4 0 0 0-5.66-5.66l-1.6 1.6"/><path d="M14 10.5a4 4 0 0 0-6-.5l-3 3a4 4 0 0 0 5.66 5.66l1.6-1.6"/>',
  plus: '<path d="M12 5v14"/><path d="M5 12h14"/>',
  x: '<path d="m6.5 6.5 11 11"/><path d="m17.5 6.5-11 11"/>',
  pencil: '<path d="M15.5 4.5a2.12 2.12 0 0 1 3 3L8 18l-4 1 1-4Z"/><path d="m13.5 6.5 3 3"/>',
  undo: '<path d="M4.5 9.5h10a5 5 0 0 1 0 10h-4"/><path d="m8.5 5.5-4 4 4 4"/>',
  image:
    '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><circle cx="9" cy="10" r="1.75"/><path d="m20.5 16-5-5-9 8.5"/>',
  play: '<path d="M8 5.5v13l10.5-6.5Z"/>',
  left: '<path d="m15 6-6 6 6 6"/>',
  external:
    '<path d="M14 4.5h5.5V10"/><path d="m19.5 4.5-9 9"/><path d="M17.5 13.5v5a1.5 1.5 0 0 1-1.5 1.5H6a1.5 1.5 0 0 1-1.5-1.5v-10A1.5 1.5 0 0 1 6 7h5"/>',
  trash: '<path d="M4.5 6.5h15"/><path d="M9.5 6.5v-2h5v2"/><path d="m6.5 6.5 1 13.5h9l1-13.5"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.4-4.4"/>',
  grid: '<rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>',
  user: '<circle cx="12" cy="8.5" r="4"/><path d="M4.5 20.5c.8-3.8 3.9-6 7.5-6s6.7 2.2 7.5 6"/>',
  users: '<circle cx="9" cy="8.5" r="3.5"/><path d="M2.5 19.5c.7-3.3 3.4-5.2 6.5-5.2s5.800 1.900 6.500 5.200"/><path d="M15.5 5.2a3.5 3.5 0 0 1 0 6.600"/><path d="M17.5 14.800c2 .700 3.500 2.300 4 4.700"/>',
  book: '<path d="M12 6.5C10 5 7 4.5 3.5 4.5v14c3.5 0 6.5.5 8.5 2 2-1.5 5-2 8.5-2v-14c-3.5 0-6.5.5-8.5 2Z"/><path d="M12 6.5v14"/>',
  arrow: '<path d="M5 12h14"/><path d="m13 6 6 6-6 6"/>',
  trend: '<path d="m3.5 16.5 6-6 4 4 7-7.5"/><path d="M15 7h5.5v5.5"/>',
  layers: '<path d="m12 3.5 8.5 4.5-8.5 4.5L3.5 8Z"/><path d="m3.5 12 8.5 4.5 8.5-4.5"/><path d="m3.5 16 8.5 4.5 8.5-4.5"/>',
  eye: '<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12Z"/><circle cx="12" cy="12" r="3"/>',
  "eye-off":
    '<path d="M10.6 5.6A9 9 0 0 1 12 5.5c6 0 9.5 6.5 9.5 6.5a17 17 0 0 1-2.4 3.2"/><path d="M6.5 7.3A16 16 0 0 0 2.5 12S6 18.5 12 18.5a9 9 0 0 0 4.6-1.3"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/><path d="m3.5 3.5 17 17"/>',
};

export const Icon = {
  props: { name: { type: String, required: true } },
  setup(props) {
    return () =>
      h("svg", {
        class: ["icon", `icon-${props.name}`],
        viewBox: "0 0 24 24",
        fill: "none",
        stroke: "currentColor",
        "stroke-width": "2",
        "stroke-linecap": "round",
        "stroke-linejoin": "round",
        "aria-hidden": "true",
        innerHTML: PATHS[props.name] ?? "",
      });
  },
};

export function spans(list) {
  return list.map((s) => {
    let node = s.code ? h("code", s.text) : s.text;
    if (s.emphasis) node = h("em", [node]);
    if (s.strong) node = h("strong", [node]);
    if (s.link) node = h("a", { href: s.link, target: "_blank", rel: "noopener noreferrer" }, [node]);
    return node;
  });
}

export function tableCell(tag, list, align) {
  return h(tag, align ? { style: { textAlign: align } } : null, spans(list));
}

export function markdownBlock(b) {
  if (b.type === "h") return h(`h${Math.min(b.level + 3, 6)}`, spans(b.spans));
  if (b.type === "li")
    return h("div", { class: "pub-md-li", style: { paddingLeft: `${b.depth * 1.25}rem` } }, [
      h("span", { class: "pub-md-mark", "aria-hidden": "true" }, b.number === null ? "•" : `${b.number}.`),
      h("span", spans(b.spans)),
    ]);
  if (b.type === "quote") return h("blockquote", spans(b.spans));
  if (b.type === "code") return h("pre", [h("code", b.text)]);
  if (b.type === "hr") return h("hr");
  if (b.type === "table")
    return h("div", { class: "pub-md-table" }, [
      h("table", [
        h("thead", [h("tr", b.head.map((c, i) => tableCell("th", c, b.align[i])))]),
        b.rows.length
          ? h(
              "tbody",
              b.rows.map((row) => h("tr", row.map((c, i) => tableCell("td", c, b.align[i])))),
            )
          : null,
      ]),
    ]);
  if (b.type === "columns")
    return h(
      "div",
      { class: "pub-md-columns" },
      b.columns.map((column) => h("div", { class: "pub-md-column" }, column.map(markdownBlock))),
    );
  return h("p", spans(b.spans));
}

export const Markdown = {
  props: { text: { type: String, default: "" }, empty: { type: String, default: "Nothing to preview yet." } },
  setup(props) {
    const blocks = computed(() => parse(props.text));
    return () => {
      if (!blocks.value.length) return h("div", { class: "pub-md" }, [h("p", { class: "pub-md-empty" }, props.empty)]);
      return h("div", { class: "pub-md" }, blocks.value.map(markdownBlock));
    };
  },
};

export const count = new Intl.NumberFormat("en-AU");
export const dayFormat = new Intl.DateTimeFormat("en-AU", { day: "numeric", month: "short", year: "numeric" });
export const shortDay = new Intl.DateTimeFormat("en-AU", { day: "numeric", month: "short", timeZone: "UTC" });

export function plural(n, one, many = `${one}s`) {
  return `${count.format(n)} ${n === 1 ? one : many}`;
}

export const monthYear = new Intl.DateTimeFormat("en-AU", { month: "long", year: "numeric" });

export const NAME_MIN = 2;
export const NAME_MAX = 32;
export const BIO_MAX = 500;
export const LABEL_MAX = 24;
export const URL_MAX = 300;
export const UPLOAD_MAX = 300 * 1024 * 1024;
export const SERVER_READ_MAX = 32 * 1024 * 1024;
export const LINKS_MAX = 4;
export const VERSIONS_SHOWN = 15;
export const MEDIA_LIMITS = {
  image_max: 5 * 1024 * 1024,
  video_max: 100 * 1024 * 1024,
  items_max: 12,
  caption_max: 200,
  image_types: ["image/jpeg", "image/png", "image/webp"],
  video_types: ["video/mp4", "video/webm"],
  link_hosts: ["youtube", "vimeo", "streamable"],
};
export const MEDIA_EXT = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  mp4: "video/mp4",
  webm: "video/webm",
};
export const POSTER_W = 1280;
export const POSTER_WAIT = 15000;
export const HOST_NAMES = { youtube: "YouTube", vimeo: "Vimeo", streamable: "Streamable" };

export function mediaType(file) {
  const ext = (file.name.split(".").pop() ?? "").toLowerCase();
  return MEDIA_EXT[ext] ?? file.type ?? "";
}

export function posterOf(file) {
  return new Promise((resolve) => {
    const url = URL.createObjectURL(file);
    const video = document.createElement("video");
    let done = false;
    const finish = (blob) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      URL.revokeObjectURL(url);
      video.removeAttribute("src");
      video.load();
      resolve(blob);
    };
    const timer = setTimeout(() => finish(null), POSTER_WAIT);
    video.muted = true;
    video.playsInline = true;
    video.preload = "auto";
    video.addEventListener("loadedmetadata", () => {
      const at = Math.min(3, (video.duration || 0) * 0.1);
      video.currentTime = Number.isFinite(at) ? at : 0;
    });
    video.addEventListener(
      "seeked",
      () => {
        const scale = Math.min(1, POSTER_W / (video.videoWidth || POSTER_W));
        const canvas = document.createElement("canvas");
        canvas.width = Math.max(16, Math.round(video.videoWidth * scale));
        canvas.height = Math.max(16, Math.round(video.videoHeight * scale));
        try {
          canvas.getContext("2d").drawImage(video, 0, 0, canvas.width, canvas.height);
          canvas.toBlob((blob) => finish(blob), "image/jpeg", 0.85);
        } catch {
          finish(null);
        }
      },
      { once: true },
    );
    video.addEventListener("error", () => finish(null));
    video.src = url;
  });
}

export function chars(text) {
  return [...text].length;
}

export function hostOf(url) {
  try {
    return new URL(url).host || url;
  } catch {
    return url;
  }
}

export function hueOf(id) {
  let hue = 0;
  for (const c of id) hue = (hue * 31 + c.codePointAt(0)) % 360;
  return hue;
}

export function shortDate(iso) {
  const d = new Date(`${iso}T00:00:00Z`);
  return Number.isNaN(d.getTime()) ? iso : shortDay.format(d);
}

export const Trend = {
  props: {
    trend: { type: Object, required: true },
    width: { type: Number, default: 300 },
    height: { type: Number, default: 52 },
  },
  setup(props) {
    const hover = ref(-1);
    const values = computed(() => props.trend.downloads ?? []);
    const peak = computed(() => Math.max(1, ...values.value));
    const total = computed(() => values.value.reduce((a, b) => a + b, 0));
    const bars = computed(() => {
      const W = props.width;
      const H = props.height;
      const n = values.value.length || 1;
      const step = W / n;
      const width = Math.max(1, step - 2);
      return values.value.map((v, i) => {
        const x = i * step + 1;
        const height = v > 0 ? Math.max(3, (v / peak.value) * H) : 0;
        const r = Math.min(2, width / 2, height);
        const top = H - height;
        const d =
          v > 0
            ? `M${x},${H}V${top + r}Q${x},${top} ${x + r},${top}H${x + width - r}Q${x + width},${top} ${x + width},${top + r}V${H}Z`
            : "";
        return { i, x, step, width, d, v, day: props.trend.days?.[i] ?? "" };
      });
    });
    const label = (b) => `${shortDate(b.day)}: ${plural(b.v, "download")}`;
    return () => {
      const W = props.width;
      const H = props.height;
      const days = props.trend.days ?? [];
      const on = hover.value >= 0 ? bars.value[hover.value] : null;
      return h("div", { class: ["pub-trend", { "pub-trend--tall": H > 80 }] }, [
        h("div", { class: "pub-trend-head" }, [
          h("span", "Downloads by day"),
          h("span", { class: "pub-trend-read", "aria-live": "polite" }, on ? label(on) : `Peak ${count.format(Math.max(0, ...values.value))}`),
        ]),
        h(
          "svg",
          {
            viewBox: `0 0 ${W} ${H}`,
            preserveAspectRatio: "none",
            role: "img",
            "aria-label": `Downloads per day over the last ${values.value.length} days: ${plural(total.value, "download")} in total.`,
            onMouseleave: () => (hover.value = -1),
          },
          bars.value.flatMap((b) => [
            b.v > 0
              ? h("path", { class: ["bar", { on: hover.value === b.i }], d: b.d })
              : h("rect", { class: ["zero", { on: hover.value === b.i }], x: b.x, y: H - 1, width: b.width, height: 1 }),
            h(
              "rect",
              {
                class: "hit",
                x: b.i * b.step,
                y: 0,
                width: b.step,
                height: H,
                onMouseenter: () => (hover.value = b.i),
              },
              [h("title", label(b))],
            ),
          ]),
        ),
        h("div", { class: "pub-trend-axis", "aria-hidden": "true" }, [
          h("span", days.length ? shortDate(days[0]) : ""),
          h("span", "Today"),
        ]),
      ]);
    };
  },
};

export const Spark = {
  props: { values: { type: Array, default: () => [] } },
  setup(props) {
    return () => {
      const v = props.values ?? [];
      if (v.length < 2) return null;
      const W = 84;
      const H = 26;
      const peak = Math.max(1, ...v);
      const pts = v.map((y, i) => `${((i / (v.length - 1)) * W).toFixed(1)},${(H - 1 - (y / peak) * (H - 3)).toFixed(1)}`);
      return h("svg", { class: "pub-spark", viewBox: `0 0 ${W} ${H}`, preserveAspectRatio: "none", "aria-hidden": "true" }, [
        h("path", { class: "area", d: `M0,${H}L${pts.join("L")}L${W},${H}Z` }),
        h("path", { class: "line", d: `M${pts.join("L")}` }),
      ]);
    };
  },
};

export class ApiError extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}


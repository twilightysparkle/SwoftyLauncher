import { h, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { indexAt, lerpAt } from "./telemetry.js";

const NAMES = {
  bg: "bg",
  panel: "surface",
  grid: "line",
  text: "faint",
  strong: "text",
  a: "coral",
  b: "blue",
  green: "green",
  red: "coral",
  skin: "coral",
  purple: "violet",
  orange: "gold",
  dark: "line-2",
};
const read = {};

export function palette() {
  const root = document.documentElement;
  return (read[root.className] ??= (() => {
    const style = getComputedStyle(root);
    return Object.fromEntries(Object.entries(NAMES).map(([k, v]) => [k, style.getPropertyValue(`--sw-${v}`).trim()]));
  })());
}

export function fit(canvas) {
  const dpr = window.devicePixelRatio || 1;
  const w = canvas.clientWidth;
  const hgt = canvas.clientHeight;
  if (!w || !hgt) return null;
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(hgt * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(hgt * dpr);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return { ctx, w, h: hgt };
}

function niceStep(span, ticks) {
  const raw = span / ticks;
  const mag = 10 ** Math.floor(Math.log10(raw));
  const f = raw / mag;
  return (f < 1.5 ? 1 : f < 3 ? 2 : f < 7 ? 5 : 10) * mag;
}

export const Chart = {
  props: {
    title: String,
    series: Array,
    xMax: Number,
    yMin: Number,
    yMax: Number,
    cursors: Array,
    format: Function,
    unit: String,
    height: { type: Number, default: 120 },
    zero: Boolean,
  },
  emits: ["scrub"],
  setup(props, { emit }) {
    const canvas = ref(null);
    let frame = 0;
    const PAD = { l: 46, r: 10, t: 8, b: 20 };

    function range() {
      let lo = props.yMin;
      let hi = props.yMax;
      if (lo == null || hi == null) {
        let mn = Infinity;
        let mx = -Infinity;
        for (const s of props.series) {
          for (const v of s.ys) {
            if (v < mn) mn = v;
            if (v > mx) mx = v;
          }
        }
        if (!Number.isFinite(mn)) {
          mn = 0;
          mx = 1;
        }
        if (props.zero) {
          const m = Math.max(Math.abs(mn), Math.abs(mx), 1e-6);
          mn = -m;
          mx = m;
        }
        const pad = (mx - mn || 1) * 0.06;
        lo ??= mn - pad;
        hi ??= mx + pad;
      }
      return [lo, hi];
    }

    function draw() {
      frame = 0;
      const box = canvas.value && fit(canvas.value);
      if (!box) return;
      const { ctx, w, h: ht } = box;
      const p = palette();
      const [lo, hi] = range();
      const x0 = PAD.l;
      const x1 = w - PAD.r;
      const y0 = PAD.t;
      const y1 = ht - PAD.b;
      const sx = (v) => x0 + (v / (props.xMax || 1)) * (x1 - x0);
      const sy = (v) => y1 - ((v - lo) / (hi - lo || 1)) * (y1 - y0);
      ctx.clearRect(0, 0, w, ht);
      ctx.font = "11px Onest, sans-serif";
      ctx.textBaseline = "middle";
      ctx.textAlign = "right";
      const step = niceStep(hi - lo, Math.max(2, Math.floor((y1 - y0) / 34)));
      ctx.lineWidth = 1;
      for (let v = Math.ceil(lo / step) * step; v <= hi + 1e-9; v += step) {
        const y = Math.round(sy(v)) + 0.5;
        ctx.strokeStyle = p.grid;
        ctx.beginPath();
        ctx.moveTo(x0, y);
        ctx.lineTo(x1, y);
        ctx.stroke();
        ctx.fillStyle = p.text;
        ctx.fillText(props.format ? props.format(v) : String(Math.round(v * 100) / 100), x0 - 6, y);
      }
      ctx.textAlign = "center";
      ctx.textBaseline = "top";
      const xstep = niceStep(props.xMax || 1, Math.max(2, Math.floor((x1 - x0) / 90)));
      for (let v = 0; v <= props.xMax + 1e-9; v += xstep) {
        ctx.fillStyle = p.text;
        ctx.fillText(v >= 1000 ? `${+(v / 1000).toFixed(2)} km` : `${Math.round(v)} m`, sx(v), y1 + 5);
      }
      ctx.save();
      ctx.beginPath();
      ctx.rect(x0, y0 - 2, x1 - x0, y1 - y0 + 4);
      ctx.clip();
      for (const s of props.series) {
        const color = p[s.color] ?? s.color;
        ctx.strokeStyle = color;
        ctx.lineWidth = s.width ?? 1.6;
        ctx.setLineDash(s.dash ?? []);
        ctx.beginPath();
        let last = -1;
        for (let i = 0; i < s.xs.length; i++) {
          const px = sx(s.xs[i]);
          if (last >= 0 && Math.abs(px - last) < 0.35 && i < s.xs.length - 1) continue;
          last = px;
          const py = sy(s.ys[i]);
          if (i === 0) ctx.moveTo(px, py);
          else {
            if (s.step) ctx.lineTo(px, sy(s.ys[i - 1]));
            ctx.lineTo(px, py);
          }
        }
        ctx.stroke();
      }
      ctx.setLineDash([]);
      ctx.restore();
      for (const c of props.cursors ?? []) {
        if (c.x == null || c.x < 0 || c.x > props.xMax) continue;
        const cx = Math.round(sx(c.x)) + 0.5;
        ctx.strokeStyle = p[c.color] ?? c.color;
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(cx, y0);
        ctx.lineTo(cx, y1);
        ctx.stroke();
      }
      for (const s of props.series) {
        const c = (props.cursors ?? [])[s.cursor ?? 0];
        if (!c || c.x == null) continue;
        const v = s.step ? s.ys[indexAt(s.xs, c.x)] : lerpAt(s.xs, s.ys, c.x);
        ctx.fillStyle = p[s.color] ?? s.color;
        ctx.beginPath();
        ctx.arc(sx(c.x), sy(v), 3.2, 0, Math.PI * 2);
        ctx.fill();
      }
    }

    function schedule() {
      if (!frame) frame = requestAnimationFrame(draw);
    }

    function pick(event) {
      const rect = canvas.value.getBoundingClientRect();
      const f = (event.clientX - rect.left - PAD.l) / (rect.width - PAD.l - PAD.r);
      return Math.min(1, Math.max(0, f)) * props.xMax;
    }

    let down = false;
    const onDown = (event) => {
      down = true;
      canvas.value.setPointerCapture?.(event.pointerId);
      emit("scrub", pick(event), true);
    };
    const onMove = (event) => {
      if (down || event.pointerType === "mouse") emit("scrub", pick(event), down);
    };
    const onUp = () => (down = false);

    let observer;
    onMounted(() => {
      observer = new ResizeObserver(schedule);
      observer.observe(canvas.value);
      schedule();
    });
    onBeforeUnmount(() => {
      observer?.disconnect();
      cancelAnimationFrame(frame);
    });
    watch(() => [props.series, props.cursors, props.xMax, props.yMin, props.yMax], schedule, { deep: false });
    watch(
      () => props.cursors?.map((c) => c.x).join(),
      schedule,
    );

    return () =>
      h("div", { class: "tt-chart" }, [
        h("div", { class: "tt-chart-head" }, [
          h("span", { class: "tt-chart-title" }, props.title),
          h(
            "span",
            { class: "tt-chart-legend" },
            (props.series ?? [])
              .filter((s) => s.label)
              .map((s) => {
                const c = (props.cursors ?? [])[s.cursor ?? 0];
                const value =
                  c && c.x != null
                    ? s.step
                      ? s.ys[indexAt(s.xs, c.x)]
                      : lerpAt(s.xs, s.ys, c.x)
                    : null;
                return h("span", { class: "tt-legend-item" }, [
                  h("i", { class: "tt-swatch", style: { background: palette()[s.color] ?? s.color } }),
                  s.label,
                  value != null
                    ? h("b", (props.format ? props.format(value) : value.toFixed(1)) + (props.unit ? ` ${props.unit}` : ""))
                    : null,
                ]);
              }),
          ),
        ]),
        h("canvas", {
          ref: canvas,
          class: "tt-canvas",
          style: { height: `${props.height}px` },
          onPointerdown: onDown,
          onPointermove: onMove,
          onPointerup: onUp,
          onPointercancel: onUp,
        }),
      ]);
  },
};

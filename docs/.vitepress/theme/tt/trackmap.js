// The recorded px/pz plane is drawn with x to the right and z down: a positive heading change atan2(vz, vx) is then clockwise on screen, a right-hander. The real Suzuka lap confirms this, so the map is not mirrored.
import { h, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { fit, palette } from "./charts.js";
import { lerpAt, sectorEdges, sectorOf } from "./telemetry.js";

function bounds(lap) {
  let minX = Infinity;
  let maxX = -Infinity;
  let minZ = Infinity;
  let maxZ = -Infinity;
  for (let i = 0; i < lap.n; i++) {
    if (lap.x[i] < minX) minX = lap.x[i];
    if (lap.x[i] > maxX) maxX = lap.x[i];
    if (lap.z[i] < minZ) minZ = lap.z[i];
    if (lap.z[i] > maxZ) maxZ = lap.z[i];
  }
  return { minX, maxX, minZ, maxZ };
}

export const TrackMap = {
  props: { laps: Array, time: Number },
  setup(props) {
    const canvas = ref(null);
    let frame = 0;
    let view = null;

    function layout(w, ht) {
      const lap = props.laps[0];
      const b = bounds(lap);
      const pad = 26;
      const spanX = b.maxX - b.minX || 1;
      const spanZ = b.maxZ - b.minZ || 1;
      const k = Math.min((w - pad * 2) / spanX, (ht - pad * 2) / spanZ);
      const ox = (w - spanX * k) / 2 - b.minX * k;
      const oy = (ht - spanZ * k) / 2 - b.minZ * k;
      return { k, ox, oy };
    }

    function draw() {
      frame = 0;
      const box = canvas.value && fit(canvas.value);
      if (!box || !props.laps.length || !props.laps[0].n) return;
      const { ctx, w, h: ht } = box;
      const p = palette();
      view = layout(w, ht);
      const X = (v) => v * view.k + view.ox;
      const Y = (v) => v * view.k + view.oy;
      ctx.clearRect(0, 0, w, ht);
      const lap = props.laps[0];
      ctx.lineJoin = "round";
      ctx.lineCap = "round";
      ctx.strokeStyle = p.dark;
      ctx.lineWidth = 13;
      ctx.beginPath();
      for (let i = 0; i < lap.n; i++) {
        if (i) ctx.lineTo(X(lap.x[i]), Y(lap.z[i]));
        else ctx.moveTo(X(lap.x[i]), Y(lap.z[i]));
      }
      ctx.closePath();
      ctx.stroke();
      const colors = [p.purple, p.green, p.orange, p.b, p.a];
      const edges = sectorEdges(lap);
      ctx.lineWidth = 5;
      let sector = 0;
      ctx.strokeStyle = colors[0];
      ctx.beginPath();
      ctx.moveTo(X(lap.x[0]), Y(lap.z[0]));
      for (let i = 1; i < lap.n; i++) {
        const s = sectorOf(edges, lap.t[i]);
        if (s !== sector) {
          ctx.lineTo(X(lap.x[i]), Y(lap.z[i]));
          ctx.stroke();
          sector = s;
          ctx.strokeStyle = colors[s % colors.length];
          ctx.beginPath();
          ctx.moveTo(X(lap.x[i]), Y(lap.z[i]));
        } else ctx.lineTo(X(lap.x[i]), Y(lap.z[i]));
      }
      ctx.stroke();
      const sx = X(lap.x[0]);
      const sy = Y(lap.z[0]);
      const j = Math.min(lap.n - 1, 4);
      const ang = Math.atan2(Y(lap.z[j]) - sy, X(lap.x[j]) - sx) + Math.PI / 2;
      ctx.strokeStyle = p.strong;
      ctx.lineWidth = 3;
      ctx.beginPath();
      ctx.moveTo(sx - Math.cos(ang) * 9, sy - Math.sin(ang) * 9);
      ctx.lineTo(sx + Math.cos(ang) * 9, sy + Math.sin(ang) * 9);
      ctx.stroke();
      props.laps.forEach((l, i) => {
        if (!l.n) return;
        const t = Math.min(props.time, l.duration);
        const px = X(lerpAt(l.t, l.x, t));
        const py = Y(lerpAt(l.t, l.z, t));
        ctx.fillStyle = i ? p.b : p.a;
        ctx.strokeStyle = p.bg;
        ctx.lineWidth = 2.5;
        ctx.beginPath();
        ctx.arc(px, py, 7, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
      });
    }

    function schedule() {
      if (!frame) frame = requestAnimationFrame(draw);
    }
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
    watch(() => [props.laps, props.time], schedule);
    return () => h("canvas", { ref: canvas, class: "tt-map", "aria-label": "The track with the car's position" });
  },
};

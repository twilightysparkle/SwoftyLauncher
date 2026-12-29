// Served by the launcher at /__swofty/render.js. The page registers { prepare(input), frame(i) } with
// swoftyRender.register; this script fetches the job, calls prepare, then sends every frame from the job's
// "start" and waits for each answer before it draws the next.
(() => {
  "use strict";
  const ipc = window.__swoftyRenderIpc === true;
  const waiting = new Map();
  let nextId = 1;
  let registered = false;
  let ended = false;

  window.__swoftyRenderAck = (id, ok, why) => {
    const w = waiting.get(id);
    if (!w) return;
    waiting.delete(id);
    if (ok) w.resolve();
    else w.reject(new Error(why || "refused"));
  };

  function viaIpc(message) {
    return new Promise((resolve, reject) => {
      const id = nextId++;
      waiting.set(id, { resolve, reject });
      message.id = id;
      window.ipc.postMessage(JSON.stringify(message));
    });
  }

  async function viaPost(kind, i, body) {
    const query = i === null ? "" : "?i=" + i;
    const response = await fetch("/__swofty/" + kind + query, { method: "POST", body });
    if (!response.ok) throw new Error(kind + " refused (" + response.status + ")");
  }

  function base64(blob) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const url = String(reader.result);
        resolve(url.slice(url.indexOf(",") + 1));
      };
      reader.onerror = () => reject(reader.error || new Error("could not read the frame"));
      reader.readAsDataURL(blob);
    });
  }

  async function send(kind, i, body) {
    if (!ipc) return viaPost(kind, i, body);
    const message = { kind };
    if (i !== null) message.i = i;
    if (body instanceof Blob) message.b64 = await base64(body);
    else message.text = String(body);
    return viaIpc(message);
  }

  async function run(page) {
    const response = await fetch("/__swofty/job");
    if (!response.ok) throw new Error("the job could not be read (" + response.status + ")");
    const job = await response.json();
    const prepared = await page.prepare(job.input);
    const frames = prepared ? prepared.frames : undefined;
    if (!Number.isInteger(frames) || frames < 1 || frames > 1500) {
      throw new Error("prepare must return { frames } with 1 to 1500 frames, not " + String(frames));
    }
    await send("prepared", null, JSON.stringify({ frames }));
    for (let i = job.start; i < frames; i++) {
      const blob = await page.frame(i);
      if (!(blob instanceof Blob)) throw new Error("frame " + i + " did not return a Blob");
      await send("frame", i, blob);
    }
    ended = true;
    await send("done", null, "");
  }

  function fail(error) {
    if (ended) return;
    ended = true;
    let text = "unknown error";
    try {
      text = error && (error.stack || error.message) ? String(error.stack || error.message) : String(error);
    } catch (_) {}
    send("error", null, text.slice(0, 2000)).catch(() => {});
  }

  window.addEventListener("error", (event) => fail(event.error || event.message));
  window.addEventListener("unhandledrejection", (event) => fail(event.reason));

  Object.defineProperty(window, "swoftyRender", {
    value: Object.freeze({
      register(page) {
        if (registered) throw new Error("swoftyRender.register was called twice");
        if (!page || typeof page.prepare !== "function" || typeof page.frame !== "function") {
          throw new Error("swoftyRender.register needs prepare(input) and frame(i)");
        }
        registered = true;
        run(page).catch(fail);
      },
    }),
    writable: false,
    configurable: false,
  });
})();

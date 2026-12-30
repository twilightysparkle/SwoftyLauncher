export const PACK_GAME = "f1_25";

const MINE = "/v1/me/modpacks";
const one = (id, rest = "") => `${MINE}/${encodeURIComponent(id)}${rest}`;
const send = (method, body) => ({ method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });

export const features = (text) =>
  String(text ?? "")
    .split("\n")
    .map((line) => line.trim().replace(/^(?:•\s*|[*-]\s+)+/, ""))
    .filter(Boolean);

function body(draft) {
  const out = {
    name: draft.name.trim(),
    summary: draft.summary.trim(),
    description: features(draft.features)
      .map((line) => `• ${line}`)
      .join("\n"),
    addons: [...draft.addons],
    reason: draft.reason.trim(),
  };
  if (!draft.id) out.game = PACK_GAME;
  if (draft.iconData) out.icon_png = draft.iconData;
  return out;
}

export async function loadModPacks(call) {
  try {
    const out = await call(MINE);
    return {
      may: Boolean(out.may_publish),
      why: out.why ?? "",
      limits: out.limits ?? {},
      packs: (out.packs ?? []).filter((p) => p.game === PACK_GAME),
      error: "",
    };
  } catch (e) {
    const missing = e.status === 404;
    return { may: false, why: "", limits: {}, packs: [], error: missing ? "" : e.message };
  }
}

export const createModPack = (call, draft) => call(MINE, send("POST", body(draft)));
export const changeModPack = (call, draft) => call(one(draft.id), send("PUT", body(draft)));
export const withdrawModPack = (call, id) => call(one(id, "/submission"), { method: "DELETE" });
export const listModPack = (call, id, listed) => call(one(id, "/listing"), send("POST", { listed }));
export const deleteModPack = (call, id) => call(one(id), { method: "DELETE" });

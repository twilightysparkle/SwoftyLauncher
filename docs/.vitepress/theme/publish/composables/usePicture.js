import { ref } from "vue";
import { sentence } from "../people.js";

const TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const MAX = 8 * 1024 * 1024;

export function usePicture({ call, me, acting }) {
  const busy = ref(false);
  const error = ref("");

  async function request(init) {
    const id = acting.id.value;
    busy.value = true;
    error.value = "";
    try {
      const { avatar } = await call(`/v1/groups/${encodeURIComponent(id)}/avatar`, init);
      if (acting.id.value !== id) return;
      if (me.value.profile) me.value.profile.avatar = avatar;
      acting.update({ avatar });
    } catch (e) {
      error.value = sentence(e);
    } finally {
      busy.value = false;
    }
  }

  function pick(event) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    error.value = "";
    if (!TYPES.includes(file.type)) error.value = "Use a PNG, JPEG, WebP or GIF picture.";
    else if (file.size > MAX) error.value = "The picture has to be 8 MB or less.";
    else request({ method: "PUT", headers: { "Content-Type": file.type }, body: file });
  }

  const remove = () => request({ method: "DELETE" });
  const clear = () => (error.value = "");

  return { busy, error, pick, remove, clear };
}

// An image that is missing or fails to load keeps its place and shows nothing, never the browser's broken symbol.
const hide = (e) => (e.target.style.visibility = "hidden");
const show = (e) => (e.target.style.visibility = "");

export const vHideBroken = {
  mounted(img) {
    img.addEventListener("error", hide);
    img.addEventListener("load", show);
    // A prerendered image can have failed before the page came alive.
    if (img.complete && !img.naturalWidth) img.decode().catch(() => (img.style.visibility = "hidden"));
  },
};

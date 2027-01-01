import { computed } from "vue";
import { addonHref, date, reviewNotes, statusOf } from "../format.js";

export function useAttention({ store, form, acting }) {
  const attention = computed(() => {
    const out = [];
    for (const a of store.gameAddons.value) {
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
          text:
            a.delisted_reason === "no_icon"
              ? "It has no icon. Publish a version with one to list it again."
              : "Ask Swofty to list it again.",
          href: addonHref(a),
        });
      }
    }
    if (!form.saved.value.bio) {
      out.push({
        key: "bio",
        tone: "info",
        icon: "user",
        title: acting.isGroup.value ? "This publisher has no bio" : "Your creator profile has no bio",
        text: "Add a line or two so players know who makes these addons.",
        href: "#profile",
      });
    }
    return out;
  });

  return { attention };
}

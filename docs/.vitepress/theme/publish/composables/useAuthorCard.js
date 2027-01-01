import { computed, ref } from "vue";
import { hostOf, hueOf, monthYear } from "../parts.js";

export function useAuthorCard({ me, form, discordName, acting }) {
  const avatarBroken = ref(false);

  const author = computed(() => {
    const group = acting.isGroup.value;
    const hue = hueOf(acting.id.value);
    const name = form.draft.name.trim() || (group ? acting.name.value : discordName.value);
    const since = me.value?.profile?.joined;
    const joined = since ? new Date(since) : new Date();
    const picture = me.value?.profile?.avatar ?? (group ? acting.profile.value.avatar : me.value?.user.avatar) ?? null;
    return {
      name,
      initial: (name[0] ?? "?").toUpperCase(),
      tint: { backgroundColor: `hsl(${hue} 38% 32%)`, color: `hsl(${hue} 90% 86%)` },
      avatar: avatarBroken.value ? null : picture,
      joined: group && !since ? null : monthYear.format(Number.isNaN(joined.getTime()) ? new Date() : joined),
      bio: form.draft.bio.trim(),
      links: form.filledLinks.value.map((l) => {
        const url = l.url.trim();
        const ok = url.startsWith("https://") && url.length > "https://".length;
        return { key: l.key, label: l.label.trim() || (ok ? hostOf(url) : ""), url: ok ? url : null };
      }),
    };
  });

  return { author, avatarBroken };
}

import { computed, ref } from "vue";

export function useSession() {
  const state = ref("loading");
  const offlineError = ref("");
  const me = ref(null);

  const discordName = computed(() => me.value?.user.name ?? "");
  const emailAccount = computed(() => me.value?.account?.kind === "email");
  const baseName = computed(() => (emailAccount.value ? "account name" : "Discord name"));
  const copublish = computed(() => me.value?.publisher_invites !== undefined);

  const invitable = computed(() => copublish.value || me.value?.group_invites !== undefined);

  return { state, offlineError, me, discordName, emailAccount, baseName, copublish, invitable };
}

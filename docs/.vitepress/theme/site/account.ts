import { computed, reactive } from "vue";
import { ACCOUNT_API, ApiError, account, json } from "./api";

export interface Me {
  user: { id: string; name: string; avatar: string | null };
  account: { kind: "email" | "discord"; email?: string };
  publisher: boolean;
  profile?: { name?: string } | null;
}

// One session for the whole site: the same account and the same cookie as publishing, and the same user id the
// launcher signs in with, so a driver's laps and a creator's addons belong to one sign-in.
export const session = reactive({
  state: "loading" as "loading" | "out" | "in" | "offline",
  me: null as Me | null,
  asking: false,
  leaving: null as null | (() => boolean),
});

export const me = computed(() => session.me);

let pending: Promise<void> | null = null;

export function loadSession(force = false) {
  if (pending && !force) return pending;
  pending = (async () => {
    try {
      session.me = await account<Me>("/v1/me");
      session.state = "in";
    } catch (e) {
      session.me = null;
      session.state = e instanceof ApiError && e.status === 401 ? "out" : "offline";
    }
  })();
  return pending;
}

export const askSignIn = () => (session.asking = true);

export const discordUrl = () => `${ACCOUNT_API}/auth/discord/login?return=${encodeURIComponent(location.href)}`;

export async function emailSignIn(form: { name?: string; email: string; password: string }) {
  await account(form.name === undefined ? "/auth/email/login" : "/auth/email/register", json(form));
  await loadSession(true);
}

export async function signOut() {
  if (session.leaving && !session.leaving()) return;
  await account("/auth/logout", { method: "POST" });
  session.me = null;
  session.state = "out";
}

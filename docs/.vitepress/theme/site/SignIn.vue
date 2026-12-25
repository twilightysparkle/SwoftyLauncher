<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import Icon from "../components/Icon.vue";
import { ApiError } from "./api";
import { discordUrl, emailSignIn, session } from "./account";

const dialog = ref<HTMLDialogElement>();
const register = ref(false);
const busy = ref(false);
const wait = ref(0);
const error = ref("");
const form = reactive({ name: "", email: "", password: "" });
let timer: ReturnType<typeof setInterval> | undefined;

function sync() {
  if (session.asking) {
    if (!dialog.value?.open) dialog.value?.showModal();
  } else dialog.value?.close();
}

watch(() => session.asking, () => nextTick(sync));
onMounted(sync);
onBeforeUnmount(() => {
  clearInterval(timer);
  session.asking = false;
});

function closed() {
  session.asking = false;
  form.password = "";
  error.value = "";
}

function hold(seconds: number) {
  clearInterval(timer);
  wait.value = Math.max(1, Math.ceil(seconds));
  timer = setInterval(() => {
    if (--wait.value <= 0) clearInterval(timer);
  }, 1000);
}

function problem() {
  const name = form.name.trim();
  if (register.value && (name.length < 2 || name.length > 32)) return "Enter a display name of 2 to 32 characters.";
  if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(form.email.trim())) return "Enter a valid email address.";
  if (!form.password) return "Enter your password.";
  if (register.value && form.password.length < 8) return "Use a password of at least 8 characters.";
  return "";
}

async function submit() {
  if (busy.value || wait.value > 0) return;
  error.value = problem();
  if (error.value) return;
  busy.value = true;
  try {
    await emailSignIn({
      email: form.email.trim(),
      password: form.password,
      ...(register.value ? { name: form.name.trim() } : {}),
    });
    session.asking = false;
  } catch (e) {
    const failed = e as ApiError;
    if (failed.status === 429) hold(failed.body?.retry_after ?? 60);
    error.value = failed.body?.error === "banned" ? `This account is banned: ${failed.body.reason || "no reason given"}.` : failed.message;
  } finally {
    busy.value = false;
  }
}

function discord() {
  location.href = discordUrl();
}
</script>

<template>
  <dialog ref="dialog" class="sw-signin" aria-labelledby="sw-signin-title" @close="closed" @click.self="session.asking = false">
    <div class="sw-signin-body">
      <button type="button" class="sw-icon-btn sw-signin-close" aria-label="Close" @click="session.asking = false"><Icon name="x" /></button>
      <h2 id="sw-signin-title">{{ register ? "Create an account" : "Sign in" }}</h2>
      <p>Use the account you use in the launcher. Your Time Trial laps and your addons come with it.</p>

      <button type="button" class="sw-btn sw-btn--discord sw-btn--wide" @click="discord">
        <Icon name="discord" />Continue with Discord
      </button>

      <p class="sw-or"><span>or use your email</span></p>

      <form novalidate @submit.prevent="submit">
        <label v-if="register">Display name<input v-model="form.name" type="text" autocomplete="nickname" maxlength="32" /></label>
        <label>Email<input v-model="form.email" type="email" autocomplete="email" /></label>
        <label>Password<input v-model="form.password" type="password" :autocomplete="register ? 'new-password' : 'current-password'" /></label>
        <p v-if="error" class="sw-form-error" role="alert">{{ error }}</p>
        <button type="submit" class="sw-btn sw-btn--go sw-btn--wide" :disabled="busy || wait > 0">
          {{ wait > 0 ? `Try again in ${wait}s` : busy ? "One moment..." : register ? "Create account" : "Sign in" }}
        </button>
      </form>

      <p class="sw-signin-switch">
        {{ register ? "Already have an account?" : "New here?" }}
        <button type="button" @click="(register = !register), (error = '')">{{ register ? "Sign in" : "Create an account" }}</button>
      </p>
    </div>
  </dialog>
</template>

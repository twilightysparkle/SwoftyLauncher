<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { account, json, type ApiError } from "../site/api";
import { askSignIn, me, session } from "../site/account";

const props = defineProps<{ survey: any }>();
const emit = defineEmits<{ saved: [mine: any] }>();
const DRAFT = `swofty-survey-${props.survey.id}`;

function blank() {
  const out: Record<string, any> = {};
  for (const q of props.survey.questions) out[q.id] = q.type === "many" ? { picked: [], other: "" } : "";
  return out;
}

function draft() {
  try {
    return JSON.parse(sessionStorage.getItem(DRAFT) ?? "null");
  } catch {
    return null;
  }
}

const form = reactive<Record<string, any>>({ ...blank(), ...props.survey.mine?.answers, ...draft() });
const busy = ref(false);
const problem = reactive({ question: "", text: "" });
const sent = ref(!!props.survey.mine && !draft());

// Signing in with Discord leaves the page, so what was written waits in the tab until it is sent.
watch(form, () => {
  try {
    sessionStorage.setItem(DRAFT, JSON.stringify(form));
  } catch {}
});
watch(
  () => props.survey.mine,
  (mine) => {
    if (!mine || draft()) return;
    Object.assign(form, mine.answers);
    sent.value = true;
  },
);

// "None of these" stands alone: picking it clears the rest, and picking anything else clears it.
function picked(q: any, option: string) {
  const answer = form[q.id];
  if (!q.none || !answer.picked.includes(option)) return;
  if (option === q.none) Object.assign(answer, { picked: [q.none], other: "" });
  else answer.picked = answer.picked.filter((o: string) => o !== q.none);
}

function named(q: any) {
  if (q.none && form[q.id].other) form[q.id].picked = form[q.id].picked.filter((o: string) => o !== q.none);
}

function again() {
  if (session.state !== "in") Object.assign(form, blank());
  sent.value = false;
}

const who = computed(() => me.value?.account.email ?? me.value?.user.name);

async function send() {
  busy.value = true;
  problem.question = problem.text = "";
  try {
    const mine = await account(`/v1/surveys/${props.survey.id}/answer`, json(form));
    sessionStorage.removeItem(DRAFT);
    sent.value = true;
    emit("saved", mine);
    window.scrollTo({ top: 0 });
  } catch (e) {
    const failed = e as ApiError;
    problem.question = failed.body?.question ?? "";
    problem.text = failed.message;
    document.getElementById(`q-${problem.question}`)?.scrollIntoView({ block: "center", behavior: "smooth" });
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div v-if="sent" class="sv-done">
    <h2 class="tt-sub">Thanks, your answer is in</h2>
    <p v-if="session.state === 'in'" class="tt-quiet">You can change it until the survey closes.</p>
    <button type="button" class="sw-btn" @click="again">{{ session.state === "in" ? "Change my answer" : "Send another answer" }}</button>
  </div>
  <form v-else class="sv-form" novalidate @submit.prevent="send">
    <fieldset v-for="(q, i) in survey.questions" :id="`q-${q.id}`" :key="q.id">
      <legend><b>{{ i + 1 }}</b>{{ q.title }}</legend>
      <p v-if="q.note" class="sv-note">{{ q.note }}</p>
      <template v-if="q.type === 'long'">
        <textarea v-model="form[q.id]" rows="8" :maxlength="q.max" :aria-label="q.title" />
        <p class="sv-count">{{ form[q.id].length }} / {{ q.max }}</p>
      </template>
      <template v-else>
        <label v-for="o in q.options" :key="o" class="sv-option">
          <input v-if="q.type === 'one'" v-model="form[q.id]" type="radio" :name="q.id" :value="o" />
          <input v-else v-model="form[q.id].picked" type="checkbox" :value="o" @change="picked(q, o)" />{{ o }}
        </label>
        <label v-if="q.other" class="sv-other">Another game<input v-model="form[q.id].other" type="text" maxlength="200" @input="named(q)" /></label>
      </template>
      <p v-if="problem.question === q.id" class="sw-form-error" role="alert">{{ problem.text }}</p>
    </fieldset>
    <p v-if="problem.text && !problem.question" class="sw-form-error" role="alert">{{ problem.text }}</p>
    <footer>
      <button type="submit" class="sw-btn sw-btn--go" :disabled="busy">{{ busy ? "Sending..." : "Send answer" }}</button>
      <p class="tt-quiet"><template v-if="who">Swofty and staff can read your answer. It is stored with your account: {{ who }}, your picture and your {{ me?.account.kind === "email" ? "email address" : "Discord ID" }}.</template><template v-else>No account needed. Swofty and staff can read your answer, and it has no name on it. <button type="button" class="sv-link" @click="askSignIn">Sign in</button> if you want to change your answer later.</template></p>
    </footer>
  </form>
</template>

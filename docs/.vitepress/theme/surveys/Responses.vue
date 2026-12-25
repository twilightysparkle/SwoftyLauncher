<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "../components/Icon.vue";
import UserAvatar from "../site/UserAvatar.vue";
import { account } from "../site/api";
import { useLoad } from "../site/place";
import Note from "../tt/Note.vue";
import { dateTime } from "../tt/format.js";

const props = defineProps<{ id: string }>();
const state = useLoad(() => account(`/v1/surveys/${props.id}/responses`), () => props.id);
const search = ref("");
const all = computed<any[]>(() => state.data?.responses ?? []);
const questions = computed<any[]>(() => state.data?.survey.questions ?? []);
const choices = computed(() => questions.value.filter((q) => q.type !== "long"));
const picks = (r: any, q: any): string[] => (q.type === "many" ? r.answers[q.id]?.picked ?? [] : [r.answers[q.id]].filter(Boolean));

const tally = (q: any) =>
  q.options
    .map((o: string) => ({ text: o, n: all.value.filter((r) => picks(r, q).includes(o)).length }))
    .sort((a: any, b: any) => b.n - a.n);
const share = (n: number) => (all.value.length ? n / all.value.length : 0);
const others = (q: any) => all.value.map((r) => r.answers[q.id]?.other).filter(Boolean);

const shown = computed(() => {
  const q = search.value.trim().toLowerCase();
  return q ? all.value.filter((r) => JSON.stringify([r.user, r.answers]).toLowerCase().includes(q)) : all.value;
});

function text(r: any, q: any) {
  if (q.type === "long") return r.answers[q.id];
  return [...picks(r, q), r.answers[q.id]?.other].filter(Boolean).join(", ");
}

function csv() {
  // A leading = + - or @ would run as a formula in a spreadsheet.
  const cell = (v: string) => `"${(/^[=+\-@\t\r]/.test(v) ? `'${v}` : v).replaceAll('"', '""')}"`;
  const rows = [
    ["Name", "Account", "Email", "Sent", ...questions.value.map((q) => q.title)],
    ...all.value.map((r) => [r.user.name, r.user.id, r.user.email ?? "", new Date(r.at * 1000).toISOString(), ...questions.value.map((q) => text(r, q) ?? "")]),
  ];
  const url = URL.createObjectURL(new Blob([rows.map((r) => r.map(cell).join(",")).join("\n")], { type: "text/csv" }));
  Object.assign(document.createElement("a"), { href: url, download: `${props.id}.csv` }).click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
</script>

<template>
  <Note :state="state" what="Responses" />
  <template v-if="state.data">
    <div class="ab-tools">
      <p class="tt-figures"><span><b>{{ all.length }}</b> {{ all.length === 1 ? "response" : "responses" }}</span></p>
      <label class="tt-search ab-search"><Icon name="search" /><input v-model="search" type="search" placeholder="Search responses" aria-label="Search responses" /></label>
      <button type="button" class="sw-btn" @click="state.reload()">Refresh</button>
      <button type="button" class="sw-btn" :disabled="!all.length" @click="csv">Download CSV</button>
    </div>
    <div class="sv-tallies">
      <section v-for="q in choices" :key="q.id">
        <h2>{{ q.title }}</h2>
        <p v-for="o in tally(q)" :key="o.text"><span>{{ o.text }}</span><b>{{ o.n }}</b><i :style="{ transform: `scaleX(${share(o.n)})` }" /></p>
        <p v-if="others(q).length" class="tt-quiet">Also: {{ others(q).join(", ") }}</p>
      </section>
    </div>
    <ol class="sv-responses">
      <li v-for="r in shown" :key="r.user.id">
        <header><UserAvatar :user="r.user" :size="32" /><strong>{{ r.user.name }}</strong><span class="tt-quiet">{{ r.user.email ?? (r.user.id.startsWith("anon:") ? "" : "Discord") }}</span><time class="tt-quiet">{{ dateTime(new Date(r.at * 1000).toISOString()) }}</time></header>
        <div v-for="q in questions" :key="q.id"><small>{{ q.title }}</small><p>{{ text(r, q) || "No answer" }}</p></div>
      </li>
    </ol>
    <Note v-if="!shown.length" title="No responses yet" text="They show up here as people send them." />
  </template>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import Icon from "../components/Icon.vue";
import SiteFooter from "../site/SiteFooter.vue";
import SiteHeader from "../site/SiteHeader.vue";
import Waves from "../site/Waves.vue";
import { me, session } from "../site/account";
import { account } from "../site/api";
import { providePlace, useLoad } from "../site/place";
import Note from "../tt/Note.vue";
import { dateTime } from "../tt/format.js";
import Responses from "./Responses.vue";
import SurveyForm from "./SurveyForm.vue";

const { place, query, ready } = providePlace("/surveys/");
const state = useLoad(() => account("/v1/surveys").then((d) => d.surveys), () => me.value?.user.id);
const survey = computed(() => state.data?.find((s: any) => s.id === query.survey));
const reading = computed(() => query.view === "responses" && !!survey.value && session.state === "in");

const now = ref(Date.now() / 1000);
let timer: ReturnType<typeof setInterval>;
onMounted(() => (timer = setInterval(() => (now.value = Date.now() / 1000), 1000)));
onBeforeUnmount(() => clearInterval(timer));

const open = (s: any) => s.closes > now.value;
function left(s: any) {
  const n = Math.max(0, Math.floor(s.closes - now.value));
  const two = (v: number) => String(v).padStart(2, "0");
  return `${Math.floor(n / 3600)}:${two(Math.floor(n / 60) % 60)}:${two(n % 60)}`;
}
const closed = (s: any) => `Closed ${dateTime(new Date(s.closes * 1000).toISOString())}`;
</script>

<template>
  <div class="sw tt sv">
    <Waves />
    <SiteHeader />
    <main class="tt-main" :class="{ 'sv-narrow': !reading }">
      <template v-if="ready">
        <Note :state="state" what="Surveys" />
        <template v-if="survey">
          <nav class="tt-crumbs" aria-label="Breadcrumb"><a :href="place.link({})">Surveys</a><Icon name="chevron" /><span>{{ survey.title }}</span></nav>
          <h1 class="tt-title sv-title">{{ survey.title }}</h1>
          <p class="sv-lede">{{ survey.description }}</p>
          <p class="sv-clock"><template v-if="open(survey)">Closes in <b>{{ left(survey) }}</b></template><template v-else>{{ closed(survey) }}</template></p>
          <nav v-if="survey.staff || reading" class="tt-tabs" aria-label="Survey">
            <a :href="place.link({ survey: survey.id })" :aria-current="reading ? undefined : 'page'">Survey</a>
            <a :href="place.link({ survey: survey.id, view: 'responses' })" :aria-current="reading ? 'page' : undefined">Responses {{ survey.count ?? "" }}</a>
          </nav>
          <Responses v-if="reading" :id="survey.id" />
          <SurveyForm v-else-if="open(survey)" :key="survey.id" :survey="survey" @saved="survey.mine = $event" />
          <Note v-else title="This survey has closed" text="Thanks to everyone who answered." />
        </template>
        <template v-else-if="state.data">
          <h1 class="tt-title sv-title">Surveys</h1>
          <p class="sv-lede">Have a say in what Swofty builds next.</p>
          <ul class="sv-list">
            <li v-for="s in state.data" :key="s.id">
              <a :href="place.link({ survey: s.id })">
                <span><strong>{{ s.title }}</strong><small>{{ s.description }}</small></span>
                <span class="sv-when">{{ open(s) ? `Closes in ${left(s)}` : "Closed" }}<small v-if="s.mine">You answered</small><small v-if="s.staff">{{ s.count }} responses</small></span>
                <Icon name="arrow" />
              </a>
            </li>
          </ul>
          <Note v-if="!state.data.length" title="No surveys right now" text="New ones show up here." />
        </template>
      </template>
      <h1 v-else class="tt-title sv-title">Surveys</h1>
    </main>
    <SiteFooter />
  </div>
</template>

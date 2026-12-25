<script setup lang="ts">
import { inject, ref, watch } from "vue";
import UserAvatar from "../site/UserAvatar.vue";
import { askSignIn, me, session } from "../site/account";
import { read } from "../site/api";
import Note from "./Note.vue";
import { PLACE, points, seg, useLoad, withFilters, type Place } from "./state";
import { plural } from "./format.js";

const props = defineProps<{ title: string; season?: string }>();
const place = inject<Place>(PLACE)!;
const size = ref(20);
watch(() => [place.query.assists, place.query.device], () => (size.value = 20));

const state = useLoad(
  () => read(withFilters("/v1/tt/rankings", place.query, { season: props.season ?? "all", limit: size.value })),
  () => [props.season, place.query.assists, place.query.device, size.value],
);

const mine = ref<any>(null);
watch(
  () => [me.value?.user.id, place.query.assists, place.query.device],
  async () => {
    mine.value = null;
    const id = me.value?.user.id;
    if (!id) return;
    const found = await read(withFilters(`/v1/tt/users/${seg(id)}`, place.query)).catch(() => null);
    mine.value = props.season ? found?.seasons?.find((s: any) => s.id === props.season) : found?.global;
  },
  { immediate: true },
);
</script>

<template>
  <aside class="tt-ranking" :aria-label="title">
    <h2>{{ title }}</h2>
    <Note :state="state" what="Ranking" />
    <ol v-if="state.data">
      <li v-for="r in state.data.rows" :key="r.user.id" :class="[`is-${r.rank}`, { 'is-me': r.user.id === me?.user.id }]">
        <a :href="place.link({ driver: r.user.id })">
          <b class="tt-rank">{{ r.rank }}</b>
          <UserAvatar :user="r.user" :size="r.rank <= 3 ? 40 : 26" />
          <span class="tt-who">{{ r.user.name }}<small v-if="r.rank <= 3">{{ plural(r.wins, "win") }}, {{ plural(r.podiums, "podium") }}</small></span>
          <b class="tt-score">{{ points(r.score) }}</b>
        </a>
      </li>
    </ol>
    <button v-if="state.data && state.data.rows.length < state.data.total && size < 100" type="button" class="tt-more" @click="size += 40">Show more</button>
    <a v-if="mine && me" class="tt-you" :href="place.link({ driver: me.user.id })">
      <UserAvatar :user="me.user" :size="28" /><span>You: #{{ mine.rank }}</span><b class="tt-score">{{ points(mine.score) }} pts</b>
    </a>
    <button v-else-if="session.state === 'out'" type="button" class="tt-you" @click="askSignIn">Sign in to see your place</button>
    <p v-else-if="me" class="tt-you">You have no laps here yet</p>
  </aside>
</template>

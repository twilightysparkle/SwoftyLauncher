<script setup lang="ts">
import UserAvatar from "../site/UserAvatar.vue";
import { read } from "../site/api";
import { useLoad, usePlace } from "../site/place";
import Note from "../tt/Note.vue";
import { number, short } from "./data";

const props = defineProps<{ game: string }>();
const place = usePlace();
const state = useLoad(
  () => read(`/v1/publishers?game=${props.game}`).then((d) => d.publishers.sort((a: any, b: any) => b.downloads - a.downloads)),
  () => props.game,
);
</script>

<template>
  <Note :state="state" what="Creators" />
  <ul v-if="state.data" class="ab-creators">
    <li v-for="p in state.data" :key="p.id">
      <a :href="place.link({ creator: p.id, game: place.query.game })">
        <UserAvatar :user="p" :size="64" />
        <span>
          <strong>{{ p.name }}</strong>
          <small v-if="p.kind === 'group'">Publisher, {{ p.members.length }} {{ p.members.length === 1 ? "member" : "members" }}</small>
          <small>{{ p.bio }}</small>
        </span>
        <span class="ab-creator-stats"><b>{{ number(p.addons) }}</b> addons<br /><b>{{ short(p.downloads) }}</b> downloads</span>
      </a>
    </li>
  </ul>
</template>

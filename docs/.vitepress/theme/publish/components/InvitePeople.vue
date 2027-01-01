<script setup>
import PersonRow from "./PersonRow.vue";
import { ROLE } from "../people.js";

const props = defineProps({
  people: { type: Object, required: true },
  title: { type: String, required: true },
  closed: { type: String, default: "" },
  label: { type: String, default: "Discord username, Swofty handle or user id" },
  hint: { type: String, default: `Type it exactly. They have to accept, and they need the ${ROLE} to do that.` },
});

const { data, refusal, busy, query, matches, openFriends, field, invite, find } = props.people;
</script>

<template>
  <h3 class="pub-people-sub">{{ title }}</h3>
  <p v-if="!data.can_invite" class="pub-hint">{{ closed }}</p>
  <template v-else>
    <form class="pub-invite" @submit.prevent="find">
      <label class="pub-label" for="publisher-invite">{{ label }}</label>
      <p id="publisher-invite-hint" class="pub-hint">{{ hint }}</p>
      <div class="pub-invite-row">
        <input
          id="publisher-invite"
          ref="field"
          v-model="query"
          class="pub-input"
          type="text"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          aria-describedby="publisher-invite-hint"
          @input="refusal = ''"
        />
        <button type="submit" class="pub-btn pub-btn--primary" :disabled="busy || !query.trim()">Invite</button>
      </div>
    </form>
    <template v-if="matches.length">
      <p class="pub-hint" role="status">More than one account matches. Pick who to invite.</p>
      <ul class="pub-people-list">
        <PersonRow v-for="u in matches" :key="u.id" :user="u">
          <span class="pub-person-note">{{ u.kind === "group" ? "Publisher account" : u.handle ? "@" + u.handle : u.id }}</span>
          <template #action>
            <button type="button" class="pub-btn pub-btn--small" :disabled="busy" :aria-label="`Invite ${u.name}`" @click="invite(u)">Invite</button>
          </template>
        </PersonRow>
      </ul>
    </template>
    <template v-if="openFriends.length">
      <h3 class="pub-people-sub">Your friends</h3>
      <ul class="pub-people-list pub-people-friends">
        <PersonRow v-for="u in openFriends" :key="u.id" :user="u" :size="32">
          <span v-if="u.handle" class="pub-person-note">@{{ u.handle }}</span>
          <template #action>
            <button type="button" class="pub-btn pub-btn--small" :disabled="busy" :aria-label="`Invite ${u.name}`" @click="invite(u)">Invite</button>
          </template>
        </PersonRow>
      </ul>
    </template>
  </template>
</template>

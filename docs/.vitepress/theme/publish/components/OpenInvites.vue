<script setup>
import PersonRow from "./PersonRow.vue";
import { date } from "../format.js";
import { ROLE } from "../people.js";

defineProps({ invites: { type: Array, required: true }, me: { type: String, required: true }, busy: Boolean });
defineEmits(["take-back"]);
</script>

<template>
  <template v-if="invites.length">
    <h3 class="pub-people-sub">Open invitations</h3>
    <ul class="pub-people-list">
      <PersonRow v-for="i in invites" :key="i.id" :user="i.user">
        <span class="pub-person-note">
          Invited by {{ i.by.id === me ? "you" : i.by.name }} · open until {{ date(i.expires_at) }}
        </span>
        <span v-if="!i.has_role && i.user.kind !== 'group'" class="pub-person-warn">They need the {{ ROLE }} before they can accept.</span>
        <template #action>
          <button
            type="button"
            class="pub-btn pub-btn--small"
            :disabled="busy"
            :aria-label="`Take back the invitation to ${i.user.name}`"
            @click="$emit('take-back', i)"
          >
            Take back
          </button>
        </template>
      </PersonRow>
    </ul>
  </template>
</template>

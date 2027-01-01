<script setup>
import Faces from "../../site/Faces.vue";
import { Icon } from "../parts.js";
import { ROLE } from "../people.js";

defineProps({ invite: { type: Object, required: true }, busy: Boolean });
defineEmits(["answer"]);
</script>

<template>
  <li>
    <img v-if="invite.icon" class="pub-invite-icon" :src="invite.icon" alt="" width="48" height="48" />
    <span v-else class="pub-invite-icon pub-addon-icon--blank" aria-hidden="true"><Icon :name="invite.blank" /></span>
    <span class="pub-person">
      <strong>{{ invite.title }}</strong>
      <span class="pub-person-by">
        <Faces :people="[invite.by]" :size="20" />
        <span>{{ invite.line }}</span>
      </span>
      <span class="pub-person-note">{{ invite.note }}</span>
      <span v-if="!invite.can_accept" :id="`role-${invite.id}`" class="pub-person-warn">Accepting needs the {{ ROLE }}.</span>
    </span>
    <span class="pub-invite-actions">
      <button
        type="button"
        class="pub-btn pub-btn--small pub-btn--primary"
        :disabled="busy || !invite.can_accept"
        :aria-label="`Accept the invitation to ${invite.about}`"
        :aria-describedby="invite.can_accept ? undefined : `role-${invite.id}`"
        @click="$emit('answer', true)"
      >
        Accept
      </button>
      <button
        type="button"
        class="pub-btn pub-btn--small"
        :disabled="busy"
        :aria-label="`Decline the invitation to ${invite.about}`"
        @click="$emit('answer', false)"
      >
        Decline
      </button>
    </span>
  </li>
</template>

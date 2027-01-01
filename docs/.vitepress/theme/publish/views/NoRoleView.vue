<script setup>
import LeaveGroups from "../components/LeaveGroups.vue";
import { Icon } from "../parts.js";
import { usePublish } from "../composables/context.js";

const discord = "https://discord.swofty.net";
const { me, emailAccount } = usePublish().account;
</script>

<template>
  <div class="custom-block warning pub-block pub-norole">
    <p v-if="emailAccount">
      <strong>Publishing needs the Swofty Addon Creator role.</strong> Swofty turns it on for email accounts. Ask for it
      in the Swofty Developments Discord with the email you signed in with, <span class="pub-strong">{{ me.account.email }}</span>,
      then reload this page.
    </p>
    <p v-else>
      <strong>Publishing needs the Swofty Addon Creator role.</strong> Your Discord account doesn't have it in the
      Swofty Developments Discord. Ask for it there, then sign out and sign in again.
    </p>
    <div class="pub-actions">
      <a class="pub-btn pub-btn--primary" :href="discord" rel="noopener">
        <Icon name="discord" />
        <span>Open discord.swofty.net</span>
      </a>
    </div>
  </div>

  <LeaveGroups />

</template>

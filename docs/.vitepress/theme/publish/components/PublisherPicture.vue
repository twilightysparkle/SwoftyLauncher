<script setup>
import { computed } from "vue";
import UserAvatar from "../../site/UserAvatar.vue";
import { Icon } from "../parts.js";
import { usePublish } from "../composables/context.js";

const { account, acting, picture } = usePublish();
const { me } = account;
const { busy, error, pick, remove } = picture;

const shown = computed(() => ({ name: acting.name.value, avatar: me.value?.profile?.avatar ?? acting.profile.value?.avatar }));
</script>

<template>
  <span class="pub-label">Picture</span>
  <p class="pub-hint">PNG, JPEG, WebP or GIF, up to 8 MB. It changes as soon as you choose it.</p>
  <div class="pub-picture-row">
    <UserAvatar :user="shown" :size="56" />
    <label class="pub-text-btn mp-file">
      {{ busy ? "Saving..." : shown.avatar ? "Choose another" : "Choose a picture" }}
      <input type="file" accept="image/png,image/jpeg,image/webp,image/gif" class="pub-sr" :disabled="busy" @change="pick" />
    </label>
    <button v-if="shown.avatar" type="button" class="pub-text-btn" :disabled="busy" @click="remove">Remove picture</button>
  </div>
  <p v-if="error" class="pub-field-error" role="alert"><Icon name="alert" /><span>{{ error }}</span></p>
</template>

<script setup>
import Faces from "../../site/Faces.vue";
import { useCreatorHref } from "../composables/useCreatorHref.js";

defineProps({ user: { type: Object, required: true }, size: { type: Number, default: 40 } });

const profile = useCreatorHref();
</script>

<template>
  <li>
    <Faces :people="[user]" :size="size" />
    <span class="pub-person">
      <a :href="profile(user.id)">{{ user.name }}</a>
      <slot />
    </span>
    <slot name="action" />
  </li>
</template>

<script setup lang="ts">
import UserAvatar from "./UserAvatar.vue";

withDefaults(defineProps<{ people: any[]; size?: number; href?: (id: string) => string }>(), { size: 18, href: undefined });
</script>

<template>
  <span class="sw-faces" aria-hidden="true">
    <component :is="href ? 'a' : 'span'" v-for="(p, i) in people" :key="p.id" :href="href?.(p.id)" :tabindex="href ? -1 : undefined" :title="p.name" :style="{ zIndex: people.length - i }">
      <UserAvatar :user="p" :size="size" />
    </component>
  </span>
</template>

<script setup lang="ts">
import { onMounted } from "vue";
import Icon from "../components/Icon.vue";
import { loadTheme, pickTheme, theme, themes } from "./theme";

onMounted(loadTheme);
</script>

<template>
  <div class="sw-themes" role="group" aria-label="Theme">
    <button v-for="t in themes" :key="t.id" type="button" :aria-label="t.label" :title="t.label" :aria-pressed="t.id === theme" @click="pickTheme(t.id)"><Icon :name="t.icon" /></button>
  </div>
</template>

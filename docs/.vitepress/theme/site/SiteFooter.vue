<script setup lang="ts">
import { computed } from "vue";
import { useData } from "vitepress";
import Icon from "../components/Icon.vue";
import type { DocsThemeConfig } from "../types";
import { useLinks } from "../links";
import { footBands, paths } from "../waves";

const { theme } = useData<DocsThemeConfig>();
const { to } = useLinks();
const repo = computed(() => theme.value.repo);
const year = new Date().getFullYear();
const shapes = paths(footBands, 1440, 420);
</script>

<template>
  <footer class="lp-footer">
    <svg class="lp-waves" viewBox="0 0 1440 420" preserveAspectRatio="none" aria-hidden="true">
      <path v-for="p in shapes" :key="p.d" :d="p.d" :fill="p.color" />
    </svg>
    <div class="lp-footer-inner">
      <div class="lp-linkrow">
        <a :href="to('/guide/')"><Icon name="book" /><span>Documentation</span></a>
        <span class="lp-dot" aria-hidden="true" />
        <a href="https://discord.swofty.net" rel="noopener"><Icon name="discord" /><span>Discord</span></a>
        <span class="lp-dot" aria-hidden="true" />
        <a :href="repo" rel="noopener"><Icon name="github" /><span>Source Code</span></a>
        <span class="lp-dot" aria-hidden="true" />
        <a :href="`${repo}/releases`" rel="noopener"><Icon name="tag" /><span>Releases</span></a>
        <span class="lp-dot" aria-hidden="true" />
        <a :href="to('/dmca')"><Icon name="scale" /><span>DMCA</span></a>
        <span class="lp-dot" aria-hidden="true" />
        <a :href="`${repo}/blob/main/LICENSE`" rel="noopener"><Icon name="scale" /><span>Licence</span></a>
      </div>
      <p>Released under the Swofty Noncommercial Attribution License 1.0. The SDK and the addon template are MIT.</p>
      <p>Not affiliated with Codemasters, Electronic Arts, Team17, Ghost Town Games, Frontier Developments or Formula 1.</p>
      <p class="lp-credit">
        Styled after <a href="https://geode-sdk.org/" rel="noopener">Geode</a>. The docs reuse CSS from the
        <a href="https://github.com/geode-sdk/docs" rel="noopener">Geode docs</a> under the MIT licence; see
        <a :href="`${repo}/blob/main/THIRD_PARTY.md`" rel="noopener">THIRD_PARTY.md</a>.
      </p>
      <p><a :href="to('/terms')">Terms of Service</a> and <a :href="to('/privacy')">Privacy Policy</a></p>
      <p class="lp-copyright">&copy; {{ year }} Swofty</p>
    </div>
  </footer>
</template>

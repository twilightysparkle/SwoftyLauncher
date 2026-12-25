<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useData, useRoute, withBase } from "vitepress";
import Icon from "../components/Icon.vue";
import SignIn from "./SignIn.vue";
import ThemeSwitch from "./ThemeSwitch.vue";
import UserAvatar from "./UserAvatar.vue";
import { askSignIn, loadSession, me, session, signOut } from "./account";
import { useLinks } from "../links";

const { page, frontmatter } = useData();
const route = useRoute();
const { to } = useLinks();

const section = computed(() => {
  const path = page.value.relativePath;
  if (path === "index.md") return "home";
  if (path.startsWith("time-trial/")) return "time-trial";
  for (const id of ["addons", "publish", "surveys"]) if (path.startsWith(`${id}/`)) return id;
  return frontmatter.value.layout === false ? "games" : "docs";
});

const nav = [
  { id: "home", text: "Home", icon: "home", link: "/", tint: "var(--lp-band-peach)" },
  { id: "time-trial", text: "Time Trial", icon: "timer", link: "/time-trial/", tint: "var(--lp-band-coral)" },
  { id: "addons", text: "Addon Browser", icon: "compass", link: "/addons/", tint: "var(--lp-band-cream)" },
  { id: "multiplayer", text: "Multiplayer", icon: "flag", link: "/#multiplayer", tint: "var(--lp-band-peach)" },
  { id: "games", text: "Games", icon: "pad", link: "/#games", tint: "var(--lp-band-coral)" },
  { id: "docs", text: "Docs", icon: "book", link: "/guide/", tint: "var(--lp-band-cream)" },
  { id: "publish", text: "Publish", icon: "upload", link: "/publish/", tint: "var(--lp-band-peach)" },
  { id: "surveys", text: "Surveys", icon: "chat", link: "/surveys/", tint: "var(--lp-band-coral)" },
];

// On the front page the marker follows the section being read; everywhere else it stays on the page's own tab.
const reading = ref("");
const lifted = ref(false);
const heroGone = ref(false);
const active = computed(() => (section.value === "home" && reading.value) || section.value);
const tint = computed(() => nav.find((n) => n.id === active.value)?.tint ?? "transparent");
const showGet = computed(() => section.value !== "home" || heroGone.value);

const tabs = ref<HTMLElement>();
const marker = ref({ x: 0, w: 0 });

function place() {
  const tab = tabs.value?.querySelector<HTMLElement>(`[data-tab="${active.value}"]`);
  marker.value = tab ? { x: tab.offsetLeft, w: tab.offsetWidth } : { x: marker.value.x, w: 0 };
}

let frame = 0;
function measure() {
  frame = 0;
  lifted.value = window.scrollY > 24;
  if (section.value !== "home") return;
  const get = document.getElementById("download");
  heroGone.value = !!get && get.getBoundingClientRect().bottom < 72;
  let found = "";
  for (const el of document.querySelectorAll<HTMLElement>("[data-section]")) {
    if (el.getBoundingClientRect().top < window.innerHeight * 0.45) found = el.dataset.section!;
  }
  reading.value = found;
}

function onScroll() {
  if (!frame) frame = requestAnimationFrame(measure);
}

let resized: ResizeObserver | undefined;

const menu = ref(false);
const account = ref(false);
const root = ref<HTMLElement>();

function outside(event: Event) {
  if (!root.value?.contains(event.target as Node)) menu.value = account.value = false;
}

function escape(event: KeyboardEvent) {
  if (event.key === "Escape") menu.value = account.value = false;
}

watch(
  () => route.path,
  () => {
    menu.value = account.value = false;
    reading.value = "";
    nextTick(measure);
  },
);
watch(active, () => nextTick(place));

onMounted(() => {
  loadSession();
  measure();
  resized = new ResizeObserver(place);
  resized.observe(tabs.value!);
  window.addEventListener("scroll", onScroll, { passive: true });
  document.addEventListener("pointerdown", outside);
  document.addEventListener("keydown", escape);
});

onBeforeUnmount(() => {
  resized?.disconnect();
  cancelAnimationFrame(frame);
  window.removeEventListener("scroll", onScroll);
  document.removeEventListener("pointerdown", outside);
  document.removeEventListener("keydown", escape);
});

async function leave() {
  account.value = false;
  await signOut().catch(() => {});
}
</script>

<template>
  <header ref="root" class="sw-bar" :class="{ 'is-lifted': lifted && section !== 'docs' }" :style="{ '--tint': tint }">
   <div class="sw-bar-in">
    <a class="sw-bar-brand" :href="to('/')" aria-label="Swofty Launcher home">
      <img :src="withBase('/logo.svg')" alt="" width="40" height="40" /><span>Swofty Launcher</span>
    </a>
    <nav ref="tabs" class="sw-bar-nav" :class="{ 'is-open': menu }" aria-label="Site">
      <a
        v-for="n in nav"
        :key="n.id"
        :data-tab="n.id"
        :href="to(n.link)"
        :style="{ '--tint': n.tint }"
        :class="{ 'is-on': n.id === active }"
        :aria-current="n.id === section ? 'page' : undefined"
        @click="menu = false"
      >
        <Icon :name="n.icon" />{{ n.text }}
      </a>
      <span class="sw-bar-marker" :style="{ transform: `translateX(${marker.x}px)`, width: `${marker.w}px` }" aria-hidden="true" />
      <ThemeSwitch />
    </nav>
    <div class="sw-bar-end">
      <ThemeSwitch />
      <a class="sw-btn sw-btn--go sw-bar-get" :class="{ 'is-in': showGet }" :tabindex="showGet ? undefined : -1" :aria-hidden="!showGet" :href="to('/#download')"><Icon name="download" /><span>Download</span></a>
      <div v-if="session.state === 'in' && me" class="sw-account">
        <button type="button" class="sw-account-btn" :aria-expanded="account" aria-label="Your account" @click="account = !account">
          <UserAvatar :user="me.user" :size="32" /><span>{{ me.user.name }}</span><Icon name="chevron" />
        </button>
        <div v-if="account" class="sw-pop">
          <a :href="`${to('/time-trial/')}?driver=${encodeURIComponent(me.user.id)}`" @click="account = false"><Icon name="timer" />My laps</a>
          <a :href="to('/publish/')" @click="account = false"><Icon name="upload" />My addons</a>
          <button type="button" @click="leave"><Icon name="arrow" />Sign out</button>
        </div>
      </div>
      <button v-else type="button" class="sw-btn" :class="{ 'is-waiting': session.state === 'loading' }" @click="askSignIn">Sign in</button>
      <button type="button" class="sw-icon-btn sw-bar-menu" :aria-expanded="menu" aria-label="Menu" @click="menu = !menu"><Icon :name="menu ? 'x' : 'menu'" /></button>
    </div>
   </div>
  </header>
  <SignIn />
</template>

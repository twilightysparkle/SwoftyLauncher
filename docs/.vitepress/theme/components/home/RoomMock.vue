<script setup lang="ts">
import { computed } from "vue";
import Icon from "../Icon.vue";
import { useLinks } from "../../links";
import { data } from "../../home.data";

const { asset } = useLinks();

const steps = [
  { text: "Join the room", done: true },
  { text: "Get the host's addons", done: true },
  { text: "Start F1 25", done: true },
  { text: "Race", done: false },
];

const players = [
  { name: "Ashton", color: "#d9a35b", tag: "Host", state: "Picking tracks", ready: true },
  { name: "Jordi", color: "#e07b6a", state: "Ready", ready: true },
  { name: "Lena", color: "#5fc48a", state: "Ready", ready: true },
  { name: "You", color: "#8b7cf6", tag: "You", state: "Ready", ready: true },
  { name: "Kenji", color: "#9ad35c", state: "Downloading 2 addons", ready: false, progress: 64 },
];

const addons = computed(() =>
  ["swofty.swofty-seasons-2010", "kizi.ai-tweaks", "kizi.ai-driver-behaviour", "swofty.f1-broadcast-overlay"]
    .map((id) => data.addons.picks[id])
    .filter(Boolean),
);

const chat = [
  { name: "Ashton", color: "#d9a35b", text: "Monza first, then Brands Hatch" },
  { name: "Lena", color: "#5fc48a", text: "wet or dry?" },
  { name: "Ashton", color: "#d9a35b", text: "dry, 50% race" },
];
</script>

<template>
  <div class="room" role="img" aria-label="A room in the launcher: five players, the host's addons, a progress strip and the room chat">
    <div class="room-main">
      <div class="room-head">
        <span>
          <b>Sunday league</b>
          <small>5 in the lobby · 5/10 players · Listed</small>
        </span>
        <span class="room-code"><Icon name="key" />F1-HVS7FZ</span>
      </div>

      <ol class="room-steps">
        <li v-for="s in steps" :key="s.text" :class="{ 'is-done': s.done }">
          <span class="room-step-dot"><Icon v-if="s.done" name="check" /></span>
          <span>{{ s.text }}</span>
        </li>
      </ol>

      <div class="room-addons">
        <span class="room-caps">Room addons</span>
        <span v-for="a in addons" :key="a.id" class="room-addon">
          <img :src="asset(a.icon)" alt="" loading="lazy" />{{ a.name }}
        </span>
      </div>

      <div class="room-players">
        <div v-for="p in players" :key="p.name" class="room-player">
          <span class="app-avatar" :style="{ '--c': p.color }">{{ p.name[0] }}</span>
          <b>{{ p.name }}</b>
          <small v-if="p.tag" class="room-tag">{{ p.tag }}</small>
          <span class="room-state" :class="{ 'is-ready': p.ready }">
            <span v-if="p.progress" class="room-bar"><i :style="{ width: `${p.progress}%` }" /></span>
            {{ p.state }}
          </span>
        </div>
      </div>
    </div>

    <aside class="room-chat">
      <div class="room-chat-head"><Icon name="chat" /><b>Room chat</b><small><i class="dot-on" />5 online</small></div>
      <div class="room-msgs">
        <p class="room-event">Kenji joined</p>
        <div v-for="(m, i) in chat" :key="i" class="room-msg">
          <span class="app-avatar" :style="{ '--c': m.color }">{{ m.name[0] }}</span>
          <span><b>{{ m.name }}</b>{{ m.text }}</span>
        </div>
      </div>
      <div class="room-compose">Message the room<Icon name="send" /></div>
    </aside>
  </div>
</template>

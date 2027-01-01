<script setup>
import { computed } from "vue";
import UserAvatar from "../../site/UserAvatar.vue";
import { Icon } from "../parts.js";
import { usePublish } from "../composables/context.js";
import { useMenu } from "../composables/useMenu.js";

const { account, acting, switchBlocked } = usePublish();
const { me } = account;
const { id, profiles, switching } = acting;
const { root, button, open, toggle, close, buttonKey, menuKey, escape, left } = useMenu();

const held = computed(() => switching.value || switchBlocked.value);
const current = computed(() => profiles.value.find((p) => p.id === id.value) ?? profiles.value[0]);

const kind = (p) => (p.kind === "group" ? "Publisher account" : "Your own profile");
function addons(p) {
  const count = p.id === id.value ? me.value.addons.length : p.addons;
  return count === 1 ? "1 addon" : `${count} addons`;
}

function choose(next) {
  if (held.value) return;
  close({ refocus: true });
  acting.switchTo(next);
}
</script>

<template>
  <div v-if="current" class="dash-acting">
    <span id="dash-acting-label" class="dash-side-label">Publishing as</span>
    <div ref="root" class="dash-acting-menu" @focusout="left" @keydown.esc="escape">
      <button
        ref="button"
        type="button"
        class="dash-acting-btn"
        aria-haspopup="menu"
        :aria-expanded="open"
        aria-labelledby="dash-acting-label dash-acting-name"
        @click="toggle"
        @keydown="buttonKey"
      >
        <UserAvatar :user="current" :size="40" />
        <span class="dash-acting-who">
          <span id="dash-acting-name" class="dash-acting-name">{{ current.name }}</span>
          <span class="dash-acting-note">{{ kind(current) }}</span>
        </span>
        <Icon name="chevron" />
      </button>
      <Transition name="dash-acting">
        <div v-if="open" class="dash-acting-pop" role="menu" aria-labelledby="dash-acting-label" @keydown="menuKey">
          <div class="dash-acting-list" role="none">
            <button
              v-for="p in profiles"
              :key="p.id"
              type="button"
              class="dash-acting-item"
              role="menuitemradio"
              tabindex="-1"
              :aria-checked="p.id === id"
              :aria-disabled="held || undefined"
              @click="choose(p.id)"
            >
              <UserAvatar :user="p" :size="36" />
              <span class="dash-acting-who">
                <span class="dash-acting-name">{{ p.name }}</span>
                <span class="dash-acting-note">{{ kind(p) }} · {{ addons(p) }}</span>
              </span>
              <Icon v-if="p.id === id" name="check" />
            </button>
          </div>
          <a class="dash-acting-item dash-acting-new" href="#new-publisher" role="menuitem" tabindex="-1" @click="close({ refocus: true })">
            <span class="dash-acting-plus"><Icon name="plus" /></span>
            <span class="dash-acting-name">Create a publisher</span>
          </a>
        </div>
      </Transition>
    </div>
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, watch } from "vue";
import SiteFooter from "../site/SiteFooter.vue";
import SiteHeader from "../site/SiteHeader.vue";
import Waves from "../site/Waves.vue";
import { session } from "../site/account";
import Invitations from "./Invitations.vue";
import ProfileSwitch from "./components/ProfileSwitch.vue";
import SideBar from "./components/SideBar.vue";
import UnsavedBar from "./components/UnsavedBar.vue";
import AddonView from "./views/AddonView.vue";
import AddonsView from "./views/AddonsView.vue";
import MembersView from "./views/MembersView.vue";
import NewPublisherView from "./views/NewPublisherView.vue";
import ModPacksView from "./views/ModPacksView.vue";
import NoRoleView from "./views/NoRoleView.vue";
import OverviewView from "./views/OverviewView.vue";
import ProfileView from "./views/ProfileView.vue";
import PublishView from "./views/PublishView.vue";
import SignedOutView from "./views/SignedOutView.vue";
import { useLinks } from "../links";
import { GAMES } from "./games.js";
import { ApiError, Icon } from "./parts.js";
import { useActingProfile } from "./composables/useActingProfile.js";
import { providePublish } from "./composables/context.js";
import { message, useRegistry } from "./composables/registry.js";
import { useAddonBrowsing } from "./composables/useAddonBrowsing.js";
import { useAddonProfile } from "./composables/useAddonProfile.js";
import { useAddonStore } from "./composables/useAddonStore.js";
import { useAttention } from "./composables/useAttention.js";
import { useAuthorCard } from "./composables/useAuthorCard.js";
import { useAvailability } from "./composables/useAvailability.js";
import { useCreatorHref } from "./composables/useCreatorHref.js";
import { useDescriptions } from "./composables/useDescriptions.js";
import { useGallery } from "./composables/useGallery.js";
import { useGame } from "./composables/useGame.js";
import { useHashRoute } from "./composables/useHashRoute.js";
import { useLeaveGuard } from "./composables/useLeaveGuard.js";
import { useLeftAddon } from "./composables/useLeftAddon.js";
import { useModPacks } from "./composables/useModPacks.js";
import { usePicture } from "./composables/usePicture.js";
import { useNavigationSync } from "./composables/useNavigationSync.js";
import { useProfileForm } from "./composables/useProfileForm.js";
import { useProfileTotals } from "./composables/useProfileTotals.js";
import { useSession } from "./composables/useSession.js";
import { useSubcategoryEdits } from "./composables/useSubcategoryEdits.js";
import { useUpload } from "./composables/useUpload.js";

const { asset } = useLinks();
const art = { f1_25: "/games/f1-25.png", overcooked_2: "/games/overcooked-2.png", f1_manager_24: "/games/f1-manager-2024.png" };

const { call, send } = useRegistry({
  onSignedOut: () => (account.state.value = "signed-out"),
  onNotMember: (path) => acting.refused(path),
});
const account = useSession();
const { state, offlineError, me, invitable, discordName, baseName } = account;
const acting = useActingProfile({ me, call, unsaved, reset: forgetProfile, reload: reloadProfile });
const game = useGame();
const { route } = useHashRoute();
const form = useProfileForm({ call, me, route, baseName, acting });
const card = useAuthorCard({ me, form, discordName, acting });
const totals = useProfileTotals({ call, me, game: game.game, acting });
const picture = usePicture({ call, me, acting });
const store = useAddonStore({ call, me, game: game.game });
const descriptions = useDescriptions({ call, store });
const availability = useAvailability({ call, store });
const subcategories = useSubcategoryEdits({ call, store });
const gallery = useGallery({ call, send, me, store });
const upload = useUpload({ call, send, me, game: game.game, store, acting });
const modPacks = useModPacks({ call, game: game.game, acting });
const browsing = useAddonBrowsing({ game: game.game, store, route });
const attention = useAttention({ store, form, acting });
const leftAddon = useLeftAddon({ route, me, store, totals, reloadMine, acting });
const creatorHref = useCreatorHref();
const addonProfile = useAddonProfile({ call, route, state, me, acting });
const { followHash } = useNavigationSync({ route, game: game.game, store, browsing, session: account, leftAddon, acting });

const switchBlocked = computed(
  () =>
    form.saving.value ||
    picture.busy.value ||
    upload.phase.value === "publishing" ||
    descriptions.busy() ||
    availability.busy() ||
    subcategories.busy() ||
    gallery.uploading(),
);

function unsaved() {
  return Boolean(
    form.dirty.value || upload.preview.value || descriptions.unsaved() || gallery.unsaved() || subcategories.unsaved(),
  );
}

function forgetProfile({ stay = false } = {}) {
  for (const part of [store, descriptions, availability, subcategories, gallery, upload, totals, picture, leftAddon]) part.clear();
  form.fill(null);
  card.avatarBroken.value = false;
  browsing.query.value = "";
  if (!stay && route.view === "addon") window.location.hash = "addons";
}

function fail(e) {
  me.value = null;
  if (e instanceof ApiError && e.status === 401) {
    state.value = "signed-out";
  } else {
    offlineError.value = message(e);
    state.value = "offline";
  }
}

async function reloadProfile() {
  try {
    const out = await acting.fetchMe();
    if (!out) return;
    me.value = out;
  } catch (e) {
    fail(e);
    return;
  }
  if (!me.value.publisher) return;
  form.fill(me.value.profile);
  loadMine();
}

const loadMine = () => Promise.all([store.load(), totals.load(), modPacks.reload()]);

async function load() {
  state.value = "loading";
  try {
    const out = await acting.fetchMe();
    if (!out) return;
    me.value = out;
  } catch (e) {
    fail(e);
    return;
  }
  state.value = "ready";
  if (!me.value.publisher) return;
  form.fill(me.value.profile);
  await loadMine();
}

async function reloadMine() {
  const before = acting.id.value;
  try {
    const out = await acting.fetchMe();
    if (!out) return;
    me.value = out;
  } catch {
    return;
  }
  if (acting.id.value !== before) {
    forgetProfile();
    form.fill(me.value.profile);
  }
  if (me.value.publisher) await loadMine();
}

function signedOut() {
  acting.abandon();
  me.value = null;
  store.clear();
  modPacks.clear();
  form.fill(null);
  totals.clear();
  upload.clear();
  state.value = "signed-out";
}

providePublish({
  call, route, game, account, form, card, totals, store, descriptions, availability, subcategories, gallery, upload,
  modPacks, browsing, attention, leftAddon, creatorHref, reloadMine, acting, picture, switchBlocked, addonProfile,
});

watch(game.game, () => totals.load());

useLeaveGuard({ form, upload, acting });

onMounted(() => {
  window.addEventListener("hashchange", followHash);
  load();
});

onBeforeUnmount(() => window.removeEventListener("hashchange", followHash));

watch(
  () => [session.state, session.me],
  ([now]) => {
    if (now === "out" && me.value) signedOut();
    else if (now === "in" && state.value === "signed-out") load();
  },
);

const gameState = game.game;
const { isGroup, notice, switching, name: actingName, id: actingId } = acting;
const profileAway = form.away;
</script>

<template>
  <div class="sw pub-page">
    <Waves />
    <SiteHeader />
    <main class="pub-main pub">
      <nav class="pub-games" aria-label="Game">
        <button v-for="g in GAMES" :key="g.id" type="button" :aria-pressed="g.id === gameState" @click="gameState = g.id">
          <img :src="asset(art[g.id])" alt="" width="28" height="28" />{{ g.name }}
        </button>
      </nav>
      <p v-if="state === 'loading'" class="pub-quiet pub-loading">Checking whether you're signed in...</p>

      <div v-else-if="state === 'offline'" class="custom-block danger pub-block">
        <p class="pub-line"><Icon name="alert" /><span>{{ offlineError }} Check your connection and try again.</span></p>
        <button type="button" class="pub-btn" @click="load">Try again</button>
      </div>

      <SignedOutView v-else-if="state === 'signed-out'" />

      <template v-else-if="me">

        <Invitations v-if="!me.publisher && invitable" :target="route.tab === 'invitations'" />

        <NoRoleView v-if="!me.publisher" />

        <div v-else class="dash">
          <SideBar>
            <ProfileSwitch />
          </SideBar>

          <div v-if="switching" class="dash-main">
            <p class="pub-quiet" role="status">Switching publisher...</p>
          </div>
          <div v-else :key="actingId" class="dash-main">
            <p v-if="notice" class="pub-ok" role="status">{{ notice }}</p>
            <OverviewView v-if="route.view === 'overview'" />
            <MembersView v-else-if="route.view === 'members' && isGroup" />
            <p v-else-if="route.view === 'members'" class="pub-quiet">Members belong to a publisher account. Choose one under Publishing as.</p>
            <NewPublisherView v-else-if="route.view === 'new-publisher'" />
            <AddonsView v-else-if="route.view === 'addons'" />
            <AddonView v-else-if="route.view === 'addon'" />
            <ModPacksView v-else-if="route.view === 'modpacks'" />
            <PublishView v-else-if="route.view === 'publish'" />
            <ProfileView v-else-if="route.view === 'profile'" />
          </div>
        </div>

        <UnsavedBar v-if="profileAway" />
      </template>
    </main>
    <SiteFooter />
  </div>
</template>

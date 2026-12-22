<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useData } from "vitepress";
import Icon from "../Icon.vue";
import DownloadButton from "../DownloadButton.vue";
import ScreenTour from "./ScreenTour.vue";
import RoomMock from "./RoomMock.vue";
import AddonWall from "./AddonWall.vue";
import GameVisual from "./GameVisual.vue";
import { useGame } from "../../games";
import { useLinks } from "../../links";
import { type Band, footBands, paths } from "../../waves";
import { data } from "../../home.data";
import { atLeast, short, whole } from "./format";

const { frontmatter: fm, theme } = useData();
const { to, asset, rel } = useLinks();
const { game } = useGame();

const repo = computed(() => theme.value.repo as string);
const hero = computed(() => fm.value.hero ?? {});
const year = new Date().getFullYear();

const heroBands: Band[] = [
  { color: "var(--lp-band-raspberry)", at: 70, amp: 24, waves: 1.05, phase: 0.9 },
  { color: "var(--lp-band-red)", at: 230, amp: 28, waves: 0.85, phase: 2.6 },
  { color: "var(--lp-band-coral)", at: 350, amp: 24, waves: 1.25, phase: 4.5 },
  { color: "var(--lp-band-peach)", at: 455, amp: 26, waves: 0.95, phase: 1.1 },
  { color: "var(--lp-band-cream)", at: 560, amp: 24, waves: 1.15, phase: 3.1 },
  { color: "var(--lp-band-dusk)", at: 690, amp: 30, waves: 0.8, phase: 5.4 },
  { color: "var(--lp-plum-top)", at: 760, amp: 22, waves: 1.1, phase: 0.4 },
];
const heroPaths = paths(heroBands, 1440, 900);
const footPaths = paths(footBands, 1440, 420);

const stats = computed(() => [
  { value: atLeast(data.players.day), label: "players a day", icon: "users" },
  { value: atLeast(data.players.month), label: "players in the last 30 days", icon: "globe" },
  { value: short(data.addons.downloads), label: "addon downloads", icon: "download" },
  { value: whole(data.addons.total), label: `addons from ${data.addons.creators} creators`, icon: "puzzle" },
  { value: atLeast(data.timeTrial.laps), label: "Time Trial laps on the boards", icon: "timer" },
]);

const trend = computed(() => {
  const days = data.players.trend;
  if (days.length < 2) return null;
  const max = Math.max(...days);
  const min = Math.min(...days) * 0.85;
  const pts = days.map((v, i) => [(i / (days.length - 1)) * 300, 56 - ((v - min) / (max - min || 1)) * 48]);
  const line = pts.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
  return { line, area: `${line} L300,60 L0,60 Z` };
});

const gameList = computed(() => fm.value.games?.list ?? []);

const online = ref(data.players.online);

onMounted(async () => {
  try {
    const res = await fetch("https://api.f1.swofty.net/v1/stats?range=24h");
    const total = res.ok ? (await res.json())?.online?.total : undefined;
    if (typeof total === "number" && total > 0) online.value = total;
  } catch {
    return;
  }
});

function text(s: string) {
  return s
    .replaceAll("{addons}", whole(data.addons.total))
    .replaceAll("{creators}", whole(data.addons.creators));
}
</script>

<template>
  <div class="lp hp">
    <a class="lp-skip" href="#hp-main">Skip to content</a>

    <nav class="lp-nav hp-nav" aria-label="Site">
      <a class="lp-btn lp-btn--ink" :href="to(game.landing)" aria-current="page"><Icon name="home" /><span>Home</span></a>
      <a class="lp-btn lp-btn--ink" :href="to(hero.docs)"><Icon name="book" /><span>Docs</span></a>
      <a class="lp-btn lp-btn--ink hp-nav-wide" href="#multiplayer"><Icon name="flag" /><span>Multiplayer</span></a>
      <a class="lp-btn lp-btn--ink hp-nav-wide" href="#games"><Icon name="pad" /><span>Games</span></a>
      <a class="lp-btn lp-btn--ink" href="https://publish.f1.swofty.net" aria-label="Publishing">
        <Icon name="upload" /><span class="lp-nav-label">Publishing</span>
      </a>
    </nav>

    <header class="hp-hero">
      <svg class="lp-waves" viewBox="0 0 1440 900" preserveAspectRatio="none" aria-hidden="true">
        <rect width="1440" height="900" fill="var(--lp-band-wine)" />
        <path v-for="p in heroPaths" :key="p.d" :d="p.d" :fill="p.color" />
      </svg>

      <div class="hp-hero-inner">
        <div class="lp-brand">
          <img class="lp-emblem" :src="asset('/logo.svg')" alt="" width="512" height="512" />
          <h1 class="lp-title">{{ hero.name }}</h1>
        </div>

        <p class="hp-tagline">
          <span>{{ hero.tagline }}</span>
          <span class="hp-games" role="list" aria-label="Games">
            <a
              v-for="g in gameList"
              :key="g.id"
              role="listitem"
              class="hp-game"
              :class="{ 'hp-game--soon': g.soon }"
              :href="`#game-${g.id}`"
            >
              <img :src="asset(g.art)" alt="" width="64" height="64" />
              <span>{{ g.name }}</span>
              <small v-if="g.soon">soon</small>
            </a>
          </span>
        </p>

        <p class="hp-lede" v-html="hero.text" />

        <div class="lp-actions">
          <DownloadButton v-bind="hero.download" />
          <a class="lp-btn lp-btn--ink lp-btn--big" :href="to(hero.docs)"><Icon name="book" /><span>Docs</span></a>
        </div>

        <p class="hp-live">
          <span><strong>{{ whole(online) }}</strong> players currently online</span>
          <span class="lp-dot" aria-hidden="true" />
          <span>Version {{ data.version }}</span>
          <span class="lp-dot" aria-hidden="true" />
          <a :href="to(hero.download.manual)">Installation guide</a>
        </p>
      </div>
    </header>

    <main id="hp-main" class="hp-main">
      <div class="lp-bokeh" aria-hidden="true" />
      <div class="lp-side lp-side--left" aria-hidden="true" />
      <div class="lp-side lp-side--right" aria-hidden="true" />

      <ScreenTour :scenes="fm.showcase" />

      <section class="hp-stats" aria-label="Swofty Launcher in numbers">
        <svg v-if="trend" class="hp-trend" viewBox="0 0 300 60" preserveAspectRatio="none" aria-hidden="true">
          <defs>
            <linearGradient id="hp-trend-fill" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stop-color="var(--lp-coral)" stop-opacity="0.35" />
              <stop offset="1" stop-color="var(--lp-coral)" stop-opacity="0" />
            </linearGradient>
          </defs>
          <path :d="trend.area" fill="url(#hp-trend-fill)" />
          <path :d="trend.line" fill="none" stroke="var(--lp-coral)" stroke-width="1.5" vector-effect="non-scaling-stroke" />
        </svg>
        <ul>
          <li v-for="s in stats" :key="s.label">
            <Icon :name="s.icon" />
            <strong>{{ s.value }}</strong>
            <span>{{ s.label }}</span>
          </li>
        </ul>
      </section>

      <section class="hp-steps" aria-label="How it works">
        <ol>
          <li v-for="(s, i) in fm.steps" :key="s.title">
            <span class="hp-step-n">{{ i + 1 }}</span>
            <span class="hp-step-icon"><Icon :name="s.icon" /></span>
            <h3>{{ s.title }}</h3>
            <p>{{ s.text }}</p>
          </li>
        </ol>
      </section>

      <section id="multiplayer" class="hp-section hp-mp" aria-labelledby="hp-mp-title">
        <div class="hp-mp-grid">
          <div class="hp-mp-copy">
            <p class="hp-eyebrow"><Icon name="flag" />{{ fm.multiplayer.eyebrow }}</p>
            <h2 id="hp-mp-title" class="hp-heading" v-html="fm.multiplayer.title" />
            <p class="hp-text">{{ fm.multiplayer.text }}</p>
            <ul class="hp-points">
              <li v-for="f in fm.multiplayer.features" :key="f.title">
                <span class="hp-point-icon"><Icon :name="f.icon" /></span>
                <div>
                  <h3>
                    <a v-if="f.link" :href="to(f.link)">{{ f.title }}</a>
                    <template v-else>{{ f.title }}</template>
                  </h3>
                  <p>{{ f.text }}</p>
                </div>
              </li>
            </ul>
          </div>
          <RoomMock />
        </div>

        <div class="hp-mp-others">
          <component
            :is="o.link ? 'a' : 'div'"
            v-for="o in fm.multiplayer.others"
            :key="o.game"
            class="hp-other"
            :href="o.link ? to(o.link) : undefined"
          >
            <img :src="asset(o.art)" alt="" width="96" height="96" loading="lazy" />
            <div>
              <p class="hp-other-game">
                {{ o.game }}<span v-if="o.soon" class="hp-soon">Coming soon</span>
              </p>
              <h3>{{ o.title }}</h3>
              <p>{{ o.text }}</p>
            </div>
            <Icon v-if="o.link" name="arrow" class="hp-other-go" />
          </component>
        </div>
        <p class="hp-note" v-html="fm.multiplayer.note" />
      </section>

      <AddonWall />

      <section id="games" class="hp-section hp-games-section" aria-labelledby="hp-games-title">
        <p class="hp-eyebrow hp-eyebrow--center"><Icon name="pad" />{{ fm.games.eyebrow }}</p>
        <h2 id="hp-games-title" class="hp-heading hp-heading--center" v-html="fm.games.title" />

        <article
          v-for="g in gameList"
          :id="`game-${g.id}`"
          :key="g.id"
          class="hp-chapter"
          :class="{ 'hp-chapter--soon': g.soon }"
        >
          <header class="hp-chapter-head">
            <img class="hp-chapter-art" :src="asset(g.art)" alt="" width="256" height="256" loading="lazy" />
            <div>
              <h3>
                {{ g.name }}
                <span class="hp-status" :class="{ 'hp-status--soon': g.soon }">{{ g.status }}</span>
              </h3>
              <p>{{ text(g.summary) }}</p>
            </div>
            <a v-if="g.docs" class="lp-game-link" :href="to(g.docs)">{{ g.docsText }} <Icon name="arrow" /></a>
          </header>
          <div class="hp-chapter-body">
            <ScreenTour
              v-if="g.shots"
              class="hp-showcase--inline"
              :scenes="g.shots"
              :label="`Screenshots of the ${g.name} DB Editor`"
              tabs="DB Editor sections"
              lazy
            />
            <GameVisual v-else :kind="g.visual" />
            <ul class="hp-feats">
              <li v-for="f in g.features" :key="f.title">
                <component :is="f.link ? 'a' : 'div'" class="hp-feat" :href="f.link ? to(f.link) : undefined">
                  <span class="hp-feat-icon"><Icon :name="f.icon" /></span>
                  <span class="hp-feat-text">
                    <strong>{{ f.title }}</strong>
                    <span>{{ text(f.text) }}</span>
                  </span>
                </component>
              </li>
            </ul>
          </div>
        </article>
      </section>

      <section class="hp-section hp-creators" aria-labelledby="hp-creators-title">
        <div class="hp-creators-copy">
          <p class="hp-eyebrow"><Icon name="code" />{{ fm.creators.eyebrow }}</p>
          <h2 id="hp-creators-title" class="hp-heading" v-html="fm.creators.title" />
          <p class="hp-text" v-html="fm.creators.text" />
          <ul class="hp-ticks">
            <li v-for="p in fm.creators.points" :key="p"><Icon name="check" />{{ p }}</li>
          </ul>
          <div class="hp-row">
            <a
              v-for="a in fm.creators.actions"
              :key="a.text"
              class="lp-btn"
              :class="a.style === 'solid' ? 'lp-btn--rose' : 'lp-btn--rose-line'"
              :href="to(a.link)"
              :rel="rel(a.link)"
            >
              <Icon :name="a.icon" /><span>{{ a.text }}</span>
            </a>
          </div>
        </div>
        <div class="lp-code hp-code">
          <div class="hp-code-bar" aria-hidden="true">
            <span /><span /><span />
            <em>my-addon/src/main.cpp</em>
          </div>
          <slot name="code" />
        </div>
      </section>

      <section class="hp-section hp-cta" aria-labelledby="hp-cta-title">
        <h2 id="hp-cta-title" class="hp-heading hp-heading--center" v-html="fm.cta.title" />
        <p class="hp-text">{{ fm.cta.text }}</p>
        <div class="lp-actions">
          <DownloadButton v-bind="hero.download" />
          <a class="lp-btn lp-btn--coral lp-btn--big" :href="to(hero.download.manual)"><Icon name="book" /><span>Installation guide</span></a>
        </div>
        <ul class="hp-platforms">
          <li v-for="p in fm.platforms" :key="p.text"><Icon :name="p.icon" /><span>{{ p.text }}</span></li>
        </ul>
      </section>
    </main>

    <footer class="lp-footer">
      <svg class="lp-waves" viewBox="0 0 1440 420" preserveAspectRatio="none" aria-hidden="true">
        <path v-for="p in footPaths" :key="p.d" :d="p.d" :fill="p.color" />
      </svg>
      <div class="lp-footer-inner">
        <div class="lp-linkrow">
          <a :href="to(game.docs)"><Icon name="book" /><span>Documentation</span></a>
          <span class="lp-dot" aria-hidden="true" />
          <a :href="repo" rel="noopener"><span class="vpi-social-github lp-gh" /><span>Source Code</span></a>
          <span class="lp-dot" aria-hidden="true" />
          <a :href="`${repo}/releases`" rel="noopener"><Icon name="tag" /><span>Releases</span></a>
          <span class="lp-dot" aria-hidden="true" />
          <a :href="to('/dmca')"><Icon name="scale" /><span>DMCA</span></a>
          <span class="lp-dot" aria-hidden="true" />
          <a :href="`${repo}/blob/main/LICENSE`" rel="noopener"><Icon name="scale" /><span>Licence</span></a>
        </div>
        <p>Released under the PolyForm Noncommercial 1.0.0 licence. The SDK and the addon template are MIT.</p>
        <p>Not affiliated with Codemasters, Electronic Arts, Team17, Ghost Town Games, Frontier Developments or Formula 1.</p>
        <p class="lp-credit">
          Styled after <a href="https://geode-sdk.org/" rel="noopener">Geode</a>. The docs reuse CSS from the
          <a href="https://github.com/geode-sdk/docs" rel="noopener">Geode docs</a> under the MIT licence; see
          <a :href="`${repo}/blob/main/THIRD_PARTY.md`" rel="noopener">THIRD_PARTY.md</a>.
        </p>
        <p>
          <a :href="to('/terms')">Terms of Service</a> and <a :href="to('/privacy')">Privacy Policy</a>
        </p>
        <p class="lp-copyright">&copy; {{ year }} Swofty</p>
      </div>
    </footer>
  </div>
</template>

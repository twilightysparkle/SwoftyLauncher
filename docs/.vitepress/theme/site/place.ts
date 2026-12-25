import { inject, onBeforeUnmount, onMounted, provide, reactive, ref, watch, type WatchSource } from "vue";
import { useRouter, withBase } from "vitepress";

// GitHub Pages serves one file per page, so the views inside a section (a board, an addon, a survey) live in the query.

export type Query = Record<string, string>;
type Next = Record<string, string | number | null | undefined>;

export interface Place {
  query: Query;
  link(query: Next): string;
  set(patch: Next): void;
  visit(query: Next): void;
}

export const PLACE = Symbol("place");
export const usePlace = () => inject<Place>(PLACE)!;

export function providePlace(path: string) {
  const router = useRouter();
  const base = withBase(path);
  const query = reactive<Query>({});
  const ready = ref(false);

  function sync() {
    if (location.pathname !== base) return;
    const next = Object.fromEntries(new URLSearchParams(location.search));
    for (const key of Object.keys(query)) if (!(key in next)) delete query[key];
    Object.assign(query, next);
  }

  const place: Place = {
    query,
    link(next) {
      const q = new URLSearchParams();
      for (const [k, v] of Object.entries(next)) if (v !== null && v !== undefined && v !== "") q.set(k, String(v));
      const s = q.toString();
      return base + (s ? `?${s}` : "");
    },
    set(patch) {
      history.replaceState(history.state ?? {}, "", place.link({ ...query, ...patch }));
      sync();
    },
    visit(next) {
      router.go(place.link(next));
    },
  };
  provide(PLACE, place);

  const before = router.onAfterRouteChange;
  onMounted(() => {
    router.onAfterRouteChange = async (href) => {
      await before?.(href);
      sync();
    };
    sync();
    ready.value = true;
  });
  onBeforeUnmount(() => (router.onAfterRouteChange = before));

  return { place, query, ready };
}

export function useLoad<T = any>(loader: () => Promise<T>, deps: WatchSource<any>) {
  const state = reactive({ loading: true, error: null as any, data: null as any });
  let ticket = 0;
  async function run() {
    const mine = ++ticket;
    state.loading = true;
    state.error = null;
    try {
      const data = await loader();
      if (mine === ticket) state.data = data;
    } catch (error) {
      if (mine !== ticket) return;
      state.error = error;
      state.data = null;
    } finally {
      if (mine === ticket) state.loading = false;
    }
  }
  watch(deps, run, { immediate: true });
  return Object.assign(state, { reload: run });
}

export const seg = encodeURIComponent;

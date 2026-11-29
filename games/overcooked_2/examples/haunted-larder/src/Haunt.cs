using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;
using Object = UnityEngine.Object;

namespace HauntedLarder
{
    internal sealed class Haunt : MonoBehaviour
    {
        internal const float First = 25f;
        internal const float Period = 40f;
        internal const float Warn = 2.5f;
        internal const float Dark = 9f;
        internal const float Fade = 1.5f;
        internal const float SwapLength = 1.6f;
        internal static readonly float[] SwapAt = { Warn + 1.2f, Warn + 4.6f };
        internal const float Darkness = 0.93f;

        private static Haunt live;

        private AddonContext ctx;
        private string levelId;
        private bool ready;
        private readonly List<GameObject> crates = new List<GameObject>();
        private readonly List<Cell> cells = new List<Cell>();
        private readonly List<float> floorY = new List<float>();
        private readonly List<Quaternion> rest = new List<Quaternion>();
        private readonly List<Swap> swaps = new List<Swap>();
        private int committed;
        private int spookedFor = -1;
        private Transform ghost;
        private Material ghostMat;
        private readonly List<Transform> candles = new List<Transform>();
        private readonly List<Transform> flames = new List<Transform>();
        private Banner banner;
        private Darkness dark;
        private float floor;

        private sealed class Swap
        {
            internal int A;
            internal int B;
            internal float Start;
            internal int Haunt;
        }

        internal static void Begin(AddonContext ctx, LevelInfo level)
        {
            End();
            GameObject go = new GameObject("SwoftyHauntedLarder");
            live = go.AddComponent<Haunt>();
            live.ctx = ctx;
            live.levelId = level.Id;
            ctx.Log.Info("haunting level " + level.Id + " (" + level.Name + ")");
        }

        internal static void End()
        {
            if (live != null)
            {
                Object.Destroy(live.gameObject);
                live = null;
            }
                    }

        private void OnDestroy()
        {
            if (dark != null)
            {
                dark.Dispose();
            }
            if (live == this)
            {
                live = null;
            }
        }

        private void Setup()
        {
            Type spawner = G.T("PickupItemSpawner");
            List<GameObject> stations = Stage.Stations();
            if (stations.Count == 0 || spawner == null)
            {
                return;
            }
            ctx.Log.Info("haunt: kitchen " + Describe.Survey());
            int skipped = 0;
            foreach (GameObject s in stations)
            {
                if (s.GetComponent(spawner) == null)
                {
                    continue;
                }
                if (!Kitchen.Movable(s))
                {
                    skipped++;
                    continue;
                }
                crates.Add(s);
                cells.Add(Kitchen.CellOfStation(s));
                floorY.Add(s.transform.position.y);
                rest.Add(s.transform.rotation);
            }
            Bounds b = Stage.StationBounds(stations);
            floor = b.min.y;
            ctx.Log.Info("haunt: " + crates.Count + " crates can move, " + skipped + " are baked into the scene; " + Describe.Cells(crates));
            PlanSwaps();
            string art = Path.Combine(ctx.Directory, "art");
            Texture2D atlas = Assets.Texture(Path.Combine(art, "atlas.png"));
            ghostMat = Assets.Clear(atlas, null, 0f);
            ghost = Glow.Prop("Ghost", Assets.Mesh(Path.Combine(art, "ghost.obj")), ghostMat, transform).transform;
            ghost.gameObject.SetActive(false);
            Material wax = Assets.Material(atlas);
            Material glow = Assets.Clear(atlas);
            Mesh candle = Assets.Mesh(Path.Combine(art, "candle.obj"));
            Mesh flame = Assets.Mesh(Path.Combine(art, "flame.obj"));
            Vector3 cell = Kitchen.CellSize;
            float inset = Mathf.Max(cell.x, 0.6f) * 0.6f;
            Vector3 lo = b.min + new Vector3(inset, 0f, inset);
            Vector3 hi = b.max - new Vector3(inset, 0f, inset);
            Vector3[] spots =
            {
                new Vector3(lo.x, 0f, lo.z), new Vector3(hi.x, 0f, lo.z), new Vector3(lo.x, 0f, hi.z), new Vector3(hi.x, 0f, hi.z),
                new Vector3((lo.x + hi.x) / 2f, 0f, hi.z), new Vector3((lo.x + hi.x) / 2f, 0f, lo.z),
            };
            for (int i = 0; i < spots.Length; i++)
            {
                Transform c = Glow.Prop("Candle " + i, candle, wax, transform).transform;
                c.position = new Vector3(spots[i].x, floor + 2.3f, spots[i].z);
                c.localScale = Vector3.one * 2.4f;
                Transform f = Glow.Prop("Flame", flame, glow, c).transform;
                f.localPosition = new Vector3(0f, 0.27f, 0f);
                candles.Add(c);
                flames.Add(f);
            }
            banner = new Banner(Assets.Texture(Path.Combine(art, "banner.png")));
            dark = new Darkness();
            ctx.Log.Info("haunt: ready, shaders " + glow.shader.name + ", " + Haunts() + " haunts with " + swaps.Count + " swaps in " + Kitchen.TimeLimit + " s");
            ready = true;
        }

        private int Haunts()
        {
            int n = 0;
            while (First + n * Period + Warn + Dark + Fade <= Kitchen.TimeLimit - 2f)
            {
                n++;
            }
            return n;
        }

        private void PlanSwaps()
        {
            List<int[]> pairs = Pairs(levelId, crates.Count, Kitchen.TimeLimit);
            foreach (int[] p in pairs)
            {
                swaps.Add(new Swap { A = p[1], B = p[2], Start = First + p[0] * Period + SwapAt[p[3]], Haunt = p[0] });
            }
        }

        internal static List<int[]> Pairs(string levelId, int n, float limit)
        {
            List<int[]> list = new List<int[]>();
            HashSet<int> last = new HashSet<int>();
            for (int k = 0; First + k * Period + Warn + Dark + Fade <= limit - 2f; k++)
            {
                Rng rng = new Rng(G.Hash(levelId + "/haunt " + k));
                int[] order = new int[n];
                HashSet<int> now = new HashSet<int>();
                for (int attempt = 0; attempt < 24; attempt++)
                {
                    for (int i = 0; i < n; i++)
                    {
                        order[i] = i;
                    }
                    for (int i = n - 1; i > 0; i--)
                    {
                        int j = rng.Next(i + 1);
                        int t = order[i];
                        order[i] = order[j];
                        order[j] = t;
                    }
                    now.Clear();
                    bool undoes = false;
                    for (int p = 0; p < SwapAt.Length && p * 2 + 1 < n; p++)
                    {
                        int key = PairKey(order[p * 2], order[p * 2 + 1]);
                        undoes |= last.Contains(key);
                        now.Add(key);
                    }
                    if (!undoes)
                    {
                        break;
                    }
                }
                for (int p = 0; p < SwapAt.Length && p * 2 + 1 < n; p++)
                {
                    list.Add(new[] { k, order[p * 2], order[p * 2 + 1], p });
                }
                last = new HashSet<int>(now);
            }
            return list;
        }

        private static int PairKey(int a, int b)
        {
            return a < b ? a * 1000 + b : b * 1000 + a;
        }

        internal static int HauntAt(float t, out float local)
        {
            local = 0f;
            if (t < First)
            {
                return -1;
            }
            int k = (int)((t - First) / Period);
            local = t - (First + k * Period);
            return local < Warn + Dark + Fade ? k : -1;
        }

        internal static float DarknessAt(float t)
        {
            float local;
            if (HauntAt(t, out local) < 0)
            {
                return 0f;
            }
            if (local < Warn)
            {
                float flicker = (float)(Math.Sin(t * 37.0) * Math.Sin(t * 13.3) + Math.Sin(t * 23.7) * 0.5);
                return Ease.Clamp01(flicker) * 0.45f * (local / Warn);
            }
            if (local < Warn + 0.35f)
            {
                return Darkness * (local - Warn) / 0.35f;
            }
            if (local < Warn + Dark)
            {
                return Darkness;
            }
            return Darkness * (1f - Ease.InOut((local - Warn - Dark) / Fade));
        }

        private void Update()
        {
            if (!ready)
            {
                if (Kitchen.Active && Time.frameCount % 15 == 0)
                {
                    try
                    {
                        Setup();
                    }
                    catch (Exception e)
                    {
                        ctx.Log.Error("haunt setup failed: " + e);
                        enabled = false;
                    }
                }
                return;
            }
            float t = Kitchen.RoundTime;
            MoveCrates(t);
            float local;
            int k = HauntAt(t, out local);
            if (k >= 0 && k != spookedFor && local < Warn)
            {
                spookedFor = k;
                ContentApi.PlayAnimation(ctx.Id + "/spooked", -1);
                ctx.Log.Info("haunt " + k + " at " + t.ToString("0.0") + " s");
            }
            dark.Lights.Clear();
            dark.Amount = DarknessAt(t);
            Ghost(t, k, local);
            Candles(t, k, local);
            foreach (Transform chef in Stage.Chefs())
            {
                dark.Lights.Add(new Darkness.Light(chef.position + Vector3.up * 0.6f, 2.3f));
            }
            if (ghost.gameObject.activeSelf)
            {
                dark.Lights.Add(new Darkness.Light(ghost.position, 1.5f));
            }
        }

        private void MoveCrates(float t)
        {
            while (committed < swaps.Count && t >= swaps[committed].Start + SwapLength)
            {
                Swap s = swaps[committed++];
                Cell a = cells[s.A];
                cells[s.A] = cells[s.B];
                cells[s.B] = a;
                Kitchen.TakeOffGrid(crates[s.A]);
                Kitchen.TakeOffGrid(crates[s.B]);
                Place(s.A, cells[s.A], 0f);
                Place(s.B, cells[s.B], 0f);
                Kitchen.PutOnGrid(crates[s.A]);
                Kitchen.PutOnGrid(crates[s.B]);
                ctx.Log.Info("haunt " + s.Haunt + ": swapped " + crates[s.A].name + " and " + crates[s.B].name + " (now " + cells[s.A] + " / " + cells[s.B] + ")");
            }
            if (committed < swaps.Count && t >= swaps[committed].Start)
            {
                Swap s = swaps[committed];
                float p = (t - s.Start) / SwapLength;
                Fly(s.A, cells[s.A], cells[s.B], p, 1f);
                Fly(s.B, cells[s.B], cells[s.A], p, -1f);
                Kitchen.TakeOffGrid(crates[s.A]);
                Kitchen.TakeOffGrid(crates[s.B]);
            }
        }

        private void Place(int i, Cell c, float spin)
        {
            Transform tr = crates[i].transform;
            tr.position = Kitchen.PosOf(c, floorY[i]);
            tr.rotation = Quaternion.Euler(0f, spin, 0f) * rest[i];
        }

        private void Fly(int i, Cell from, Cell to, float p, float side)
        {
            float e = Ease.InOut(p);
            Vector3 a = Kitchen.PosOf(from, floorY[i]);
            Vector3 b = Kitchen.PosOf(to, floorY[i]);
            Vector3 dir = b - a;
            Vector3 perp = new Vector3(-dir.z, 0f, dir.x).normalized;
            float arc = Mathf.Sin(Mathf.PI * e);
            Transform tr = crates[i].transform;
            tr.position = Vector3.Lerp(a, b, e) + Vector3.up * arc * 1.1f + perp * side * arc * 0.7f;
            tr.rotation = Quaternion.Euler(0f, 360f * e * side, 0f) * rest[i];
        }

        private void Ghost(float t, int k, float local)
        {
            if (k < 0)
            {
                ghost.gameObject.SetActive(false);
                return;
            }
            ghost.gameObject.SetActive(true);
            List<Vector3> stops = new List<Vector3>();
            List<float> times = new List<float>();
            Bounds b = Stage.StationBounds(crates);
            Rng rng = new Rng(G.Hash(levelId) ^ (k * 104729));
            bool fromLeft = rng.Next(2) == 0;
            stops.Add(new Vector3(fromLeft ? b.min.x - 3f : b.max.x + 3f, 0f, b.center.z + (rng.Value() - 0.5f) * b.size.z));
            times.Add(0f);
            foreach (Swap s in swaps)
            {
                if (s.Haunt != k)
                {
                    continue;
                }
                Vector3 mid = (crates[s.A].transform.position + crates[s.B].transform.position) * 0.5f;
                float st = s.Start - (First + k * Period);
                stops.Add(mid);
                times.Add(st - 0.6f);
                stops.Add(mid);
                times.Add(st + SwapLength);
            }
            stops.Add(new Vector3(fromLeft ? b.max.x + 3f : b.min.x - 3f, 0f, b.center.z));
            times.Add(Warn + Dark + Fade);
            int seg = 0;
            while (seg < times.Count - 2 && local > times[seg + 1])
            {
                seg++;
            }
            float span = Mathf.Max(0.01f, times[seg + 1] - times[seg]);
            float q = Ease.InOut((local - times[seg]) / span);
            Vector3 pos = Vector3.Lerp(stops[seg], stops[seg + 1], q);
            Vector3 heading = stops[seg + 1] - stops[seg];
            pos.y = floor + 1.7f + Mathf.Sin(t * 2.4f) * 0.15f;
            ghost.position = pos;
            if (heading.sqrMagnitude > 0.01f)
            {
                ghost.rotation = Quaternion.Slerp(ghost.rotation, Quaternion.LookRotation(new Vector3(heading.x, 0f, heading.z)), Time.deltaTime * 4f);
            }
            ghost.localScale = Vector3.one * (1f + Mathf.Sin(t * 3.1f) * 0.04f);
            float alpha = local < Warn ? local / Warn : (local > Warn + Dark ? 1f - (local - Warn - Dark) / Fade : 1f);
            ghostMat.color = new Color(0.92f, 1f, 0.95f, Mathf.Clamp01(alpha) * 0.85f);
        }

        private void Candles(float t, int k, float local)
        {
            bool lit = k < 0 || local < Warn || local > Warn + Dark + 0.4f;
            for (int i = 0; i < candles.Count; i++)
            {
                Transform c = candles[i];
                Vector3 p = c.position;
                p.y = floor + 2.3f + Mathf.Sin(t * 1.3f + i * 1.7f) * 0.12f;
                c.position = p;
                c.rotation = Quaternion.Euler(Mathf.Sin(t * 0.9f + i) * 6f, i * 40f, Mathf.Cos(t * 1.1f + i) * 6f);
                float flicker = 1f + Mathf.Sin(t * 19f + i * 3f) * 0.12f + Mathf.Sin(t * 31f + i) * 0.08f;
                if (k >= 0 && local < Warn)
                {
                    flicker *= Mathf.Abs(Mathf.Sin(t * 22f + i * 2f)) * 0.9f + 0.1f;
                }
                flames[i].gameObject.SetActive(lit);
                flames[i].localScale = new Vector3(1f, flicker, 1f);
                if (lit && dark.Amount > 0.01f)
                {
                    dark.Lights.Add(new Darkness.Light(flames[i].position, 1.1f * flicker));
                }
            }
        }

        private void OnGUI()
        {
            if (!ready)
            {
                return;
            }
            float local;
            int k = HauntAt(Kitchen.RoundTime, out local);
            if (k < 0)
            {
                return;
            }
            if (local < Warn + 0.6f)
            {
                float a = local < 0.3f ? local / 0.3f : (local > Warn ? 1f - (local - Warn) / 0.6f : 1f);
                banner.Draw("LIGHTS OUT!", a, new Color(1f, 0.92f, 0.62f));
            }
            else if (local > Warn + Dark - 0.2f)
            {
                float into = local - (Warn + Dark - 0.2f);
                float a = into < 0.3f ? into / 0.3f : 1f - Mathf.Clamp01((into - 1.2f) / 0.5f);
                banner.Draw("SOMETHING MOVED...", a, new Color(0.75f, 1f, 0.7f));
            }
        }
    }
}

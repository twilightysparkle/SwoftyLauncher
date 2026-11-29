using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;
using Object = UnityEngine.Object;

namespace CarouselCafe
{
    internal sealed class Carousel : MonoBehaviour
    {
        internal const float First = 15f;
        internal const float Period = 18f;
        internal const float Spin = 2.5f;
        internal const float Bell = 2f;
        private const float HubScale = 0.62f;
        private const float HorseScale = 0.95f;
        private const float HorseRing = 0.72f;
        private const float HorseHeight = 1.25f;

        private static Carousel live;

        private AddonContext ctx;
        private bool ready;
        private bool failed;
        private Vector3 pivot;
        private readonly List<GameObject> members = new List<GameObject>();
        private readonly List<Vector3> offsets = new List<Vector3>();
        private readonly List<Quaternion> rests = new List<Quaternion>();
        private int settled;
        private int dizzyFor = -1;
        private float lastAngle = float.NaN;
        private Transform hub;
        private Material bulbs;
        private readonly List<Transform> horses = new List<Transform>();
        private readonly List<Transform> balloons = new List<Transform>();
        private float floor;
        private Bounds kitchen;
        private Banner banner;

        internal static void Begin(AddonContext ctx, LevelInfo level)
        {
            End();
            GameObject go = new GameObject("SwoftyCarouselCafe");
            live = go.AddComponent<Carousel>();
            live.ctx = ctx;
            ctx.Log.Info("carousel for level " + level.Id + " (" + level.Name + ")");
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
            if (live == this)
            {
                live = null;
            }
        }

        internal static int Direction(int k)
        {
            return k % 4 == 3 ? -1 : 1;
        }

        internal static int Quarters(int turns)
        {
            int q = 0;
            for (int i = 0; i < turns; i++)
            {
                q += Direction(i);
            }
            return q;
        }

        internal static int Turns(float limit)
        {
            int n = 0;
            while (First + n * Period + Spin < limit - 1f)
            {
                n++;
            }
            return n;
        }

        internal static float AngleAt(float t, float limit, out int turn, out float local)
        {
            turn = -1;
            local = 0f;
            if (t < First)
            {
                return 0f;
            }
            int k = Math.Min((int)((t - First) / Period), Turns(limit) - 1);
            if (k < 0)
            {
                return 0f;
            }
            local = t - (First + k * Period);
            turn = k;
            if (local < Spin)
            {
                return 90f * (Quarters(k) + Direction(k) * Ease.InOut(local / Spin));
            }
            return 90f * Quarters(k + 1);
        }

        private void Setup()
        {
            List<GameObject> stations = Stage.Stations();
            if (stations.Count == 0)
            {
                return;
            }
            ctx.Log.Info("carousel: kitchen " + Describe.Survey());
            Dictionary<string, GameObject> at = new Dictionary<string, GameObject>();
            foreach (GameObject s in stations)
            {
                at[Kitchen.CellOfStation(s).ToString()] = s;
            }
            kitchen = Stage.StationBounds(stations);
            floor = kitchen.min.y;
            Cell best = new Cell();
            float bestDist = float.MaxValue;
            int islands = 0;
            foreach (GameObject s in stations)
            {
                Cell c = Kitchen.CellOfStation(s);
                bool full = true;
                for (int dz = -1; dz <= 1 && full; dz++)
                {
                    for (int dx = -1; dx <= 1 && full; dx++)
                    {
                        GameObject n;
                        full = at.TryGetValue(new Cell(c.X + dx, c.Z + dz).ToString(), out n) && Kitchen.Movable(n);
                    }
                }
                if (!full)
                {
                    continue;
                }
                islands++;
                float d = (s.transform.position - kitchen.center).sqrMagnitude;
                if (d < bestDist)
                {
                    bestDist = d;
                    best = c;
                }
            }
            if (islands == 0)
            {
                ctx.Log.Warn("carousel: no 3x3 island of placed stations in this kitchen; nothing turns");
                failed = true;
                return;
            }
            pivot = Kitchen.PosOf(best, floor);
            for (int dz = -1; dz <= 1; dz++)
            {
                for (int dx = -1; dx <= 1; dx++)
                {
                    GameObject m = at[new Cell(best.X + dx, best.Z + dz).ToString()];
                    members.Add(m);
                    Vector3 off = m.transform.position - pivot;
                    offsets.Add(off);
                    rests.Add(m.transform.rotation);
                }
            }
            ctx.Log.Info("carousel: hub at " + best + " of " + islands + " islands; ring " + Describe.Cells(members));
            string art = Path.Combine(ctx.Directory, "art");
            Texture2D atlas = Assets.Texture(Path.Combine(art, "atlas.png"));
            Material lit = Assets.Material(atlas);
            bulbs = Assets.Clear(atlas);
            GameObject centre = members[4];
            float top = floor + 1f;
            foreach (Renderer r in centre.GetComponentsInChildren<Renderer>())
            {
                top = Mathf.Max(top, r.bounds.max.y);
            }
            hub = Glow.Prop("Carousel Hub", Assets.Mesh(Path.Combine(art, "hub.obj")), lit, transform).transform;
            hub.position = new Vector3(pivot.x, top, pivot.z);
            hub.localScale = Vector3.one * HubScale;
            Glow.Prop("Bulbs", Assets.Mesh(Path.Combine(art, "bulbs.obj")), bulbs, hub);
            Mesh horse = Assets.Mesh(Path.Combine(art, "horse.obj"));
            string[] coats = { "#ffd6ec", "#cdeeff", "#fff1b3", "#d9f7d0" };
            for (int i = 0; i < 4; i++)
            {
                Transform h = Glow.Prop("Horse " + i, horse, Assets.Material(atlas, coats[i]), hub).transform;
                h.localScale = Vector3.one * HorseScale;
                horses.Add(h);
            }
            Mesh balloon = Assets.Mesh(Path.Combine(art, "balloon.obj"));
            string[] tints = { "#ff7eb6", "#5bc0ff", "#ffe066", "#b98cff" };
            for (int i = 0; i < 4; i++)
            {
                balloons.Add(Glow.Prop("Balloon " + i, balloon, Assets.Material(atlas, tints[i]), transform).transform);
            }
            banner = new Banner(Assets.Texture(Path.Combine(art, "banner.png")));
            ctx.Log.Info("carousel: ready, shaders " + bulbs.shader.name + ", " + Turns(Kitchen.TimeLimit) + " turns in " + Kitchen.TimeLimit + " s");
            ready = true;
        }

        private void Update()
        {
            if (!ready)
            {
                if (!failed && Kitchen.Active && Time.frameCount % 15 == 0)
                {
                    try
                    {
                        Setup();
                    }
                    catch (Exception e)
                    {
                        ctx.Log.Error("carousel setup failed: " + e);
                        failed = true;
                    }
                }
                return;
            }
            float t = Kitchen.RoundTime;
            int turn;
            float local;
            float angle = AngleAt(t, Kitchen.TimeLimit, out turn, out local);
            bool turning = turn >= 0 && local < Spin;
            if (angle != lastAngle)
            {
                lastAngle = angle;
                Quaternion q = Quaternion.Euler(0f, angle, 0f);
                for (int i = 0; i < members.Count; i++)
                {
                    if (members[i] == null)
                    {
                        continue;
                    }
                    members[i].transform.position = pivot + q * offsets[i];
                    members[i].transform.rotation = q * rests[i];
                    if (turning)
                    {
                        Kitchen.TakeOffGrid(members[i]);
                    }
                }
                hub.rotation = q;
            }
            int quarters = Mathf.RoundToInt(angle / 90f);
            if (!turning && quarters != settled)
            {
                Settle(quarters);
            }
            if (turning && turn != dizzyFor)
            {
                dizzyFor = turn;
                DizzyNearbyChefs();
                ctx.Log.Info("carousel: turn " + turn + " (" + (Direction(turn) > 0 ? "clockwise" : "anticlockwise") + ") at " + t.ToString("0.0") + " s");
            }
            Ambient(t, turn, local);
        }

        private void Settle(int quarters)
        {
            foreach (GameObject m in members)
            {
                if (m != null)
                {
                    Kitchen.TakeOffGrid(m);
                }
            }
            foreach (GameObject m in members)
            {
                if (m != null)
                {
                    Kitchen.PutOnGrid(m);
                }
            }
            settled = quarters;
            ctx.Log.Info("carousel: settled at " + quarters * 90 + " degrees; " + Describe.Cells(members));
        }

        private void DizzyNearbyChefs()
        {
            float reach = Mathf.Max(Kitchen.CellSize.x, 1f) * 2.6f;
            foreach (GameObject chef in ContentApi.Chefs)
            {
                Vector3 d = chef.transform.position - pivot;
                d.y = 0f;
                if (d.magnitude < reach)
                {
                    ContentApi.PlayAnimation(ctx.Id + "/dizzy", chef);
                }
            }
        }

        private void Ambient(float t, int turn, float local)
        {
            float next = First + (turn + 1) * Period;
            float toNext = turn < 0 ? First - t : next - t;
            bool ringing = toNext > 0f && toNext < Bell && turn + 1 < Turns(Kitchen.TimeLimit);
            bool turning = turn >= 0 && local < Spin;
            float glow;
            if (ringing)
            {
                glow = Mathf.Sin(t * 30f) > 0f ? 1f : 0.35f;
            }
            else if (turning)
            {
                glow = 0.75f + Mathf.Sin(t * 14f) * 0.25f;
            }
            else
            {
                glow = 0.6f + Mathf.Sin(t * 2f) * 0.15f;
            }
            bulbs.color = Color.Lerp(new Color(1f, 0.7f, 0.25f), new Color(1f, 1f, 0.85f), glow);
            float speed = turning ? 4f : 1.5f;
            for (int i = 0; i < horses.Count; i++)
            {
                float th = (i * 90f + 45f) * Mathf.Deg2Rad;
                float bob = Mathf.Sin(t * speed + i * 1.6f);
                horses[i].localPosition = new Vector3(Mathf.Cos(th) * HorseRing, HorseHeight + bob * 0.16f, Mathf.Sin(th) * HorseRing);
                horses[i].localRotation = Quaternion.Euler(0f, -135f - i * 90f, Mathf.Sin(t * speed + i * 1.6f + 0.8f) * 7f);
            }
            for (int i = 0; i < balloons.Count; i++)
            {
                float cycle = (t * 0.35f + i * 1.9f) % 6f;
                float x = Mathf.Lerp(kitchen.min.x, kitchen.max.x, (i + 0.5f) / balloons.Count) + Mathf.Sin(t * 0.7f + i) * 0.6f;
                balloons[i].position = new Vector3(x, floor + 0.5f + cycle * 1.2f, kitchen.max.z + 1.4f);
                balloons[i].rotation = Quaternion.Euler(Mathf.Sin(t + i) * 10f, 0f, Mathf.Cos(t * 0.8f + i) * 10f);
            }
        }

        private void OnGUI()
        {
            if (!ready)
            {
                return;
            }
            float t = Kitchen.RoundTime;
            int turn;
            float local;
            AngleAt(t, Kitchen.TimeLimit, out turn, out local);
            int next = turn + 1;
            float toNext = First + next * Period - t;
            if (next < Turns(Kitchen.TimeLimit) && toNext > 0f && toNext < Bell)
            {
                float into = Bell - toNext;
                float a = into < 0.25f ? into / 0.25f : 1f;
                banner.Draw(Direction(next) > 0 ? "HOLD ON!" : "REVERSE!", a, new Color(1f, 0.97f, 0.85f));
            }
            else if (turn >= 0 && local < Spin)
            {
                banner.Draw(Direction(turn) > 0 ? "HOLD ON!" : "REVERSE!", 1f - Mathf.Clamp01(local / Spin), new Color(1f, 0.97f, 0.85f));
            }
        }
    }
}

using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;
using Object = UnityEngine.Object;

namespace SkyWorks
{
    internal sealed class Weather
    {
        private const float Push = 2.1f;
        private const int Streaks = 28;
        private const int Drops = 140;

        internal readonly List<float> StrikeTimes;
        internal readonly List<Cell> StrikeCells = new List<Cell>();
        internal readonly List<GameObject> StrikeStations = new List<GameObject>();
        internal readonly List<float> GustTimes;
        internal Vector3 VaneTop;
        internal bool HasVane;

        private readonly Works works;
        private readonly float limit;
        private readonly Transform arrow;
        private readonly Transform cups;
        private readonly List<Sail> sails = new List<Sail>();
        private readonly Transform[] streaks = new Transform[Streaks];
        private readonly Material streakMat;
        private readonly Transform[] drops = new Transform[Drops];
        private readonly Material dropMat;
        private readonly Bounds deck;
        private readonly Gloom gloom;
        private readonly List<Transform> scorches = new List<Transform>();
        private readonly List<float> scorchAt = new List<float>();
        private readonly Material scorchMat;
        private readonly Material boltMat;
        private readonly Material boltCore;
        private GameObject bolt;
        private float boltUntil;
        private int lastGust = -1;
        private int lastStrike = -1;
        private int lastWarn = -1;
        private bool stormSaid;
        private float vaneYaw;
        private float cupSpin;

        internal Weather(Works works, Placed? vane, List<Placed> sailProps)
        {
            this.works = works;
            limit = Mathf.Max(60f, Kitchen.TimeLimit);
            GustTimes = Sky.Gusts(limit);
            StrikeTimes = Sky.Strikes(limit);
            if (vane.HasValue)
            {
                HasVane = true;
                Transform pole = vane.Value.Go.transform;
                Transform head = new GameObject("Vane head").transform;
                head.SetParent(pole, false);
                head.localPosition = new Vector3(0f, 1.78f, 0f);
                arrow = works.Part("Vane arrow", "vane-arrow", works.Opaque, head).transform;
                cups = works.Part("Vane cups", "vane-cups", works.Opaque, pole).transform;
                cups.localPosition = new Vector3(0f, 2.0f, 0f);
                VaneTop = pole.position + new Vector3(0f, 2.05f, 0f);
            }
            foreach (Placed p in sailProps)
            {
                sails.Add(new Sail(works, p.Go));
            }
            List<GameObject> all = new List<GameObject>(Kitchen.Stations);
            Bounds b = new Bounds(Vector3.zero, Vector3.zero);
            bool first = true;
            foreach (GameObject s in all)
            {
                if (!Works.IsCounter(s))
                {
                    continue;
                }
                if (first)
                {
                    b = new Bounds(s.transform.position, Vector3.zero);
                    first = false;
                }
                else
                {
                    b.Encapsulate(s.transform.position);
                }
            }
            deck = b;
            List<GameObject> targets = new List<GameObject>();
            foreach (GameObject s in all)
            {
                Cell c = Kitchen.CellOfStation(s);
                if (Works.IsCounter(s) && !works.Platforms.Contains(s) && Inside(c) && HasWalkableNeighbour(c))
                {
                    targets.Add(s);
                }
            }
            for (int i = 0; i < StrikeTimes.Count && targets.Count > 0; i++)
            {
                int pick = new Rng(works.Seed + 101 * (i + 1)).Next(targets.Count);
                StrikeStations.Add(targets[pick]);
                StrikeCells.Add(Kitchen.CellOfStation(targets[pick]));
            }
            streakMat = Assets.Clear(null, "#ffffff", 0f);
            for (int i = 0; i < Streaks; i++)
            {
                streaks[i] = Glow.Prop("Wind streak", works.Mesh("streak"), streakMat, null).transform;
                streaks[i].gameObject.SetActive(false);
            }
            dropMat = Assets.Clear(null, "#cfe0f2", 0f);
            for (int i = 0; i < Drops; i++)
            {
                drops[i] = Glow.Prop("Rain", works.Mesh("streak"), dropMat, null).transform;
                drops[i].gameObject.SetActive(false);
            }
            scorchMat = Assets.Clear(null, "#1a1410", 0.85f);
            boltMat = Assets.Clear(null, "#fff3a0", 0.7f);
            boltCore = Assets.Clear(null, "#ffffff", 1f);
            gloom = new Gloom(new Color(0.08f, 0.1f, 0.18f)) { Amount = 0f, Outside = 0f };
            works.Ctx.Log.Info("sky weather: gusts at " + Join(GustTimes) + "; storm from " + Sky.StormStart + " s; strikes at " + Join(StrikeTimes) + " on " + string.Join(" ", CellNames()));
        }

        private static string Join(List<float> list)
        {
            List<string> s = new List<string>();
            foreach (float f in list)
            {
                s.Add(f.ToString("0"));
            }
            return string.Join(",", s.ToArray());
        }

        private string[] CellNames()
        {
            List<string> s = new List<string>();
            foreach (Cell c in StrikeCells)
            {
                s.Add(c.ToString());
            }
            return s.ToArray();
        }

        private bool Inside(Cell c)
        {
            Vector3 p = Kitchen.PosOf(c, 0f);
            return p.x > deck.min.x - 0.1f && p.x < deck.max.x + 0.1f && p.z > deck.min.z - 0.1f && p.z < deck.max.z + 0.1f;
        }

        private static bool HasWalkableNeighbour(Cell c)
        {
            return Kitchen.Walkable(new Cell(c.X + 1, c.Z)) || Kitchen.Walkable(new Cell(c.X - 1, c.Z)) || Kitchen.Walkable(new Cell(c.X, c.Z + 1)) || Kitchen.Walkable(new Cell(c.X, c.Z - 1));
        }

        internal void Dispose()
        {
            if (gloom != null)
            {
                gloom.Dispose();
            }
            foreach (Transform t in streaks)
            {
                if (t != null)
                {
                    Object.Destroy(t.gameObject);
                }
            }
            foreach (Transform t in drops)
            {
                if (t != null)
                {
                    Object.Destroy(t.gameObject);
                }
            }
            foreach (Transform t in scorches)
            {
                if (t != null)
                {
                    Object.Destroy(t.gameObject);
                }
            }
            if (bolt != null)
            {
                Object.Destroy(bolt);
            }
        }

        internal int Direction(int gust)
        {
            return Sky.GustDir(gust, works.Seed);
        }

        internal void Update(float t)
        {
            int gi;
            float power = Sky.GustPower(t, out gi);
            int wi;
            float warn = Sky.GustWarning(t, out wi);
            int dir = Direction(gi >= 0 ? gi : 0);
            if (warn > 0f)
            {
                dir = Direction(wi);
                if (wi != lastWarn)
                {
                    lastWarn = wi;
                    works.Sound("UIScreenIn", "UITransitionIn");
                }
                works.Announce(dir > 0 ? "GUST! >>>" : "<<< GUST!", new Color(0.92f, 0.97f, 1f), Mathf.Min(1f, warn * 3f));
            }
            if (power > 0f && gi != lastGust)
            {
                lastGust = gi;
                foreach (GameObject chef in ContentApi.Chefs)
                {
                    if (chef != null && chef.activeInHierarchy)
                    {
                        ContentApi.PlayAnimation("swofty.sky-works/blown", chef);
                    }
                }
            }
            if (power > 0f)
            {
                Blow(dir * power);
            }
            float sailFill = Mathf.Max(power, warn * 0.6f);
            foreach (Sail s in sails)
            {
                s.Update(t, sailFill, dir);
            }
            UpdateVane(t, power, warn, dir);
            UpdateStreaks(t, Mathf.Max(power, warn * 0.35f), dir);
            float storm = Sky.Storm(t, limit);
            if (storm > 0.05f && !stormSaid)
            {
                stormSaid = true;
                works.Sound("TimerShake", "UIScreenOut");
            }
            if (storm > 0f && t < Sky.StormStart + Sky.StormFade + 3f)
            {
                works.Announce("STORM AHEAD!", new Color(0.8f, 0.86f, 1f), Mathf.Clamp01(storm * 4f) * Mathf.Clamp01((Sky.StormStart + Sky.StormFade + 3f - t) / 1.5f));
            }
            UpdateRain(t, storm, dir * (power + 0.25f));
            float flicker = 0f;
            for (int i = 0; i < StrikeTimes.Count && i < StrikeCells.Count; i++)
            {
                float d = t - StrikeTimes[i];
                if (d >= -Sky.Warning && d < 0f)
                {
                    works.Announce("LIGHTNING!", new Color(1f, 0.93f, 0.55f), Mathf.Clamp01((d + Sky.Warning) * 2f) * 0.9f);
                }
                if (d >= 0f && d < 0.6f)
                {
                    flicker = Mathf.Max(flicker, d < 0.08f || (d > 0.18f && d < 0.26f) ? 1f : 0.3f);
                }
                if (d >= 0f && i > lastStrike)
                {
                    lastStrike = i;
                    if (d < 1f)
                    {
                        Strike(i);
                    }
                }
            }
            gloom.Amount = Mathf.Clamp01(0.55f * storm * (1f - flicker));
            gloom.Outside = gloom.Amount;
            if (flicker > 0f)
            {
                works.Flash(flicker * 0.8f);
            }
            if (bolt != null && Time.time > boltUntil)
            {
                Object.Destroy(bolt);
                bolt = null;
            }
            for (int i = 0; i < scorches.Count; i++)
            {
                float age = t - scorchAt[i];
                if (scorches[i] != null)
                {
                    scorches[i].localScale = new Vector3(1f, 1f, 1f) * Mathf.Lerp(1f, 0.6f, age / 12f);
                    if (age > 12f)
                    {
                        Object.Destroy(scorches[i].gameObject);
                        scorches[i] = null;
                    }
                }
            }
        }

        private void Blow(float signed)
        {
            Vector3 wind = new Vector3(signed * Push, 0f, 0f);
            float dt = Mathf.Min(Time.deltaTime, 0.05f);
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef == null || !chef.activeInHierarchy || !Kitchen.IsLocal(chef))
                {
                    continue;
                }
                Rigidbody rb = chef.GetComponent<Rigidbody>();
                Vector3 p = rb != null ? rb.position : chef.transform.position;
                Vector3 step = wind * dt;
                Vector3 ahead = p + step + new Vector3(Mathf.Sign(signed) * 0.42f, 0f, 0f);
                if (!Kitchen.Walkable(Kitchen.CellOf(ahead)) && Kitchen.CellOf(ahead) != Kitchen.CellOf(p))
                {
                    continue;
                }
                if (rb != null)
                {
                    rb.position = p + step;
                }
                chef.transform.position = p + step;
            }
        }

        private void UpdateVane(float t, float power, float warn, int dir)
        {
            if (arrow == null)
            {
                return;
            }
            float target = dir > 0 ? 90f : -90f;
            float calm = Mathf.Sin(t * 0.4f) * 25f;
            float want = Mathf.Lerp(calm, target, Mathf.Max(power, warn));
            vaneYaw = Mathf.LerpAngle(vaneYaw, want, Time.deltaTime * 3f);
            arrow.parent.localRotation = Quaternion.Euler(0f, vaneYaw + Mathf.Sin(t * 9f) * 4f * power, 0f);
            cupSpin += Time.deltaTime * (60f + 900f * Mathf.Max(power, warn * 0.5f));
            cups.localRotation = Quaternion.Euler(0f, cupSpin, 0f);
        }

        private void UpdateStreaks(float t, float strength, int dir)
        {
            Color c = new Color(1f, 1f, 1f, 0.5f * strength);
            streakMat.color = c;
            for (int i = 0; i < Streaks; i++)
            {
                Transform s = streaks[i];
                bool on = strength > 0.02f;
                if (s.gameObject.activeSelf != on)
                {
                    s.gameObject.SetActive(on);
                }
                if (!on)
                {
                    continue;
                }
                float speed = 9f + (i % 5) * 1.5f;
                float span = deck.size.x + 8f;
                float along = Mathf.Repeat(t * speed + i * 7.31f, span) - span / 2f;
                float z = deck.min.z - 1f + Mathf.Repeat(i * 0.618f, 1f) * (deck.size.z + 2f);
                float y = 0.5f + Mathf.Repeat(i * 0.37f, 1f) * 2.2f;
                s.position = new Vector3(deck.center.x + along * dir, y, z);
                s.rotation = Quaternion.Euler(0f, 90f, 0f);
                s.localScale = new Vector3(1f, 1f, 0.8f + strength * 1.6f);
            }
        }

        private void UpdateRain(float t, float storm, float slant)
        {
            dropMat.color = new Color(0.82f, 0.88f, 0.96f, 0.45f * storm);
            for (int i = 0; i < Drops; i++)
            {
                Transform d = drops[i];
                bool on = storm > 0.02f;
                if (d.gameObject.activeSelf != on)
                {
                    d.gameObject.SetActive(on);
                }
                if (!on)
                {
                    continue;
                }
                float fall = Mathf.Repeat(t * 11f + i * 0.913f, 9f);
                float x = deck.min.x - 3f + Mathf.Repeat(i * 0.7548f, 1f) * (deck.size.x + 6f);
                float z = deck.min.z - 3f + Mathf.Repeat(i * 0.5698f, 1f) * (deck.size.z + 6f);
                d.position = new Vector3(x + slant * fall * 0.35f, 8f - fall, z);
                d.rotation = Quaternion.Euler(90f - slant * 12f, 0f, 0f) * Quaternion.Euler(0f, 0f, 0f);
                d.localScale = new Vector3(0.6f, 1f, 0.5f);
            }
        }

        private void Strike(int i)
        {
            GameObject station = StrikeStations[i];
            Cell cell = StrikeCells[i];
            float top = station != null ? Works.TopOf(station) : 1f;
            Vector3 hit = Kitchen.PosOf(cell, top);
            works.Sound("TimerShake", "UIScreenOut");
            works.Flash(1f);
            MakeBolt(hit, i);
            Transform scorch = Glow.Prop("Scorch", works.Mesh("scorch"), scorchMat, null).transform;
            scorch.position = hit + new Vector3(0f, 0.07f, 0f);
            scorches.Add(scorch);
            scorchAt.Add(Kitchen.RoundTime);
            int pushed = 0;
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef == null || !chef.activeInHierarchy)
                {
                    continue;
                }
                Vector3 away = chef.transform.position - hit;
                away.y = 0f;
                if (away.magnitude > 1.75f)
                {
                    continue;
                }
                ContentApi.PlayAnimation("swofty.sky-works/zapped", chef);
                Vector3 dirAway = away.sqrMagnitude < 0.01f ? Vector3.back : away.normalized;
                if (Kitchen.Shove(chef, dirAway * 7f, 0.35f))
                {
                    pushed++;
                }
            }
            string zapped = "-";
            if (Kitchen.IsHost && station != null)
            {
                GameObject item = Kitchen.ItemOn(station);
                if (item != null)
                {
                    zapped = item.name;
                    Kitchen.TakeAway(item);
                }
            }
            works.Ctx.Log.Info("lightning " + i + " struck " + cell + " at " + Kitchen.RoundTime.ToString("0.0") + ": zapped " + zapped + ", pushed " + pushed + " chef(s)");
        }

        private void MakeBolt(Vector3 hit, int index)
        {
            if (bolt != null)
            {
                Object.Destroy(bolt);
            }
            Rng rng = new Rng(works.Seed + 977 * (index + 1));
            List<Vector3> pts = new List<Vector3>();
            Vector3 sky = hit + new Vector3((rng.Value() - 0.5f) * 3f, 16f, 2f + rng.Value() * 2f);
            int n = 14;
            for (int k = 0; k <= n; k++)
            {
                float f = k / (float)n;
                Vector3 p = Vector3.Lerp(sky, hit, f);
                if (k > 0 && k < n)
                {
                    p += new Vector3((rng.Value() - 0.5f) * 0.9f, 0f, (rng.Value() - 0.5f) * 0.4f);
                }
                pts.Add(p);
            }
            bolt = new GameObject("Lightning");
            Camera cam = Kitchen.Camera;
            Vector3 view = cam != null ? cam.transform.forward : Vector3.forward;
            AddStrip(bolt.transform, pts, 0.5f, boltMat, view);
            AddStrip(bolt.transform, pts, 0.16f, boltCore, view);
            boltUntil = Time.time + 0.35f;
        }

        private static void AddStrip(Transform parent, List<Vector3> pts, float width, Material mat, Vector3 view)
        {
            List<Vector3> verts = new List<Vector3>();
            List<int> tris = new List<int>();
            for (int k = 0; k < pts.Count; k++)
            {
                Vector3 along = k < pts.Count - 1 ? pts[k + 1] - pts[k] : pts[k] - pts[k - 1];
                Vector3 side = Vector3.Cross(along, view).normalized * width * 0.5f;
                verts.Add(pts[k] - side);
                verts.Add(pts[k] + side);
                if (k > 0)
                {
                    int a = (k - 1) * 2;
                    tris.AddRange(new[] { a, a + 1, a + 3, a, a + 3, a + 2, a, a + 3, a + 1, a, a + 2, a + 3 });
                }
            }
            Mesh m = new Mesh();
            m.vertices = verts.ToArray();
            m.triangles = tris.ToArray();
            m.RecalculateNormals();
            m.RecalculateBounds();
            Glow.Prop("Bolt", m, mat, parent);
        }

        private sealed class Sail
        {
            private const int Cols = 8;
            private const int Rows = 7;
            private readonly Mesh mesh;
            private readonly Vector3[] rest;
            private readonly Vector3[] now;
            private readonly Transform root;
            private float fill;

            internal Sail(Works works, GameObject mast)
            {
                root = new GameObject("Sail").transform;
                root.SetParent(mast.transform, false);
                root.localPosition = new Vector3(0.1f, 1.2f, 0.16f);
                mesh = new Mesh();
                rest = new Vector3[(Cols + 1) * (Rows + 1)];
                Vector2[] uv = new Vector2[rest.Length];
                List<int> tris = new List<int>();
                float w = 2.0f;
                float h = 1.95f;
                for (int r = 0; r <= Rows; r++)
                {
                    for (int c = 0; c <= Cols; c++)
                    {
                        int i = r * (Cols + 1) + c;
                        float fx = c / (float)Cols;
                        float fy = r / (float)Rows;
                        float inset = 0.06f * Mathf.Sin(fy * Mathf.PI);
                        rest[i] = new Vector3(inset + fx * (w - 2f * inset), fy * h, 0f);
                        uv[i] = new Vector2(0.5f + fx * 0.25f, 0.5f + fy * 0.25f);
                        if (r < Rows && c < Cols)
                        {
                            int a = i;
                            int b = i + 1;
                            int d = i + Cols + 1;
                            int e = d + 1;
                            tris.AddRange(new[] { a, d, b, b, d, e });
                        }
                    }
                }
                now = (Vector3[])rest.Clone();
                mesh.vertices = now;
                mesh.uv = uv;
                mesh.triangles = tris.ToArray();
                mesh.RecalculateNormals();
                mesh.RecalculateBounds();
                Glow.Prop("Sail canvas", mesh, works.Opaque, root);
            }

            internal void Update(float t, float target, int dir)
            {
                fill = Mathf.Lerp(fill, target, Time.deltaTime * 4f);
                float puff = 0.12f + 0.55f * fill;
                for (int i = 0; i < rest.Length; i++)
                {
                    Vector3 p = rest[i];
                    float fx = p.x / 2f;
                    float fy = p.y / 1.95f;
                    float belly = Mathf.Sin(fx * Mathf.PI) * Mathf.Sin(Mathf.Clamp01(fy * 0.9f + 0.1f) * Mathf.PI);
                    float flutter = Mathf.Sin(t * (3f + 6f * fill) + fx * 5f + fy * 3f) * 0.04f * (0.3f + fill);
                    now[i] = new Vector3(p.x, p.y, -(belly * puff + flutter * belly));
                }
                mesh.vertices = now;
                mesh.RecalculateNormals();
                root.localRotation = Quaternion.Euler(0f, dir * 8f * fill, 0f);
            }
        }
    }
}

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;
using Object = UnityEngine.Object;

namespace DungeonWorks
{
    internal sealed class Rat
    {
        private const int MaxSteps = 7;
        private const float ShooReach = 1.7f;
        private const float Scale = 2.2f;
        private const float Peek = 2.0f;
        internal const float Gutter = 0.44f;
        private const float Mouth = 0.64f;
        private const float Lead = 1.0f;

        private static readonly string[] NotTargets = { "Bin", "plate_return", "PlateReturn", "Washing", "Drying", "plate_station", "ThePass" };

        private readonly Works works;
        private readonly int index;
        private readonly Cell hole;
        private readonly Vector3 top;
        private readonly Vector3 inside;
        private readonly Vector3 front;
        private readonly Cell step;
        private readonly Vector3 across;
        private readonly List<Target> targets = new List<Target>();
        private readonly Dictionary<Cell, bool> floorCells = new Dictionary<Cell, bool>();
        private readonly Rig rig;
        private readonly Transform mouth;
        private readonly HashSet<GameObject> scared = new HashSet<GameObject>();
        private GameObject snapshot;
        private GameObject snapshotOf;
        private int trip = -1;
        private Target target;
        private RatPose pose = RatPose.Hidden;
        private int emergedFor = -1;
        private readonly Transform[] eyes = new Transform[2];
        private readonly Material eyeMat;
        private GloomLight spot;
        private int stoleFor = -1;
        private int shooedFor = -1;
        internal List<Gate> Gates;

        private sealed class Target
        {
            internal Cell Cell;
            internal GameObject Station;
            internal Route Route;
        }

        internal Rat(Works works, GameObject go, Cell cell, int index, Dictionary<Cell, Kind> props)
        {
            this.works = works;
            this.index = index;
            hole = cell;
            Transform t = go.transform;
            front = -Flat(t.forward);
            inside = Kitchen.PosOf(cell, t.position.y);
            top = inside + front * Mouth;
            Vector3 right = t.right;
            step = Mathf.Abs(right.x) >= Mathf.Abs(right.z) ? new Cell(right.x >= 0f ? 1 : -1, 0) : new Cell(0, right.z >= 0f ? 1 : -1);
            across = new Vector3(-step.Z, 0f, step.X);
            float floorY = t.position.y;
            List<int> offsets = Lane.Steps(MaxSteps, o => Kind(Along(o), props, floorY));
            foreach (int o in offsets)
            {
                Cell c = Along(o);
                targets.Add(new Target { Cell = c, Station = Kitchen.Occupant(c), Route = Path(o, props, floorY) });
            }
            Cell ahead = new Cell(Mathf.RoundToInt(front.x), Mathf.RoundToInt(front.z));
            for (int o = -1; o <= 1; o++)
            {
                Cell c = Along(o);
                Cell f = new Cell(c.X + ahead.X, c.Z + ahead.Z);
                if (Kitchen.Walkable(f))
                {
                    floorCells[f] = true;
                }
            }
            rig = Build(works);
            mouth = rig["mouth"];
            rig.Root.SetActive(false);
            eyeMat = new Material(works.Fx);
            for (int i = 0; i < 2; i++)
            {
                eyes[i] = Glow.Prop("Rat eye", works.Mesh("eye"), eyeMat, works.transform).transform;
                eyes[i].gameObject.SetActive(false);
            }
            if (works.Gloom != null)
            {
                spot = works.Gloom.Light(rig.Root.transform, 2.0f, 0f);
                spot.Warmth = new Color(1f, 0.75f, 0.45f, 0.12f);
            }
            StringBuilder sb = new StringBuilder();
            foreach (Target tg in targets)
            {
                sb.Append(' ').Append(tg.Cell).Append('=').Append(tg.Station == null ? "?" : tg.Station.name).Append(" (").Append(tg.Route.Length.ToString("0.0", CultureInfo.InvariantCulture)).Append(" m)");
            }
            works.Ctx.Log.Info("rat " + index + " at " + cell + " runs along " + step + " to " + targets.Count + " counter(s):" + sb);
        }

        private static Vector3 Flat(Vector3 v)
        {
            if (Mathf.Abs(v.x) >= Mathf.Abs(v.z))
            {
                return new Vector3(Mathf.Sign(v.x), 0f, 0f);
            }
            return new Vector3(0f, 0f, Mathf.Sign(v.z));
        }

        private Cell Along(int o)
        {
            return new Cell(hole.X + step.X * o, hole.Z + step.Z * o);
        }

        private static float StationTop(GameObject station, float floorY)
        {
            foreach (Transform c in station.GetComponentsInChildren<Transform>())
            {
                if (c.name == "AttachPoint")
                {
                    return c.position.y;
                }
            }
            return floorY + 0.5f;
        }

        private int Kind(Cell c, Dictionary<Cell, Kind> props, float floorY)
        {
            Kind k;
            if (props.TryGetValue(c, out k))
            {
                if (k == DungeonWorks.Kind.Gate || k == DungeonWorks.Kind.Rails)
                {
                    floorCells[c] = k == DungeonWorks.Kind.Gate;
                    return 1;
                }
                if (k == DungeonWorks.Kind.Bars)
                {
                    return 1;
                }
                return 0;
            }
            GameObject station = Kitchen.Occupant(c);
            if (station != null)
            {
                return Targetable(station) ? 2 : 1;
            }
            if (Kitchen.Walkable(c))
            {
                floorCells[c] = true;
                return 1;
            }
            return 0;
        }

        private static bool Targetable(GameObject station)
        {
            if (station.GetComponent("ClientAttachStation") == null || station.GetComponent("CookingStation") != null || station.GetComponent("PickupItemSpawner") != null)
            {
                return false;
            }
            foreach (string n in NotTargets)
            {
                if (station.name.IndexOf(n, StringComparison.OrdinalIgnoreCase) >= 0)
                {
                    return false;
                }
            }
            return true;
        }

        private float Height(Cell c, Dictionary<Cell, Kind> props, float floorY)
        {
            Kind k;
            if (props.TryGetValue(c, out k) && k == DungeonWorks.Kind.Bars)
            {
                return floorY + Gutter;
            }
            if (props.ContainsKey(c) || floorCells.ContainsKey(c))
            {
                return floorY;
            }
            GameObject station = Kitchen.Occupant(c);
            return station == null ? floorY : StationTop(station, floorY);
        }

        private Route Path(int offset, Dictionary<Cell, Kind> props, float floorY)
        {
            int sign = offset > 0 ? 1 : -1;
            Vector3 dir = new Vector3(step.X * sign, 0f, step.Z * sign);
            float cell = Mathf.Abs(step.X) > 0 ? Kitchen.CellSize.x : Kitchen.CellSize.z;
            Route r = new Route(top);
            r.To(Kitchen.PosOf(Along(sign), floorY) + front * Mouth);
            float last = top.y;
            for (int k = 1; k <= Math.Abs(offset); k++)
            {
                Cell c = Along(k * sign);
                float h = Height(c, props, floorY);
                Vector3 centre = Kitchen.PosOf(c, h);
                bool final = k == Math.Abs(offset);
                Vector3 to = final ? centre - dir * cell * 0.3f : centre;
                if (Mathf.Abs(h - last) > 0.05f)
                {
                    Vector3 edge = Kitchen.PosOf(c, last) - dir * cell * 0.45f;
                    r.To(edge);
                    r.Hop(final ? to : centre - dir * cell * 0.1f, 0.22f);
                    if (!final)
                    {
                        r.To(centre);
                    }
                }
                else
                {
                    r.To(to);
                }
                last = h;
            }
            return r;
        }

        private static Rig Build(Works works)
        {
            Material m = works.Opaque;
            Rig rig = Rig.Create("Dungeon rat", works.transform);
            rig.Part("body", works.Mesh("rat-body"), m, null, new Vector3(0f, 0.2f, 0f));
            rig.Part("head", works.Mesh("rat-head"), m, "body", new Vector3(0f, 0.04f, 0.15f));
            rig.Part("ear-l", works.Mesh("rat-ear"), m, "head", new Vector3(-0.055f, 0.065f, 0.03f), new Vector3(0f, -20f, 15f));
            rig.Part("ear-r", works.Mesh("rat-ear"), m, "head", new Vector3(0.055f, 0.065f, 0.03f), new Vector3(0f, 20f, -15f));
            rig.Part("leg-fl", works.Mesh("rat-leg"), m, "body", new Vector3(-0.07f, -0.07f, 0.1f));
            rig.Part("leg-fr", works.Mesh("rat-leg"), m, "body", new Vector3(0.07f, -0.07f, 0.1f));
            rig.Part("leg-bl", works.Mesh("rat-leg"), m, "body", new Vector3(-0.075f, -0.07f, -0.1f));
            rig.Part("leg-br", works.Mesh("rat-leg"), m, "body", new Vector3(0.075f, -0.07f, -0.1f));
            rig.Part("tail-1", works.Mesh("rat-tail-1"), m, "body", new Vector3(0f, -0.02f, -0.16f), new Vector3(-12f, 0f, 0f));
            rig.Part("tail-2", works.Mesh("rat-tail-2"), m, "tail-1", new Vector3(0f, 0f, -0.17f), new Vector3(8f, 0f, 0f));
            rig.Part("tail-3", works.Mesh("rat-tail-3"), m, "tail-2", new Vector3(0f, 0f, -0.16f), new Vector3(10f, 0f, 0f));
            rig.Part("mouth", new GameObject(), "head", new Vector3(0f, -0.035f, 0.2f));
            rig.Root.transform.localScale = Vector3.one * Scale;

            rig.Clip("idle", 1.6f)
                .Swing("body", AnimationChannel.ScaleY, 0.03f, 0f, 2f)
                .Swing("head", AnimationChannel.Yaw, 12f, 0f, 1f)
                .Swing("ear-l", AnimationChannel.Roll, 8f, 0f, 2f)
                .Swing("ear-r", AnimationChannel.Roll, -8f, 0f, 2f)
                .Swing("tail-1", AnimationChannel.Yaw, 14f, 0f, 1f)
                .Swing("tail-2", AnimationChannel.Yaw, 18f, 0.15f, 1f)
                .Swing("tail-3", AnimationChannel.Yaw, 24f, 0.3f, 1f);

            rig.Clip("run", 0.3f)
                .Swing("leg-fl", AnimationChannel.Pitch, 42f, 0f, 1f)
                .Swing("leg-br", AnimationChannel.Pitch, 42f, 0f, 1f)
                .Swing("leg-fr", AnimationChannel.Pitch, 42f, 0.5f, 1f)
                .Swing("leg-bl", AnimationChannel.Pitch, 42f, 0.5f, 1f)
                .Swing("body", AnimationChannel.OffsetY, 0.025f, 0f, 2f)
                .Swing("body", AnimationChannel.Pitch, 4f, 0.25f, 1f)
                .Swing("head", AnimationChannel.Pitch, 5f, 0.5f, 1f)
                .Key("tail-1", 0f, AnimationChannel.Pitch, 10f)
                .Swing("tail-1", AnimationChannel.Yaw, 14f, 0f, 1f)
                .Swing("tail-2", AnimationChannel.Yaw, 20f, 0.15f, 1f)
                .Swing("tail-3", AnimationChannel.Yaw, 26f, 0.3f, 1f)
                .Key("ear-l", 0f, AnimationChannel.Pitch, -18f)
                .Key("ear-r", 0f, AnimationChannel.Pitch, -18f);

            rig.Clip("sniff", 0.9f)
                .Key("head", 0f, AnimationChannel.Pitch, 16f)
                .Swing("head", AnimationChannel.Pitch, 5f, 0f, 4f)
                .Swing("head", AnimationChannel.Yaw, 15f, 0f, 1f)
                .Key("body", 0f, AnimationChannel.Pitch, 7f)
                .Swing("body", AnimationChannel.OffsetZ, 0.015f, 0f, 2f)
                .Swing("ear-l", AnimationChannel.Roll, 10f, 0f, 3f)
                .Swing("ear-r", AnimationChannel.Roll, -10f, 0.2f, 3f)
                .Swing("tail-2", AnimationChannel.Yaw, 22f, 0f, 1f)
                .Swing("tail-3", AnimationChannel.Yaw, 30f, 0.2f, 1f);

            rig.Clip("grab", 0.4f, false)
                .Key("head", 0f, AnimationChannel.Pitch, 10f)
                .Key("head", 0.15f, AnimationChannel.Pitch, 34f)
                .Key("head", 0.4f, AnimationChannel.Pitch, -6f)
                .Key("body", 0f, AnimationChannel.Pitch, 6f)
                .Key("body", 0.4f, AnimationChannel.Pitch, -4f);

            rig.Clip("scared", 0.45f, false)
                .Key("body", 0f, AnimationChannel.OffsetY, 0f)
                .Key("body", 0.18f, AnimationChannel.OffsetY, 0.38f)
                .Key("body", 0.45f, AnimationChannel.OffsetY, 0f)
                .Key("ear-l", 0f, AnimationChannel.Pitch, -45f)
                .Key("ear-r", 0f, AnimationChannel.Pitch, -45f)
                .Key("tail-1", 0f, AnimationChannel.Pitch, 55f)
                .Key("tail-2", 0f, AnimationChannel.Pitch, 25f)
                .Key("leg-fl", 0f, AnimationChannel.Pitch, -40f)
                .Key("leg-fr", 0f, AnimationChannel.Pitch, -40f)
                .Key("leg-bl", 0f, AnimationChannel.Pitch, 40f)
                .Key("leg-br", 0f, AnimationChannel.Pitch, 40f)
                .Key("body", 0f, AnimationChannel.ScaleY, 1.15f)
                .Key("body", 0.45f, AnimationChannel.ScaleY, 1f);

            rig.Clip("shrug", 0.7f, false)
                .Key("head", 0f, AnimationChannel.Yaw, 0f)
                .Key("head", 0.2f, AnimationChannel.Yaw, -24f)
                .Key("head", 0.45f, AnimationChannel.Yaw, 24f)
                .Key("head", 0.7f, AnimationChannel.Yaw, 0f)
                .Key("body", 0f, AnimationChannel.ScaleY, 1f)
                .Key("body", 0.3f, AnimationChannel.ScaleY, 0.88f)
                .Key("body", 0.7f, AnimationChannel.ScaleY, 1f);
            return rig;
        }

        private string Key(int k)
        {
            return "rat" + index + "/trip" + k;
        }

        internal bool Asked(string key, string value, float now)
        {
            string prefix = "rat" + index + "/trip";
            if (key == null || !key.StartsWith(prefix, StringComparison.Ordinal))
            {
                return false;
            }
            int k;
            if (!int.TryParse(key.Substring(prefix.Length), NumberStyles.Integer, CultureInfo.InvariantCulture, out k) || k != RatClock.TripAt(now) || target == null || k != trip)
            {
                return true;
            }
            string ignored;
            bool decided = works.Decisions.TryGet(key, out ignored);
            if (RatDecision.Parse(value).Outcome == RatOutcome.Shoo && RatClock.CanShoo(k, target.Route.Length, now, decided))
            {
                works.Decisions.Decide(key, RatDecision.Shoo(now));
            }
            return true;
        }

        internal void Update(float t)
        {
            if (targets.Count == 0)
            {
                return;
            }
            int k = RatClock.TripAt(t + Peek + Lead);
            if (k != trip)
            {
                trip = k;
                target = null;
                scared.Clear();
                Drop();
            }
            if (trip < 0)
            {
                return;
            }
            Target next = Aim(trip);
            if (next != target)
            {
                target = next;
                Drop();
            }
            if (target == null || t < RatClock.Start(trip) - Peek)
            {
                HideEyes();
                Spot(false);
                return;
            }
            string key = Key(trip);
            string value;
            bool decided = works.Decisions.TryGet(key, out value);
            RatDecision d = RatDecision.Parse(value);
            float length = target.Route.Length;
            float start = RatClock.Start(trip);
            if (t < start)
            {
                PeekOut(t, start);
                return;
            }
            HideEyes();
            if (works.Decisions.IsHost && !decided && t >= RatClock.GrabAt(trip, length))
            {
                Steal(key, t);
                decided = works.Decisions.TryGet(key, out value);
                d = RatDecision.Parse(value);
            }
            RatState s = RatClock.State(trip, length, t, d, works.Decisions.IsHost);
            if (!decided && (s.Pose == RatPose.Run || s.Pose == RatPose.Sniff))
            {
                Watch();
            }
            if (!decided && RatClock.CanShoo(trip, length, t, false) && s.Pose != RatPose.Hidden)
            {
                Shoo(key, t);
            }
            Show(s, t);
        }

        private Target Aim(int k)
        {
            string key = Key(k) + "/to";
            string value;
            if (!works.Decisions.TryGet(key, out value) && works.Decisions.IsHost)
            {
                works.Decisions.Decide(key, Choose(k).ToString(CultureInfo.InvariantCulture));
                works.Decisions.TryGet(key, out value);
            }
            int pick;
            if (value == null || !int.TryParse(value, NumberStyles.Integer, CultureInfo.InvariantCulture, out pick) || pick < 0 || pick >= targets.Count)
            {
                pick = RatClock.Target(works.LevelId + "/" + index, k, targets.Count);
            }
            return pick < 0 ? null : targets[pick];
        }

        private int Choose(int k)
        {
            int first = RatClock.Target(works.LevelId + "/" + index, k, targets.Count);
            int best = first;
            int bestScore = 0;
            for (int i = 0; i < targets.Count; i++)
            {
                int n = (first + i) % targets.Count;
                GameObject item = targets[n].Station == null ? null : Kitchen.ItemOn(targets[n].Station);
                int score = item == null ? 0 : HasFood(item) ? 2 : 1;
                if (score > bestScore)
                {
                    best = n;
                    bestScore = score;
                }
            }
            return best;
        }

        private static bool HasFood(GameObject item)
        {
            foreach (Transform t in item.GetComponentsInChildren<Transform>())
            {
                if (t.GetComponent("IngredientPropertiesComponent") != null || t.GetComponent("WorkableItem") != null)
                {
                    return true;
                }
            }
            return false;
        }

        private void PeekOut(float t, float start)
        {
            float p = 1f - (start - t) / Peek;
            if (rig.Root.activeSelf)
            {
                rig.Root.SetActive(false);
            }
            Vector3 side = new Vector3(-front.z, 0f, front.x);
            Vector3 at = inside + front * 0.5f + Vector3.up * 0.2f;
            Vector3 dir = front;
            float blink = Mathf.Repeat(t * 0.9f + index * 0.37f, 1f) < 0.07f ? 0.12f : 1f;
            float fade = Mathf.Clamp01(p * 3f);
            float glow = fade * (0.75f + 0.25f * Mathf.Sin(t * 5.3f));
            Camera cam = Kitchen.Camera;
            for (int i = 0; i < 2; i++)
            {
                Transform e = eyes[i];
                if (!e.gameObject.activeSelf)
                {
                    e.gameObject.SetActive(true);
                }
                e.position = at + side * (i == 0 ? -0.09f : 0.09f) + dir * 0.02f * Mathf.Sin(t * 2.1f);
                e.localScale = new Vector3(1.2f, 1.2f * blink, 1.2f);
                if (cam != null)
                {
                    e.rotation = Quaternion.LookRotation(e.position - cam.transform.position);
                }
            }
            eyeMat.color = new Color(1f, 0.85f, 0.3f, glow);
        }

        private void HideEyes()
        {
            for (int i = 0; i < 2; i++)
            {
                if (eyes[i].gameObject.activeSelf)
                {
                    eyes[i].gameObject.SetActive(false);
                }
            }
        }

        private void Steal(string key, float t)
        {
            GameObject item = target.Station == null ? null : Kitchen.ItemOn(target.Station);
            if (item != null)
            {
                Watch();
                string name = item.name;
                if (Kitchen.TakeAway(item))
                {
                    works.Decisions.Decide(key, RatDecision.Steal(t, name));
                    return;
                }
            }
            works.Decisions.Decide(key, RatDecision.Miss(t));
        }

        private void Shoo(string key, float t)
        {
            Vector3 at = rig.Root.transform.position;
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef == null || !chef.activeInHierarchy || !Kitchen.IsLocal(chef))
                {
                    continue;
                }
                Vector3 off = chef.transform.position - at;
                off.y = 0f;
                if (off.magnitude > ShooReach)
                {
                    continue;
                }
                if (Kitchen.Pressed(chef, ChefButton.PickUp) || Kitchen.Pressed(chef, ChefButton.Use) || Kitchen.Pressed(chef, ChefButton.Dash))
                {
                    ContentApi.PlayAnimation(works.Ctx.Id + "/shoo", chef);
                    if (works.Decisions.IsHost)
                    {
                        works.Decisions.Decide(key, RatDecision.Shoo(t));
                    }
                    else
                    {
                        works.Decisions.Ask(key, RatDecision.Shoo(t));
                    }
                    return;
                }
            }
        }

        private void Watch()
        {
            GameObject item = target.Station == null ? null : Kitchen.ItemOn(target.Station);
            if (item == null || item == snapshotOf)
            {
                return;
            }
            if (snapshot != null)
            {
                Object.Destroy(snapshot);
            }
            snapshotOf = item;
            snapshot = Snapshot(item, mouth);
        }

        private void Drop()
        {
            if (snapshot != null)
            {
                Object.Destroy(snapshot);
            }
            snapshot = null;
            snapshotOf = null;
        }

        private static GameObject Snapshot(GameObject item, Transform parent)
        {
            GameObject copy = new GameObject("Stolen " + item.name);
            Transform from = item.transform;
            Bounds b = new Bounds(from.position, Vector3.zero);
            bool any = false;
            foreach (MeshRenderer r in item.GetComponentsInChildren<MeshRenderer>())
            {
                MeshFilter f = r.GetComponent<MeshFilter>();
                if (!r.enabled || f == null || f.sharedMesh == null)
                {
                    continue;
                }
                GameObject g = new GameObject(r.name);
                g.transform.SetParent(copy.transform, false);
                g.transform.localPosition = from.InverseTransformPoint(r.transform.position);
                g.transform.localRotation = Quaternion.Inverse(from.rotation) * r.transform.rotation;
                Vector3 s = r.transform.lossyScale;
                Vector3 p = from.lossyScale;
                g.transform.localScale = new Vector3(s.x / Mathf.Max(1e-4f, p.x), s.y / Mathf.Max(1e-4f, p.y), s.z / Mathf.Max(1e-4f, p.z));
                g.AddComponent<MeshFilter>().sharedMesh = f.sharedMesh;
                g.AddComponent<MeshRenderer>().sharedMaterials = r.sharedMaterials;
                if (any)
                {
                    b.Encapsulate(r.bounds);
                }
                else
                {
                    b = r.bounds;
                    any = true;
                }
            }
            float size = Mathf.Max(b.size.x, Mathf.Max(b.size.y, b.size.z));
            copy.transform.SetParent(parent, false);
            copy.transform.localRotation = Quaternion.identity;
            float scale = size > 0.01f ? Mathf.Min(1f, 0.3f / size) / Scale : 1f;
            copy.transform.localScale = Vector3.one * scale;
            copy.transform.localPosition = new Vector3(0f, -0.06f, 0.05f);
            copy.SetActive(false);
            return copy;
        }

        private void Spot(bool on)
        {
            if (spot != null)
            {
                spot.Strength = Mathf.MoveTowards(spot.Strength, on ? 0.75f : 0f, Time.deltaTime * 3f);
            }
        }

        private void Show(RatState s, float t)
        {
            GameObject root = rig.Root;
            Spot(s.Pose != RatPose.Hidden && s.Pose != RatPose.Emerge && s.Pose != RatPose.Dive);
            if (s.Pose == RatPose.Hidden)
            {
                if (root.activeSelf)
                {
                    root.SetActive(false);
                }
                if (pose != RatPose.Hidden && stoleFor == trip)
                {
                    Drop();
                }
                pose = s.Pose;
                return;
            }
            if (!root.activeSelf)
            {
                root.SetActive(true);
            }
            Route route = target.Route;
            Transform tr = root.transform;
            Vector3 heading = route.HeadingAt(s.Distance);
            if (s.Back)
            {
                heading = -heading;
            }
            Vector3 pos = route.At(s.Distance);
            switch (s.Pose)
            {
                case RatPose.Emerge:
                    {
                        float p = Ease.InOut(Mathf.Clamp01(s.Local / RatClock.Emerge * 1.6f));
                        heading = front;
                        pos = Vector3.Lerp(inside, top, p) + Vector3.up * 0.03f * Mathf.Sin(Mathf.PI * 4f * p);
                        Play(p < 1f ? "run" : "sniff", 0.7f);
                        if (emergedFor != trip)
                        {
                            emergedFor = trip;
                            works.Sound("CutsceneRat", "RatHit", "UIPop");
                        }
                        break;
                    }
                case RatPose.Dive:
                    {
                        float p = Ease.InOut(s.Local / RatClock.Dive);
                        heading = -front;
                        pos = Vector3.Lerp(top, inside, p);
                        Play("run");
                        break;
                    }
                case RatPose.Run:
                    Play("run");
                    break;
                case RatPose.Home:
                    Play("run", s.Carrying ? 0.85f : 1.35f);
                    break;
                case RatPose.Sniff:
                    Play("sniff");
                    break;
                case RatPose.Grab:
                    Play("grab");
                    if (stoleFor != trip)
                    {
                        stoleFor = trip;
                        works.Sound("Chew", "RatHit", "UIEmoteSwear");
                    }
                    break;
                case RatPose.Shrug:
                    Play("shrug");
                    break;
                case RatPose.Scared:
                    Play("scared");
                    if (shooedFor != trip)
                    {
                        shooedFor = trip;
                        works.Sound("RatHit", "CutsceneRat", "UIEmoteCelebrate");
                    }
                    break;
            }
            if (snapshot != null && snapshot.activeSelf != s.Carrying)
            {
                snapshot.SetActive(s.Carrying);
            }
            tr.position = pos;
            if (heading.sqrMagnitude > 0.01f)
            {
                Quaternion want = Quaternion.LookRotation(heading);
                tr.rotation = pose == RatPose.Hidden ? want : Quaternion.Slerp(tr.rotation, want, Mathf.Clamp01(Time.deltaTime * 14f));
            }
            Vector3 scale = Vector3.one * Scale;
            Cell here = Kitchen.CellOf(pos);
            if (Gates != null)
            {
                foreach (Gate g in Gates)
                {
                    if (g.Cell == here && g.Height(t) < 0.5f)
                    {
                        scale = new Vector3(Scale * 1.15f, Scale * 0.6f, Scale);
                    }
                }
            }
            tr.localScale = Vector3.Lerp(tr.localScale, scale, Mathf.Clamp01(Time.deltaTime * 12f));
            if ((s.Pose == RatPose.Run || s.Pose == RatPose.Home) && floorCells.ContainsKey(here) && pos.y < inside.y + 0.3f)
            {
                Bump(here);
            }
            pose = s.Pose;
        }

        private void Bump(Cell here)
        {
            if (Kitchen.ClearCell(here, across, 3.5f))
            {
                return;
            }
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef != null && Kitchen.IsLocal(chef) && Kitchen.CellOf(chef.transform.position) == here && scared.Add(chef))
                {
                    ContentApi.PlayAnimation(works.Ctx.Id + "/rat-scare", chef);
                }
            }
        }

        private void Play(string clip, float speed = 1f)
        {
            if (rig.Playing != clip || Math.Abs(rig.Speed - speed) > 0.01f)
            {
                rig.Play(clip, 0.12f, speed);
            }
        }
    }
}

using System.Collections.Generic;
using System.Globalization;
using System.Text;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace MoltenWorks
{
    internal sealed class Ember
    {
        private const float Scale = 2.1f;
        private const float Reach = 0.95f;
        private const float BoostEvery = 7f;
        private const int Trail = 6;

        private readonly Works works;
        private readonly int index;
        private readonly Cell den;
        private readonly Vector3 home;
        private readonly Route[] routes = new Route[2];
        private readonly float[] floorFrom = new float[2];
        private readonly float[] floorTo = new float[2];
        private readonly Rig rig;
        private readonly Transform crest;
        private readonly Material crestMat;
        private readonly Transform halo;
        private readonly Material haloMat;
        private readonly List<Transform> trail = new List<Transform>();
        private readonly Material trailMat;
        private readonly Light light;
        private readonly GloomLight spot;
        private readonly Dictionary<GameObject, float> boosted = new Dictionary<GameObject, float>();
        private float flareUntil = -1f;
        private int boosts;
        private string clip;

        internal Ember(Works works, GameObject go, Cell cell, int index)
        {
            this.works = works;
            this.index = index;
            den = cell;
            float lavaY = works.FloorY - 0.55f;
            home = Kitchen.PosOf(cell, lavaY);
            go.transform.position = home + Vector3.up * 0.04f;
            StringBuilder sb = new StringBuilder();
            for (int side = 0; side < 2; side++)
            {
                int s = side == 0 ? -1 : 1;
                routes[side] = Plan(s, lavaY, out floorFrom[side], out floorTo[side], sb);
            }
            rig = Build(works);
            crestMat = works.FxCopy();
            crest = Glow.Prop("Ember crest", works.Mesh("flame"), crestMat, rig["body"]).transform;
            crest.localPosition = new Vector3(0f, 0.04f, -0.02f);
            crest.localScale = new Vector3(0.45f, 0.4f, 0.6f);
            haloMat = works.FxCopy();
            halo = Glow.Prop("Ember glow", works.Mesh("glow"), haloMat, works.transform).transform;
            trailMat = works.FxCopy();
            for (int i = 0; i < Trail; i++)
            {
                Transform tr = Glow.Prop("Ember trail", works.Mesh("spark"), trailMat, works.transform).transform;
                tr.gameObject.SetActive(false);
                trail.Add(tr);
            }
            GameObject lamp = new GameObject("Ember light");
            lamp.transform.SetParent(rig.Root.transform, false);
            lamp.transform.localPosition = new Vector3(0f, 0.35f, 0f);
            light = lamp.AddComponent<Light>();
            light.type = LightType.Point;
            light.color = new Color(1f, 0.5f, 0.15f);
            light.range = 2.4f;
            light.intensity = 1.5f;
            light.shadows = LightShadows.None;
            if (works.Gloom != null)
            {
                spot = works.Gloom.Light(rig.Root.transform, 1.8f, 0.45f);
                spot.Warmth = new Color(1f, 0.45f, 0.12f, 0.22f);
            }
            works.Ctx.Log.Info("ember " + index + " lives at " + cell + ";" + sb);
        }

        private Route Plan(int s, float lavaY, out float fromDist, out float toDist, StringBuilder sb)
        {
            Cell bank = den;
            Cell wade = den;
            for (int k = 1; k <= 5; k++)
            {
                Cell c = new Cell(den.X + s * k, den.Z);
                if (Kitchen.Walkable(c) && Kitchen.Occupant(c) == null)
                {
                    bank = c;
                    break;
                }
                wade = c;
            }
            float floor = works.FloorY;
            Cell aisle = new Cell(bank.X + s, bank.Z);
            List<Cell> loop = Clear(bank, aisle) ? Loop(aisle, s) : new List<Cell>();
            if (loop.Count > 0)
            {
                loop.Insert(0, aisle);
                loop.Add(aisle);
            }
            Route r = new Route(home);
            if (wade.X != den.X)
            {
                r.To(Kitchen.PosOf(wade, lavaY));
            }
            Vector3 lip = Kitchen.PosOf(wade, lavaY) + new Vector3(s * Kitchen.CellSize.x * 0.3f, 0f, 0f);
            r.To(lip);
            r.Hop(Kitchen.PosOf(bank, floor), 0.7f);
            fromDist = r.Length;
            foreach (Cell c in loop)
            {
                r.To(Kitchen.PosOf(c, floor));
            }
            r.To(Kitchen.PosOf(bank, floor));
            toDist = r.Length;
            r.Hop(lip, 0.55f);
            r.To(home);
            sb.Append(" side ").Append(s).Append(" bank ").Append(bank).Append(" loop");
            foreach (Cell c in loop)
            {
                sb.Append(' ').Append(c);
            }
            sb.Append(" (").Append(r.Length.ToString("0.0", CultureInfo.InvariantCulture)).Append(" m)");
            return r;
        }

        private static List<Cell> Loop(Cell bank, int s)
        {
            for (int w = 3; w >= 1; w--)
            {
                for (int h = 5; h >= 1; h--)
                {
                    foreach (int dz in new[] { -1, 1 })
                    {
                        Cell a = new Cell(bank.X + s * w, bank.Z);
                        Cell b = new Cell(bank.X + s * w, bank.Z + dz * h);
                        Cell c = new Cell(bank.X, bank.Z + dz * h);
                        if (Clear(bank, a) && Clear(a, b) && Clear(b, c) && Clear(c, bank))
                        {
                            return new List<Cell> { a, b, c };
                        }
                    }
                }
            }
            return new List<Cell>();
        }

        private static bool Clear(Cell from, Cell to)
        {
            int dx = to.X > from.X ? 1 : (to.X < from.X ? -1 : 0);
            int dz = to.Z > from.Z ? 1 : (to.Z < from.Z ? -1 : 0);
            Cell c = from;
            for (int guard = 0; guard < 20; guard++)
            {
                if (!Kitchen.Walkable(c) || Kitchen.Occupant(c) != null)
                {
                    return false;
                }
                if (c.X == to.X && c.Z == to.Z)
                {
                    return true;
                }
                c = new Cell(c.X + dx, c.Z + dz);
            }
            return false;
        }

        private static Rig Build(Works works)
        {
            Material m = works.Opaque;
            Rig rig = Rig.Create("Ember the salamander", works.transform);
            rig.Part("body", works.Mesh("ember-body"), m, null, new Vector3(0f, 0.11f, 0f));
            rig.Part("head", works.Mesh("ember-head"), m, "body", new Vector3(0f, 0.03f, 0.17f));
            rig.Part("leg-fl", works.Mesh("ember-leg"), m, "body", new Vector3(-0.075f, -0.015f, 0.09f), new Vector3(0f, 0f, -28f));
            rig.Part("leg-fr", works.Mesh("ember-leg"), m, "body", new Vector3(0.075f, -0.015f, 0.09f), new Vector3(0f, 0f, 28f));
            rig.Part("leg-bl", works.Mesh("ember-leg"), m, "body", new Vector3(-0.075f, -0.015f, -0.1f), new Vector3(0f, 0f, -28f));
            rig.Part("leg-br", works.Mesh("ember-leg"), m, "body", new Vector3(0.075f, -0.015f, -0.1f), new Vector3(0f, 0f, 28f));
            rig.Part("tail-1", works.Mesh("ember-tail-1"), m, "body", new Vector3(0f, 0f, -0.18f));
            rig.Part("tail-2", works.Mesh("ember-tail-2"), m, "tail-1", new Vector3(0f, 0f, -0.125f));
            rig.Part("tail-3", works.Mesh("ember-tail-3"), m, "tail-2", new Vector3(0f, 0f, -0.125f));
            rig.Root.transform.localScale = Vector3.one * Scale;

            rig.Clip("idle", 1.8f)
                .Swing("body", AnimationChannel.ScaleY, 0.05f, 0f, 2f)
                .Swing("head", AnimationChannel.Yaw, 14f, 0f, 1f)
                .Swing("head", AnimationChannel.Pitch, 6f, 0.25f, 2f)
                .Swing("tail-1", AnimationChannel.Yaw, 12f, 0f, 1f)
                .Swing("tail-2", AnimationChannel.Yaw, 18f, 0.15f, 1f)
                .Swing("tail-3", AnimationChannel.Yaw, 26f, 0.3f, 1f);

            rig.Clip("run", 0.38f)
                .Swing("body", AnimationChannel.Yaw, 14f, 0f, 1f)
                .Swing("body", AnimationChannel.OffsetY, 0.012f, 0f, 2f)
                .Swing("head", AnimationChannel.Yaw, -10f, 0f, 1f)
                .Swing("leg-fl", AnimationChannel.Pitch, 50f, 0f, 1f)
                .Swing("leg-br", AnimationChannel.Pitch, 50f, 0f, 1f)
                .Swing("leg-fr", AnimationChannel.Pitch, 50f, 0.5f, 1f)
                .Swing("leg-bl", AnimationChannel.Pitch, 50f, 0.5f, 1f)
                .Swing("tail-1", AnimationChannel.Yaw, 22f, 0.25f, 1f)
                .Swing("tail-2", AnimationChannel.Yaw, 28f, 0.4f, 1f)
                .Swing("tail-3", AnimationChannel.Yaw, 34f, 0.55f, 1f);

            rig.Clip("swim", 0.9f)
                .Key("leg-fl", 0f, AnimationChannel.Pitch, -70f)
                .Key("leg-fr", 0f, AnimationChannel.Pitch, -70f)
                .Key("leg-bl", 0f, AnimationChannel.Pitch, 70f)
                .Key("leg-br", 0f, AnimationChannel.Pitch, 70f)
                .Swing("body", AnimationChannel.Yaw, 10f, 0f, 1f)
                .Swing("tail-1", AnimationChannel.Yaw, 30f, 0.2f, 1f)
                .Swing("tail-2", AnimationChannel.Yaw, 40f, 0.35f, 1f)
                .Swing("tail-3", AnimationChannel.Yaw, 50f, 0.5f, 1f)
                .Swing("head", AnimationChannel.Pitch, -8f, 0f, 2f);

            rig.Clip("hop", 0.5f, false)
                .Key("body", 0f, AnimationChannel.Pitch, -18f)
                .Key("body", 0.5f, AnimationChannel.Pitch, 12f)
                .Key("leg-fl", 0f, AnimationChannel.Pitch, -55f)
                .Key("leg-fr", 0f, AnimationChannel.Pitch, -55f)
                .Key("leg-bl", 0f, AnimationChannel.Pitch, 55f)
                .Key("leg-br", 0f, AnimationChannel.Pitch, 55f)
                .Key("tail-1", 0f, AnimationChannel.Pitch, 20f)
                .Key("tail-2", 0f, AnimationChannel.Pitch, 15f);

            rig.Clip("flare", 0.7f, false)
                .Key("body", 0f, AnimationChannel.OffsetY, 0f)
                .Key("body", 0.2f, AnimationChannel.OffsetY, 0.12f)
                .Key("body", 0.45f, AnimationChannel.OffsetY, 0f)
                .Key("head", 0f, AnimationChannel.Pitch, 0f)
                .Key("head", 0.2f, AnimationChannel.Pitch, -35f)
                .Key("head", 0.7f, AnimationChannel.Pitch, 0f)
                .Key("body", 0f, AnimationChannel.ScaleY, 1f)
                .Key("body", 0.2f, AnimationChannel.ScaleY, 1.25f)
                .Key("body", 0.5f, AnimationChannel.ScaleY, 0.9f)
                .Key("body", 0.7f, AnimationChannel.ScaleY, 1f)
                .Swing("tail-2", AnimationChannel.Yaw, 30f, 0f, 2f)
                .Swing("tail-3", AnimationChannel.Yaw, 40f, 0.2f, 2f);

            rig.Play("idle", 0f);
            return rig;
        }

        private void Play(string name, float fade = 0.15f)
        {
            if (clip != name)
            {
                clip = name;
                rig.Play(name, fade);
            }
        }

        internal void Update(float t)
        {
            int trip = EmberClock.Trip(t, index);
            float into = EmberClock.Into(t, index);
            Transform r = rig.Root.transform;
            float heat = 1f;
            bool onFloor = false;
            if (trip < 0)
            {
                Rest(t, r);
                heat = 0.5f;
            }
            else
            {
                int side = trip % 2;
                Route route = routes[side];
                float travel = route.Length / EmberClock.Speed;
                if (into < EmberClock.Rise)
                {
                    float k = Ease.InOut(into / EmberClock.Rise);
                    r.position = home + Vector3.up * Mathf.Lerp(-0.25f, 0.03f, k);
                    r.rotation = Quaternion.Slerp(Quaternion.LookRotation(Vector3.back), Quaternion.LookRotation(route.HeadingAt(0.01f)), k);
                    Play("swim");
                }
                else if (into < EmberClock.Rise + travel)
                {
                    float d = (into - EmberClock.Rise) * EmberClock.Speed;
                    Vector3 p = route.At(d);
                    r.position = p + Vector3.up * 0.01f;
                    Vector3 head = route.HeadingAt(d);
                    if (head.sqrMagnitude > 0.001f)
                    {
                        r.rotation = Quaternion.Slerp(r.rotation, Quaternion.LookRotation(head), Mathf.Clamp01(Time.deltaTime * 12f));
                    }
                    onFloor = d >= floorFrom[side] && d <= floorTo[side] && !route.Hopping(d);
                    if (route.Hopping(d))
                    {
                        Play("hop", 0.08f);
                    }
                    else if (t < flareUntil)
                    {
                        Play("flare", 0.08f);
                    }
                    else
                    {
                        Play(onFloor ? "run" : "swim");
                    }
                    if (onFloor)
                    {
                        Touch(t, r.position);
                    }
                    Trails(route, d, onFloor);
                }
                else if (into < EmberClock.Rise + travel + EmberClock.Dive)
                {
                    float k = Ease.InOut((into - EmberClock.Rise - travel) / EmberClock.Dive);
                    r.position = home + Vector3.up * Mathf.Lerp(0.03f, -0.3f, k);
                    Play("swim");
                    Trails(route, 0f, false);
                }
                else
                {
                    Rest(t, r);
                    heat = 0.55f;
                    Trails(route, 0f, false);
                }
            }
            float flick = 0.85f + 0.3f * Works.Noise(t * 7f, 11f + index);
            crestMat.color = new Color(1f, 0.85f, 0.6f, 0.9f * heat * flick);
            crest.localScale = new Vector3(0.45f, 0.4f * (0.85f + 0.3f * flick), 0.6f);
            halo.position = r.position + Vector3.up * 0.35f;
            halo.localScale = Vector3.one * (1.1f + (t < flareUntil ? 0.8f : 0f)) * flick;
            Works.Face(halo);
            haloMat.color = new Color(1f, 0.5f, 0.15f, 0.45f * heat);
            light.intensity = (onFloor ? 2.2f : 1.2f) * flick * heat;
        }

        private void Rest(float t, Transform r)
        {
            r.position = home + Vector3.up * (-0.16f + 0.02f * Mathf.Sin(t * 1.4f));
            r.rotation = Quaternion.LookRotation(Vector3.back);
            Play("idle");
        }

        private void Touch(float t, Vector3 at)
        {
            IList<GameObject> chefs = ContentApi.Chefs;
            for (int i = 0; i < chefs.Count; i++)
            {
                GameObject chef = chefs[i];
                if (chef == null || !Kitchen.IsLocal(chef))
                {
                    continue;
                }
                Vector3 d = chef.transform.position - at;
                d.y = 0f;
                if (d.magnitude > Reach)
                {
                    continue;
                }
                float last;
                if (boosted.TryGetValue(chef, out last) && t - last < BoostEvery)
                {
                    continue;
                }
                boosted[chef] = t;
                boosts++;
                flareUntil = t + 0.7f;
                ContentApi.ApplyMovement(works.Ctx.Id + "/hot-foot", i);
                works.Sound("UIEmoteCelebrate", "UIPop");
                works.Ctx.Log.Info("ember " + index + " gave chef " + i + " a hot foot at " + t.ToString("0.0", CultureInfo.InvariantCulture) + " s (" + boosts + " so far)");
            }
        }

        private void Trails(Route route, float d, bool show)
        {
            for (int i = 0; i < trail.Count; i++)
            {
                Transform tr = trail[i];
                if (tr.gameObject.activeSelf != show)
                {
                    tr.gameObject.SetActive(show);
                }
                if (!show)
                {
                    continue;
                }
                float back = (i + 1) * 0.28f;
                tr.position = route.At(Mathf.Max(0f, d - back)) + Vector3.up * (0.06f + i * 0.04f);
                tr.localScale = Vector3.one * (0.28f - i * 0.035f);
                Works.Face(tr);
            }
            trailMat.color = new Color(1f, 0.75f, 0.4f, 0.85f);
        }
    }
}

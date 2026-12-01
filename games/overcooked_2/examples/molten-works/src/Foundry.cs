using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using Object = UnityEngine.Object;

namespace MoltenWorks
{
    internal sealed class Foundry
    {
        private const int Motes = 40;

        private static readonly string[] Floors = { "mat_mi_floor_01", "mat_mi_floor_01_13x8", "mat_mine_brokentiles_01" };
        private static readonly string[] Walls = { "mat_mine_rockwall_01", "mat_mine_rockwall_02_13x8", "mat_mine_rockwall_02_2x4", "mat_mine_rockwall_02_4x8", "mat_mi_mudwall_01_10x20", "mat_mi_stonewall_01", "mat_mi_cliff_01", "mat_mine_rocks_01" };
        private static readonly string[] Pillars = { "mat_mi_carrot_01", "mat_mi_carrot_02" };
        private static readonly string[] Crystals = { "mat_mine_goldore_01" };
        private static readonly string[] Hidden = { "mat_mine_crystals_01", "mat_mine_crystals_01_Green", "mat_pfx_glow_01" };
        private static readonly string[] Planks = { "mat_mine_floorboards_01_13x4" };
        private static readonly string[] Carts = { "Leftside", "Rightside" };

        private readonly Works works;
        private readonly Transform root;
        private readonly List<KeyValuePair<Light, float>> dimmed = new List<KeyValuePair<Light, float>>();
        private readonly List<Light> switchedOff = new List<Light>();
        private readonly Dictionary<GameObject, GloomLight> chefPools = new Dictionary<GameObject, GloomLight>();
        private readonly List<Forge> forges = new List<Forge>();
        private readonly List<Transform> motes = new List<Transform>();
        private readonly List<Swinger> swingers = new List<Swinger>();
        private readonly List<Gauge> gauges = new List<Gauge>();
        private readonly List<Puff> puffs = new List<Puff>();
        private readonly Material moteMat;
        private readonly Color ambientSky;
        private readonly Color ambientEquator;
        private readonly Color ambientGround;
        private readonly Color ambientLight;
        private readonly Gloom gloom;
        private readonly Vector3 min;
        private readonly Vector3 max;
        private Hammer hammer;

        private sealed class Forge
        {
            internal GameObject Station;
            internal Transform Coals;
            internal Material CoalMat;
            internal Transform Bag;
            internal Transform Top;
            internal readonly List<Transform> Sparks = new List<Transform>();
            internal Material SparkMat;
            internal GloomLight Pool;
            internal float Seed;
        }

        private sealed class Swinger
        {
            internal Transform Pivot;
            internal float Degrees;
            internal float Period;
            internal float Phase;
        }

        private sealed class Gauge
        {
            internal Transform Needle;
            internal float Seed;
        }

        private sealed class Puff
        {
            internal Transform Smoke;
            internal Material Mat;
            internal float Offset;
            internal float Period;
            internal Vector3 From;
            internal Vector3 Drift;
        }

        private sealed class Hammer
        {
            internal Transform Head;
            internal float Top;
            internal float Bottom;
            internal readonly List<Transform> Sparks = new List<Transform>();
            internal Material SparkMat;
            internal Light Flash;
        }

        internal Foundry(Works works)
        {
            this.works = works;
            root = new GameObject("Foundry dressing").transform;
            root.SetParent(works.transform, false);
            ambientSky = RenderSettings.ambientSkyColor;
            ambientEquator = RenderSettings.ambientEquatorColor;
            ambientGround = RenderSettings.ambientGroundColor;
            ambientLight = RenderSettings.ambientLight;
            Restyle();
            Mood();
            Bounds(out min, out max);
            gloom = new Gloom(new Color(0.07f, 0.02f, 0.015f));
            gloom.Amount = 0.3f;
            gloom.Outside = 0.8f;
            Vector3 size = max - min;
            gloom.Room(new Bounds(new Vector3((min.x + max.x) / 2f, works.FloorY, (min.z + max.z) / 2f), new Vector3(size.x + 1.2f, 0.1f, size.z + 1.6f)), 1.3f);
            works.Gloom = gloom;
            moteMat = works.FxCopy();
            for (int i = 0; i < Motes; i++)
            {
                Transform m = works.Part("Ember mote", "spark", moteMat, root).transform;
                motes.Add(m);
            }
            works.Ctx.Log.Info("foundry: kitchen floor x " + min.x.ToString("0.0") + ".." + max.x.ToString("0.0") + " z " + min.z.ToString("0.0") + ".." + max.z.ToString("0.0") + ", dimmed " + dimmed.Count + " lights, switched off " + switchedOff.Count);
        }

        internal static void FreezeCarts(AddonContext ctx)
        {
            int frozen = 0;
            foreach (string name in Carts)
            {
                foreach (GameObject go in Scenery.Find(name))
                {
                    if (go == null || go.transform.parent == null || go.transform.parent.name != "Animated Objects")
                    {
                        continue;
                    }
                    foreach (Behaviour b in go.GetComponents<Behaviour>())
                    {
                        if (b != null && b.enabled)
                        {
                            b.enabled = false;
                            frozen++;
                        }
                    }
                }
            }
            if (frozen > 0)
            {
                ctx.Log.Info("foundry: parked the ore-cart trains (" + frozen + " behaviours stopped)");
            }
        }

        private void Bounds(out Vector3 lo, out Vector3 hi)
        {
            lo = new Vector3(float.MaxValue, works.FloorY, float.MaxValue);
            hi = new Vector3(float.MinValue, works.FloorY, float.MinValue);
            foreach (GameObject s in Kitchen.Stations)
            {
                if (s == null)
                {
                    continue;
                }
                Cell c = Kitchen.CellOfStation(s);
                if (Math.Abs(c.X) > 9 || Math.Abs(c.Z) > 6)
                {
                    continue;
                }
                Vector3 p = Kitchen.PosOf(c, works.FloorY);
                lo = Vector3.Min(lo, p);
                hi = Vector3.Max(hi, p);
            }
            if (lo.x == float.MaxValue)
            {
                lo = new Vector3(-8f, works.FloorY, -6f);
                hi = new Vector3(8f, works.FloorY, 6f);
            }
        }

        private void Restyle()
        {
            string art = Path.Combine(works.Ctx.Directory, "art");
            Texture2D floor = Assets.Texture(Path.Combine(art, "floor.png"));
            Texture2D wall = Assets.Texture(Path.Combine(art, "wall.png"));
            Texture2D crystal = Assets.Texture(Path.Combine(art, "crystal.png"));
            Texture2D plank = Assets.Texture(Path.Combine(art, "plank.png"));
            int n = 0;
            foreach (string m in Floors)
            {
                n += Scenery.Restyle(m, floor, 1f, Color.white);
            }
            foreach (string m in Walls)
            {
                n += Scenery.Restyle(m, wall, 1f, new Color(0.95f, 0.9f, 0.9f));
            }
            foreach (string m in Pillars)
            {
                n += Scenery.Restyle(m, wall, 1f, new Color(0.8f, 0.72f, 0.7f));
            }
            foreach (string m in Crystals)
            {
                n += Scenery.Restyle(m, crystal, 1f, Color.white);
            }
            foreach (string m in Planks)
            {
                n += Scenery.Restyle(m, plank, 1f, Color.white);
            }
            int hid = 0;
            foreach (string m in Hidden)
            {
                hid += Scenery.HideMaterial(m);
            }
            works.Ctx.Log.Info("foundry: restyled " + n + " meshes, hid " + hid + " blue crystals and glows");
        }

        private void Mood()
        {
            RenderSettings.ambientSkyColor = Warm(ambientSky, 0.55f);
            RenderSettings.ambientEquatorColor = Warm(ambientEquator, 0.5f);
            RenderSettings.ambientGroundColor = Warm(ambientGround, 0.45f);
            RenderSettings.ambientLight = Warm(ambientLight, 0.55f);
            foreach (Light l in Object.FindObjectsOfType<Light>())
            {
                if (!l.enabled)
                {
                    continue;
                }
                if (l.type != LightType.Directional && (l.color.b > l.color.r || l.color.g > l.color.r))
                {
                    l.enabled = false;
                    switchedOff.Add(l);
                    continue;
                }
                float keep = l.type == LightType.Directional ? 0.55f : 1.0f;
                dimmed.Add(new KeyValuePair<Light, float>(l, l.intensity));
                l.intensity *= keep;
                if (l.type == LightType.Directional)
                {
                    l.color = new Color(Mathf.Min(1f, l.color.r * 1.05f), l.color.g * 0.82f, l.color.b * 0.7f, l.color.a);
                }
            }
        }

        private static Color Warm(Color c, float k)
        {
            return new Color(c.r * k * 1.1f, c.g * k * 0.85f, c.b * k * 0.75f, c.a);
        }

        internal void Restore()
        {
            RenderSettings.ambientSkyColor = ambientSky;
            RenderSettings.ambientEquatorColor = ambientEquator;
            RenderSettings.ambientGroundColor = ambientGround;
            RenderSettings.ambientLight = ambientLight;
            foreach (KeyValuePair<Light, float> p in dimmed)
            {
                if (p.Key != null)
                {
                    p.Key.intensity = p.Value;
                }
            }
            foreach (Light l in switchedOff)
            {
                if (l != null)
                {
                    l.enabled = true;
                }
            }
        }

        internal void Settle(Channel channel)
        {
            foreach (GameObject s in Kitchen.Stations)
            {
                if (s != null && s.name.IndexOf("molten-pantry/forge", StringComparison.Ordinal) >= 0)
                {
                    forges.Add(MakeForge(s, forges.Count));
                }
            }
            float back = Wall(new Vector3((min.x + max.x) / 2f, works.FloorY + 2.2f, max.z - 1f), Vector3.forward, max.z + 1.2f);
            float left = Wall(new Vector3(min.x + 1.5f, works.FloorY + 2.2f, (min.z + max.z) / 2f), Vector3.left, min.x - 1.2f);
            float right = Wall(new Vector3(max.x - 1.5f, works.FloorY + 2.2f, (min.z + max.z) / 2f), Vector3.right, max.x + 1.2f);
            Pipes(back, left, right);
            Chains(back);
            Clutter(back, left, right);
            MakeHammer(new Vector3(min.x + 1.6f, works.FloorY, back - 0.55f));
            foreach (GameObject chef in Content.Chefs)
            {
                if (chef != null && !chefPools.ContainsKey(chef))
                {
                    GloomLight g = gloom.Light(chef.transform, 2.1f, 0.5f);
                    chefPools[chef] = g;
                }
            }
            works.Ctx.Log.Info("foundry: " + forges.Count + " forge(s) fired, back wall z " + back.ToString("0.0") + ", sides " + left.ToString("0.0") + " / " + right.ToString("0.0") + ", " + gauges.Count + " gauges, " + swingers.Count + " chains");
        }

        private static float Wall(Vector3 from, Vector3 dir, float fallback)
        {
            float best = float.MaxValue;
            Vector3 at = Vector3.zero;
            foreach (RaycastHit hit in Physics.RaycastAll(from, dir, 14f, ~0, QueryTriggerInteraction.Ignore))
            {
                if (hit.distance > 0.5f && hit.distance < best && LayerMask.LayerToName(hit.collider.gameObject.layer) == "Walls")
                {
                    best = hit.distance;
                    at = hit.point;
                }
            }
            if (best == float.MaxValue)
            {
                return fallback;
            }
            return dir.x != 0f ? at.x : at.z;
        }

        private Forge MakeForge(GameObject station, int index)
        {
            Forge f = new Forge { Station = station, Seed = index * 3.7f };
            foreach (Transform t in station.GetComponentsInChildren<Transform>(true))
            {
                if (t.name == "Swofty liquid")
                {
                    t.gameObject.SetActive(false);
                }
            }
            Transform model = null;
            foreach (Transform t in station.GetComponentsInChildren<Transform>(true))
            {
                if (t.name == "Swofty model")
                {
                    model = t;
                }
            }
            Vector3 top = model != null ? model.position + Vector3.up * 0.13f : station.transform.position + Vector3.up * 0.7f;
            f.CoalMat = works.FxCopy();
            f.Coals = works.Part("Forge coals", "glow", f.CoalMat, station.transform).transform;
            f.Coals.position = top;
            f.Coals.rotation = Quaternion.Euler(90f, 0f, 0f);
            f.Coals.localScale = Vector3.one * 0.75f;
            float side = Kitchen.CellOfStation(station).X >= 0 ? 1f : -1f;
            Transform holder = new GameObject("Forge bellows").transform;
            holder.SetParent(station.transform, false);
            holder.position = top + new Vector3(-side * 0.42f, 0.02f, 0.1f);
            holder.rotation = Quaternion.LookRotation(new Vector3(side, 0f, 0f));
            Transform bottom = works.Part("Bellows board", "bellows", works.Opaque, holder).transform;
            bottom.localPosition = new Vector3(0f, 0f, -0.26f);
            bottom.localScale = Vector3.one * 0.8f;
            f.Bag = works.Part("Bellows bag", "bellows-bag", works.Opaque, holder).transform;
            f.Bag.localPosition = new Vector3(0f, 0.02f, -0.3f);
            f.Bag.localScale = new Vector3(0.75f, 1f, 0.7f);
            f.Top = works.Part("Bellows top", "bellows-top", works.Opaque, holder).transform;
            f.Top.localPosition = new Vector3(0f, 0.1f, -0.26f);
            f.Top.localScale = Vector3.one * 0.8f;
            f.SparkMat = works.FxCopy();
            for (int i = 0; i < 6; i++)
            {
                Transform s = works.Part("Forge spark", "spark", f.SparkMat, station.transform).transform;
                f.Sparks.Add(s);
            }
            f.Pool = gloom.Light(top, 1.7f, 0.45f);
            f.Pool.Warmth = new Color(1f, 0.45f, 0.12f, 0.25f);
            return f;
        }

        private void Pipes(float back, float left, float right)
        {
            float y = works.FloorY + 2.05f;
            float z = back - 0.18f;
            for (float x = min.x - 0.4f; x < max.x + 0.4f; x += 1.0f)
            {
                Transform p = works.Part("Brass pipe", "pipe", works.Opaque, root).transform;
                p.position = new Vector3(x, y, z);
                p.rotation = Quaternion.Euler(0f, 0f, -90f);
            }
            for (int i = 0; i < 4; i++)
            {
                float x = Mathf.Lerp(min.x + 0.8f, max.x - 0.8f, i / 3f);
                for (int k = 0; k < 2; k++)
                {
                    Transform v = works.Part("Brass riser", "pipe", works.Opaque, root).transform;
                    v.position = new Vector3(x, works.FloorY + 2.05f + k * 1.0f, z);
                }
                Transform g = works.Part("Gauge", "gauge", works.Opaque, root).transform;
                g.position = new Vector3(x + 0.25f, y - 0.25f, z - 0.08f);
                g.rotation = Quaternion.Euler(0f, 180f, 0f);
                Transform n = works.Part("Gauge needle", "needle", works.Opaque, g).transform;
                n.localPosition = new Vector3(0f, 0f, -0.035f);
                gauges.Add(new Gauge { Needle = n, Seed = i * 5.3f });
                Material m = works.FxCopy();
                Transform s = works.Part("Steam", "smoke", m, root).transform;
                puffs.Add(new Puff { Smoke = s, Mat = m, Offset = i * 1.3f, Period = 2.4f + i * 0.4f, From = new Vector3(x - 0.2f, y + 0.1f, z - 0.1f), Drift = new Vector3(0.1f, 1.1f, -0.2f) });
            }
        }

        private void Chains(float back)
        {
            float[] xs = { min.x + 3.2f, (min.x + max.x) / 2f - 0.2f, max.x - 3.0f };
            for (int i = 0; i < xs.Length; i++)
            {
                Transform pivot = new GameObject("Chain pivot").transform;
                pivot.SetParent(root, false);
                pivot.position = new Vector3(xs[i], works.FloorY + 6.5f, back - 0.9f - i * 0.3f);
                float length = 2.6f + 0.5f * (i % 2);
                int links = (int)(length / 0.13f);
                for (int k = 0; k < links; k++)
                {
                    Transform l = works.Part("Chain link", "chain-link", works.Opaque, pivot).transform;
                    l.localPosition = new Vector3(0f, -k * 0.13f, 0f);
                    l.localRotation = Quaternion.Euler(0f, k % 2 == 0 ? 0f : 90f, 0f);
                    l.localScale = Vector3.one * 1.4f;
                }
                if (i == 1)
                {
                    Transform c = works.Part("Crucible", "crucible", works.Opaque, pivot).transform;
                    c.localPosition = new Vector3(0f, -length - 0.45f, 0f);
                    Material glow = works.FxCopy();
                    glow.color = new Color(1f, 0.6f, 0.2f, 0.6f);
                    Transform h = works.Part("Crucible glow", "glow", glow, c).transform;
                    h.localPosition = new Vector3(0f, 0.35f, 0f);
                    h.localScale = Vector3.one * 0.9f;
                    h.localRotation = Quaternion.Euler(60f, 0f, 0f);
                }
                else
                {
                    Transform h = works.Part("Hook", "hook", works.Opaque, pivot).transform;
                    h.localPosition = new Vector3(0f, -length - 0.05f, 0f);
                    h.localScale = Vector3.one * 1.6f;
                }
                swingers.Add(new Swinger { Pivot = pivot, Degrees = 3f + i, Period = 3.4f + i * 0.7f, Phase = i * 1.1f });
            }
        }

        private void Clutter(float back, float left, float right)
        {
            Place("anvil", new Vector3(max.x - 1.0f, works.FloorY, back - 0.5f), 200f, 1.3f);
            Place("ore", new Vector3(min.x + 3.0f, works.FloorY, back - 0.45f), 20f, 1.4f);
            Place("ore", new Vector3(min.x + 3.5f, works.FloorY, back - 0.4f), 80f, 1.1f);
            Place("ore", new Vector3(max.x - 2.0f, works.FloorY, back - 0.35f), 140f, 1.2f);
            Place("anvil", new Vector3(left + 0.5f, works.FloorY, min.z + 1.0f), 90f, 1.2f);
        }

        private void Place(string mesh, Vector3 at, float yaw, float scale)
        {
            Transform t = works.Part(mesh, mesh, works.Opaque, root).transform;
            t.position = at;
            t.rotation = Quaternion.Euler(0f, yaw, 0f);
            t.localScale = Vector3.one * scale;
        }

        private void MakeHammer(Vector3 at)
        {
            hammer = new Hammer();
            Transform frame = works.Part("Steam hammer", "hammer-frame", works.Opaque, root).transform;
            frame.position = at;
            frame.localScale = Vector3.one * 0.9f;
            hammer.Head = works.Part("Hammer head", "hammer-head", works.Opaque, frame).transform;
            hammer.Top = 1.7f;
            hammer.Bottom = 0.28f;
            hammer.Head.localPosition = new Vector3(0f, hammer.Top, 0f);
            hammer.SparkMat = works.FxCopy();
            for (int i = 0; i < 8; i++)
            {
                Transform s = works.Part("Hammer spark", "spark", hammer.SparkMat, frame).transform;
                s.gameObject.SetActive(false);
                hammer.Sparks.Add(s);
            }
            GameObject lamp = new GameObject("Hammer flash");
            lamp.transform.SetParent(frame, false);
            lamp.transform.localPosition = new Vector3(0f, 0.6f, -0.5f);
            hammer.Flash = lamp.AddComponent<Light>();
            hammer.Flash.type = LightType.Point;
            hammer.Flash.color = new Color(1f, 0.6f, 0.2f);
            hammer.Flash.range = 3f;
            hammer.Flash.intensity = 0f;
            hammer.Flash.shadows = LightShadows.None;
            Material m = works.FxCopy();
            Transform glow = works.Part("Billet", "glow", m, frame).transform;
            glow.localPosition = new Vector3(0f, 0.3f, -0.05f);
            glow.localRotation = Quaternion.Euler(70f, 0f, 0f);
            glow.localScale = Vector3.one * 0.7f;
            m.color = new Color(1f, 0.65f, 0.25f, 0.8f);
        }

        internal void Update(float t)
        {
            foreach (GameObject chef in Content.Chefs)
            {
                if (chef != null && !chefPools.ContainsKey(chef))
                {
                    chefPools[chef] = gloom.Light(chef.transform, 2.1f, 0.5f);
                }
            }
            foreach (Forge f in forges)
            {
                UpdateForge(f, t);
            }
            for (int i = 0; i < motes.Count; i++)
            {
                float seed = i * 12.9898f;
                float life = 5f + (i % 5);
                float q = ((t + i * 1.37f) % life) / life;
                int gen = (int)((t + i * 1.37f) / life);
                float rx = Mathf.Repeat(Mathf.Sin(seed + gen * 7.1f) * 43758.5f, 1f);
                float rz = Mathf.Repeat(Mathf.Sin(seed * 1.7f + gen * 3.3f) * 24634.6f, 1f);
                Vector3 p = new Vector3(Mathf.Lerp(min.x - 0.5f, max.x + 0.5f, rx), works.FloorY + 0.2f + q * 3.4f, Mathf.Lerp(min.z, max.z + 0.5f, rz));
                p.x += Mathf.Sin(t * 1.3f + i) * 0.25f * q;
                motes[i].position = p;
                motes[i].localScale = Vector3.one * (0.09f + 0.05f * Mathf.Sin(t * 5f + i)) * (1f - q * 0.6f);
                Works.Face(motes[i]);
            }
            moteMat.color = new Color(1f, 0.7f, 0.35f, 0.85f);
            foreach (Swinger s in swingers)
            {
                float a = Mathf.Sin((t + s.Phase) * Mathf.PI * 2f / s.Period) * s.Degrees;
                s.Pivot.localRotation = Quaternion.Euler(a * 0.4f, 0f, a);
            }
            foreach (Gauge g in gauges)
            {
                float a = -60f + 120f * Works.Noise(t * 0.6f, g.Seed) + 6f * Mathf.Sin(t * 19f + g.Seed);
                g.Needle.localRotation = Quaternion.Euler(0f, 0f, a);
            }
            foreach (Puff p in puffs)
            {
                float q = ((t + p.Offset) % p.Period) / p.Period;
                bool on = q < 0.6f;
                if (p.Smoke.gameObject.activeSelf != on)
                {
                    p.Smoke.gameObject.SetActive(on);
                }
                if (on)
                {
                    float k = q / 0.6f;
                    p.Smoke.position = p.From + p.Drift * k;
                    p.Smoke.localScale = Vector3.one * (0.25f + 0.7f * k);
                    p.Mat.color = new Color(1f, 0.95f, 0.9f, 0.6f * (1f - k));
                    Works.Face(p.Smoke);
                }
            }
            UpdateHammer(t);
        }

        private void UpdateForge(Forge f, float t)
        {
            if (f.Station == null)
            {
                return;
            }
            bool cooking = Kitchen.ItemOn(f.Station) != null;
            float flick = 0.8f + 0.35f * Works.Noise(t * 4f, f.Seed);
            float pump = cooking ? 1.6f : 0.6f;
            float b = Mathf.Sin((t + f.Seed) * Mathf.PI * 2f * pump * 0.5f);
            f.Bag.localScale = new Vector3(0.75f, 0.6f + 0.4f * (b * 0.5f + 0.5f), 0.7f);
            f.Top.localPosition = new Vector3(0f, 0.04f + 0.1f * (b * 0.5f + 0.5f), -0.26f);
            f.Top.localRotation = Quaternion.Euler(-8f * (b * 0.5f + 0.5f), 0f, 0f);
            float blow = Mathf.Clamp01(-Mathf.Cos((t + f.Seed) * Mathf.PI * 2f * pump * 0.5f));
            float heat = (cooking ? 0.85f : 0.5f) + 0.25f * blow;
            f.CoalMat.color = new Color(1f, 0.55f + 0.25f * blow, 0.2f, Mathf.Clamp01(heat * flick));
            f.Coals.localScale = Vector3.one * (0.7f + 0.15f * heat);
            f.Pool.Strength = 0.35f + 0.3f * heat;
            f.Pool.Warmth = new Color(1f, 0.45f, 0.12f, 0.15f + 0.2f * heat);
            for (int i = 0; i < f.Sparks.Count; i++)
            {
                float life = cooking ? 0.8f : 1.6f;
                float q = ((t + i * 0.29f + f.Seed) % life) / life;
                Transform s = f.Sparks[i];
                s.position = f.Coals.position + new Vector3(Mathf.Sin(i * 2.1f + f.Seed) * 0.18f, q * (cooking ? 1.1f : 0.6f), Mathf.Cos(i * 1.3f) * 0.15f);
                s.localScale = Vector3.one * (cooking ? 0.11f : 0.07f) * (1f - q * 0.7f);
                Works.Face(s);
            }
            f.SparkMat.color = new Color(1f, 0.8f, 0.45f, cooking ? 0.95f : 0.6f);
        }

        private void UpdateHammer(float t)
        {
            if (hammer == null)
            {
                return;
            }
            const float period = 3.2f;
            float q = (t % period) / period;
            float y;
            if (q < 0.55f)
            {
                y = Mathf.Lerp(hammer.Bottom, hammer.Top, Ease.InOut(q / 0.55f));
            }
            else if (q < 0.8f)
            {
                y = hammer.Top + 0.03f * Mathf.Sin(q * 80f);
            }
            else
            {
                float k = (q - 0.8f) / 0.2f;
                y = Mathf.Lerp(hammer.Top, hammer.Bottom, k * k);
            }
            hammer.Head.localPosition = new Vector3(0f, y, 0f);
            float since = q < 0.3f ? q * period : -1f;
            bool burst = since >= 0f && since < 0.45f;
            hammer.Flash.intensity = burst ? 4f * (1f - since / 0.45f) : 0f;
            for (int i = 0; i < hammer.Sparks.Count; i++)
            {
                Transform s = hammer.Sparks[i];
                if (s.gameObject.activeSelf != burst)
                {
                    s.gameObject.SetActive(burst);
                }
                if (!burst)
                {
                    continue;
                }
                float k = since / 0.45f;
                float a = i * 0.785f;
                s.localPosition = new Vector3(Mathf.Cos(a) * 0.9f * k, 0.32f + 1.2f * k - 1.6f * k * k, Mathf.Sin(a) * 0.5f * k - 0.1f);
                s.localScale = Vector3.one * 0.14f * (1f - k);
                Works.Face(s);
            }
            hammer.SparkMat.color = new Color(1f, 0.85f, 0.5f, 1f);
        }
    }
}

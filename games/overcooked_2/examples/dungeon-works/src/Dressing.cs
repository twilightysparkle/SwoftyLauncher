using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;
using UnityEngine.Rendering;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace DungeonWorks
{
    internal sealed class Dressing
    {
        internal const int MaxTorchLights = 4;
        private const int Motes = 36;

        private static readonly string[] Wizardry =
        {
            "mat_wizard_book_01", "mat_wizard_book_02", "mat_wizard_book_03", "mat_wizard_book_04", "mat_wizard_shelf_01",
            "mat_wizard_flask_01", "mat_wizard_picture_01", "mat_wizard_picture_02", "mat_wizard_picture_03",
            "mat_wizard_banner_01", "mat_wizard_candelabra_01", "mat_NPC_wizardclothes_01", "mat_NPC_wizardhat_01",
            "mat_NPC_head_beard", "mat_NPC_head_middle_eastern", "mat_pfx_wizardshool_bg_01", "mat_wizard_windowgodray_01",
            "mat_sk_spice_rack_01", "mat_pfx_sparkles_01", "mat_pfx_glow_01",
        };

        private static readonly string[] Floors = { "mat_wizard_stonetile_01", "mat_wizard_stonetile_02", "mat_old_tiles" };
        private static readonly string[] Walls = { "mat_Wizard_WallTile_3_1", "mat_Wizard_WallTile_3_2", "mat_Wizard_WallTile_02_15x15", "mat_wizard_stonewall_02" };
        private static readonly string[] Blocks = { "mat_wizard_stoneblock_01", "mat_wizard_stoneblock_02", "mat_wizard_stoneblock_02_no_depth" };

        private readonly Works works;
        private readonly Transform root;
        private readonly Transform fixedRoot;
        private Mesh moteMesh;
        private Vector3[] moteVerts;
        private readonly List<Torch> torches = new List<Torch>();
        private readonly List<Swinger> swingers = new List<Swinger>();
        private readonly List<Drip> drips = new List<Drip>();
        private readonly List<KeyValuePair<Light, float>> dimmed = new List<KeyValuePair<Light, float>>();
        private readonly List<Light> switchedOff = new List<Light>();
        private readonly List<Mote> motes = new List<Mote>();
        private readonly Dictionary<GameObject, GloomLight> chefPools = new Dictionary<GameObject, GloomLight>();
        private readonly Gloom gloom;
        private readonly Bounds room;
        private readonly float floorY;
        private readonly float backZ;
        private readonly float leftX;
        private readonly float rightX;
        private Material moteMat;
        private Texture2D night;
        private readonly Color ambientSky;
        private readonly Color ambientEquator;
        private readonly Color ambientGround;
        private readonly Color ambientLight;

        private sealed class Torch
        {
            internal Transform Flame;
            internal Transform Halo;
            internal Material HaloMat;
            internal Light Light;
            internal GloomLight Pool;
            internal GloomLight Glare;
            internal float Seed;
            internal float Base;
        }

        private sealed class Mote
        {
            internal Vector3 Home;
            internal float Seed;
            internal float Size;
        }

        private sealed class Swinger
        {
            internal Transform Pivot;
            internal float Degrees;
            internal float Period;
            internal float Phase;
            internal float Twist;
        }

        private sealed class Drip
        {
            internal Transform Drop;
            internal Transform Ring;
            internal Material RingMat;
            internal Vector3 Floor;
            internal float Height;
            internal float Period;
            internal float Offset;
        }

        internal Dressing(Works works)
        {
            this.works = works;
            root = new GameObject("Dungeon dressing").transform;
            root.SetParent(works.transform, false);
            fixedRoot = new GameObject("Dungeon dressing fixed").transform;
            fixedRoot.SetParent(root, false);
            ambientSky = RenderSettings.ambientSkyColor;
            ambientEquator = RenderSettings.ambientEquatorColor;
            ambientGround = RenderSettings.ambientGroundColor;
            ambientLight = RenderSettings.ambientLight;
            Restyle();
            Mood();
            Bounds b = Stage.StationBounds(Stage.Stations());
            room = b;
            Vector3 centre = new Vector3(b.center.x, b.min.y, b.center.z);
            float floor = b.min.y;
            floorY = floor;
            float back = Wall(centre + Vector3.up * 2.6f, Vector3.forward, b.max.z + 0.3f);
            float left = Wall(centre + Vector3.up * 2.6f + Vector3.forward * 1.5f, Vector3.left, b.min.x - 0.3f);
            float right = Wall(centre + Vector3.up * 2.6f + Vector3.forward * 1.5f, Vector3.right, b.max.x + 0.3f);
            backZ = back;
            leftX = left;
            rightX = right;
            gloom = new Gloom(new Color(0.02f, 0.035f, 0.08f));
            gloom.Amount = 0.38f;
            gloom.Outside = 0.86f;
            float zMin = b.min.z - 0.1f;
            float zMax = back;
            Bounds area = new Bounds(new Vector3((left + right) / 2f, floor, (zMin + zMax) / 2f), new Vector3(right - left, 0.1f, zMax - zMin));
            gloom.Room(area, 1.1f);
            works.Gloom = gloom;
            AddTorch(new Vector3(centre.x - 2.6f, floor + 2.75f, back - 0.04f), Vector3.back, true);
            AddTorch(new Vector3(centre.x + 2.6f, floor + 2.75f, back - 0.04f), Vector3.back, true);
            AddTorch(new Vector3(left + 0.04f, floor + 2.5f, centre.z + 1.6f), Vector3.right, false);
            AddTorch(new Vector3(right - 0.04f, floor + 2.5f, centre.z + 1.6f), Vector3.left, false);
            Bars(back);
            Web(new Vector3(left + 0.05f, floor + 4.2f, back - 0.05f), 45f);
            Web(new Vector3(right - 0.05f, floor + 4.2f, back - 0.05f), -45f);
            Drips(floor);
            MakeMotes();
            works.Ctx.Log.Info("dungeon dressing: back wall z " + back.ToString("0.0") + ", sides " + left.ToString("0.0") + " / " + right.ToString("0.0") + ", " + torches.Count + " torches, " + drips.Count + " drips, dimmed " + dimmed.Count + " lights, switched off " + switchedOff.Count);
        }

        internal void Settle(List<Cell> bars, Divider divider)
        {
            if (divider.Found)
            {
                Decorate(bars, divider);
            }
            StaticBatchingUtility.Combine(fixedRoot.gameObject);
        }

        private void Decorate(List<Cell> bars, Divider divider)
        {
            bars.Sort((x, y) => Mathf.Abs(x.X).CompareTo(Mathf.Abs(y.X)) != 0 ? Mathf.Abs(x.X).CompareTo(Mathf.Abs(y.X)) : x.X.CompareTo(y.X));
            int lit = 0;
            Vector3 front = -divider.Back;
            foreach (Cell c in bars)
            {
                if (lit >= 2)
                {
                    break;
                }
                Vector3 post = Kitchen.PosOf(c, divider.Floor + 1.75f) + divider.Back * (Divider.BarsZ - 0.12f);
                AddTorch(post, front, true);
                lit++;
            }
            if (bars.Count >= 3)
            {
                Cell far = bars[bars.Count - 1];
                Cell other = bars[bars.Count - 2];
                Vector3 top = Kitchen.PosOf(far, divider.Floor + 7.5f) + divider.Back * Divider.BarsZ;
                Cage(top, 7.5f - Divider.BeamY - 0.35f - 1.05f);
                Vector3 chainTop = Kitchen.PosOf(other, divider.Floor + 7.5f) + divider.Back * Divider.BarsZ;
                Chain(chainTop, 7.5f - Divider.BeamY - 0.5f, 0.7f);
                GutterDrip(Kitchen.PosOf(bars[0], divider.Floor + Rat.Gutter + 0.01f));
            }
        }

        private void Restyle()
        {
            string art = Path.Combine(works.Ctx.Directory, "art");
            Texture2D floorTex = Assets.Texture(Path.Combine(art, "floor.png"));
            Texture2D wallTex = Assets.Texture(Path.Combine(art, "wall.png"));
            Texture2D blockTex = Assets.Texture(Path.Combine(art, "block.png"));
            int n = 0;
            foreach (string m in Floors)
            {
                n += Scenery.Restyle(m, floorTex, 1f, Color.white);
            }
            foreach (string m in Walls)
            {
                n += Scenery.Restyle(m, wallTex, 1f, Color.white);
            }
            foreach (string m in Blocks)
            {
                n += Scenery.Restyle(m, blockTex, 1f, Color.white);
            }
            night = new Texture2D(4, 8, TextureFormat.RGB24, false);
            for (int y = 0; y < 8; y++)
            {
                Color c = Color.Lerp(new Color(0.03f, 0.04f, 0.08f), new Color(0.09f, 0.12f, 0.2f), y / 7f);
                for (int x = 0; x < 4; x++)
                {
                    night.SetPixel(x, y, c);
                }
            }
            night.Apply();
            n += Scenery.Restyle("mat_wizard_window_view_01", night, 1f, Color.white);
            int hidden = 0;
            foreach (string m in Wizardry)
            {
                hidden += Scenery.HideMaterial(m);
            }
            works.Ctx.Log.Info("dungeon dressing: restyled " + n + " meshes, hid " + hidden + " wizard meshes");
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

        private void Mood()
        {
            RenderSettings.ambientSkyColor = Tint(ambientSky, 0.6f);
            RenderSettings.ambientEquatorColor = Tint(ambientEquator, 0.55f);
            RenderSettings.ambientGroundColor = Tint(ambientGround, 0.5f);
            RenderSettings.ambientLight = Tint(ambientLight, 0.6f);
            foreach (Light l in Object.FindObjectsOfType<Light>())
            {
                if (!l.enabled)
                {
                    continue;
                }
                if (l.type != LightType.Directional && l.color.b > l.color.r)
                {
                    l.enabled = false;
                    switchedOff.Add(l);
                    continue;
                }
                float keep = l.type == LightType.Directional ? 0.6f : 0.9f;
                dimmed.Add(new KeyValuePair<Light, float>(l, l.intensity));
                l.intensity *= keep;
            }
        }

        private static Color Tint(Color c, float k)
        {
            return new Color(c.r * k * 0.9f, c.g * k * 1.0f, c.b * k * 1.15f, c.a);
        }

        internal void Restore()
        {
            RenderSettings.ambientSkyColor = ambientSky;
            RenderSettings.ambientEquatorColor = ambientEquator;
            RenderSettings.ambientGroundColor = ambientGround;
            RenderSettings.ambientLight = ambientLight;
            foreach (KeyValuePair<Light, float> p in dimmed)
            {
                if (p.Key != null && p.Value >= 0f)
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
            if (moteMat != null)
            {
                Object.Destroy(moteMat);
            }
            if (moteMesh != null)
            {
                Object.Destroy(moteMesh);
            }
            if (night != null)
            {
                Object.Destroy(night);
            }
        }

        private void AddTorch(Vector3 at, Vector3 facing, bool lit)
        {
            int i = torches.Count;
            Transform holder = works.Part("Torch", "torch", works.Opaque, fixedRoot).transform;
            holder.position = at;
            holder.rotation = Quaternion.LookRotation(facing);
            holder.localScale = Vector3.one * 1.6f;
            Transform flame = Glow.Prop("Flame", works.Mesh("flame"), works.Fx, root).transform;
            flame.position = holder.TransformPoint(new Vector3(0f, 0.47f, 0.37f));
            Material haloMat = new Material(works.Fx);
            Transform halo = Glow.Prop("Halo", works.Mesh("glow"), haloMat, root).transform;
            halo.position = flame.position + Vector3.up * 0.25f;
            Light light = null;
            if (lit && LitCount() < MaxTorchLights)
            {
                GameObject lightGo = new GameObject("Torch light");
                lightGo.transform.SetParent(root, false);
                lightGo.transform.position = flame.position + facing * 0.45f + Vector3.up * 0.2f;
                light = lightGo.AddComponent<Light>();
                light.type = LightType.Point;
                light.color = new Color(1f, 0.6f, 0.26f);
                light.range = 5.5f;
                light.intensity = 2.8f;
                light.shadows = LightShadows.None;
                light.renderMode = LightRenderMode.ForcePixel;
            }
            Vector3 ground = new Vector3(flame.position.x, floorY, flame.position.z) + facing * 1.1f;
            GloomLight pool = gloom.Light(ground, 2.9f, 0.85f);
            pool.Warmth = new Color(1f, 0.55f, 0.2f, 0.13f);
            GloomLight glare = gloom.Light(flame.position, 1.1f, 1f);
            glare.Warmth = new Color(1f, 0.6f, 0.25f, 0.18f);
            torches.Add(new Torch { Flame = flame, Halo = halo, HaloMat = haloMat, Light = light, Pool = pool, Glare = glare, Seed = i * 7.31f, Base = light != null ? light.intensity : 0f });
        }

        private int LitCount()
        {
            int n = 0;
            foreach (Torch t in torches)
            {
                if (t.Light != null)
                {
                    n++;
                }
            }
            return n;
        }

        private void MakeMotes()
        {
            moteMat = new Material(works.Fx);
            moteMat.color = new Color(1f, 0.85f, 0.6f, 0.7f);
            Rng rng = new Rng(G.Hash(works.LevelId + "/motes"));
            for (int i = 0; i < Motes; i++)
            {
                Vector3 home = new Vector3(Mathf.Lerp(leftX + 0.5f, rightX - 0.5f, rng.Value()), floorY + 0.6f + rng.Value() * 2.6f, Mathf.Lerp(room.min.z, backZ - 0.3f, rng.Value()));
                motes.Add(new Mote { Home = home, Seed = rng.Value() * 100f, Size = 0.05f + rng.Value() * 0.06f });
            }
            Vector2[] quad = works.Mesh("dust").uv;
            moteVerts = new Vector3[Motes * 4];
            Vector2[] uv = new Vector2[Motes * 4];
            int[] tris = new int[Motes * 6];
            for (int i = 0; i < Motes; i++)
            {
                for (int k = 0; k < 4; k++)
                {
                    uv[i * 4 + k] = quad.Length >= 4 ? quad[k] : Vector2.zero;
                }
                tris[i * 6] = i * 4;
                tris[i * 6 + 1] = i * 4 + 2;
                tris[i * 6 + 2] = i * 4 + 1;
                tris[i * 6 + 3] = i * 4;
                tris[i * 6 + 4] = i * 4 + 3;
                tris[i * 6 + 5] = i * 4 + 2;
            }
            moteMesh = new Mesh();
            moteMesh.name = "Dust motes";
            moteMesh.MarkDynamic();
            moteMesh.vertices = moteVerts;
            moteMesh.uv = uv;
            moteMesh.triangles = tris;
            moteMesh.bounds = new Bounds(room.center, room.size + new Vector3(4f, 8f, 4f));
            Glow.Prop("Dust motes", moteMesh, moteMat, null).transform.SetParent(root, false);
        }

        private void GutterDrip(Vector3 at)
        {
            Transform drop = works.Part("Drop", "drop", works.Opaque, root).transform;
            drop.gameObject.SetActive(false);
            Material ringMat = new Material(works.Fx);
            Transform ring = Glow.Prop("Ripple", works.Mesh("ripple"), ringMat, root).transform;
            ring.position = at;
            ring.gameObject.SetActive(false);
            drips.Add(new Drip { Drop = drop, Ring = ring, RingMat = ringMat, Floor = at, Height = 5.5f, Period = 1.9f, Offset = 0.3f });
        }

        private void Bars(float back)
        {
            int n = 0;
            foreach (Transform t in Object.FindObjectsOfType<Transform>())
            {
                if (t.name.StartsWith("wizard_window_02", System.StringComparison.Ordinal) && Mathf.Abs(t.position.z - back) < 1.5f)
                {
                    Transform bars = works.Part("Window bars", "bars", works.Opaque, fixedRoot).transform;
                    bars.position = new Vector3(t.position.x, t.position.y - 2.05f, back - 0.12f);
                    n++;
                }
            }
        }

        private void Chain(Vector3 top, float length, float phase)
        {
            Transform pivot = new GameObject("Hanging chain").transform;
            pivot.SetParent(root, false);
            pivot.position = top;
            int links = Mathf.RoundToInt(length / 0.1f);
            for (int i = 0; i < links; i++)
            {
                Transform l = works.Part("Link", "chain-link", works.Opaque, pivot).transform;
                l.localPosition = new Vector3(0f, -0.1f * i, 0f);
                l.localRotation = Quaternion.Euler(0f, i % 2 == 0 ? 0f : 90f, 0f);
                l.localScale = Vector3.one * 1.5f;
            }
            Works.Merge(pivot, works.Opaque, "Hanging chain links");
            swingers.Add(new Swinger { Pivot = pivot, Degrees = 2.5f, Period = 4.1f, Phase = phase, Twist = 6f });
        }

        private void Cage(Vector3 top, float length)
        {
            Transform pivot = new GameObject("Hanging cage").transform;
            pivot.SetParent(root, false);
            pivot.position = top;
            int links = Mathf.RoundToInt(length / 0.1f);
            for (int i = 0; i < links; i++)
            {
                Transform l = works.Part("Link", "chain-link", works.Opaque, pivot).transform;
                l.localPosition = new Vector3(0f, -0.1f * i, 0f);
                l.localRotation = Quaternion.Euler(0f, i % 2 == 0 ? 0f : 90f, 0f);
                l.localScale = Vector3.one * 1.5f;
            }
            Transform cage = works.Part("Cage", "cage", works.Opaque, pivot).transform;
            cage.localPosition = new Vector3(0f, -length - 0.95f * 1.1f, 0f);
            cage.localScale = Vector3.one * 1.1f;
            Works.Merge(pivot, works.Opaque, "Hanging cage parts");
            swingers.Add(new Swinger { Pivot = pivot, Degrees = 5.5f, Period = 3.6f, Phase = 0.4f, Twist = 14f });
        }

        private void Web(Vector3 at, float yaw)
        {
            Transform w = Glow.Prop("Cobweb", works.Mesh("web"), works.Fx, fixedRoot).transform;
            w.position = at;
            w.rotation = Quaternion.Euler(0f, yaw, 0f);
            w.localScale = Vector3.one * 1.3f;
        }

        private void Drips(float floor)
        {
            List<Cell> spots = new List<Cell>();
            Rng rng = new Rng(G.Hash(works.LevelId + "/drips"));
            List<GameObject> stations = Stage.Stations();
            Bounds b = Stage.StationBounds(stations);
            Cell lo = Kitchen.CellOf(b.min);
            Cell hi = Kitchen.CellOf(b.max);
            for (int tries = 0; tries < 60 && spots.Count < 3; tries++)
            {
                Cell c = new Cell(lo.X + rng.Next(hi.X - lo.X + 1), lo.Z + rng.Next(hi.Z - lo.Z + 1));
                bool near = false;
                foreach (Cell s in spots)
                {
                    near |= Mathf.Abs(s.X - c.X) + Mathf.Abs(s.Z - c.Z) < 4;
                }
                if (!near && Kitchen.Walkable(c))
                {
                    spots.Add(c);
                }
            }
            for (int i = 0; i < spots.Count; i++)
            {
                Vector3 p = Kitchen.PosOf(spots[i], floor) + new Vector3((rng.Value() - 0.5f) * 0.5f, 0f, (rng.Value() - 0.5f) * 0.5f);
                Transform puddle = works.Part("Puddle", "puddle", works.Opaque, fixedRoot).transform;
                puddle.position = p + Vector3.up * 0.012f;
                puddle.rotation = Quaternion.Euler(0f, rng.Value() * 360f, 0f);
                Transform drop = works.Part("Drop", "drop", works.Opaque, root).transform;
                drop.gameObject.SetActive(false);
                Material ringMat = new Material(works.Fx);
                Transform ring = Glow.Prop("Ripple", works.Mesh("ripple"), ringMat, root).transform;
                ring.position = p + Vector3.up * 0.02f;
                ring.gameObject.SetActive(false);
                drips.Add(new Drip { Drop = drop, Ring = ring, RingMat = ringMat, Floor = p, Height = 6.5f, Period = 2.4f + i * 0.45f, Offset = rng.Value() * 2f });
            }
        }

        private void Chefs()
        {
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef != null && !chefPools.ContainsKey(chef))
                {
                    GloomLight l = gloom.Light(chef.transform, 2.3f, 0.6f);
                    l.Warmth = new Color(1f, 0.8f, 0.55f, 0.06f);
                    chefPools.Add(chef, l);
                }
            }
            List<GameObject> gone = null;
            foreach (KeyValuePair<GameObject, GloomLight> p in chefPools)
            {
                if (p.Key == null)
                {
                    gloom.Remove(p.Value);
                    (gone ?? (gone = new List<GameObject>())).Add(p.Key);
                }
                else
                {
                    p.Value.Strength = p.Key.activeInHierarchy ? 0.6f : 0f;
                }
            }
            if (gone != null)
            {
                foreach (GameObject g in gone)
                {
                    chefPools.Remove(g);
                }
            }
        }

        internal void Update(float round)
        {
            float t = Time.time;
            Camera cam = Kitchen.Camera;
            foreach (Torch tc in torches)
            {
                float n = Mathf.PerlinNoise(t * 3.1f + tc.Seed, tc.Seed * 0.37f);
                float m = Mathf.PerlinNoise(t * 9.7f + tc.Seed * 2f, 1.3f);
                float flicker = 0.78f + 0.3f * n + 0.12f * m;
                if (tc.Light != null)
                {
                    tc.Light.intensity = tc.Base * flicker;
                }
                tc.Pool.Strength = 0.62f + 0.22f * flicker;
                tc.Pool.Radius = 2.7f + 0.3f * n;
                tc.Glare.Radius = 0.95f + 0.25f * flicker;
                if (cam != null)
                {
                    Vector3 to = cam.transform.position - tc.Flame.position;
                    to.y = 0f;
                    if (to.sqrMagnitude > 0.01f)
                    {
                        tc.Flame.rotation = Quaternion.LookRotation(-to) * Quaternion.Euler(0f, 0f, (n - 0.5f) * 10f);
                    }
                    tc.Halo.rotation = Quaternion.LookRotation(tc.Halo.position - cam.transform.position);
                }
                tc.Flame.localScale = new Vector3(1f + (m - 0.5f) * 0.15f, 0.85f + 0.35f * n, 1f);
                tc.Halo.localScale = Vector3.one * (1.5f + 0.25f * n);
                tc.HaloMat.color = new Color(1f, 1f, 1f, 0.55f + 0.3f * m);
            }
            if (cam != null && moteMesh != null)
            {
                Vector3 right = cam.transform.right;
                Vector3 up = cam.transform.up;
                for (int i = 0; i < motes.Count; i++)
                {
                    Mote mo = motes[i];
                    float a = t * 0.11f + mo.Seed;
                    Vector3 drift = new Vector3(Mathf.PerlinNoise(a, 0.3f) - 0.5f, Mathf.Repeat(t * 0.05f + mo.Seed * 0.01f, 1f) * 0.8f - 0.4f, Mathf.PerlinNoise(0.7f, a) - 0.5f) * 1.6f;
                    Vector3 c = mo.Home + drift;
                    float tw = 0.5f + 0.5f * Mathf.Sin(t * 1.3f + mo.Seed);
                    float h = mo.Size * (0.6f + 0.6f * tw) * 0.5f;
                    Vector3 r = right * h;
                    Vector3 u = up * h;
                    moteVerts[i * 4] = c - r - u;
                    moteVerts[i * 4 + 1] = c + r - u;
                    moteVerts[i * 4 + 2] = c + r + u;
                    moteVerts[i * 4 + 3] = c - r + u;
                }
                moteMesh.vertices = moteVerts;
            }
            Chefs();
            foreach (Swinger s in swingers)
            {
                float a = Mathf.Sin((t / s.Period + s.Phase) * Mathf.PI * 2f);
                float b = Mathf.Sin((t / (s.Period * 1.7f) + s.Phase) * Mathf.PI * 2f);
                s.Pivot.localRotation = Quaternion.Euler(a * s.Degrees, b * s.Twist, b * s.Degrees * 0.5f);
            }
            foreach (Drip d in drips)
            {
                float q = (t + d.Offset) % d.Period;
                const float Fall = 1.05f;
                if (q < Fall)
                {
                    float p = q / Fall;
                    d.Drop.gameObject.SetActive(true);
                    d.Drop.position = d.Floor + Vector3.up * (d.Height * (1f - p * p));
                    d.Ring.gameObject.SetActive(false);
                }
                else
                {
                    d.Drop.gameObject.SetActive(false);
                    float p = (q - Fall) / 0.9f;
                    bool show = p < 1f;
                    if (d.Ring.gameObject.activeSelf != show)
                    {
                        d.Ring.gameObject.SetActive(show);
                    }
                    if (show)
                    {
                        d.Ring.localScale = Vector3.one * (0.15f + 0.85f * Ease.InOut(p));
                        d.RingMat.color = new Color(1f, 1f, 1f, 0.9f * (1f - p));
                    }
                }
            }
        }
    }
}

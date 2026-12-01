using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;
using Object = UnityEngine.Object;

namespace ClockworkWorks
{
    internal sealed class Dressing
    {
        private const int Motes = 44;

        private static readonly string[] Wizardry =
        {
            "mat_wizard_book_01", "mat_wizard_book_02", "mat_wizard_book_03", "mat_wizard_book_04", "mat_wizard_shelf_01",
            "mat_wizard_picture_01", "mat_wizard_banner_01", "mat_wizard_candelabra_01", "mat_wizard_longtable_01",
            "mat_NPC_wizardclothes_01", "mat_NPC_wizardhat_01", "mat_NPC_head_beard", "mat_NPC_head_dora", "mat_NPC_head_dora_blonde_01",
            "mat_NPC_head_hispanic_01", "mat_NPC_head_male_asian", "mat_NPC_head_middle_eastern", "mat_NPC_head_mike",
            "mat_NPC_head_specs", "mat_NPC_head_wizard_boy", "mat_pigeon_01", "mat_throne_picture_01", "mat_pfx_sparkles_01",
            "mat_mine_torch_01", "Fire", "FireSmoke", "mat_pfx_embers_01", "PoshTable_Texture",
        };

        private static readonly string[] Floors = { "mat_wizard_stonetile_01" };
        private static readonly string[] Walls = { "mat_Wizard_WallTile_3_1", "mat_wizard_stonewall_01" };
        private static readonly string[] Blocks = { "mat_wizard_stoneblock_01", "mat_wizard_stoneblock_02", "mat_wizard_stoneblock_02_no_depth", "mat_wizard_stoneblock_03" };

        private readonly Works works;
        private readonly Transform root;
        private readonly List<Transform> gears = new List<Transform>();
        private readonly List<float> gearSpeeds = new List<float>();
        private readonly List<Quaternion> gearRests = new List<Quaternion>();
        private readonly List<Transform> halos = new List<Transform>();
        private readonly List<Light> lampLights = new List<Light>();
        private readonly List<Transform> motes = new List<Transform>();
        private readonly List<Vector3> moteHomes = new List<Vector3>();
        private readonly List<KeyValuePair<Light, Color>> recoloured = new List<KeyValuePair<Light, Color>>();
        private readonly List<KeyValuePair<Light, float>> dimmed = new List<KeyValuePair<Light, float>>();
        private readonly Color ambientSky;
        private readonly Color ambientEquator;
        private readonly Color ambientGround;
        private readonly Color ambientLight;
        private Material haloMat;
        private Material bulbMat;
        private Material moteMat;

        internal Dressing(Works works)
        {
            this.works = works;
            root = new GameObject("Clock tower dressing").transform;
            root.SetParent(works.transform, false);
            ambientSky = RenderSettings.ambientSkyColor;
            ambientEquator = RenderSettings.ambientEquatorColor;
            ambientGround = RenderSettings.ambientGroundColor;
            ambientLight = RenderSettings.ambientLight;
            haloMat = new Material(works.Fx);
            haloMat.color = new Color(1f, 0.78f, 0.45f, 0.5f);
            bulbMat = new Material(works.Fx);
            bulbMat.color = new Color(1f, 0.92f, 0.7f, 1f);
            moteMat = new Material(works.Fx);
            moteMat.color = new Color(1f, 0.96f, 0.88f, 0.55f);
            List<Vector3> torchSpots = Spots("torch");
            List<Quaternion> torchTurns = Turns("torch");
            List<Vector3> pictureSpots = Spots("picture");
            List<Quaternion> pictureTurns = Turns("picture");
            List<Vector3> bannerSpots = Spots("banner");
            Restyle();
            Mood();
            Bounds b = Stage.StationBounds(Stage.Stations());
            for (int i = 0; i < torchSpots.Count; i++)
            {
                Lamp(torchSpots[i], b.center, i);
            }
            for (int i = 0; i < pictureSpots.Count; i++)
            {
                Vector3 inward = b.center - pictureSpots[i];
                inward.y = 0f;
                Vector3 n = Mathf.Abs(inward.x) > Mathf.Abs(inward.z) ? new Vector3(Mathf.Sign(inward.x), 0f, 0f) : new Vector3(0f, 0f, Mathf.Sign(inward.z));
                Gear(pictureSpots[i] + n * 0.08f, n, 0.85f, 14f * (i % 2 == 0 ? 1f : -1f));
                Gear(pictureSpots[i] + n * 0.12f + Vector3.up * 0.95f + Vector3.Cross(Vector3.up, n) * 0.85f, n, 0.5f, -14f * 0.85f / 0.5f * (i % 2 == 0 ? 1f : -1f));
            }
            for (int i = 0; i < bannerSpots.Count; i++)
            {
                Gear(bannerSpots[i] + Vector3.back * 0.1f, Vector3.back, 0.55f, (i % 2 == 0 ? 20f : -20f));
            }
            MakeMotes(b);
            works.Ctx.Log.Info("clock tower dressing: " + torchSpots.Count + " lamps, " + gears.Count + " gears, " + motes.Count + " flour motes, recoloured " + recoloured.Count + " lights, dimmed " + dimmed.Count + " (" + pictureTurns.Count + "/" + torchTurns.Count + ")");
        }

        private static List<Vector3> Spots(string name)
        {
            List<Vector3> list = new List<Vector3>();
            foreach (GameObject g in Scenery.Find(name))
            {
                Renderer r = g.GetComponentInChildren<Renderer>();
                Vector3 p = r != null ? r.bounds.center : g.transform.position;
                bool near = false;
                foreach (Vector3 q in list)
                {
                    if ((q - p).magnitude < 0.6f)
                    {
                        near = true;
                    }
                }
                if (!near)
                {
                    list.Add(p);
                }
            }
            return list;
        }

        private static List<Quaternion> Turns(string name)
        {
            List<Quaternion> list = new List<Quaternion>();
            foreach (GameObject g in Scenery.Find(name))
            {
                list.Add(g.transform.rotation);
            }
            return list;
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
            Texture2D dawn = new Texture2D(4, 8, TextureFormat.RGB24, false);
            for (int y = 0; y < 8; y++)
            {
                Color c = Color.Lerp(new Color(1f, 0.62f, 0.32f), new Color(0.42f, 0.32f, 0.6f), y / 7f);
                for (int x = 0; x < 4; x++)
                {
                    dawn.SetPixel(x, y, c);
                }
            }
            dawn.Apply();
            n += Scenery.Restyle("mat_wizard_window_view_01", dawn, 1f, Color.white);
            int hidden = 0;
            foreach (string m in Wizardry)
            {
                hidden += Scenery.HideMaterial(m);
            }
            works.Ctx.Log.Info("clock tower dressing: restyled " + n + " meshes, hid " + hidden + " wizard meshes");
        }

        private static Color Warm(Color c, float k)
        {
            return new Color(c.r * k * 1.15f, c.g * k * 0.98f, c.b * k * 0.78f, c.a);
        }

        private void Mood()
        {
            RenderSettings.ambientSkyColor = Warm(ambientSky, 1.05f);
            RenderSettings.ambientEquatorColor = Warm(ambientEquator, 1.05f);
            RenderSettings.ambientGroundColor = Warm(ambientGround, 1.0f);
            RenderSettings.ambientLight = Warm(ambientLight, 1.05f);
            foreach (Light l in Object.FindObjectsOfType<Light>())
            {
                if (!l.enabled)
                {
                    continue;
                }
                if (l.type != LightType.Directional && l.color.b > l.color.r)
                {
                    recoloured.Add(new KeyValuePair<Light, Color>(l, l.color));
                    l.color = new Color(1f, 0.74f, 0.42f);
                    dimmed.Add(new KeyValuePair<Light, float>(l, l.intensity));
                    l.intensity *= 0.7f;
                }
                else if (l.type == LightType.Directional)
                {
                    recoloured.Add(new KeyValuePair<Light, Color>(l, l.color));
                    l.color = Color.Lerp(l.color, new Color(1f, 0.82f, 0.6f), 0.6f);
                }
            }
        }

        private void Lamp(Vector3 at, Vector3 centre, int index)
        {
            Vector3 toWall = at - centre;
            toWall.y = 0f;
            toWall = Mathf.Abs(toWall.x) > Mathf.Abs(toWall.z) ? new Vector3(Mathf.Sign(toWall.x), 0f, 0f) : new Vector3(0f, 0f, Mathf.Sign(toWall.z));
            Transform lamp = works.Part("Lamp", "lamp", works.Opaque, root, at - toWall * 0.35f + Vector3.up * 0.2f, Vector3.zero);
            lamp.rotation = Quaternion.LookRotation(toWall);
            Transform bulb = works.Part("Bulb", "bulb", bulbMat, lamp, new Vector3(0f, -0.21f, 0f), Vector3.zero);
            Transform halo = works.Part("Halo", "glow", haloMat, root, bulb.position, Vector3.zero, 1.1f);
            halos.Add(halo);
            if (index < 4)
            {
                GameObject lg = new GameObject("Lamp light");
                lg.transform.SetParent(root, false);
                lg.transform.position = bulb.position - toWall * 0.3f;
                Light l = lg.AddComponent<Light>();
                l.type = LightType.Point;
                l.color = new Color(1f, 0.72f, 0.4f);
                l.range = 5.5f;
                l.intensity = 1.6f;
                l.shadows = LightShadows.None;
                lampLights.Add(l);
            }
        }

        private void Gear(Vector3 at, Vector3 normal, float scale, float speed)
        {
            Transform g = works.Part("Wall gear", "big-gear", works.Opaque, root, at, Vector3.zero, scale);
            Quaternion rest = Quaternion.LookRotation(normal);
            g.rotation = rest;
            gears.Add(g);
            gearSpeeds.Add(speed);
            gearRests.Add(rest);
        }

        private void MakeMotes(Bounds b)
        {
            Rng rng = new Rng(G.Hash(works.LevelId + "/flour"));
            for (int i = 0; i < Motes; i++)
            {
                Vector3 home = new Vector3(b.min.x - 1f + rng.Value() * (b.size.x + 2f), b.min.y + 0.8f + rng.Value() * 2.6f, b.min.z + rng.Value() * (b.size.z + 1.5f));
                Transform m = works.Part("Flour", "mote", moteMat, root, home, Vector3.zero, 0.05f + 0.06f * rng.Value());
                motes.Add(m);
                moteHomes.Add(home);
            }
        }

        internal void Update(float round)
        {
            float t = Time.time;
            for (int i = 0; i < gears.Count; i++)
            {
                gears[i].rotation = gearRests[i] * Quaternion.Euler(0f, 0f, t * gearSpeeds[i]);
            }
            Camera cam = Kitchen.Camera;
            Quaternion face = cam != null ? cam.transform.rotation : Quaternion.identity;
            for (int i = 0; i < halos.Count; i++)
            {
                halos[i].rotation = face;
                float flicker = 1f + 0.06f * Mathf.Sin(t * 7.3f + i * 1.7f) + 0.04f * Mathf.Sin(t * 13.1f + i);
                halos[i].localScale = Vector3.one * 1.1f * flicker;
            }
            for (int i = 0; i < lampLights.Count; i++)
            {
                lampLights[i].intensity = 1.6f * (1f + 0.05f * Mathf.Sin(t * 6.1f + i * 2.1f));
            }
            for (int i = 0; i < motes.Count; i++)
            {
                float s = i * 0.73f;
                Vector3 drift = new Vector3(Mathf.Sin(t * 0.21f + s) * 0.6f, Mathf.Sin(t * 0.13f + s * 1.3f) * 0.35f, Mathf.Cos(t * 0.17f + s * 0.7f) * 0.5f);
                motes[i].position = moteHomes[i] + drift;
                motes[i].rotation = face;
            }
        }

        internal void Restore()
        {
            RenderSettings.ambientSkyColor = ambientSky;
            RenderSettings.ambientEquatorColor = ambientEquator;
            RenderSettings.ambientGroundColor = ambientGround;
            RenderSettings.ambientLight = ambientLight;
            foreach (KeyValuePair<Light, Color> p in recoloured)
            {
                if (p.Key != null)
                {
                    p.Key.color = p.Value;
                }
            }
            foreach (KeyValuePair<Light, float> p in dimmed)
            {
                if (p.Key != null)
                {
                    p.Key.intensity = p.Value;
                }
            }
        }
    }
}

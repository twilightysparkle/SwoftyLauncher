using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;
using Object = UnityEngine.Object;

namespace SkyWorks
{
    internal sealed class HatchClouds : MonoBehaviour
    {
        private Transform[] wisps;
        private Material mat;
        private float seed;

        internal void Build(Works works, Cell cell)
        {
            seed = cell.X * 0.37f + cell.Z * 0.71f;
            mat = Assets.Clear(null, "#ffffff", 0.55f);
            wisps = new Transform[2];
            for (int i = 0; i < wisps.Length; i++)
            {
                wisps[i] = works.Part("Hatch wisp", "wisp", mat, transform).transform;
            }
        }

        private void Update()
        {
            if (wisps == null)
            {
                return;
            }
            float t = Time.time;
            for (int i = 0; i < wisps.Length; i++)
            {
                float worldX = transform.position.x;
                float u = Mathf.Repeat((worldX / 1.2f) * 0.5f - t * 0.18f + i * 0.37f + seed * 0.13f, 1f);
                float x = Mathf.Lerp(-0.5f, 0.5f, u);
                float z = Mathf.Sin(seed * 3f + i * 2.1f) * 0.22f;
                wisps[i].position = transform.position + new Vector3(x, 0.02f + i * 0.004f, z);
                wisps[i].rotation = Quaternion.identity;
                float edge = Mathf.Sin(u * Mathf.PI);
                wisps[i].localScale = new Vector3(1.6f, 1f, 1.1f) * (0.45f + 0.55f * edge);
            }
        }
    }

    internal sealed class Dressing
    {
        private const int Clouds = 12;

        private readonly Works works;
        private readonly List<Transform> clouds = new List<Transform>();
        private readonly List<Vector3> cloudBase = new List<Vector3>();
        private readonly List<Light> lamps = new List<Light>();
        private readonly List<Material> lampGlass = new List<Material>();
        private readonly List<Transform> swingers = new List<Transform>();
        private readonly List<GameObject> made = new List<GameObject>();
        private readonly List<KeyValuePair<Renderer, Material[]>> painted = new List<KeyValuePair<Renderer, Material[]>>();
        private Material cloudMat;
        private Bounds deck;

        internal Dressing(Works works)
        {
            this.works = works;
        }

        internal void Settle()
        {
            Bounds b = new Bounds(Vector3.zero, Vector3.zero);
            bool first = true;
            foreach (GameObject s in Kitchen.Stations)
            {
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
            Calm();
            Restyle();
            cloudMat = Assets.Clear(null, "#ffffff", 0.92f);
            Rng rng = new Rng(works.Seed + 5);
            for (int i = 0; i < Clouds; i++)
            {
                Transform c = works.Part("Cloud below", "cloud", cloudMat, null).transform;
                Vector3 at = new Vector3(deck.center.x + (rng.Value() - 0.5f) * 34f, -4.5f - rng.Value() * 4f, deck.center.z + (rng.Value() - 0.5f) * 30f);
                c.localScale = Vector3.one * (1.2f + rng.Value() * 1.6f);
                c.rotation = Quaternion.Euler(0f, rng.Value() * 360f, 0f);
                clouds.Add(c);
                cloudBase.Add(at);
                made.Add(c.gameObject);
            }
            Light(new Vector3(deck.min.x + 0.2f, 0f, deck.max.z + 0.1f));
            Light(new Vector3(deck.max.x - 0.2f, 0f, deck.max.z + 0.1f));
            works.Ctx.Log.Info("sky dressing: " + clouds.Count + " clouds below, " + lamps.Count + " lanterns over a deck of " + deck.size.ToString("F1"));
        }

        private void Calm()
        {
            int off = 0;
            foreach (GameObject root in UnityEngine.SceneManagement.SceneManager.GetActiveScene().GetRootGameObjects())
            {
                if (root.name == "FireHazard")
                {
                    root.SetActive(false);
                    off++;
                }
            }
            foreach (Transform t in Object.FindObjectsOfType<Transform>())
            {
                if (t != null && t.name == "Burners" && t.gameObject.activeSelf)
                {
                    foreach (Transform b in t)
                    {
                        Cell cell = Kitchen.CellOf(b.position);
                        if (Kitchen.Occupant(cell) == b.gameObject)
                        {
                            Kitchen.TakeOffGrid(b.gameObject);
                        }
                    }
                    t.gameObject.SetActive(false);
                    off++;
                }
            }
            foreach (Transform t in Object.FindObjectsOfType<Transform>())
            {
                if (t != null && t.name == "FireHazard" && t.gameObject.activeSelf)
                {
                    t.gameObject.SetActive(false);
                    off++;
                }
            }
            works.Ctx.Log.Info("sky dressing: put out " + off + " burner(s) and fire jet(s)");
        }

        private void Restyle()
        {
            string art = System.IO.Path.Combine(works.Ctx.Directory, "art");
            Texture2D deckTex = Assets.Texture(System.IO.Path.Combine(art, "deck.png"));
            Texture2D counterTex = Assets.Texture(System.IO.Path.Combine(art, "counter.png"));
            Texture2D envelope = Assets.Texture(System.IO.Path.Combine(art, "envelope.png"));
            int n = 0;
            n += Scenery.Restyle("mat_airballoon_floorboards_01", deckTex, 0.3f, new Color(1f, 0.97f, 0.92f));
            n += Scenery.Restyle("mat_airballoon_floorboards_03", deckTex, 0.3f, new Color(1f, 0.97f, 0.92f));
            n += Scenery.Restyle("mat_sk_countertop_dark_wood_01", counterTex, 1f, Color.white);
            n += Scenery.Restyle("mat_airballoon_balloon_01", envelope, 1f, Color.white);
            n += Scenery.Restyle("mat_airballoon_balloon_02", envelope, 1f, Color.white);
            n += Scenery.Restyle("mat_airballoon_balloon_03", envelope, 1f, Color.white);
            n += Scenery.Restyle("mat_airballoon_wing_01", envelope, 1f, new Color(0.95f, 0.92f, 0.85f));
            int counters = PaintCounters(counterTex);
            works.Ctx.Log.Info("sky dressing: restyled " + n + " scenery mesh(es) and " + counters + " counter mesh(es): teak deck, navy galley counters, striped canvas");
        }

        private int PaintCounters(Texture2D tex)
        {
            Dictionary<Material, Material> swap = new Dictionary<Material, Material>();
            int count = 0;
            foreach (GameObject s in Kitchen.Stations)
            {
                if (s == null)
                {
                    continue;
                }
                foreach (Renderer r in s.GetComponentsInChildren<Renderer>(true))
                {
                    Material[] mats = r.sharedMaterials;
                    bool changed = false;
                    for (int i = 0; i < mats.Length; i++)
                    {
                        Material m = mats[i];
                        if (m == null || !m.name.StartsWith("mat_sk_countertop", System.StringComparison.Ordinal))
                        {
                            continue;
                        }
                        Material c;
                        if (!swap.TryGetValue(m, out c))
                        {
                            c = new Material(m);
                            c.name = m.name + " (sky galley)";
                            foreach (string prop in new[] { "_MainTex", "_DiffuseMap" })
                            {
                                if (c.HasProperty(prop))
                                {
                                    c.SetTexture(prop, tex);
                                }
                            }
                            foreach (string prop in new[] { "_BumpMap", "_NormalMap" })
                            {
                                if (c.HasProperty(prop))
                                {
                                    c.SetTexture(prop, null);
                                }
                            }
                            swap[m] = c;
                        }
                        mats[i] = c;
                        changed = true;
                    }
                    if (changed)
                    {
                        painted.Add(new KeyValuePair<Renderer, Material[]>(r, r.sharedMaterials));
                        r.sharedMaterials = mats;
                        count++;
                    }
                }
            }
            return count;
        }

        private void Light(Vector3 floor)
        {
            Transform hang = new GameObject("Lantern").transform;
            hang.position = floor + new Vector3(0f, 2.6f, 0f);
            made.Add(hang.gameObject);
            Transform body = works.Part("Lantern body", "lantern", works.Opaque, hang).transform;
            body.localPosition = new Vector3(0f, -0.5f, 0f);
            Material glass = Assets.Clear(null, "#ffd27a", 0.85f);
            works.Part("Lantern glass", "lantern-glass", glass, body);
            Transform cord = works.Part("Lantern cord", "rope", works.Opaque, hang).transform;
            cord.localPosition = new Vector3(0f, -0.08f, 0f);
            cord.localScale = new Vector3(1f, 0.6f, 1f);
            GameObject lg = new GameObject("Lantern light");
            lg.transform.SetParent(body, false);
            lg.transform.localPosition = new Vector3(0f, 0.15f, 0f);
            Light l = lg.AddComponent<Light>();
            l.type = LightType.Point;
            l.color = new Color(1f, 0.78f, 0.45f);
            l.range = 3.2f;
            l.intensity = 0.8f;
            lamps.Add(l);
            lampGlass.Add(glass);
            swingers.Add(hang);
        }

        internal void Update(float t)
        {
            for (int i = 0; i < clouds.Count; i++)
            {
                Vector3 b = cloudBase[i];
                float z = Mathf.Repeat(b.z - t * (1.4f + (i % 3) * 0.4f) - deck.center.z + 15f, 30f) + deck.center.z - 15f;
                clouds[i].position = new Vector3(b.x + Mathf.Sin(t * 0.1f + i) * 0.6f, b.y, z);
            }
            int gi;
            float gust = Sky.GustPower(t, out gi);
            int dir = works.Weather != null ? works.Weather.Direction(gi < 0 ? 0 : gi) : 1;
            float storm = Sky.Storm(t, Mathf.Max(60f, Kitchen.TimeLimit));
            for (int i = 0; i < lamps.Count; i++)
            {
                float n = Mathf.PerlinNoise(t * 4f, i * 3.3f);
                lamps[i].intensity = (0.6f + 0.5f * n) * (1f + storm * 0.8f);
                lampGlass[i].color = new Color(1f, 0.8f, 0.45f, 0.6f + 0.35f * n);
                float swing = Mathf.Sin(t * 1.7f + i) * (4f + storm * 6f) + dir * gust * 18f;
                swingers[i].rotation = Quaternion.Euler(Mathf.Sin(t * 1.3f + i * 2f) * 3f, 0f, -swing);
            }
        }

        internal void Restore()
        {
            foreach (KeyValuePair<Renderer, Material[]> p in painted)
            {
                if (p.Key != null)
                {
                    p.Key.sharedMaterials = p.Value;
                }
            }
            foreach (GameObject g in made)
            {
                if (g != null)
                {
                    Object.Destroy(g);
                }
            }
        }
    }
}

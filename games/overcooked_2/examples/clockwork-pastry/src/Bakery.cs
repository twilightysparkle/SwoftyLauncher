using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;
using Object = UnityEngine.Object;

namespace ClockworkPastry
{
    internal sealed class Bakery : MonoBehaviour
    {
        private static Bakery live;

        private AddonContext ctx;
        private Material mat;
        private readonly Dictionary<string, Mesh> meshes = new Dictionary<string, Mesh>();
        private readonly List<Oven> ovens = new List<Oven>();
        private readonly List<Whisk> whisks = new List<Whisk>();
        private readonly HashSet<GameObject> dressed = new HashSet<GameObject>();
        private float nextScan;
        private int scans;

        private sealed class Oven
        {
            internal GameObject Station;
            internal Transform Hand;
            internal Transform GearA;
            internal Transform GearB;
            internal Transform Body;
            internal float Spin;
        }

        private sealed class Whisk
        {
            internal GameObject Station;
            internal Transform Beater;
            internal Transform Crank;
            internal Renderer[] Board;
            internal float Spin;
        }

        internal static void Hook(AddonContext ctx)
        {
            Levels.LevelStarted += level =>
            {
                Stop();
                GameObject go = new GameObject("SwoftyClockworkBakery");
                live = go.AddComponent<Bakery>();
                live.ctx = ctx;
            };
            Levels.LevelEnded += level => Stop();
        }

        private static void Stop()
        {
            if (live != null)
            {
                Object.Destroy(live.gameObject);
                live = null;
            }
        }

        private Mesh Mesh(string name)
        {
            Mesh m;
            if (!meshes.TryGetValue(name, out m))
            {
                m = Assets.Mesh(Path.Combine(Path.Combine(ctx.Directory, "art"), name + ".obj"));
                meshes[name] = m;
            }
            return m;
        }

        private Transform Part(string name, string mesh, Transform parent, Vector3 at, Vector3 euler)
        {
            GameObject go = new GameObject(name);
            go.transform.SetParent(parent, false);
            go.transform.localPosition = at;
            go.transform.localRotation = Quaternion.Euler(euler);
            go.AddComponent<MeshFilter>().sharedMesh = Mesh(mesh);
            MeshRenderer r = go.AddComponent<MeshRenderer>();
            r.sharedMaterial = mat;
            r.shadowCastingMode = UnityEngine.Rendering.ShadowCastingMode.Off;
            return go.transform;
        }

        private void Scan()
        {
            if (mat == null)
            {
                mat = Assets.Material(Assets.Texture(Path.Combine(Path.Combine(ctx.Directory, "art"), "atlas.png")));
            }
            string oven = "Swofty " + ctx.Id + "/clock-oven";
            string whisk = "Swofty " + ctx.Id + "/whisk-stand";
            foreach (GameObject s in Kitchen.Stations)
            {
                if (s == null || dressed.Contains(s))
                {
                    continue;
                }
                Transform model = s.transform.Find("Swofty model");
                if (model == null)
                {
                    continue;
                }
                if (s.name.StartsWith(oven, StringComparison.Ordinal))
                {
                    dressed.Add(s);
                    Oven o = new Oven { Station = s, Body = model };
                    Transform back = Part("Oven back", "oven-back", model, new Vector3(0f, -0.05f, 0.42f), Vector3.zero);
                    back.localScale = Vector3.one * 1.35f;
                    o.Hand = Part("Dial hand", "dial-hand", back, new Vector3(0f, 0.46f, -0.09f), Vector3.zero);
                    o.GearA = Part("Gear", "small-gear", back, new Vector3(-0.3f, 0.2f, -0.07f), Vector3.zero);
                    o.GearB = Part("Gear", "small-gear", back, new Vector3(0.3f, 0.26f, -0.07f), Vector3.zero);
                    o.GearB.localScale = Vector3.one * 0.75f;
                    ovens.Add(o);
                }
                else if (s.name.StartsWith(whisk, StringComparison.Ordinal))
                {
                    dressed.Add(s);
                    List<Renderer> board = new List<Renderer>();
                    foreach (Renderer r in s.GetComponentsInChildren<Renderer>(true))
                    {
                        if (r.name == "Knife" || r.name.StartsWith("ChoppingBoard", StringComparison.Ordinal) || r.name.StartsWith("PFX_", StringComparison.Ordinal))
                        {
                            board.Add(r);
                        }
                    }
                    Whisk w = new Whisk { Station = s, Board = board.ToArray() };
                    Transform arm = Part("Whisk arm", "whisk-arm", model, new Vector3(0f, 0.03f, 0.28f), Vector3.zero);
                    w.Beater = Part("Beater", "whisk-beater", arm, new Vector3(0f, 0.32f, -0.28f), Vector3.zero);
                    w.Crank = Part("Crank", "crank", arm, new Vector3(0.07f, 0.53f, 0f), new Vector3(0f, 90f, 0f));
                    whisks.Add(w);
                }
            }
            if (scans++ == 3)
            {
                ctx.Log.Info("clockwork pastry: dressed " + ovens.Count + " oven(s) and " + whisks.Count + " whisk stand(s)");
            }
        }

        private static bool ChefNear(GameObject station)
        {
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef == null)
                {
                    continue;
                }
                Vector3 d = chef.transform.position - station.transform.position;
                d.y = 0f;
                if (d.magnitude < 1.5f)
                {
                    return true;
                }
            }
            return false;
        }

        private void Update()
        {
            if (!Kitchen.Active)
            {
                return;
            }
            if (Time.time >= nextScan && scans < 8)
            {
                nextScan = Time.time + 1f;
                try
                {
                    Scan();
                }
                catch (Exception e)
                {
                    ctx.Log.Error("clockwork pastry: dressing failed: " + e);
                    scans = 99;
                }
            }
            float now = Time.time;
            float tick = Mathf.Floor(now);
            float settle = Mathf.Clamp01((now - tick) / 0.12f);
            float overshoot = Mathf.Sin(settle * Mathf.PI) * 0.25f;
            for (int i = ovens.Count - 1; i >= 0; i--)
            {
                Oven o = ovens[i];
                if (o.Station == null || o.Hand == null)
                {
                    ovens.RemoveAt(i);
                    continue;
                }
                bool baking = Kitchen.ItemOn(o.Station) != null;
                float step = baking ? 36f : 6f;
                o.Hand.localRotation = Quaternion.Euler(0f, 0f, -(tick + settle + overshoot) * step);
                o.Spin += Time.deltaTime * (baking ? 220f : 40f);
                o.GearA.localRotation = Quaternion.Euler(0f, 0f, o.Spin);
                o.GearB.localRotation = Quaternion.Euler(0f, 0f, -o.Spin * 1.33f + 15f);
                float pulse = baking ? 1f + 0.025f * Mathf.Sin(now * 9f) : 1f;
                o.Body.localScale = new Vector3(1f, pulse, 1f);
            }
            for (int i = whisks.Count - 1; i >= 0; i--)
            {
                Whisk w = whisks[i];
                if (w.Station == null || w.Beater == null)
                {
                    whisks.RemoveAt(i);
                    continue;
                }
                foreach (Renderer r in w.Board)
                {
                    if (r != null && r.enabled)
                    {
                        r.enabled = false;
                    }
                }
                bool working = Kitchen.ItemOn(w.Station) != null && ChefNear(w.Station);
                w.Spin += Time.deltaTime * (working ? 900f : 45f);
                float bob = working ? 0.03f * Mathf.Sin(now * 14f) : 0.015f * Mathf.Sin(now * 2f);
                w.Beater.localPosition = new Vector3(0f, 0.32f + bob, -0.28f);
                w.Beater.localRotation = Quaternion.Euler(0f, w.Spin, 0f);
                w.Crank.localRotation = Quaternion.Euler(w.Spin * 0.5f, 90f, 0f);
            }
        }
    }
}

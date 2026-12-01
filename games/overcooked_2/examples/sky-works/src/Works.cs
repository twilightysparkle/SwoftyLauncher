using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using Object = UnityEngine.Object;

namespace SkyWorks
{
    internal sealed class Works : MonoBehaviour
    {
        private static Works live;

        internal AddonContext Ctx;
        internal string LevelId;
        internal int Seed;
        internal Material Opaque;
        internal Material Fx;
        internal Banner Banner;
        internal Weather Weather;
        internal Parrot Parrot;
        internal readonly List<Crane> Cranes = new List<Crane>();
        internal readonly HashSet<Cell> Hatch = new HashSet<Cell>();
        internal readonly HashSet<GameObject> Platforms = new HashSet<GameObject>();
        private readonly Dictionary<string, Mesh> meshes = new Dictionary<string, Mesh>();
        private Dressing dressing;
        private bool ready;
        private int tries;
        private string bannerText;
        private HashSet<string> sounds;
        private float bannerAlpha;
        private Color bannerInk;
        private float flash;
        private Texture2D white;

        internal static Works Live
        {
            get { return live; }
        }

        internal static void Begin(AddonContext ctx, LevelInfo level)
        {
            Stop();
            GameObject go = new GameObject("SwoftySkyWorks");
            live = go.AddComponent<Works>();
            live.Ctx = ctx;
            live.LevelId = level.Id;
            live.Seed = G.Hash(level.Id);
            ctx.Log.Info("sky works in level " + level.Id + " (" + level.Name + ")");
        }

        internal static void End()
        {
            Stop();
            SkyWorksAddon.Pending.Clear();
        }

        private static void Stop()
        {
            if (live != null)
            {
                Object.Destroy(live.gameObject);
                live = null;
            }
        }

        private void OnDestroy()
        {
            if (dressing != null)
            {
                dressing.Restore();
            }
            if (Weather != null)
            {
                Weather.Dispose();
            }
            if (live == this)
            {
                live = null;
            }
        }

        internal Mesh Mesh(string name)
        {
            Mesh m;
            if (!meshes.TryGetValue(name, out m))
            {
                m = Assets.Mesh(Path.Combine(Path.Combine(Ctx.Directory, "art"), name + ".obj"));
                meshes[name] = m;
            }
            return m;
        }

        internal GameObject Part(string name, string mesh, Material mat, Transform parent)
        {
            return Glow.Prop(name, Mesh(mesh), mat, parent);
        }

        internal void Announce(string text, Color ink, float alpha)
        {
            if (alpha > bannerAlpha || bannerText == text)
            {
                bannerText = text;
                bannerInk = ink;
                bannerAlpha = alpha;
            }
        }

        internal void Flash(float amount)
        {
            flash = Mathf.Max(flash, amount);
        }

        internal void Sound(params string[] names)
        {
            if (sounds == null)
            {
                sounds = new HashSet<string>(Kitchen.Sounds, StringComparer.Ordinal);
            }
            foreach (string n in names)
            {
                if (sounds.Contains(n) && Kitchen.PlaySound(n))
                {
                    return;
                }
            }
        }

        internal static bool IsCounter(GameObject go)
        {
            return go != null && go.GetComponent("ClientAttachStation") != null && go.GetComponent("PickupItemSpawner") == null
                && go.GetComponent("CookingStation") == null && !go.name.StartsWith("Swofty ", StringComparison.Ordinal);
        }

        internal static float TopOf(GameObject station)
        {
            foreach (Transform c in station.GetComponentsInChildren<Transform>())
            {
                if (c.name == "AttachPoint")
                {
                    return c.position.y;
                }
            }
            return station.transform.position.y + 0.9f;
        }

        private void Setup()
        {
            string art = Path.Combine(Ctx.Directory, "art");
            Opaque = Assets.Material(Assets.Texture(Path.Combine(art, "atlas.png")));
            Fx = Assets.Clear(null, "#ffffff", 1f);
            Banner = new Banner(Assets.Texture(Path.Combine(art, "banner.png")));
            white = new Texture2D(2, 2);
            white.SetPixels(new[] { Color.white, Color.white, Color.white, Color.white });
            white.Apply();
            List<Placed> placed = new List<Placed>(SkyWorksAddon.Pending);
            SkyWorksAddon.Pending.Clear();
            Placed? vane = null;
            Placed? perch = null;
            List<Placed> sails = new List<Placed>();
            foreach (Placed p in placed)
            {
                if (p.Go == null)
                {
                    continue;
                }
                switch (p.Kind)
                {
                    case Kind.Hatch:
                        Hatch.Add(p.Cell);
                        GameObject under = Kitchen.Occupant(p.Cell);
                        if (under != null && under != p.Go)
                        {
                            Kitchen.TakeOffGrid(under);
                            under.SetActive(false);
                            Ctx.Log.Info("cargo hatch at " + p.Cell + " cleared " + under.name);
                        }
                        p.Go.AddComponent<HatchClouds>().Build(this, p.Cell);
                        break;
                    case Kind.Plank:
                        p.Go.name = "Gangplank";
                        break;
                    case Kind.Vane:
                        vane = p;
                        break;
                    case Kind.Perch:
                        perch = p;
                        break;
                    case Kind.Sail:
                        sails.Add(p);
                        break;
                    case Kind.Dressing:
                        if (dressing == null)
                        {
                            dressing = new Dressing(this);
                        }
                        break;
                }
            }
            foreach (Placed p in placed)
            {
                if (p.Go != null && p.Kind == Kind.Crane)
                {
                    Cranes.Add(new Crane(this, p.Go, p.Cell));
                }
            }
            Weather = new Weather(this, vane, sails);
            if (perch.HasValue)
            {
                Parrot = new Parrot(this, perch.Value.Go, perch.Value.Cell);
            }
            if (dressing != null)
            {
                dressing.Settle();
            }
            Ctx.Log.Info("sky works ready: " + Hatch.Count + " hatch cell(s), " + Cranes.Count + " crane(s), vane " + vane.HasValue + ", " + sails.Count + " sail(s), Polly " + (Parrot != null) + ", dressing " + (dressing != null) + "; game sounds: " + string.Join(" ", new List<string>(Kitchen.Sounds).ToArray()));
            ready = true;
        }

        private void Update()
        {
            if (!ready)
            {
                if (Kitchen.Active && Time.frameCount % 10 == 0 && ++tries > 3)
                {
                    try
                    {
                        Setup();
                    }
                    catch (Exception e)
                    {
                        Ctx.Log.Error("sky works setup failed: " + e);
                        enabled = false;
                    }
                }
                return;
            }
            float t = Kitchen.RoundTime;
            bannerAlpha = 0f;
            flash = Mathf.Max(0f, flash - Time.deltaTime * 5f);
            Step("weather", () => Weather.Update(t));
            for (int i = 0; i < Cranes.Count; i++)
            {
                Crane c = Cranes[i];
                if (!Step("crane", () => c.Update(t)))
                {
                    Cranes.RemoveAt(i--);
                }
            }
            if (Parrot != null && !Step("parrot", () => Parrot.Update(t)))
            {
                Parrot = null;
            }
            if (dressing != null && !Step("dressing", () => dressing.Update(t)))
            {
                dressing = null;
            }
            foreach (Cell h in Hatch)
            {
                Kitchen.ClearItems(h, new Vector3(1f, 0f, 0f));
            }
        }

        private bool Step(string what, Action step)
        {
            try
            {
                step();
                return true;
            }
            catch (Exception e)
            {
                Ctx.Log.Error("sky works " + what + " failed: " + e);
                return false;
            }
        }

        private void OnGUI()
        {
            if (!ready)
            {
                return;
            }
            if (flash > 0.01f && Event.current.type == EventType.Repaint)
            {
                Color old = GUI.color;
                GUI.color = new Color(0.92f, 0.95f, 1f, Mathf.Clamp01(flash) * 0.7f);
                GUI.DrawTexture(new Rect(0, 0, Screen.width, Screen.height), white);
                GUI.color = old;
            }
            if (Banner != null && bannerAlpha > 0.01f)
            {
                Banner.Draw(bannerText, bannerAlpha, bannerInk);
            }
        }
    }
}

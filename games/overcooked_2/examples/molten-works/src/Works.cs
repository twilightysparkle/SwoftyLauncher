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
    internal sealed class Works : MonoBehaviour
    {
        private static Works live;

        internal AddonContext Ctx;
        internal string LevelId;
        internal int Seed;
        internal Material Opaque;
        internal Material Fx;
        internal Material Lava;
        internal Banner Banner;
        internal Gloom Gloom;
        internal float FloorY;
        private readonly Dictionary<string, Mesh> meshes = new Dictionary<string, Mesh>();
        private readonly List<Vent> vents = new List<Vent>();
        private readonly List<Ember> embers = new List<Ember>();
        private Channel channel;
        private Foundry foundry;
        private bool ready;
        private int tries;
        private string bannerText;
        private HashSet<string> sounds;
        private float bannerAlpha;
        private Color bannerInk;

        internal static Works Live
        {
            get { return live; }
        }

        internal static void Begin(AddonContext ctx, LevelInfo level)
        {
            Stop();
            GameObject go = new GameObject("SwoftyMoltenWorks");
            live = go.AddComponent<Works>();
            live.Ctx = ctx;
            live.LevelId = level.Id;
            live.Seed = G.Hash(level.Id ?? "molten");
            if (MoltenWorksAddon.Pending.Exists(p => p.Kind == Kind.Foundry))
            {
                Foundry.FreezeCarts(ctx);
            }
            ctx.Log.Info("molten works in level " + level.Id + " (" + level.Name + ")");
        }

        internal static void End()
        {
            Stop();
            MoltenWorksAddon.Pending.Clear();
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
            if (foundry != null)
            {
                foundry.Restore();
            }
            if (Gloom != null)
            {
                Gloom.Dispose();
                Gloom = null;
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

        internal Material FxCopy()
        {
            return new Material(Fx);
        }

        internal void Announce(string text, Color ink, float alpha)
        {
            if (alpha > bannerAlpha)
            {
                bannerText = text;
                bannerInk = ink;
                bannerAlpha = alpha;
            }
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

        internal static void Face(Transform t)
        {
            Camera cam = Kitchen.Camera;
            if (cam != null)
            {
                t.rotation = Quaternion.LookRotation(t.position - cam.transform.position);
            }
        }

        internal static float Noise(float t, float seed)
        {
            return Mathf.PerlinNoise(t, seed * 0.37f + 0.5f);
        }

        private void Setup()
        {
            string art = Path.Combine(Ctx.Directory, "art");
            Opaque = Assets.Material(Assets.Texture(Path.Combine(art, "atlas.png")));
            Fx = Assets.Clear(Assets.Texture(Path.Combine(art, "fx.png")));
            Lava = Assets.Clear(Assets.Texture(Path.Combine(art, "lava.png")));
            Banner = new Banner(Assets.Texture(Path.Combine(art, "banner.png")));
            FloorY = Stage.StationBounds(Stage.Stations()).min.y;
            List<Placed> placed = new List<Placed>(MoltenWorksAddon.Pending);
            MoltenWorksAddon.Pending.Clear();
            List<Cell> channelCells = new List<Cell>();
            List<Placed> ventCells = new List<Placed>();
            List<Placed> dens = new List<Placed>();
            bool dress = false;
            foreach (Placed p in placed)
            {
                if (p.Go == null)
                {
                    continue;
                }
                switch (p.Kind)
                {
                    case Kind.Channel:
                        channelCells.Add(p.Cell);
                        break;
                    case Kind.Vent:
                        ventCells.Add(p);
                        break;
                    case Kind.Den:
                        dens.Add(p);
                        break;
                    case Kind.Foundry:
                        dress = true;
                        break;
                }
            }
            if (dress)
            {
                foundry = new Foundry(this);
            }
            if (channelCells.Count > 0)
            {
                channel = new Channel(this, channelCells);
            }
            ventCells.Sort((a, b) => a.Cell.X != b.Cell.X ? a.Cell.X.CompareTo(b.Cell.X) : a.Cell.Z.CompareTo(b.Cell.Z));
            for (int i = 0; i < ventCells.Count; i++)
            {
                vents.Add(new Vent(this, ventCells[i].Go, ventCells[i].Cell, i));
            }
            for (int i = 0; i < dens.Count; i++)
            {
                embers.Add(new Ember(this, dens[i].Go, dens[i].Cell, i));
            }
            if (foundry != null)
            {
                foundry.Settle(channel);
            }
            Ctx.Log.Info("molten works ready: " + vents.Count + " vent(s), " + channelCells.Count + " channel cell(s), " + (channel == null ? 0 : channel.Conveyors) + " walkway cell(s) over the lava, " + embers.Count + " salamander(s), foundry " + dress + "; game sounds: " + string.Join(" ", new List<string>(Kitchen.Sounds).ToArray()));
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
                        Ctx.Log.Error("molten works setup failed: " + e);
                        enabled = false;
                    }
                }
                return;
            }
            float t = Kitchen.RoundTime;
            bannerAlpha = 0f;
            Run(vents, v => v.Update(t));
            Run(embers, e => e.Update(t));
            if (channel != null)
            {
                try
                {
                    channel.Update(t);
                }
                catch (Exception e)
                {
                    Ctx.Log.Error("molten channel failed: " + e);
                    channel = null;
                }
            }
            if (foundry != null)
            {
                try
                {
                    foundry.Update(t);
                }
                catch (Exception e)
                {
                    Ctx.Log.Error("molten foundry failed: " + e);
                    foundry = null;
                }
            }
        }

        private void Run<T>(List<T> list, Action<T> step)
        {
            for (int i = 0; i < list.Count; i++)
            {
                try
                {
                    step(list[i]);
                }
                catch (Exception e)
                {
                    Ctx.Log.Error("molten works " + typeof(T).Name + " failed: " + e);
                    list.RemoveAt(i--);
                }
            }
        }

        private void OnGUI()
        {
            if (ready && Banner != null && bannerAlpha > 0.01f)
            {
                Banner.Draw(bannerText, bannerAlpha, bannerInk);
            }
        }
    }
}

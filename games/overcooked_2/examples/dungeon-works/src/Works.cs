using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using Object = UnityEngine.Object;

namespace DungeonWorks
{
    internal sealed class Works : MonoBehaviour
    {
        private static Works live;

        internal AddonContext Ctx;
        internal string LevelId;
        internal Decisions Decisions;
        internal Material Opaque;
        internal Material Fx;
        internal Banner Banner;
        internal Gloom Gloom;
        private readonly Dictionary<string, Mesh> meshes = new Dictionary<string, Mesh>();
        private readonly List<Gate> gates = new List<Gate>();
        private readonly List<Rat> rats = new List<Rat>();
        private readonly List<Cart> carts = new List<Cart>();
        private Dressing dressing;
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
            GameObject go = new GameObject("SwoftyDungeonWorks");
            live = go.AddComponent<Works>();
            live.Ctx = ctx;
            live.LevelId = level.Id;
            live.Decisions = new Decisions(ctx.Id + "/rat");
            ctx.Log.Info("dungeon works in level " + level.Id + " (" + level.Name + ")");
        }

        internal static void End()
        {
            Stop();
            DungeonWorksAddon.Pending.Clear();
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
            if (Decisions != null)
            {
                Decisions.Dispose();
            }
            if (dressing != null)
            {
                dressing.Restore();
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

        internal static void Merge(Transform parent, Material mat, string name)
        {
            List<MeshFilter> filters = new List<MeshFilter>(parent.GetComponentsInChildren<MeshFilter>());
            if (filters.Count < 2)
            {
                return;
            }
            CombineInstance[] parts = new CombineInstance[filters.Count];
            Matrix4x4 inverse = parent.worldToLocalMatrix;
            for (int i = 0; i < filters.Count; i++)
            {
                parts[i].mesh = filters[i].sharedMesh;
                parts[i].transform = inverse * filters[i].transform.localToWorldMatrix;
            }
            Mesh merged = new Mesh();
            merged.name = name;
            merged.CombineMeshes(parts, true, true);
            foreach (MeshFilter f in filters)
            {
                f.gameObject.SetActive(false);
                Object.Destroy(f.gameObject);
            }
            Glow.Prop(name, merged, mat, parent);
        }

        internal GameObject Part(string name, string mesh, Material mat, Transform parent)
        {
            GameObject go = Glow.Prop(name, Mesh(mesh), mat, parent);
            return go;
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

        private void Setup()
        {
            string art = Path.Combine(Ctx.Directory, "art");
            Opaque = Assets.Material(Assets.Texture(Path.Combine(art, "atlas.png")));
            Fx = Assets.Clear(Assets.Texture(Path.Combine(art, "fx.png")));
            Banner = new Banner(Assets.Texture(Path.Combine(art, "banner.png")));
            List<Placed> placed = new List<Placed>(DungeonWorksAddon.Pending);
            DungeonWorksAddon.Pending.Clear();
            Dictionary<Cell, Kind> props = new Dictionary<Cell, Kind>();
            foreach (Placed p in placed)
            {
                if (p.Go != null)
                {
                    props[p.Cell] = p.Kind;
                }
            }
            List<Cell> bars = new List<Cell>();
            foreach (Placed p in placed)
            {
                if (p.Go != null && p.Kind == Kind.Dressing && dressing == null)
                {
                    dressing = new Dressing(this);
                }
                if (p.Go != null && p.Kind == Kind.Bars)
                {
                    bars.Add(p.Cell);
                }
            }
            foreach (Placed p in placed)
            {
                if (p.Go == null)
                {
                    continue;
                }
                switch (p.Kind)
                {
                    case Kind.Gate:
                        gates.Add(new Gate(this, p.Go, p.Cell, gates.Count == 0));
                        break;
                    case Kind.RatHole:
                        rats.Add(new Rat(this, p.Go, p.Cell, rats.Count, props));
                        break;
                    case Kind.Rails:
                        carts.Add(new Cart(this, p.Go, p.Cell));
                        break;
                    case Kind.Bars:
                        p.Go.name = "Iron bars";
                        break;
                }
            }
            foreach (Rat r in rats)
            {
                r.Gates = gates;
            }
            Divider divider = new Divider(this, gates, props);
            if (dressing != null)
            {
                dressing.Settle(bars, divider);
            }
            Decisions.Decided += (key, value) => Ctx.Log.Info("rat decision " + key + " = " + value + (Decisions.IsHost ? " (host)" : " (from the host)"));
            Decisions.Asked += OnAsked;
            Ctx.Log.Info("dungeon works ready: " + gates.Count + " gate(s), " + rats.Count + " rat hole(s), " + carts.Count + " cart track(s), dressing " + (dressing != null) + "; game sounds: " + string.Join(" ", new List<string>(Kitchen.Sounds).ToArray()));
            ready = true;
        }

        private void OnAsked(string key, string value, ulong from)
        {
            foreach (Rat r in rats)
            {
                if (r.Asked(key, value, Kitchen.RoundTime))
                {
                    return;
                }
            }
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
                        Ctx.Log.Error("dungeon works setup failed: " + e);
                        enabled = false;
                    }
                }
                return;
            }
            float t = Kitchen.RoundTime;
            bannerAlpha = 0f;
            Decisions.Tick(Time.unscaledDeltaTime);
            Run(gates, g => g.Update(t));
            Run(carts, c => c.Update(t));
            Run(rats, r => r.Update(t));
            if (dressing != null)
            {
                try
                {
                    dressing.Update(t);
                }
                catch (Exception e)
                {
                    Ctx.Log.Error("dungeon dressing failed: " + e);
                    dressing = null;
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
                    Ctx.Log.Error("dungeon works " + typeof(T).Name + " failed: " + e);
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

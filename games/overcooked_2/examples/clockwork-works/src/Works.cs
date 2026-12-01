using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;
using Object = UnityEngine.Object;

namespace ClockworkWorks
{
    internal sealed class Works : MonoBehaviour
    {
        private static Works live;

        internal AddonContext Ctx;
        internal string LevelId;
        internal Material Opaque;
        internal Material Fx;
        internal Banner Banner;
        private readonly Dictionary<string, Mesh> meshes = new Dictionary<string, Mesh>();
        private readonly List<Turntable> turntables = new List<Turntable>();
        private readonly List<Pendulum> pendulums = new List<Pendulum>();
        private readonly List<Cuckoo> cuckoos = new List<Cuckoo>();
        private readonly Dictionary<GameObject, float> knocked = new Dictionary<GameObject, float>();
        private Dressing dressing;
        private bool ready;
        private int tries;
        private string bannerText;
        private float bannerAlpha;
        private Color bannerInk;
        private HashSet<string> sounds;

        internal static Works Live
        {
            get { return live; }
        }

        internal static void Begin(AddonContext ctx, LevelInfo level)
        {
            Stop();
            GameObject go = new GameObject("SwoftyClockworkWorks");
            live = go.AddComponent<Works>();
            live.Ctx = ctx;
            live.LevelId = level.Id;
            ctx.Log.Info("clockwork works in level " + level.Id + " (" + level.Name + ")");
        }

        internal static void End()
        {
            Stop();
            ClockworkWorksAddon.Pending.Clear();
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

        internal Transform Part(string name, string mesh, Material mat, Transform parent)
        {
            return Glow.Prop(name, Mesh(mesh), mat, parent).transform;
        }

        internal Transform Part(string name, string mesh, Material mat, Transform parent, Vector3 at, Vector3 euler, float scale = 1f)
        {
            Transform t = Part(name, mesh, mat, parent);
            t.localPosition = at;
            t.localRotation = Quaternion.Euler(euler);
            t.localScale = Vector3.one * scale;
            return t;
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

        internal bool Knock(GameObject chef, Vector3 push, string why)
        {
            float until;
            if (knocked.TryGetValue(chef, out until) && Time.time < until)
            {
                return false;
            }
            knocked[chef] = Time.time + 0.9f;
            if (Kitchen.IsLocal(chef))
            {
                Kitchen.Shove(chef, push, 0.32f);
            }
            ContentApi.PlayAnimation(Ctx.Id + "/startled", chef);
            Ctx.Log.Info("clockwork: " + why + " knocked chef " + ContentApi.ChefIndex(chef) + " at " + Kitchen.CellOf(chef.transform.position) + " round " + Kitchen.RoundTime.ToString("0.00"));
            return true;
        }

        private void Setup()
        {
            string art = Path.Combine(Ctx.Directory, "art");
            Opaque = Assets.Material(Assets.Texture(Path.Combine(art, "atlas.png")));
            Fx = Assets.Clear(Assets.Texture(Path.Combine(art, "fx.png")));
            Banner = new Banner(Assets.Texture(Path.Combine(art, "banner.png")));
            List<Placed> placed = new List<Placed>(ClockworkWorksAddon.Pending);
            ClockworkWorksAddon.Pending.Clear();
            foreach (Placed p in placed)
            {
                if (p.Go != null && p.Kind == Kind.Dressing && dressing == null)
                {
                    dressing = new Dressing(this);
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
                    case Kind.Turntable:
                        turntables.Add(new Turntable(this, p.Go, p.Cell));
                        break;
                    case Kind.Pendulum:
                        pendulums.Add(new Pendulum(this, p.Go, p.Cell));
                        break;
                    case Kind.Cuckoo:
                        cuckoos.Add(new Cuckoo(this, p.Go, p.Cell));
                        break;
                }
            }
            Ctx.Log.Info("clockwork works ready: " + turntables.Count + " turntable(s), " + pendulums.Count + " pendulum(s), " + cuckoos.Count + " cuckoo clock(s), dressing " + (dressing != null) + ", " + Hour.Strikes(Kitchen.TimeLimit) + " strikes in " + Kitchen.TimeLimit + " s; game sounds: " + string.Join(" ", new List<string>(Kitchen.Sounds).ToArray()));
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
                        Ctx.Log.Error("clockwork works setup failed: " + e);
                        enabled = false;
                    }
                }
                return;
            }
            float t = Kitchen.RoundTime;
            bannerAlpha = 0f;
            Run(turntables, x => x.Update(t));
            Run(pendulums, x => x.Update(t));
            Run(cuckoos, x => x.Update(t));
            if (dressing != null)
            {
                try
                {
                    dressing.Update(t);
                }
                catch (Exception e)
                {
                    Ctx.Log.Error("clockwork dressing failed: " + e);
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
                    Ctx.Log.Error("clockwork works " + typeof(T).Name + " failed: " + e);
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

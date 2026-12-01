using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;
using Object = UnityEngine.Object;

namespace SkyPantry
{
    public sealed class SkyPantryAddon : IAddon
    {
        internal const string Atlas = "art/atlas.png";
        internal const string SmokeboxName = "Swofty swofty.sky-pantry/smokebox";

        public void Load(AddonContext ctx)
        {
            ContentApi.Ingredient("sky-trout")
                .Name("Sky-Trout")
                .Category("Sky Pantry")
                .Icon("art/trout.png")
                .Model("art/trout.obj", Atlas, 1.8f)
                .PreparedModel("chopped", "art/trout-chopped.obj", Atlas, 2.3f)
                .PreparedModel("smoked", "art/trout-smoked.obj", Atlas, 2.4f)
                .Crate()
                .Preps("chopped", "smoked");

            ContentApi.Ingredient("cloudberry")
                .Name("Cloudberries")
                .Category("Sky Pantry")
                .Icon("art/cloudberry.png")
                .Model("art/cloudberry.obj", Atlas, 2.4f)
                .PreparedModel("chopped", "art/cloudberry-chopped.obj", Atlas, 2.3f)
                .Crate()
                .Preps("chopped");

            ContentApi.Station("smokebox")
                .Name("Smokebox")
                .Category("Sky Pantry")
                .Icon("art/smokebox.png")
                .On(StationBase.Hob)
                .Prep("smoked", "Smoked")
                .Time(8f)
                .Model("art/smokebox.obj", Atlas)
                .Accepts("sky-trout");

            ContentApi.Recipe("smoked-trout")
                .Name("Smoked Sky-Trout")
                .Icon("art/smoked-trout.png")
                .Container("plate")
                .Part("sky-trout", "smoked")
                .Score(30)
                .Time(80);

            ContentApi.Recipe("trout-cloudberry")
                .Name("Trout & Cloudberries")
                .Icon("art/trout-cloudberry.png")
                .Container("plate")
                .Part("sky-trout", "smoked")
                .Part("cloudberry", "chopped")
                .Score(50)
                .Time(100);

            ContentApi.Animation("ship-shape")
                .Name("Ship Shape")
                .OnServe("smoked-trout", "trout-cloudberry")
                .Key(0f, AnimationChannel.Roll, 0f)
                .Key(0.2f, AnimationChannel.Roll, -14f)
                .Key(0.45f, AnimationChannel.Roll, 14f)
                .Key(0.7f, AnimationChannel.Roll, -10f)
                .Key(0.9f, AnimationChannel.Roll, 0f)
                .Hop(0.9f, 0.45f, 0.42f)
                .Spin(0.95f, 0.4f, 1f)
                .Key(1.35f, AnimationChannel.ScaleY, 1f)
                .Key(1.45f, AnimationChannel.ScaleY, 0.82f)
                .Key(1.6f, AnimationChannel.ScaleY, 1.08f)
                .Key(1.75f, AnimationChannel.ScaleY, 1f);

            ContentApi.Animation("aye-aye")
                .Name("Aye Aye!")
                .Emote(1)
                .Key(0f, AnimationChannel.Pitch, 0f)
                .Key(0.15f, AnimationChannel.Pitch, -8f)
                .Key(0.3f, AnimationChannel.Pitch, 4f)
                .Key(1.1f, AnimationChannel.Pitch, 4f)
                .Key(1.3f, AnimationChannel.Pitch, 0f)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.3f, AnimationChannel.ScaleY, 1.1f)
                .Key(1.1f, AnimationChannel.ScaleY, 1.1f)
                .Key(1.3f, AnimationChannel.ScaleY, 1f)
                .Hop(0.05f, 0.25f, 0.15f);

            ContentApi.Instructions("sky-galley")
                .Name("Sky Galley")
                .Title("Sky Galley")
                .Label("NEW RECIPES")
                .Page("Chop a sky-trout, smoke it in the smokebox and plate it: Smoked Sky-Trout.", "art/howto-trout.png", "Smoked Sky-Trout")
                .Page("Plate a smoked sky-trout with chopped cloudberries: Trout & Cloudberries.", "art/howto-berries.png", "Trout & Cloudberries")
                .Page("The sails fill before every gust: brace! The wind pushes chefs across the deck. The cargo crane swings food over the hatch.", "art/howto-wind.png", "Gusts and the Crane")
                .Page("A storm rolls in. Polly the parrot lands where lightning will strike next: clear that counter and stand back!", "art/howto-polly.png", "Polly and the Storm");

            string art = Path.Combine(ctx.Directory, "art");
            Levels.LevelStarted += level => SmokeboxIdle.Dress(ctx, art);
        }
    }

    internal sealed class SmokeboxIdle : MonoBehaviour
    {
        private const int Puffs = 7;
        private static Mesh chimneyMesh;
        private static Mesh lidMesh;
        private static Mesh puffMesh;
        private static Material brass;

        private GameObject station;
        private Transform lid;
        private Transform[] puffs;
        private Material[] puffMats;
        private Material glowMat;
        private Transform glow;
        private float seed;

        internal static void Dress(AddonContext ctx, string art)
        {
            try
            {
                int n = 0;
                foreach (Transform t in Object.FindObjectsOfType<Transform>())
                {
                    if (t.name.StartsWith(SkyPantryAddon.SmokeboxName, StringComparison.Ordinal) && t.GetComponent<SmokeboxIdle>() == null)
                    {
                        if (brass == null)
                        {
                            brass = Assets.Material(Assets.Texture(Path.Combine(art, "atlas.png")));
                            chimneyMesh = Assets.Mesh(Path.Combine(art, "smoke-chimney.obj"));
                            lidMesh = Assets.Mesh(Path.Combine(art, "smoke-lid.obj"));
                            puffMesh = Assets.Mesh(Path.Combine(art, "puff.obj"));
                        }
                        t.gameObject.AddComponent<SmokeboxIdle>().Build(t.gameObject, n++);
                    }
                }
                if (n > 0)
                {
                    ctx.Log.Info("smokebox idle animation on " + n + " smokebox(es)");
                }
            }
            catch (Exception e)
            {
                ctx.Log.Error("smokebox idle failed: " + e);
            }
        }

        private void Build(GameObject go, int index)
        {
            station = go;
            seed = index * 1.37f;
            Transform model = go.transform.Find("Swofty model");
            Transform root = model != null ? model : go.transform;
            GameObject chimney = Glow.Prop("Smokebox chimney", chimneyMesh, brass, root);
            chimney.transform.localPosition = new Vector3(0.2f, 0.1f, -0.2f);
            GameObject lidGo = Glow.Prop("Smokebox lid", lidMesh, brass, root);
            lid = lidGo.transform;
            lid.localPosition = new Vector3(0f, 0.31f, -0.3f);
            lid.localRotation = Quaternion.Euler(-105f, 0f, 0f);
            puffs = new Transform[Puffs];
            puffMats = new Material[Puffs];
            for (int i = 0; i < Puffs; i++)
            {
                puffMats[i] = Assets.Clear(null, "#e4e8ee", 0.6f);
                GameObject p = Glow.Prop("Smoke puff", puffMesh, puffMats[i], root);
                puffs[i] = p.transform;
            }
            glowMat = Assets.Clear(null, "#ffb040", 0.7f);
            GameObject g = Glow.Prop("Smokebox glow", puffMesh, glowMat, root);
            glow = g.transform;
            glow.localPosition = new Vector3(0f, 0.115f, 0.31f);
            glow.localScale = new Vector3(0.7f, 0.7f, 0.15f);
        }

        private void Update()
        {
            if (station == null || puffs == null)
            {
                return;
            }
            bool busy = false;
            try
            {
                busy = Kitchen.Active && Kitchen.ItemOn(station) != null;
            }
            catch (InvalidOperationException)
            {
            }
            float t = Time.time + seed;
            float rate = busy ? 1.6f : 0.55f;
            for (int i = 0; i < Puffs; i++)
            {
                float life = Mathf.Repeat(t * rate * 0.35f + i / (float)Puffs, 1f);
                float rise = life * (busy ? 0.9f : 0.6f);
                float drift = Mathf.Sin(t * 0.8f + i * 1.9f) * 0.06f * life;
                puffs[i].localPosition = new Vector3(0.2f + drift + life * 0.12f, 0.58f + rise, -0.2f + drift * 0.5f);
                float size = (busy ? 0.55f : 0.4f) + life * (busy ? 1.3f : 0.9f);
                puffs[i].localScale = Vector3.one * size;
                Color c = busy ? new Color(0.78f, 0.76f, 0.74f) : new Color(0.9f, 0.92f, 0.95f);
                c.a = Mathf.Sin(life * Mathf.PI) * (busy ? 0.75f : 0.45f);
                puffMats[i].color = c;
            }
            float flicker = 0.55f + 0.25f * Mathf.PerlinNoise(t * 3.1f, seed) + (busy ? 0.25f : 0f);
            glowMat.color = new Color(1f, 0.62f + 0.2f * flicker, 0.2f, Mathf.Clamp01(flicker));
            float rattle = busy ? Mathf.Abs(Mathf.Sin(t * 13f)) * 4f : Mathf.Sin(t * 1.3f) * 1.2f;
            lid.localRotation = Quaternion.Euler(-105f + rattle, 0f, 0f);
        }
    }
}

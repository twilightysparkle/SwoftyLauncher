using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using Swofty.Overcooked2.Content;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    using Content = Swofty.Overcooked2.Content.Content;

    public sealed class SkyGalleyTests : HostTest
    {
        private static string Example(string name)
        {
            string dir = AppContext.BaseDirectory;
            while (dir != null && !Directory.Exists(Path.Combine(dir, "examples")))
            {
                dir = Path.GetDirectoryName(dir);
            }
            return Path.Combine(dir ?? ".", "examples", name, "dist", "swofty." + name);
        }

        private AddonInfo Load(string name, string dll)
        {
            string dist = Example(name);
            Assert.True(File.Exists(Path.Combine(dist, dll)), dist + " is not built");
            return Assert.Single(LoadAll(SessionWith(new Entry("swofty." + name, dll) { Dir = dist })));
        }

        private static Type Sky()
        {
            return Assembly.LoadFrom(Path.Combine(Example("sky-works"), "SkyWorks.dll")).GetType("SkyWorks.Sky", true);
        }

        private static object Call(string method, params object[] args)
        {
            return Sky().GetMethod(method, BindingFlags.Static | BindingFlags.NonPublic).Invoke(null, args);
        }

        private static float Gust(float t)
        {
            object[] args = { t, 0 };
            return (float)Call("GustPower", args);
        }

        private static string Crane(float t)
        {
            object[] args = { t, false, 0 };
            float along = (float)Call("CraneAlong", args);
            return along.ToString("0.00", System.Globalization.CultureInfo.InvariantCulture) + " " + ((bool)args[1] ? "riding" : "docked") + " " + args[2];
        }

        [Fact]
        public void ThePantryPublishesItsFoodAndTheSkyGalleyInstructions()
        {
            AddonInfo info = Load("sky-pantry", "SkyPantry.dll");

            Assert.True(info.Loaded, info.Error);
            Assert.Equal(
                new[] { "sky-trout", "cloudberry", "smokebox", "smoked-trout", "trout-cloudberry", "ship-shape", "aye-aye", "sky-galley" },
                Content.All.Select(i => i.LocalId));
            RecipeSpec both = (RecipeSpec)Content.Find("swofty.sky-pantry/trout-cloudberry").Definition;
            Assert.Equal(new[] { "smoked swofty.sky-pantry/sky-trout", "chopped swofty.sky-pantry/cloudberry" }, both.Parts.Select(p => p.Prep.Split('/').Last() + " " + p.Ingredient));
            Assert.Empty(both.Problems());
            InstructionsDefinition howTo = (InstructionsDefinition)Content.Find("swofty.sky-pantry/sky-galley").Definition;
            Assert.Equal(new[] { "Smoked Sky-Trout", "Trout & Cloudberries", "Gusts and the Crane", "Polly and the Storm" }, howTo.Pages.Select(p => p.Title));
            foreach (InstructionsPage page in howTo.Pages)
            {
                Assert.True(File.Exists(Path.Combine(Example("sky-pantry"), page.Image)), page.Image);
            }
        }

        [Fact]
        public void TheWorksPublishItsPiecesAndAnimations()
        {
            AddonInfo info = Load("sky-works", "SkyWorks.dll");

            Assert.True(info.Loaded, info.Error);
            Assert.Equal(
                new[] { "cargo-hatch", "gangplank", "cargo-crane", "weather-vane", "parrot-perch", "sail-mast", "cargo-stack", "sky-galley", "blown", "zapped" },
                Content.All.Select(i => i.LocalId));
            Assert.True(Content.Find("swofty.sky-works/cargo-hatch").Placeable);
        }

        [Fact]
        public void GustsWarnThenBlowEveryThirtySeconds()
        {
            Assert.Equal(new List<float> { 22f, 52f, 82f, 112f, 142f, 172f, 202f }, (List<float>)Call("Gusts", 225f));
            Assert.Equal(0f, Gust(21.9f));
            Assert.Equal(1f, Gust(24f), 3);
            Assert.Equal(0f, Gust(26.6f));
            Assert.Equal(1f, Gust(54f), 3);
            object[] warn = { 50.5f, 0 };
            Assert.Equal(0.5f, (float)Call("GustWarning", warn), 3);
            Assert.Equal(1, (int)warn[1]);
            for (int k = 0; k < 7; k++)
            {
                int dir = (int)Call("GustDir", k, 1234);
                Assert.True(dir == 1 || dir == -1);
                Assert.Equal(dir, (int)Call("GustDir", k, 1234));
            }
        }

        [Fact]
        public void TheStormRollsInAndLightningStrikesEveryThirtySeconds()
        {
            Assert.Equal(0f, (float)Call("Storm", 100f, 225f));
            Assert.Equal(1f, (float)Call("Storm", 120f, 225f), 3);
            Assert.Equal(new List<float> { 128f, 158f, 188f, 218f }, (List<float>)Call("Strikes", 225f));
            Assert.Equal(new List<float> { 80f, 110f }, (List<float>)Call("Strikes", 120f));
        }

        [Fact]
        public void TheCraneDwellsSwingsAndComesBack()
        {
            Assert.Equal("0.00 docked 0", Crane(4f));
            Assert.Equal("0.50 riding 1", Crane(9.75f));
            Assert.Equal("1.00 docked 1", Crane(15f));
            Assert.Equal("0.50 riding 0", Crane(21.25f));
            Assert.Equal(Crane(5f), Crane(5f + 23f));
            Assert.Equal(3f, (float)Call("CraneSoon", 5f), 3);
            Assert.Equal(0f, (float)Call("CraneSoon", 9f));
        }
    }
}

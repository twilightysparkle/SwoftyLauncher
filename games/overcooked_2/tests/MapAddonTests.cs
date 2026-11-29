using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using Swofty.Overcooked2.Content;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    public sealed class MapAddonTests : HostTest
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

        private AddonInfo Load(string id, string example, string dll)
        {
            string dist = Example(example);
            Assert.True(File.Exists(Path.Combine(dist, dll)), dist + " is not built");
            return Assert.Single(LoadAll(SessionWith(new Entry(id, dll) { Dir = dist })));
        }

        [Fact]
        public void HauntedLarderPublishesItsContent()
        {
            AddonInfo info = Load("swofty.haunted-larder", "haunted-larder", "HauntedLarder.dll");

            Assert.True(info.Loaded, info.Error);
            Assert.Equal(
                new[] { "pumpkin", "eyeball", "cauldron", "pumpkin-soup", "witchs-stew", "spooked", "boo", "haunted-serve" },
                Content.Content.All.Select(i => i.LocalId));
            RecipeSpec stew = (RecipeSpec)Content.Content.Find("swofty.haunted-larder/witchs-stew").Definition;
            Assert.Equal(new[] { "brewed swofty.haunted-larder/pumpkin", "brewed swofty.haunted-larder/eyeball" }, stew.Parts.Select(p => p.Prep.Split('/')[1] + " " + p.Ingredient));
            Assert.Empty(stew.Problems());
        }

        [Fact]
        public void CarouselCafePublishesItsContent()
        {
            AddonInfo info = Load("swofty.carousel-cafe", "carousel-cafe", "CarouselCafe.dll");

            Assert.True(info.Loaded, info.Error);
            Assert.Equal(
                new[] { "pink-sugar", "blue-sugar", "floss-spinner", "pink-floss", "blue-floss", "rainbow-floss", "dizzy", "horsey", "floss-serve" },
                Content.Content.All.Select(i => i.LocalId));
            StationDefinition spinner = (StationDefinition)Content.Content.Find("swofty.carousel-cafe/floss-spinner").Definition;
            Assert.Equal(StationBase.Mixer, spinner.Base);
            Assert.Equal("swofty.carousel-cafe/spun", spinner.Prep);
        }

        private static MethodInfo Internal(string example, string dll, string type, string method)
        {
            Assembly a = Assembly.LoadFrom(Path.Combine(Example(example), dll));
            return a.GetType(type, true).GetMethod(method, BindingFlags.Static | BindingFlags.NonPublic);
        }

        [Fact]
        public void TheHauntIsDarkOnlyInItsWindow()
        {
            MethodInfo darkness = Internal("haunted-larder", "HauntedLarder.dll", "HauntedLarder.Haunt", "DarknessAt");
            Func<float, float> at = t => (float)darkness.Invoke(null, new object[] { t });

            Assert.Equal(0f, at(10f));
            Assert.Equal(0.93f, at(25f + 2.5f + 4f), 3);
            Assert.Equal(0.93f, at(65f + 2.5f + 4f), 3);
            Assert.Equal(0f, at(25f + 13.1f));
        }

        [Fact]
        public void AHauntNeverSwapsBackThePairsOfTheOneBefore()
        {
            MethodInfo pairs = Internal("haunted-larder", "HauntedLarder.dll", "HauntedLarder.Haunt", "Pairs");
            foreach (string id in new[] { "0c2b00b00001", "0c2ca4005e11", "abc", "f1c7a0000001" })
            {
                foreach (int crates in new[] { 3, 4, 6, 8 })
                {
                    List<int[]> plan = (List<int[]>)pairs.Invoke(null, new object[] { id, crates, 180f });
                    Assert.Equal(crates >= 4 ? 8 : 4, plan.Count);
                    foreach (int[] p in plan)
                    {
                        Assert.DoesNotContain(plan, q => q[0] == p[0] - 1 && Math.Min(q[1], q[2]) == Math.Min(p[1], p[2]) && Math.Max(q[1], q[2]) == Math.Max(p[1], p[2]));
                    }
                }
            }
        }

        [Fact]
        public void TheCarouselTurnsQuartersAndReversesEveryFourth()
        {
            MethodInfo angleAt = Internal("carousel-cafe", "CarouselCafe.dll", "CarouselCafe.Carousel", "AngleAt");
            Func<float, float> at = t =>
            {
                object[] args = { t, 180f, 0, 0f };
                return (float)angleAt.Invoke(null, args);
            };

            Assert.Equal(0f, at(10f));
            Assert.Equal(45f, at(15f + 1.25f), 3);
            Assert.Equal(90f, at(20f));
            Assert.Equal(270f, at(15f + 3 * 18f));
            Assert.Equal(180f, at(15f + 3 * 18f + 5f));
            Assert.Equal(at(179f), at(500f));
        }
    }
}

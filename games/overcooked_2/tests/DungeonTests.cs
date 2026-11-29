using System;
using System.IO;
using System.Linq;
using System.Reflection;
using Swofty.Overcooked2.Content;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    using Content = Swofty.Overcooked2.Content.Content;

    public sealed class DungeonTests : HostTest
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

        private static Type Works(string type)
        {
            return Assembly.LoadFrom(Path.Combine(Example("dungeon-works"), "DungeonWorks.dll")).GetType("DungeonWorks." + type, true);
        }

        private static object Call(Type type, string method, params object[] args)
        {
            return type.GetMethod(method, BindingFlags.Static | BindingFlags.NonPublic).Invoke(null, args);
        }

        private static string Phase(float t)
        {
            object[] args = { t, 0f };
            return Call(Works("GateClock"), "Phase", args) + " " + ((float)args[1]).ToString("0.00", System.Globalization.CultureInfo.InvariantCulture);
        }

        [Fact]
        public void TheLarderPublishesItsFoodAndTheRatRunInstructions()
        {
            AddonInfo info = Load("dungeon-larder", "DungeonLarder.dll");

            Assert.True(info.Loaded, info.Error);
            Assert.Equal(
                new[] { "glowcap", "turnip", "stew-pot", "glowcap-gruel", "turnip-stew", "gruel-slurp", "rat-run" },
                Content.All.Select(i => i.LocalId));
            RecipeSpec stew = (RecipeSpec)Content.Find("swofty.dungeon-larder/turnip-stew").Definition;
            Assert.Equal(new[] { "stewed swofty.dungeon-larder/turnip", "chopped swofty.dungeon-larder/glowcap" }, stew.Parts.Select(p => p.Prep.Split('/').Last() + " " + p.Ingredient));
            Assert.Empty(stew.Problems());
            InstructionsDefinition howTo = (InstructionsDefinition)Content.Find("swofty.dungeon-larder/rat-run").Definition;
            Assert.Equal(new[] { "Glowcap Gruel", "Turnip Stew", "The Gates", "The Rat" }, howTo.Pages.Select(p => p.Title));
            foreach (InstructionsPage page in howTo.Pages)
            {
                Assert.True(File.Exists(Path.Combine(Example("dungeon-larder"), page.Image)), page.Image);
            }
        }

        [Fact]
        public void TheWorksPublishItsPiecesAndAnimations()
        {
            AddonInfo info = Load("dungeon-works", "DungeonWorks.dll");

            Assert.True(info.Loaded, info.Error);
            Assert.Equal(
                new[] { "portcullis", "rat-hole", "mine-rails", "iron-bars", "dungeon", "shoo", "rat-scare", "rattle" },
                Content.All.Select(i => i.LocalId));
            Assert.True(Content.Find("swofty.dungeon-works/iron-bars").Placeable);
        }

        [Fact]
        public void TheGatesWarnSlamStayDownAndRiseOnTheClock()
        {
            Assert.Equal("Up 0.00", Phase(29.9f));
            Assert.Equal("Warn 0.50", Phase(30.5f));
            Assert.Equal("Slam 0.10", Phase(32.6f));
            Assert.Equal("Down 7.05", Phase(40f));
            Assert.Equal("Rise 0.25", Phase(45.2f));
            Assert.Equal("Up 0.00", Phase(46.75f));
            Assert.Equal("Warn 0.10", Phase(70.1f));
            Assert.Equal(1, (int)Call(Works("GateClock"), "Cycle", 70.1f));
        }

        [Fact]
        public void AGateOnlyBlocksAndClearsItsCellOnceItComesDown()
        {
            Type clock = Works("GateClock");
            Func<float, bool> claims = t => (bool)Call(clock, "Claims", t);
            Func<float, bool> solid = t => (bool)Call(clock, "Solid", t);

            Assert.False(claims(31f));
            Assert.False(solid(31f));
            Assert.True(claims(32.6f));
            Assert.True(claims(40f));
            Assert.True(solid(40f));
            Assert.False(claims(46.5f));
            Assert.False(solid(46.5f));
            Assert.True((float)Call(clock, "Height", 40f) < 0.01f);
            Assert.True((float)Call(clock, "Height", 20f) > 1.7f);
        }

        [Fact]
        public void TheRatCanBeShooedFromItsStartUntilJustAfterItGrabs()
        {
            Type clock = Works("RatClock");
            Func<float, bool, bool> canShoo = (t, decided) => (bool)Call(clock, "CanShoo", 1, 5.2f, t, decided);
            float grab = (float)Call(clock, "GrabAt", 1, 5.2f);

            Assert.Equal(18f + 26f + 0.8f + 2f + 2.2f, grab, 3);
            Assert.False(canShoo(43.9f, false));
            Assert.True(canShoo(44f, false));
            Assert.True(canShoo(grab + 0.29f, false));
            Assert.False(canShoo(grab + 0.31f, false));
            Assert.False(canShoo(45f, true));
            Assert.Equal(-1, (int)Call(clock, "TripAt", 17f));
            Assert.Equal(3, (int)Call(clock, "TripAt", 96f));
        }

        [Fact]
        public void TheRatNeverPicksTheSameCounterTwiceInARow()
        {
            Type clock = Works("RatClock");
            foreach (string level in new[] { "d6e0ca7ab001", "0c2b00b00001", "abc" })
            {
                int last = -1;
                for (int trip = 0; trip < 12; trip++)
                {
                    int pick = (int)Call(clock, "Target", level, trip, 4);
                    Assert.InRange(pick, 0, 3);
                    Assert.NotEqual(last, pick);
                    Assert.Equal(pick, (int)Call(clock, "Target", level, trip, 4));
                    last = pick;
                }
                Assert.Equal(0, (int)Call(clock, "Target", level, 3, 1));
                Assert.Equal(-1, (int)Call(clock, "Target", level, 3, 0));
            }
        }

        [Fact]
        public void ARatDecisionSurvivesTheTripToAGuest()
        {
            Type decision = Works("RatDecision");
            Func<string, string> parse = value =>
            {
                object d = Call(decision, "Parse", value);
                Func<string, object> field = name => decision.GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(d);
                return field("Outcome") + " " + ((float)field("At")).ToString("0.00", System.Globalization.CultureInfo.InvariantCulture) + " " + field("Item");
            };

            Assert.Equal("shoo:44.07", (string)Call(decision, "Shoo", 44.0712f));
            Assert.Equal("steal:22.49:Swofty glow cap", (string)Call(decision, "Steal", 22.49f, "Swofty glow\tcap"));
            Assert.Equal("Shoo 44.07 ", parse("shoo:44.07"));
            Assert.Equal("Steal 22.49 equipment_plate_01 (3)", parse("steal:22.49:equipment_plate_01 (3)"));
            Assert.Equal("Steal 22.49 a:b", parse("steal:22.49:a:b"));
            Assert.Equal("Miss 50.00 ", parse("miss:50.00"));
            Assert.Equal("None 0.00 ", parse("nap:12.00"));
            Assert.Equal("None 0.00 ", parse("shoo:soon"));
            Assert.Equal("None 0.00 ", parse(null));
        }

        [Fact]
        public void TheCartDwellsRidesAndClaimsADockBeforeItArrives()
        {
            Type clock = Works("CartClock");
            Func<float, int> dock = t => (int)Call(clock, "ClaimedDock", t);
            Func<float, float> along = t => (float)Call(clock, "Along", t);

            Assert.Equal(0, dock(3f));
            Assert.Equal(-1, dock(6.5f));
            Assert.Equal(1, dock(6f + 2.4f - 0.5f));
            Assert.Equal(1, dock(10f));
            Assert.Equal(0, dock(8.4f + 6f + 2.4f - 0.5f));
            Assert.Equal(0f, along(2f));
            Assert.Equal(1f, along(12f));
            Assert.Equal(0.5f, along(7.2f), 3);
            Assert.Equal(along(1f), along(1f + 16.8f), 4);
        }
    }
}

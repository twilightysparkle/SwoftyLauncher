using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using Swofty.Overcooked2.Core;
using Xunit;
using Swofty.Overcooked2.Content;

namespace Swofty.Overcooked2.Tests
{
    public class LevelTests : HostTest
    {
        private const string Sample = @"{
  ""schema"": 1,
  ""game"": ""overcooked_2"",
  ""id"": ""5ca1ab1e0c02"",
  ""name"": ""Pass the Plates"",
  ""description"": ""Two kitchens, one hatch."",
  ""author"": ""swofty"",
  ""version"": 3,
  ""base"": { ""scene"": ""s_sushi_1_1"", ""title"": ""Sushi 1-1"" },
  ""players"": { ""min"": 1, ""max"": 4 },
  ""time_limit"": 180,
  ""core"": "">=0.2.0"",
  ""layout"": {
    ""remove"": [{ ""x"": 2, ""z"": 1 }, { ""x"": 3, ""z"": 1, ""layer"": ""item"" }, { ""x"": 2, ""z"": 1 }],
    ""place"": [
      { ""kind"": ""pot"", ""x"": 0, ""z"": 0, ""rot"": 0 },
      { ""kind"": ""hob"", ""x"": 0, ""z"": 0, ""rot"": 90 },
      { ""kind"": ""crate"", ""x"": 1, ""z"": 0, ""rot"": 180, ""item"": ""Onion"" },
      { ""kind"": ""counter"", ""x"": -1, ""z"": 0, ""rot"": 270 }
    ],
    ""recipes"": [{ ""order"": ""Sushi_Fish"", ""weight"": 2, ""score"": 30 }],
    ""chefs"": [{ ""x"": 0, ""z"": -2 }]
  }
}";

        [Fact]
        public void ReadsTheContractEnvelopeAndTheLayout()
        {
            LevelFile l = CustomLevels.Parse(Sample);

            Assert.Equal("5ca1ab1e0c02", l.Id);
            Assert.Equal("Pass the Plates", l.Name);
            Assert.Equal(3, l.Version);
            Assert.Equal("s_sushi_1_1", l.Base.Scene);
            Assert.Equal("Sushi 1-1", l.Base.Title);
            Assert.Equal(1, l.Players.Min);
            Assert.Equal(4, l.Players.Max);
            Assert.Equal(180, l.TimeLimit);
            Assert.Equal(4, l.Layout.Place.Count);
            Assert.Equal("Onion", l.Layout.Place[2].Item);
            Assert.Equal(LevelRemoval.Item, l.Layout.Remove[1].Layer);
            Assert.Equal(2f, l.Layout.Recipes[0].Weight);
            Assert.Equal(30, l.Layout.Recipes[0].Score);
            Assert.Equal(0, l.Layout.Chefs[0].X);
        }

        [Fact]
        public void WritingIsStableAcrossRoundTrips()
        {
            string once = CustomLevels.ToJson(CustomLevels.Parse(Sample));
            string twice = CustomLevels.ToJson(CustomLevels.Parse(once));

            Assert.Equal(once, twice);
            Assert.Contains("\"id\": \"5ca1ab1e0c02\"", once);
            Assert.Contains("{\"kind\": \"crate\", \"x\": 1, \"z\": 0, \"rot\": 180, \"item\": \"Onion\"}", once);
        }

        [Fact]
        public void TheSameJsonGivesTheSamePlanEveryTime()
        {
            string[] first = LevelPlan.Build(CustomLevels.Parse(Sample)).Describe().ToArray();
            for (int i = 0; i < 5; i++)
            {
                Assert.Equal(first, LevelPlan.Build(CustomLevels.Parse(CustomLevels.ToJson(CustomLevels.Parse(Sample)))).Describe().ToArray());
            }
            Assert.Equal(new[]
            {
                "remove all 2,1",
                "remove item 3,1",
                "station hob 0,0 rot 90",
                "station crate:Onion 1,0 rot 180",
                "station counter -1,0 rot 270",
                "item pot 0,0 rot 0",
                "chef 0,-2",
            }, first);
        }

        [Theory]
        [InlineData("\"game\": \"overcooked_2\"", "\"game\": \"f1_25\"", "not overcooked_2")]
        [InlineData("\"id\": \"5ca1ab1e0c02\"", "\"id\": \"XYZ\"", "12 lowercase hex")]
        [InlineData("\"schema\": 1", "\"schema\": 9", "newer Swofty Core")]
        [InlineData("\"kind\": \"counter\"", "\"kind\": \"teleporter\"", "unknown kind \"teleporter\"")]
        [InlineData(", \"item\": \"Onion\"", "", "crate with no item")]
        [InlineData("\"rot\": 270", "\"rot\": 45", "use 0, 90, 180 or 270")]
        [InlineData("\"x\": -1, \"z\": 0", "\"x\": 1, \"z\": 0", "second station on cell 1,0")]
        [InlineData("\"x\": -1, \"z\": 0", "\"x\": -99, \"z\": 0", "outside the kitchen grid")]
        [InlineData("\"time_limit\": 180", "\"time_limit\": 5", "time_limit must be between")]
        [InlineData("\"scene\": \"s_sushi_1_1\", ", "", "no base scene")]
        [InlineData("\"name\": \"Pass the Plates\"", "\"name\": \"  \"", "no name")]
        public void RefusesBadLevelsWithAReason(string from, string to, string reason)
        {
            string json = Sample.Replace(from.Replace("\"", "\"\"").Replace("\"\"", "\""), to);
            Assert.NotEqual(Sample, json);

            FormatException e = Assert.Throws<FormatException>(() => CustomLevels.Parse(json));

            Assert.Contains(reason, e.Message);
        }

        private const string V2 = @"{
  ""schema"": 2,
  ""game"": ""overcooked_2"",
  ""id"": ""7ac0e5da0001"",
  ""name"": ""Taco Tuesday"",
  ""version"": 1,
  ""base"": { ""scene"": ""s_dlc_2_1"", ""title"": ""Taco"" },
  ""time_limit"": 240,
  ""core"": "">=0.3.0"",
  ""addons"": [{ ""id"": ""swofty.taco-stand"", ""version"": ""1.0.0"", ""name"": ""Taco Stand"" }],
  ""layout"": {
    ""place"": [
      { ""kind"": ""swofty.taco-stand/comal"", ""x"": 0, ""z"": 0, ""rot"": 0 },
      { ""kind"": ""crate"", ""x"": 1, ""z"": 0, ""rot"": 0, ""item"": ""swofty.taco-stand/tortilla"" }
    ],
    ""custom_recipes"": [{
      ""id"": ""taco"", ""name"": ""Taco"", ""container"": ""plate"",
      ""parts"": [{ ""ingredient"": ""swofty.taco-stand/tortilla"", ""prep"": ""swofty.taco-stand/toasted"" }, { ""ingredient"": ""Lettuce"", ""prep"": ""chopped"" }],
      ""score"": 40, ""time"": 60
    }],
    ""movement"": ""swofty.taco-stand/hot-sauce"",
    ""recipes"": [{ ""recipe"": ""taco"", ""weight"": 2 }, { ""recipe"": ""swofty.taco-stand/burrito"", ""weight"": 1 }, { ""order"": ""Sushi_Fish"", ""weight"": 1 }]
  }
}";

        [Fact]
        public void AnAddonKnowsWhenThePlayedLevelPickedIt()
        {
            List<bool> started = new List<bool>();
            Swofty.Overcooked2.Levels.LevelStarted += level => started.Add(level.Picks("swofty.taco-stand"));

            CustomLevels.SetCurrent(CustomLevels.Parse(V2));

            Assert.Equal(new[] { true }, started);
            Assert.Equal(new[] { "swofty.taco-stand" }, Swofty.Overcooked2.Levels.Current.Addons);
            Assert.Throws<NotSupportedException>(() => ((IList<string>)Swofty.Overcooked2.Levels.Current.Addons).Add("x"));
            Assert.True(Swofty.Overcooked2.Levels.Picks("swofty.taco-stand"));
            Assert.False(Swofty.Overcooked2.Levels.Picks("swofty.carousel-cafe"));
            Assert.False(Swofty.Overcooked2.Levels.Picks("SWOFTY.TACO-STAND"));
            Assert.False(Swofty.Overcooked2.Levels.Picks(null));

            CustomLevels.SetCurrent(null);

            Assert.False(Swofty.Overcooked2.Levels.Picks("swofty.taco-stand"));
            CustomLevels.SetCurrent(CustomLevels.Parse(Sample));
            Assert.Empty(Swofty.Overcooked2.Levels.Current.Addons);
            Assert.False(Swofty.Overcooked2.Levels.Current.Picks("swofty.taco-stand"));
        }

        [Fact]
        public void ReadsAndWritesAVersionTwoLevel()
        {
            LevelFile l = CustomLevels.Parse(V2);

            Assert.Equal(2, l.Schema);
            Assert.Equal("Taco Stand", l.Addons[0].Name);
            Assert.Equal("swofty.taco-stand/hot-sauce", l.Layout.Movement);
            RecipeSpec taco = l.Layout.FindCustom("taco");
            Assert.Equal(2, taco.Parts.Count);
            Assert.Equal("swofty.taco-stand/toasted", taco.Parts[0].Prep);
            Assert.Equal(40, taco.Score);
            Assert.Equal("taco", l.Layout.Recipes[0].Key);
            Assert.Null(l.Layout.Recipes[0].Order);
            Assert.Equal("Sushi_Fish", l.Layout.Recipes[2].Key);
            Assert.True(LevelKinds.IsContent(l.Layout.Place[0].Kind));
            string once = CustomLevels.ToJson(l);
            Assert.Equal(once, CustomLevels.ToJson(CustomLevels.Parse(once)));
            Assert.Contains("\"custom_recipes\": [", once);
            Assert.Contains("{\"recipe\": \"taco\", \"weight\": 2}", once);
        }

        [Fact]
        public void AVersionOneLevelStillLoadsAndSavesAsVersionTwo()
        {
            LevelFile l = CustomLevels.Parse(Sample);
            Assert.Equal(1, l.Schema);
            Assert.DoesNotContain("\"addons\"", CustomLevels.ToJson(l));

            l.PrepareSave();

            Assert.Equal(2, l.Schema);
            Assert.Equal(">=0.2.0", l.Core);
            Assert.Contains("\"addons\": []", CustomLevels.ToJson(l));
            LevelFile v2 = CustomLevels.Parse(V2);
            v2.PrepareSave();
            Assert.Equal(">=0.3.0", v2.Core);
        }

        [Theory]
        [InlineData("{ \"id\": \"swofty.taco-stand\", \"version\": \"1.0.0\", \"name\": \"Taco Stand\" }", "", "doesn't list the addon swofty.taco-stand")]
        [InlineData("\"version\": \"1.0.0\", \"name\"", "\"name\"", "needs a version")]
        [InlineData("{ \"recipe\": \"taco\", \"weight\": 2 }", "{ \"recipe\": \"nacho\", \"weight\": 2 }", "doesn't define")]
        [InlineData("{ \"recipe\": \"taco\", \"weight\": 2 }", "{ \"recipe\": \"taco\", \"order\": \"x\" }", "either an order or a recipe")]
        [InlineData("\"id\": \"taco\"", "\"id\": \"a/b\"", "needs an id without a slash")]
        [InlineData("\"name\": \"Taco\"", "\"name\": \"\"", "has no name")]
        [InlineData("\"score\": 40, \"time\": 60", "\"score\": 40, \"time\": 2", "time from 10 to 600")]
        [InlineData("\"movement\": \"swofty.taco-stand/hot-sauce\"", "\"movement\": \"fast\"", "addon's movement id")]
        [InlineData("\"swofty.taco-stand/comal\"", "\"other.addon/comal\"", "doesn't list the addon other.addon")]
        public void RefusesBadVersionTwoLevels(string from, string to, string reason)
        {
            string json = V2.Replace(from, to);
            Assert.NotEqual(V2, json);

            FormatException e = Assert.Throws<FormatException>(() => CustomLevels.Parse(json));

            Assert.Contains(reason, e.Message);
        }

        [Fact]
        public void ALevelNeedsItsAddonsAtACompatibleVersion()
        {
            LevelFile l = CustomLevels.Parse(V2);

            Assert.Single(LevelAddons.Missing(l, new List<AddonInfo>()));
            Assert.Empty(LevelAddons.Missing(l, new[] { Addon("swofty.taco-stand", "1.0.0", true) }));
            Assert.Empty(LevelAddons.Missing(l, new[] { Addon("swofty.taco-stand", "1.4.2", true) }));
            Assert.Equal("0.9.0", LevelAddons.Missing(l, new[] { Addon("swofty.taco-stand", "0.9.0", true) })[0].Loaded);
            Assert.Single(LevelAddons.Missing(l, new[] { Addon("swofty.taco-stand", "2.0.0", true) }));
            Assert.Single(LevelAddons.Missing(l, new[] { Addon("swofty.taco-stand", "1.0.0", false) }));
            List<MissingAddon> missing = LevelAddons.Missing(l, new List<AddonInfo>());
            string reason = LevelAddons.Reason(l, missing);
            Assert.Contains("Taco Stand 1.0.0", reason);
            Assert.Contains("Discover", reason);
            Assert.Equal("{\"event\": \"need_addons\", \"for\": \"level\", \"level\": \"7ac0e5da0001\", \"addons\": [{\"id\": \"swofty.taco-stand\", \"version\": \"1.0.0\", \"name\": \"Taco Stand\"}]}", LevelAddons.NeedAddons("level", l.Id, missing));
        }

        private static AddonInfo Addon(string id, string version, bool loaded)
        {
            return (AddonInfo)Activator.CreateInstance(typeof(AddonInfo), System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance, null, new object[] { id, id, version, loaded, loaded ? null : "failed" }, null);
        }

        [Fact]
        public void RefusesSomethingThatIsNotALevel()
        {
            Assert.Contains("not JSON", Assert.Throws<FormatException>(() => CustomLevels.Parse("{nope")).Message);
            Assert.Contains("not a JSON object", Assert.Throws<FormatException>(() => CustomLevels.Parse("[1]")).Message);
            string huge = "{\"pad\": \"" + new string('x', LevelFile.MaxJsonBytes) + "\"}";
            Assert.Contains("512 KB", Assert.Throws<FormatException>(() => CustomLevels.Parse(huge)).Message);
        }

        [Fact]
        public void SavingMakesAnIdAndBumpsTheVersion()
        {
            string levels = Path.Combine(DataDir, "levels");
            LevelFile l = CustomLevels.Parse(Sample);
            l.Id = null;
            l.Version = 1;
            System.Random random = new System.Random(7);

            string dir = LevelStore.Save(levels, l, new byte[] { 1, 2, 3 }, random);

            Assert.True(LevelFile.IsId(l.Id));
            Assert.Equal(Path.Combine(levels, "mine", l.Id), dir);
            Assert.Equal(1, l.Version);
            Assert.Equal(new byte[] { 1, 2, 3 }, File.ReadAllBytes(Path.Combine(dir, "thumbnail.png")));
            Assert.Empty(Directory.GetFiles(dir, "*.tmp"));

            string id = l.Id;
            LevelStore.Save(levels, l, null, random);
            LevelFile again = LevelStore.Load(dir);

            Assert.Equal(id, again.Id);
            Assert.Equal(2, again.Version);
            Assert.Equal(dir, again.Dir);
        }

        [Fact]
        public void SavingSomeoneElsesLevelMakesACopy()
        {
            string levels = Path.Combine(DataDir, "levels");
            string downloaded = Path.Combine(levels, "downloaded", "5ca1ab1e0c02");
            Directory.CreateDirectory(downloaded);
            File.WriteAllText(Path.Combine(downloaded, "level.json"), Sample);
            LevelFile l = LevelStore.Load(downloaded);

            string dir = LevelStore.Save(levels, l, null, new System.Random(1));

            Assert.NotEqual("5ca1ab1e0c02", l.Id);
            Assert.Equal(1, l.Version);
            Assert.StartsWith(Path.Combine(levels, "mine"), dir);
            Assert.True(File.Exists(Path.Combine(downloaded, "level.json")));
        }

        [Fact]
        public void TheInboxIsReadInNameOrderAndEmptied()
        {
            string inbox = Path.Combine(Root, "inbox");
            string outbox = Path.Combine(Root, "outbox");
            Directory.CreateDirectory(inbox);
            File.WriteAllText(Path.Combine(inbox, "1700000000002-1.json"), "{\"cmd\": \"open_editor\"}");
            File.WriteAllText(Path.Combine(inbox, "1700000000001-1.json"), "{\"cmd\": \"play_level\", \"dir\": \"/abs/level\"}");
            File.WriteAllText(Path.Combine(inbox, "1700000000003-1.json"), "not json");
            File.WriteAllText(Path.Combine(inbox, "1700000000004-1.json.tmp"), "{\"cmd\": \"play_level\"}");
            LevelInbox box = new LevelInbox(inbox, outbox);
            List<string> errors = new List<string>();

            List<LevelCommand> commands = box.Take(errors);

            Assert.Equal(new[] { "play_level /abs/level", "open_editor " }, commands.Select(c => c.Cmd + " " + c.Dir));
            Assert.Single(errors);
            Assert.StartsWith("1700000000003-1.json", errors[0]);
            Assert.Equal(new[] { "1700000000004-1.json.tmp" }, Directory.GetFiles(inbox).Select(Path.GetFileName));
        }

        [Fact]
        public void AnInboxFileThatCannotBeDeletedIsHandledOnce()
        {
            if (OperatingSystem.IsWindows())
            {
                return;
            }
            string inbox = Path.Combine(Root, "locked-inbox");
            Directory.CreateDirectory(inbox);
            File.WriteAllText(Path.Combine(inbox, "1700000000001-1.json"), "{\"cmd\": \"play_level\", \"dir\": \"/abs/level\"}");
            LevelInbox box = new LevelInbox(inbox, Path.Combine(Root, "outbox"));
            List<string> errors = new List<string>();
            File.SetUnixFileMode(inbox, UnixFileMode.UserRead | UnixFileMode.UserExecute);
            try
            {
                Assert.Single(box.Take(errors));
                Assert.Contains("not handled again", Assert.Single(errors));
                Assert.Empty(box.Take(errors));
            }
            finally
            {
                File.SetUnixFileMode(inbox, UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute);
            }
            Assert.Empty(box.Take(errors));
            Assert.Empty(Directory.GetFiles(inbox));
        }

        [Fact]
        public void ALevelFolderIsTheEditorsWhateverTheCaseOnWindows()
        {
            string levels = Path.Combine(Root, "levels");
            string mine = Path.Combine(levels, "mine", "5ca1ab1e0c02");
            Assert.True(LevelStore.IsMine(levels, mine));
            Assert.False(LevelStore.IsMine(levels, Path.Combine(levels, "downloaded", "5ca1ab1e0c02")));
            Assert.Equal(Path.DirectorySeparatorChar == '\\', LevelStore.IsMine(levels, mine.ToUpperInvariant()));
        }

        [Fact]
        public void TheOutboxGetsWholeEventFiles()
        {
            string outbox = Path.Combine(Root, "session", "outbox");
            LevelInbox box = new LevelInbox(Path.Combine(Root, "session", "inbox"), outbox);

            box.Send(LevelInbox.LevelSaved("/abs/mine/5ca1ab1e0c02", "5ca1ab1e0c02", 3));
            box.Send(LevelInbox.LevelStarted("5ca1ab1e0c02", true, 3, 3));
            box.Send(LevelInbox.LevelRefused("5ca1ab1e0c02", "Two players aren't on Swofty Launcher"));

            string[] files = Directory.GetFiles(outbox).OrderBy(f => f, StringComparer.Ordinal).ToArray();
            Assert.Equal(3, files.Length);
            Assert.All(files, f => Assert.Matches(@"^\d+-\d+\.json$", Path.GetFileName(f)));
            Assert.Equal("{\"event\": \"level_saved\", \"dir\": \"/abs/mine/5ca1ab1e0c02\", \"id\": \"5ca1ab1e0c02\", \"version\": 3}\n", File.ReadAllText(files[0]));
            Assert.Equal("{\"event\": \"level_started\", \"id\": \"5ca1ab1e0c02\", \"online\": true, \"players\": 3, \"swofty_players\": 3}\n", File.ReadAllText(files[1]));
            Assert.Contains("\"reason\": \"Two players aren't on Swofty Launcher\"", File.ReadAllText(files[2]));
        }

        [Fact]
        public void TheSessionCarriesTheLevelPaths()
        {
            Session s = Session.Parse("{\"schema\": 1, \"data_dir\": \"/d/games/overcooked_2\", \"levels_dir\": \"/d/games/overcooked_2/levels\", \"inbox\": \"/d/s/1/inbox\", \"play_level\": \"/d/games/overcooked_2/levels/downloaded/5ca1ab1e0c02\"}");
            s.Path = "/d/s/1/session.json";

            Assert.Equal("/d/games/overcooked_2/levels", s.EffectiveLevelsDir);
            Assert.Equal("/d/s/1/inbox", s.Inbox);
            Assert.Equal(TestPaths.Host("/d/s/1/outbox"), s.Outbox);
            Assert.Equal("/d/games/overcooked_2/levels/downloaded/5ca1ab1e0c02", s.PlayLevel);
            Assert.Equal(Path.Combine("/d/games/overcooked_2", "levels"), Session.Parse("{\"schema\": 1, \"data_dir\": \"/d/games/overcooked_2\"}").EffectiveLevelsDir);
        }

        [Fact]
        public void ArmingTellsTheOnlineLaneAndOnlyMatchesItsScene()
        {
            CustomLevels.ResetForTests();
            List<string> armed = new List<string>();
            CustomLevels.Armed += l => armed.Add(l.Id);
            LevelFile level = CustomLevels.Parse(Sample);

            CustomLevels.Arm(level);

            Assert.Equal(new[] { "5ca1ab1e0c02" }, armed);
            Assert.Same(level, CustomLevels.Pending);
            Assert.Null(CustomLevels.TakeArmed("s_sushi_1_2"));
            Assert.Same(level, CustomLevels.TakeArmed("s_sushi_1_1"));
            CustomLevels.Disarm();
            Assert.Null(CustomLevels.Pending);
            Assert.Null(CustomLevels.TakeArmed("s_sushi_1_1"));
            CustomLevels.ResetForTests();
        }

        [Fact]
        public void TheStdLibSeesTheCurrentLevelAndItsEvents()
        {
            CustomLevels.ResetForTests();
            List<string> seen = new List<string>();
            Levels.LevelStarted += l => seen.Add("started " + l.Id + " " + l.Name + " " + l.BaseScene);
            Levels.LevelEnded += l => seen.Add("ended " + l.Id);
            LevelFile level = CustomLevels.Parse(Sample);

            CustomLevels.SetCurrent(level);
            Assert.Equal("Pass the Plates", Levels.Current.Name);
            Assert.Same(level, CustomLevels.Current);
            CustomLevels.SetCurrent(null);

            Assert.Null(Levels.Current);
            Assert.Equal(new[] { "started 5ca1ab1e0c02 Pass the Plates s_sushi_1_1", "ended 5ca1ab1e0c02" }, seen);
            CustomLevels.ResetForTests();
        }

        [Fact]
        public void PlayNeedsTheGame()
        {
            CustomLevels.ResetForTests();
            Assert.Throws<InvalidOperationException>(() => CustomLevels.Play(CustomLevels.Parse(Sample)));
        }

        [Fact]
        public void EveryKindHasALayer()
        {
            Assert.Equal(LevelKinds.All.Length, LevelKinds.All.Select(k => k.Name).Distinct().Count());
            Assert.Equal(KindLayer.Station, LevelKinds.Find("crate").Layer);
            Assert.True(LevelKinds.Find("crate").NeedsItem);
            Assert.Equal(KindLayer.Item, LevelKinds.Find("extinguisher").Layer);
            Assert.Null(LevelKinds.Find("teleporter"));
        }

        [Fact]
        public void HookThatThrowsDoesNotStopTheRest()
        {
            List<string> installed = new List<string>();
            List<string> failures = new List<string>();
            HookSet hooks = new HookSet((name, e) => failures.Add(name + ": " + e.Message));
            hooks.Install("first", () => installed.Add("first"));
            hooks.Install("lookup", () => { throw new System.Reflection.AmbiguousMatchException("two GetLevelID"); });
            hooks.Install("last", () => installed.Add("last"));
            Assert.Equal(new[] { "first", "last" }, installed);
            Assert.Equal(new[] { "lookup: two GetLevelID" }, failures);
            Assert.Equal(new[] { "lookup" }, hooks.Broken);
        }
    }
}

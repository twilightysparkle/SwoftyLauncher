using System;
using System.IO;
using System.Linq;
using Swofty.Overcooked2.Content;
using Swofty.Overcooked2.Core;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    using Content = Swofty.Overcooked2.Content.Content;

    public class InstructionsTests : HostTest
    {
        private static string Registers(string className, string body)
        {
            return @"
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
public sealed class " + className + @" : IAddon
{
    public void Load(AddonContext ctx)
    {
        " + body + @"
    }
}";
        }

        private const string Level = @"{
  ""schema"": 2,
  ""game"": ""overcooked_2"",
  ""id"": ""d0d0d0d0d0d0"",
  ""name"": ""The Dungeon"",
  ""version"": 1,
  ""base"": { ""scene"": ""s_sushi_1_1"", ""title"": ""Sushi 1-1"" },
  ""core"": "">=0.4.0"",
  ""addons"": [{ ""id"": ""swofty.dungeon"", ""version"": ""1.0.0"", ""name"": ""Dungeon"" }],
  INSTRUCTIONS
  ""layout"": { ""recipes"": [{ ""order"": ""Sushi_Fish"" }] }
}";

        private static string With(string instructions)
        {
            return Level.Replace("INSTRUCTIONS", instructions == null ? string.Empty : "\"instructions\": " + instructions + ",");
        }

        [Fact]
        public void AnAddonRegistersASetWithPictures()
        {
            string dll = BuildAddon("swofty.dungeon", Registers("D", @"
        Content.Instructions(""how-to-cook"")
            .Name(""Dungeon kitchen"")
            .Title(""Gruel"")
            .Label(""How to cook"")
            .Page(""Chop the mushrooms, then boil them."", ""art/steps.png"")
            .Page(""The doors drop on a timer."", ""art/doors.png"", ""Mind the doors"")
            .Page(""Shoo the rat."");"));
            Directory.CreateDirectory(Path.Combine(AddonDir("swofty.dungeon"), "art"));
            File.WriteAllBytes(Path.Combine(AddonDir("swofty.dungeon"), "art", "steps.png"), new byte[] { 1 });
            File.WriteAllBytes(Path.Combine(AddonDir("swofty.dungeon"), "art", "doors.png"), new byte[] { 1 });

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("swofty.dungeon", dll))));

            Assert.True(info.Loaded, info.Error);
            ContentItem item = Content.Find("swofty.dungeon/how-to-cook");
            Assert.Equal(ContentKind.Instructions, item.Kind);
            Assert.False(item.Placeable);
            InstructionsDefinition set = (InstructionsDefinition)item.Definition;
            Assert.Equal("Gruel", set.Title);
            Assert.Equal("How to cook", set.Label);
            Assert.Equal(new[] { "art/steps.png", "art/doors.png", null }, set.Pages.Select(p => p.Image));
            Assert.Equal(new[] { null, "Mind the doors", null }, set.Pages.Select(p => p.Title));
            Assert.Equal("Shoo the rat.", set.Pages[2].Text);
            Assert.Throws<NotSupportedException>(() => set.Pages.Clear());
        }

        [Fact]
        public void ABadSetFailsTheAddonWithEveryProblem()
        {
            string dll = BuildAddon("bad", Registers("B", @"
        Content.Instructions(""empty"");
        Content.Instructions(""long"").Title(new string('t', 61)).Page(new string('x', 401)).Page("""").Page(""a"").Page(""b"").Page(""c"");
        Content.Instructions(""lost"").Page(""text"", ""art/missing.png"");"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("bad", dll))));

            Assert.False(info.Loaded);
            Assert.Contains("bad/empty: instructions have 1 to 4 pages", info.Error);
            Assert.Contains("bad/long: the title is longer than 60 characters", info.Error);
            Assert.Contains("bad/long: instructions have 1 to 4 pages", info.Error);
            Assert.Contains("bad/long: page 1's text is longer than 400 characters", info.Error);
            Assert.Contains("bad/long: page 2 needs text or an image", info.Error);
            Assert.Contains("bad/lost: the picture art/missing.png is not in the addon folder", info.Error);
        }

        [Fact]
        public void APageImageIsAPngInsideTheAddon()
        {
            string dll = BuildAddon("paths", Registers("P", @"Content.Instructions(""a"").Page(""x"", ""../up.png"");"));
            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("paths", dll))));
            Assert.False(info.Loaded);
            Assert.Contains("must be a path inside the addon folder", info.Error);

            string jpg = BuildAddon("jpg", Registers("J", @"Content.Instructions(""a"").Page(""x"", ""art/a.jpg"");"));
            info = Assert.Single(LoadAll(SessionWith(new Entry("jpg", jpg))));
            Assert.False(info.Loaded);
            Assert.Contains("art/a.jpg is not a .png file", info.Error);
        }

        [Fact]
        public void ALevelNamesAnAddonsSet()
        {
            LevelFile l = CustomLevels.Parse(With("\"swofty.dungeon/how-to-cook\""));

            Assert.True(l.Instructions.IsSet);
            Assert.Equal("swofty.dungeon/how-to-cook", l.Instructions.Set);
            string json = CustomLevels.ToJson(l);
            Assert.Contains("\"instructions\": \"swofty.dungeon/how-to-cook\",", json);
            Assert.Equal(json, CustomLevels.ToJson(CustomLevels.Parse(json)));
        }

        [Fact]
        public void ALevelHasItsOwnTextPages()
        {
            LevelFile l = CustomLevels.Parse(With(@"{ ""title"": ""Pass the Plates"", ""label"": ""How to play"", ""pages"": [{ ""text"": ""Two kitchens, one hatch."" }, { ""title"": ""Plates"", ""text"": ""Wash them."" }] }"));

            Assert.False(l.Instructions.IsSet);
            Assert.Equal("Pass the Plates", l.Instructions.Title);
            Assert.Equal("How to play", l.Instructions.Label);
            Assert.Equal(new[] { "Two kitchens, one hatch.", "Wash them." }, l.Instructions.Pages.Select(p => p.Text));
            Assert.Equal(new[] { null, "Plates" }, l.Instructions.Pages.Select(p => p.Title));
            Assert.All(l.Instructions.Pages, p => Assert.Null(p.Image));
            string json = CustomLevels.ToJson(l);
            Assert.Contains("{\"title\": \"Plates\", \"text\": \"Wash them.\"}", json);
            Assert.Equal(json, CustomLevels.ToJson(CustomLevels.Parse(json)));
        }

        [Fact]
        public void WithoutInstructionsTheLevelKeepsTheGamesOwn()
        {
            LevelFile l = CustomLevels.Parse(With(null));

            Assert.Null(l.Instructions);
            Assert.DoesNotContain("instructions", CustomLevels.ToJson(l));
        }

        [Fact]
        public void InstructionsNeedTheNewerCore()
        {
            LevelFile l = CustomLevels.Parse(With("\"swofty.dungeon/how-to-cook\""));
            l.PrepareSave();
            Assert.Equal(">=0.4.0", l.Core);

            l.Instructions = null;
            l.PrepareSave();
            Assert.Equal(">=0.3.0", l.Core);
        }

        [Fact]
        public void ASetShowsItsPagesInTheGamesCapitals()
        {
            string dll = BuildAddon("swofty.dungeon", Registers("D", @"
        Content.Instructions(""how-to-cook"")
            .Name(""Dungeon kitchen"")
            .Label(""How to cook"")
            .Page(""Chop the mushrooms."", ""art/steps.png"")
            .Page(""Mind the doors."", null, ""The doors"");"));
            Directory.CreateDirectory(Path.Combine(AddonDir("swofty.dungeon"), "art"));
            File.WriteAllBytes(Path.Combine(AddonDir("swofty.dungeon"), "art", "steps.png"), new byte[] { 1 });
            Assert.True(Assert.Single(LoadAll(SessionWith(new Entry("swofty.dungeon", dll)))).Loaded);
            string problem;

            var pages = InstructionsPages.For(CustomLevels.Parse(With("\"swofty.dungeon/how-to-cook\"")), Content.Find, out problem);

            Assert.Null(problem);
            Assert.Equal(new[] { "DUNGEON KITCHEN", "THE DOORS" }, pages.Select(p => p.Title));
            Assert.All(pages, p => Assert.Equal("HOW TO COOK", p.Label));
            Assert.Equal(new[] { "CHOP THE MUSHROOMS.", "MIND THE DOORS." }, pages.Select(p => p.Text));
            Assert.Equal(Path.Combine(AddonDir("swofty.dungeon"), "art/steps.png"), pages[0].Image);
            Assert.Null(pages[1].Image);
            Assert.Equal(new[] { 1, 2 }, pages.Select(p => p.Number));
            Assert.All(pages, p => Assert.Equal(2, p.Count));
        }

        [Fact]
        public void ALevelsOwnPagesTakeTheLevelNameAsTitle()
        {
            string problem;

            var pages = InstructionsPages.For(CustomLevels.Parse(With(@"{ ""pages"": [{ ""text"": ""Pass the plates."" }] }")), Content.Find, out problem);

            ShownPage page = Assert.Single(pages);
            Assert.Equal("THE DUNGEON", page.Title);
            Assert.Null(page.Label);
            Assert.Equal("PASS THE PLATES.", page.Text);
            Assert.Null(page.Image);
        }

        [Fact]
        public void ASetThatIsNotLoadedShowsNothing()
        {
            string problem;

            var pages = InstructionsPages.For(CustomLevels.Parse(With("\"swofty.dungeon/how-to-cook\"")), Content.Find, out problem);

            Assert.Null(pages);
            Assert.Equal("the instructions swofty.dungeon/how-to-cook aren't loaded", problem);
            Assert.Null(InstructionsPages.For(CustomLevels.Parse(With(null)), Content.Find, out problem));
        }

        [Theory]
        [InlineData("\"how-to-cook\"", "an addon's instructions id")]
        [InlineData("\"other.addon/how-to-cook\"", "doesn't list the addon other.addon")]
        [InlineData("7", "not an instructions id or an object with pages")]
        [InlineData("{ \"title\": \"x\" }", "instructions has no pages array")]
        [InlineData("{ \"pages\": [] }", "instructions have 1 to 4 pages")]
        [InlineData("{ \"pages\": [{ \"text\": \"\" }] }", "page 1 needs text or an image")]
        [InlineData("{ \"pages\": [{ \"text\": \"a\", \"image\": \"a.png\" }] }", "a level's own pages are text")]
        [InlineData("{ \"pages\": [{ \"text\": \"a\" }, { \"text\": \"b\" }, { \"text\": \"c\" }, { \"text\": \"d\" }, { \"text\": \"e\" }] }", "1 to 4 pages")]
        public void RefusesBadInstructions(string instructions, string reason)
        {
            FormatException e = Assert.Throws<FormatException>(() => CustomLevels.Parse(With(instructions)));

            Assert.Contains(reason, e.Message);
        }
    }
}

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using Swofty.Overcooked2.Content;
using Swofty.Overcooked2.Core;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    using Content = Swofty.Overcooked2.Content.Content;

    public class ContentTests : HostTest
    {
        private static string Registers(string className, string body)
        {
            return @"
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using Swofty.Overcooked2.Tests;
public sealed class " + className + @" : IAddon
{
    public void Load(AddonContext ctx)
    {
        " + body + @"
    }
}";
        }

        private const string TwoFoods = @"
        Content.Ingredient(""one"").LooksLike(""Tomato"").Crate();
        Content.Ingredient(""two"").LooksLike(""onion"").Preps(""chopped"");";

        private void Manifest(string id, string version, string dll, bool levelContent = true)
        {
            File.WriteAllText(Path.Combine(AddonDir(id), "swofty.json"),
                "{\"id\": " + Json.Quote(id) + ", \"name\": \"N " + id + "\", \"version\": " + Json.Quote(version) + ", \"level_content\": " + (levelContent ? "true" : "false")
                + ", \"compat\": {\"game\": \"overcooked_2\"}, \"assemblies\": [" + Json.Quote(dll) + "]}");
        }

        [Fact]
        public void NumbersContentByAddonIdThenRegistrationOrder()
        {
            string z = BuildAddon("z.addon", Registers("Z", TwoFoods));
            string a = BuildAddon("a.addon", Registers("A", TwoFoods));

            List<AddonInfo> infos = LoadAll(SessionWith(new Entry("z.addon", z), new Entry("a.addon", a)));

            Assert.All(infos, i => Assert.True(i.Loaded, i.Error));
            Assert.Equal(new[] { "a.addon/one", "a.addon/two", "z.addon/one", "z.addon/two" }, Content.All.Select(i => i.Id));
            Assert.Equal(new[] { 0, 1, 2, 3 }, Content.All.Select(i => i.Number));
        }

        [Fact]
        public void TheSameAddonsGiveTheSameNumbersInAnySessionOrder()
        {
            string z = BuildAddon("z.addon", Registers("Z", TwoFoods));
            string a = BuildAddon("a.addon", Registers("A", TwoFoods));
            LoadAll(SessionWith(new Entry("a.addon", a), new Entry("z.addon", z)));
            string[] first = Content.All.Select(i => i.Number + " " + i.Id).ToArray();

            Content.ResetForTests();
            string z2 = BuildAddon("z.addon", Registers("Z2", TwoFoods));
            string a2 = BuildAddon("a.addon", Registers("A2", TwoFoods));
            LoadAll(SessionWith(new Entry("z.addon", z2), new Entry("a.addon", a2)));

            Assert.Equal(first, Content.All.Select(i => i.Number + " " + i.Id).ToArray());
        }

        [Fact]
        public void ContentAfterTheFirstKitchenIsAppendedWithoutRenumbering()
        {
            string m = BuildAddon("m.addon", Registers("M", TwoFoods));
            LoadAll(SessionWith(new Entry("m.addon", m)));
            ContentRegistry.Seal();
            string a = BuildAddon("a.addon", Registers("A", TwoFoods));
            Manifest("a.addon", "1.0.0", a);

            HotLoadResult result = new AddonLoader(Log).LoadMore(new[] { AddonDir("a.addon") }, SessionWith(), Runtime.Addons);

            Assert.Empty(result.Failed);
            Assert.Equal(new[] { "0 m.addon/one", "1 m.addon/two", "2 a.addon/one", "3 a.addon/two" }, Content.All.Select(i => i.Number + " " + i.Id));
        }

        [Fact]
        public void BeforeTheFirstKitchenAHotLoadSortsIn()
        {
            string m = BuildAddon("m.addon", Registers("M", TwoFoods));
            LoadAll(SessionWith(new Entry("m.addon", m)));
            string a = BuildAddon("a.addon", Registers("A", TwoFoods));
            Manifest("a.addon", "1.0.0", a);

            new AddonLoader(Log).LoadMore(new[] { AddonDir("a.addon") }, SessionWith(), Runtime.Addons);

            Assert.Equal(new[] { "0 a.addon/one", "1 a.addon/two", "2 m.addon/one", "3 m.addon/two" }, Content.All.Select(i => i.Number + " " + i.Id));
        }

        [Fact]
        public void FillsTheItemFromItsAddon()
        {
            string dll = BuildAddon("taco", Registers("T", @"Content.Ingredient(""tortilla"").Name(""Tortilla"").LooksLike(""Dough"").Tint(""#E8C890"").Crate().Preps(""toasted"", ""chopped""); Content.Station(""comal"").Prep(""toasted"");"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("taco", dll) { Name = "Taco Stand" })));

            Assert.True(info.Loaded, info.Error);
            ContentItem item = Content.Find("taco/tortilla");
            Assert.NotNull(item);
            Assert.Equal("taco", item.Addon);
            Assert.Equal("1.2.3", item.AddonVersion);
            Assert.Equal("Tortilla", item.Name);
            Assert.Equal("Taco Stand", item.Category);
            Assert.Equal(ContentKind.Ingredient, item.Kind);
            Assert.True(item.Placeable);
            IngredientDefinition def = (IngredientDefinition)item.Definition;
            Assert.Equal("#e8c890", def.Tint);
            Assert.Equal(new[] { "taco/toasted", "chopped" }, def.Preps);
            Assert.Contains("01:02:03 [core] taco registered 2 content items", LogLines);
        }

        [Fact]
        public void RaisesRegisteredOncePerItemInOrder()
        {
            List<string> seen = new List<string>();
            Content.Registered += i => seen.Add(i.Id);
            string dll = BuildAddon("r", Registers("R", TwoFoods));

            LoadAll(SessionWith(new Entry("r", dll)));

            Assert.Equal(new[] { "r/one", "r/two" }, seen);
        }

        [Fact]
        public void NothingIsPublishedWhenLoadThrows()
        {
            string dll = BuildAddon("bad", Registers("B", TwoFoods + @" throw new System.InvalidOperationException(""boom"");"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("bad", dll))));

            Assert.False(info.Loaded);
            Assert.Empty(Content.All);
            Assert.Null(Content.Find("bad/one"));
        }

        [Fact]
        public void BadContentFailsTheAddonWithEveryProblem()
        {
            string dll = BuildAddon("bad", Registers("B", @"
        Content.Ingredient(""nothing"");
        Content.Recipe(""soup"").Part(""Rock"", ""melted"").Time(5);
        Content.Animation(""still"");"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("bad", dll))));

            Assert.False(info.Loaded);
            Assert.StartsWith("content: ", info.Error);
            Assert.Contains("bad/nothing: give it a Model or LooksLike", info.Error);
            Assert.Contains("bad/soup: uses bad/Rock, which this addon doesn't register as an ingredient", info.Error);
            Assert.Contains("bad/soup: uses the prep bad/melted, which no station of this addon gives", info.Error);
            Assert.Contains("bad/soup: the time must be 10 to 600 seconds", info.Error);
            Assert.Contains("bad/still: an animation needs keys", info.Error);
            Assert.Empty(Content.All);
        }

        [Fact]
        public void ARecipeMustUseIngredientsItsAddonRegisters()
        {
            string dll = BuildAddon("r", Registers("R", @"Content.Recipe(""taco"").Part(""salsa"").Part(""Meat"", ""fried"");"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("r", dll))));

            Assert.False(info.Loaded);
            Assert.Contains("r/taco: uses r/salsa, which this addon doesn't register as an ingredient", info.Error);
        }

        [Fact]
        public void MissingFilesAreProblems()
        {
            string dll = BuildAddon("files", Registers("F", @"Content.Ingredient(""lime"").Model(""models/lime.obj"", ""models/lime.png"").Icon(""icons/lime.png"");"));
            Directory.CreateDirectory(Path.Combine(AddonDir("files"), "models"));
            File.WriteAllText(Path.Combine(AddonDir("files"), "models", "lime.obj"), "v 0 0 0\n");

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("files", dll))));

            Assert.False(info.Loaded);
            Assert.Contains("files/lime: the icon icons/lime.png is not in the addon folder", info.Error);
            Assert.Contains("files/lime: the texture models/lime.png is not in the addon folder", info.Error);
            Assert.DoesNotContain("the model models/lime.obj", info.Error);
        }

        [Theory]
        [InlineData("", "a content id can't be empty")]
        [InlineData("Taco", "may only use a-z, 0-9")]
        [InlineData("a/b", "may only use a-z, 0-9")]
        [InlineData("taco shell", "may only use a-z, 0-9")]
        public void LocalIdsAreChecked(string id, string problem)
        {
            string dll = BuildAddon("ids", Registers("I", @"Content.Ingredient(""" + id + @""").LooksLike(""Tomato"");"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("ids", dll))));

            Assert.False(info.Loaded);
            Assert.Contains(problem, info.Error);
        }

        [Fact]
        public void AnIdCanOnlyBeRegisteredOnce()
        {
            string dll = BuildAddon("twice", Registers("T", @"Content.Ingredient(""one"").LooksLike(""Tomato""); Content.Station(""one"").Prep(""x"");"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("twice", dll))));

            Assert.False(info.Loaded);
            Assert.Contains("the content id twice/one is registered already", info.Error);
        }

        [Fact]
        public void RegisteringOutsideLoadThrows()
        {
            InvalidOperationException e = Assert.Throws<InvalidOperationException>(() => Content.Ingredient("late"));
            Assert.Equal("content can only be registered from an addon's Load", e.Message);
        }

        [Fact]
        public void PublishedContentCantChange()
        {
            string dll = BuildAddon("keep", Registers("K", @"Probe.Keep(Content.Ingredient(""one"").LooksLike(""Tomato""));"));
            LoadAll(SessionWith(new Entry("keep", dll)));

            IngredientBuilder b = (IngredientBuilder)Probe.Kept;

            Assert.Throws<InvalidOperationException>(() => b.Tint("#000000"));
        }

        [Fact]
        public void BuildersQualifyNamesThatArentBuiltIn()
        {
            string dll = BuildAddon("taco", Registers("T", @"
        Content.Ingredient(""tortilla"").LooksLike(""Dough"").Crate().Preps(""toasted"");
        Content.Station(""comal"").Prep(""toasted"", ""Toasted"").Accepts(""tortilla"", ""cheese"");
        Content.Recipe(""taco"").Name(""Taco"").Part(""tortilla"", ""toasted"").Part(""meat"", ""Fried"").Part(""Lettuce"", ""chopped"").Part(""cheese"", ""raw"").Score(40);"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("taco", dll))));

            Assert.True(info.Loaded, info.Error);
            RecipeSpec spec = (RecipeSpec)Content.Find("taco/taco").Definition;
            Assert.Equal("taco/taco", spec.Id);
            Assert.Equal("Taco", spec.Name);
            Assert.Equal(new[] { "taco/tortilla taco/toasted", "Meat fried", "Lettuce chopped", "Cheese raw" }, spec.Parts.Select(p => p.Ingredient + " " + p.PrepOrRaw));
            Assert.Equal(new[] { "taco/tortilla", "Cheese" }, ((StationDefinition)Content.Find("taco/comal").Definition).Accepts);
            Assert.Equal("taco/toasted", ((StationDefinition)Content.Find("taco/comal").Definition).Prep);
        }

        [Fact]
        public void MovementKindsFollowHowTheyAreUsed()
        {
            string dll = BuildAddon("move", Registers("M", @"
        Content.Movement(""ice"").Surface(""#a8d8ff"").Grip(0.2f);
        Content.Movement(""sauce"").Pickup(4f).Speed(1.6f).Glow(""#ff4020"");
        Content.Movement(""moon"").Speed(0.8f).DashPower(2f);"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("move", dll))));

            Assert.True(info.Loaded, info.Error);
            Assert.Equal(new[] { "Surface True", "Pickup True", "Movement False" }, Content.All.Select(i => i.Kind + " " + i.Placeable));
            MovementDefinition sauce = (MovementDefinition)Content.Find("move/sauce").Definition;
            Assert.Equal(4f, sauce.Duration);
            Assert.Equal(1.6f, sauce.Speed);
            Assert.Equal(1f, sauce.Grip);
        }

        [Fact]
        public void MovementMultipliersHaveLimits()
        {
            string dll = BuildAddon("fast", Registers("F", @"Content.Movement(""warp"").Speed(50f).Pickup(0f);"));

            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("fast", dll))));

            Assert.False(info.Loaded);
            Assert.Contains("fast/warp: Speed must be 0.05 to 10", info.Error);
            Assert.Contains("fast/warp: a pickup lasts 0.5 to 120 seconds", info.Error);
        }

        [Fact]
        public void AnimationsEaseBetweenKeys()
        {
            string dll = BuildAddon("anim", Registers("A", @"Content.Animation(""hop"").Key(0f, AnimationChannel.OffsetY, 0f).Key(1f, AnimationChannel.OffsetY, 2f).OnServe(""taco"").Emote(2);"));
            AddonInfo info = Assert.Single(LoadAll(SessionWith(new Entry("anim", dll))));
            Assert.True(info.Loaded, info.Error);

            AnimationDefinition hop = (AnimationDefinition)Content.Find("anim/hop").Definition;

            Assert.Equal(1f, hop.Duration);
            Assert.Equal(0f, hop.Sample(AnimationChannel.OffsetY, 0f));
            Assert.Equal(1f, hop.Sample(AnimationChannel.OffsetY, 0.5f), 4);
            Assert.True(hop.Sample(AnimationChannel.OffsetY, 0.25f) < 0.5f);
            Assert.Equal(2f, hop.Sample(AnimationChannel.OffsetY, 3f));
            Assert.Equal(1f, hop.Sample(AnimationChannel.Scale, 0.5f));
            Assert.Equal(0f, hop.Sample(AnimationChannel.Yaw, 0.5f));
            Assert.Equal(AnimationTrigger.Serve | AnimationTrigger.Emote, hop.Triggers);
            Assert.Equal(new[] { "anim/taco" }, hop.Recipes);
        }

        private static RecipeSpec Taco()
        {
            RecipeSpec s = new RecipeSpec { Id = "taco", Name = "Taco", Score = 40 };
            s.Parts.Add(new RecipePart("Meat", "fried"));
            s.Parts.Add(new RecipePart("Lettuce", "chopped"));
            s.Parts.Add(new RecipePart("Cheese", null));
            return s;
        }

        [Fact]
        public void AWellFormedSpecHasNoProblems()
        {
            Assert.Empty(Taco().Problems());
            Assert.Equal("Taco: fried Meat + chopped Lettuce + Cheese on a plate", Taco().ToString());
        }

        [Fact]
        public void SpecProblemsNameEachPart()
        {
            RecipeSpec s = new RecipeSpec { Id = "", Name = " ", Container = "bucket", Score = -1, Time = 1000 };
            s.Parts.Add(new RecipePart("Rock", "fried"));
            s.Parts.Add(new RecipePart("Meat", "melted"));
            s.Parts.Add(new RecipePart(null, null));

            Assert.Equal(new[]
            {
                "the recipe has no id",
                "the recipe has no name",
                "unknown container \"bucket\"; use one of plate, glass, mug",
                "part 1: unknown ingredient \"Rock\"",
                "part 2: unknown prep \"melted\"",
                "part 3 has no ingredient",
                "the score must be 0 to 1000",
                "the time must be 10 to 600 seconds",
            }, s.Problems());
        }

        [Fact]
        public void ASpecHasAtMostSixParts()
        {
            RecipeSpec s = Taco();
            for (int i = 0; i < 4; i++)
            {
                s.Parts.Add(new RecipePart("Rice", null));
            }

            Assert.Equal(new[] { "a recipe has at most 6 parts" }, s.Problems());
        }

        [Fact]
        public void CloneCopiesTheParts()
        {
            RecipeSpec a = Taco();
            RecipeSpec b = a.Clone();
            b.Parts[0].Prep = "boiled";
            b.Parts.Add(new RecipePart("Rice", null));

            Assert.Equal("fried", a.Parts[0].Prep);
            Assert.Equal(3, a.Parts.Count);
        }

        [Fact]
        public void TheKitchenCheckFindsMissingCratesAndStations()
        {
            KitchenStock stock = new KitchenStock();
            stock.Ingredients.Add("Meat");
            stock.Ingredients.Add("Cheese");
            stock.Preps.Add("chopped");

            Assert.Equal(new[] { "no station in the kitchen makes Meat fried", "no crate gives Lettuce" }, RecipeCheck.Problems(Taco(), stock));
        }

        [Fact]
        public void TheKitchenCheckKnowsAddonContent()
        {
            string dll = BuildAddon("taco", Registers("T", @"
        Content.Ingredient(""tortilla"").Name(""Tortilla"").LooksLike(""Dough"").Crate().Preps(""toasted"");
        Content.Station(""comal"").Prep(""toasted"", ""Toasted"").Accepts(""tortilla"");"));
            LoadAll(SessionWith(new Entry("taco", dll)));
            KitchenStock stock = new KitchenStock();
            stock.Ingredients.Add("taco/tortilla");
            stock.Ingredients.Add("Meat");
            stock.Preps.Add("taco/toasted");

            RecipeSpec ok = new RecipeSpec { Id = "t", Name = "T" };
            ok.Parts.Add(new RecipePart("taco/tortilla", "taco/toasted"));
            RecipeSpec bad = new RecipeSpec { Id = "b", Name = "B" };
            bad.Parts.Add(new RecipePart("Meat", "taco/toasted"));
            bad.Parts.Add(new RecipePart("taco/tortilla", "chopped"));
            bad.Parts.Add(new RecipePart("space/moon-cheese", null));

            Assert.Empty(RecipeCheck.Problems(ok, stock));
            Assert.Equal(new[]
            {
                "Meat doesn't go on the toasted station",
                "Tortilla can't be chopped",
                "no station in the kitchen makes Tortilla chopped",
                "space/moon-cheese isn't loaded; it needs the addon space",
            }, RecipeCheck.Problems(bad, stock));
        }

        [Fact]
        public void ReadsAManifestWithLevelContent()
        {
            SessionAddon a = new SessionAddon();
            AddonManifest.Parse("{\"id\": \"swofty.taco-stand\", \"name\": \"Taco Stand\", \"version\": \"1.0.0\", \"level_content\": true, \"compat\": {\"game\": \"overcooked_2\", \"std\": \">=0.3.0\"}, \"assemblies\": [\"TacoStand.dll\"]}", a);

            Assert.Equal("swofty.taco-stand", a.Id);
            Assert.Equal("Taco Stand", a.Name);
            Assert.Equal("1.0.0", a.Version);
            Assert.True(a.LevelContent);
            Assert.Equal(new[] { "TacoStand.dll" }, a.Assemblies);
        }

        [Theory]
        [InlineData("{\"name\": \"x\"}", "no \"id\"")]
        [InlineData("{\"id\": \"x\", \"compat\": {\"game\": \"f1_25\"}}", "the addon is for f1_25, not overcooked_2")]
        [InlineData("{\"id\": \"x\", \"assemblies\": \"a.dll\"}", "\"assemblies\" is not an array")]
        [InlineData("[]", "not a JSON object")]
        public void RefusesABadManifest(string json, string error)
        {
            FormatException e = Assert.Throws<FormatException>(() => AddonManifest.Parse(json, new SessionAddon()));
            Assert.Equal(error, e.Message);
        }

        [Fact]
        public void HotLoadLoadsANewAddonAndSkipsOnesItHas()
        {
            string a = BuildAddon("a.addon", Registers("A", TwoFoods));
            Manifest("a.addon", "1.0.0", a);
            AddonLoader loader = new AddonLoader(Log);

            HotLoadResult first = loader.LoadMore(new[] { AddonDir("a.addon") }, SessionWith(), new List<AddonInfo>());
            HotLoadResult again = loader.LoadMore(new[] { AddonDir("a.addon") }, SessionWith(), first.Loaded);

            Assert.Equal("a.addon 1.0.0 True", string.Join(",", first.Loaded.Select(i => i.Id + " " + i.Version + " " + i.Loaded)));
            Assert.Empty(first.Failed);
            Assert.Single(again.Loaded);
            Assert.Empty(again.Failed);
            Assert.Equal(2, Content.All.Count);
            Assert.Contains("01:02:03 [core] hot load: a.addon 1.0.0 is loaded already", LogLines);
        }

        [Fact]
        public void HotLoadRefusesAnotherVersionOfALoadedAddon()
        {
            string a = BuildAddon("a.addon", Registers("A", TwoFoods));
            Manifest("a.addon", "1.1.0", a);

            HotLoadResult r = new AddonLoader(Log).LoadMore(new[] { AddonDir("a.addon") }, SessionWith(), new List<AddonInfo> { new AddonInfo("a.addon", "A", "1.0.0", true, null) });

            AddonInfo failed = Assert.Single(r.Failed);
            Assert.Equal("version 1.0.0 is loaded; restart the game to switch to 1.1.0", failed.Error);
            Assert.Empty(Content.All);
        }

        [Fact]
        public void HotLoadReportsFoldersItCantRead()
        {
            string missing = Path.Combine(Root, "nowhere");
            Directory.CreateDirectory(AddonDir("empty"));

            HotLoadResult r = new AddonLoader(Log).LoadMore(new[] { missing, AddonDir("empty"), "relative/dir" }, SessionWith(), new List<AddonInfo>());

            Assert.Empty(r.Loaded);
            Assert.Equal(new[]
            {
                "the addon folder " + missing + " does not exist",
                "the addon folder " + AddonDir("empty") + " has no swofty.json",
                "the addon folder must be an absolute path",
            }, r.Failed.Select(f => f.Error));
            Assert.Equal("nowhere: the addon folder " + missing + " does not exist; empty: the addon folder " + AddonDir("empty") + " has no swofty.json; dir: the addon folder must be an absolute path", r.Reason);
        }

        [Fact]
        public void HotLoadAnswersInTheOutboxShape()
        {
            HotLoadResult r = new HotLoadResult();
            r.Loaded.Add(new AddonInfo("swofty.taco-stand", "Taco Stand", "1.0.0", true, null));
            r.Failed.Add(new AddonInfo("x", "X", "0.1.0", false, "missing assembly X.dll"));

            List<string> events = AddonHotLoad.Answer(r);

            Assert.Equal(2, events.Count);
            Dictionary<string, object> loaded = (Dictionary<string, object>)Json.Parse(events[0]);
            Assert.Equal("addons_loaded", loaded["event"]);
            Dictionary<string, object> one = (Dictionary<string, object>)((List<object>)loaded["addons"])[0];
            Assert.Equal("swofty.taco-stand", one["id"]);
            Assert.Equal("1.0.0", one["version"]);
            Dictionary<string, object> failed = (Dictionary<string, object>)Json.Parse(events[1]);
            Assert.Equal("addons_failed", failed["event"]);
            Assert.Equal("x: missing assembly X.dll", failed["reason"]);
        }

        [Fact]
        public void TheInboxReadsLoadAddonsDirs()
        {
            string inbox = Path.Combine(Root, "inbox");
            Directory.CreateDirectory(inbox);
            File.WriteAllText(Path.Combine(inbox, "1-1.json"), "{\"cmd\": \"load_addons\", \"dirs\": [\"/a/one\", \"/a/two\"]}");

            List<string> errors = new List<string>();
            LevelCommand c = Assert.Single(new LevelInbox(inbox, Path.Combine(Root, "outbox")).Take(errors));

            Assert.Empty(errors);
            Assert.Equal("load_addons", c.Cmd);
            Assert.Equal(new[] { "/a/one", "/a/two" }, c.Dirs);
        }

        [Fact]
        public void HotLoadedAddonsRaiseAddonsLoaded()
        {
            List<string> seen = new List<string>();
            Runtime.AddonsLoaded += list => seen.AddRange(list.Select(a => a.Id));

            Runtime.RaiseAddonsLoaded(new[] { new AddonInfo("a", "A", "1.0.0", true, null) });

            Assert.Equal(new[] { "a" }, seen);
        }
    
        [Fact]
        public void AssetPathsMustBeAbsolute()
        {
            ArgumentException e = Assert.Throws<ArgumentException>(() => Assets.Mesh("models/bell.obj"));

            Assert.Equal("asset paths are absolute: use Path.Combine(ctx.Directory, \"models/bell.obj\")", e.Message);
            Assert.Throws<ArgumentException>(() => Assets.Material(null, "red"));
        }

        [Fact]
        public void AClearMaterialChecksItsTintAndAlpha()
        {
            Assert.Equal("the tint must be a #rrggbb colour, not red", Assert.Throws<ArgumentException>(() => Assets.Clear(null, "red")).Message);
            Assert.Equal("the alpha must be from 0 to 1, not 1.5", Assert.Throws<ArgumentException>(() => Assets.Clear(null, "#ffcc66", 1.5f)).Message);
            Assert.Throws<ArgumentException>(() => Assets.Clear(null, null, -0.1f));
            Assert.Throws<ArgumentException>(() => Assets.Clear(null, null, float.NaN));
            Assert.Equal("assets load only inside the game", Assert.Throws<InvalidOperationException>(() => Assets.Clear(null, "#FFCC66", 0f)).Message);
        }

        [Fact]
        public void APropIsAPlaceableModelOrMarker()
        {
            string dll = BuildAddon("fair", Registers("F", @"
        Content.Prop(""hub"").Name(""Carousel Hub"").Blocks(false).OnPlaced((go, cell) => { });
        Content.Prop(""horse"").Name(""Horse"").Model(""models/horse.obj"");"));

            IList<AddonInfo> addons = LoadAll(SessionWith(new Entry("fair", dll)));

            Assert.Equal("fair/horse: the model models/horse.obj is not in the addon folder", addons[0].Error.Substring(addons[0].Error.IndexOf("fair/horse", StringComparison.Ordinal)));
            Assert.Empty(Content.All);
        }

        [Fact]
        public void OutsideAKitchenThereIsNoGrid()
        {
            Assert.False(Kitchen.Active);
            Assert.Empty(Kitchen.Stations);
            Assert.Equal(0f, Kitchen.RoundTime);
            InvalidOperationException e = Assert.Throws<InvalidOperationException>(() => Kitchen.CellOf(default(UnityEngine.Vector3)));
            Assert.Equal("no kitchen is loaded", e.Message);
            Assert.Equal(new Cell(2, -1), new Cell(2, -1));
            Assert.NotEqual(new Cell(2, -1), new Cell(-1, 2));
            Assert.Equal("2,-1", new Cell(2, -1).ToString());
        }

        [Fact]
        public void OutsideTheGameThereAreNoChefs()
        {
            Assert.Empty(Content.Chefs);
            Assert.Throws<InvalidOperationException>(() => Assets.Texture(typeof(ContentTests).Assembly.Location));
        }

        private sealed class PlateEntry
        {
            internal string Name;
        }

        [Fact]
        public void ReloadingALevelReplacesItsPlateLooksInsteadOfStackingThem()
        {
            PlateEntry tomato = new PlateEntry { Name = "tomato" };
            PlateEntry onion = new PlateEntry { Name = "onion" };
            Array lookup = new PlateEntry[] { tomato, null, onion };
            HashSet<object> ours = new HashSet<object>();

            for (int load = 1; load <= 3; load++)
            {
                List<object> mine = new List<object> { new PlateEntry { Name = "trout " + load }, new PlateEntry { Name = "berries " + load } };
                List<object> previous = new List<object>(ours);
                ours.UnionWith(mine);
                lookup = ContentPlates.Replace(lookup, typeof(PlateEntry), ours, mine);
                ours.ExceptWith(previous);

                Assert.IsType<PlateEntry[]>(lookup);
                Assert.Equal(new[] { "tomato", "onion", "trout " + load, "berries " + load }, lookup.Cast<PlateEntry>().Select(e => e.Name));
            }

            Assert.Equal(new[] { "tomato" }, ContentPlates.Replace(new PlateEntry[] { tomato }, typeof(PlateEntry), ours, new List<object>()).Cast<PlateEntry>().Select(e => e.Name));
            Assert.Empty(ContentPlates.Replace(null, typeof(PlateEntry), ours, new List<object>()));
        }
}
}

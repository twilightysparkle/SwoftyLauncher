using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using Swofty.Overcooked2.Core;
using Xunit;
using Swofty.Overcooked2.Content;

namespace Swofty.Overcooked2.Tests
{
    public class EditorModelTests : HostTest
    {
        private static LevelEditModel Kitchen()
        {
            LevelFile level = new LevelFile();
            level.Id = "5ca1ab1e0c02";
            level.Name = "Test Kitchen";
            level.Base.Scene = "s_sushi_1_1";
            level.Base.Title = "Sushi 1-1";
            List<BaseThing> things = new List<BaseThing>
            {
                new BaseThing("counter", null, 0, 0, 0),
                new BaseThing("plate", null, 0, 0, 0),
                new BaseThing("counter", null, 1, 0, 0),
                new BaseThing("crate", "Fish", 2, 0, 180),
                new BaseThing("serving", null, 3, 0, 0),
                new BaseThing("hob", null, 4, 0, 0),
                new BaseThing("pot", null, 4, 0, 0),
                new BaseThing("bin", null, 5, 0, 0),
            };
            KitchenFacts facts = new KitchenFacts();
            foreach (string k in new[] { "counter", "crate", "serving", "hob", "bin", "plate", "pot", "chopping_board" })
            {
                facts.Kinds.Add(k);
            }
            facts.ItemIngredient["Fish"] = "Ingredient_Fish";
            facts.ItemIngredient["Rice"] = "Ingredient_Rice";
            facts.Titles["Ingredient_Rice"] = "Rice";
            facts.Titles["Sushi_Fish"] = "Fish Sushi";
            facts.RecipeNeeds["Sushi_Fish"] = new List<string> { "Ingredient_Fish", "Ingredient_Rice" };
            facts.BaseRecipes.Add("Sushi_Fish");
            return new LevelEditModel(level, things, facts);
        }

        private static LevelPlacement P(string kind, int x, int z, int rot = 0, string item = null)
        {
            LevelPlacement p = new LevelPlacement();
            p.Kind = kind;
            p.X = x;
            p.Z = z;
            p.Rot = rot;
            p.Item = item;
            return p;
        }

        [Fact]
        public void TheGhostSaysWhetherAnObjectFits()
        {
            LevelEditModel m = Kitchen();

            Assert.Equal(FitKind.Free, m.CanPlace(P("counter", 0, 3)).Kind);
            Assert.Equal(FitKind.Replaces, m.CanPlace(P("hob", 1, 0)).Kind);
            Assert.Equal("replaces the counter and the plate", m.CanPlace(P("crate", 0, 0, 0, "Fish")).Reason);
            Assert.Equal("already here", m.CanPlace(P("counter", 1, 0)).Reason);
            Assert.Equal("plate needs a counter or station under it", m.CanPlace(P("plate", 0, 5)).Reason);
            Assert.Equal("a bin can't hold a plate", m.CanPlace(P("plate", 5, 0)).Reason);
            Assert.Equal("a hob can't hold a plate", m.CanPlace(P("plate", 4, 0)).Reason);
            Assert.Equal("this kitchen has no oven to copy", m.CanPlace(P("oven", 0, 3)).Reason);
            Assert.Equal("pick an ingredient for the crate", m.CanPlace(P("crate", 0, 3)).Reason);
            Assert.Equal("outside the kitchen grid", m.CanPlace(P("counter", 41, 0)).Reason);
        }

        [Fact]
        public void PlacingOnTheBaseKitchenRemovesWhatWasThere()
        {
            LevelEditModel m = Kitchen();

            Assert.True(m.Place(P("crate", 1, 0, 90, "Rice")));
            Assert.True(m.Place(P("chopping_board", 0, 0)));

            Assert.Equal("crate", m.At(1, 0, KindLayer.Station).Kind.Name);
            Assert.True(m.At(1, 0, KindLayer.Station).Placed);
            Assert.Null(m.At(0, 0, KindLayer.Item));
            Assert.Equal(new[] { "all 1,0", "all 0,0" }, m.Level.Layout.Remove.Select(r => r.Layer + " " + r.X + "," + r.Z));
            LevelPlan.Validate(m.Level);
            Assert.True(m.Dirty);
        }

        [Fact]
        public void TurningABaseStationKeepsWhatIsOnIt()
        {
            LevelEditModel m = Kitchen();

            Assert.True(m.Rotate(0, 0, KindLayer.Station, 90));

            Assert.Equal(90, m.At(0, 0, KindLayer.Station).Rot);
            Assert.Equal("plate", m.At(0, 0, KindLayer.Item).Kind.Name);
            Assert.True(m.At(0, 0, KindLayer.Item).Placed);
            LevelPlan.Validate(m.Level);
        }

        [Fact]
        public void MovingAStationTakesItsItemAlong()
        {
            LevelEditModel m = Kitchen();

            Assert.True(m.Move(4, 0, KindLayer.Station, 4, 2));

            Assert.Null(m.At(4, 0, KindLayer.Station));
            Assert.Equal("hob", m.At(4, 2, KindLayer.Station).Kind.Name);
            Assert.Equal("pot", m.At(4, 2, KindLayer.Item).Kind.Name);
            Assert.False(m.Move(4, 2, KindLayer.Item, 9, 9));
        }

        [Fact]
        public void RemovingTakesTheTopObjectFirst()
        {
            LevelEditModel m = Kitchen();

            Assert.Equal("plate", m.Remove(0, 0).Kind.Name);
            Assert.Equal("counter", m.Remove(0, 0).Kind.Name);
            Assert.Null(m.Remove(0, 0));
            Assert.Null(m.Top(0, 0));
        }

        [Fact]
        public void UndoAndRedoWalkEveryChange()
        {
            LevelEditModel m = Kitchen();
            m.Place(P("counter", 0, 3));
            m.Remove(1, 0);
            m.Rotate(2, 0, KindLayer.Station, 90);

            Assert.True(m.Undo());
            Assert.Equal(180, m.At(2, 0, KindLayer.Station).Rot);
            Assert.True(m.Undo());
            Assert.NotNull(m.At(1, 0, KindLayer.Station));
            Assert.True(m.Redo());
            Assert.Null(m.At(1, 0, KindLayer.Station));
            Assert.True(m.Undo());
            Assert.True(m.Undo());
            Assert.Null(m.At(0, 3, KindLayer.Station));
            Assert.False(m.Undo());
            Assert.False(m.Dirty);
            Assert.True(m.Redo());
            Assert.True(m.Dirty);
        }

        [Fact]
        public void AStrokeIsOneUndoStep()
        {
            LevelEditModel m = Kitchen();
            m.BeginStroke();
            for (int x = 0; x < 5; x++)
            {
                m.Place(P("counter", x, 4));
            }
            m.EndStroke();

            Assert.Equal(5, m.Level.Layout.Place.Count);
            Assert.Equal(1, m.UndoCount);
            m.Undo();
            Assert.Empty(m.Level.Layout.Place);
        }

        [Fact]
        public void TypingANameIsOneUndoStep()
        {
            LevelEditModel m = Kitchen();
            foreach (string name in new[] { "P", "Pa", "Pas", "Pass" })
            {
                m.Change("name", () => { m.Level.Name = name; return true; });
            }

            Assert.Equal(1, m.UndoCount);
            m.Undo();
            Assert.Equal("Test Kitchen", m.Level.Name);
        }

        [Fact]
        public void PickingUpAndPuttingDownMovesAnObject()
        {
            LevelEditModel m = Kitchen();

            LevelPlacement carried = m.PickUp(2, 0);
            Assert.Equal("crate", carried.Kind);
            Assert.Equal("Fish", carried.Item);
            Assert.Null(m.At(2, 0, KindLayer.Station));
            carried.X = 2;
            carried.Z = 3;
            Assert.True(m.Place(carried));

            Assert.Equal(180, m.At(2, 3, KindLayer.Station).Rot);
            LevelPlan.Validate(m.Level);
        }

        [Fact]
        public void ChefsStartOnTheFloor()
        {
            LevelEditModel m = Kitchen();

            Assert.Equal(FitKind.Blocked, m.CanChef(0, 0).Kind);
            Assert.True(m.ToggleChef(0, 2));
            Assert.Equal(FitKind.Replaces, m.CanChef(0, 2).Kind);
            Assert.True(m.ToggleChef(0, 2));
            Assert.Empty(m.Level.Layout.Chefs);
        }

        [Fact]
        public void ChecksFindWhatTheLevelIsMissing()
        {
            LevelEditModel m = Kitchen();

            Assert.Equal(new[] { "! Fish Sushi needs Rice: no crate gives it." }, m.Check().Select(p => p.ToString()));

            m.Place(P("crate", 1, 0, 0, "Rice"));
            Assert.Empty(m.Check());

            m.Remove(3, 0);
            m.Remove(0, 0);
            m.Remove(5, 0);
            Assert.Equal(new[]
            {
                "! No serving hatch: orders can't be delivered.",
                "! No plates: there is nothing to serve on.",
                "- No bin: burnt food can't be thrown away.",
            }, m.Check().Select(p => p.ToString()));
        }

        [Fact]
        public void AServingHatchOffTheEditableGridStillServes()
        {
            LevelEditModel m = Kitchen();
            m.Facts.Elsewhere.Add("serving");
            m.Place(P("crate", 1, 0, 0, "Rice"));

            m.Remove(3, 0);
            m.Remove(0, 0);
            m.Remove(5, 0);
            Assert.Equal(new[]
            {
                "! No plates: there is nothing to serve on.",
                "- No bin: burnt food can't be thrown away.",
            }, m.Check().Select(p => p.ToString()));
        }

        [Fact]
        public void ACrateCountsForWhatItsIngredientBecomes()
        {
            LevelEditModel m = Kitchen();
            m.Facts.RecipeNeeds["Sashimi"] = new List<string> { "Fish_Chopped" };

            Assert.Equal(new[] { "Fish_Chopped" }, m.Missing("Sashimi"));
            m.Facts.ItemMakes["Fish"] = new List<string> { "Fish_Chopped" };
            Assert.Empty(m.Missing("Sashimi"));
        }

        [Fact]
        public void ACustomRecipeNeedsItsCratesAndStations()
        {
            LevelEditModel m = Kitchen();
            m.Place(P("crate", 1, 2, 0, "Rice"));
            RecipeSpec spec = new RecipeSpec();
            spec.Id = "fish-soup";
            spec.Name = "Fish Soup";
            spec.Parts.Add(new RecipePart("Rice", "chopped"));
            spec.Parts.Add(new RecipePart("Rice", "boiled"));
            m.Change(() =>
            {
                m.Level.Layout.CustomRecipes.Add(spec);
                LevelRecipe r = new LevelRecipe();
                r.Recipe = "fish-soup";
                m.Level.Layout.Recipes.Add(r);
                return true;
            });

            Assert.Equal(new[] { "no station in the kitchen makes Rice chopped (place a chopping board)" }, m.Missing("fish-soup"));
            Assert.Contains(m.Check(), p => p.Serious && p.Text.StartsWith("Fish Soup: no station in the kitchen makes Rice chopped"));
            m.Place(P("chopping_board", 1, 1));
            Assert.Empty(m.Missing("fish-soup"));
            Assert.True(m.Undo());
            Assert.True(m.Undo());
            Assert.Empty(m.Level.Layout.CustomRecipes);
        }

        [Fact]
        public void PlacingAddonContentListsTheAddonOnce()
        {
            LevelEditModel m = Kitchen();
            m.AddonFor = id => new LevelAddon { Id = id, Version = "1.0.0", Name = "Taco Stand" };

            m.Place(P("swofty.taco-stand/comal", 1, 2));
            m.Place(P("swofty.taco-stand/comal", 2, 2));

            Assert.Single(m.Level.Addons);
            Assert.Equal("swofty.taco-stand", m.Level.Addons[0].Id);
            Assert.Equal(2, m.AddonUses("swofty.taco-stand"));
            Assert.True(m.Undo());
            Assert.True(m.Undo());
            Assert.Empty(m.Level.Addons);
        }

        [Fact]
        public void InstructionsSurviveUndoAndCountAsAnAddonUse()
        {
            LevelEditModel m = Kitchen();
            m.AddonFor = id => new LevelAddon { Id = id, Version = "1.0.0", Name = "Dungeon" };

            m.Change(() => { m.Level.Instructions = LevelInstructions.OfSet("swofty.dungeon/how-to-cook"); m.NeedAddon("swofty.dungeon/how-to-cook"); return true; });
            m.Change("name", () => { m.Level.Name = "Dungeon"; return true; });

            Assert.Equal(1, m.AddonUses("swofty.dungeon"));
            Assert.True(m.Undo());
            Assert.Equal("swofty.dungeon/how-to-cook", m.Level.Instructions.Set);
            Assert.True(m.Undo());
            Assert.Null(m.Level.Instructions);
            Assert.Empty(m.Level.Addons);
            Assert.True(m.Redo());
            Assert.Equal("swofty.dungeon/how-to-cook", m.Level.Instructions.Set);
        }

        [Fact]
        public void TypingAnInstructionsPageIsOneUndoStepAndAnEmptyPageIsAProblem()
        {
            LevelEditModel m = Kitchen();
            m.Change(() =>
            {
                m.Level.Instructions = new LevelInstructions();
                m.Level.Instructions.Pages.Add(new InstructionsPage(string.Empty, null, null));
                return true;
            });

            Assert.Contains("! Instructions page 1 has no text: write some or take the page out.", m.Check().Select(p => p.ToString()));
            foreach (string text in new[] { "W", "Wa", "Wash" })
            {
                m.Change("instr-page-0", () => { m.Level.Instructions.Pages[0] = new InstructionsPage(text, null, null); return true; });
            }

            Assert.Equal(2, m.UndoCount);
            Assert.DoesNotContain(m.Check(), p => p.Text.StartsWith("Instructions"));
            m.Undo();
            Assert.Equal(string.Empty, m.Level.Instructions.Pages[0].Text);
        }

        [Fact]
        public void TheKeybindTableIsTheDocsTable()
        {
            string dir = AppContext.BaseDirectory;
            while (dir != null && !Directory.Exists(Path.Combine(dir, "docs", "overcooked-2")))
            {
                dir = Path.GetDirectoryName(dir);
            }
            Assert.NotNull(dir);
            string docs = File.ReadAllText(Path.Combine(dir, "docs", "overcooked-2", "levels", "editor.md")).Replace("\r\n", "\n");
            int start = docs.IndexOf(EditorKeymap.DocsStart, StringComparison.Ordinal);
            int end = docs.IndexOf(EditorKeymap.DocsEnd, StringComparison.Ordinal);
            Assert.True(start >= 0 && end > start, "editor.md has no generated keys table");
            string table = docs.Substring(start, end + EditorKeymap.DocsEnd.Length - start);

            Assert.True(table == EditorKeymap.Markdown(), "editor.md's keys table is out of date. Replace it with:\n" + EditorKeymap.Markdown());
        }

        [Fact]
        public void EveryKeyIsBoundOnce()
        {
            List<string> keys = EditorKeymap.All.SelectMany(k => k.Keys).Where(EditorKeymap.IsKeyboard).ToList();

            Assert.Equal(keys.Count, keys.Distinct().Count());
            Assert.Equal(EditorKeymap.All.Length, EditorKeymap.All.Select(k => k.Action).Distinct().Count());
        }
    }
}

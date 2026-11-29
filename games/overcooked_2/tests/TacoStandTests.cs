using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.CompilerServices;
using Swofty.Overcooked2.Content;
using Swofty.Overcooked2.Core;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    using Content = Swofty.Overcooked2.Content.Content;

    public class TacoStandTests : HostTest
    {
        private static string Sample([CallerFilePath] string here = "")
        {
            return Path.GetFullPath(Path.Combine(Path.GetDirectoryName(here), "..", "examples", "taco-stand"));
        }

        private static string ContentTemplate([CallerFilePath] string here = "")
        {
            return Path.GetFullPath(Path.Combine(Path.GetDirectoryName(here), "..", "..", "..", "templates", "overcooked-2-content-addon"));
        }

        private string Install()
        {
            return Install(Sample(), "swofty.taco-stand", Path.Combine("src", "TacoStand.cs"), "TacoStand.dll");
        }

        private string Install(string from, string id, string source, string assembly)
        {
            string to = AddonDir(id);
            foreach (string dir in new[] { "models", "textures", "icons" })
            {
                Directory.CreateDirectory(Path.Combine(to, dir));
                if (!Directory.Exists(Path.Combine(from, dir)))
                {
                    continue;
                }
                foreach (string f in Directory.GetFiles(Path.Combine(from, dir)))
                {
                    File.Copy(f, Path.Combine(to, dir, Path.GetFileName(f)));
                }
            }
            string dll = BuildAddon(id, File.ReadAllText(Path.Combine(from, source)));
            string manifest = File.ReadAllText(Path.Combine(from, "swofty.json")).Replace(assembly, dll);
            File.WriteAllText(Path.Combine(to, "swofty.json"), manifest);
            return to;
        }

        [Fact]
        public void TheSampleRegistersEveryContentKind()
        {
            string dir = Install();

            HotLoadResult r = new AddonLoader(Log).LoadMore(new[] { dir }, SessionWith(), new List<AddonInfo>());

            Assert.Empty(r.Failed.Select(f => f.Error));
            Assert.Equal(new[]
            {
                "Ingredient swofty.taco-stand/tortilla", "Ingredient swofty.taco-stand/avocado", "Station swofty.taco-stand/comal",
                "Recipe swofty.taco-stand/taco", "Recipe swofty.taco-stand/veggie-taco", "Recipe swofty.taco-stand/fish-taco",
                "Pickup swofty.taco-stand/hot-sauce",
                "Surface swofty.taco-stand/salsa-spill", "Animation swofty.taco-stand/taco-cheer", "Animation swofty.taco-stand/salsa-dance",
            }, Content.All.Select(i => i.ToString()));
            RecipeSpec taco = (RecipeSpec)Content.Find("swofty.taco-stand/taco").Definition;
            Assert.Equal("Taco: swofty.taco-stand/toasted swofty.taco-stand/tortilla + fried Meat + chopped Lettuce on a plate", taco.ToString());
            IngredientDefinition tortilla = (IngredientDefinition)Content.Find("swofty.taco-stand/tortilla").Definition;
            Assert.NotNull(tortilla.PreparedModel("swofty.taco-stand/toasted"));
            Assert.Equal(new[] { "swofty.taco-stand/taco", "swofty.taco-stand/veggie-taco", "swofty.taco-stand/fish-taco" }, ((AnimationDefinition)Content.Find("swofty.taco-stand/taco-cheer").Definition).Recipes);
        }

        [Fact]
        public void ABurgerKitchenWithTheSampleCanMakeBothTacos()
        {
            new AddonLoader(Log).LoadMore(new[] { Install() }, SessionWith(), new List<AddonInfo>());
            KitchenStock stock = new KitchenStock();
            foreach (string i in new[] { "swofty.taco-stand/tortilla", "swofty.taco-stand/avocado", "Meat", "Lettuce", "Tomato" })
            {
                stock.Ingredients.Add(i);
            }
            foreach (string p in new[] { "chopped", "fried", "swofty.taco-stand/toasted" })
            {
                stock.Preps.Add(p);
            }

            Assert.Empty(RecipeCheck.Problems((RecipeSpec)Content.Find("swofty.taco-stand/taco").Definition, stock));
            Assert.Empty(RecipeCheck.Problems((RecipeSpec)Content.Find("swofty.taco-stand/veggie-taco").Definition, stock));
            stock.Preps.Remove("swofty.taco-stand/toasted");
            Assert.Contains("no station in the kitchen makes Tortilla toasted", RecipeCheck.Problems((RecipeSpec)Content.Find("swofty.taco-stand/taco").Definition, stock));
        }

        [Fact]
        public void TheContentTemplateLoads()
        {
            string dir = Install(ContentTemplate(), "example.my-food", Path.Combine("src", "MyFoodAddon.cs"), "MyFood.dll");

            HotLoadResult r = new AddonLoader(Log).LoadMore(new[] { dir }, SessionWith(), new List<AddonInfo>());

            Assert.Empty(r.Failed.Select(f => f.Error));
            Assert.Equal(6, Content.All.Count);
            Assert.Equal("Dumpling Plate: example.my-food/steamed example.my-food/dumpling + chopped Lettuce on a plate",
                Content.Find("example.my-food/dumpling-plate").Definition.ToString());
        }

        [Fact]
        public void EveryModelParses()
        {
            foreach (string obj in Directory.GetFiles(Path.Combine(Sample(), "models"), "*.obj"))
            {
                ObjMesh m = ObjMesh.Parse(File.ReadAllText(obj));
                Assert.True(m.HasNormals, obj);
                Assert.True(m.VertexCount > 8, obj);
            }
        }
    }
}

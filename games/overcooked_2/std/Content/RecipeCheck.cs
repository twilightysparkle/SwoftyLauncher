using System;
using System.Collections.Generic;

namespace Swofty.Overcooked2.Content
{
    /// <summary>What a kitchen has: the ingredients its crates and dispensers give and the preps its stations do.</summary>
    public sealed class KitchenStock
    {
        public KitchenStock()
        {
            Ingredients = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            Preps = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            Containers = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        }

        /// <summary>Built-in names and content ids.</summary>
        public HashSet<string> Ingredients { get; private set; }

        /// <summary>Built-in preps and station prep ids. "raw" is always there.</summary>
        public HashSet<string> Preps { get; private set; }

        /// <summary>Dishes the kitchen has. Not checked: a recipe whose dish the kitchen lacks is served on a plate.</summary>
        public HashSet<string> Containers { get; private set; }
    }

    /// <summary>Whether a kitchen can make a recipe. The editor shows these as problems; the core leaves such a recipe out at level load.</summary>
    public static class RecipeCheck
    {
        public static IList<string> Problems(RecipeSpec spec, KitchenStock stock)
        {
            List<string> p = new List<string>(spec.Problems());
            foreach (RecipePart part in spec.Parts)
            {
                if (part == null || string.IsNullOrEmpty(part.Ingredient))
                {
                    continue;
                }
                string prep = part.PrepOrRaw;
                IngredientDefinition own = null;
                if (part.Ingredient.IndexOf('/') >= 0)
                {
                    ContentItem item = Content.Find(part.Ingredient);
                    if (item == null || item.Kind != ContentKind.Ingredient)
                    {
                        p.Add(part.Ingredient + " isn't loaded; it needs the addon " + AddonOf(part.Ingredient));
                        continue;
                    }
                    own = (IngredientDefinition)item.Definition;
                }
                if (stock != null && !stock.Ingredients.Contains(part.Ingredient))
                {
                    p.Add("no crate gives " + NameOf(part.Ingredient));
                }
                if (prep == "raw")
                {
                    continue;
                }
                if (prep.IndexOf('/') >= 0)
                {
                    StationDefinition station = StationFor(prep);
                    if (station == null)
                    {
                        p.Add("the prep " + prep + " isn't loaded; it needs the addon " + AddonOf(prep));
                        continue;
                    }
                    if (station.AcceptList.Count > 0 && !station.AcceptList.Contains(part.Ingredient))
                    {
                        p.Add(NameOf(part.Ingredient) + " doesn't go on the " + station.PrepName.ToLowerInvariant() + " station");
                    }
                }
                if (own != null && !own.PrepList.Contains(prep))
                {
                    p.Add(NameOf(part.Ingredient) + " can't be " + PrepName(prep));
                }
                if (stock != null && !stock.Preps.Contains(prep))
                {
                    p.Add("no station in the kitchen makes " + NameOf(part.Ingredient) + " " + PrepName(prep));
                }
            }
            return p;
        }

        /// <summary>The station that gives a prep id, or null.</summary>
        public static StationDefinition StationFor(string prep)
        {
            foreach (ContentItem item in ContentRegistry.Snapshot())
            {
                StationDefinition s = item.Definition as StationDefinition;
                if (s != null && s.Prep == prep)
                {
                    return s;
                }
            }
            return null;
        }

        /// <summary>The name players see for an ingredient or prep id.</summary>
        public static string NameOf(string id)
        {
            ContentItem item = Content.Find(id);
            return item != null ? item.Name : id;
        }

        private static string PrepName(string prep)
        {
            if (prep.IndexOf('/') < 0)
            {
                return prep;
            }
            StationDefinition s = StationFor(prep);
            return s == null ? prep : s.PrepName.ToLowerInvariant();
        }

        private static string AddonOf(string id)
        {
            int slash = id.IndexOf('/');
            return slash < 0 ? id : id.Substring(0, slash);
        }
    }
}

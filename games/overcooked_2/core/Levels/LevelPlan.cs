using System;
using System.Collections.Generic;
using Swofty.Overcooked2.Content;

namespace Swofty.Overcooked2.Core
{
    internal enum KindLayer
    {
        Station,
        Item,
    }

    internal sealed class LevelKind
    {
        public readonly string Name;
        public readonly KindLayer Layer;
        public readonly string Label;
        public readonly bool NeedsItem;

        public LevelKind(string name, KindLayer layer, string label, bool needsItem)
        {
            Name = name;
            Layer = layer;
            Label = label;
            NeedsItem = needsItem;
        }
    }

    internal static class LevelKinds
    {
        public static readonly LevelKind[] All =
        {
            new LevelKind("counter", KindLayer.Station, "Counter", false),
            new LevelKind("chopping_board", KindLayer.Station, "Chopping board", false),
            new LevelKind("crate", KindLayer.Station, "Crate", true),
            new LevelKind("hob", KindLayer.Station, "Hob", false),
            new LevelKind("oven", KindLayer.Station, "Oven", false),
            new LevelKind("fryer", KindLayer.Station, "Fryer", false),
            new LevelKind("grill", KindLayer.Station, "Grill", false),
            new LevelKind("mixer", KindLayer.Station, "Mixer", false),
            new LevelKind("sink", KindLayer.Station, "Sink", false),
            new LevelKind("plate_return", KindLayer.Station, "Plate return", false),
            new LevelKind("serving", KindLayer.Station, "Serving hatch", false),
            new LevelKind("bin", KindLayer.Station, "Bin", false),
            new LevelKind("pot", KindLayer.Item, "Pot", false),
            new LevelKind("pan", KindLayer.Item, "Frying pan", false),
            new LevelKind("basket", KindLayer.Item, "Fryer basket", false),
            new LevelKind("bowl", KindLayer.Item, "Mixing bowl", false),
            new LevelKind("plate", KindLayer.Item, "Plate", false),
            new LevelKind("extinguisher", KindLayer.Item, "Fire extinguisher", false),
        };

        private static readonly Dictionary<string, LevelKind> contentKinds = new Dictionary<string, LevelKind>();

        public static LevelKind Find(string name)
        {
            foreach (LevelKind k in All)
            {
                if (k.Name == name)
                {
                    return k;
                }
            }
            if (LevelFile.AddonOf(name) == null)
            {
                return null;
            }
            LevelKind found;
            if (contentKinds.TryGetValue(name, out found))
            {
                return found;
            }
            found = FindContent(name);
            if (found != null)
            {
                contentKinds[name] = found;
                return found;
            }
            return new LevelKind(name, KindLayer.Station, KitchenFacts.Pretty(name.Substring(name.IndexOf('/') + 1)), false);
        }

        public static bool IsContent(string name)
        {
            return LevelFile.AddonOf(name) != null;
        }

        internal static void ResetContent()
        {
            contentKinds.Clear();
        }

        private static LevelKind FindContent(string name)
        {
            Swofty.Overcooked2.Content.ContentItem item = name == null || name.IndexOf('/') < 0 ? null : Swofty.Overcooked2.Content.Content.Find(name);
            if (item == null || !item.Placeable || item.Kind == Swofty.Overcooked2.Content.ContentKind.Ingredient)
            {
                return null;
            }
            return new LevelKind(name, item.Kind == Swofty.Overcooked2.Content.ContentKind.Pickup ? KindLayer.Item : KindLayer.Station, item.Name, false);
        }
    }

    internal sealed class LevelPlanResult
    {
        public readonly List<LevelRemoval> Removals = new List<LevelRemoval>();
        public readonly List<LevelPlacement> Stations = new List<LevelPlacement>();
        public readonly List<LevelPlacement> Items = new List<LevelPlacement>();
        public readonly List<LevelCell> Chefs = new List<LevelCell>();

        public IEnumerable<string> Describe()
        {
            foreach (LevelRemoval r in Removals)
            {
                yield return "remove " + r.Layer + " " + r.X + "," + r.Z;
            }
            foreach (LevelPlacement p in Stations)
            {
                yield return "station " + Placement(p);
            }
            foreach (LevelPlacement p in Items)
            {
                yield return "item " + Placement(p);
            }
            foreach (LevelCell c in Chefs)
            {
                yield return "chef " + c;
            }
        }

        private static string Placement(LevelPlacement p)
        {
            return p.Kind + (string.IsNullOrEmpty(p.Item) ? string.Empty : ":" + p.Item) + " " + p.X + "," + p.Z + " rot " + p.Rot;
        }
    }

    internal static class LevelPlan
    {
        public const int MaxRecipes = 30;
        public const int MaxChefs = 4;

        public static void Validate(LevelFile level)
        {
            LevelLayout layout = level.Layout;
            if (layout.Place.Count > LevelFile.MaxPlacements)
            {
                throw new FormatException("the layout places " + layout.Place.Count + " objects; the most is " + LevelFile.MaxPlacements);
            }
            HashSet<string> stations = new HashSet<string>();
            HashSet<string> items = new HashSet<string>();
            for (int i = 0; i < layout.Place.Count; i++)
            {
                LevelPlacement p = layout.Place[i];
                string where = "place[" + i + "]";
                if (string.IsNullOrEmpty(p.Kind))
                {
                    throw new FormatException(where + " has no kind");
                }
                LevelKind kind = LevelKinds.Find(p.Kind);
                if (kind == null)
                {
                    throw new FormatException(where + " has an unknown kind \"" + p.Kind + "\"");
                }
                NeedListed(level, p.Kind, where);
                NeedListed(level, p.Item, where);
                if (p.X == int.MinValue || p.Z == int.MinValue)
                {
                    throw new FormatException(where + " needs whole numbers x and z");
                }
                if (Math.Abs(p.X) > LevelFile.GridLimit || Math.Abs(p.Z) > LevelFile.GridLimit)
                {
                    throw new FormatException(where + " is outside the kitchen grid (|x|, |z| <= " + LevelFile.GridLimit + ")");
                }
                if (p.Rot < 0 || p.Rot >= 360 || p.Rot % 90 != 0)
                {
                    throw new FormatException(where + " has rot " + p.Rot + "; use 0, 90, 180 or 270");
                }
                if (kind.NeedsItem && string.IsNullOrEmpty(p.Item))
                {
                    throw new FormatException(where + " is a " + kind.Name + " with no item");
                }
                if (!kind.NeedsItem && !string.IsNullOrEmpty(p.Item))
                {
                    throw new FormatException(where + " is a " + kind.Name + ", which takes no item");
                }
                string cell = p.X + "," + p.Z;
                HashSet<string> layer = kind.Layer == KindLayer.Station ? stations : items;
                if (!layer.Add(cell))
                {
                    throw new FormatException(where + " puts a second " + (kind.Layer == KindLayer.Station ? "station" : "item") + " on cell " + cell);
                }
            }
            if (layout.Recipes.Count > MaxRecipes)
            {
                throw new FormatException("the layout has " + layout.Recipes.Count + " recipes; the most is " + MaxRecipes);
            }
            ValidateAddons(level);
            ValidateSpecs(level);
            ValidateInstructions(level);
            for (int i = 0; i < layout.Recipes.Count; i++)
            {
                LevelRecipe r = layout.Recipes[i];
                if (r.Recipe == null)
                {
                    continue;
                }
                if (LevelFile.AddonOf(r.Recipe) != null)
                {
                    NeedListed(level, r.Recipe, "recipes[" + i + "]");
                }
                else if (layout.FindCustom(r.Recipe) == null)
                {
                    throw new FormatException("recipes[" + i + "] uses the custom recipe \"" + r.Recipe + "\", which the level doesn't define");
                }
            }
            if (!string.IsNullOrEmpty(layout.Movement))
            {
                if (LevelFile.AddonOf(layout.Movement) == null)
                {
                    throw new FormatException("movement must be an addon's movement id (<addon id>/<id>)");
                }
                NeedListed(level, layout.Movement, "movement");
            }
            if (layout.Chefs.Count > MaxChefs)
            {
                throw new FormatException("the layout has " + layout.Chefs.Count + " chef starts; the most is " + MaxChefs);
            }
        }

        private static void ValidateAddons(LevelFile level)
        {
            if (level.Addons.Count > LevelFile.MaxAddons)
            {
                throw new FormatException("the level lists " + level.Addons.Count + " addons; the most is " + LevelFile.MaxAddons);
            }
            HashSet<string> ids = new HashSet<string>();
            for (int i = 0; i < level.Addons.Count; i++)
            {
                LevelAddon a = level.Addons[i];
                if (string.IsNullOrEmpty(a.Id) || a.Id.IndexOf('/') >= 0)
                {
                    throw new FormatException("addons[" + i + "] needs an addon id");
                }
                if (string.IsNullOrEmpty(a.Version))
                {
                    throw new FormatException("addons[" + i + "] (" + a.Id + ") needs a version");
                }
                if (!ids.Add(a.Id))
                {
                    throw new FormatException("addons lists " + a.Id + " twice");
                }
            }
        }

        private static void ValidateSpecs(LevelFile level)
        {
            List<RecipeSpec> specs = level.Layout.CustomRecipes;
            if (specs.Count > MaxRecipes)
            {
                throw new FormatException("the layout has " + specs.Count + " custom recipes; the most is " + MaxRecipes);
            }
            HashSet<string> ids = new HashSet<string>();
            for (int i = 0; i < specs.Count; i++)
            {
                RecipeSpec r = specs[i];
                string where = "custom_recipes[" + i + "]";
                if (string.IsNullOrEmpty(r.Id) || r.Id.IndexOf('/') >= 0)
                {
                    throw new FormatException(where + " needs an id without a slash");
                }
                if (!ids.Add(r.Id))
                {
                    throw new FormatException(where + " repeats the id " + r.Id);
                }
                if (string.IsNullOrEmpty(r.Name) || r.Name.Trim().Length == 0)
                {
                    throw new FormatException(where + " (" + r.Id + ") has no name");
                }
                if (string.IsNullOrEmpty(r.Container))
                {
                    throw new FormatException(where + " (" + r.Id + ") has no container");
                }
                if (r.Parts.Count == 0 || r.Parts.Count > RecipeSpec.MaxParts)
                {
                    throw new FormatException(where + " (" + r.Id + ") needs 1 to " + RecipeSpec.MaxParts + " parts");
                }
                for (int j = 0; j < r.Parts.Count; j++)
                {
                    if (string.IsNullOrEmpty(r.Parts[j].Ingredient))
                    {
                        throw new FormatException(where + ".parts[" + j + "] has no ingredient");
                    }
                    NeedListed(level, r.Parts[j].Ingredient, where + ".parts[" + j + "]");
                    NeedListed(level, r.Parts[j].Prep, where + ".parts[" + j + "]");
                }
                if (r.Score < RecipeSpec.MinScore || r.Score > RecipeSpec.MaxScore)
                {
                    throw new FormatException(where + " (" + r.Id + ") needs a score from " + RecipeSpec.MinScore + " to " + RecipeSpec.MaxScore);
                }
                if (r.Time < RecipeSpec.MinTime || r.Time > RecipeSpec.MaxTime)
                {
                    throw new FormatException(where + " (" + r.Id + ") needs a time from " + RecipeSpec.MinTime + " to " + RecipeSpec.MaxTime + " seconds");
                }
            }
        }

        private static void ValidateInstructions(LevelFile level)
        {
            LevelInstructions instructions = level.Instructions;
            if (instructions == null)
            {
                return;
            }
            if (instructions.IsSet)
            {
                if (LevelFile.AddonOf(instructions.Set) == null)
                {
                    throw new FormatException("instructions must be an addon's instructions id (<addon id>/<id>) or an object with pages");
                }
                NeedListed(level, instructions.Set, "instructions");
                return;
            }
            List<string> problems = InstructionsDefinition.Problems(instructions.Title, instructions.Label, instructions.Pages);
            if (problems.Count > 0)
            {
                throw new FormatException("instructions: " + string.Join("; ", problems.ToArray()));
            }
        }

        private static void NeedListed(LevelFile level, string contentId, string where)
        {
            string addon = LevelFile.AddonOf(contentId);
            if (addon != null && level.FindAddon(addon) == null)
            {
                throw new FormatException(where + " uses " + contentId + ", but the level doesn't list the addon " + addon);
            }
        }

        public static LevelPlanResult Build(LevelFile level)
        {
            Validate(level);
            LevelPlanResult plan = new LevelPlanResult();
            HashSet<string> removed = new HashSet<string>();
            foreach (LevelRemoval r in level.Layout.Remove)
            {
                if (removed.Add(r.X + "," + r.Z + "," + r.Layer))
                {
                    plan.Removals.Add(r);
                }
            }
            foreach (LevelPlacement p in level.Layout.Place)
            {
                if (LevelKinds.Find(p.Kind).Layer == KindLayer.Station)
                {
                    plan.Stations.Add(p);
                }
                else
                {
                    plan.Items.Add(p);
                }
            }
            plan.Chefs.AddRange(level.Layout.Chefs);
            return plan;
        }
    }
}

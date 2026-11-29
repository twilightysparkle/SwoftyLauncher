using System;
using System.Collections.Generic;
using System.IO;

namespace Swofty.Overcooked2.Content
{
    internal static class ContentCheck
    {
        internal const float MinMultiplier = 0.05f;
        internal const float MaxMultiplier = 10f;

        internal static void Validate(List<ContentItem> items)
        {
            foreach (ContentItem item in items)
            {
                Resolve(item, items);
            }
            List<string> problems = new List<string>();
            foreach (ContentItem item in items)
            {
                foreach (string p in Problems(item, items))
                {
                    problems.Add(item.Id + ": " + p);
                }
            }
            if (problems.Count > 0)
            {
                throw new ContentException(string.Join("; ", problems.ToArray()));
            }
        }

        internal static void Resolve(ContentItem item, List<ContentItem> batch)
        {
            string addon = item.Addon;
            IngredientDefinition ingredient = item.Definition as IngredientDefinition;
            if (ingredient != null)
            {
                for (int i = 0; i < ingredient.PrepList.Count; i++)
                {
                    ingredient.PrepList[i] = Prep(addon, ingredient.PrepList[i], batch);
                }
                Dictionary<string, ModelRef> models = new Dictionary<string, ModelRef>(ingredient.PreparedModelMap);
                ingredient.PreparedModelMap.Clear();
                foreach (KeyValuePair<string, ModelRef> m in models)
                {
                    ingredient.PreparedModelMap[Prep(addon, m.Key, batch)] = m.Value;
                }
            }
            StationDefinition station = item.Definition as StationDefinition;
            if (station != null)
            {
                for (int i = 0; i < station.AcceptList.Count; i++)
                {
                    station.AcceptList[i] = Ingredient(addon, station.AcceptList[i], batch);
                }
            }
            RecipeSpec spec = item.Definition as RecipeSpec;
            if (spec != null)
            {
                foreach (RecipePart part in spec.Parts)
                {
                    if (part != null)
                    {
                        part.Ingredient = Ingredient(addon, part.Ingredient, batch);
                        part.Prep = part.Prep == null ? null : Prep(addon, part.Prep, batch);
                    }
                }
            }
            MovementDefinition movement = item.Definition as MovementDefinition;
            if (movement != null && movement.Animation != null)
            {
                movement.Animation = Own(addon, movement.Animation);
            }
            AnimationDefinition animation = item.Definition as AnimationDefinition;
            if (animation != null)
            {
                for (int i = 0; i < animation.RecipeList.Count; i++)
                {
                    animation.RecipeList[i] = Own(addon, animation.RecipeList[i]);
                }
            }
        }

        internal static string Ingredient(string addon, string name, List<ContentItem> batch)
        {
            if (string.IsNullOrEmpty(name) || name.IndexOf('/') >= 0)
            {
                return name;
            }
            if (batch.Exists(i => i.Kind == ContentKind.Ingredient && i.LocalId == name))
            {
                return addon + "/" + name;
            }
            return BuiltIns.Canonical(BuiltIns.Ingredients, name) ?? addon + "/" + name;
        }

        internal static string Prep(string addon, string name, List<ContentItem> batch)
        {
            if (string.IsNullOrEmpty(name) || name.IndexOf('/') >= 0)
            {
                return name;
            }
            string own = addon + "/" + name;
            if (batch.Exists(i => i.Definition is StationDefinition && ((StationDefinition)i.Definition).Prep == own))
            {
                return own;
            }
            return BuiltIns.Canonical(BuiltIns.Preps, name) ?? own;
        }

        private static string Own(string addon, string name)
        {
            return string.IsNullOrEmpty(name) || name.IndexOf('/') >= 0 ? name : addon + "/" + name;
        }

        internal static List<string> Problems(ContentItem item, List<ContentItem> batch)
        {
            List<string> p = new List<string>();
            File(p, item, item.IconPath, "the icon");
            switch (item.Kind)
            {
                case ContentKind.Ingredient:
                    Ingredient(p, item, (IngredientDefinition)item.Definition, batch);
                    break;
                case ContentKind.Station:
                    Station(p, item, (StationDefinition)item.Definition);
                    break;
                case ContentKind.Recipe:
                    RecipeSpec spec = (RecipeSpec)item.Definition;
                    spec.Id = item.Id;
                    spec.Name = item.Name;
                    p.AddRange(spec.Problems());
                    foreach (RecipePart part in spec.Parts)
                    {
                        if (part != null)
                        {
                            Known(p, item, part.Ingredient, ContentKind.Ingredient, batch);
                            KnownPrep(p, item, part.Prep, batch);
                        }
                    }
                    break;
                case ContentKind.Animation:
                    Animation(p, (AnimationDefinition)item.Definition);
                    break;
                case ContentKind.Prop:
                    Model(p, item, ((PropDefinition)item.Definition).Model);
                    break;
                case ContentKind.Instructions:
                    Instructions(p, item, (InstructionsDefinition)item.Definition);
                    break;
                default:
                    Movement(p, item, (MovementDefinition)item.Definition, batch);
                    break;
            }
            return p;
        }

        private static void Ingredient(List<string> p, ContentItem item, IngredientDefinition d, List<ContentItem> batch)
        {
            if (d.Model == null && string.IsNullOrEmpty(d.LooksLike))
            {
                p.Add("give it a Model or LooksLike");
            }
            if (d.Model != null && d.Model.Obj == null)
            {
                p.Add("its Model needs an OBJ");
            }
            if (!string.IsNullOrEmpty(d.LooksLike))
            {
                string canonical = BuiltIns.Canonical(BuiltIns.Ingredients, d.LooksLike);
                if (canonical == null)
                {
                    p.Add("LooksLike \"" + d.LooksLike + "\" is not a built-in ingredient");
                }
                else
                {
                    d.LooksLike = canonical;
                }
            }
            Model(p, item, d.Model);
            foreach (ModelRef m in d.PreparedModelMap.Values)
            {
                Model(p, item, m);
            }
            File(p, item, d.CrateIcon, "the crate lid");
            foreach (string prep in d.PrepList)
            {
                KnownPrep(p, item, prep, batch);
            }
            foreach (string prep in d.PreparedModelMap.Keys)
            {
                if (!d.PrepList.Contains(prep))
                {
                    p.Add("a prepared model for \"" + prep + "\", which it doesn't take");
                }
            }
        }

        private static void Station(List<string> p, ContentItem item, StationDefinition d)
        {
            if (string.IsNullOrEmpty(d.Prep))
            {
                p.Add("give it a Prep");
            }
            if (d.Time < 0.5f || d.Time > 120f || float.IsNaN(d.Time))
            {
                p.Add("its time must be 0.5 to 120 seconds");
            }
            if (d.Model != null && d.Model.Obj == null)
            {
                p.Add("its Model needs an OBJ");
            }
            Model(p, item, d.Model);
        }

        private static void Movement(List<string> p, ContentItem item, MovementDefinition d, List<ContentItem> batch)
        {
            Range(p, "Speed", d.Speed);
            Range(p, "Acceleration", d.Acceleration);
            Range(p, "Grip", d.Grip);
            Range(p, "DashPower", d.DashPower);
            Range(p, "DashCooldown", d.DashCooldown);
            if (d.Use == MovementUse.Pickup && (d.Duration < 0.5f || d.Duration > 120f))
            {
                p.Add("a pickup lasts 0.5 to 120 seconds");
            }
            if (d.Use == MovementUse.Pickup && (d.Respawn < 1f || d.Respawn > 600f))
            {
                p.Add("a pickup respawns after 1 to 600 seconds");
            }
            Model(p, item, d.Model);
            if (d.Animation != null)
            {
                Known(p, item, d.Animation, ContentKind.Animation, batch);
            }
        }

        private static void Animation(List<string> p, AnimationDefinition d)
        {
            if (d.KeyList.Count == 0)
            {
                p.Add("an animation needs keys");
            }
            float last = 0f;
            foreach (AnimationKey k in d.KeyList)
            {
                if (k.Time < 0f || float.IsNaN(k.Time) || float.IsNaN(k.Value) || float.IsInfinity(k.Value))
                {
                    p.Add("a key at " + k.Time + " s is out of range");
                    break;
                }
                last = Math.Max(last, k.Time);
            }
            if (d.Duration <= 0f)
            {
                d.Duration = last;
            }
            if (d.Duration <= 0f || d.Duration > 30f)
            {
                p.Add("an animation lasts more than 0 and at most 30 seconds");
            }
            if ((d.Triggers & AnimationTrigger.Emote) != 0 && (d.EmoteSlot < 1 || d.EmoteSlot > 4))
            {
                p.Add("an emote slot is 1 to 4");
            }
        }

        private static void Instructions(List<string> p, ContentItem item, InstructionsDefinition d)
        {
            p.AddRange(InstructionsDefinition.Problems(d.Title, d.Label, d.PageList));
            foreach (InstructionsPage page in d.PageList)
            {
                File(p, item, page.Image, "the picture");
            }
        }

        private static void Range(List<string> p, string name, float value)
        {
            if (value < MinMultiplier || value > MaxMultiplier || float.IsNaN(value))
            {
                p.Add(name + " must be " + MinMultiplier + " to " + MaxMultiplier);
            }
        }

        private static void Model(List<string> p, ContentItem item, ModelRef m)
        {
            if (m == null)
            {
                return;
            }
            File(p, item, m.Obj, "the model");
            File(p, item, m.Png, "the texture");
        }

        private static void File(List<string> p, ContentItem item, string relative, string what)
        {
            if (relative == null || string.IsNullOrEmpty(item.AddonDirectory))
            {
                return;
            }
            if (!System.IO.File.Exists(Path.Combine(item.AddonDirectory, relative)))
            {
                p.Add(what + " " + relative + " is not in the addon folder");
            }
        }

        private static void KnownPrep(List<string> p, ContentItem item, string prep, List<ContentItem> batch)
        {
            if (string.IsNullOrEmpty(prep) || !prep.StartsWith(item.Addon + "/", StringComparison.Ordinal))
            {
                return;
            }
            if (!batch.Exists(i => i.Definition is StationDefinition && ((StationDefinition)i.Definition).Prep == prep))
            {
                p.Add("uses the prep " + prep + ", which no station of this addon gives");
            }
        }

        private static void Known(List<string> p, ContentItem item, string id, ContentKind kind, List<ContentItem> batch)
        {
            if (string.IsNullOrEmpty(id) || id.IndexOf('/') < 0 || !id.StartsWith(item.Addon + "/", StringComparison.Ordinal))
            {
                return;
            }
            if (!batch.Exists(i => i.Id == id && i.Kind == kind))
            {
                string what = kind.ToString().ToLowerInvariant();
                p.Add("uses " + id + ", which this addon doesn't register as " + (what[0] == 'a' || what[0] == 'i' ? "an " : "a ") + what);
            }
        }
    }
}

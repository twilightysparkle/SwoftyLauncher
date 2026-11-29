using System;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;
using UnityEngine;
using Swofty.Overcooked2.Content;

namespace Swofty.Overcooked2.Core
{
    internal static class LevelConfigs
    {
        internal static object Build(object baseConfig, LevelFile level, BaseKitchen kitchen, CoreLog log)
        {
            ScriptableObject source = baseConfig as ScriptableObject;
            if (source == null)
            {
                return baseConfig;
            }
            ScriptableObject config = UnityEngine.Object.Instantiate(source);
            config.name = source.name + " (Swofty " + level.Id + ")";
            object round = BaseKitchens.RoundData(config);
            if (round == null)
            {
                log.Warn("custom level " + level.Id + ": " + source.GetType().Name + " has no rounds; the time limit and recipes stay the base level's");
                return config;
            }
            R.Set(round, "m_roundTimer", (float)level.TimeLimit);
            if (level.Layout.Recipes.Count == 0)
            {
                return config;
            }
            object baseList = R.Get(round, "m_recipes");
            Type entryType = R.Need("RecipeList+Entry");
            List<object> entries = new List<object>();
            List<UnityEngine.Object> orders = new List<UnityEngine.Object>();
            List<UnityEngine.Object> kitchenNodes = KitchenNodes(config);
            foreach (LevelRecipe recipe in level.Layout.Recipes)
            {
                if (recipe.Recipe != null)
                {
                    object made = null;
                    try
                    {
                        RecipeSpec spec = level.Layout.FindCustom(recipe.Recipe);
                        made = spec != null
                            ? ContentRecipes.FromLevelSpec(spec, level.Layout.CustomRecipes.IndexOf(spec), recipe.Weight, recipe.Score, kitchenNodes, log, level.Id)
                            : ContentRecipes.Entry(recipe.Recipe, recipe.Weight, recipe.Score, kitchenNodes, log, level.Id);
                    }
                    catch (Exception e)
                    {
                        log.Warn("custom level " + level.Id + ": recipe " + recipe.Recipe + " could not be built: " + Events.Describe(e) + "; left out");
                    }
                    if (made != null)
                    {
                        entries.Add(made);
                        orders.Add((UnityEngine.Object)R.Get(made, "m_order"));
                    }
                    continue;
                }
                object found = null;
                foreach (object e in BaseKitchens.RecipeEntries(kitchen))
                {
                    if (BaseKitchens.OrderName(e) == recipe.Order)
                    {
                        found = e;
                        break;
                    }
                }
                if (found == null)
                {
                    log.Warn("custom level " + level.Id + ": no recipe " + recipe.Order + " in this kitchen's game; left out");
                    continue;
                }
                object entry = Activator.CreateInstance(entryType);
                R.Call(entry, "Copy", found);
                R.Set(entry, "m_weight", recipe.Weight);
                if (recipe.Score > 0)
                {
                    R.Set(entry, "m_scoreForMeal", recipe.Score);
                }
                entries.Add(entry);
                orders.Add((UnityEngine.Object)R.Get(entry, "m_order"));
            }
            if (entries.Count == 0)
            {
                return config;
            }
            ScriptableObject list = ScriptableObject.CreateInstance(R.Need("RecipeList"));
            list.name = "Swofty recipes " + level.Id;
            Array array = Array.CreateInstance(entryType, entries.Count);
            for (int i = 0; i < entries.Count; i++)
            {
                array.SetValue(entries[i], i);
            }
            R.Set(list, "m_recipes", array);
            object freestyle = baseList == null ? null : R.Get(baseList, "m_freestyle");
            R.Set(list, "m_freestyle", freestyle ?? Array.CreateInstance(entryType, 0));
            R.Set(round, "m_recipes", list);
            FieldInfo manual = AccessTools.Field(round.GetType(), "m_manualOrder");
            if (manual != null)
            {
                manual.SetValue(round, Array.CreateInstance(entryType, 0));
            }
            FieldInfo phaseField = AccessTools.Field(round.GetType(), "Phases");
            Array phases = phaseField == null ? null : phaseField.GetValue(round) as Array;
            if (phases != null)
            {
                foreach (object phase in phases)
                {
                    R.Set(phase, "Recipes", list);
                }
            }
            ExtendMatching(config, orders);
            return config;
        }

        private static void ExtendMatching(ScriptableObject config, List<UnityEngine.Object> orders)
        {
            FieldInfo field = AccessTools.Field(config.GetType(), "m_recipeMatchingList");
            ScriptableObject matching = field == null ? null : field.GetValue(config) as ScriptableObject;
            Type nodeType = R.Need("OrderDefinitionNode");
            List<UnityEngine.Object> known = new List<UnityEngine.Object>();
            if (matching != null)
            {
                Collect(matching, known, new HashSet<UnityEngine.Object>());
            }
            List<UnityEngine.Object> extra = new List<UnityEngine.Object>();
            foreach (UnityEngine.Object o in orders)
            {
                if (!Has(known, o) && !Has(extra, o))
                {
                    extra.Add(o);
                }
            }
            foreach (UnityEngine.Object o in ContentKitchen.MatchingNodes())
            {
                if (!Has(known, o) && !Has(extra, o))
                {
                    extra.Add(o);
                }
            }
            if (extra.Count == 0 || field == null)
            {
                return;
            }
            ScriptableObject fresh = ScriptableObject.CreateInstance(R.Need("RecipeMatchList"));
            fresh.name = "Swofty matching";
            Array own = matching == null ? null : R.Get(matching, "m_recipes") as Array;
            int ownCount = own == null ? 0 : own.Length;
            Array recipes = Array.CreateInstance(nodeType, ownCount + extra.Count);
            for (int i = 0; i < ownCount; i++)
            {
                recipes.SetValue(own.GetValue(i), i);
            }
            for (int i = 0; i < extra.Count; i++)
            {
                recipes.SetValue(extra[i], ownCount + i);
            }
            R.Set(fresh, "m_recipes", recipes);
            R.Set(fresh, "m_includeLists", matching == null ? Array.CreateInstance(R.Need("RecipeMatchList"), 0) : R.Get(matching, "m_includeLists"));
            R.Set(fresh, "m_cookingSteps", matching == null ? Array.CreateInstance(R.Need("CookingStepData"), 0) : R.Get(matching, "m_cookingSteps"));
            field.SetValue(config, fresh);
        }

        private static bool Has(List<UnityEngine.Object> list, UnityEngine.Object o)
        {
            return list.Exists(x => ReferenceEquals(x, o));
        }

        private static List<UnityEngine.Object> KitchenNodes(ScriptableObject config)
        {
            FieldInfo field = AccessTools.Field(config.GetType(), "m_recipeMatchingList");
            ScriptableObject matching = field == null ? null : field.GetValue(config) as ScriptableObject;
            List<UnityEngine.Object> nodes = new List<UnityEngine.Object>();
            if (matching != null)
            {
                Collect(matching, nodes, new HashSet<UnityEngine.Object>());
            }
            return nodes;
        }

        private static void Collect(object list, List<UnityEngine.Object> into, HashSet<UnityEngine.Object> seen)
        {
            UnityEngine.Object self = list as UnityEngine.Object;
            if (self == null || !seen.Add(self))
            {
                return;
            }
            Array recipes = R.Get(list, "m_recipes") as Array;
            if (recipes != null)
            {
                foreach (object r in recipes)
                {
                    UnityEngine.Object o = r as UnityEngine.Object;
                    if (o != null)
                    {
                        into.Add(o);
                    }
                }
            }
            Array includes = R.Get(list, "m_includeLists") as Array;
            if (includes != null)
            {
                foreach (object i in includes)
                {
                    Collect(i, into, seen);
                }
            }
        }
    }
}

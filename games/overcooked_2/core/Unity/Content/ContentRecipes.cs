using System;
using System.Collections.Generic;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class ContentRecipes
    {
        internal static object Entry(string recipeId, float weight, int score, IList<UnityEngine.Object> kitchenNodes, CoreLog log, string levelId)
        {
            ContentRegistry.Seal();
            ContentItem item = Content.Content.Find(recipeId);
            RecipeSpec spec = item == null ? null : item.Definition as RecipeSpec;
            if (spec == null)
            {
                log.Warn("custom level " + levelId + ": the recipe " + recipeId + " isn't loaded; left out");
                return null;
            }
            return FromSpec(spec, recipeId, ContentKitchen.RecipeUid(item), weight, score, kitchenNodes, log, levelId);
        }

        internal static object FromSpec(RecipeSpec spec, string key, int uid, float weight, int score, IList<UnityEngine.Object> kitchenNodes, CoreLog log, string levelId)
        {
            List<string> problems = new List<string>();
            ScriptableObject order = ContentKitchen.OrderFor(spec, key, uid, kitchenNodes, problems);
            foreach (string p in problems)
            {
                log.Warn("custom level " + levelId + ": " + p + "; left out");
            }
            if (order == null)
            {
                return null;
            }
            object entry = Activator.CreateInstance(R.Need("RecipeList+Entry"));
            R.Set(entry, "m_order", order);
            R.Set(entry, "m_weight", weight <= 0f ? 1f : weight);
            R.Set(entry, "m_scoreForMeal", score > 0 ? score : spec.Score);
            log.Info("custom level " + levelId + ": recipe " + spec + " is order #" + uid.ToString("x"));
            return entry;
        }

        internal static object FromLevelSpec(RecipeSpec spec, int index, float weight, int score, IList<UnityEngine.Object> kitchenNodes, CoreLog log, string levelId)
        {
            ContentRegistry.Seal();
            return FromSpec(spec, "level:" + levelId + "/" + spec.Id, ContentKitchen.LevelBase + index * 2, weight, score, kitchenNodes, log, levelId);
        }
    }
}

using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal sealed class BaseKitchen
    {
        internal string Scene;
        internal string Title;
        internal string Theme;
        internal int Dlc;
        internal int Index;
        internal object Directory;
        internal object Entry;
        internal readonly List<object> Variants = new List<object>();

        internal Sprite Screenshot
        {
            get
            {
                foreach (object v in Variants)
                {
                    Sprite s = R.Get(v, "Screenshot") as Sprite;
                    if (s != null)
                    {
                        return s;
                    }
                }
                return null;
            }
        }

        internal object Variant(int players)
        {
            object best = null;
            foreach (object v in Variants)
            {
                int count = (int)R.Get(v, "PlayerCount");
                if (count == players)
                {
                    return v;
                }
                if (count == -1 || best == null)
                {
                    best = v;
                }
            }
            return best;
        }
    }

    internal static class BaseKitchens
    {
        private static readonly List<BaseKitchen> all = new List<BaseKitchen>();
        private static readonly List<object> directories = new List<object>();

        internal static IList<BaseKitchen> All
        {
            get { return all; }
        }

        internal static IList<object> Directories
        {
            get { return directories; }
        }

        internal static bool Ready
        {
            get { return all.Count > 0; }
        }

        internal static void Refresh()
        {
            Type flowType = R.T("T17FrontendFlow");
            object flow = flowType == null ? null : R.SGet(flowType, "Instance");
            if (flow == null || (flow as UnityEngine.Object) == null)
            {
                return;
            }
            object prefabs = R.Get(R.Get(flow, "m_CoopGameSessionPrefabs"), "AllData");
            List<BaseKitchen> found = new List<BaseKitchen>();
            List<object> dirs = new List<object>();
            HashSet<string> seen = new HashSet<string>();
            foreach (object session in R.List(prefabs))
            {
                Component c = session as Component;
                if (c == null)
                {
                    continue;
                }
                int dlc = (int)R.Get(session, "DLC");
                Component progress = c.GetComponentInChildren(R.Need("GameProgress"), true);
                object dir = progress == null ? null : R.Get(progress, "m_sceneDirectory");
                if (dir == null || (dir as UnityEngine.Object) == null)
                {
                    continue;
                }
                dirs.Add(dir);
                Array scenes = (Array)R.Get(dir, "Scenes");
                for (int i = 0; i < scenes.Length; i++)
                {
                    object entry = scenes.GetValue(i);
                    if (entry == null)
                    {
                        continue;
                    }
                    string theme = R.Get(entry, "Theme").ToString();
                    if (theme == "Null" || theme == "Count")
                    {
                        continue;
                    }
                    Array variants = (Array)R.Get(entry, "SceneVarients");
                    if (variants == null || variants.Length == 0)
                    {
                        continue;
                    }
                    BaseKitchen k = new BaseKitchen();
                    foreach (object v in variants)
                    {
                        if (v != null && !string.IsNullOrEmpty(R.Get(v, "SceneName") as string) && R.Get(v, "LevelConfig") != null)
                        {
                            k.Variants.Add(v);
                        }
                    }
                    if (k.Variants.Count == 0)
                    {
                        continue;
                    }
                    object first = k.Variant(4) ?? k.Variants[0];
                    k.Scene = (string)R.Get(first, "SceneName");
                    if (!seen.Add(k.Scene))
                    {
                        continue;
                    }
                    k.Dlc = dlc;
                    k.Index = i;
                    k.Directory = dir;
                    k.Entry = entry;
                    k.Theme = theme;
                    k.Title = Title(entry, k.Scene);
                    found.Add(k);
                }
            }
            if (found.Count == 0)
            {
                CoreHost.Instance.Log.Warn("custom levels: no base kitchens found (" + dirs.Count + " scene directories)");
            }
            if (found.Count > 0)
            {
                all.Clear();
                all.AddRange(found);
                directories.Clear();
                directories.AddRange(dirs);
            }
        }

        internal static BaseKitchen Find(string scene)
        {
            foreach (BaseKitchen k in all)
            {
                if (k.Scene == scene)
                {
                    return k;
                }
                foreach (object v in k.Variants)
                {
                    if ((string)R.Get(v, "SceneName") == scene)
                    {
                        return k;
                    }
                }
            }
            return null;
        }

        internal static object VariantFor(string scene, int players)
        {
            BaseKitchen k = Find(scene);
            if (k == null)
            {
                return null;
            }
            foreach (object v in k.Variants)
            {
                if ((string)R.Get(v, "SceneName") == scene)
                {
                    return v;
                }
            }
            return k.Variant(players);
        }

        private static string Title(object entry, string scene)
        {
            string label = R.Get(entry, "Label") as string;
            if (!string.IsNullOrEmpty(label))
            {
                try
                {
                    Type loc = R.T("Localization");
                    Type token = R.T("LocToken");
                    if (loc != null && token != null)
                    {
                        MethodInfo get = loc.GetMethod("Get", new[] { typeof(string), token.MakeArrayType() });
                        string text = get == null ? null : get.Invoke(null, new object[] { label, Array.CreateInstance(token, 0) }) as string;
                        if (!string.IsNullOrEmpty(text) && text != label && !text.StartsWith("Text.", StringComparison.Ordinal))
                        {
                            return text;
                        }
                    }
                }
                catch (Exception)
                {
                }
                if (!label.StartsWith("Text.", StringComparison.Ordinal))
                {
                    return label;
                }
            }
            return Pretty(scene);
        }

        internal static string Pretty(string scene)
        {
            string s = scene.StartsWith("s_", StringComparison.OrdinalIgnoreCase) ? scene.Substring(2) : scene;
            string[] parts = s.Split('_');
            List<string> words = new List<string>();
            List<string> numbers = new List<string>();
            foreach (string p in parts)
            {
                if (p.Length == 0)
                {
                    continue;
                }
                if (char.IsDigit(p[0]))
                {
                    numbers.Add(p);
                }
                else
                {
                    words.Add(char.ToUpperInvariant(p[0]) + p.Substring(1));
                }
            }
            string title = string.Join(" ", words.ToArray());
            return numbers.Count == 0 ? title : title + " " + string.Join("-", numbers.ToArray());
        }

        internal static IEnumerable<object> RecipeEntries(BaseKitchen first)
        {
            List<object> configs = new List<object>();
            if (first != null)
            {
                foreach (object v in first.Variants)
                {
                    configs.Add(R.Get(v, "LevelConfig"));
                }
            }
            object dir = first == null ? null : first.Directory;
            if (dir != null)
            {
                foreach (object entry in (IEnumerable)R.Get(dir, "Scenes"))
                {
                    if (entry == null)
                    {
                        continue;
                    }
                    foreach (object v in (IEnumerable)R.Get(entry, "SceneVarients"))
                    {
                        if (v != null)
                        {
                            configs.Add(R.Get(v, "LevelConfig"));
                        }
                    }
                }
            }
            foreach (object config in configs)
            {
                if (config == null || (config as UnityEngine.Object) == null)
                {
                    continue;
                }
                object list = RecipeList(config);
                if (list == null)
                {
                    continue;
                }
                Array entries = R.Get(list, "m_recipes") as Array;
                if (entries == null)
                {
                    continue;
                }
                foreach (object e in entries)
                {
                    if (e != null && R.Get(e, "m_order") != null)
                    {
                        yield return e;
                    }
                }
            }
        }

        internal static List<object> BaseEntries(BaseKitchen kitchen)
        {
            List<object> found = new List<object>();
            object variant = kitchen == null ? null : kitchen.Variant(4) ?? (kitchen.Variants.Count > 0 ? kitchen.Variants[0] : null);
            object config = variant == null ? null : R.Get(variant, "LevelConfig");
            object list = config == null || (config as UnityEngine.Object) == null ? null : RecipeList(config);
            Array entries = list == null ? null : R.Get(list, "m_recipes") as Array;
            if (entries != null)
            {
                foreach (object e in entries)
                {
                    if (e != null && R.Get(e, "m_order") != null)
                    {
                        found.Add(e);
                    }
                }
            }
            return found;
        }

        internal static object RoundData(object config)
        {
            MethodInfo get = HarmonyLib.AccessTools.Method(config.GetType(), "GetRoundData");
            if (get != null)
            {
                object round = get.Invoke(config, null);
                if (round != null)
                {
                    return round;
                }
            }
            FieldInfo rounds = HarmonyLib.AccessTools.Field(config.GetType(), "m_rounds");
            if (rounds == null)
            {
                return null;
            }
            Array a = rounds.GetValue(config) as Array;
            return a == null || a.Length == 0 ? null : a.GetValue(0);
        }

        internal static object RecipeList(object config)
        {
            object round = RoundData(config);
            return round == null ? null : R.Get(round, "m_recipes");
        }

        internal static string OrderName(object entry)
        {
            UnityEngine.Object order = R.Get(entry, "m_order") as UnityEngine.Object;
            return order == null ? null : order.name;
        }
    }
}

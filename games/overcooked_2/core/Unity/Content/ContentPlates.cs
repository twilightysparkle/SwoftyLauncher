using System;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class ContentPlates
    {
        private const string RenderPrefix = "Swofty render ";
        private static readonly HashSet<object> added = new HashSet<object>();
        private static FieldInfo container;

        internal static void Install(Harmony harmony, CoreLog log)
        {
            Type meal = R.T("OverlapModelsMealDecisions");
            MethodInfo create = meal == null ? null : AccessTools.Method(meal, "CreateRenderChildren");
            container = R.T("MealCosmeticDecisions") == null ? null : AccessTools.Field(R.T("MealCosmeticDecisions"), "m_container");
            if (create == null || container == null)
            {
                log.Warn("content: the game has no OverlapModelsMealDecisions.CreateRenderChildren; custom food on a plate isn't stacked");
                return;
            }
            harmony.Patch(create, postfix: new HarmonyMethod(typeof(ContentPlates), nameof(StackPostfix)));
        }

        private static void StackPostfix(object __instance)
        {
            try
            {
                GameObject box = container.GetValue(__instance) as GameObject;
                if (box != null)
                {
                    Stack(box.transform);
                }
            }
            catch (Exception)
            {
            }
        }

        private static void Stack(Transform box)
        {
            List<Transform> mine = new List<Transform>();
            foreach (Transform c in box)
            {
                if (c.name.StartsWith(RenderPrefix, StringComparison.Ordinal))
                {
                    mine.Add(c);
                }
            }
            if (mine.Count < 2)
            {
                return;
            }
            mine.Sort((a, b) => Footprint(b).CompareTo(Footprint(a)));
            Bounds bottom = Extent(mine[0]);
            float lift = bottom.size.y * 0.7f;
            int toppings = mine.Count - 1;
            for (int i = 1; i < mine.Count; i++)
            {
                float angle = toppings == 1 ? 0f : (i - 1) * Mathf.PI * 2f / toppings;
                float spread = toppings == 1 ? 0f : bottom.extents.x * 0.35f;
                mine[i].position += new Vector3(Mathf.Cos(angle) * spread, lift, Mathf.Sin(angle) * spread);
            }
        }

        private static float Footprint(Transform t)
        {
            Bounds b = Extent(t);
            return b.size.x * b.size.z;
        }

        private static Bounds Extent(Transform t)
        {
            Bounds b = new Bounds(t.position, Vector3.zero);
            bool any = false;
            foreach (Renderer r in t.GetComponentsInChildren<Renderer>())
            {
                if (!any)
                {
                    b = r.bounds;
                    any = true;
                }
                else
                {
                    b.Encapsulate(r.bounds);
                }
            }
            return b;
        }

        internal static int Add(IList<KeyValuePair<ScriptableObject, GameObject>> forms, Transform parent)
        {
            Type lookupType = R.T("OrderToPrefabLookup");
            Type entryType = R.T("OrderToPrefabLookup+ContentPrefabLookup");
            Type meal = R.T("OverlapModelsMealDecisions");
            if (lookupType == null || entryType == null || meal == null)
            {
                return 0;
            }
            FieldInfo array = AccessTools.Field(lookupType, "m_lookupArray");
            FieldInfo cached = AccessTools.Field(lookupType, "m_cachedAssembledOrderNodes");
            FieldInfo mealLookup = AccessTools.Field(meal, "m_prefabLookup");
            if (array == null || cached == null || mealLookup == null)
            {
                return 0;
            }
            HashSet<UnityEngine.Object> gates = Gates();
            HashSet<UnityEngine.Object> lookups = new HashSet<UnityEngine.Object>();
            foreach (UnityEngine.Object m in Resources.FindObjectsOfTypeAll(meal))
            {
                UnityEngine.Object l = mealLookup.GetValue(m) as UnityEngine.Object;
                if (l != null && !gates.Contains(l))
                {
                    lookups.Add(l);
                }
            }
            List<object> mine = new List<object>();
            foreach (KeyValuePair<ScriptableObject, GameObject> f in forms)
            {
                object entry = Activator.CreateInstance(entryType);
                R.Set(entry, "m_content", f.Key);
                R.Set(entry, "m_prefab", Render(f.Value, parent));
                R.Set(entry, "m_amountAllowed", 1);
                mine.Add(entry);
            }
            List<object> previous = new List<object>(added);
            added.UnionWith(mine);
            foreach (UnityEngine.Object l in lookups)
            {
                array.SetValue(l, Replace((Array)array.GetValue(l), entryType, added, mine));
                cached.SetValue(l, false);
            }
            foreach (object p in previous)
            {
                added.Remove(p);
            }
            return lookups.Count;
        }

        internal static Array Replace(Array old, Type entryType, ICollection<object> ours, IList<object> mine)
        {
            List<object> keep = new List<object>();
            if (old != null)
            {
                foreach (object e in old)
                {
                    if (e != null && !ours.Contains(e))
                    {
                        keep.Add(e);
                    }
                }
            }
            keep.AddRange(mine);
            Array next = Array.CreateInstance(entryType, keep.Count);
            for (int i = 0; i < keep.Count; i++)
            {
                next.SetValue(keep[i], i);
            }
            return next;
        }

        private static HashSet<UnityEngine.Object> Gates()
        {
            HashSet<UnityEngine.Object> gates = new HashSet<UnityEngine.Object>();
            foreach (string[] pair in new[]
            {
                new[] { "ItemContainer", "m_approvedContentsList" },
                new[] { "CookableContainer", "m_approvedContentsList" },
                new[] { "PreparationContainer", "m_containerRestrictions" },
            })
            {
                Type t = R.T(pair[0]);
                FieldInfo f = t == null ? null : AccessTools.Field(t, pair[1]);
                if (f == null)
                {
                    continue;
                }
                foreach (UnityEngine.Object o in Resources.FindObjectsOfTypeAll(t))
                {
                    UnityEngine.Object l = f.GetValue(o) as UnityEngine.Object;
                    if (l != null)
                    {
                        gates.Add(l);
                    }
                }
            }
            return gates;
        }

        private static GameObject Render(GameObject form, Transform parent)
        {
            GameObject render = new GameObject(RenderPrefix + form.name);
            render.transform.SetParent(parent, false);
            Matrix4x4 toForm = form.transform.worldToLocalMatrix;
            foreach (MeshRenderer r in form.GetComponentsInChildren<MeshRenderer>(true))
            {
                MeshFilter mf = r.GetComponent<MeshFilter>();
                if (!r.enabled || mf == null || mf.sharedMesh == null)
                {
                    continue;
                }
                GameObject piece = new GameObject(r.name);
                piece.layer = r.gameObject.layer;
                piece.transform.SetParent(render.transform, false);
                Matrix4x4 m = toForm * r.transform.localToWorldMatrix;
                piece.transform.localPosition = m.GetColumn(3);
                piece.transform.localRotation = Quaternion.LookRotation(m.GetColumn(2), m.GetColumn(1));
                piece.transform.localScale = new Vector3(m.GetColumn(0).magnitude, m.GetColumn(1).magnitude, m.GetColumn(2).magnitude);
                piece.AddComponent<MeshFilter>().sharedMesh = mf.sharedMesh;
                piece.AddComponent<MeshRenderer>().sharedMaterials = r.sharedMaterials;
            }
            return render;
        }
    }
}

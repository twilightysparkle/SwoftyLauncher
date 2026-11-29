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
            foreach (UnityEngine.Object l in lookups)
            {
                Array old = (Array)array.GetValue(l) ?? Array.CreateInstance(entryType, 0);
                List<object> keep = new List<object>();
                foreach (object e in old)
                {
                    GameObject prefab = e == null ? null : R.Get(e, "m_prefab") as GameObject;
                    if (e != null && (prefab == null || !prefab.name.StartsWith(RenderPrefix, StringComparison.Ordinal)))
                    {
                        keep.Add(e);
                    }
                }
                keep.AddRange(mine);
                Array next = Array.CreateInstance(entryType, keep.Count);
                for (int i = 0; i < keep.Count; i++)
                {
                    next.SetValue(keep[i], i);
                }
                array.SetValue(l, next);
                cached.SetValue(l, false);
            }
            return lookups.Count;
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

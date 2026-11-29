using System;
using System.Collections.Generic;
using System.Reflection;
using System.Text.RegularExpressions;
using HarmonyLib;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class Unbatched
    {
        private static readonly PropertyInfo partOfBatch = AccessTools.Property(typeof(Renderer), "isPartOfStaticBatch");
        private static readonly Regex copySuffix = new Regex(@"(\s*\(\d+\))+$");
        private static readonly Dictionary<string, KeyValuePair<AssetBundle, string>> prefabPaths = new Dictionary<string, KeyValuePair<AssetBundle, string>>();
        private static readonly Dictionary<string, GameObject> prefabs = new Dictionary<string, GameObject>();
        private static readonly Dictionary<Material, Mesh> byMaterial = new Dictionary<Material, Mesh>();
        private static bool indexed;

        internal static void Reset()
        {
            prefabPaths.Clear();
            prefabs.Clear();
            byMaterial.Clear();
            indexed = false;
        }

        internal static bool Batched(Renderer r)
        {
            if (!(r is MeshRenderer) || partOfBatch == null)
            {
                return false;
            }
            try
            {
                return (bool)partOfBatch.GetValue(r, null);
            }
            catch (Exception)
            {
                return false;
            }
        }

        internal static string Info(Renderer r)
        {
            return Batched(r) ? " batched" : string.Empty;
        }

        internal static void Prime(IEnumerable<GameObject> roots)
        {
            Reset();
            int found = 0;
            List<string> missing = new List<string>();
            foreach (GameObject root in roots)
            {
                foreach (Renderer r in root.GetComponentsInChildren<Renderer>(true))
                {
                    if (!Batched(r))
                    {
                        continue;
                    }
                    if (Original(r, root.transform, root.name) != null)
                    {
                        found++;
                    }
                    else if (!missing.Contains(root.name))
                    {
                        missing.Add(root.name);
                    }
                }
            }
            if (found > 0 || missing.Count > 0)
            {
                CoreHost.Instance.Log.Info("custom levels: " + found + " batched piece(s) mapped to their meshes" + (missing.Count == 0 ? string.Empty : ", none for " + string.Join(", ", missing.ToArray())));
            }
        }

        internal static Mesh Original(Renderer r, Transform root, string rootName)
        {
            GameObject prefab = PrefabFor(rootName);
            Mesh mesh = null;
            if (prefab != null)
            {
                string path = PathOf(r.transform, root);
                Transform match = path.Length == 0 ? prefab.transform : prefab.transform.Find(path);
                MeshFilter mf = match == null ? null : match.GetComponent<MeshFilter>();
                if (mf != null && mf.sharedMesh != null && !mf.sharedMesh.name.StartsWith("Combined Mesh", StringComparison.Ordinal))
                {
                    mesh = mf.sharedMesh;
                }
            }
            Material key = r.sharedMaterial;
            if (mesh != null)
            {
                if (key != null && !byMaterial.ContainsKey(key))
                {
                    byMaterial.Add(key, mesh);
                }
                return mesh;
            }
            return key != null && byMaterial.TryGetValue(key, out mesh) ? mesh : null;
        }

        internal static GameObject Replace(Renderer batched, Transform root, string rootName)
        {
            Mesh mesh = Original(batched, root, rootName);
            if (mesh == null)
            {
                return null;
            }
            GameObject piece = new GameObject("Swofty mesh");
            piece.layer = batched.gameObject.layer;
            piece.transform.SetParent(batched.transform, false);
            piece.AddComponent<MeshFilter>().sharedMesh = mesh;
            piece.AddComponent<MeshRenderer>().sharedMaterials = batched.sharedMaterials;
            batched.enabled = false;
            return piece;
        }

        private static string PathOf(Transform t, Transform root)
        {
            string path = string.Empty;
            for (Transform p = t; p != null && p != root; p = p.parent)
            {
                path = path.Length == 0 ? p.name : p.name + "/" + path;
            }
            return path;
        }

        private static GameObject PrefabFor(string rootName)
        {
            string name = copySuffix.Replace(rootName, string.Empty).Trim().ToLowerInvariant();
            GameObject prefab;
            if (prefabs.TryGetValue(name, out prefab))
            {
                return prefab;
            }
            Index();
            KeyValuePair<AssetBundle, string> where;
            if (prefabPaths.TryGetValue(name, out where) && where.Key != null)
            {
                try
                {
                    prefab = where.Key.LoadAsset(where.Value, typeof(GameObject)) as GameObject;
                }
                catch (Exception e)
                {
                    CoreHost.Instance.Log.Warn("level editor: cannot load " + where.Value + ": " + e.Message);
                }
            }
            prefabs[name] = prefab;
            return prefab;
        }

        private static void Index()
        {
            if (indexed)
            {
                return;
            }
            indexed = true;
            MethodInfo all = typeof(AssetBundle).GetMethod("GetAllLoadedAssetBundles", BindingFlags.Public | BindingFlags.Static);
            System.Collections.IEnumerable bundles = all == null ? null : all.Invoke(null, null) as System.Collections.IEnumerable;
            if (bundles == null)
            {
                return;
            }
            foreach (object o in bundles)
            {
                AssetBundle b = o as AssetBundle;
                if (b == null || b.isStreamedSceneAssetBundle)
                {
                    continue;
                }
                foreach (string path in b.GetAllAssetNames())
                {
                    if (!path.EndsWith(".prefab", StringComparison.Ordinal))
                    {
                        continue;
                    }
                    int slash = path.LastIndexOf('/');
                    string file = path.Substring(slash + 1, path.Length - slash - 1 - ".prefab".Length);
                    if (!prefabPaths.ContainsKey(file))
                    {
                        prefabPaths.Add(file, new KeyValuePair<AssetBundle, string>(b, path));
                    }
                }
            }
        }
    }
}

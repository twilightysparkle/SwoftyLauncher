using System;
using System.Collections.Generic;
using Swofty.Overcooked2.Content;
using UnityEngine;
using UnityEngine.SceneManagement;

namespace Swofty.Overcooked2.Core
{
    internal sealed class ContentScenery : ISceneryRuntime
    {
        private static readonly string[] NotScenery = { "ClientAttachStation", "PlayerControls", "ClientPhysicalAttachment", "ContentPropTag", "MultiplayerCamera" };

        private readonly List<Merged> merged = new List<Merged>();
        private string scene;
        private bool warned;

        private sealed class Merged
        {
            internal Renderer Renderer;
            internal Mesh Source;
            internal Mesh Copy;
            internal int[][] Triangles;
            internal readonly Dictionary<GameObject, Piece> Pieces = new Dictionary<GameObject, Piece>();
        }

        private struct Piece
        {
            internal int[] Start;
            internal int[] Count;
        }

        internal ContentScenery()
        {
            SceneManager.sceneUnloaded += OnUnloaded;
        }

        public List<GameObject> Find(string name)
        {
            List<GameObject> found = new List<GameObject>();
            foreach (GameObject root in SceneManager.GetActiveScene().GetRootGameObjects())
            {
                Walk(root.transform, name, found, false);
            }
            return found;
        }

        private static void Walk(Transform t, string name, List<GameObject> found, bool parentMatched)
        {
            if (Excluded(t))
            {
                return;
            }
            bool match = !parentMatched && t.name.IndexOf(name, StringComparison.OrdinalIgnoreCase) >= 0 && Visible(t);
            if (match)
            {
                found.Add(t.gameObject);
            }
            foreach (Transform c in t)
            {
                Walk(c, name, found, parentMatched || match);
            }
        }

        private static bool Excluded(Transform t)
        {
            if (t.name.StartsWith("Swofty", StringComparison.Ordinal))
            {
                return true;
            }
            foreach (string n in NotScenery)
            {
                if (t.GetComponent(n) != null)
                {
                    return true;
                }
            }
            return false;
        }

        private static bool Visible(Transform t)
        {
            return t.GetComponentInChildren<Renderer>(true) != null || t.GetComponentInChildren<Light>(true) != null;
        }

        public int Hide(GameObject piece)
        {
            for (Transform t = piece.transform; t != null; t = t.parent)
            {
                if (Excluded(t))
                {
                    return 0;
                }
            }
            Load();
            int n = 0;
            HashSet<Merged> dirty = new HashSet<Merged>();
            foreach (Renderer r in piece.GetComponentsInChildren<Renderer>(true))
            {
                if (r.enabled)
                {
                    r.enabled = false;
                    n++;
                }
                foreach (Merged m in merged)
                {
                    if (Collapse(m, r.gameObject))
                    {
                        dirty.Add(m);
                        n++;
                    }
                }
            }
            foreach (Light l in piece.GetComponentsInChildren<Light>(true))
            {
                l.enabled = false;
            }
            foreach (ParticleSystem p in piece.GetComponentsInChildren<ParticleSystem>(true))
            {
                p.Stop(true, ParticleSystemStopBehavior.StopEmittingAndClear);
            }
            foreach (Merged m in dirty)
            {
                for (int s = 0; s < m.Triangles.Length; s++)
                {
                    m.Copy.SetTriangles(m.Triangles[s], s);
                }
            }
            return n;
        }

        private bool Collapse(Merged m, GameObject go)
        {
            Piece p;
            if (!m.Pieces.TryGetValue(go, out p))
            {
                return false;
            }
            if (m.Copy == null && !Copy(m))
            {
                return false;
            }
            bool any = false;
            for (int s = 0; s < p.Start.Length && s < m.Triangles.Length; s++)
            {
                if (p.Count[s] > 0 && MergedMesh.Collapse(m.Triangles[s], p.Start[s], p.Count[s]))
                {
                    any = true;
                }
            }
            m.Pieces.Remove(go);
            return any;
        }

        private bool Copy(Merged m)
        {
            if (!m.Source.isReadable)
            {
                if (!warned)
                {
                    warned = true;
                    ContentRuntime.Log.Warn("content: the kitchen's merged mesh " + m.Source.name + " can't be read, so its pieces stay");
                }
                return false;
            }
            m.Copy = UnityEngine.Object.Instantiate(m.Source);
            m.Copy.name = m.Source.name + " (Swofty)";
            m.Triangles = new int[m.Copy.subMeshCount][];
            for (int s = 0; s < m.Triangles.Length; s++)
            {
                m.Triangles[s] = m.Copy.GetTriangles(s);
            }
            if (Unbatched.Batched(m.Renderer))
            {
                GameObject twin = new GameObject("Swofty merged mesh");
                twin.layer = m.Renderer.gameObject.layer;
                twin.transform.SetParent(m.Renderer.transform, false);
                twin.AddComponent<MeshFilter>().sharedMesh = m.Copy;
                MeshRenderer r = twin.AddComponent<MeshRenderer>();
                r.sharedMaterials = m.Renderer.sharedMaterials;
                r.lightmapIndex = m.Renderer.lightmapIndex;
                r.lightmapScaleOffset = m.Renderer.lightmapScaleOffset;
                r.shadowCastingMode = m.Renderer.shadowCastingMode;
                r.receiveShadows = m.Renderer.receiveShadows;
                m.Renderer.enabled = false;
            }
            else
            {
                m.Renderer.GetComponent<MeshFilter>().sharedMesh = m.Copy;
            }
            return true;
        }

        private void Load()
        {
            string now = SceneManager.GetActiveScene().name;
            if (scene == now)
            {
                return;
            }
            Clear();
            scene = now;
            Type baker = R.T("MB3_MeshBakerCommon");
            if (baker == null)
            {
                return;
            }
            Dictionary<Mesh, MeshFilter> filters = new Dictionary<Mesh, MeshFilter>();
            foreach (MeshFilter f in UnityEngine.Object.FindObjectsOfType<MeshFilter>())
            {
                if (f.sharedMesh != null && !filters.ContainsKey(f.sharedMesh))
                {
                    filters.Add(f.sharedMesh, f);
                }
            }
            foreach (UnityEngine.Object b in UnityEngine.Object.FindObjectsOfType(baker))
            {
                try
                {
                    object combiner = R.Get(b, "meshCombiner");
                    if (combiner == null)
                    {
                        continue;
                    }
                    if (combiner.GetType().Name == "MB3_MultiMeshCombiner")
                    {
                        foreach (object cm in R.List(R.Get(combiner, "meshCombiners")))
                        {
                            Add(R.Get(cm, "combinedMesh"), filters);
                        }
                    }
                    else
                    {
                        Add(combiner, filters);
                    }
                }
                catch (Exception e)
                {
                    ContentRuntime.Log.Warn("content: can't read the kitchen's merged meshes on " + b.name + ": " + e.Message);
                }
            }
        }

        private void Add(object single, Dictionary<Mesh, MeshFilter> filters)
        {
            Mesh mesh = single == null ? null : R.Get(single, "_mesh") as Mesh;
            MeshFilter filter;
            if (mesh == null || !filters.TryGetValue(mesh, out filter))
            {
                return;
            }
            Renderer renderer = filter.GetComponent<Renderer>();
            List<object> objects = R.List(R.Get(single, "objectsInCombinedMesh"));
            List<object> dynamics = R.List(R.Get(single, "mbDynamicObjectsInCombinedMesh"));
            if (renderer == null || objects.Count != dynamics.Count)
            {
                return;
            }
            Merged m = new Merged { Renderer = renderer, Source = mesh };
            for (int i = 0; i < objects.Count; i++)
            {
                GameObject go = objects[i] as GameObject;
                object d = dynamics[i];
                if (go == null || d == null || !MergedMesh.Owns(R.Get(d, "name") as string, go.name))
                {
                    continue;
                }
                int[] start = R.Get(d, "submeshTriIdxs") as int[];
                int[] count = R.Get(d, "submeshNumTris") as int[];
                if (start != null && count != null && start.Length == count.Length && !m.Pieces.ContainsKey(go))
                {
                    m.Pieces.Add(go, new Piece { Start = start, Count = count });
                }
            }
            if (m.Pieces.Count > 0)
            {
                merged.Add(m);
            }
        }

        public List<string> Materials()
        {
            List<string> names = new List<string>();
            foreach (Renderer r in SceneryRenderers())
            {
                foreach (Material m in r.sharedMaterials)
                {
                    if (m != null && !names.Contains(m.name))
                    {
                        names.Add(m.name);
                    }
                }
            }
            names.Sort(StringComparer.Ordinal);
            return names;
        }

        public int HideMaterial(string name)
        {
            int n = Swap(name, m => Invisible());
            foreach (Renderer r in SceneryRenderers())
            {
                if (!r.enabled)
                {
                    continue;
                }
                bool all = true;
                foreach (Material m in r.sharedMaterials)
                {
                    all &= m == invisible;
                }
                if (all && invisible != null)
                {
                    r.enabled = false;
                }
            }
            return n;
        }

        public int Restyle(string material, Texture2D texture, float tiling, Color tint)
        {
            return Swap(material, m =>
            {
                Material c = new Material(m);
                c.name = m.name + " (Swofty)";
                foreach (string p in Diffuse)
                {
                    if (c.HasProperty(p))
                    {
                        c.SetTexture(p, texture);
                        c.SetTextureScale(p, c.GetTextureScale(p) * tiling);
                    }
                }
                foreach (string p in Bumps)
                {
                    if (c.HasProperty(p))
                    {
                        c.SetTexture(p, null);
                    }
                }
                if (c.HasProperty("_Color"))
                {
                    c.color = c.color * tint;
                }
                made.Add(c);
                return c;
            });
        }

        private static readonly string[] Diffuse = { "_MainTex", "_DiffuseMap" };
        private static readonly string[] Bumps = { "_BumpMap", "_NormalMap" };
        private readonly List<Material> made = new List<Material>();
        private Material invisible;

        private Material Invisible()
        {
            if (invisible == null)
            {
                invisible = new Material(Shader.Find("Hidden/Internal-Colored"));
                invisible.name = "Swofty hidden";
                invisible.hideFlags = HideFlags.HideAndDontSave;
                invisible.SetInt("_SrcBlend", (int)UnityEngine.Rendering.BlendMode.Zero);
                invisible.SetInt("_DstBlend", (int)UnityEngine.Rendering.BlendMode.One);
                invisible.SetInt("_ZWrite", 0);
                invisible.SetInt("_ZTest", (int)UnityEngine.Rendering.CompareFunction.Never);
                invisible.color = Color.clear;
            }
            return invisible;
        }

        private int Swap(string name, Func<Material, Material> make)
        {
            Dictionary<Material, Material> swaps = new Dictionary<Material, Material>();
            int n = 0;
            foreach (Renderer r in SceneryRenderers())
            {
                Material[] mats = r.sharedMaterials;
                bool changed = false;
                for (int i = 0; i < mats.Length; i++)
                {
                    Material m = mats[i];
                    if (m == null || m.name != name)
                    {
                        continue;
                    }
                    Material use;
                    if (!swaps.TryGetValue(m, out use))
                    {
                        use = make(m);
                        swaps.Add(m, use);
                    }
                    mats[i] = use;
                    changed = true;
                }
                if (changed)
                {
                    r.sharedMaterials = mats;
                    n++;
                }
            }
            return n;
        }

        private static IEnumerable<Renderer> SceneryRenderers()
        {
            foreach (GameObject root in SceneManager.GetActiveScene().GetRootGameObjects())
            {
                if (Excluded(root.transform))
                {
                    continue;
                }
                foreach (Renderer r in root.GetComponentsInChildren<Renderer>(true))
                {
                    bool ok = true;
                    for (Transform t = r.transform; t != null && ok; t = t.parent)
                    {
                        ok = !Excluded(t);
                    }
                    if (ok)
                    {
                        yield return r;
                    }
                }
            }
        }

        private void OnUnloaded(Scene unloaded)
        {
            if (unloaded.name == scene)
            {
                Clear();
            }
        }

        private void Clear()
        {
            foreach (Merged m in merged)
            {
                if (m.Copy != null)
                {
                    UnityEngine.Object.Destroy(m.Copy);
                }
            }
            merged.Clear();
            foreach (Material m in made)
            {
                if (m != null)
                {
                    UnityEngine.Object.Destroy(m);
                }
            }
            made.Clear();
            scene = null;
        }
    }
}

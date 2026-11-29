using System;
using System.Collections.Generic;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class Ghosts
    {
        internal static readonly Dictionary<Renderer, bool> Hidden = new Dictionary<Renderer, bool>();

        internal static GameObject Make(GameObject template, string name, bool inactive = false)
        {
            Transform src = template.transform;
            GameObject root = new GameObject(name);
            UnityEngine.Object.DontDestroyOnLoad(root);
            root.hideFlags = HideFlags.DontSave;
            foreach (Renderer r in template.GetComponentsInChildren<Renderer>(inactive))
            {
                bool was;
                bool on = Hidden.TryGetValue(r, out was) ? was : r.enabled;
                if (!on || (!inactive && !r.gameObject.activeInHierarchy) || (inactive && !r.gameObject.activeSelf) || Inside(r.transform, src))
                {
                    continue;
                }
                Mesh mesh = null;
                MeshRenderer mr = r as MeshRenderer;
                SkinnedMeshRenderer sr = r as SkinnedMeshRenderer;
                if (mr != null)
                {
                    MeshFilter mf = r.GetComponent<MeshFilter>();
                    mesh = Unbatched.Batched(r) ? Unbatched.Original(r, src, template.name) : mf == null ? null : mf.sharedMesh;
                }
                else if (sr != null)
                {
                    mesh = sr.sharedMesh;
                }
                if (mesh == null)
                {
                    continue;
                }
                GameObject piece = new GameObject(r.name);
                piece.layer = r.gameObject.layer;
                piece.transform.SetParent(root.transform, false);
                Transform t = r.transform;
                piece.transform.localPosition = src.InverseTransformPoint(t.position);
                piece.transform.localRotation = Quaternion.Inverse(src.rotation) * t.rotation;
                Vector3 a = t.lossyScale;
                Vector3 b = src.lossyScale;
                piece.transform.localScale = new Vector3(Div(a.x, b.x), Div(a.y, b.y), Div(a.z, b.z));
                piece.AddComponent<MeshFilter>().sharedMesh = mesh;
                MeshRenderer copy = piece.AddComponent<MeshRenderer>();
                copy.sharedMaterials = r.sharedMaterials;
            }
            root.transform.localScale = src.lossyScale;
            return root;
        }

        internal static string Describe(GameObject go)
        {
            System.Text.StringBuilder sb = new System.Text.StringBuilder();
            foreach (Renderer r in go.GetComponentsInChildren<Renderer>(true))
            {
                MeshFilter mf = r.GetComponent<MeshFilter>();
                Mesh mesh = mf == null ? null : mf.sharedMesh;
                sb.Append("\n    ").Append(r.name).Append(' ').Append(r.GetType().Name)
                    .Append(r.enabled ? " on" : " off").Append(r.gameObject.activeInHierarchy ? "" : " inactive")
                    .Append(" mesh=").Append(mesh == null ? "-" : mesh.name + " v" + mesh.vertexCount + " sub" + mesh.subMeshCount + (mesh.isReadable ? " readable" : "") + " bounds " + mesh.bounds.center + " " + mesh.bounds.size)
                    .Append(" mats=").Append(r.sharedMaterials.Length).Append(Unbatched.Info(r)).Append(" layer ").Append(r.gameObject.layer)
                    .Append(" at ").Append(r.transform.position);
            }
            return sb.ToString();
        }

        internal static List<Material> Tint(GameObject ghost, Color tint)
        {
            List<Material> made = new List<Material>();
            foreach (Renderer r in ghost.GetComponentsInChildren<Renderer>(true))
            {
                r.sharedMaterials = Tinted(r.sharedMaterials, tint, made);
            }
            return made;
        }

        private static Material[] Tinted(Material[] source, Color tint, List<Material> made)
        {
            Material[] mats = (Material[])source.Clone();
            for (int i = 0; i < mats.Length; i++)
            {
                if (mats[i] == null)
                {
                    continue;
                }
                Material m = new Material(mats[i]);
                m.hideFlags = HideFlags.HideAndDontSave;
                foreach (string prop in new[] { "_Color", "_TintColor", "_MainColor", "_BaseColor" })
                {
                    if (m.HasProperty(prop))
                    {
                        Color c = m.GetColor(prop);
                        m.SetColor(prop, new Color(c.r * tint.r, c.g * tint.g, c.b * tint.b, c.a));
                    }
                }
                mats[i] = m;
                made.Add(m);
            }
            return mats;
        }

        internal static void SetLayer(GameObject go, int layer)
        {
            foreach (Transform t in go.GetComponentsInChildren<Transform>(true))
            {
                t.gameObject.layer = layer;
            }
        }

        private static float Div(float a, float b)
        {
            return Math.Abs(b) < 1e-6f ? a : a / b;
        }

        private static bool Inside(Transform t, Transform root)
        {
            for (Transform p = t; p != null && p != root; p = p.parent)
            {
                if (KitchenScan.Nested(p))
                {
                    return true;
                }
            }
            return false;
        }

        internal static void Hide(GameObject go, Dictionary<Renderer, bool> hidden)
        {
            foreach (Renderer r in go.GetComponentsInChildren<Renderer>(true))
            {
                if (Inside(r.transform, go.transform))
                {
                    continue;
                }
                if (!hidden.ContainsKey(r))
                {
                    hidden.Add(r, r.enabled);
                }
                r.enabled = false;
            }
        }

        internal static void Restore(Dictionary<Renderer, bool> hidden)
        {
            foreach (KeyValuePair<Renderer, bool> kv in hidden)
            {
                if (kv.Key != null)
                {
                    kv.Key.enabled = kv.Value;
                }
            }
            hidden.Clear();
        }

        internal static GameObject Marker(string name, Texture icon, Vector3 cell)
        {
            GameObject root = new GameObject(name);
            float w = Math.Max(0.4f, Math.Min(Math.Abs(cell.x), Math.Abs(cell.z)) * 0.92f);
            Shader shader = Shader.Find("Sprites/Default") ?? Shader.Find("UI/Default");
            GameObject block = GameObject.CreatePrimitive(PrimitiveType.Cube);
            UnityEngine.Object.DestroyImmediate(block.GetComponent<Collider>());
            block.name = "block";
            block.transform.SetParent(root.transform, false);
            block.transform.localScale = new Vector3(w, w * 0.9f, w);
            block.transform.localPosition = new Vector3(0f, w * 0.45f, 0f);
            Material body = new Material(shader);
            body.hideFlags = HideFlags.HideAndDontSave;
            body.color = new Color(0.93f, 0.62f, 0.32f, 1f);
            block.GetComponent<Renderer>().sharedMaterial = body;
            if (icon != null)
            {
                GameObject face = GameObject.CreatePrimitive(PrimitiveType.Quad);
                UnityEngine.Object.DestroyImmediate(face.GetComponent<Collider>());
                face.name = "icon";
                face.transform.SetParent(root.transform, false);
                face.transform.localPosition = new Vector3(0f, w * 0.91f, 0f);
                face.transform.localRotation = Quaternion.Euler(90f, 0f, 0f);
                face.transform.localScale = new Vector3(w * 0.8f, w * 0.8f, 1f);
                Material top = new Material(shader);
                top.hideFlags = HideFlags.HideAndDontSave;
                top.mainTexture = icon;
                face.GetComponent<Renderer>().sharedMaterial = top;
            }
            return root;
        }

        internal static Material LineMaterial()
        {
            string[] names = { "Hidden/Internal-Colored", "Sprites/Default", "UI/Default", "Unlit/Color" };
            foreach (string n in names)
            {
                Shader s = Shader.Find(n);
                if (s != null)
                {
                    Material m = new Material(s);
                    m.hideFlags = HideFlags.HideAndDontSave;
                    if (m.HasProperty("_ZWrite"))
                    {
                        m.SetInt("_ZWrite", 0);
                    }
                    if (m.HasProperty("_Cull"))
                    {
                        m.SetInt("_Cull", 0);
                    }
                    if (m.HasProperty("_ZTest"))
                    {
                        m.SetInt("_ZTest", 8);
                    }
                    return m;
                }
            }
            return null;
        }
    }
}

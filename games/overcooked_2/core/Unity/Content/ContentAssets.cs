using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class ContentAssets
    {
        private static readonly Dictionary<string, Texture2D> textures = new Dictionary<string, Texture2D>(StringComparer.Ordinal);
        private static readonly Dictionary<string, Sprite> sprites = new Dictionary<string, Sprite>(StringComparer.Ordinal);
        private static readonly Dictionary<string, Mesh> meshes = new Dictionary<string, Mesh>(StringComparer.Ordinal);
        private static MethodInfo loadImage;
        private static bool loadImageLooked;

        internal static string PathOf(ContentItem item, string relative)
        {
            return relative == null || item.AddonDirectory == null ? null : Path.Combine(item.AddonDirectory, relative);
        }

        internal static Texture2D Texture(string path)
        {
            if (path == null)
            {
                return null;
            }
            Texture2D tex;
            if (textures.TryGetValue(path, out tex) && tex != null)
            {
                return tex;
            }
            tex = new Texture2D(2, 2, TextureFormat.RGBA32, true);
            tex.name = "Swofty " + Path.GetFileName(path);
            tex.hideFlags = HideFlags.DontUnloadUnusedAsset;
            LoadImage(tex, File.ReadAllBytes(path));
            tex.wrapMode = TextureWrapMode.Clamp;
            tex.filterMode = FilterMode.Bilinear;
            textures[path] = tex;
            return tex;
        }

        internal static Sprite Sprite(string path)
        {
            if (path == null)
            {
                return null;
            }
            Sprite s;
            if (sprites.TryGetValue(path, out s) && s != null)
            {
                return s;
            }
            Texture2D tex = Texture(path);
            s = UnityEngine.Sprite.Create(tex, new Rect(0f, 0f, tex.width, tex.height), new Vector2(0.5f, 0.5f), 100f);
            s.name = tex.name;
            s.hideFlags = HideFlags.DontUnloadUnusedAsset;
            sprites[path] = s;
            return s;
        }

        internal static Mesh Mesh(string path, float scale)
        {
            string key = path + "@" + scale.ToString("R", System.Globalization.CultureInfo.InvariantCulture);
            Mesh mesh;
            if (meshes.TryGetValue(key, out mesh) && mesh != null)
            {
                return mesh;
            }
            ObjMesh obj = ObjMesh.Parse(File.ReadAllText(path));
            mesh = new Mesh();
            mesh.name = "Swofty " + Path.GetFileNameWithoutExtension(path);
            mesh.hideFlags = HideFlags.DontUnloadUnusedAsset;
            int n = obj.VertexCount;
            Vector3[] v = new Vector3[n];
            Vector3[] normals = new Vector3[n];
            Vector2[] uv = new Vector2[n];
            for (int i = 0; i < n; i++)
            {
                v[i] = new Vector3(-obj.Positions[i * 3] * scale, obj.Positions[i * 3 + 1] * scale, obj.Positions[i * 3 + 2] * scale);
                normals[i] = new Vector3(-obj.Normals[i * 3], obj.Normals[i * 3 + 1], obj.Normals[i * 3 + 2]);
                uv[i] = new Vector2(obj.Uvs[i * 2], obj.Uvs[i * 2 + 1]);
            }
            int[] tris = obj.Triangles.ToArray();
            for (int i = 0; i < tris.Length; i += 3)
            {
                int t = tris[i + 1];
                tris[i + 1] = tris[i + 2];
                tris[i + 2] = t;
            }
            mesh.vertices = v;
            mesh.uv = uv;
            mesh.triangles = tris;
            if (obj.HasNormals)
            {
                mesh.normals = normals;
            }
            else
            {
                mesh.RecalculateNormals();
            }
            mesh.RecalculateBounds();
            meshes[key] = mesh;
            return mesh;
        }

        internal static Color Colour(string hex, Color fallback)
        {
            if (hex == null || hex.Length != 7)
            {
                return fallback;
            }
            int rgb = Convert.ToInt32(hex.Substring(1), 16);
            return new Color(((rgb >> 16) & 255) / 255f, ((rgb >> 8) & 255) / 255f, (rgb & 255) / 255f, 1f);
        }

        internal static Material Material(Material template, Texture2D tex, string tint)
        {
            Material m = new Material(template ?? DefaultTemplate ?? new Material(FallbackShader()));
            m.name = "Swofty " + (tex != null ? tex.name : "tint " + tint);
            m.hideFlags = HideFlags.DontUnloadUnusedAsset;
            Texture2D use = tex == null ? (template == null || tint != null ? Tinted(null, tint ?? "#ffffff") : null) : (tint == null ? tex : Tinted(tex, tint));
            if (use != null)
            {
                foreach (string p in TextureProperties)
                {
                    if (m.HasProperty(p))
                    {
                        m.SetTexture(p, use);
                    }
                }
                if (m.HasProperty("_BumpMap"))
                {
                    m.SetTexture("_BumpMap", null);
                }
            }
            if (m.HasProperty("_Color"))
            {
                m.color = Color.white;
            }
            return m;
        }

        private static readonly string[] TextureProperties = { "_MainTex", "_DiffuseMap" };

        private static readonly Dictionary<string, Texture2D> tinted = new Dictionary<string, Texture2D>(StringComparer.Ordinal);

        internal static Texture2D Tinted(Texture2D tex, string tint)
        {
            string key = (tex == null ? "solid" : tex.GetInstanceID().ToString()) + tint;
            Texture2D t;
            if (tinted.TryGetValue(key, out t) && t != null)
            {
                return t;
            }
            Color32 c = Colour(tint, Color.white);
            Color32[] pixels;
            if (tex == null)
            {
                t = new Texture2D(4, 4, TextureFormat.RGBA32, false);
                pixels = new Color32[16];
                for (int i = 0; i < pixels.Length; i++)
                {
                    pixels[i] = c;
                }
            }
            else
            {
                t = new Texture2D(tex.width, tex.height, TextureFormat.RGBA32, true);
                t.wrapMode = tex.wrapMode;
                t.filterMode = tex.filterMode;
                pixels = tex.GetPixels32();
                for (int i = 0; i < pixels.Length; i++)
                {
                    Color32 p = pixels[i];
                    pixels[i] = new Color32((byte)(p.r * c.r / 255), (byte)(p.g * c.g / 255), (byte)(p.b * c.b / 255), p.a);
                }
            }
            t.SetPixels32(pixels);
            t.Apply(true);
            t.name = (tex == null ? "Swofty solid " : tex.name + " ") + tint;
            t.hideFlags = HideFlags.DontUnloadUnusedAsset;
            tinted[key] = t;
            return t;
        }

        internal static void ReplaceModel(GameObject root, Mesh mesh, Material material)
        {
            Renderer[] renderers = root.GetComponentsInChildren<Renderer>(true);
            Renderer keep = null;
            foreach (Renderer r in renderers)
            {
                if (r is MeshRenderer && keep == null)
                {
                    keep = r;
                }
            }
            foreach (Renderer r in renderers)
            {
                if (r != keep && !(r is ParticleSystemRenderer))
                {
                    Blank(r);
                }
            }
            GameObject holder = new GameObject("Swofty model");
            holder.layer = keep != null ? keep.gameObject.layer : root.layer;
            holder.transform.SetParent(root.transform, false);
            Vector3 s = root.transform.lossyScale;
            holder.transform.localScale = new Vector3(Inverse(s.x), Inverse(s.y), Inverse(s.z));
            holder.transform.localPosition = new Vector3(0f, RestLift * Inverse(s.y), 0f);
            if (keep != null)
            {
                Blank(keep);
            }
            holder.AddComponent<MeshFilter>().sharedMesh = mesh;
            MeshRenderer mr = holder.AddComponent<MeshRenderer>();
            mr.sharedMaterial = material;
        }

        private const float RestLift = 0.04f;

        private static float Inverse(float v)
        {
            return Mathf.Abs(v) < 1e-5f ? 1f : 1f / v;
        }

        private static void Blank(Renderer r)
        {
            r.enabled = false;
            SkinnedMeshRenderer skinned = r as SkinnedMeshRenderer;
            if (skinned != null)
            {
                skinned.sharedMesh = null;
                return;
            }
            MeshFilter filter = r.GetComponent<MeshFilter>();
            if (filter != null)
            {
                filter.sharedMesh = null;
            }
        }

        internal static Material DefaultTemplate;

        private static Shader clearShader;

        internal static Material Clear(Texture2D tex, string tint, float alpha)
        {
            if (clearShader == null)
            {
                foreach (string name in new[] { "Sprites/Default", "UI/Default", "Unlit/Transparent", "Particles/Alpha Blended" })
                {
                    clearShader = Shader.Find(name);
                    if (clearShader != null)
                    {
                        ContentRuntime.Log.Info("content: clear materials use " + name);
                        break;
                    }
                }
                if (clearShader == null)
                {
                    throw new InvalidOperationException("the game has no transparent shader");
                }
            }
            Material m = new Material(clearShader);
            m.name = "Swofty clear " + (tex != null ? tex.name : tint ?? "white");
            m.hideFlags = HideFlags.DontUnloadUnusedAsset;
            m.mainTexture = tex != null ? tex : Texture2D.whiteTexture;
            Color c = Colour(tint ?? "#ffffff", Color.white);
            c.a = alpha;
            m.color = c;
            m.renderQueue = 3000;
            return m;
        }

        private static Shader FallbackShader()
        {
            foreach (string name in new[] { "Standard", "Legacy Shaders/Diffuse", "Diffuse", "Unlit/Texture", "Sprites/Default" })
            {
                Shader s = Shader.Find(name);
                if (s != null)
                {
                    return s;
                }
            }
            throw new InvalidOperationException("no shader to draw addon models with: open a kitchen first");
        }

        internal static Material FirstMaterial(GameObject root)
        {
            foreach (Renderer r in root.GetComponentsInChildren<Renderer>(true))
            {
                if (r.sharedMaterial != null)
                {
                    return r.sharedMaterial;
                }
            }
            return null;
        }

        internal static void Tint(GameObject root, string hex)
        {
            if (hex == null)
            {
                return;
            }
            Color c = Colour(hex, Color.white);
            foreach (Renderer r in root.GetComponentsInChildren<Renderer>(true))
            {
                Material[] mats = r.sharedMaterials;
                for (int i = 0; i < mats.Length; i++)
                {
                    if (mats[i] == null)
                    {
                        continue;
                    }
                    Material m = new Material(mats[i]);
                    m.hideFlags = HideFlags.DontUnloadUnusedAsset;
                    if (m.HasProperty("_Color"))
                    {
                        m.color = c;
                    }
                    mats[i] = m;
                }
                r.sharedMaterials = mats;
            }
        }

        private static void LoadImage(Texture2D tex, byte[] png)
        {
            if (!loadImageLooked)
            {
                loadImageLooked = true;
                Type conv = R.T("UnityEngine.ImageConversion");
                loadImage = conv == null ? null : conv.GetMethod("LoadImage", BindingFlags.Public | BindingFlags.Static, null, new[] { typeof(Texture2D), typeof(byte[]) }, null);
                if (loadImage == null)
                {
                    loadImage = typeof(Texture2D).GetMethod("LoadImage", BindingFlags.Public | BindingFlags.Instance, null, new[] { typeof(byte[]) }, null);
                }
            }
            if (loadImage == null)
            {
                throw new MissingMethodException("Texture2D", "LoadImage");
            }
            if (loadImage.IsStatic)
            {
                loadImage.Invoke(null, new object[] { tex, png });
            }
            else
            {
                loadImage.Invoke(tex, new object[] { png });
            }
        }
    }
}

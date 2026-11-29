using System;
using System.Collections.Generic;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal sealed class EditorIcon
    {
        internal Texture Texture;
        internal Rect Uv = new Rect(0f, 0f, 1f, 1f);

        internal static EditorIcon Of(Sprite sprite)
        {
            if (sprite == null || sprite.texture == null)
            {
                return null;
            }
            Rect r = sprite.textureRect;
            Texture2D t = sprite.texture;
            EditorIcon icon = new EditorIcon();
            icon.Texture = t;
            icon.Uv = new Rect(r.x / t.width, r.y / t.height, r.width / t.width, r.height / t.height);
            return icon;
        }

        internal void Draw(Rect rect)
        {
            if (Texture == null)
            {
                return;
            }
            float aspect = Uv.width * Texture.width / Math.Max(1f, Uv.height * Texture.height);
            Rect fit = rect;
            if (aspect > rect.width / rect.height)
            {
                fit.height = rect.width / aspect;
                fit.y += (rect.height - fit.height) / 2f;
            }
            else
            {
                fit.width = rect.height * aspect;
                fit.x += (rect.width - fit.width) / 2f;
            }
            GUI.DrawTextureWithTexCoords(fit, Texture, Uv, true);
        }
    }

    internal static class EditorIcons
    {
        private const int IconLayer = 31;
        private static readonly List<RenderTexture> made = new List<RenderTexture>();

        internal static EditorIcon Render(GameObject template, int size)
        {
            GameObject ghost = null;
            GameObject camGo = null;
            GameObject lightGo = null;
            try
            {
                ghost = Ghosts.Make(template, "Swofty icon");
                Ghosts.SetLayer(ghost, IconLayer);
                ghost.transform.position = new Vector3(0f, -3000f, 0f);
                ghost.transform.rotation = Quaternion.Inverse(Quaternion.Euler(0f, template.transform.eulerAngles.y, 0f)) * template.transform.rotation * Quaternion.identity;
                Renderer[] renderers = ghost.GetComponentsInChildren<Renderer>();
                if (renderers.Length == 0)
                {
                    return null;
                }
                Bounds b = renderers[0].bounds;
                foreach (Renderer r in renderers)
                {
                    b.Encapsulate(r.bounds);
                }
                camGo = new GameObject("Swofty icon camera");
                camGo.hideFlags = HideFlags.HideAndDontSave;
                Camera cam = camGo.AddComponent<Camera>();
                cam.enabled = false;
                cam.cullingMask = 1 << IconLayer;
                cam.clearFlags = CameraClearFlags.SolidColor;
                cam.backgroundColor = new Color(0f, 0f, 0f, 0f);
                cam.fieldOfView = 22f;
                float radius = Math.Max(0.2f, b.extents.magnitude);
                Vector3 dir = Quaternion.Euler(35f, 0f, 0f) * Vector3.back;
                float distance = radius / Mathf.Sin(cam.fieldOfView * 0.5f * Mathf.Deg2Rad) * 1.05f;
                cam.transform.position = b.center + dir * distance;
                cam.transform.LookAt(b.center);
                cam.nearClipPlane = Math.Max(0.01f, distance - radius * 2f);
                cam.farClipPlane = distance + radius * 2f;
                lightGo = new GameObject("Swofty icon light");
                lightGo.hideFlags = HideFlags.HideAndDontSave;
                Light light = lightGo.AddComponent<Light>();
                light.type = LightType.Directional;
                light.cullingMask = 1 << IconLayer;
                light.intensity = 1.0f;
                light.color = new Color(1f, 0.97f, 0.9f);
                lightGo.transform.rotation = Quaternion.Euler(50f, -35f, 0f);
                RenderTexture rt = new RenderTexture(size, size, 16, RenderTextureFormat.ARGB32);
                rt.hideFlags = HideFlags.HideAndDontSave;
                rt.antiAliasing = 4;
                cam.targetTexture = rt;
                cam.Render();
                cam.targetTexture = null;
                made.Add(rt);
                EditorIcon icon = new EditorIcon();
                icon.Texture = rt;
                return icon;
            }
            catch (Exception e)
            {
                CoreHost.Instance.Log.Warn("level editor: no icon for " + template.name + ": " + e.Message);
                return null;
            }
            finally
            {
                if (ghost != null)
                {
                    UnityEngine.Object.DestroyImmediate(ghost);
                }
                if (camGo != null)
                {
                    UnityEngine.Object.DestroyImmediate(camGo);
                }
                if (lightGo != null)
                {
                    UnityEngine.Object.DestroyImmediate(lightGo);
                }
            }
        }

        internal static void Release()
        {
            foreach (RenderTexture rt in made)
            {
                if (rt != null)
                {
                    rt.Release();
                    UnityEngine.Object.Destroy(rt);
                }
            }
            made.Clear();
        }
    }
}

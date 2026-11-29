using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace HauntedLarder
{
    internal sealed class Darkness
    {
        internal struct Light
        {
            internal Vector3 Position;
            internal float Radius;

            internal Light(Vector3 position, float radius)
            {
                Position = position;
                Radius = radius;
            }
        }

        private const int Cols = 64;
        private const int Rows = 36;

        internal float Amount;
        internal readonly List<Light> Lights = new List<Light>();
        private readonly Material material;
        private readonly float[] alpha = new float[(Cols + 1) * (Rows + 1)];
        private readonly List<Vector3> screen = new List<Vector3>();
        private readonly Camera.CameraCallback hook;
        private Camera target;

        internal Darkness()
        {
            Shader s = Shader.Find("Hidden/Internal-Colored");
            material = new Material(s);
            material.hideFlags = HideFlags.HideAndDontSave;
            material.SetInt("_SrcBlend", (int)UnityEngine.Rendering.BlendMode.SrcAlpha);
            material.SetInt("_DstBlend", (int)UnityEngine.Rendering.BlendMode.OneMinusSrcAlpha);
            material.SetInt("_Cull", 0);
            material.SetInt("_ZWrite", 0);
            material.SetInt("_ZTest", 8);
            hook = OnPostRender;
            Camera.onPostRender += hook;
        }

        internal void Dispose()
        {
            Camera.onPostRender -= hook;
            Object.Destroy(material);
        }

        private void OnPostRender(Camera cam)
        {
            if (Amount <= 0.005f || !Kitchen.Active)
            {
                return;
            }
            if (target == null || !target.isActiveAndEnabled)
            {
                target = Kitchen.Camera;
            }
            if (cam != target)
            {
                return;
            }
            screen.Clear();
            foreach (Light l in Lights)
            {
                Vector3 c = cam.WorldToScreenPoint(l.Position);
                if (c.z <= 0f)
                {
                    continue;
                }
                Vector3 edge = cam.WorldToScreenPoint(l.Position + cam.transform.right * l.Radius);
                screen.Add(new Vector3(c.x, c.y, Mathf.Max(8f, Vector2.Distance(c, edge))));
            }
            float w = cam.pixelWidth;
            float h = cam.pixelHeight;
            for (int y = 0; y <= Rows; y++)
            {
                for (int x = 0; x <= Cols; x++)
                {
                    float px = cam.pixelRect.x + w * x / Cols;
                    float py = cam.pixelRect.y + h * y / Rows;
                    float shade = 1f;
                    foreach (Vector3 l in screen)
                    {
                        float d = Vector2.Distance(new Vector2(px, py), new Vector2(l.x, l.y)) / l.z;
                        float f = Mathf.Clamp01((d - 0.35f) / 0.65f);
                        shade = Mathf.Min(shade, f * f * (3f - 2f * f));
                    }
                    alpha[y * (Cols + 1) + x] = Amount * shade;
                }
            }
            GL.PushMatrix();
            material.SetPass(0);
            GL.LoadPixelMatrix(0f, Screen.width, 0f, Screen.height);
            GL.Begin(GL.QUADS);
            for (int y = 0; y < Rows; y++)
            {
                for (int x = 0; x < Cols; x++)
                {
                    Vertex(cam, x, y);
                    Vertex(cam, x, y + 1);
                    Vertex(cam, x + 1, y + 1);
                    Vertex(cam, x + 1, y);
                }
            }
            GL.End();
            GL.PopMatrix();
        }

        private void Vertex(Camera cam, int x, int y)
        {
            GL.Color(new Color(0.03f, 0.01f, 0.07f, alpha[y * (Cols + 1) + x]));
            GL.Vertex3(cam.pixelRect.x + cam.pixelWidth * x / (float)Cols, cam.pixelRect.y + cam.pixelHeight * y / (float)Rows, 0f);
        }
    }
}

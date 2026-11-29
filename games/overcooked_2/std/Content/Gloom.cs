using System;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.Rendering;

namespace Swofty.Overcooked2.Content
{
    /// <summary>
    /// Darkness drawn over the kitchen camera's picture, for a cellar, a dungeon or a power cut. The room (<see cref="Room"/>)
    /// gets <see cref="Amount"/> of the shade and everything beyond it <see cref="Outside"/>, and each <see cref="GloomLight"/>
    /// opens a soft pool in it and can tint the pool warm. Lights follow a transform or stay put; change their radius and
    /// strength every frame for a flicker. It draws on this machine only and changes nothing in the game, so it is safe
    /// online. Dispose it when the level ends.
    /// </summary>
    public sealed class Gloom : IDisposable
    {
        internal const int Cols = 64;
        internal const int Rows = 36;

        private readonly List<GloomLight> lights = new List<GloomLight>();
        private readonly float[] light = new float[(Cols + 1) * (Rows + 1)];
        private readonly float[] inside = new float[(Cols + 1) * (Rows + 1)];
        private readonly Color[] shades = new Color[(Cols + 1) * (Rows + 1)];
        private readonly Color[] warm = new Color[(Cols + 1) * (Rows + 1)];
        private readonly Vector2[] verts = new Vector2[(Cols + 1) * (Rows + 1)];
        private bool laid;
        private Rect laidRect;
        private Matrix4x4 laidView;
        private float laidFov;
        private Rect laidRoom;
        private float laidSoft;
        private bool laidHasRoom;
        private readonly Material shade;
        private readonly Material glow;
        private readonly Camera.CameraCallback hook;
        private Camera target;
        private Rect room;
        private float floor;
        private float soft = 1f;
        private bool hasRoom;
        private bool disposed;

        /// <summary>Starts a gloom of the given colour, with no darkness until <see cref="Amount"/> or <see cref="Outside"/> is set.</summary>
        public Gloom(Color colour)
        {
            Colour = colour;
            shade = Make(BlendMode.SrcAlpha, BlendMode.OneMinusSrcAlpha);
            glow = Make(BlendMode.One, BlendMode.One);
            hook = OnPostRender;
            Camera.onPostRender += hook;
        }

        /// <summary>The colour of the dark; its alpha is ignored.</summary>
        public Color Colour { get; set; }

        /// <summary>How dark the room is, 0 (clear) to 1 (the colour itself).</summary>
        public float Amount { get; set; }

        /// <summary>How dark everything beyond the room is, 0 to 1. Without a room, the whole picture is the room.</summary>
        public float Outside { get; set; }

        /// <summary>The pools of light.</summary>
        public IList<GloomLight> Lights
        {
            get { return lights.AsReadOnly(); }
        }

        /// <summary>
        /// Sets the room: the floor area <paramref name="area"/> covers, seen from the camera, fading to <see cref="Outside"/>
        /// over <paramref name="edge"/> metres. Walls and counters standing on it count as the room for as high as the
        /// camera sees their floor through them.
        /// </summary>
        public void Room(Bounds area, float edge = 1f)
        {
            room = new Rect(area.min.x, area.min.z, area.size.x, area.size.z);
            floor = area.min.y;
            soft = Mathf.Max(0.01f, edge);
            hasRoom = true;
        }

        /// <summary>Opens a pool of light at a fixed point.</summary>
        public GloomLight Light(Vector3 at, float radius, float strength = 1f)
        {
            GloomLight l = new GloomLight(null, at, radius, strength);
            lights.Add(l);
            return l;
        }

        /// <summary>Opens a pool of light that follows a transform, such as a chef or a torch.</summary>
        public GloomLight Light(Transform follow, float radius, float strength = 1f)
        {
            if (follow == null)
            {
                throw new ArgumentNullException("follow");
            }
            GloomLight l = new GloomLight(follow, follow.position, radius, strength);
            lights.Add(l);
            return l;
        }

        /// <summary>Closes a pool.</summary>
        public bool Remove(GloomLight light)
        {
            return lights.Remove(light);
        }

        /// <summary>Stops drawing.</summary>
        public void Dispose()
        {
            if (disposed)
            {
                return;
            }
            disposed = true;
            Camera.onPostRender -= hook;
            UnityEngine.Object.Destroy(shade);
            UnityEngine.Object.Destroy(glow);
        }

        internal static float Pool(float distance, float radius)
        {
            if (radius <= 0f)
            {
                return 0f;
            }
            float f = Clamp01((distance / radius - 0.35f) / 0.65f);
            return 1f - f * f * (3f - 2f * f);
        }

        internal static float Inside(float x, float z, float minX, float minZ, float maxX, float maxZ, float edge)
        {
            float dx = Math.Max(Math.Max(minX - x, x - maxX), 0f);
            float dz = Math.Max(Math.Max(minZ - z, z - maxZ), 0f);
            float d = (float)Math.Sqrt(dx * dx + dz * dz);
            return 1f - Clamp01(d / edge);
        }

        internal static float Darkness(float amount, float outside, float inside, float light)
        {
            float a = Clamp01(amount);
            float o = Clamp01(outside);
            float dark = o + (a - o) * Clamp01(inside);
            return dark * (1f - Clamp01(light));
        }

        private static float Clamp01(float v)
        {
            return v < 0f ? 0f : (v > 1f ? 1f : v);
        }

        private static Material Make(BlendMode src, BlendMode dst)
        {
            Material m = new Material(Shader.Find("Hidden/Internal-Colored"));
            m.hideFlags = HideFlags.HideAndDontSave;
            m.SetInt("_SrcBlend", (int)src);
            m.SetInt("_DstBlend", (int)dst);
            m.SetInt("_Cull", 0);
            m.SetInt("_ZWrite", 0);
            m.SetInt("_ZTest", (int)CompareFunction.Always);
            return m;
        }

        private void OnPostRender(Camera cam)
        {
            if (disposed || (Amount <= 0.005f && Outside <= 0.005f) || !Kitchen.Active)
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
            Rect px = cam.pixelRect;
            Layout(cam, px);
            int n = (Cols + 1) * (Rows + 1);
            for (int k = 0; k < n; k++)
            {
                light[k] = 0f;
                warm[k] = Color.clear;
            }
            bool anyWarm = false;
            float cellW = px.width / Cols;
            float cellH = px.height / Rows;
            foreach (GloomLight l in lights)
            {
                Vector3 at = l.Position;
                Vector3 c = cam.WorldToScreenPoint(at);
                if (c.z <= 0f || l.Radius <= 0f || l.Strength <= 0f)
                {
                    continue;
                }
                Vector3 edge = cam.WorldToScreenPoint(at + cam.transform.right * l.Radius);
                float r = Mathf.Max(8f, Vector2.Distance(c, edge));
                Color tint = l.Warmth;
                bool warmPool = tint.a > 0.001f;
                anyWarm |= warmPool;
                int x0 = Mathf.Max(0, Mathf.FloorToInt((c.x - r - px.x) / cellW));
                int x1 = Mathf.Min(Cols, Mathf.CeilToInt((c.x + r - px.x) / cellW));
                int y0 = Mathf.Max(0, Mathf.FloorToInt((c.y - r - px.y) / cellH));
                int y1 = Mathf.Min(Rows, Mathf.CeilToInt((c.y + r - px.y) / cellH));
                for (int y = y0; y <= y1; y++)
                {
                    float dy = px.y + y * cellH - c.y;
                    for (int x = x0; x <= x1; x++)
                    {
                        float dx = px.x + x * cellW - c.x;
                        float v = l.Strength * Pool(Mathf.Sqrt(dx * dx + dy * dy), r);
                        if (v <= 0f)
                        {
                            continue;
                        }
                        int k = y * (Cols + 1) + x;
                        if (v > light[k])
                        {
                            light[k] = v;
                        }
                        if (warmPool)
                        {
                            warm[k] += tint * (v * tint.a);
                        }
                    }
                }
            }
            for (int k = 0; k < n; k++)
            {
                shades[k] = new Color(Colour.r, Colour.g, Colour.b, Darkness(Amount, Outside, inside[k], light[k]));
                warm[k].a = 1f;
            }
            RenderTexture into = cam.targetTexture;
            GL.PushMatrix();
            GL.LoadPixelMatrix(0f, into != null ? into.width : Screen.width, 0f, into != null ? into.height : Screen.height);
            shade.SetPass(0);
            Quads(shades, true);
            if (anyWarm)
            {
                glow.SetPass(0);
                Quads(warm, false);
            }
            GL.PopMatrix();
        }

        private void Quads(Color[] colours, bool alpha)
        {
            GL.Begin(GL.QUADS);
            for (int y = 0; y < Rows; y++)
            {
                for (int x = 0; x < Cols; x++)
                {
                    int a = y * (Cols + 1) + x;
                    int b = a + Cols + 1;
                    if (Blank(colours[a], alpha) && Blank(colours[a + 1], alpha) && Blank(colours[b], alpha) && Blank(colours[b + 1], alpha))
                    {
                        continue;
                    }
                    Corner(colours, a);
                    Corner(colours, a + 1);
                    Corner(colours, b + 1);
                    Corner(colours, b);
                }
            }
            GL.End();
        }

        private void Corner(Color[] colours, int k)
        {
            GL.Color(colours[k]);
            GL.Vertex3(verts[k].x, verts[k].y, 0f);
        }

        private static bool Blank(Color c, bool alpha)
        {
            return alpha ? c.a < 0.004f : c.r + c.g + c.b < 0.004f;
        }

        private void Layout(Camera cam, Rect px)
        {
            Matrix4x4 view = cam.worldToCameraMatrix;
            if (laid && px == laidRect && view == laidView && cam.fieldOfView == laidFov && room == laidRoom && soft == laidSoft && hasRoom == laidHasRoom)
            {
                return;
            }
            laid = true;
            laidRect = px;
            laidView = view;
            laidFov = cam.fieldOfView;
            laidRoom = room;
            laidSoft = soft;
            laidHasRoom = hasRoom;
            Plane ground = new Plane(Vector3.up, new Vector3(0f, floor, 0f));
            for (int y = 0; y <= Rows; y++)
            {
                for (int x = 0; x <= Cols; x++)
                {
                    int k = y * (Cols + 1) + x;
                    Vector2 p = new Vector2(px.x + px.width * x / Cols, px.y + px.height * y / Rows);
                    verts[k] = p;
                    float hit;
                    Ray ray = cam.ScreenPointToRay(p);
                    if (!hasRoom)
                    {
                        inside[k] = 1f;
                    }
                    else if (ground.Raycast(ray, out hit))
                    {
                        Vector3 on = ray.GetPoint(hit);
                        inside[k] = Inside(on.x, on.z, room.xMin, room.yMin, room.xMax, room.yMax, soft);
                    }
                    else
                    {
                        inside[k] = 0f;
                    }
                }
            }
        }
    }

    /// <summary>A pool of light in a <see cref="Gloom"/>.</summary>
    public sealed class GloomLight
    {
        private Vector3 position;

        internal GloomLight(Transform follow, Vector3 at, float radius, float strength)
        {
            Follow = follow;
            position = at;
            Radius = radius;
            Strength = strength;
        }

        /// <summary>The transform the pool follows; null for a fixed pool.</summary>
        public Transform Follow { get; set; }

        /// <summary>Where the pool is: the followed transform's position, or the fixed point.</summary>
        public Vector3 Position
        {
            get { return Follow != null ? Follow.position : position; }
            set { position = value; }
        }

        /// <summary>The radius in metres, where the pool fades back into the dark.</summary>
        public float Radius { get; set; }

        /// <summary>How much of the dark it lifts, 0 to 1.</summary>
        public float Strength { get; set; }

        /// <summary>A colour added over the pool, strongest at its middle, with its alpha as the amount; clear for none.</summary>
        public Color Warmth { get; set; }
    }
}

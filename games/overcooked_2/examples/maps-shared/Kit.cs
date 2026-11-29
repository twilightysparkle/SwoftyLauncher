using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Text;
using HarmonyLib;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using UnityEngine.SceneManagement;
using Object = UnityEngine.Object;

namespace Swofty.Maps
{
    using ContentApi = Swofty.Overcooked2.Content.Content;

    internal static class G
    {
        private static readonly Dictionary<string, Type> types = new Dictionary<string, Type>();

        internal static Type T(string name)
        {
            Type t;
            if (!types.TryGetValue(name, out t))
            {
                t = AccessTools.TypeByName(name);
                types[name] = t;
            }
            return t;
        }

        internal static object Get(object o, string member)
        {
            if (o == null)
            {
                return null;
            }
            return Traverse.Create(o).Field(member).FieldExists()
                ? Traverse.Create(o).Field(member).GetValue()
                : Traverse.Create(o).Property(member).GetValue();
        }

        internal static void Set(object o, string field, object value)
        {
            Traverse.Create(o).Field(field).SetValue(value);
        }

        internal static object Call(object o, string method, params object[] args)
        {
            MethodInfo m = AccessTools.Method(o.GetType(), method);
            return m == null ? null : m.Invoke(o, args);
        }

        internal static object SCall(Type t, string method, params object[] args)
        {
            MethodInfo m = AccessTools.Method(t, method);
            return m == null ? null : m.Invoke(null, args);
        }

        internal static int Hash(string s)
        {
            unchecked
            {
                uint h = 2166136261;
                foreach (char c in s ?? string.Empty)
                {
                    h = (h ^ c) * 16777619;
                }
                return (int)(h & 0x7fffffff);
            }
        }
    }

    internal sealed class Rng
    {
        private uint state;

        internal Rng(int seed)
        {
            state = (uint)seed * 2654435761u + 0x9e3779b9u;
            if (state == 0)
            {
                state = 1;
            }
        }

        internal int Next(int max)
        {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            return (int)(state % (uint)max);
        }

        internal float Value()
        {
            return Next(100000) / 100000f;
        }
    }

    internal static class Stage
    {
        internal static List<GameObject> Stations()
        {
            return new List<GameObject>(Kitchen.Stations);
        }

        internal static List<Transform> Chefs()
        {
            List<Transform> list = new List<Transform>();
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef != null && chef.activeInHierarchy)
                {
                    list.Add(chef.transform);
                }
            }
            return list;
        }

        internal static Bounds StationBounds(IEnumerable<GameObject> stations)
        {
            Bounds b = new Bounds();
            bool first = true;
            foreach (GameObject s in stations)
            {
                if (first)
                {
                    b = new Bounds(s.transform.position, Vector3.zero);
                    first = false;
                }
                else
                {
                    b.Encapsulate(s.transform.position);
                }
            }
            return b;
        }
    }

    internal static class Glow
    {
        internal static GameObject Prop(string name, Mesh mesh, Material mat, Transform parent)
        {
            GameObject go = new GameObject(name);
            if (parent != null)
            {
                go.transform.SetParent(parent, false);
            }
            go.AddComponent<MeshFilter>().sharedMesh = mesh;
            MeshRenderer r = go.AddComponent<MeshRenderer>();
            r.sharedMaterial = mat;
            r.shadowCastingMode = UnityEngine.Rendering.ShadowCastingMode.Off;
            r.receiveShadows = false;
            return go;
        }
    }

    internal sealed class Banner
    {
        private readonly Texture2D plate;
        private Font font;
        private GUIStyle style;

        internal Banner(Texture2D plate)
        {
            this.plate = plate;
        }

        internal void Draw(string text, float alpha, Color ink)
        {
            if (alpha <= 0.01f || Event.current.type != EventType.Repaint)
            {
                return;
            }
            if (style == null)
            {
                foreach (Font f in Resources.FindObjectsOfTypeAll<Font>())
                {
                    if (f != null && f.name == "Header_Font")
                    {
                        font = f;
                    }
                }
                style = new GUIStyle();
                style.font = font;
                style.alignment = TextAnchor.MiddleCenter;
                style.fontStyle = font == null ? FontStyle.Bold : FontStyle.Normal;
            }
            float w = Mathf.Min(Screen.width * 0.5f, 900f);
            float h = w / 4f;
            float pop = Mathf.Clamp01(alpha * 1.4f);
            Rect r = new Rect((Screen.width - w * pop) / 2f, Screen.height * 0.13f, w * pop, h * pop);
            Color old = GUI.color;
            GUI.color = new Color(1f, 1f, 1f, alpha);
            if (plate != null)
            {
                GUI.DrawTexture(r, plate, ScaleMode.StretchToFill, true);
            }
            style.fontSize = Mathf.RoundToInt(h * 0.36f * pop);
            style.normal.textColor = new Color(0f, 0f, 0f, 0.55f * alpha);
            GUI.Label(new Rect(r.x + 3, r.y + 4, r.width, r.height), text, style);
            style.normal.textColor = new Color(ink.r, ink.g, ink.b, alpha);
            GUI.Label(r, text, style);
            GUI.color = old;
        }
    }

    internal static class Ease
    {
        internal static float Clamp01(float t)
        {
            return t < 0f ? 0f : (t > 1f ? 1f : t);
        }

        internal static float InOut(float t)
        {
            t = Clamp01(t);
            return t * t * (3f - 2f * t);
        }
    }

    internal static class Describe
    {
        internal static string Survey()
        {
            StringBuilder sb = new StringBuilder();
            IList<GameObject> all = Kitchen.Stations;
            Vector3 size = Kitchen.CellSize;
            sb.Append(all.Count).Append(" stations, cell ").Append(size.x.ToString("0.00")).Append('x').Append(size.z.ToString("0.00")).Append(':');
            sb.Append(" cameras");
            foreach (Camera c in Camera.allCameras)
            {
                sb.Append(' ').Append(c.name).Append("(d").Append(c.depth).Append(c.targetTexture != null ? ",rt" : string.Empty).Append(c.orthographic ? ",ortho" : string.Empty).Append(",m").Append(c.cullingMask).Append(')');
            }
            Camera pick = Kitchen.Camera;
            sb.Append(" pick ").Append(pick == null ? "none" : pick.name).Append(';');
            Type spawner = G.T("PickupItemSpawner");
            foreach (GameObject go in all)
            {
                sb.Append(' ').Append(go.name);
                Component sp = spawner == null ? null : go.GetComponent(spawner);
                GameObject item = sp == null ? null : G.Get(sp, "m_itemPrefab") as GameObject;
                if (item != null)
                {
                    sb.Append('[').Append(item.name).Append(']');
                }
                sb.Append('@').Append(Kitchen.CellOfStation(go)).Append('r').Append(Mathf.RoundToInt(go.transform.eulerAngles.y)).Append(Kitchen.Movable(go) ? string.Empty : "*");
            }
            return sb.ToString();
        }

        internal static string Cells(IEnumerable<GameObject> list)
        {
            StringBuilder sb = new StringBuilder();
            foreach (GameObject go in list)
            {
                if (sb.Length > 0)
                {
                    sb.Append(", ");
                }
                sb.Append(go.name).Append('@').Append(Kitchen.CellOfStation(go));
            }
            return sb.ToString();
        }
    }
}

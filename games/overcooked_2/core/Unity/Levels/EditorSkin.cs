using System;
using System.Collections.Generic;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal sealed class EditorSkin
    {
        internal static readonly Color Paper = new Color32(250, 241, 219, 250);
        internal static readonly Color PaperDark = new Color32(234, 219, 186, 255);
        internal static readonly Color PaperEdge = new Color32(170, 128, 84, 255);
        internal static readonly Color Ink = new Color32(62, 41, 27, 255);
        internal static readonly Color InkSoft = new Color32(122, 94, 70, 255);
        internal static readonly Color Orange = new Color32(236, 118, 52, 255);
        internal static readonly Color OrangeDark = new Color32(186, 78, 30, 255);
        internal static readonly Color Red = new Color32(204, 58, 44, 255);
        internal static readonly Color Green = new Color32(76, 150, 64, 255);
        internal static readonly Color Amber = new Color32(222, 156, 34, 255);
        internal static readonly Color Board = new Color32(38, 44, 41, 238);
        internal static readonly Color Cream = new Color32(255, 248, 230, 255);

        internal Font Font;
        internal Font Header;
        internal GUIStyle Panel;
        internal GUIStyle Bar;
        internal GUIStyle Title;
        internal GUIStyle Heading;
        internal GUIStyle Label;
        internal GUIStyle LabelBold;
        internal GUIStyle LabelAccent;
        internal GUIStyle Small;
        internal GUIStyle SmallCenter;
        internal GUIStyle Button;
        internal GUIStyle Soft;
        internal GUIStyle Selected;
        internal GUIStyle Chip;
        internal GUIStyle ChipOn;
        internal GUIStyle Tile;
        internal GUIStyle TileOn;
        internal GUIStyle KeyCap;
        internal GUIStyle KeyCapLight;
        internal GUIStyle Field;
        internal GUIStyle BarText;
        internal GUIStyle BarStrong;
        internal GUIStyle Tag;
        internal GUIStyle Toast;
        internal GUIStyle ToastBad;
        internal GUIStyle Problem;
        internal GUIStyle Warning;
        internal GUIStyle Good;
        internal GUIStyle Modal;
        internal GUIStyle Card;
        internal GUIStyle CardOn;
        internal GUIStyle Big;
        internal GUIStyle CardTitle;
        internal GUIStyle TileText;
        internal GUIStyle FieldLine;
        internal GUIStyle Tip;
        internal GUIStyle Placeholder;
        internal GUIStyle Danger;
        internal Texture2D White;
        internal Texture2D Shade;

        internal static EditorSkin Build()
        {
            EditorSkin s = new EditorSkin();
            s.Font = Named("Body_Font") ?? GameFont();
            s.Header = Named("Header_Font") ?? s.Font;
            if (s.Font != null)
            {
                CoreHost.Instance.Log.Info("level editor: fonts " + s.Font.name + ", " + (s.Header == null ? "none" : s.Header.name));
            }
            s.White = Solid(Color.white);
            s.Shade = Solid(new Color(0.08f, 0.06f, 0.05f, 0.62f));
            s.Panel = Box(Rounded(Paper, PaperEdge, 14, 3), 14, 18);
            s.Modal = Box(Rounded(Paper, PaperEdge, 18, 4), 18, 28);
            s.Bar = Box(Rounded(Board, new Color32(18, 20, 19, 255), 12, 2), 12, 10);
            s.Title = Text(30, Ink, FontStyle.Bold, s.Header);
            s.Big = Text(40, Ink, FontStyle.Bold, s.Header);
            s.Heading = Text(19, OrangeDark, FontStyle.Bold, s.Header);
            s.Heading.margin = new RectOffset(0, 0, 10, 4);
            s.Label = Text(18, Ink, FontStyle.Normal, s.Font);
            s.Label.wordWrap = true;
            s.LabelBold = Text(19, Ink, FontStyle.Bold, s.Font);
            s.LabelBold.wordWrap = true;
            s.LabelAccent = Text(19, OrangeDark, FontStyle.Bold, s.Font);
            s.Small = Text(15, InkSoft, FontStyle.Normal, s.Font);
            s.Small.wordWrap = true;
            s.SmallCenter = Text(14, Ink, FontStyle.Normal, s.Font);
            s.SmallCenter.alignment = TextAnchor.UpperCenter;
            s.SmallCenter.wordWrap = true;
            s.Button = Btn(Rounded(Orange, OrangeDark, 10, 3), Rounded(new Color32(248, 138, 72, 255), OrangeDark, 10, 3), Color.white, s.Font, 18);
            s.Soft = Btn(Rounded(PaperDark, PaperEdge, 10, 2), Rounded(new Color32(242, 228, 198, 255), PaperEdge, 10, 2), Ink, s.Font, 17);
            s.Selected = Btn(Rounded(Ink, Ink, 10, 2), Rounded(Ink, Ink, 10, 2), new Color32(255, 214, 120, 255), s.Font, 17);
            s.Chip = Btn(Rounded(PaperDark, PaperEdge, 14, 2), Rounded(new Color32(242, 228, 198, 255), PaperEdge, 14, 2), Ink, s.Font, 15);
            s.Chip.padding = new RectOffset(10, 10, 5, 5);
            s.ChipOn = Btn(Rounded(Orange, OrangeDark, 14, 2), Rounded(Orange, OrangeDark, 14, 2), Color.white, s.Font, 15);
            s.ChipOn.padding = s.Chip.padding;
            s.Tile = Btn(Rounded(Cream, PaperEdge, 10, 2), Rounded(new Color32(255, 239, 205, 255), Orange, 10, 2), Ink, s.Font, 14);
            s.TileOn = Btn(Rounded(new Color32(255, 229, 190, 255), Orange, 10, 4), Rounded(new Color32(255, 229, 190, 255), Orange, 10, 4), Ink, s.Font, 14);
            s.KeyCap = Btn(Rounded(Ink, new Color32(30, 20, 14, 255), 6, 2), Rounded(Ink, new Color32(30, 20, 14, 255), 6, 2), Cream, s.Font, 14);
            s.KeyCap.padding = new RectOffset(7, 7, 3, 3);
            s.KeyCap.margin = new RectOffset(0, 4, 2, 2);
            s.KeyCapLight = Btn(Rounded(new Color32(255, 248, 230, 230), new Color32(255, 255, 255, 255), 6, 1), Rounded(Cream, Cream, 6, 1), Ink, s.Font, 13);
            s.KeyCapLight.padding = new RectOffset(6, 6, 2, 2);
            s.KeyCapLight.margin = new RectOffset(0, 4, 1, 1);
            foreach (GUIStyle cap in new[] { s.KeyCap, s.KeyCapLight, s.Chip })
            {
                cap.wordWrap = false;
                cap.clipping = TextClipping.Overflow;
            }
            s.Field = Box(Rounded(Color.white, PaperEdge, 8, 2), 8, 10);
            s.Field.font = s.Font;
            s.Field.fontSize = 18;
            s.Field.normal.textColor = Ink;
            s.Field.focused.background = Rounded(Color.white, Orange, 8, 3);
            s.Field.focused.textColor = Ink;
            s.Field.wordWrap = true;
            s.Field.clipping = TextClipping.Clip;
            s.BarText = Text(16, new Color32(236, 226, 205, 255), FontStyle.Normal, s.Font);
            s.BarText.alignment = TextAnchor.MiddleLeft;
            s.BarText.clipping = TextClipping.Clip;
            s.BarStrong = Text(16, Color.white, FontStyle.Bold, s.Font);
            s.BarStrong.alignment = TextAnchor.MiddleLeft;
            s.Tag = Text(15, Color.white, FontStyle.Bold, s.Font);
            s.Tag.normal.background = Rounded(new Color32(40, 28, 20, 215), new Color32(40, 28, 20, 215), 8, 1);
            s.Tag.border = new RectOffset(8, 8, 8, 8);
            s.Tag.padding = new RectOffset(8, 8, 4, 4);
            s.Tag.alignment = TextAnchor.MiddleCenter;
            s.Toast = Text(18, Cream, FontStyle.Bold, s.Font);
            s.Toast.normal.background = Rounded(Board, new Color32(18, 20, 19, 255), 12, 2);
            s.Toast.border = new RectOffset(12, 12, 12, 12);
            s.Toast.padding = new RectOffset(18, 18, 10, 10);
            s.Toast.alignment = TextAnchor.MiddleCenter;
            s.Toast.wordWrap = true;
            s.ToastBad = new GUIStyle(s.Toast);
            s.ToastBad.normal.background = Rounded(new Color32(150, 40, 30, 240), new Color32(90, 20, 14, 255), 12, 2);
            s.Problem = Text(16, Red, FontStyle.Bold, s.Font);
            s.Problem.wordWrap = true;
            s.Warning = Text(16, new Color32(160, 104, 14, 255), FontStyle.Normal, s.Font);
            s.Warning.wordWrap = true;
            s.Good = Text(16, Green, FontStyle.Bold, s.Font);
            s.Good.wordWrap = true;
            s.Card = Btn(Rounded(Cream, PaperEdge, 12, 2), Rounded(new Color32(255, 239, 205, 255), Orange, 12, 3), Ink, s.Font, 16);
            s.CardOn = Btn(Rounded(new Color32(255, 229, 190, 255), Orange, 12, 5), Rounded(new Color32(255, 229, 190, 255), Orange, 12, 5), Ink, s.Font, 16);
            s.Danger = Btn(Rounded(Red, new Color32(140, 34, 24, 255), 10, 3), Rounded(new Color32(222, 80, 62, 255), new Color32(140, 34, 24, 255), 10, 3), Color.white, s.Font, 18);
            s.CardTitle = Text(22, Ink, FontStyle.Bold, s.Header);
            s.TileText = Text(15, Ink, FontStyle.Bold, s.Font);
            s.TileText.alignment = TextAnchor.MiddleCenter;
            s.FieldLine = new GUIStyle(s.Field);
            s.FieldLine.wordWrap = false;
            s.FieldLine.alignment = TextAnchor.MiddleLeft;
            s.FieldLine.padding = new RectOffset(12, 12, 6, 6);
            s.Placeholder = Text(17, InkSoft, FontStyle.Italic, s.Font);
            s.Placeholder.alignment = TextAnchor.MiddleLeft;
            s.Tip = Text(16, Cream, FontStyle.Normal, s.Font);
            s.Tip.normal.background = Rounded(new Color32(32, 26, 22, 245), new Color32(12, 10, 8, 255), 8, 1);
            s.Tip.border = new RectOffset(8, 8, 8, 8);
            s.Tip.padding = new RectOffset(12, 12, 8, 8);
            s.Tip.wordWrap = true;
            return s;
        }

        private static Font Named(string name)
        {
            foreach (Font f in Resources.FindObjectsOfTypeAll<Font>())
            {
                if (f != null && f.name == name)
                {
                    return f;
                }
            }
            return null;
        }

        private static Font GameFont()
        {
            try
            {
                Type text = R.T("UnityEngine.UI.Text");
                if (text == null)
                {
                    return null;
                }
                Dictionary<Font, int> counts = new Dictionary<Font, int>();
                foreach (UnityEngine.Object o in Resources.FindObjectsOfTypeAll(text))
                {
                    Component c = o as Component;
                    Font f = c == null || !c.gameObject.activeInHierarchy ? null : R.Get(c, "font") as Font;
                    if (f == null || f.name.IndexOf("Arial", StringComparison.OrdinalIgnoreCase) >= 0)
                    {
                        continue;
                    }
                    int n;
                    counts.TryGetValue(f, out n);
                    counts[f] = n + 1;
                }
                Font best = null;
                int most = 0;
                foreach (KeyValuePair<Font, int> kv in counts)
                {
                    if (kv.Value > most)
                    {
                        best = kv.Key;
                        most = kv.Value;
                    }
                }
                return best;
            }
            catch (Exception)
            {
                return null;
            }
        }

        internal static Texture2D Solid(Color c)
        {
            Texture2D t = new Texture2D(1, 1, TextureFormat.RGBA32, false);
            t.hideFlags = HideFlags.HideAndDontSave;
            t.SetPixel(0, 0, c);
            t.Apply();
            return t;
        }

        internal static Texture2D Rounded(Color fill, Color edge, int radius, int edgeWidth)
        {
            int size = radius * 2 + 4;
            Texture2D t = new Texture2D(size, size, TextureFormat.RGBA32, false);
            t.hideFlags = HideFlags.HideAndDontSave;
            t.wrapMode = TextureWrapMode.Clamp;
            t.filterMode = FilterMode.Bilinear;
            Color clear = new Color(fill.r, fill.g, fill.b, 0f);
            for (int y = 0; y < size; y++)
            {
                for (int x = 0; x < size; x++)
                {
                    float dx = Math.Max(0f, Math.Max(radius - x - 0.5f, x + 0.5f - (size - radius)));
                    float dy = Math.Max(0f, Math.Max(radius - y - 0.5f, y + 0.5f - (size - radius)));
                    float d = Mathf.Sqrt(dx * dx + dy * dy);
                    float inside = Mathf.Clamp01(radius - d + 0.5f);
                    if (dx <= 0f && dy <= 0f)
                    {
                        float edgeDist = Math.Min(Math.Min(x + 0.5f, size - x - 0.5f), Math.Min(y + 0.5f, size - y - 0.5f));
                        d = radius - edgeDist;
                    }
                    float ring = Mathf.Clamp01(d - (radius - edgeWidth) + 0.5f);
                    Color c = Color.Lerp(fill, edge, ring);
                    c.a *= inside;
                    t.SetPixel(x, y, inside <= 0f ? clear : c);
                }
            }
            t.Apply();
            return t;
        }

        private static Texture2D Pressed(Texture2D t)
        {
            Texture2D d = new Texture2D(t.width, t.height, TextureFormat.RGBA32, false);
            d.hideFlags = HideFlags.HideAndDontSave;
            d.wrapMode = t.wrapMode;
            d.filterMode = t.filterMode;
            Color[] px = t.GetPixels();
            for (int i = 0; i < px.Length; i++)
            {
                px[i] = new Color(px[i].r * 0.84f, px[i].g * 0.84f, px[i].b * 0.84f, px[i].a);
            }
            d.SetPixels(px);
            d.Apply();
            return d;
        }

        private static GUIStyle Box(Texture2D background, int border, int pad)
        {
            GUIStyle s = new GUIStyle();
            s.normal.background = background;
            s.border = new RectOffset(border, border, border, border);
            s.padding = new RectOffset(pad, pad, pad, pad);
            return s;
        }

        private static GUIStyle Text(int size, Color c, FontStyle style, Font font)
        {
            GUIStyle s = new GUIStyle();
            s.font = font;
            s.fontSize = size;
            s.fontStyle = style;
            s.normal.textColor = c;
            s.padding = new RectOffset(2, 2, 2, 2);
            return s;
        }

        private static GUIStyle Btn(Texture2D normal, Texture2D hover, Color text, Font font, int size)
        {
            GUIStyle s = new GUIStyle();
            s.font = font;
            s.fontSize = size;
            s.fontStyle = FontStyle.Bold;
            s.alignment = TextAnchor.MiddleCenter;
            s.wordWrap = true;
            s.normal.background = normal;
            s.normal.textColor = text;
            s.hover.background = hover;
            s.hover.textColor = text;
            s.active.background = Pressed(hover);
            s.active.textColor = text;
            int b = normal.width / 2 - 1;
            s.border = new RectOffset(b, b, b, b);
            s.padding = new RectOffset(10, 10, 7, 7);
            s.margin = new RectOffset(3, 3, 3, 3);
            return s;
        }
    }
}

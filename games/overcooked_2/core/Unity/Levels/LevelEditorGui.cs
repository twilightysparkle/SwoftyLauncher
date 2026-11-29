using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal sealed partial class LevelEditor
    {
        private const float PaletteWidth = 340f;
        private const float RightWidth = 396f;
        private const float TopY = 84f;
        private const int Columns = 4;

        private sealed class Card
        {
            internal LevelFile Mine;
            internal BaseKitchen Kitchen;
            internal EditorIcon Image;
            internal string Title;
            internal string Sub;
            internal string Needs;
        }

        private readonly List<Card> cards = new List<Card>();
        private int pick;
        private Vector2 pickScroll;
        private Vector2 paletteScroll;
        private Vector2 rightScroll;
        private Vector2 keysScroll;
        private string tip;
        private string tipKey;
        private Rect tipClip;
        private Vector2 mouseGui;
        private Rect palRect;
        private Rect levelRect;
        private float paletteContentH = 800f;
        private float levelContentH = 1200f;
        private float keysContentH = 700f;
        private float cardH = 300f;
        private float checksY;
        private bool scrollToChecks;
        private bool followBrush;
        private float brushTileY;
        private string brushTileKey;
        private readonly Dictionary<int, float> sectionY = new Dictionary<int, float>();
        private readonly Dictionary<GUIStyle, Dictionary<TextAnchor, GUIStyle>> alignedStyles = new Dictionary<GUIStyle, Dictionary<TextAnchor, GUIStyle>>();
        private readonly Dictionary<GUIStyle, GUIStyle> fitStyles = new Dictionary<GUIStyle, GUIStyle>();
        private readonly Dictionary<GUIStyle, GUIStyle> captionStyles = new Dictionary<GUIStyle, GUIStyle>();
        private readonly Dictionary<GUIStyle, GUIStyle> plainStyles = new Dictionary<GUIStyle, GUIStyle>();
        private static Vector2 viewSize = ViewSize();

        private static Vector2 ViewSize()
        {
            string v = Environment.GetEnvironmentVariable("SWOFTY_OC2_EDITOR_VIEW");
            if (string.IsNullOrEmpty(v))
            {
                return Vector2.zero;
            }
            string[] parts = v.Split('x');
            int w;
            int h;
            if (parts.Length == 2 && int.TryParse(parts[0], out w) && int.TryParse(parts[1], out h) && w > 0 && h > 0)
            {
                return new Vector2(w, h);
            }
            return Vector2.zero;
        }

        private static float ScreenW
        {
            get { return viewSize.x > 0f ? viewSize.x : Screen.width; }
        }

        private static float ScreenH
        {
            get { return viewSize.y > 0f ? viewSize.y : Screen.height; }
        }

        private float Scale
        {
            get { return Math.Max(0.8f, ScreenH / 1080f); }
        }

        private float W
        {
            get { return ScreenW / Scale; }
        }

        private float H
        {
            get { return ScreenH / Scale; }
        }

        private int MineCount
        {
            get
            {
                int n = 0;
                foreach (Card c in cards)
                {
                    if (c.Mine != null)
                    {
                        n++;
                    }
                }
                return n;
            }
        }

        private static float Ease(float t)
        {
            return t * t * (3f - 2f * t);
        }

        private void Block(Rect r)
        {
            if (Event.current.type == EventType.Layout || Event.current.type == EventType.Repaint)
            {
                blockers.Add(r);
            }
        }

        private void BuildCards()
        {
            cards.Clear();
            pick = 0;
            string levels = LevelRunner.LevelsDir;
            string dir = levels == null ? null : LevelStore.MineDir(levels);
            if (dir != null && Directory.Exists(dir))
            {
                string[] dirs = Directory.GetDirectories(dir);
                Array.Sort(dirs, StringComparer.Ordinal);
                foreach (string d in dirs)
                {
                    try
                    {
                        Card c = new Card();
                        c.Mine = LevelStore.Load(d);
                        c.Title = c.Mine.Name;
                        c.Sub = c.Mine.Base.Title + " · v" + c.Mine.Version;
                        List<MissingAddon> missing = LevelAddons.Missing(c.Mine, Runtime.Addons);
                        if (missing.Count > 0)
                        {
                            List<string> names = new List<string>();
                            foreach (MissingAddon m in missing)
                            {
                                names.Add(string.IsNullOrEmpty(m.Wanted.Name) ? m.Wanted.Id : m.Wanted.Name);
                            }
                            c.Needs = "Needs " + string.Join(", ", names.ToArray()) + " from Discover";
                        }
                        string thumb = Path.Combine(d, "thumbnail.png");
                        if (File.Exists(thumb))
                        {
                            Texture2D t = Thumbnail.Load(File.ReadAllBytes(thumb));
                            c.Image = new EditorIcon();
                            c.Image.Texture = t;
                        }
                        cards.Add(c);
                    }
                    catch (Exception e)
                    {
                        CoreHost.Instance.Log.Warn("level editor: skipped " + d + ": " + e.Message);
                    }
                }
            }
            foreach (BaseKitchen k in BaseKitchens.All)
            {
                if (SceneDump.Enabled)
                {
                    List<string> orders = new List<string>();
                    foreach (object e in BaseKitchens.BaseEntries(k))
                    {
                        orders.Add(BaseKitchens.OrderName(e));
                    }
                    CoreHost.Instance.Log.Info("level editor: kitchen " + k.Scene + " \"" + k.Title + "\" " + k.Theme + " dlc " + k.Dlc + " orders " + string.Join(",", orders.ToArray()));
                }
                Card c = new Card();
                c.Kitchen = k;
                c.Title = k.Title;
                c.Sub = KitchenFacts.Pretty(k.Theme) + (k.Dlc >= 0 ? " · DLC" : string.Empty);
                c.Image = EditorIcon.Of(k.Screenshot);
                cards.Add(c);
            }
        }

        private void PickerKeys()
        {
            if (cards.Count == 0)
            {
                if (Input.GetKeyDown(KeyCode.Escape))
                {
                    ClosePicker();
                }
                return;
            }
            int mine = MineCount;
            int section = pick < mine ? 0 : 1;
            int start = section == 0 ? 0 : mine;
            int count = section == 0 ? mine : cards.Count - mine;
            int local = pick - start;
            if (Input.GetKeyDown(KeyCode.Escape))
            {
                ClosePicker();
                CoreHost.Instance.Log.Info("level editor: picker closed");
                return;
            }
            if (Input.GetKeyDown(KeyCode.RightArrow) || Input.GetKeyDown(KeyCode.D))
            {
                pick = Math.Min(cards.Count - 1, pick + 1);
            }
            else if (Input.GetKeyDown(KeyCode.LeftArrow) || Input.GetKeyDown(KeyCode.A))
            {
                pick = Math.Max(0, pick - 1);
            }
            else if (Input.GetKeyDown(KeyCode.DownArrow) || Input.GetKeyDown(KeyCode.S))
            {
                if (local + Columns < count)
                {
                    pick += Columns;
                }
                else if (section == 0 && cards.Count > mine)
                {
                    pick = mine + Math.Min(local % Columns, cards.Count - mine - 1);
                }
            }
            else if (Input.GetKeyDown(KeyCode.UpArrow) || Input.GetKeyDown(KeyCode.W))
            {
                if (local - Columns >= 0)
                {
                    pick -= Columns;
                }
                else if (section == 1 && mine > 0)
                {
                    int rows = (mine + Columns - 1) / Columns;
                    pick = Math.Min(mine - 1, (rows - 1) * Columns + local % Columns);
                }
            }
            else if (Input.GetKeyDown(KeyCode.Return) || Input.GetKeyDown(KeyCode.Space) || Input.GetKeyDown(KeyCode.KeypadEnter))
            {
                OpenCard(cards[pick], false);
            }
            else if (Input.GetKeyDown(KeyCode.P) || Input.GetKeyDown(KeyCode.F5))
            {
                OpenCard(cards[pick], true);
            }
        }

        private void OpenCard(Card c, bool play)
        {
            if (c.Mine != null && play)
            {
                ClosePicker();
                CustomLevels.Play(c.Mine);
            }
            else if (c.Mine != null)
            {
                Open(c.Mine);
            }
            else if (!play)
            {
                Open(NewLevel(c.Kitchen));
            }
        }

        private void OnGUI()
        {
            if (view == View.Hidden || capturing || (view == View.Kitchen && !Shown))
            {
                return;
            }
            if (skin == null)
            {
                skin = EditorSkin.Build();
            }
            if (Event.current.type == EventType.Layout)
            {
                blockers.Clear();
            }
            Matrix4x4 old = GUI.matrix;
            GUI.matrix = Matrix4x4.TRS(Vector3.zero, Quaternion.identity, new Vector3(Scale, Scale, 1f));
            try
            {
                if (view == View.Picker)
                {
                    PickerGui();
                }
                else if (model != null)
                {
                    KitchenGui();
                }
            }
            catch (ExitGUIException)
            {
                GUI.matrix = old;
                GUI.color = Color.white;
                throw;
            }
            catch (Exception e)
            {
                CoreHost.Instance.Log.Error("level editor ui: " + Events.Describe(e));
                if (view == View.Picker)
                {
                    ClosePicker();
                }
            }
            GUI.matrix = old;
            GUI.color = Color.white;
        }

        private void PickerGui()
        {
            tip = null;
            tipKey = null;
            mouseGui = Event.current.mousePosition;
            tipClip = new Rect(0f, 0f, W, H);
            GUI.DrawTexture(new Rect(0, 0, W, H), skin.Shade);
            float width = Math.Min(W - 80f, 1320f);
            Rect r = new Rect((W - width) / 2f, 60f, width, H - 120f);
            GUI.Box(r, GUIContent.none, skin.Modal);
            Rect inner = new Rect(r.x + 32f, r.y + 26f, r.width - 64f, r.height - 52f);
            GUI.Label(new Rect(inner.x, inner.y, inner.width - 200f, 48f), "LEVEL EDITOR", Aligned(skin.Big, TextAnchor.MiddleLeft));
            FitLabel(new Rect(inner.x, inner.y + 50f, inner.width - 200f, 28f), "Build on one of the game's kitchens, or open one of your levels.", Aligned(skin.Small, TextAnchor.MiddleLeft));
            if (KeyButton(new Rect(inner.xMax - 170f, inner.y + 4f, 170f, 44f), "CLOSE", "Esc", "Close the level editor", skin.Soft))
            {
                ClosePicker();
                GUIUtility.ExitGUI();
                return;
            }
            Rect list = new Rect(inner.x, inner.y + 92f, inner.width, inner.height - 136f);
            float cardW = (list.width - 24f - (Columns - 1) * 18f) / Columns;
            float cardH = cardW * 9f / 16f + 66f;
            int mine = MineCount;
            int mineRows = (mine + Columns - 1) / Columns;
            int kitchenRows = (cards.Count - mine + Columns - 1) / Columns;
            float contentH = (mine > 0 ? 40f + mineRows * (cardH + 18f) + 12f : 0f) + 40f + kitchenRows * (cardH + 18f);
            float selY = CardY(pick, mine, cardH);
            if (Event.current.type == EventType.Layout)
            {
                if (selY < pickScroll.y)
                {
                    pickScroll.y = selY;
                }
                else if (selY + cardH > pickScroll.y + list.height)
                {
                    pickScroll.y = selY + cardH - list.height + 8f;
                }
            }
            pickScroll = GUI.BeginScrollView(list, pickScroll, new Rect(0, 0, list.width - 24f, contentH));
            tipClip = list;
            float y = 0f;
            if (mine > 0)
            {
                GUI.Label(new Rect(0, y, 600f, 34f), "YOUR LEVELS", Aligned(skin.Heading, TextAnchor.MiddleLeft));
                y += 40f;
                for (int i = 0; i < mine; i++)
                {
                    DrawCard(i, new Rect((i % Columns) * (cardW + 18f), y + (i / Columns) * (cardH + 18f), cardW, cardH));
                }
                y += mineRows * (cardH + 18f) + 12f;
            }
            GUI.Label(new Rect(0, y, 800f, 34f), "NEW LEVEL: PICK A BASE KITCHEN", Aligned(skin.Heading, TextAnchor.MiddleLeft));
            y += 40f;
            for (int i = mine; i < cards.Count; i++)
            {
                int j = i - mine;
                DrawCard(i, new Rect((j % Columns) * (cardW + 18f), y + (j / Columns) * (cardH + 18f), cardW, cardH));
            }
            GUI.EndScrollView();
            tipClip = new Rect(0f, 0f, W, H);
            Rect legend = new Rect(inner.x, inner.yMax - 36f, inner.width, 36f);
            KeyRow(legend, skin.KeyCap, skin.Small, new[] { "Arrows", "move" }, new[] { "Enter", cards.Count > 0 && cards[pick].Mine != null ? "edit" : "build on this kitchen" }, new[] { "P", "play your level" }, new[] { "Esc", "close" });
            if (cards.Count == 0)
            {
                GUI.Label(new Rect(inner.x, inner.y + 140f, inner.width, 40f), "No kitchens found yet: open the editor from the main menu.", skin.Label);
            }
            TooltipGui();
        }

        private float CardY(int index, int mine, float cardH)
        {
            if (index < mine)
            {
                return 40f + (index / Columns) * (cardH + 18f);
            }
            float y = mine > 0 ? 40f + ((mine + Columns - 1) / Columns) * (cardH + 18f) + 12f : 0f;
            return y + 40f + ((index - mine) / Columns) * (cardH + 18f);
        }

        private void DrawCard(int i, Rect r)
        {
            Card c = cards[i];
            bool on = i == pick;
            if (GUI.Button(r, GUIContent.none, on ? skin.CardOn : skin.Card))
            {
                pick = i;
                OpenCard(c, false);
                GUIUtility.ExitGUI();
                return;
            }
            Tip(r, c.Mine != null ? "Edit " + c.Title : "Build a new level on " + c.Title, "Enter");
            Rect img = new Rect(r.x + 8f, r.y + 8f, r.width - 16f, (r.width - 16f) * 9f / 16f);
            GUI.DrawTexture(img, skin.Shade);
            if (c.Image != null)
            {
                c.Image.Draw(img);
            }
            else
            {
                GUI.Label(img, c.Title, skin.SmallCenter);
            }
            FitLabel(new Rect(r.x + 10f, img.yMax + 6f, r.width - 20f, 28f), c.Title, Aligned(skin.LabelBold, TextAnchor.MiddleLeft));
            FitLabel(new Rect(r.x + 10f, img.yMax + 34f, r.width - 20f, 24f), c.Needs ?? c.Sub, Aligned(c.Needs != null ? skin.Problem : skin.Small, TextAnchor.MiddleLeft));
            if (c.Mine != null && on && c.Needs == null)
            {
                if (KeyButton(new Rect(r.xMax - 118f, img.yMax - 50f, 108f, 42f), "PLAY", "P", "Play this level", skin.Button))
                {
                    OpenCard(c, true);
                    GUIUtility.ExitGUI();
                }
            }
        }

        private float KeyRow(Rect r, GUIStyle cap, GUIStyle text, params string[][] pairs)
        {
            float x = r.x;
            foreach (string[] p in pairs)
            {
                Vector2 k = cap.CalcSize(new GUIContent(p[0]));
                Vector2 t = text.CalcSize(new GUIContent(p[1]));
                if (x + k.x + 8f + t.x > r.xMax)
                {
                    break;
                }
                GUI.Label(new Rect(x, r.y + (r.height - k.y) / 2f, k.x, k.y), p[0], cap);
                x += k.x + 8f;
                GUI.Label(new Rect(x, r.y, t.x + 2f, r.height), p[1], Aligned(text, TextAnchor.MiddleLeft));
                x += t.x + 22f;
            }
            return x;
        }

        private Rect Screenful
        {
            get { return new Rect(0f, 0f, W, H); }
        }

        private void KitchenGui()
        {
            tip = null;
            tipKey = null;
            mouseGui = Event.current.mousePosition;
            tipClip = Screenful;
            Event ev = Event.current;
            if (ev.type == EventType.KeyDown && (ev.keyCode == KeyCode.Tab || ev.character == '\t'))
            {
                ev.Use();
            }
            if (dropFocus)
            {
                GUI.FocusControl(null);
                GUIUtility.keyboardControl = 0;
                dropFocus = false;
                typing = false;
            }
            unfocusCheck = Event.current.type == EventType.MouseDown && !string.IsNullOrEmpty(GUI.GetNameOfFocusedControl());
            bool live = modal == Modal.None && Time.frameCount > dialogUntil;
            GUI.enabled = live;
            float e = Ease(panelT);
            float bottom = H - StatusHeight - 24f;
            palRect = new Rect(12f - (PaletteWidth + 30f) * (1f - e), TopY, PaletteWidth, bottom - TopY);
            levelRect = new Rect(W - 12f - RightWidth + (RightWidth + 30f) * (1f - e), TopY, RightWidth, bottom - TopY);
            WorldLabels();
            TopBar();
            if (e > 0.01f)
            {
                PaletteGui(palRect);
                LevelPanel(levelRect);
            }
            InspectorCard();
            StatusBar();
            GUI.enabled = true;
            if (modal != Modal.None || modalT > 0.01f)
            {
                GUI.color = new Color(1f, 1f, 1f, Ease(modalT));
                GUI.DrawTexture(Screenful, skin.Shade);
                Block(Screenful);
                tip = null;
                tipKey = null;
                if (modal == Modal.Keys)
                {
                    KeysGui();
                }
                else if (modal == Modal.Confirm)
                {
                    ConfirmGui();
                }
                else if (modal == Modal.Recipe)
                {
                    RecipeGui();
                }
                else if (modal == Modal.Addons)
                {
                    AddonsGui();
                }
                else if (modal == Modal.RecipeList)
                {
                    RecipeListGui();
                }
                GUI.color = Color.white;
            }
            ToastGui();
            TooltipGui();
            if (unfocusCheck)
            {
                GUIUtility.keyboardControl = 0;
                unfocusCheck = false;
            }
            if (Event.current.type == EventType.Repaint)
            {
                string focused = GUI.GetNameOfFocusedControl();
                typing = !string.IsNullOrEmpty(focused) && focused.StartsWith("swofty.", StringComparison.Ordinal);
            }
        }

        private const float StatusHeight = 52f;

        private void TopBar()
        {
            Rect r = new Rect(12f, 12f, W - 24f, 60f);
            Block(r);
            Backing(r, skin.Panel);
            float x = r.xMax - 9f;
            x = BarButton(x, r, "EXIT", "Esc", "Leave the editor; asks first if there are unsaved changes", skin.Soft, Exit);
            x = BarButton(x, r, "SAVE", "Ctrl+S", "Save the level and its thumbnail", skin.Button, () => Save(false));
            x = BarButton(x, r, "TEST", "F5", "Play the level now; the end of the round comes back here", skin.Button, () => Test(false));
            x = BarButton(x, r, "KEYS", "F1", "Every key the editor uses", skin.Soft, () => modal = Modal.Keys);
            x = BarButton(x, r, panelsOpen ? "HIDE PANELS" : "SHOW PANELS", "H", "Collapse or expand the palette and the level settings", panelsOpen ? skin.Soft : skin.Selected, () => panelsOpen = !panelsOpen);
            GUIStyle title = Aligned(skin.Title, TextAnchor.MiddleLeft);
            float tw = title.CalcSize(new GUIContent("LEVEL EDITOR")).x;
            GUI.Label(new Rect(r.x + 18f, r.y, tw + 4f, r.height), "LEVEL EDITOR", title);
            float nx = r.x + 18f + tw + 26f;
            float nw = x - nx - 8f;
            if (nw > 60f)
            {
                string name = (string.IsNullOrEmpty(model.Level.Name) ? "Untitled level" : model.Level.Name) + (model.Dirty ? "  *" : string.Empty);
                string state = "on " + model.Level.Base.Title + (model.Dirty ? ", unsaved changes" : string.IsNullOrEmpty(model.Level.Id) ? ", not saved yet" : ", saved as version " + model.Level.Version);
                FitLabel(new Rect(nx, r.y + 7f, nw, 26f), name, Aligned(skin.LabelBold, TextAnchor.MiddleLeft));
                FitLabel(new Rect(nx, r.y + 32f, nw, 22f), state, Aligned(skin.Small, TextAnchor.MiddleLeft));
            }
        }

        private float BarButton(float right, Rect bar, string label, string key, string tooltip, GUIStyle style, Action click)
        {
            float w = ButtonWidth(label, key, style);
            Rect b = new Rect(right - w, bar.y + 9f, w, 42f);
            if (KeyButton(b, label, key, tooltip, style))
            {
                click();
                GUIUtility.ExitGUI();
            }
            return b.x - 8f;
        }

        private float ButtonWidth(string label, string key, GUIStyle style)
        {
            float k = string.IsNullOrEmpty(key) ? 0f : KeyStyle(style).CalcSize(new GUIContent(key)).x + 10f;
            return Caption(style).CalcSize(new GUIContent(label)).x + k + 32f;
        }

        private GUIStyle Aligned(GUIStyle style, TextAnchor anchor)
        {
            Dictionary<TextAnchor, GUIStyle> byAnchor;
            if (!alignedStyles.TryGetValue(style, out byAnchor))
            {
                byAnchor = new Dictionary<TextAnchor, GUIStyle>();
                alignedStyles[style] = byAnchor;
            }
            GUIStyle s;
            if (!byAnchor.TryGetValue(anchor, out s))
            {
                s = new GUIStyle(style);
                s.alignment = anchor;
                s.margin = new RectOffset(0, 0, 0, 0);
                byAnchor[anchor] = s;
            }
            return s;
        }

        private GUIStyle Fit(GUIStyle style, string text, float width)
        {
            GUIStyle f;
            if (!fitStyles.TryGetValue(style, out f))
            {
                f = new GUIStyle(style);
                f.wordWrap = false;
                f.clipping = TextClipping.Clip;
                fitStyles[style] = f;
            }
            f.fontSize = style.fontSize;
            GUIContent c = new GUIContent(text);
            while (f.fontSize > 12 && f.CalcSize(c).x > width)
            {
                f.fontSize--;
            }
            return f;
        }

        private void FitLabel(Rect r, string text, GUIStyle style)
        {
            GUIStyle f = Fit(style, text, r.width);
            GUI.Label(r, Shorten(text, f, r.width), f);
        }

        private static string Shorten(string text, GUIStyle style, float width)
        {
            if (string.IsNullOrEmpty(text) || style.CalcSize(new GUIContent(text)).x <= width)
            {
                return text;
            }
            string s = text;
            while (s.Length > 1 && style.CalcSize(new GUIContent(s + "...")).x > width)
            {
                s = s.Substring(0, s.Length - 1);
            }
            return s.TrimEnd() + "...";
        }

        private GUIStyle Caption(GUIStyle button)
        {
            GUIStyle c;
            if (!captionStyles.TryGetValue(button, out c))
            {
                c = new GUIStyle();
                c.font = button.font;
                c.fontSize = button.fontSize;
                c.fontStyle = button.fontStyle;
                c.normal.textColor = button.normal.textColor;
                c.alignment = TextAnchor.MiddleLeft;
                c.wordWrap = false;
                c.clipping = TextClipping.Overflow;
                captionStyles[button] = c;
            }
            return c;
        }

        private GUIStyle KeyStyle(GUIStyle button)
        {
            return button == skin.Button || button == skin.Selected || button == skin.ChipOn || button == skin.Danger ? skin.KeyCapLight : skin.KeyCap;
        }

        private bool KeyButton(Rect r, string label, string key, string tooltip, GUIStyle style, string tipKeyOverride = null)
        {
            bool clicked = GUI.Button(r, GUIContent.none, style);
            Tip(r, tooltip, tipKeyOverride ?? key);
            GUIStyle cap = KeyStyle(style);
            Vector2 k = string.IsNullOrEmpty(key) ? Vector2.zero : cap.CalcSize(new GUIContent(key));
            float gap = k.x > 0f ? 10f : 0f;
            float room = Math.Max(10f, r.width - 20f - k.x - gap);
            GUIStyle text = Fit(Caption(style), label, room);
            string shown = Shorten(label, text, room);
            float lw = text.CalcSize(new GUIContent(shown)).x;
            float x = r.x + (r.width - lw - gap - k.x) / 2f;
            GUI.Label(new Rect(x, r.y, lw + 2f, r.height), shown, text);
            if (k.x > 0f)
            {
                GUI.Label(new Rect(x + lw + gap, r.y + Mathf.Round((r.height - k.y) / 2f), k.x, k.y), key, cap);
            }
            return clicked;
        }

        private void Tip(Rect r, string text, string key)
        {
            if (!GUI.enabled || (string.IsNullOrEmpty(text) && string.IsNullOrEmpty(key)))
            {
                return;
            }
            if (r.Contains(Event.current.mousePosition) && tipClip.Contains(mouseGui))
            {
                tip = text;
                tipKey = key;
            }
        }

        private void TooltipGui()
        {
            if (Event.current.type != EventType.Repaint || (tip == null && tipKey == null))
            {
                return;
            }
            string text = tip ?? string.Empty;
            GUIStyle cap = skin.KeyCapLight;
            Vector2 k = string.IsNullOrEmpty(tipKey) ? Vector2.zero : cap.CalcSize(new GUIContent(tipKey));
            float keyRoom = k.x > 0f ? k.x + (text.Length > 0 ? 12f : 0f) : 0f;
            float textW = text.Length == 0 ? 0f : Math.Min(420f, skin.Tip.CalcSize(new GUIContent(text)).x - skin.Tip.padding.horizontal + 2f);
            float textH = text.Length == 0 ? k.y : skin.Tip.CalcHeight(new GUIContent(text), textW + skin.Tip.padding.horizontal) - skin.Tip.padding.vertical;
            float w = textW + keyRoom + skin.Tip.padding.horizontal;
            float h = Math.Max(textH, k.y) + skin.Tip.padding.vertical;
            float x = Mathf.Clamp(mouseGui.x + 16f, 8f, W - w - 8f);
            float y = mouseGui.y + 24f;
            if (y + h > H - 8f)
            {
                y = mouseGui.y - h - 12f;
            }
            Rect box = new Rect(x, y, w, h);
            GUI.Label(box, GUIContent.none, skin.Tip);
            if (text.Length > 0)
            {
                GUIStyle body = Aligned(skin.Tip, TextAnchor.MiddleLeft);
                GUIStyle plain = Plain(body);
                GUI.Label(new Rect(x + skin.Tip.padding.left, y + skin.Tip.padding.top, textW, h - skin.Tip.padding.vertical), text, plain);
            }
            if (k.x > 0f)
            {
                GUI.Label(new Rect(box.xMax - skin.Tip.padding.right - k.x, y + (h - k.y) / 2f, k.x, k.y), tipKey, cap);
            }
        }

        private GUIStyle Plain(GUIStyle style)
        {
            GUIStyle p;
            if (!plainStyles.TryGetValue(style, out p))
            {
                p = new GUIStyle(style);
                p.normal.background = null;
                p.padding = new RectOffset(0, 0, 0, 0);
                p.border = new RectOffset(0, 0, 0, 0);
                plainStyles[style] = p;
            }
            return p;
        }

        private bool unfocusCheck;
        private bool dropFocus;

        private void Backing(Rect r, GUIStyle style)
        {
            bool was = GUI.enabled;
            GUI.enabled = true;
            GUI.Box(r, GUIContent.none, style);
            GUI.enabled = was;
        }

        private void NoteField(Rect r)
        {
            if (unfocusCheck && r.Contains(Event.current.mousePosition) && tipClip.Contains(mouseGui))
            {
                unfocusCheck = false;
            }
        }

        private void Heading(Rect r, string text)
        {
            FitLabel(r, text, Aligned(skin.Heading, TextAnchor.MiddleLeft));
        }

        private void PaletteGui(Rect r)
        {
            Block(r);
            Backing(r, skin.Panel);
            float x = r.x + 14f;
            float w = r.width - 28f;
            float y = r.y + 12f;
            GUI.Label(new Rect(x, y, w, 36f), "PALETTE", Aligned(skin.Title, TextAnchor.MiddleLeft));
            y += 42f;
            Rect field = new Rect(x, y, w, 40f);
            GUI.SetNextControlName("swofty.filter");
            NoteField(field);
            string f = GUI.TextField(field, filter ?? string.Empty, 40, skin.FieldLine);
            if (f != filter)
            {
                filter = f;
            }
            Tip(field, "Show only the objects whose name has this in it", "F");
            if (focusFilter)
            {
                GUI.FocusControl("swofty.filter");
                focusFilter = false;
            }
            bool focused = GUI.GetNameOfFocusedControl() == "swofty.filter";
            if (string.IsNullOrEmpty(filter))
            {
                if (!focused)
                {
                    GUI.Label(new Rect(field.x + 12f, field.y, field.width - 60f, field.height), "Filter objects", skin.Placeholder);
                    Vector2 k = skin.KeyCap.CalcSize(new GUIContent("F"));
                    GUI.Label(new Rect(field.xMax - k.x - 9f, field.y + (field.height - k.y) / 2f, k.x, k.y), "F", skin.KeyCap);
                }
            }
            else if (KeyButton(new Rect(field.xMax - 38f, field.y + 2f, 36f, 36f), "X", null, "Clear the filter", skin.Soft))
            {
                filter = string.Empty;
                GUIUtility.keyboardControl = 0;
                GUIUtility.ExitGUI();
            }
            y += 48f;
            KeyRow(new Rect(x, y, w, 30f), skin.KeyCap, skin.Small, new[] { "Tab", "section" }, new[] { "Q E", "object" }, new[] { "1-9", "slot" });
            y += 36f;
            const float footer = 98f;
            Rect list = new Rect(r.x + 8f, y, r.width - 16f, r.yMax - 12f - footer - y);
            PaletteList(list);
            float by = r.yMax - 12f - footer + 8f;
            bool selectOn = brush == null && carried == null;
            if (KeyButton(new Rect(x, by, w, 44f), "SELECT TOOL", "V", "Drop the brush: click an object to select it, drag to move it", selectOn ? skin.Selected : skin.Soft))
            {
                DropBrush();
                GUIUtility.ExitGUI();
            }
            string brushText = carried != null ? "Carrying " + LevelEditModel.Label(carried.Kind, carried.Item, model.Facts) + ", facing " + carried.Rot
                : brush != null ? "Brush: " + LevelEditModel.Label(brush.Kind, brush.Item, model.Facts) + ", facing " + brush.Rot
                : "No brush: click to select, drag to move";
            FitLabel(new Rect(x, by + 50f, w, 30f), brushText, Aligned(skin.Small, TextAnchor.MiddleLeft));
        }

        private bool Matches(Category c, Slot s)
        {
            if (string.IsNullOrEmpty(filter))
            {
                return true;
            }
            string f = filter.Trim();
            return f.Length == 0
                || s.Label.IndexOf(f, StringComparison.OrdinalIgnoreCase) >= 0
                || c.Name.IndexOf(f, StringComparison.OrdinalIgnoreCase) >= 0
                || (c.Addon != null && c.Addon.IndexOf(f, StringComparison.OrdinalIgnoreCase) >= 0);
        }

        private void PaletteList(Rect list)
        {
            float cw = list.width - 18f;
            const float gap = 8f;
            float tileW = (cw - 6f - gap) / 2f;
            const float tileH = 100f;
            if (Event.current.type == EventType.Layout)
            {
                if (scrollToCat >= 0 && sectionY.ContainsKey(scrollToCat))
                {
                    paletteScroll.y = sectionY[scrollToCat];
                    scrollToCat = -1;
                }
                if (followBrush && brushTileKey == cat + ":" + slot)
                {
                    if (brushTileY - 34f < paletteScroll.y)
                    {
                        paletteScroll.y = Math.Max(0f, brushTileY - 34f);
                    }
                    else if (brushTileY + tileH > paletteScroll.y + list.height)
                    {
                        paletteScroll.y = brushTileY + tileH - list.height + 8f;
                    }
                    followBrush = false;
                }
            }
            paletteScroll = GUI.BeginScrollView(list, paletteScroll, new Rect(0, 0, cw, Math.Max(list.height, paletteContentH)), false, false, GUIStyle.none, GUI.skin.verticalScrollbar);
            tipClip = list;
            float y = 0f;
            int shown = 0;
            for (int c = 0; c < palette.Count; c++)
            {
                Category category = palette[c];
                List<int> slots = new List<int>();
                for (int i = 0; i < category.Slots.Count; i++)
                {
                    if (Matches(category, category.Slots[i]))
                    {
                        slots.Add(i);
                    }
                }
                if (slots.Count == 0)
                {
                    continue;
                }
                shown++;
                if (Event.current.type == EventType.Repaint)
                {
                    sectionY[c] = y;
                }
                SectionHeader(new Rect(6f, y, cw - 12f, 30f), category, c == cat);
                y += 36f;
                for (int n = 0; n < slots.Count; n++)
                {
                    Rect t = new Rect(3f + (n % 2) * (tileW + gap), y + (n / 2) * (tileH + gap), tileW, tileH);
                    SlotTile(t, category.Slots[slots[n]], c, slots[n]);
                }
                y += ((slots.Count + 1) / 2) * (tileH + gap) + 10f;
            }
            if (shown == 0)
            {
                GUI.Label(new Rect(6f, 8f, cw - 12f, 60f), "Nothing matches \"" + filter.Trim() + "\".", skin.Small);
                y = 60f;
            }
            GUI.EndScrollView();
            tipClip = Screenful;
            if (Event.current.type == EventType.Repaint)
            {
                paletteContentH = y;
            }
        }

        private void SectionHeader(Rect r, Category c, bool current)
        {
            float x = r.x;
            if (c.Addon != null)
            {
                GUIStyle tag = Aligned(skin.Tag, TextAnchor.MiddleCenter);
                Vector2 size = tag.CalcSize(new GUIContent("ADDON"));
                Color old = GUI.backgroundColor;
                GUI.backgroundColor = new Color(1f, 0.62f, 0.32f);
                GUI.Label(new Rect(x, r.y + (r.height - size.y) / 2f, size.x, size.y), "ADDON", tag);
                GUI.backgroundColor = old;
                x += size.x + 8f;
            }
            string title = c.Addon == null ? c.Name.ToUpperInvariant() : (c.Addon + " · " + c.Name).ToUpperInvariant();
            float keyW = 0f;
            if (current)
            {
                keyW = skin.KeyCap.CalcSize(new GUIContent("1-9")).x;
                GUI.Label(new Rect(r.xMax - keyW, r.y + (r.height - 24f) / 2f, keyW, 24f), "1-9", skin.KeyCap);
            }
            GUIStyle head = Aligned(current ? skin.LabelAccent : skin.LabelBold, TextAnchor.MiddleLeft);
            FitLabel(new Rect(x, r.y, r.xMax - x - keyW - 8f, r.height), title, head);
        }

        private void SlotTile(Rect t, Slot s, int category, int index)
        {
            bool on = brush != null && carried == null && category == cat && index == slot;
            bool clicked = GUI.Button(t, GUIContent.none, on ? skin.TileOn : skin.Tile);
            string key = category == cat && index < 9 ? (index + 1).ToString() : null;
            Tip(t, "Paint " + s.Label + (palette[category].Addon != null ? ", from " + palette[category].Addon : string.Empty), key);
            if (on && Event.current.type == EventType.Repaint)
            {
                brushTileY = t.y;
                brushTileKey = category + ":" + index;
            }
            if (clicked)
            {
                PickSlot(category, index);
                GUIUtility.ExitGUI();
            }
            float iconSize = t.height - 44f;
            Rect icon = new Rect(t.x + (t.width - iconSize) / 2f, t.y + 8f, iconSize, iconSize);
            if (s.Icon != null)
            {
                s.Icon.Draw(icon);
            }
            else
            {
                GUI.Label(icon, string.IsNullOrEmpty(s.Label) ? "?" : s.Label.Substring(0, 1), Aligned(skin.Big, TextAnchor.MiddleCenter));
            }
            FitLabel(new Rect(t.x + 6f, t.yMax - 34f, t.width - 12f, 28f), s.Label, skin.TileText);
            if (key != null)
            {
                Vector2 k = skin.KeyCap.CalcSize(new GUIContent(key));
                GUI.Label(new Rect(t.x + 6f, t.y + 6f, k.x, k.y), key, skin.KeyCap);
            }
        }

        private EditorIcon IconFor(string kind, string item)
        {
            foreach (Category c in palette)
            {
                foreach (Slot s in c.Slots)
                {
                    if (s.Kind == kind && (s.Item == item || item == null))
                    {
                        return s.Icon;
                    }
                }
            }
            EditorIcon icon;
            return kind != null && ingredientIcons.TryGetValue(kind, out icon) ? icon : null;
        }

        private void LevelPanel(Rect r)
        {
            Block(r);
            Backing(r, skin.Panel);
            float x = r.x + 14f;
            float w = r.width - 28f;
            float y = r.y + 12f;
            GUIStyle title = Aligned(skin.Title, TextAnchor.MiddleLeft);
            float tw = title.CalcSize(new GUIContent("LEVEL SETTINGS")).x;
            GUI.Label(new Rect(x, y, tw + 4f, 36f), "LEVEL SETTINGS", title);
            Vector2 k = skin.KeyCap.CalcSize(new GUIContent("L"));
            GUI.Label(new Rect(x + tw + 12f, y + (36f - k.y) / 2f, k.x, k.y), "L", skin.KeyCap);
            y += 44f;
            Rect list = new Rect(r.x + 8f, y, r.width - 16f, r.yMax - 12f - y);
            float cw = list.width - 18f;
            if (focusName)
            {
                rightScroll.y = 0f;
            }
            if (scrollToChecks && Event.current.type == EventType.Layout)
            {
                rightScroll.y = checksY;
                scrollToChecks = false;
            }
            rightScroll = GUI.BeginScrollView(list, rightScroll, new Rect(0, 0, cw, Math.Max(list.height, levelContentH)), false, false, GUIStyle.none, GUI.skin.verticalScrollbar);
            tipClip = list;
            float px = 6f;
            float pw = cw - 12f;
            float cy = 0f;
            cy = BasicsGui(px, pw, cy);
            cy = MovementGui(px, pw, cy);
            cy = InstructionsGui(px, pw, cy);
            cy = AddonListGui(px, pw, cy);
            cy = RecipesGui(px, pw, cy);
            if (Event.current.type == EventType.Repaint)
            {
                checksY = cy;
            }
            cy = ChecksGui(px, pw, cy);
            GUI.EndScrollView();
            tipClip = Screenful;
            if (Event.current.type == EventType.Repaint)
            {
                levelContentH = cy + 12f;
            }
        }

        private float BasicsGui(float x, float w, float y)
        {
            LevelFile l = model.Level;
            Heading(new Rect(x, y, w, 26f), "NAME");
            y += 28f;
            GUI.SetNextControlName("swofty.name");
            Rect nameRect = new Rect(x, y, w, 40f);
            NoteField(nameRect);
            string name = GUI.TextField(nameRect, l.Name ?? string.Empty, 60, skin.FieldLine);
            Tip(nameRect, "The name players see in the Levels tab", "L");
            if (focusName)
            {
                GUI.FocusControl("swofty.name");
                focusName = false;
            }
            if (name != l.Name)
            {
                model.Change("name", () => { model.Level.Name = name; return true; });
            }
            y += 48f;
            Heading(new Rect(x, y, w, 26f), "DESCRIPTION");
            y += 28f;
            GUI.SetNextControlName("swofty.description");
            NoteField(new Rect(x, y, w, 84f));
            string description = GUI.TextArea(new Rect(x, y, w, 84f), l.Description ?? string.Empty, 280, skin.Field);
            if (description != l.Description)
            {
                model.Change("description", () => { model.Level.Description = description; return true; });
            }
            y += 92f;
            Heading(new Rect(x, y, w, 26f), "BASE KITCHEN");
            y += 28f;
            FitLabel(new Rect(x, y, w, 26f), l.Base.Title + "  (" + l.Base.Scene + ")", Aligned(skin.Label, TextAnchor.MiddleLeft));
            y += 32f;
            Heading(new Rect(x, y, w, 26f), "PLAYERS");
            y += 28f;
            for (int n = 1; n <= 4; n++)
            {
                bool inRange = n >= l.Players.Min && n <= l.Players.Max;
                int pick = n;
                if (KeyButton(new Rect(x + (n - 1) * 52f, y, 46f, 40f), n.ToString(), null, inRange ? "Take " + n + (n == 1 ? " player" : " players") + " off the range" : "Let " + n + (n == 1 ? " player" : " players") + " play it", inRange ? skin.Selected : skin.Soft))
                {
                    model.Change(() => Players(model.Level.Players, pick));
                    GUIUtility.ExitGUI();
                }
            }
            string range = l.Players.Min == l.Players.Max ? l.Players.Min + " only" : l.Players.Min + " to " + l.Players.Max;
            FitLabel(new Rect(x + 4f * 52f + 6f, y, w - 4f * 52f - 6f, 40f), range, Aligned(skin.Small, TextAnchor.MiddleLeft));
            y += 48f;
            Heading(new Rect(x, y, w, 26f), "TIME LIMIT");
            y += 28f;
            if (KeyButton(new Rect(x, y, 70f, 40f), "-30s", null, "30 seconds less", skin.Soft))
            {
                model.Change("time", () => { model.Level.TimeLimit = Math.Max(LevelFile.MinTimeLimit, model.Level.TimeLimit - 30); return true; });
                GUIUtility.ExitGUI();
            }
            GUI.Label(new Rect(x + 76f, y, 92f, 40f), (l.TimeLimit / 60) + ":" + (l.TimeLimit % 60).ToString("00"), Aligned(skin.CardTitle, TextAnchor.MiddleCenter));
            if (KeyButton(new Rect(x + 174f, y, 70f, 40f), "+30s", null, "30 seconds more", skin.Soft))
            {
                model.Change("time", () => { model.Level.TimeLimit = Math.Min(LevelFile.MaxTimeLimit, model.Level.TimeLimit + 30); return true; });
                GUIUtility.ExitGUI();
            }
            y += 48f;
            return y;
        }

        private static bool Players(LevelPlayers p, int n)
        {
            if (n < p.Min)
            {
                p.Min = n;
            }
            else if (n > p.Max)
            {
                p.Max = n;
            }
            else if (n == p.Min && n < p.Max)
            {
                p.Min = n + 1;
            }
            else if (n == p.Max && n > p.Min)
            {
                p.Max = n - 1;
            }
            else
            {
                return false;
            }
            return true;
        }

        private List<ContentEntry> Movements()
        {
            return content.FindAll(e => e.Kind == ContentKind.Movement);
        }

        private float MovementGui(float x, float w, float y)
        {
            Heading(new Rect(x, y, w, 26f), "MOVEMENT");
            y += 28f;
            List<ContentEntry> moves = Movements();
            string current = model.Level.Layout.Movement;
            ContentEntry on = ContentOf(current);
            string name = current == null ? "Normal" : on != null ? on.Name : KitchenFacts.Pretty(current.Substring(current.IndexOf('/') + 1));
            string sub = current == null ? "The game's own handling" : on != null ? "From " + on.AddonName : "Its addon isn't loaded";
            if (moves.Count == 0 && current == null)
            {
                FitLabel(new Rect(x, y, w, 26f), "Normal", Aligned(skin.LabelBold, TextAnchor.MiddleLeft));
                y += 26f;
                Rect note = new Rect(x, y, w, skin.Small.CalcHeight(new GUIContent(MovementNote), w));
                GUI.Label(note, MovementNote, skin.Small);
                return y + note.height + 10f;
            }
            return Stepper(x, w, y, name, sub, on == null && current != null, "movement type", StepMovement);
        }

        private float Stepper(float x, float w, float y, string name, string sub, bool lost, string what, Action<int> step)
        {
            if (KeyButton(new Rect(x, y, 40f, 44f), "<", null, "Previous " + what, skin.Soft))
            {
                step(-1);
                GUIUtility.ExitGUI();
            }
            Rect mid = new Rect(x + 48f, y, w - 96f, 44f);
            GUI.Box(mid, GUIContent.none, skin.Field);
            FitLabel(new Rect(mid.x + 10f, mid.y + 2f, mid.width - 20f, 22f), name, Aligned(skin.LabelBold, TextAnchor.MiddleCenter));
            FitLabel(new Rect(mid.x + 10f, mid.y + 22f, mid.width - 20f, 20f), sub, Aligned(lost ? skin.Problem : skin.Small, TextAnchor.MiddleCenter));
            if (KeyButton(new Rect(x + w - 40f, y, 40f, 44f), ">", null, "Next " + what, skin.Soft))
            {
                step(1);
                GUIUtility.ExitGUI();
            }
            return y + 54f;
        }

        private const string MovementNote = "Addons with movement types (ice, speed boosts) add more here.";

        private void StepMovement(int by)
        {
            List<string> ids = new List<string> { null };
            foreach (ContentEntry e in Movements())
            {
                ids.Add(e.Id);
            }
            int at = Math.Max(0, ids.IndexOf(model.Level.Layout.Movement));
            string next = ids[((at + by) % ids.Count + ids.Count) % ids.Count];
            model.Change(() =>
            {
                model.Level.Layout.Movement = next;
                model.NeedAddon(next);
                return true;
            });
        }

        private const string OwnPages = "";
        private const string InstructionsNote = "A popup before the round, like the game's own how-to-cook one. Write your own pages, or pick an addon's, which can have pictures.";

        private LevelInstructions ownInstructions;

        private float InstructionsGui(float x, float w, float y)
        {
            Heading(new Rect(x, y, w, 26f), "INSTRUCTIONS");
            y += 28f;
            LevelInstructions now = model.Level.Instructions;
            ContentEntry on = now == null || !now.IsSet ? null : ContentOf(now.Set);
            string name;
            string sub;
            if (now == null)
            {
                name = "None";
                sub = "No popup before the round";
            }
            else if (!now.IsSet)
            {
                name = "Your own pages";
                sub = Count(now.Pages.Count, "page") + " of text";
            }
            else if (on != null)
            {
                InstructionsDefinition set = (InstructionsDefinition)on.Item.Definition;
                name = on.Name;
                sub = "From " + on.AddonName + ", " + Count(set.Pages.Count, "page");
            }
            else
            {
                name = KitchenFacts.Pretty(now.Set.Substring(now.Set.IndexOf('/') + 1));
                sub = "Its addon isn't loaded";
            }
            y = Stepper(x, w, y, name, sub, now != null && now.IsSet && on == null, "instructions", StepInstructions);
            if (now == null)
            {
                Rect note = new Rect(x, y - 4f, w, skin.Small.CalcHeight(new GUIContent(InstructionsNote), w));
                GUI.Label(note, InstructionsNote, skin.Small);
                return y + note.height + 6f;
            }
            return now.IsSet ? y : OwnPagesGui(x, w, y, now);
        }

        private static string Count(int n, string thing)
        {
            return n + " " + thing + (n == 1 ? string.Empty : "s");
        }

        private float OwnPagesGui(float x, float w, float y, LevelInstructions own)
        {
            y = Caption(x, w, y, "Title");
            string title = InstructionsField(new Rect(x, y, w, 40f), "swofty.instr-title", own.Title, InstructionsDefinition.MaxTitle, model.Level.Name, "The popup's title; the level's name when empty");
            if (title != own.Title)
            {
                model.Change("instr-title", () => { model.Level.Instructions.Title = title; return true; });
            }
            y += 46f;
            y = Caption(x, w, y, "Label on the paper note");
            string label = InstructionsField(new Rect(x, y, w, 40f), "swofty.instr-label", own.Label, InstructionsDefinition.MaxLabel, "New recipe", "The note pinned to the corner; the game's NEW RECIPE when empty");
            if (label != own.Label)
            {
                model.Change("instr-label", () => { model.Level.Instructions.Label = label; return true; });
            }
            y += 50f;
            for (int i = 0; i < own.Pages.Count; i++)
            {
                InstructionsPage page = own.Pages[i];
                int at = i;
                FitLabel(new Rect(x, y, w - 50f, 32f), "PAGE " + (i + 1), Aligned(skin.LabelBold, TextAnchor.MiddleLeft));
                if (own.Pages.Count > 1 && KeyButton(new Rect(x + w - 44f, y - 2f, 44f, 36f), "X", null, "Take this page out", skin.Soft))
                {
                    model.Change(() => { model.Level.Instructions.Pages.RemoveAt(at); return true; });
                    GUIUtility.ExitGUI();
                }
                y += 34f;
                y = Caption(x, w, y, "Its own title");
                string pageTitle = InstructionsField(new Rect(x, y, w, 40f), "swofty.instr-page-title-" + i, page.Title, InstructionsDefinition.MaxTitle, "Same title", "This page's own title; the popup's title when empty");
                if (pageTitle != page.Title)
                {
                    model.Change("instr-page-title-" + i, () => SetPage(at, model.Level.Instructions.Pages[at].Text, pageTitle));
                }
                y += 46f;
                y = Caption(x, w, y, "What it says");
                Rect textRect = new Rect(x, y, w, 84f);
                GUI.SetNextControlName("swofty.instr-page-" + i);
                NoteField(textRect);
                string text = GUI.TextArea(textRect, page.Text ?? string.Empty, InstructionsDefinition.MaxText, skin.Field);
                if (string.IsNullOrEmpty(page.Text) && GUI.GetNameOfFocusedControl() != "swofty.instr-page-" + i)
                {
                    GUI.Label(new Rect(textRect.x + 12f, textRect.y, textRect.width - 24f, 40f), "What to do on this page", skin.Placeholder);
                }
                if (text != (page.Text ?? string.Empty))
                {
                    model.Change("instr-page-" + i, () => SetPage(at, text, model.Level.Instructions.Pages[at].Title));
                }
                y += 92f;
            }
            if (own.Pages.Count < InstructionsDefinition.MaxPages)
            {
                if (KeyButton(new Rect(x, y + 2f, w, 42f), "+ ADD A PAGE", null, "Players hold the button to turn to the next page", skin.Soft))
                {
                    model.Change(() => { model.Level.Instructions.Pages.Add(new InstructionsPage(string.Empty, null, null)); return true; });
                    GUIUtility.ExitGUI();
                }
                y += 54f;
            }
            return y + 4f;
        }

        private float Caption(float x, float w, float y, string text)
        {
            FitLabel(new Rect(x, y, w, 20f), text, Aligned(skin.Small, TextAnchor.MiddleLeft));
            return y + 22f;
        }

        private string InstructionsField(Rect r, string control, string value, int max, string empty, string tooltip)
        {
            GUI.SetNextControlName(control);
            NoteField(r);
            string typed = GUI.TextField(r, value ?? string.Empty, max, skin.FieldLine);
            Tip(r, tooltip, null);
            if (string.IsNullOrEmpty(value) && GUI.GetNameOfFocusedControl() != control && !string.IsNullOrEmpty(empty))
            {
                GUI.Label(new Rect(r.x + 12f, r.y, r.width - 24f, r.height), empty, skin.Placeholder);
            }
            return typed.Length == 0 ? null : typed;
        }

        private bool SetPage(int at, string text, string title)
        {
            model.Level.Instructions.Pages[at] = new InstructionsPage(text, null, title);
            return true;
        }

        private void StepInstructions(int by)
        {
            List<string> ids = new List<string> { null, OwnPages };
            foreach (ContentEntry e in content)
            {
                if (e.Kind == ContentKind.Instructions)
                {
                    ids.Add(e.Id);
                }
            }
            LevelInstructions now = model.Level.Instructions;
            int at = Math.Max(0, ids.IndexOf(now == null ? null : now.IsSet ? now.Set : OwnPages));
            string next = ids[((at + by) % ids.Count + ids.Count) % ids.Count];
            if (now != null && !now.IsSet)
            {
                ownInstructions = now.Clone();
            }
            model.Change(() =>
            {
                if (next == null)
                {
                    model.Level.Instructions = null;
                }
                else if (next == OwnPages)
                {
                    model.Level.Instructions = ownInstructions != null ? ownInstructions.Clone() : FirstPage();
                }
                else
                {
                    model.Level.Instructions = LevelInstructions.OfSet(next);
                    model.NeedAddon(next);
                }
                return true;
            });
        }

        private static LevelInstructions FirstPage()
        {
            LevelInstructions own = new LevelInstructions();
            own.Pages.Add(new InstructionsPage(string.Empty, null, null));
            return own;
        }

        private float AddonListGui(float x, float w, float y)
        {
            Heading(new Rect(x, y + 7f, w - 150f, 26f), "ADDONS");
            if (KeyButton(new Rect(x + w - 144f, y, 144f, 40f), "CHOOSE", "U", "Pick the addons this level uses", skin.Soft))
            {
                OpenAddons();
                GUIUtility.ExitGUI();
            }
            y += 46f;
            List<MissingAddon> missing = LevelAddons.Missing(model.Level, Runtime.Addons);
            if (model.Level.Addons.Count == 0)
            {
                string none = "None. Choose one to place its foods and stations.";
                float h = skin.Small.CalcHeight(new GUIContent(none), w);
                GUI.Label(new Rect(x, y, w, h), none, skin.Small);
                return y + h + 10f;
            }
            foreach (LevelAddon a in model.Level.Addons)
            {
                bool gone = missing.Exists(m => m.Wanted.Id == a.Id);
                int uses = model.AddonUses(a.Id);
                FitLabel(new Rect(x, y, w, 24f), (string.IsNullOrEmpty(a.Name) ? a.Id : a.Name) + "  " + a.Version, Aligned(skin.LabelBold, TextAnchor.MiddleLeft));
                string line = gone ? "Missing: get it from Discover in Swofty Launcher" : uses == 0 ? "On, not used yet" : "On, used " + uses + (uses == 1 ? " time" : " times");
                FitLabel(new Rect(x, y + 24f, w, 20f), line, Aligned(gone ? skin.Problem : skin.Small, TextAnchor.MiddleLeft));
                y += 50f;
            }
            return y + 4f;
        }

        private Recipe FindRecipe(string order)
        {
            foreach (Recipe r in recipes)
            {
                if (r.Order == order)
                {
                    return r;
                }
            }
            return null;
        }

        private string MenuTitle(string key)
        {
            RecipeSpec spec = model.Level.Layout.FindCustom(key);
            if (spec != null)
            {
                return string.IsNullOrEmpty(spec.Name) ? spec.Id : spec.Name;
            }
            Recipe info = FindRecipe(key);
            return info != null ? info.Title : model.Facts.Title(key);
        }

        private float RecipesGui(float x, float w, float y)
        {
            LevelFile l = model.Level;
            Heading(new Rect(x, y + 7f, w - 170f, 26f), "RECIPES");
            if (KeyButton(new Rect(x + w - 164f, y, 164f, 40f), "+ CUSTOM", "N", "Make a recipe of your own from the kitchen's ingredients", skin.Soft))
            {
                OpenRecipe(null);
                GUIUtility.ExitGUI();
            }
            y += 46f;
            if (l.Layout.Recipes.Count == 0)
            {
                GUI.Label(new Rect(x, y, w, 22f), "The base level's orders:", Aligned(skin.Small, TextAnchor.MiddleLeft));
                y += 24f;
                foreach (string order in model.Facts.BaseRecipes)
                {
                    y = RecipeRow(x, w, y, order, null);
                }
            }
            else
            {
                foreach (LevelRecipe r in new List<LevelRecipe>(l.Layout.Recipes))
                {
                    y = RecipeRow(x, w, y, r.Key, r);
                }
            }
            if (KeyButton(new Rect(x, y + 2f, w, 42f), "+ ADD A RECIPE", null, "Add one of the game's recipes, an addon's, or one of yours", skin.Soft))
            {
                OpenRecipeList();
                GUIUtility.ExitGUI();
            }
            return y + 54f;
        }

        private float RecipeRow(float x, float w, float y, string key, LevelRecipe recipe)
        {
            List<string> missing = model.Missing(key);
            RecipeSpec spec = model.Level.Layout.FindCustom(key);
            float ix = Icons(x, y + 3f, key, 3);
            GUIStyle nameStyle = Aligned(missing.Count > 0 ? skin.Problem : skin.LabelBold, TextAnchor.MiddleLeft);
            string tag = spec != null ? "  (yours)" : LevelFile.AddonOf(key) != null ? "  (addon)" : string.Empty;
            FitLabel(new Rect(ix + 4f, y, x + w - ix - 4f, 30f), MenuTitle(key) + tag, nameStyle);
            y += 32f;
            if (missing.Count > 0)
            {
                string text = "Needs: " + string.Join(", ", missing.ToArray());
                float h = skin.Warning.CalcHeight(new GUIContent(text), w);
                GUI.Label(new Rect(x, y, w, h), text, skin.Warning);
                y += h + 2f;
            }
            if (recipe != null)
            {
                string k = key;
                FitLabel(new Rect(x, y, 70f, 40f), "How often", Aligned(skin.Small, TextAnchor.MiddleLeft));
                if (KeyButton(new Rect(x + 74f, y, 40f, 40f), "-", null, "Order it less often", skin.Soft))
                {
                    model.Change(() => Weight(k, -0.5f));
                    GUIUtility.ExitGUI();
                }
                GUI.Label(new Rect(x + 116f, y, 48f, 40f), "x" + recipe.Weight.ToString("0.#"), Aligned(skin.LabelBold, TextAnchor.MiddleCenter));
                if (KeyButton(new Rect(x + 166f, y, 40f, 40f), "+", null, "Order it more often", skin.Soft))
                {
                    model.Change(() => Weight(k, 0.5f));
                    GUIUtility.ExitGUI();
                }
                float bx = x + w;
                bx -= 44f;
                if (KeyButton(new Rect(bx, y, 44f, 40f), "X", null, "Take it off the menu", skin.Soft))
                {
                    model.Change(() => model.Level.Layout.Recipes.RemoveAll(r => r.Key == k) > 0);
                    GUIUtility.ExitGUI();
                }
                if (spec != null)
                {
                    bx -= 76f;
                    if (KeyButton(new Rect(bx, y, 70f, 40f), "EDIT", null, "Change this recipe", skin.Soft))
                    {
                        OpenRecipe(k);
                        GUIUtility.ExitGUI();
                    }
                }
                y += 46f;
            }
            return y + 6f;
        }

        private bool Weight(string key, float by)
        {
            LevelRecipe r = model.Level.Layout.Recipes.Find(x => x.Key == key);
            if (r == null)
            {
                return false;
            }
            r.Weight = Mathf.Clamp(r.Weight + by, 0.5f, 10f);
            return true;
        }

        private List<string> NeedsOf(string key)
        {
            RecipeSpec spec = model.Level.Layout.FindCustom(key);
            if (spec == null && LevelFile.AddonOf(key) != null)
            {
                ContentItem item = Swofty.Overcooked2.Content.Content.Find(key);
                spec = item == null ? null : item.Definition as RecipeSpec;
            }
            if (spec != null)
            {
                List<string> needs = new List<string>();
                foreach (RecipePart p in spec.Parts)
                {
                    needs.Add(p.Ingredient);
                }
                return needs;
            }
            Recipe r = FindRecipe(key);
            return r == null ? new List<string>() : r.Needs;
        }

        private float Icons(float x, float y, string key, int most)
        {
            int shown = 0;
            foreach (string n in NeedsOf(key))
            {
                if (shown++ >= most)
                {
                    break;
                }
                Rect ic = new Rect(x, y, 24f, 24f);
                EditorIcon icon = n == null ? null : FoodIcon(n);
                if (icon != null)
                {
                    icon.Draw(ic);
                }
                else
                {
                    GUI.Box(ic, GUIContent.none, skin.Tile);
                }
                x += 26f;
            }
            return x;
        }

        private float ChecksGui(float x, float w, float y)
        {
            Heading(new Rect(x, y, w, 26f), "CHECKS");
            y += 30f;
            if (problems.Count == 0)
            {
                string ok = "Ready to play: serving hatch, plates and every ingredient are here.";
                float h = skin.Good.CalcHeight(new GUIContent(ok), w);
                GUI.Label(new Rect(x, y, w, h), ok, skin.Good);
                return y + h + 6f;
            }
            foreach (LevelProblem p in problems)
            {
                GUIStyle s = p.Serious ? skin.Problem : skin.Warning;
                string text = (p.Serious ? "! " : "- ") + p.Text;
                float h = s.CalcHeight(new GUIContent(text), w);
                GUI.Label(new Rect(x, y, w, h), text, s);
                y += h + 4f;
            }
            return y + 4f;
        }

        private void InspectorCard()
        {
            if (!showCard || model == null || scan == null)
            {
                return;
            }
            Thing t = carried != null ? null : Selected();
            if (carried == null && t == null)
            {
                return;
            }
            Camera cam = Camera.main;
            if (cam == null)
            {
                return;
            }
            int gx = carried != null ? cx : t.X;
            int gz = carried != null ? cz : t.Z;
            Vector3 sp = cam.WorldToScreenPoint(scan.PosOf(gx, gz, scan.FloorY + 0.6f) - pan);
            if (sp.z <= 0f)
            {
                return;
            }
            float scale = Scale;
            Vector2 at = new Vector2(sp.x / scale, (Screen.height - sp.y) / scale);
            const float width = 320f;
            bool panels = panelT > 0.5f;
            float minX = (panels ? palRect.xMax : 0f) + 12f;
            float maxX = (panels ? levelRect.x : W) - 12f;
            float x = at.x + 64f;
            if (x + width > maxX)
            {
                x = at.x - 64f - width;
            }
            x = Mathf.Clamp(x, minX, Math.Max(minX, maxX - width));
            float y = Mathf.Clamp(at.y - cardH / 2f, TopY, Math.Max(TopY, H - StatusHeight - 24f - cardH));
            Rect r = new Rect(x, y, width, cardH);
            Block(r);
            Backing(r, skin.Panel);
            float h = carried != null ? CarryCard(r) : ThingCard(r, t);
            if (Event.current.type == EventType.Repaint)
            {
                cardH = h;
            }
        }

        private float CardHeader(Rect r, float y, string caption, string kind, string item, string line, bool close)
        {
            float x = r.x + 14f;
            float w = r.width - 28f;
            Heading(new Rect(x, y, w - (close ? 48f : 0f), 26f), caption);
            if (close && KeyButton(new Rect(r.xMax - 14f - 40f, y - 6f, 40f, 40f), "X", null, "Deselect", skin.Soft, "Esc"))
            {
                hasSel = false;
                GUIUtility.ExitGUI();
            }
            y += 36f;
            Rect ic = new Rect(x, y, 56f, 56f);
            GUI.Box(ic, GUIContent.none, skin.Tile);
            EditorIcon icon = IconFor(kind, item);
            if (icon != null)
            {
                icon.Draw(new Rect(ic.x + 5f, ic.y + 5f, ic.width - 10f, ic.height - 10f));
            }
            FitLabel(new Rect(x + 66f, y, w - 66f, 32f), LevelEditModel.Label(kind, item, model.Facts), Aligned(skin.CardTitle, TextAnchor.MiddleLeft));
            FitLabel(new Rect(x + 66f, y + 32f, w - 66f, 22f), line, Aligned(skin.Small, TextAnchor.MiddleLeft));
            return y + 66f;
        }

        private float CarryCard(Rect r)
        {
            float y = CardHeader(r, r.y + 14f, "CARRYING", carried.Kind, carried.Item, "Facing " + carried.Rot, false);
            KeyRow(new Rect(r.x + 14f, y, r.width - 28f, 30f), skin.KeyCap, skin.Small, new[] { "Enter", "put down" }, new[] { "R", "turn" }, new[] { "Esc", "put back" });
            return y + 44f - r.y;
        }

        private float ThingCard(Rect r, Thing t)
        {
            float x = r.x + 14f;
            float w = r.width - 28f;
            float y = CardHeader(r, r.y + 14f, t.Placed ? "PLACED BY YOU" : "FROM THE BASE KITCHEN", t.Kind.Name, t.Item, "Cell " + t.X + ", " + t.Z + ", facing " + t.Rot, true);
            GUI.Label(new Rect(x, y, 70f, 40f), "MOVE", Aligned(skin.Small, TextAnchor.MiddleLeft));
            string[] glyphs = { "<", "^", "v", ">" };
            string[] tips = { "One cell left", "One cell up", "One cell down", "One cell right" };
            int[][] steps = { new[] { -rightDx, -rightDz }, new[] { upDx, upDz }, new[] { -upDx, -upDz }, new[] { rightDx, rightDz } };
            for (int i = 0; i < 4; i++)
            {
                if (KeyButton(new Rect(x + 70f + i * 48f, y, 44f, 40f), glyphs[i], null, tips[i], skin.Soft))
                {
                    Nudge(t, steps[i][0], steps[i][1]);
                    GUIUtility.ExitGUI();
                }
            }
            y += 46f;
            GUI.Label(new Rect(x, y, 70f, 40f), "TURN", Aligned(skin.Small, TextAnchor.MiddleLeft));
            float half = (w - 70f - 6f) / 2f;
            if (KeyButton(new Rect(x + 70f, y, half, 40f), "LEFT", null, "Turn it anticlockwise", skin.Soft, "Shift+R"))
            {
                model.Rotate(t.X, t.Z, t.Kind.Layer, -90);
                GUIUtility.ExitGUI();
            }
            if (KeyButton(new Rect(x + 76f + half, y, half, 40f), "RIGHT", null, "Turn it clockwise", skin.Soft, "R"))
            {
                model.Rotate(t.X, t.Z, t.Kind.Layer, 90);
                GUIUtility.ExitGUI();
            }
            y += 46f;
            if (t.Kind.Name == "crate" && scan.Ingredients.Count > 0)
            {
                GUI.Label(new Rect(x, y, 70f, 40f), "FOOD", Aligned(skin.Small, TextAnchor.MiddleLeft));
                List<string> items = new List<string>(scan.Ingredients.Keys);
                int at = Math.Max(0, items.IndexOf(t.Item));
                if (KeyButton(new Rect(x + 70f, y, 40f, 40f), "<", null, "Previous ingredient", skin.Soft))
                {
                    string next = items[(at - 1 + items.Count) % items.Count];
                    model.Edit(t.X, t.Z, t.Kind.Layer, p => p.Item = next);
                    GUIUtility.ExitGUI();
                }
                Rect ic = new Rect(x + 116f, y + 4f, 32f, 32f);
                EditorIcon icon = IconFor("crate", t.Item);
                if (icon != null)
                {
                    icon.Draw(ic);
                }
                FitLabel(new Rect(x + 152f, y, w - 152f - 46f, 40f), model.Facts.Title(t.Item), Aligned(skin.LabelBold, TextAnchor.MiddleLeft));
                if (KeyButton(new Rect(x + w - 40f, y, 40f, 40f), ">", null, "Next ingredient", skin.Soft))
                {
                    string next = items[(at + 1) % items.Count];
                    model.Edit(t.X, t.Z, t.Kind.Layer, p => p.Item = next);
                    GUIUtility.ExitGUI();
                }
                y += 46f;
            }
            if (t.Kind.Layer == KindLayer.Station)
            {
                Thing on = model.At(t.X, t.Z, KindLayer.Item);
                if (on != null)
                {
                    FitLabel(new Rect(x, y, w - 100f, 40f), "Holds a " + model.Label(on).ToLowerInvariant(), Aligned(skin.Label, TextAnchor.MiddleLeft));
                    if (KeyButton(new Rect(x + w - 94f, y, 94f, 40f), "SELECT", null, "Select the " + model.Label(on).ToLowerInvariant(), skin.Soft))
                    {
                        Select(on.X, on.Z, KindLayer.Item);
                        GUIUtility.ExitGUI();
                    }
                    y += 46f;
                }
            }
            else
            {
                Thing under = model.At(t.X, t.Z, KindLayer.Station);
                if (under != null)
                {
                    FitLabel(new Rect(x, y, w - 100f, 40f), "On a " + model.Label(under).ToLowerInvariant(), Aligned(skin.Label, TextAnchor.MiddleLeft));
                    if (KeyButton(new Rect(x + w - 94f, y, 94f, 40f), "SELECT", null, "Select the " + model.Label(under).ToLowerInvariant() + " under it", skin.Soft))
                    {
                        Select(under.X, under.Z, KindLayer.Station);
                        GUIUtility.ExitGUI();
                    }
                    y += 46f;
                }
            }
            y += 4f;
            float bw = (w - 8f) / 2f;
            if (KeyButton(new Rect(x, y, bw, 42f), "PICK UP", "M", "Carry it to another cell", skin.Soft))
            {
                cx = t.X;
                cz = t.Z;
                PickUp(t.X, t.Z);
                GUIUtility.ExitGUI();
            }
            if (KeyButton(new Rect(x + bw + 8f, y, bw, 42f), "COPY", "Ctrl+C", "Copy it into the brush", skin.Soft))
            {
                cx = t.X;
                cz = t.Z;
                Copy();
                GUIUtility.ExitGUI();
            }
            y += 48f;
            if (KeyButton(new Rect(x, y, w, 42f), "REMOVE", "Del", "Take it out of the kitchen", skin.Danger))
            {
                if (model.Remove(t.X, t.Z) != null)
                {
                    hasSel = false;
                }
                GUIUtility.ExitGUI();
            }
            y += 50f;
            return y - r.y + 4f;
        }

        private void Nudge(Thing t, int dx, int dz)
        {
            int tx = t.X + dx;
            int tz = t.Z + dz;
            LevelPlacement p = t.ToPlacement();
            p.X = tx;
            p.Z = tz;
            Fit fit = model.CanPlace(p);
            if (!fit.Ok)
            {
                Toast("Can't move there: " + fit.Reason, true);
                return;
            }
            if (model.Move(t.X, t.Z, t.Kind.Layer, tx, tz))
            {
                Select(tx, tz, t.Kind.Layer);
                cx = tx;
                cz = tz;
            }
        }

        private void StatusBar()
        {
            Rect r = new Rect(12f, H - StatusHeight - 12f, W - 24f, StatusHeight);
            Block(r);
            Backing(r, skin.Bar);
            float x = r.x + 16f;
            x = Segment(x, r, "CELL", cursorOnGrid ? cx + ", " + cz : "-", 128f);
            string tool = carried != null ? "CARRY " + LevelEditModel.Label(carried.Kind, carried.Item, model.Facts)
                : dragging ? "MOVING"
                : brush != null ? "PAINT " + LevelEditModel.Label(brush.Kind, brush.Item, model.Facts)
                : "SELECT";
            x = Segment(x, r, "TOOL", tool, Math.Min(330f, Math.Max(200f, W * 0.2f)));
            string state = model.Dirty ? "UNSAVED" : string.IsNullOrEmpty(model.Level.Id) ? "NEW" : "SAVED v" + model.Level.Version;
            Color old = GUI.contentColor;
            GUI.contentColor = model.Dirty ? new Color(1f, 0.72f, 0.4f) : new Color(0.65f, 0.95f, 0.6f);
            x = Segment(x, r, "LEVEL", state, 176f);
            GUI.contentColor = old;
            int serious = Serious().Count;
            if (problems.Count > 0)
            {
                string label = (serious > 0 ? "! " : string.Empty) + problems.Count + (problems.Count == 1 ? " CHECK" : " CHECKS");
                Rect chip = new Rect(x, r.y + 6f, 140f, 40f);
                if (KeyButton(chip, label, null, "Show the checks in the level settings", serious > 0 ? skin.Danger : skin.Chip))
                {
                    panelsOpen = true;
                    scrollToChecks = true;
                    GUIUtility.ExitGUI();
                }
                x += 152f;
            }
            HintRow(new Rect(x, r.y, r.xMax - x - 12f, r.height), Hints());
        }

        private float Segment(float x, Rect bar, string label, string value, float width)
        {
            GUIStyle text = Aligned(skin.BarText, TextAnchor.MiddleLeft);
            float lw = text.CalcSize(new GUIContent(label)).x + 8f;
            GUI.Label(new Rect(x, bar.y, lw, bar.height), label, text);
            FitLabel(new Rect(x + lw, bar.y, width - lw - 12f, bar.height), value, Aligned(skin.BarStrong, TextAnchor.MiddleLeft));
            return x + width;
        }

        private void HintRow(Rect r, List<string[]> hints)
        {
            GUIStyle text = Aligned(skin.BarText, TextAnchor.MiddleLeft);
            float x = r.x;
            foreach (string[] h in hints)
            {
                Vector2 k = skin.KeyCapLight.CalcSize(new GUIContent(h[0]));
                float tw = text.CalcSize(new GUIContent(h[1])).x;
                if (x + k.x + 8f + tw > r.xMax)
                {
                    break;
                }
                GUI.Label(new Rect(x, r.y + (r.height - k.y) / 2f, k.x, k.y), h[0], skin.KeyCapLight);
                x += k.x + 8f;
                GUI.Label(new Rect(x, r.y, tw + 2f, r.height), h[1], text);
                x += tw + 22f;
            }
        }

        private List<string[]> Hints()
        {
            List<string[]> hints = new List<string[]>();
            if (carried != null)
            {
                hints.Add(new[] { "Enter", "put down" });
                hints.Add(new[] { "R", "turn" });
                hints.Add(new[] { "Esc", "put back" });
            }
            else if (brush != null)
            {
                hints.Add(new[] { "Enter", "place" });
                hints.Add(new[] { "R", "turn" });
                hints.Add(new[] { "Q E", "next object" });
                hints.Add(new[] { "V", "select tool" });
            }
            else if (cursorOnGrid && model.Top(cx, cz) != null)
            {
                hints.Add(new[] { "Enter", "pick up" });
                hints.Add(new[] { "Del", "remove" });
                hints.Add(new[] { "R", "turn" });
                hints.Add(new[] { "Ctrl+C", "copy" });
            }
            else
            {
                hints.Add(new[] { "1-9", "pick an object" });
                hints.Add(new[] { "C", "chef start" });
            }
            if (model.Dirty)
            {
                hints.Add(new[] { "Ctrl+S", "save" });
            }
            hints.Add(new[] { "F1", "all keys" });
            return hints;
        }

        private void WorldLabels()
        {
            Camera cam = Camera.main;
            if (cam == null)
            {
                return;
            }
            float scale = Scale;
            for (int i = 0; i < model.Level.Layout.Chefs.Count; i++)
            {
                LevelCell c = model.Level.Layout.Chefs[i];
                Vector3 p = cam.WorldToScreenPoint(scan.PosOf(c.X, c.Z, scan.FloorY + 0.3f) - pan);
                if (p.z > 0f)
                {
                    GUI.Label(new Rect(p.x / scale - 22f, (Screen.height - p.y) / scale - 14f, 44f, 28f), "P" + (i + 1), skin.Tag);
                }
            }
            foreach (LevelPlacement placed in model.Level.Layout.Place)
            {
                bool kind = LevelKinds.IsContent(placed.Kind);
                if (!kind && LevelFile.AddonOf(placed.Item) == null)
                {
                    continue;
                }
                Vector3 p = cam.WorldToScreenPoint(scan.PosOf(placed.X, placed.Z, scan.FloorY + 1.2f) - pan);
                if (p.z <= 0f)
                {
                    continue;
                }
                EditorIcon icon = kind ? IconFor(placed.Kind, null) : FoodIcon(placed.Item);
                Rect tag = new Rect(p.x / scale - 17f, (Screen.height - p.y) / scale - 17f, 34f, 34f);
                GUI.Label(tag, GUIContent.none, skin.Tag);
                if (icon != null)
                {
                    icon.Draw(new Rect(tag.x + 4f, tag.y + 4f, 26f, 26f));
                }
            }
            if (!cursorOnGrid || modal != Modal.None)
            {
                return;
            }
            Fit fit;
            LevelPlacement pl = PreviewPlacement(out fit);
            if (pl == null || fit.Kind == FitKind.Free)
            {
                return;
            }
            Vector3 s = cam.WorldToScreenPoint(scan.PosOf(cx, cz, scan.FloorY + 1.6f) - pan);
            if (s.z <= 0f)
            {
                return;
            }
            string text = fit.Kind == FitKind.Blocked ? "Can't: " + fit.Reason : "Replaces " + fit.Reason.Replace("replaces the ", string.Empty);
            Vector2 size = skin.Tag.CalcSize(new GUIContent(text));
            Color old = GUI.backgroundColor;
            GUI.backgroundColor = fit.Kind == FitKind.Blocked ? new Color(1f, 0.45f, 0.4f) : new Color(1f, 0.85f, 0.5f);
            GUI.Label(new Rect(s.x / scale - size.x / 2f, (Screen.height - s.y) / scale - size.y, size.x, size.y), text, skin.Tag);
            GUI.backgroundColor = old;
        }

        private void ToastGui()
        {
            float age = Time.realtimeSinceStartup - toastAt;
            if (toast == null || age > 4f)
            {
                return;
            }
            float alpha = Mathf.Clamp01(Math.Min(age * 6f, (4f - age) * 2f));
            Color old = GUI.color;
            GUI.color = new Color(1f, 1f, 1f, alpha * old.a);
            GUIStyle style = toastBad ? skin.ToastBad : skin.Toast;
            float width = Math.Min(Math.Min(760f, W - 120f), style.CalcSize(new GUIContent(toast)).x + 4f);
            float height = style.CalcHeight(new GUIContent(toast), width);
            GUI.Label(new Rect((W - width) / 2f, TopY + 8f - (1f - Math.Min(1f, age * 6f)) * 12f, width, height), toast, style);
            GUI.color = old;
        }

        private Rect ModalRect(float width, float height)
        {
            width = Math.Min(W - 80f, width);
            height = Math.Min(H - 60f, height);
            return new Rect((W - width) / 2f, (H - height) / 2f + (1f - Ease(modalT)) * 30f, width, height);
        }

        private bool ModalClose(Rect r, string label, string tooltip)
        {
            float w = ButtonWidth(label, "Esc", skin.Soft);
            return KeyButton(new Rect(r.xMax - 32f - w, r.y + 24f, w, 44f), label, "Esc", tooltip, skin.Soft);
        }

        private void KeysGui()
        {
            Rect r = ModalRect(1240f, 900f);
            GUI.Box(r, GUIContent.none, skin.Modal);
            GUI.Label(new Rect(r.x + 32f, r.y + 22f, 400f, 48f), "KEYS", Aligned(skin.Big, TextAnchor.MiddleLeft));
            FitLabel(new Rect(r.x + 32f, r.y + 70f, r.width - 64f, 26f), "Every action works with the keyboard alone. F1, ? or Esc closes this.", Aligned(skin.Small, TextAnchor.MiddleLeft));
            if (ModalClose(r, "CLOSE", "Close the keys"))
            {
                modal = Modal.None;
                GUIUtility.ExitGUI();
            }
            Rect list = new Rect(r.x + 24f, r.y + 106f, r.width - 48f, r.height - 126f);
            float colW = (list.width - 18f - 32f) / 2f;
            const float keysW = 250f;
            List<string> groups = EditorKeymap.Groups();
            Dictionary<string, float> heights = new Dictionary<string, float>();
            float total = 0f;
            foreach (string g in groups)
            {
                float h = 38f;
                foreach (EditorKey k in EditorKeymap.All)
                {
                    if (k.Group == g)
                    {
                        h += KeyLine(0f, 0f, colW, keysW, k, false) + 6f;
                    }
                }
                heights[g] = h + 12f;
                total += h + 12f;
            }
            float[] colY = { 0f, 0f };
            float contentH = 0f;
            keysScroll = GUI.BeginScrollView(list, keysScroll, new Rect(0, 0, list.width - 18f, Math.Max(list.height, keysContentH)), false, false, GUIStyle.none, GUI.skin.verticalScrollbar);
            float acc = 0f;
            foreach (string g in groups)
            {
                int col = acc + heights[g] / 2f <= total / 2f ? 0 : 1;
                acc += heights[g];
                float x = 8f + col * (colW + 32f);
                float y = colY[col];
                Heading(new Rect(x, y, colW, 30f), g.ToUpperInvariant());
                y += 38f;
                foreach (EditorKey k in EditorKeymap.All)
                {
                    if (k.Group == g)
                    {
                        y += KeyLine(x, y, colW, keysW, k, true) + 6f;
                    }
                }
                colY[col] = y + 12f;
                contentH = Math.Max(contentH, colY[col]);
            }
            GUI.EndScrollView();
            if (Event.current.type == EventType.Repaint)
            {
                keysContentH = contentH;
            }
        }

        private float KeyLine(float x, float y, float width, float keysW, EditorKey k, bool draw)
        {
            float kx = 0f;
            float ky = 0f;
            float lineH = 28f;
            foreach (string key in k.Keys)
            {
                GUIStyle style = EditorKeymap.IsKeyboard(key) ? skin.KeyCap : skin.Chip;
                Vector2 size = style.CalcSize(new GUIContent(key));
                size.y = 26f;
                if (kx > 0f && kx + size.x > keysW)
                {
                    kx = 0f;
                    ky += lineH;
                }
                if (draw)
                {
                    GUI.Label(new Rect(x + kx, y + ky + 1f, size.x, size.y), key, Aligned(style, TextAnchor.MiddleCenter));
                }
                kx += size.x + 6f;
            }
            float keysH = ky + lineH;
            float dw = width - keysW - 14f;
            float dh = Math.Max(28f, skin.Label.CalcHeight(new GUIContent(k.Does), dw));
            if (draw)
            {
                GUI.Label(new Rect(x + keysW + 14f, y, dw, dh), k.Does, skin.Label);
            }
            return Math.Max(keysH, dh);
        }

        private void ConfirmGui()
        {
            float width = Math.Min(W - 80f, 760f);
            float lineH = 0f;
            foreach (string l in confirmLines)
            {
                lineH += skin.Problem.CalcHeight(new GUIContent("! " + l), width - 64f) + 6f;
            }
            float height = 150f + lineH + 60f;
            Rect r = ModalRect(width, height);
            GUI.Box(r, GUIContent.none, skin.Modal);
            FitLabel(new Rect(r.x + 32f, r.y + 24f, r.width - 64f, 44f), confirmTitle, Aligned(skin.Title, TextAnchor.MiddleLeft));
            float y = r.y + 80f;
            foreach (string l in confirmLines)
            {
                float h = skin.Problem.CalcHeight(new GUIContent("! " + l), r.width - 64f);
                GUI.Label(new Rect(r.x + 32f, y, r.width - 64f, h), "! " + l, skin.Problem);
                y += h + 6f;
            }
            float bx = r.x + 32f;
            for (int i = 0; i < confirmButtons.Count; i++)
            {
                string label = confirmButtons[i].Key;
                string key = i == 0 ? "Enter" : (i + 1).ToString();
                GUIStyle style = i == 0 ? skin.Button : skin.Soft;
                float bw = Math.Max(150f, ButtonWidth(label, key, style));
                if (KeyButton(new Rect(bx, r.yMax - 76f, bw, 48f), label, key, null, style))
                {
                    RunConfirm(i);
                    GUIUtility.ExitGUI();
                    return;
                }
                bx += bw + 12f;
            }
            KeyRow(new Rect(r.xMax - 150f, r.yMax - 76f, 130f, 48f), skin.KeyCap, skin.Small, new[] { "Esc", "back" });
        }
    }
}

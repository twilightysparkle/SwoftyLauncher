using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal sealed partial class LevelEditor : MonoBehaviour
    {
        private enum View
        {
            Hidden,
            Picker,
            Kitchen,
        }

        private enum Modal
        {
            None,
            Keys,
            Confirm,
            Recipe,
            Addons,
            RecipeList,
        }

        private sealed class Slot
        {
            internal string Kind;
            internal string Item;
            internal string Label;
            internal EditorIcon Icon;
        }

        private sealed class Category
        {
            internal string Name;
            internal string Addon;
            internal readonly List<Slot> Slots = new List<Slot>();
        }

        private sealed class Chord
        {
            internal KeyCode Key;
            internal bool Ctrl;
            internal bool Shift;
            internal bool AnyShift;
        }

        private sealed class Recipe
        {
            internal string Order;
            internal string Title;
            internal readonly List<string> Needs = new List<string>();
        }

        private static readonly string[][] Groups =
        {
            new[] { "Counters", "counter", "chopping_board", "bin" },
            new[] { "Crates", "crate" },
            new[] { "Cooking", "hob", "oven", "fryer", "grill", "mixer" },
            new[] { "Washing & serving", "sink", "plate_return", "serving" },
            new[] { "Kit", "pot", "pan", "basket", "bowl", "plate", "extinguisher" },
        };

        private static LevelEditor instance;
        private static Dictionary<string, List<Chord>> chords;

        private EditorSkin skin;
        private View view;
        private UnityEngine.Object eventSystem;

        private LevelEditModel model;
        private KitchenScan scan;
        private BaseKitchen kitchen;
        private readonly List<Category> palette = new List<Category>();
        private int cat;
        private int slot = -1;
        private LevelPlacement brush;
        private int cx;
        private int cz;
        private bool cursorOnGrid;
        private Vector3 lastMouse;
        private bool mouseLive;
        private bool hasSel;
        private int selX;
        private int selZ;
        private KindLayer selLayer;
        private LevelPlacement carried;
        private bool painting;
        private bool erasing;
        private int strokeX;
        private int strokeZ;
        private bool dragArmed;
        private bool dragging;
        private int dragX;
        private int dragZ;
        private KindLayer dragLayer;
        private Vector3 pan;
        private bool panning;
        private Vector3 panGrab;
        private Vector3 panSaved;
        private bool panApplied;
        private bool showGrid = true;
        private bool panelsOpen = true;
        private float panelT = 1f;
        private bool showCard = true;
        private string filter = string.Empty;
        private bool focusFilter;
        private bool focusName;
        private int scrollToCat = -1;
        private List<ContentEntry> content = new List<ContentEntry>();
        private Modal modal;
        private float modalT;
        private string confirmTitle;
        private readonly List<string> confirmLines = new List<string>();
        private readonly List<KeyValuePair<string, Action>> confirmButtons = new List<KeyValuePair<string, Action>>();
        private string toast;
        private float toastAt = -10f;
        private bool toastBad;
        private List<LevelProblem> problems = new List<LevelProblem>();
        private readonly List<GameObject> ghosts = new List<GameObject>();
        private readonly Dictionary<Renderer, bool> hidden = Ghosts.Hidden;
        private GameObject preview;
        private readonly List<Material> previewMats = new List<Material>();
        private string previewKey;
        private Material lineMat;
        private int minX;
        private int maxX;
        private int minZ;
        private int maxZ;
        private int upDx;
        private int upDz = 1;
        private int rightDx = 1;
        private int rightDz;
        private float repeatAt;
        private readonly Dictionary<string, EditorIcon> ingredientIcons = new Dictionary<string, EditorIcon>();
        private readonly List<Recipe> recipes = new List<Recipe>();
        private readonly List<Rect> blockers = new List<Rect>();
        private bool typing;
        private bool capturing;
        private int quietUntil;
        private int dialogUntil = -1;
        private float shownAt;
        private bool pointerReset;

        internal static void RoundHeld()
        {
            HideIntroCutscene();
            if (instance != null && instance.view == View.Kitchen && instance.shownAt > Time.realtimeSinceStartup)
            {
                instance.shownAt = Time.realtimeSinceStartup + 1.5f;
                instance.toastAt = instance.shownAt;
            }
            if (instance != null && instance.view == View.Kitchen && instance.model != null)
            {
                instance.Rebuild();
            }
        }

        private static void HideIntroCutscene()
        {
            Type cutsceneIntro = R.T("CutsceneIntroFlowRoutine");
            if (cutsceneIntro == null || UnityEngine.Object.FindObjectOfType(cutsceneIntro) == null)
            {
                return;
            }
            GameObject fade = GameObject.Find("TimelineFX_Canvas");
            if (fade == null)
            {
                return;
            }
            fade.SetActive(false);
            CoreHost.Instance.Log.Info("level editor: this kitchen opens with a cutscene, so its fade-in screen is hidden");
        }

        private bool Shown
        {
            get { return Time.realtimeSinceStartup >= shownAt; }
        }

        internal static bool BlocksInput
        {
            get { return instance != null && (instance.view != View.Hidden || Time.frameCount <= instance.quietUntil); }
        }

        private static LevelEditor Ensure()
        {
            if (instance == null)
            {
                GameObject go = new GameObject("Swofty Level Editor");
                DontDestroyOnLoad(go);
                go.hideFlags = HideFlags.HideAndDontSave;
                instance = go.AddComponent<LevelEditor>();
            }
            return instance;
        }

        internal static void OpenPicker()
        {
            LevelEditor e = Ensure();
            BaseKitchens.Refresh();
            e.BuildCards();
            e.view = View.Picker;
            e.modal = Modal.None;
            e.quietUntil = Time.frameCount + 2;
            e.BlockMenu(true);
            CoreHost.Instance.Log.Info("level editor: base kitchen picker open (" + BaseKitchens.All.Count + " kitchens, " + e.MineCount + " saved level(s))");
        }

        internal static void Open(LevelFile level)
        {
            if (!LevelRunner.AddonsReady(level, true))
            {
                return;
            }
            Ensure().ClosePicker();
            LevelRunner.Start(level, true);
        }

        internal static void Begin(LevelFile level)
        {
            Ensure().BeginKitchen(level);
        }

        internal static void OnSceneLeft()
        {
            if (instance != null && instance.view == View.Kitchen)
            {
                instance.EndKitchen();
            }
        }

        private void BlockMenu(bool block)
        {
            try
            {
                Type es = R.T("UnityEngine.EventSystems.EventSystem");
                if (es == null)
                {
                    return;
                }
                if (block)
                {
                    UnityEngine.Object current = R.SGet(es, "current") as UnityEngine.Object;
                    if (current != null)
                    {
                        eventSystem = current;
                        R.Set(current, "enabled", false);
                    }
                }
                else if (eventSystem != null)
                {
                    R.Set(eventSystem, "enabled", true);
                    eventSystem = null;
                }
            }
            catch (Exception)
            {
            }
        }

        private void ClosePicker()
        {
            if (view == View.Picker)
            {
                view = View.Hidden;
                quietUntil = Time.frameCount + 2;
            }
            BlockMenu(false);
        }

        private static LevelFile NewLevel(BaseKitchen k)
        {
            LevelFile l = new LevelFile();
            l.Id = null;
            l.Name = "My " + k.Title;
            l.Base.Scene = k.Scene;
            l.Base.Title = k.Title;
            object variant = k.Variant(4) ?? k.Variants[0];
            object config = R.Get(variant, "LevelConfig");
            object round = config == null ? null : BaseKitchens.RoundData(config);
            if (round != null)
            {
                l.TimeLimit = Mathf.Clamp(Mathf.RoundToInt((float)R.Get(round, "m_roundTimer")), LevelFile.MinTimeLimit, LevelFile.MaxTimeLimit);
            }
            return l;
        }

        private void BeginKitchen(LevelFile l)
        {
            ClosePicker();
            kitchen = BaseKitchens.Find(l.Base.Scene);
            content = ContentSeam.All();
            LevelKinds.ResetContent();
            try
            {
                scan = KitchenScan.Run();
            }
            catch (Exception e)
            {
                CoreHost.Instance.Log.Error("level editor: cannot read the kitchen: " + Events.Describe(e));
                Dialogs.Message("Level Editor", "This kitchen can't be edited: " + e.Message);
                return;
            }
            List<BaseThing> things = new List<BaseThing>();
            foreach (KitchenObject o in scan.Objects)
            {
                things.Add(new BaseThing(o.Kind.Name, o.Item, o.X, o.Z, Yaw(o.Go.transform)));
            }
            BuiltIns.Add(BuiltIns.Ingredients, scan.Ingredients.Keys);
            if (content.Count > 0)
            {
                try
                {
                    ContentKitchen.Prepare(scan);
                }
                catch (Exception e)
                {
                    CoreHost.Instance.Log.Warn("level editor: addon content models: " + Events.Describe(e));
                }
            }
            model = new LevelEditModel(l, things, Facts());
            ownInstructions = null;
            model.AddonFor = AddonFor;
            model.Changed += OnModelChanged;
            if (LevelRunner.TestDirty)
            {
                model.MarkDirty();
                LevelRunner.TestDirty = false;
            }
            problems = model.Check();
            BuildPalette();
            carried = null;
            brush = null;
            slot = -1;
            cat = 0;
            hasSel = false;
            pan = Vector3.zero;
            modal = Modal.None;
            painting = erasing = dragArmed = dragging = panning = false;
            lastMouse = Input.mousePosition;
            mouseLive = false;
            pointerReset = false;
            Bounds();
            cx = (minX + maxX) / 2;
            cz = (minZ + maxZ) / 2;
            cursorOnGrid = true;
            Axes();
            if (palette.Count > 0 && palette[0].Slots.Count > 0)
            {
                PickSlot(0, 0);
            }
            if (lineMat == null)
            {
                lineMat = Ghosts.LineMaterial();
            }
            Camera.onPreCull -= PreCull;
            Camera.onPreCull += PreCull;
            Camera.onPostRender -= PostRender;
            Camera.onPostRender += PostRender;
            view = View.Kitchen;
            quietUntil = Time.frameCount + 2;
            shownAt = Time.realtimeSinceStartup + 20f;
            Rebuild();
            Toast("Editing " + l.Name + ". F1 shows every key.", false);
            SceneDump.Bundles(l.Base.Scene);
            List<string> kinds = scan.Kinds();
            CoreHost.Instance.Log.Info("level editor: open on " + l.Base.Scene + " with " + scan.Objects.Count + " base objects, kinds " + string.Join(",", kinds.ToArray())
                + ", " + scan.Ingredients.Count + " ingredient(s), " + recipes.Count + " recipe(s), grid x " + minX + ".." + maxX + " z " + minZ + ".." + maxZ
                + ", up (" + upDx + "," + upDz + ") right (" + rightDx + "," + rightDz + ")");
            foreach (LevelProblem p in problems)
            {
                CoreHost.Instance.Log.Info("level editor: check " + p);
            }
            if (SceneDump.Enabled)
            {
                foreach (KitchenObject o in scan.Objects)
                {
                    CoreHost.Instance.Log.Info("level editor: base " + o.Kind.Name + " " + (o.Item ?? "-") + " " + o.X + " " + o.Z + " " + Yaw(o.Go.transform));
                }
                foreach (Recipe r in recipes)
                {
                    CoreHost.Instance.Log.Info("level editor: recipe " + r.Order + " " + r.Title + " needs " + string.Join(",", r.Needs.ToArray()));
                }
                foreach (KeyValuePair<string, KitchenObject> t in scan.Templates)
                {
                    CoreHost.Instance.Log.Info("level editor: template " + t.Key + " " + t.Value.Go.name + Ghosts.Describe(t.Value.Go));
                }
                foreach (GameObject root in UnityEngine.SceneManagement.SceneManager.GetActiveScene().GetRootGameObjects())
                {
                    if (root.name.StartsWith("CombinedMesh", StringComparison.Ordinal))
                    {
                        CoreHost.Instance.Log.Info("level editor: baked " + root.name + Ghosts.Describe(root));
                    }
                }
            }
        }

        private void EndKitchen()
        {
            Camera.onPreCull -= PreCull;
            Camera.onPostRender -= PostRender;
            ClearGhosts();
            ClearPreview();
            Ghosts.Restore(hidden);
            EditorIcons.Release();
            scan = null;
            model = null;
            view = View.Hidden;
            modal = Modal.None;
            typing = false;
            quietUntil = Time.frameCount + 2;
        }

        private static int Yaw(Transform t)
        {
            return ((Mathf.RoundToInt(t.eulerAngles.y / 90f) * 90) % 360 + 360) % 360;
        }

        private LevelAddon AddonFor(string id)
        {
            LevelAddon a = new LevelAddon();
            a.Id = id;
            foreach (ContentEntry e in content)
            {
                if (e.Addon == id)
                {
                    a.Name = e.AddonName;
                    a.Version = e.AddonVersion;
                }
            }
            foreach (AddonInfo info in Runtime.Addons)
            {
                if (info.Id == id && info.Loaded)
                {
                    a.Name = a.Name ?? info.Name;
                    a.Version = a.Version ?? info.Version;
                }
            }
            return a.Version == null ? null : a;
        }

        private void ContentFacts(KitchenFacts f)
        {
            foreach (ContentEntry e in content)
            {
                f.Titles[e.Id] = e.Name;
                if (e.Icon != null && !ingredientIcons.ContainsKey(e.Id))
                {
                    EditorIcon icon = new EditorIcon();
                    icon.Texture = e.Icon;
                    ingredientIcons[e.Id] = icon;
                }
                if (e.Kind == ContentKind.Ingredient)
                {
                    f.ContentIngredients.Add(e.Id);
                }
                else if (e.Kind == ContentKind.Recipe)
                {
                    f.ContentRecipes.Add(e.Id);
                }
                else if (e.Kind == ContentKind.Station && !string.IsNullOrEmpty(e.Prep))
                {
                    List<string> kinds;
                    if (!f.PrepKinds.TryGetValue(e.Prep, out kinds))
                    {
                        kinds = new List<string>();
                        f.PrepKinds[e.Prep] = kinds;
                    }
                    kinds.Add(e.Id);
                    StationDefinition station = (StationDefinition)e.Item.Definition;
                    f.Titles[e.Prep] = string.IsNullOrEmpty(station.PrepName) ? KitchenFacts.Pretty(e.Prep.Substring(e.Prep.IndexOf('/') + 1)) : station.PrepName;
                }
            }
        }

        private KitchenFacts Facts()
        {
            KitchenFacts f = new KitchenFacts();
            foreach (string k in scan.Kinds())
            {
                f.Kinds.Add(k);
            }
            f.Elsewhere.UnionWith(scan.Elsewhere);
            ingredientIcons.Clear();
            Type props = R.T("IngredientPropertiesComponent");
            foreach (KeyValuePair<string, GameObject> kv in scan.Ingredients)
            {
                Component c = props == null ? null : kv.Value.GetComponent(props);
                UnityEngine.Object node = c == null ? null : R.Get(c, "m_ingredientOrderNode") as UnityEngine.Object;
                string id = node == null ? "item:" + kv.Key : node.name;
                f.ItemIngredient[kv.Key] = id;
                f.ItemMakes[kv.Key] = Makes(kv.Value, props);
                string title = node == null ? KitchenFacts.Pretty(kv.Key) : RecipeTitle(node.name);
                f.Titles[kv.Key] = title;
                f.Titles[id] = title;
                EditorIcon icon = node == null ? null : EditorIcon.Of(R.Get(node, "m_iconSprite") as Sprite);
                if (icon != null)
                {
                    ingredientIcons[id] = icon;
                }
            }
            recipes.Clear();
            HashSet<string> seen = new HashSet<string>();
            foreach (object e in BaseKitchens.RecipeEntries(kitchen))
            {
                UnityEngine.Object order = R.Get(e, "m_order") as UnityEngine.Object;
                if (order == null || !seen.Add(order.name))
                {
                    continue;
                }
                Recipe r = new Recipe();
                r.Order = order.name;
                r.Title = RecipeTitle(order.name);
                Needs(order, r.Needs, new HashSet<UnityEngine.Object>(), f);
                recipes.Add(r);
                f.Titles[r.Order] = r.Title;
                f.RecipeNeeds[r.Order] = r.Needs;
            }
            MatchLooseCrates(f);
            foreach (object e in BaseKitchens.BaseEntries(kitchen))
            {
                string name = BaseKitchens.OrderName(e);
                if (name != null && !f.BaseRecipes.Contains(name))
                {
                    f.BaseRecipes.Add(name);
                }
            }
            ContentFacts(f);
            return f;
        }

        private void MatchLooseCrates(KitchenFacts f)
        {
            foreach (KeyValuePair<string, string> kv in new List<KeyValuePair<string, string>>(f.ItemIngredient))
            {
                List<string> makes = f.ItemMakes[kv.Key];
                if (!kv.Value.StartsWith("item:", StringComparison.Ordinal) || makes.Count > 0)
                {
                    continue;
                }
                foreach (Recipe r in recipes)
                {
                    foreach (string need in r.Needs)
                    {
                        if (need.Length >= 3 && kv.Key.IndexOf(need, StringComparison.OrdinalIgnoreCase) >= 0 && !makes.Contains(need))
                        {
                            makes.Add(need);
                        }
                    }
                }
                if (makes.Count == 1)
                {
                    string title;
                    if (f.Titles.TryGetValue(makes[0], out title))
                    {
                        f.Titles[kv.Key] = title;
                        f.Titles[kv.Value] = title;
                    }
                }
            }
        }

        private static List<string> Makes(GameObject prefab, Type props)
        {
            List<string> makes = new List<string>();
            Type workable = R.T("WorkableItem");
            HashSet<GameObject> seen = new HashSet<GameObject>();
            GameObject at = prefab;
            while (at != null && workable != null && seen.Add(at))
            {
                Component w = at.GetComponent(workable);
                GameObject next = w == null ? null : R.Get(w, "m_nextPrefab") as GameObject;
                Component c = next == null || props == null ? null : next.GetComponent(props);
                UnityEngine.Object node = c == null ? null : R.Get(c, "m_ingredientOrderNode") as UnityEngine.Object;
                if (node != null)
                {
                    makes.Add(node.name);
                }
                at = next;
            }
            return makes;
        }

        private void Needs(UnityEngine.Object node, List<string> into, HashSet<UnityEngine.Object> seen, KitchenFacts f)
        {
            if (node == null || !seen.Add(node))
            {
                return;
            }
            Type ingredient = R.T("IngredientOrderNode");
            if (ingredient != null && ingredient.IsInstanceOfType(node))
            {
                if (!into.Contains(node.name))
                {
                    into.Add(node.name);
                }
                if (!f.Titles.ContainsKey(node.name))
                {
                    f.Titles[node.name] = RecipeTitle(node.name);
                }
                if (!ingredientIcons.ContainsKey(node.name))
                {
                    EditorIcon icon = EditorIcon.Of(R.Get(node, "m_iconSprite") as Sprite);
                    if (icon != null)
                    {
                        ingredientIcons[node.name] = icon;
                    }
                }
                return;
            }
            FieldInfo composition = HarmonyLib.AccessTools.Field(node.GetType(), "m_composition");
            Array parts = composition == null ? null : composition.GetValue(node) as Array;
            if (parts == null)
            {
                return;
            }
            foreach (object p in parts)
            {
                Needs(p as UnityEngine.Object, into, seen, f);
            }
        }

        private static string RecipeTitle(string order)
        {
            string s = order;
            foreach (string prefix in new[] { "Recipe_", "Order_", "Dish_", "Ingredient_", "Food_" })
            {
                if (s.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
                {
                    s = s.Substring(prefix.Length);
                }
            }
            foreach (string suffix in new[] { "_Order", "_Recipe", "_Ingredient", "_New", "_Raw" })
            {
                if (s.EndsWith(suffix, StringComparison.OrdinalIgnoreCase))
                {
                    s = s.Substring(0, s.Length - suffix.Length);
                }
            }
            return KitchenFacts.Pretty(s);
        }

        private void BuildPalette()
        {
            palette.Clear();
            foreach (string[] g in Groups)
            {
                Category c = new Category();
                c.Name = g[0];
                for (int i = 1; i < g.Length; i++)
                {
                    string kind = g[i];
                    if (!scan.Templates.ContainsKey(kind))
                    {
                        continue;
                    }
                    if (kind == "crate")
                    {
                        foreach (KeyValuePair<string, KitchenObject> crate in scan.Crates)
                        {
                            Slot s = new Slot();
                            s.Kind = kind;
                            s.Item = crate.Key;
                            s.Label = model.Facts.Title(crate.Key);
                            string node;
                            EditorIcon icon = null;
                            if (model.Facts.ItemIngredient.TryGetValue(crate.Key, out node))
                            {
                                ingredientIcons.TryGetValue(node, out icon);
                            }
                            List<string> makes;
                            if (icon == null && model.Facts.ItemMakes.TryGetValue(crate.Key, out makes))
                            {
                                foreach (string m in makes)
                                {
                                    if (ingredientIcons.TryGetValue(m, out icon))
                                    {
                                        break;
                                    }
                                }
                            }
                            s.Icon = icon ?? EditorIcons.Render(crate.Value.Go, 128);
                            c.Slots.Add(s);
                        }
                        continue;
                    }
                    Slot one = new Slot();
                    one.Kind = kind;
                    one.Label = LevelKinds.Find(kind).Label;
                    one.Icon = EditorIcons.Render(scan.Templates[kind].Go, 128);
                    c.Slots.Add(one);
                }
                if (c.Slots.Count > 0)
                {
                    palette.Add(c);
                }
            }
            ContentPalette();
        }

        private void ContentPalette()
        {
            List<ContentEntry> placeable = content.FindAll(e => e.Placeable);
            foreach (ContentEntry e in placeable)
            {
                string name = e.Category ?? ContentCategory(e.Kind);
                Category c = palette.Find(x => x.Addon == e.AddonName && x.Name == name);
                if (c == null)
                {
                    c = new Category();
                    c.Name = name;
                    c.Addon = e.AddonName;
                    palette.Add(c);
                }
                Slot s = new Slot();
                if (e.Kind == ContentKind.Ingredient)
                {
                    s.Kind = "crate";
                    s.Item = e.Id;
                    s.Label = e.Name + " crate";
                }
                else
                {
                    s.Kind = e.Id;
                    s.Label = e.Name;
                }
                if (e.Icon != null)
                {
                    s.Icon = new EditorIcon();
                    s.Icon.Texture = e.Icon;
                }
                c.Slots.Add(s);
            }
        }

        private static string ContentCategory(ContentKind kind)
        {
            switch (kind)
            {
                case ContentKind.Ingredient:
                    return "Crates";
                case ContentKind.Station:
                    return "Stations";
                case ContentKind.Surface:
                    return "Floors";
                case ContentKind.Pickup:
                    return "Pickups";
                default:
                    return kind + "s";
            }
        }

        private ContentEntry ContentOf(string id)
        {
            return id == null ? null : content.Find(e => e.Id == id);
        }

        private void PickSlot(int category, int index)
        {
            if (palette.Count == 0)
            {
                return;
            }
            cat = ((category % palette.Count) + palette.Count) % palette.Count;
            List<Slot> slots = palette[cat].Slots;
            if (index < 0 || index >= slots.Count)
            {
                return;
            }
            slot = index;
            int rot = brush == null ? 0 : brush.Rot;
            brush = new LevelPlacement();
            brush.Kind = slots[index].Kind;
            brush.Item = slots[index].Item;
            brush.Rot = rot;
            carried = null;
            previewKey = null;
            followBrush = true;
        }

        private void DropBrush()
        {
            brush = null;
            slot = -1;
            previewKey = null;
        }

        private void MatchSlot()
        {
            slot = -1;
            if (brush == null)
            {
                return;
            }
            for (int c = 0; c < palette.Count; c++)
            {
                for (int i = 0; i < palette[c].Slots.Count; i++)
                {
                    Slot s = palette[c].Slots[i];
                    if (s.Kind == brush.Kind && s.Item == brush.Item)
                    {
                        cat = c;
                        slot = i;
                        return;
                    }
                }
            }
        }

        private void Bounds()
        {
            minX = minZ = int.MaxValue;
            maxX = maxZ = int.MinValue;
            foreach (KitchenObject o in scan.Objects)
            {
                minX = Math.Min(minX, o.X);
                maxX = Math.Max(maxX, o.X);
                minZ = Math.Min(minZ, o.Z);
                maxZ = Math.Max(maxZ, o.Z);
            }
            if (minX == int.MaxValue)
            {
                minX = minZ = -6;
                maxX = maxZ = 6;
            }
            minX -= 2;
            minZ -= 2;
            maxX += 2;
            maxZ += 2;
        }

        private void Axes()
        {
            Camera cam = Camera.main;
            if (cam == null)
            {
                return;
            }
            Vector3 o = cam.WorldToScreenPoint(scan.PosOf(cx, cz, scan.FloorY));
            Vector3 ax = cam.WorldToScreenPoint(scan.PosOf(cx + 1, cz, scan.FloorY)) - o;
            Vector3 az = cam.WorldToScreenPoint(scan.PosOf(cx, cz + 1, scan.FloorY)) - o;
            if (Math.Abs(az.y) >= Math.Abs(ax.y))
            {
                upDx = 0;
                upDz = az.y >= 0 ? 1 : -1;
                rightDx = ax.x >= 0 ? 1 : -1;
                rightDz = 0;
            }
            else
            {
                upDx = ax.y >= 0 ? 1 : -1;
                upDz = 0;
                rightDx = 0;
                rightDz = az.x >= 0 ? 1 : -1;
            }
        }

        private void OnModelChanged()
        {
            problems = model.Check();
            Rebuild();
        }

        private void Toast(string text, bool bad)
        {
            toast = text;
            toastAt = Time.realtimeSinceStartup;
            toastBad = bad;
        }

        private static Dictionary<string, List<Chord>> Chords()
        {
            if (chords != null)
            {
                return chords;
            }
            chords = new Dictionary<string, List<Chord>>();
            foreach (EditorKey k in EditorKeymap.All)
            {
                List<Chord> list = new List<Chord>();
                foreach (string key in k.Keys)
                {
                    if (!EditorKeymap.IsKeyboard(key))
                    {
                        continue;
                    }
                    string[] parts = key.Split('+');
                    Chord c = new Chord();
                    string main = parts[parts.Length - 1];
                    for (int i = 0; i < parts.Length - 1; i++)
                    {
                        c.Ctrl |= parts[i] == "Ctrl";
                        c.Shift |= parts[i] == "Shift";
                    }
                    switch (main)
                    {
                        case "Enter":
                            Chord pad = new Chord();
                            pad.Key = KeyCode.KeypadEnter;
                            pad.Ctrl = c.Ctrl;
                            pad.Shift = c.Shift;
                            list.Add(pad);
                            c.Key = KeyCode.Return;
                            break;
                        case "Esc":
                            c.Key = KeyCode.Escape;
                            break;
                        case "?":
                            c.Key = KeyCode.Slash;
                            c.AnyShift = true;
                            break;
                        default:
                            try
                            {
                                c.Key = (KeyCode)Enum.Parse(typeof(KeyCode), main, true);
                            }
                            catch (ArgumentException)
                            {
                                continue;
                            }
                            break;
                    }
                    list.Add(c);
                }
                chords[k.Action] = list;
            }
            return chords;
        }

        private static bool Ctrl
        {
            get { return Input.GetKey(KeyCode.LeftControl) || Input.GetKey(KeyCode.RightControl); }
        }

        private static bool Shift
        {
            get { return Input.GetKey(KeyCode.LeftShift) || Input.GetKey(KeyCode.RightShift); }
        }

        private static bool Pressed(string action)
        {
            List<Chord> list;
            if (!Chords().TryGetValue(action, out list))
            {
                return false;
            }
            bool ctrl = Ctrl;
            bool shift = Shift;
            bool alt = Input.GetKey(KeyCode.LeftAlt) || Input.GetKey(KeyCode.RightAlt);
            foreach (Chord c in list)
            {
                if (Input.GetKeyDown(c.Key) && c.Ctrl == ctrl && (c.AnyShift || c.Shift == shift) && !alt)
                {
                    return true;
                }
            }
            return false;
        }

        private void Update()
        {
            float dt = Time.unscaledDeltaTime;
            modalT = Mathf.MoveTowards(modalT, modal == Modal.None ? 0f : 1f, dt * 7f);
            if (view == View.Picker)
            {
                if (Time.frameCount <= quietUntil)
                {
                    return;
                }
                try
                {
                    PickerKeys();
                }
                catch (Exception e)
                {
                    CoreHost.Instance.Log.Error("level editor picker: " + Events.Describe(e));
                }
                return;
            }
            if (view != View.Kitchen || scan == null || model == null)
            {
                return;
            }
            if (scan.Grid == null)
            {
                EndKitchen();
                return;
            }
            try
            {
                Cursor.visible = true;
                Cursor.lockState = CursorLockMode.None;
                panelT = Mathf.MoveTowards(panelT, panelsOpen ? 1f : 0f, dt * 5f);
                if (GameDialogs.AnyOpen())
                {
                    dialogUntil = Time.frameCount + 2;
                }
                if (Time.frameCount <= dialogUntil)
                {
                    pointerReset = false;
                }
                else if (modal != Modal.None)
                {
                    ModalKeys();
                }
                else if (typing)
                {
                    if (Input.GetKeyDown(KeyCode.Escape) || ((Input.GetKeyDown(KeyCode.Return) || Input.GetKeyDown(KeyCode.Tab)) && GUI.GetNameOfFocusedControl() != "swofty.description"))
                    {
                        dropFocus = true;
                    }
                }
                else if (Shown && Time.frameCount > quietUntil)
                {
                    if (!pointerReset)
                    {
                        lastMouse = Input.mousePosition;
                        mouseLive = false;
                        pointerReset = true;
                    }
                    Keys();
                    if (view != View.Kitchen || scan == null)
                    {
                        return;
                    }
                    Mouse();
                }
                UpdatePreview();
            }
            catch (Exception e)
            {
                CoreHost.Instance.Log.Error("level editor: " + Events.Describe(e));
                Toast("Something went wrong: " + e.Message, true);
            }
        }

        private void ModalKeys()
        {
            if (modal == Modal.Recipe)
            {
                RecipeKeys();
                return;
            }
            if (modal == Modal.Addons)
            {
                AddonKeys();
                return;
            }
            if (modal == Modal.RecipeList)
            {
                RecipeListKeys();
                return;
            }
            if (modal == Modal.Keys)
            {
                if (Pressed("keys") || Pressed("back") || Input.GetKeyDown(KeyCode.Return))
                {
                    modal = Modal.None;
                }
                return;
            }
            if (Pressed("back"))
            {
                modal = Modal.None;
                return;
            }
            for (int i = 0; i < confirmButtons.Count && i < 9; i++)
            {
                if (Input.GetKeyDown(KeyCode.Alpha1 + i) || (i == 0 && Input.GetKeyDown(KeyCode.Return)))
                {
                    RunConfirm(i);
                    return;
                }
            }
        }

        private void RunConfirm(int i)
        {
            Action a = confirmButtons[i].Value;
            modal = Modal.None;
            a();
        }

        private void Keys()
        {
            if (Pressed("keys"))
            {
                modal = Modal.Keys;
                return;
            }
            if (Pressed("back"))
            {
                Back();
                return;
            }
            if (Pressed("undo"))
            {
                Undo();
            }
            else if (Pressed("redo"))
            {
                Redo();
            }
            else if (Pressed("save"))
            {
                Save(false);
            }
            else if (Pressed("test"))
            {
                Test(false);
            }
            else if (Pressed("copy"))
            {
                Copy();
            }
            else if (Pressed("paste"))
            {
                Paste();
            }
            else if (Pressed("rotate"))
            {
                Rotate(90);
            }
            else if (Pressed("rotate_back"))
            {
                Rotate(-90);
            }
            else if (Pressed("remove"))
            {
                RemoveAt(cx, cz);
            }
            else if (Pressed("place"))
            {
                Act(cx, cz);
            }
            else if (Pressed("move"))
            {
                if (carried != null)
                {
                    PutDown(cx, cz);
                }
                else
                {
                    PickUp(cx, cz);
                }
            }
            else if (Pressed("chef"))
            {
                Chef(cx, cz);
            }
            else if (Pressed("category_next"))
            {
                PickSlot(cat + 1, 0);
                scrollToCat = cat;
            }
            else if (Pressed("category_prev"))
            {
                PickSlot(cat - 1, 0);
                scrollToCat = cat;
            }
            else if (Pressed("item_next"))
            {
                Cycle(1);
            }
            else if (Pressed("item_prev"))
            {
                Cycle(-1);
            }
            else if (Pressed("select"))
            {
                DropBrush();
                Toast("Select tool: click an object to select it, drag it to move it", false);
            }
            else if (Pressed("grid"))
            {
                showGrid = !showGrid;
            }
            else if (Pressed("panels"))
            {
                panelsOpen = !panelsOpen;
            }
            else if (Pressed("level"))
            {
                panelsOpen = true;
                focusName = true;
            }
            else if (Pressed("inspector"))
            {
                showCard = !showCard;
                Toast(showCard ? "The selection card is on" : "The selection card is off. I brings it back", false);
            }
            else if (Pressed("filter"))
            {
                panelsOpen = true;
                focusFilter = true;
            }
            else if (Pressed("new_recipe"))
            {
                OpenRecipe(null);
            }
            else if (Pressed("addons"))
            {
                OpenAddons();
            }
            else if (Pressed("center"))
            {
                pan = Vector3.zero;
            }
            if (!Ctrl && !Shift)
            {
                for (int i = 0; i < 9; i++)
                {
                    if ((Input.GetKeyDown(KeyCode.Alpha1 + i) || Input.GetKeyDown(KeyCode.Keypad1 + i)) && palette.Count > 0 && i < palette[cat].Slots.Count)
                    {
                        PickSlot(cat, i);
                    }
                }
            }
            CursorKeys();
        }

        private void CursorKeys()
        {
            if (Ctrl)
            {
                return;
            }
            bool shift = Shift;
            if (shift && (Input.GetKey(KeyCode.UpArrow) || Input.GetKey(KeyCode.DownArrow) || Input.GetKey(KeyCode.LeftArrow) || Input.GetKey(KeyCode.RightArrow)))
            {
                int px = (Input.GetKey(KeyCode.RightArrow) ? 1 : 0) - (Input.GetKey(KeyCode.LeftArrow) ? 1 : 0);
                int pz = (Input.GetKey(KeyCode.UpArrow) ? 1 : 0) - (Input.GetKey(KeyCode.DownArrow) ? 1 : 0);
                Vector3 dir = Right * px + Up * pz;
                if (dir != Vector3.zero)
                {
                    pan += dir.normalized * Time.unscaledDeltaTime * Math.Max(Right.magnitude, 0.5f) * 10f;
                    ClampPan();
                }
                return;
            }
            int dx = 0;
            int dz = 0;
            bool down = false;
            Step(KeyCode.UpArrow, upDx, upDz, ref dx, ref dz, ref down);
            Step(KeyCode.DownArrow, -upDx, -upDz, ref dx, ref dz, ref down);
            Step(KeyCode.RightArrow, rightDx, rightDz, ref dx, ref dz, ref down);
            Step(KeyCode.LeftArrow, -rightDx, -rightDz, ref dx, ref dz, ref down);
            if (!shift)
            {
                Step(KeyCode.W, upDx, upDz, ref dx, ref dz, ref down);
                Step(KeyCode.S, -upDx, -upDz, ref dx, ref dz, ref down);
                Step(KeyCode.D, rightDx, rightDz, ref dx, ref dz, ref down);
                Step(KeyCode.A, -rightDx, -rightDz, ref dx, ref dz, ref down);
            }
            float now = Time.realtimeSinceStartup;
            if (down)
            {
                repeatAt = now + 0.3f;
                MoveCursor(Math.Sign(dx), Math.Sign(dz));
            }
            else if ((dx != 0 || dz != 0) && now >= repeatAt)
            {
                repeatAt = now + 0.075f;
                MoveCursor(Math.Sign(dx), Math.Sign(dz));
            }
        }

        private static void Step(KeyCode key, int sx, int sz, ref int dx, ref int dz, ref bool down)
        {
            bool pressed = Input.GetKeyDown(key);
            if (pressed || Input.GetKey(key))
            {
                dx += sx;
                dz += sz;
                down |= pressed;
            }
        }

        private Vector3 Right
        {
            get { return scan.PosOf(rightDx, rightDz, 0f) - scan.PosOf(0, 0, 0f); }
        }

        private Vector3 Up
        {
            get { return scan.PosOf(upDx, upDz, 0f) - scan.PosOf(0, 0, 0f); }
        }

        private void MoveCursor(int dx, int dz)
        {
            cx = Mathf.Clamp(cx + dx, -LevelFile.GridLimit, LevelFile.GridLimit);
            cz = Mathf.Clamp(cz + dz, -LevelFile.GridLimit, LevelFile.GridLimit);
            cursorOnGrid = true;
            KeepCursorInView();
        }

        private void KeepCursorInView()
        {
            Camera cam = Camera.main;
            if (cam == null)
            {
                return;
            }
            Vector3 p = cam.WorldToScreenPoint(scan.PosOf(cx, cz, scan.FloorY) - pan);
            float margin = Screen.height * 0.12f;
            if (p.x < margin)
            {
                pan -= Right;
            }
            else if (p.x > Screen.width - margin)
            {
                pan += Right;
            }
            if (p.y < margin)
            {
                pan -= Up;
            }
            else if (p.y > Screen.height - margin)
            {
                pan += Up;
            }
            ClampPan();
        }

        private void ClampPan()
        {
            Vector3 a = scan.PosOf(minX, minZ, 0f);
            Vector3 b = scan.PosOf(maxX, maxZ, 0f);
            float limitX = Math.Abs(b.x - a.x) * 0.6f;
            float limitZ = Math.Abs(b.z - a.z) * 0.6f;
            pan = new Vector3(Mathf.Clamp(pan.x, -limitX, limitX), 0f, Mathf.Clamp(pan.z, -limitZ, limitZ));
        }

        private bool OverUi(Vector2 mouse)
        {
            float scale = Scale;
            Vector2 gui = new Vector2(mouse.x / scale, (Screen.height - mouse.y) / scale);
            foreach (Rect r in blockers)
            {
                if (r.Contains(gui))
                {
                    return true;
                }
            }
            return false;
        }

        private bool FloorHit(Vector2 mouse, out Vector3 hit)
        {
            hit = Vector3.zero;
            Camera cam = Camera.main;
            if (cam == null)
            {
                return false;
            }
            Ray ray = cam.ScreenPointToRay(mouse);
            ray.origin += pan;
            Plane floor = new Plane(Vector3.up, new Vector3(0f, scan.FloorY, 0f));
            float d;
            if (!floor.Raycast(ray, out d))
            {
                return false;
            }
            hit = ray.GetPoint(d);
            return true;
        }

        private void Mouse()
        {
            Vector3 m = Input.mousePosition;
            bool moved = (m - lastMouse).sqrMagnitude > 0.5f;
            lastMouse = m;
            mouseLive |= moved || Input.GetMouseButtonDown(0) || Input.GetMouseButtonDown(1) || Input.GetMouseButtonDown(2);
            if (!mouseLive)
            {
                return;
            }
            bool overUi = OverUi(m);
            Vector3 hit;
            bool onFloor = FloorHit(m, out hit);
            if (panning)
            {
                if (Input.GetMouseButton(2) && onFloor)
                {
                    pan += panGrab - hit;
                    ClampPan();
                }
                else
                {
                    panning = false;
                }
                return;
            }
            if (Input.GetMouseButtonDown(2) && !overUi && onFloor)
            {
                panning = true;
                panGrab = hit;
                return;
            }
            EdgePan(m, overUi);
            if (moved && onFloor && !overUi)
            {
                LevelCell cell = scan.CellOf(hit);
                if (Math.Abs(cell.X) <= LevelFile.GridLimit && Math.Abs(cell.Z) <= LevelFile.GridLimit && (cell.X != cx || cell.Z != cz || !cursorOnGrid))
                {
                    cx = cell.X;
                    cz = cell.Z;
                    cursorOnGrid = true;
                    if (painting)
                    {
                        PaintAt(cx, cz);
                    }
                    if (erasing)
                    {
                        EraseAt(cx, cz);
                    }
                    if (dragArmed && (cx != dragX || cz != dragZ))
                    {
                        dragging = true;
                    }
                }
            }
            if (Input.GetMouseButtonUp(0))
            {
                if (painting)
                {
                    painting = false;
                    model.EndStroke();
                }
                if (dragging)
                {
                    FinishDrag();
                }
                dragArmed = dragging = false;
            }
            if (Input.GetMouseButtonUp(1) && erasing)
            {
                erasing = false;
                model.EndStroke();
            }
            if (overUi)
            {
                return;
            }
            float wheel = Input.mouseScrollDelta.y;
            if (Math.Abs(wheel) > 0.01f && (brush != null || carried != null || Target() != null))
            {
                Rotate(wheel < 0f ? 90 : -90);
            }
            if (!onFloor)
            {
                return;
            }
            if (Input.GetMouseButtonDown(0))
            {
                if (carried != null)
                {
                    PutDown(cx, cz);
                }
                else if (brush != null)
                {
                    model.BeginStroke();
                    painting = true;
                    strokeX = int.MinValue;
                    PaintAt(cx, cz);
                }
                else
                {
                    Thing top = model.Top(cx, cz);
                    if (top != null)
                    {
                        Select(cx, cz, top.Kind.Layer);
                        dragArmed = true;
                        dragX = cx;
                        dragZ = cz;
                        dragLayer = top.Kind.Layer;
                    }
                    else
                    {
                        hasSel = false;
                    }
                }
            }
            if (Input.GetMouseButtonDown(1))
            {
                if (carried != null)
                {
                    CancelCarry();
                    return;
                }
                model.BeginStroke();
                erasing = true;
                strokeX = int.MinValue;
                EraseAt(cx, cz);
            }
        }

        private void EdgePan(Vector3 m, bool overUi)
        {
            if (overUi || !Application.isFocused || m.x < 0 || m.y < 0 || m.x > Screen.width || m.y > Screen.height)
            {
                return;
            }
            float edge = 3f;
            Vector3 move = Vector3.zero;
            if (m.x <= edge)
            {
                move -= Right;
            }
            else if (m.x >= Screen.width - edge)
            {
                move += Right;
            }
            if (m.y <= edge)
            {
                move -= Up;
            }
            else if (m.y >= Screen.height - edge)
            {
                move += Up;
            }
            if (move != Vector3.zero)
            {
                pan += move * Time.unscaledDeltaTime * 6f;
                ClampPan();
            }
        }

        private void Select(int x, int z, KindLayer layer)
        {
            hasSel = true;
            selX = x;
            selZ = z;
            selLayer = layer;
        }

        private Thing Selected()
        {
            if (!hasSel || model == null)
            {
                return null;
            }
            Thing t = model.At(selX, selZ, selLayer);
            if (t == null)
            {
                hasSel = false;
            }
            return t;
        }

        private Thing Target()
        {
            return Selected() ?? (cursorOnGrid ? model.Top(cx, cz) : null);
        }

        private void PaintAt(int x, int z)
        {
            if (brush == null || (x == strokeX && z == strokeZ))
            {
                return;
            }
            strokeX = x;
            strokeZ = z;
            LevelPlacement p = brush.Clone();
            p.X = x;
            p.Z = z;
            Fit fit = model.CanPlace(p);
            if (!fit.Ok)
            {
                if (fit.Reason != "already here")
                {
                    Toast("Can't place here: " + fit.Reason, true);
                }
                return;
            }
            model.Place(p);
        }

        private void EraseAt(int x, int z)
        {
            if (x == strokeX && z == strokeZ)
            {
                return;
            }
            strokeX = x;
            strokeZ = z;
            Thing gone = model.Remove(x, z);
            if (gone != null)
            {
                Toast("Removed the " + model.Label(gone).ToLowerInvariant(), false);
            }
        }

        private void FinishDrag()
        {
            Fit fit = DragFit();
            if (!fit.Ok)
            {
                Toast("Can't move there: " + fit.Reason, true);
                return;
            }
            if (model.Move(dragX, dragZ, dragLayer, cx, cz))
            {
                Select(cx, cz, dragLayer);
            }
        }

        private Fit DragFit()
        {
            Thing t = model.At(dragX, dragZ, dragLayer);
            if (t == null)
            {
                return new Fit(FitKind.Blocked, "nothing to move");
            }
            if (dragX == cx && dragZ == cz)
            {
                return new Fit(FitKind.Free, null);
            }
            LevelPlacement p = t.ToPlacement();
            p.X = cx;
            p.Z = cz;
            return model.CanPlace(p);
        }

        private void Act(int x, int z)
        {
            if (carried != null)
            {
                PutDown(x, z);
            }
            else if (brush != null)
            {
                LevelPlacement p = brush.Clone();
                p.X = x;
                p.Z = z;
                Fit fit = model.CanPlace(p);
                if (!fit.Ok)
                {
                    Toast("Can't place here: " + fit.Reason, true);
                    return;
                }
                model.Place(p);
            }
            else
            {
                PickUp(x, z);
            }
        }

        private void PickUp(int x, int z)
        {
            LevelPlacement p = model.PickUp(x, z);
            if (p == null)
            {
                Toast("Nothing here to pick up", true);
                return;
            }
            carried = p;
            hasSel = false;
            previewKey = null;
            Toast("Carrying the " + LevelEditModel.Label(p.Kind, p.Item, model.Facts).ToLowerInvariant() + ": Enter or click puts it down, Esc puts it back", false);
        }

        private void PutDown(int x, int z)
        {
            LevelPlacement p = carried.Clone();
            p.X = x;
            p.Z = z;
            Fit fit = model.CanPlace(p);
            if (!fit.Ok)
            {
                Toast("Can't put it here: " + fit.Reason, true);
                return;
            }
            model.Place(p);
            carried = null;
            previewKey = null;
            Select(x, z, LevelKinds.Find(p.Kind).Layer);
        }

        private void CancelCarry()
        {
            carried = null;
            previewKey = null;
            model.Undo();
            Toast("Put back", false);
        }

        private void RemoveAt(int x, int z)
        {
            if (carried != null)
            {
                carried = null;
                previewKey = null;
                Toast("Dropped what you were carrying", false);
                return;
            }
            Thing gone = model.Remove(x, z);
            Toast(gone == null ? "Nothing to remove here" : "Removed the " + model.Label(gone).ToLowerInvariant(), gone == null);
        }

        private void Rotate(int by)
        {
            if (carried != null)
            {
                carried.Rot = ((carried.Rot + by) % 360 + 360) % 360;
                previewKey = null;
                return;
            }
            if (brush != null)
            {
                brush.Rot = ((brush.Rot + by) % 360 + 360) % 360;
                previewKey = null;
                return;
            }
            Thing t = Target();
            if (t == null || !model.Rotate(t.X, t.Z, t.Kind.Layer, by))
            {
                Toast("Nothing to rotate here", true);
            }
        }

        private void Copy()
        {
            Thing t = (cursorOnGrid ? model.Top(cx, cz) : null) ?? Selected();
            if (t == null)
            {
                Toast("Nothing here to copy", true);
                return;
            }
            brush = t.ToPlacement();
            carried = null;
            MatchSlot();
            previewKey = null;
            Toast("Brush: " + model.Label(t) + ". Enter or click places copies", false);
        }

        private void Paste()
        {
            if (brush == null)
            {
                Toast("Copy something first: Ctrl+C on an object", true);
                return;
            }
            Act(cx, cz);
        }

        private void Cycle(int by)
        {
            if (palette.Count == 0)
            {
                return;
            }
            int n = palette[cat].Slots.Count;
            int from = slot < 0 ? (by > 0 ? -1 : 0) : slot;
            PickSlot(cat, ((from + by) % n + n) % n);
        }

        private void Chef(int x, int z)
        {
            Fit fit = model.CanChef(x, z);
            if (!fit.Ok)
            {
                Toast("No chef start here: " + fit.Reason, true);
                return;
            }
            model.ToggleChef(x, z);
        }

        private void Undo()
        {
            carried = null;
            previewKey = null;
            Toast(model.Undo() ? "Undone" : "Nothing to undo", false);
        }

        private void Redo()
        {
            Toast(model.Redo() ? "Redone" : "Nothing to redo", false);
        }

        private void Back()
        {
            if (carried != null)
            {
                CancelCarry();
            }
            else if (painting || erasing)
            {
                painting = erasing = false;
                model.EndStroke();
            }
            else if (hasSel)
            {
                hasSel = false;
            }
            else if (brush != null)
            {
                DropBrush();
                Toast("Select tool. Esc again leaves the editor", false);
            }
            else
            {
                Exit();
            }
        }

        private void Confirm(string title, List<string> lines, params KeyValuePair<string, Action>[] buttons)
        {
            confirmTitle = title;
            confirmLines.Clear();
            confirmLines.AddRange(lines);
            confirmButtons.Clear();
            confirmButtons.AddRange(buttons);
            modal = Modal.Confirm;
        }

        private static KeyValuePair<string, Action> Choice(string label, Action action)
        {
            return new KeyValuePair<string, Action>(label, action);
        }

        private List<string> Serious()
        {
            List<string> lines = new List<string>();
            foreach (LevelProblem p in problems)
            {
                if (p.Serious)
                {
                    lines.Add(p.Text);
                }
            }
            return lines;
        }

        private LevelFile Validated()
        {
            LevelFile l = model.Level;
            if (string.IsNullOrEmpty(l.Name) || l.Name.Trim().Length == 0)
            {
                l.Name = "My " + l.Base.Title;
            }
            try
            {
                LevelPlan.Validate(l);
                return l;
            }
            catch (FormatException e)
            {
                Toast(e.Message, true);
                return null;
            }
        }

        private void Test(bool anyway)
        {
            List<string> serious = Serious();
            if (!anyway && serious.Count > 0)
            {
                Confirm("Test with problems?", serious, Choice("TEST ANYWAY", () => Test(true)), Choice("BACK", () => { }));
                return;
            }
            LevelFile l = Validated();
            if (l == null)
            {
                return;
            }
            LevelFile play = LevelEditModel.Clone(l);
            play.Id = string.IsNullOrEmpty(l.Id) ? "000000000000" : l.Id;
            LevelRunner.TestReturn = LevelEditModel.Clone(l);
            LevelRunner.TestDirty = model.Dirty;
            CoreHost.Instance.Log.Info("level editor: testing " + play.Id + " with " + play.Layout.Place.Count + " placed, " + play.Layout.Remove.Count + " removed");
            LevelRunner.Start(play, false);
        }

        private void Save(bool anyway)
        {
            List<string> serious = Serious();
            if (!anyway && serious.Count > 0)
            {
                Confirm("Save with problems?", serious, Choice("SAVE ANYWAY", () => Save(true)), Choice("BACK", () => { }));
                return;
            }
            LevelFile l = Validated();
            if (l == null)
            {
                return;
            }
            string levels = LevelRunner.LevelsDir;
            if (string.IsNullOrEmpty(levels))
            {
                Toast("No levels folder: start the game from Swofty Launcher to save", true);
                return;
            }
            byte[] png = null;
            try
            {
                png = Thumbnail.Capture(1280, 720, SetCapturing, pan);
            }
            catch (Exception e)
            {
                CoreHost.Instance.Log.Warn("level editor: no thumbnail: " + Events.Describe(e));
            }
            try
            {
                string dir = LevelStore.Save(levels, l, png, LevelRunner.Random);
                model.MarkSaved();
                LevelRunner.Send(LevelInbox.LevelSaved(dir, l.Id, l.Version));
                CoreHost.Instance.Log.Info("level editor: saved " + l.Id + " v" + l.Version + " to " + dir + (png == null ? " (no thumbnail)" : " with a " + png.Length + " byte thumbnail"));
                Toast("Saved " + l.Name + ", version " + l.Version, false);
            }
            catch (Exception e)
            {
                CoreHost.Instance.Log.Error("level editor: save failed: " + Events.Describe(e));
                Toast("Could not save: " + e.Message, true);
            }
        }

        private void SetCapturing(bool on)
        {
            capturing = on;
            if (preview != null)
            {
                preview.SetActive(!on);
            }
        }

        private void Exit()
        {
            if (model != null && model.Dirty)
            {
                Confirm("Leave the editor?", new List<string> { "Your changes since the last save will be lost." },
                    Choice("SAVE AND LEAVE", () =>
                    {
                        Save(true);
                        if (model != null && !model.Dirty)
                        {
                            Leave();
                        }
                    }),
                    Choice("LEAVE", Leave),
                    Choice("STAY", () => { }));
                return;
            }
            Leave();
        }

        private void Leave()
        {
            CoreHost.Instance.Log.Info("level editor: exit");
            EndKitchen();
            LevelRunner.ToMainMenu();
        }

        private void ClearGhosts()
        {
            foreach (GameObject g in ghosts)
            {
                if (g != null)
                {
                    Destroy(g);
                }
            }
            ghosts.Clear();
        }

        private void ClearPreview()
        {
            if (preview != null)
            {
                Destroy(preview);
                preview = null;
            }
            foreach (Material m in previewMats)
            {
                if (m != null)
                {
                    Destroy(m);
                }
            }
            previewMats.Clear();
            previewKey = null;
        }

        private void Rebuild()
        {
            if (model == null || scan == null)
            {
                return;
            }
            ClearGhosts();
            Ghosts.Restore(hidden);
            List<Thing> all = model.All();
            Dictionary<string, Thing> stations = new Dictionary<string, Thing>();
            foreach (Thing t in all)
            {
                if (t.Kind.Layer == KindLayer.Station)
                {
                    stations[t.X + "," + t.Z] = t;
                }
            }
            foreach (KitchenObject o in scan.Objects)
            {
                Thing now = model.At(o.X, o.Z, o.Kind.Layer);
                if (now == null || now.Placed)
                {
                    Ghosts.Hide(o.Go, hidden);
                }
            }
            foreach (Thing t in all)
            {
                if (t.Placed)
                {
                    GameObject g = Ghost(t.ToPlacement(), "Swofty ghost " + t.Kind.Name, stations);
                    if (g != null)
                    {
                        ghosts.Add(g);
                    }
                }
            }
            previewKey = null;
            Selected();
        }

        private GameObject Ghost(LevelPlacement p, string name, Dictionary<string, Thing> stations)
        {
            ContentEntry from = LevelKinds.IsContent(p.Kind) ? ContentOf(p.Kind) : null;
            GameObject proto = from == null ? null : ContentKitchen.Prototype(p.Kind);
            if (proto != null)
            {
                GameObject made = Ghosts.Make(proto, name, true);
                if (made.transform.childCount > 0)
                {
                    PlaceContentGhost(made, proto, p, stations);
                    return made;
                }
                UnityEngine.Object.Destroy(made);
            }
            KitchenObject template = from == null ? scan.TemplateFor(p) : ContentTemplate(p, from);
            if (template == null)
            {
                if (!LevelKinds.IsContent(p.Kind))
                {
                    return null;
                }
                EditorIcon icon;
                ingredientIcons.TryGetValue(p.Kind, out icon);
                GameObject marker = Ghosts.Marker(name, icon == null ? null : icon.Texture, scan.CellSize);
                marker.transform.position = MarkerPosition(p, stations);
                marker.transform.rotation = Quaternion.Euler(0f, p.Rot, 0f);
                return marker;
            }
            GameObject g = Ghosts.Make(template.Go, name);
            if (p.Kind == "crate" && p.Item != template.Item)
            {
                CrateLids.Paint(g, template.Go, LayoutApplier.CrateItem(scan, p.Item));
            }
            Transform src = template.Go.transform;
            g.transform.position = GhostPosition(p, template, stations);
            g.transform.rotation = Quaternion.Euler(0f, p.Rot, 0f) * Quaternion.Inverse(Quaternion.Euler(0f, src.eulerAngles.y, 0f)) * src.rotation;
            return g;
        }

        private void PlaceContentGhost(GameObject g, GameObject proto, LevelPlacement p, Dictionary<string, Thing> stations)
        {
            ContentPrototype info = proto.GetComponent<ContentPrototype>();
            Quaternion rot = Quaternion.Euler(0f, p.Rot, 0f);
            if (info != null && info.HasTemplate)
            {
                g.transform.position = scan.PosOf(p.X, p.Z, info.Y);
                g.transform.rotation = rot * Quaternion.Inverse(Quaternion.Euler(0f, info.Rotation.eulerAngles.y, 0f)) * info.Rotation;
                g.transform.localScale = info.Scale;
                return;
            }
            if (info != null && info.Floor)
            {
                Vector3 cell = scan.CellSize;
                g.transform.position = scan.PosOf(p.X, p.Z, scan.FloorY + 0.02f);
                g.transform.localScale = new Vector3(Mathf.Max(0.5f, cell.x) * 0.98f, 0.04f, Mathf.Max(0.5f, cell.z) * 0.98f);
                g.transform.rotation = rot;
                return;
            }
            g.transform.position = MarkerPosition(p, stations);
            g.transform.rotation = rot;
        }

        private Vector3 ContentGhostPosition(LevelPlacement p, Dictionary<string, Thing> stations)
        {
            GameObject proto = ContentKitchen.Prototype(p.Kind);
            ContentPrototype info = proto == null ? null : proto.GetComponent<ContentPrototype>();
            if (info != null && info.HasTemplate)
            {
                return scan.PosOf(p.X, p.Z, info.Y);
            }
            if (info != null && info.Floor)
            {
                return scan.PosOf(p.X, p.Z, scan.FloorY + 0.02f);
            }
            return MarkerPosition(p, stations);
        }

        private KitchenObject ContentTemplate(LevelPlacement p, ContentEntry e)
        {
            if (e.Template == null)
            {
                return null;
            }
            LevelPlacement stand = p.Clone();
            stand.Kind = e.Template;
            if (e.Template == "crate")
            {
                foreach (KitchenObject o in scan.Objects)
                {
                    if (o.Kind.Name == "crate")
                    {
                        stand.Item = o.Item;
                        break;
                    }
                }
            }
            return scan.TemplateFor(stand);
        }

        private Vector3 GhostPosition(LevelPlacement p, KitchenObject template, Dictionary<string, Thing> stations)
        {
            if (template.Kind.Layer == KindLayer.Station)
            {
                return scan.PosOf(p.X, p.Z, template.Go.transform.position.y);
            }
            return ItemPosition(p, stations, template.Lift);
        }

        private Vector3 MarkerPosition(LevelPlacement p, Dictionary<string, Thing> stations)
        {
            LevelKind k = LevelKinds.Find(p.Kind);
            return k != null && k.Layer == KindLayer.Item ? ItemPosition(p, stations, 0f) : scan.PosOf(p.X, p.Z, scan.FloorY);
        }

        private Vector3 ItemPosition(LevelPlacement p, Dictionary<string, Thing> stations, float lift)
        {
            Thing station = null;
            if (stations != null)
            {
                stations.TryGetValue(p.X + "," + p.Z, out station);
            }
            else
            {
                station = model.At(p.X, p.Z, KindLayer.Station);
            }
            if (station != null && !station.Placed)
            {
                foreach (KitchenObject o in scan.At(p.X, p.Z))
                {
                    if (o.Kind.Layer == KindLayer.Station)
                    {
                        return LayoutApplier.AttachPoint(o.Go) + Vector3.up * lift;
                    }
                }
            }
            if (station != null)
            {
                KitchenObject st = scan.TemplateFor(station.ToPlacement());
                if (st != null)
                {
                    Transform t = st.Go.transform;
                    Vector3 offset = LayoutApplier.AttachPoint(st.Go) - t.position;
                    Quaternion turn = Quaternion.Euler(0f, station.Rot - t.eulerAngles.y, 0f);
                    return scan.PosOf(p.X, p.Z, t.position.y) + turn * offset + Vector3.up * lift;
                }
            }
            return scan.PosOf(p.X, p.Z, scan.FloorY + 1f);
        }

        private LevelPlacement PreviewPlacement(out Fit fit)
        {
            fit = new Fit(FitKind.Free, null);
            if (!cursorOnGrid)
            {
                return null;
            }
            LevelPlacement p = null;
            if (carried != null)
            {
                p = carried.Clone();
            }
            else if (dragging)
            {
                Thing t = model.At(dragX, dragZ, dragLayer);
                p = t == null ? null : t.ToPlacement();
            }
            else if (brush != null)
            {
                p = brush.Clone();
            }
            if (p == null)
            {
                return null;
            }
            p.X = cx;
            p.Z = cz;
            fit = dragging ? DragFit() : model.CanPlace(p);
            return p;
        }

        private void UpdatePreview()
        {
            Fit fit;
            LevelPlacement p = PreviewPlacement(out fit);
            string key = p == null ? null : p.Kind + "/" + p.Item + "/" + p.Rot + "/" + fit.Kind;
            if (key != previewKey)
            {
                ClearPreview();
                previewKey = key;
                if (p != null)
                {
                    preview = Ghost(p, "Swofty preview", null);
                    if (preview != null)
                    {
                        Color tint = fit.Kind == FitKind.Blocked ? new Color(1f, 0.35f, 0.3f) : fit.Kind == FitKind.Replaces ? new Color(1f, 0.85f, 0.45f) : new Color(0.6f, 1f, 0.6f);
                        previewMats.AddRange(Ghosts.Tint(preview, tint));
                    }
                }
            }
            if (preview != null && p != null)
            {
                ContentEntry from = LevelKinds.IsContent(p.Kind) ? ContentOf(p.Kind) : null;
                KitchenObject template = from == null ? scan.TemplateFor(p) : ContentKitchen.Prototype(p.Kind) != null ? null : ContentTemplate(p, from);
                float bob = 0.12f + Mathf.Sin(Time.realtimeSinceStartup * 5f) * 0.04f;
                preview.transform.position = (template == null ? ContentGhostPosition(p, null) : GhostPosition(p, template, null)) + Vector3.up * bob;
                preview.SetActive(!capturing);
            }
        }

        private void PreCull(Camera cam)
        {
            if (cam != Camera.main || view != View.Kitchen || capturing || panApplied)
            {
                return;
            }
            panSaved = cam.transform.position;
            cam.transform.position = panSaved + pan;
            panApplied = true;
            if (viewSize.x > 0f && viewSize.x <= Screen.width && viewSize.y <= Screen.height)
            {
                cam.rect = new Rect(0f, 1f - viewSize.y / Screen.height, viewSize.x / Screen.width, viewSize.y / Screen.height);
            }
        }

        private void PostRender(Camera cam)
        {
            if (cam != Camera.main)
            {
                return;
            }
            try
            {
                if (!capturing && Shown)
                {
                    DrawWorld();
                }
            }
            catch (Exception)
            {
            }
            finally
            {
                if (panApplied)
                {
                    cam.transform.position = panSaved;
                    panApplied = false;
                }
            }
        }

        private void DrawWorld()
        {
            if (view != View.Kitchen || scan == null || model == null || lineMat == null)
            {
                return;
            }
            Vector3 size = scan.CellSize;
            Vector3 half = new Vector3(size.x, 0f, size.z) * 0.5f;
            float y = scan.FloorY + 0.03f;
            lineMat.SetPass(0);
            GL.PushMatrix();
            if (showGrid)
            {
                GL.Begin(GL.QUADS);
                GL.Color(new Color(1f, 0.97f, 0.88f, 0.42f));
                float w = Math.Min(size.x, size.z) * 0.025f;
                for (int x = minX; x <= maxX + 1; x++)
                {
                    Line(scan.PosOf(x, minZ, y) - half, scan.PosOf(x, maxZ + 1, y) - half, w);
                }
                for (int z = minZ; z <= maxZ + 1; z++)
                {
                    Line(scan.PosOf(minX, z, y) - half, scan.PosOf(maxX + 1, z, y) - half, w);
                }
                GL.End();
            }
            foreach (LevelCell chef in model.Level.Layout.Chefs)
            {
                Quad(scan.PosOf(chef.X, chef.Z, y + 0.01f), size * 0.62f, new Color(0.25f, 0.6f, 1f, 0.75f));
            }
            if (hasSel && Selected() != null)
            {
                Outline(scan.PosOf(selX, selZ, y + 0.02f), size, 0.08f, new Color(1f, 0.82f, 0.2f, 0.95f));
            }
            if (cursorOnGrid && modal == Modal.None)
            {
                Fit fit;
                LevelPlacement p = PreviewPlacement(out fit);
                Color c = p == null ? new Color(1f, 1f, 1f, 0.22f)
                    : fit.Kind == FitKind.Blocked ? new Color(0.95f, 0.2f, 0.15f, 0.5f)
                    : fit.Kind == FitKind.Replaces ? new Color(1f, 0.7f, 0.15f, 0.45f)
                    : new Color(0.3f, 0.9f, 0.35f, 0.45f);
                Quad(scan.PosOf(cx, cz, y + 0.015f), size, c);
                Outline(scan.PosOf(cx, cz, y + 0.025f), size, 0.04f, new Color(1f, 1f, 1f, 0.9f));
            }
            GL.PopMatrix();
        }

        private static void Line(Vector3 a, Vector3 b, float width)
        {
            Vector3 side = Vector3.Cross(b - a, Vector3.up).normalized * (width * 0.5f);
            GL.Vertex(a - side);
            GL.Vertex(a + side);
            GL.Vertex(b + side);
            GL.Vertex(b - side);
        }

        private static void Quad(Vector3 c, Vector3 size, Color color)
        {
            float hx = size.x * 0.48f;
            float hz = size.z * 0.48f;
            GL.Begin(GL.QUADS);
            GL.Color(color);
            GL.Vertex(c + new Vector3(-hx, 0f, -hz));
            GL.Vertex(c + new Vector3(-hx, 0f, hz));
            GL.Vertex(c + new Vector3(hx, 0f, hz));
            GL.Vertex(c + new Vector3(hx, 0f, -hz));
            GL.End();
        }

        private static void Outline(Vector3 c, Vector3 size, float width, Color color)
        {
            float hx = size.x * 0.5f;
            float hz = size.z * 0.5f;
            float w = width * Math.Max(size.x, 0.5f);
            GL.Begin(GL.QUADS);
            GL.Color(color);
            Strip(c, -hx, -hz, hx, -hz + w);
            Strip(c, -hx, hz - w, hx, hz);
            Strip(c, -hx, -hz, -hx + w, hz);
            Strip(c, hx - w, -hz, hx, hz);
            GL.End();
        }

        private static void Strip(Vector3 c, float x0, float z0, float x1, float z1)
        {
            GL.Vertex(c + new Vector3(x0, 0f, z0));
            GL.Vertex(c + new Vector3(x0, 0f, z1));
            GL.Vertex(c + new Vector3(x1, 0f, z1));
            GL.Vertex(c + new Vector3(x1, 0f, z0));
        }
    }

    internal static class Thumbnail
    {
        internal static byte[] Capture(int width, int height, Action<bool> capturing, Vector3 pan)
        {
            Camera cam = Camera.main;
            if (cam == null)
            {
                throw new InvalidOperationException("no camera");
            }
            capturing(true);
            RenderTexture rt = new RenderTexture(width, height, 24, RenderTextureFormat.ARGB32);
            RenderTexture previousTarget = cam.targetTexture;
            RenderTexture previousActive = RenderTexture.active;
            Vector3 position = cam.transform.position;
            Rect previousRect = cam.rect;
            cam.rect = new Rect(0f, 0f, 1f, 1f);
            Texture2D tex = new Texture2D(width, height, TextureFormat.RGB24, false);
            try
            {
                cam.transform.position = position + pan;
                cam.targetTexture = rt;
                cam.Render();
                RenderTexture.active = rt;
                tex.ReadPixels(new Rect(0, 0, width, height), 0, 0);
                tex.Apply();
            }
            finally
            {
                cam.transform.position = position;
                cam.targetTexture = previousTarget;
                cam.rect = previousRect;
                RenderTexture.active = previousActive;
                capturing(false);
                UnityEngine.Object.Destroy(rt);
            }
            byte[] png = Encode(tex);
            UnityEngine.Object.Destroy(tex);
            return png;
        }

        internal static Texture2D Load(byte[] png)
        {
            Texture2D tex = new Texture2D(2, 2, TextureFormat.RGB24, false);
            tex.hideFlags = HideFlags.HideAndDontSave;
            Type conv = R.T("UnityEngine.ImageConversion");
            MethodInfo m = conv == null ? null : conv.GetMethod("LoadImage", BindingFlags.Public | BindingFlags.Static, null, new[] { typeof(Texture2D), typeof(byte[]) }, null);
            if (m != null)
            {
                m.Invoke(null, new object[] { tex, png });
                return tex;
            }
            MethodInfo own = typeof(Texture2D).GetMethod("LoadImage", BindingFlags.Public | BindingFlags.Instance, null, new[] { typeof(byte[]) }, null);
            if (own == null)
            {
                throw new MissingMethodException("Texture2D", "LoadImage");
            }
            own.Invoke(tex, new object[] { png });
            return tex;
        }

        private static byte[] Encode(Texture2D tex)
        {
            Type conv = R.T("UnityEngine.ImageConversion");
            MethodInfo m = conv == null ? null : conv.GetMethod("EncodeToPNG", BindingFlags.Public | BindingFlags.Static, null, new[] { typeof(Texture2D) }, null);
            if (m != null)
            {
                return (byte[])m.Invoke(null, new object[] { tex });
            }
            MethodInfo own = typeof(Texture2D).GetMethod("EncodeToPNG", BindingFlags.Public | BindingFlags.Instance, null, Type.EmptyTypes, null);
            if (own == null)
            {
                throw new MissingMethodException("Texture2D", "EncodeToPNG");
            }
            return (byte[])own.Invoke(tex, null);
        }
    }
}

using System;
using System.Collections;
using System.Collections.Generic;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal sealed class ContentItemTag : MonoBehaviour
    {
        public string Id;
        public string Prep;
        public List<string> VariantPreps = new List<string>();
        public List<GameObject> Variants = new List<GameObject>();

        private static readonly Dictionary<string, ContentItemTag> byName = new Dictionary<string, ContentItemTag>(StringComparer.Ordinal);

        internal static void Remember(ContentItemTag tag)
        {
            byName[tag.gameObject.name] = tag;
        }

        internal static void Forget()
        {
            byName.Clear();
        }

        private void Awake()
        {
            ContentItemTag from;
            if (string.IsNullOrEmpty(Id) && byName.TryGetValue(gameObject.name.Replace("(Clone)", string.Empty).Trim(), out from) && from != null && from != this)
            {
                Id = from.Id;
                Prep = from.Prep;
                VariantPreps = new List<string>(from.VariantPreps);
                Variants = new List<GameObject>(from.Variants);
            }
            Type net = R.T("NetworkUtils");
            for (int i = 0; i < Variants.Count; i++)
            {
                if (Variants[i] != null && net != null)
                {
                    R.SCall(net, "RegisterSpawnablePrefab", gameObject, Variants[i]);
                }
            }
        }

        internal GameObject VariantFor(string prep)
        {
            int i = VariantPreps.IndexOf(prep);
            return i < 0 ? null : Variants[i];
        }
    }

    internal static class ContentKitchen
    {
        internal const int UidBase = 0x53570000;
        internal const int RecipeBase = UidBase + 0x8000;
        internal const int LevelBase = UidBase + 0xC000;
        private const int PartBase = UidBase + 0x10000;
        private const int ChopStages = 3;
        internal const string BurntPrep = "burnt";
        private const int BurntSlot = 15;
        private const string BurntTint = "#2b2622";

        private static readonly Dictionary<string, ScriptableObject> nodes = new Dictionary<string, ScriptableObject>(StringComparer.Ordinal);
        private static readonly Dictionary<string, ScriptableObject> orders = new Dictionary<string, ScriptableObject>(StringComparer.Ordinal);
        private static readonly Dictionary<int, string> recipeByUid = new Dictionary<int, string>();
        private static readonly Dictionary<int, int> timeByUid = new Dictionary<int, int>();
        private static readonly Dictionary<string, GameObject> prefabs = new Dictionary<string, GameObject>(StringComparer.Ordinal);
        private static readonly Dictionary<string, GameObject> prototypes = new Dictionary<string, GameObject>(StringComparer.Ordinal);
        private static GameObject root;
        private static string builtFor;
        private static CoreLog log;

        internal static void Init(CoreLog coreLog)
        {
            log = coreLog;
        }

        internal static string RecipeFor(int uid)
        {
            string id;
            return recipeByUid.TryGetValue(uid, out id) ? id : null;
        }

        internal static int TimeFor(int uid)
        {
            int t;
            return timeByUid.TryGetValue(uid, out t) ? t : 0;
        }

        internal static ScriptableObject Node(string ingredient, string prep)
        {
            ContentItem item = Content.Content.Find(ingredient);
            if (item == null || item.Kind != ContentKind.Ingredient)
            {
                return null;
            }
            string p = string.IsNullOrEmpty(prep) ? "raw" : prep;
            IngredientDefinition def = (IngredientDefinition)item.Definition;
            int slot = p == "raw" ? 0 : p == BurntPrep ? BurntSlot : def.PrepList.IndexOf(p) + 1;
            if (slot < 0 || (p != "raw" && slot == 0))
            {
                return null;
            }
            string key = item.Id + "|" + p;
            ScriptableObject node;
            if (nodes.TryGetValue(key, out node) && node != null)
            {
                return node;
            }
            node = ScriptableObject.CreateInstance(R.Need("IngredientOrderNode"));
            node.name = p == "raw" ? item.Name : Title(PrepName(p)) + " " + item.Name;
            node.hideFlags = HideFlags.DontUnloadUnusedAsset;
            R.Set(node, "m_uID", UidBase + item.Number * 16 + slot);
            Sprite icon = IconFor(item);
            R.Set(node, "m_iconSprite", icon);
            R.Set(node, "m_colour", ContentAssets.Colour(def.Tint, Color.white));
            string lid = ContentAssets.PathOf(item, def.CrateIcon ?? item.IconPath);
            if (lid != null)
            {
                object sub = Activator.CreateInstance(R.Need("SubTexture2D"));
                Texture2D tex = ContentAssets.Texture(lid);
                R.Set(sub, "m_atlasTexture", tex);
                R.Set(sub, "m_subRect", new Rect(0f, 0f, tex.width, tex.height));
                R.Set(node, "m_crateLid", sub);
            }
            nodes[key] = node;
            return node;
        }

        internal static Sprite IconFor(ContentItem item)
        {
            if (item.IconPath == null)
            {
                return null;
            }
            try
            {
                Sprite s = ContentAssets.Sprite(ContentAssets.PathOf(item, item.IconPath));
                item.IconObject = s.texture;
                return s;
            }
            catch (Exception e)
            {
                log.Warn("content " + item.Id + ": icon " + item.IconPath + ": " + e.Message);
                return null;
            }
        }

        internal static List<UnityEngine.Object> MatchingNodes()
        {
            List<UnityEngine.Object> list = new List<UnityEngine.Object>();
            foreach (ContentItem item in Content.Content.All)
            {
                if (item.Kind != ContentKind.Ingredient)
                {
                    continue;
                }
                IngredientDefinition def = (IngredientDefinition)item.Definition;
                list.Add(Node(item.Id, "raw"));
                foreach (string p in def.PrepList)
                {
                    list.Add(Node(item.Id, p));
                }
            }
            foreach (KeyValuePair<string, ScriptableObject> o in orders)
            {
                list.Add(o.Value);
            }
            list.RemoveAll(o => o == null);
            return list;
        }

        internal static void Prepare(KitchenScan scan)
        {
            string key = scan == null ? "?" : UnityEngine.SceneManagement.SceneManager.GetActiveScene().name + "#" + Time.frameCount;
            if (builtFor == key)
            {
                return;
            }
            builtFor = key;
            if (root != null)
            {
                UnityEngine.Object.DestroyImmediate(root);
            }
            prefabs.Clear();
            prototypes.Clear();
            ContentItemTag.Forget();
            root = new GameObject("Swofty content");
            root.SetActive(false);
            UnityEngine.Object.DontDestroyOnLoad(root);
            Templates t = Templates.From(scan);
            GameObject look = t.AnyPlateable ?? t.Counter;
            Material lookMaterial = look == null ? null : ContentAssets.FirstMaterial(look);
            if (lookMaterial != null)
            {
                ContentAssets.DefaultTemplate = new Material(lookMaterial);
                ContentAssets.DefaultTemplate.hideFlags = HideFlags.DontUnloadUnusedAsset;
            }
            BuiltIns.Add(BuiltIns.Ingredients, Templates.CrateNames);
            foreach (ContentItem item in Content.Content.All)
            {
                try
                {
                    switch (item.Kind)
                    {
                        case ContentKind.Ingredient:
                            BuildIngredient(item, t);
                            break;
                        case ContentKind.Station:
                            prototypes[item.Id] = ContentStations.Build(item, t, root.transform);
                            break;
                        case ContentKind.Surface:
                        case ContentKind.Pickup:
                            prototypes[item.Id] = ContentMovement.BuildPrototype(item, root.transform);
                            break;
                        case ContentKind.Prop:
                            prototypes[item.Id] = ContentProps.BuildPrototype(item, root.transform, t.Counter);
                            break;
                    }
                }
                catch (Exception e)
                {
                    log.Error("content " + item.Id + " could not be built: " + Events.Describe(e));
                }
            }
            List<KeyValuePair<ScriptableObject, GameObject>> plated = new List<KeyValuePair<ScriptableObject, GameObject>>();
            foreach (KeyValuePair<string, GameObject> f in prefabs)
            {
                ContentItemTag tag = f.Value == null || f.Key.EndsWith("|crate", StringComparison.Ordinal) ? null : f.Value.GetComponent<ContentItemTag>();
                ScriptableObject node = tag == null ? null : Node(tag.Id, tag.Prep);
                if (node != null && f.Value.GetComponent(R.Need("IngredientPropertiesComponent")) != null)
                {
                    plated.Add(new KeyValuePair<ScriptableObject, GameObject>(node, f.Value));
                }
            }
            int lookups = 0;
            try
            {
                lookups = ContentPlates.Add(plated, root.transform);
            }
            catch (Exception e)
            {
                log.Warn("content: plate looks: " + Events.Describe(e));
            }
            log.Info("content: built " + prefabs.Count + " ingredient prefab(s) and " + prototypes.Count + " placeable(s) for " + key + "; " + plated.Count + " plated look(s) in " + lookups + " meal lookup(s)");
        }

        internal static GameObject IngredientPrefab(string id)
        {
            GameObject p;
            return prefabs.TryGetValue(id + "|crate", out p) ? p : null;
        }

        internal static GameObject Prototype(string id)
        {
            GameObject p;
            return prototypes.TryGetValue(id, out p) ? p : null;
        }

        private static void BuildIngredient(ContentItem item, Templates t)
        {
            IngredientDefinition def = (IngredientDefinition)item.Definition;
            bool chops = def.PrepList.Contains("chopped");
            GameObject looks = def.LooksLike == null ? null : t.Plateable(def.LooksLike);
            GameObject plateTemplate = looks ?? t.AnyPlateable;
            if (plateTemplate == null)
            {
                throw new InvalidOperationException("the kitchen has no ingredient to build it from");
            }
            Dictionary<string, GameObject> forms = new Dictionary<string, GameObject>(StringComparer.Ordinal);
            foreach (string p in def.PrepList)
            {
                forms[p] = Form(item, def, p, plateTemplate, null);
            }
            string cooked = def.PrepList.Find(p => p != "chopped");
            GameObject burnt = cooked == null ? null : Form(item, def, BurntPrep, plateTemplate, null);
            GameObject crate;
            if (chops)
            {
                GameObject rawTemplate = (def.LooksLike == null ? null : t.Raw(def.LooksLike)) ?? t.AnyChoppable;
                if (rawTemplate == null)
                {
                    throw new InvalidOperationException("the kitchen has no choppable ingredient to build it from");
                }
                crate = Form(item, def, "raw", rawTemplate, forms["chopped"]);
            }
            else
            {
                crate = Form(item, def, "raw", plateTemplate, null);
            }
            ContentItemTag tag = crate.GetComponent<ContentItemTag>();
            ContentItemTag chopped = chops ? forms["chopped"].GetComponent<ContentItemTag>() : null;
            foreach (KeyValuePair<string, GameObject> f in forms)
            {
                if (f.Key != "chopped")
                {
                    ContentItemTag from = chopped ?? tag;
                    from.VariantPreps.Add(f.Key);
                    from.Variants.Add(f.Value);
                    if (burnt != null)
                    {
                        ContentItemTag done = f.Value.GetComponent<ContentItemTag>();
                        done.VariantPreps.Add(BurntPrep);
                        done.Variants.Add(burnt);
                    }
                }
            }
            if (chops)
            {
                Component work = crate.GetComponent(R.Need("WorkableItem"));
                ContentRuntime.Log.Info("content: " + item.Id + " chops in " + R.Get(work, "m_stages") + " stage(s)");
            }
            prefabs[item.Id + "|crate"] = crate;
        }

        private static GameObject Form(ContentItem item, IngredientDefinition def, string prep, GameObject template, GameObject next)
        {
            GameObject go = UnityEngine.Object.Instantiate(template, root.transform, false);
            go.name = "Swofty " + item.Id + (prep == "raw" ? string.Empty : " " + prep);
            bool burnt = prep == BurntPrep;
            string cooked = burnt ? def.PrepList.Find(p => p != "chopped") : null;
            ModelRef model = prep == "raw" ? def.Model : (burnt ? def.PreparedModel(cooked) : def.PreparedModel(prep)) ?? def.Model;
            if (model != null && model.Obj != null)
            {
                Texture2D tex = model.Png == null ? null : ContentAssets.Texture(ContentAssets.PathOf(item, model.Png));
                string tint = burnt ? BurntTint : prep == "raw" || def.PreparedModel(prep) != null ? def.Tint : Darker(def.Tint);
                Material mat = ContentAssets.Material(ContentAssets.FirstMaterial(go), tex, tint);
                ContentAssets.ReplaceModel(go, ContentAssets.Mesh(ContentAssets.PathOf(item, model.Obj), model.Scale), mat);
            }
            else
            {
                ContentAssets.Tint(go, burnt ? BurntTint : prep == "raw" ? def.Tint : Darker(def.Tint ?? "#ffffff"));
            }
            Component ipc = go.GetComponent(R.Need("IngredientPropertiesComponent"));
            Component work = go.GetComponent(R.Need("WorkableItem"));
            if (next != null)
            {
                if (ipc != null)
                {
                    UnityEngine.Object.DestroyImmediate(ipc);
                }
                R.Set(work, "m_nextPrefab", next);
                R.Set(work, "m_stages", ChopStages);
                ChopLook(go, next);
            }
            else
            {
                if (work != null)
                {
                    UnityEngine.Object.DestroyImmediate(work);
                }
                if (ipc == null)
                {
                    ipc = go.AddComponent(R.Need("IngredientPropertiesComponent"));
                }
                R.Call(ipc, "SetIngredientOrderNode", Node(item.Id, prep));
            }
            ContentItemTag tag = go.AddComponent<ContentItemTag>();
            tag.Id = item.Id;
            tag.Prep = prep;
            ContentItemTag.Remember(tag);
            prefabs[item.Id + "|" + prep] = go;
            return go;
        }

        private static void ChopLook(GameObject raw, GameObject cut)
        {
            Transform whole = raw.transform.Find("Swofty model");
            Transform pieces = cut.transform.Find("Swofty model");
            if (whole == null || pieces == null)
            {
                return;
            }
            GameObject copy = new GameObject("Swofty model cut");
            copy.layer = whole.gameObject.layer;
            copy.transform.SetParent(raw.transform, false);
            copy.transform.localPosition = whole.localPosition;
            copy.transform.localRotation = pieces.localRotation;
            Vector3 want = pieces.lossyScale;
            Vector3 have = raw.transform.lossyScale;
            copy.transform.localScale = new Vector3(want.x / have.x, want.y / have.y, want.z / have.z);
            copy.AddComponent<MeshFilter>().sharedMesh = pieces.GetComponent<MeshFilter>().sharedMesh;
            MeshRenderer r = copy.AddComponent<MeshRenderer>();
            r.sharedMaterial = pieces.GetComponent<MeshRenderer>().sharedMaterial;
            r.enabled = false;
            ContentChopLook look = raw.AddComponent<ContentChopLook>();
            look.Whole = whole.GetComponent<MeshRenderer>();
            look.Cut = r;
        }

        private static string Darker(string hex)
        {
            Color c = ContentAssets.Colour(hex, Color.white) * 0.72f;
            return "#" + ((int)(c.r * 255)).ToString("x2") + ((int)(c.g * 255)).ToString("x2") + ((int)(c.b * 255)).ToString("x2");
        }

        internal static string PrepName(string prep)
        {
            StationDefinition s = RecipeCheck.StationFor(prep);
            return s != null ? s.PrepName : prep;
        }

        private static string Title(string s)
        {
            return string.IsNullOrEmpty(s) ? s : char.ToUpperInvariant(s[0]) + s.Substring(1);
        }

        internal static ScriptableObject OrderFor(RecipeSpec spec, string key, int uid, IList<UnityEngine.Object> kitchen, List<string> problems)
        {
            ScriptableObject existing;
            if (orders.TryGetValue(key, out existing) && existing != null)
            {
                return existing;
            }
            Type nodeType = R.Need("OrderDefinitionNode");
            List<UnityEngine.Object> parts = new List<UnityEngine.Object>();
            List<Sprite> icons = new List<Sprite>();
            List<Sprite> mods = new List<Sprite>();
            foreach (RecipePart part in spec.Parts)
            {
                Sprite icon;
                Sprite mod;
                UnityEngine.Object node = PartNode(part, kitchen, out icon, out mod);
                if (node == null)
                {
                    problems.Add(spec.Id + ": the kitchen can't make " + part);
                    return null;
                }
                parts.Add(node);
                icons.Add(icon);
                mods.Add(mod);
            }
            object plating = Plating(spec.Container, kitchen);
            if (plating == null && !string.Equals(spec.Container, RecipeSpec.DefaultContainer, StringComparison.OrdinalIgnoreCase))
            {
                plating = Plating(RecipeSpec.DefaultContainer, kitchen);
                if (plating != null)
                {
                    log.Warn("content: " + spec.Id + " is served on a plate: this kitchen has no " + spec.Container + "s");
                }
            }
            if (plating == null)
            {
                problems.Add(spec.Id + ": the kitchen has no " + spec.Container);
                return null;
            }
            GameObject platingPrefab = PlatingPrefab(plating, kitchen);
            if (platingPrefab == null)
            {
                problems.Add(spec.Id + ": the kitchen has no dish on a " + spec.Container + " to show it with");
                return null;
            }
            ScriptableObject order = ScriptableObject.CreateInstance(R.Need("CompositeOrderNode"));
            order.name = spec.Name ?? spec.Id;
            order.hideFlags = HideFlags.DontUnloadUnusedAsset;
            Array composition = Array.CreateInstance(nodeType, parts.Count);
            for (int i = 0; i < parts.Count; i++)
            {
                composition.SetValue(parts[i], i);
            }
            R.Set(order, "m_composition", composition);
            R.Set(order, "m_optional", Array.CreateInstance(nodeType, 0));
            R.Set(order, "m_platingStep", plating);
            R.Set(order, "m_platingPrefab", platingPrefab);
            R.Set(order, "m_uID", uid);
            ContentItem recipeItem = Content.Content.Find(spec.Id);
            Sprite head = recipeItem != null ? IconFor(recipeItem) : null;
            if (head == null && icons.Count > 0)
            {
                head = icons[0];
            }
            R.Set(order, "m_orderGuiDescription", Tiles(head ?? R.Get(plating, "m_iconSprite") as Sprite, icons, mods));
            ScriptableObject twin = ScriptableObject.CreateInstance(R.Need("CompositeOrderNode"));
            twin.name = order.name + " (any part)";
            twin.hideFlags = HideFlags.DontUnloadUnusedAsset;
            R.Set(twin, "m_composition", Array.CreateInstance(nodeType, 0));
            R.Set(twin, "m_optional", composition);
            R.Set(twin, "m_platingStep", plating);
            R.Set(twin, "m_platingPrefab", platingPrefab);
            R.Set(twin, "m_uID", uid + 1);
            R.Set(twin, "m_orderGuiDescription", Array.CreateInstance(R.Need("RecipeWidgetUIController+RecipeTileData"), 0));
            orders[key] = order;
            orders[key + " (any part)"] = twin;
            for (int i = 0; parts.Count > 1 && i < parts.Count; i++)
            {
                ScriptableObject single = ScriptableObject.CreateInstance(R.Need("CompositeOrderNode"));
                single.name = order.name + " (" + parts[i].name + ")";
                single.hideFlags = HideFlags.DontUnloadUnusedAsset;
                Array one = Array.CreateInstance(nodeType, 1);
                one.SetValue(parts[i], 0);
                R.Set(single, "m_composition", one);
                R.Set(single, "m_optional", Array.CreateInstance(nodeType, 0));
                R.Set(single, "m_platingStep", plating);
                R.Set(single, "m_platingPrefab", platingPrefab);
                R.Set(single, "m_uID", PartBase + (uid - RecipeBase) * 8 + i);
                R.Set(single, "m_orderGuiDescription", Array.CreateInstance(R.Need("RecipeWidgetUIController+RecipeTileData"), 0));
                orders[key + " (part " + i + ")"] = single;
            }
            recipeByUid[uid] = key;
            recipeByUid[uid + 1] = key;
            timeByUid[uid] = spec.Time;
            timeByUid[uid + 1] = spec.Time;
            return order;
        }

        internal static int RecipeUid(ContentItem recipe)
        {
            return RecipeBase + recipe.Number * 2;
        }

        private static UnityEngine.Object PartNode(RecipePart part, IList<UnityEngine.Object> kitchen, out Sprite icon, out Sprite mod)
        {
            icon = null;
            mod = null;
            string prep = part.PrepOrRaw;
            if (part.Ingredient.IndexOf('/') >= 0)
            {
                ScriptableObject node = Node(part.Ingredient, prep);
                if (node != null)
                {
                    icon = R.Get(node, "m_iconSprite") as Sprite;
                    if (prep.IndexOf('/') >= 0)
                    {
                        ContentItem station = StationItem(prep);
                        mod = station == null ? null : IconFor(station);
                    }
                }
                return node;
            }
            UnityEngine.Object raw = BuiltInNode(part.Ingredient, kitchen);
            if (raw == null)
            {
                return null;
            }
            icon = R.Get(raw, "m_iconSprite") as Sprite;
            if (prep == "raw" || prep == "chopped")
            {
                return raw;
            }
            Type cooked = R.Need("CookedCompositeOrderNode");
            foreach (UnityEngine.Object o in kitchen)
            {
                if (o == null || !cooked.IsInstanceOfType(o))
                {
                    continue;
                }
                Array comp = R.Get(o, "m_composition") as Array;
                UnityEngine.Object step = R.Get(o, "m_cookingStep") as UnityEngine.Object;
                if (comp != null && comp.Length == 1 && (UnityEngine.Object)comp.GetValue(0) == raw && Cooks(step, o.name, prep))
                {
                    mod = StepIcon(step, kitchen);
                    if (mod == null)
                    {
                        log.Warn("content: no order tile in the game shows " + (step == null ? o.name : step.name) + ", so " + part + " has no step icon");
                    }
                    return o;
                }
            }
            return null;
        }

        private static readonly Dictionary<UnityEngine.Object, Sprite> stepIcons = new Dictionary<UnityEngine.Object, Sprite>();

        private static Sprite StepIcon(UnityEngine.Object step, IList<UnityEngine.Object> kitchen)
        {
            if (step == null)
            {
                return null;
            }
            Sprite s = R.Get(step, "m_iconSprite") as Sprite;
            if (s != null || stepIcons.TryGetValue(step, out s))
            {
                return s;
            }
            List<UnityEngine.Object> all = new List<UnityEngine.Object>(kitchen);
            all.AddRange(Resources.FindObjectsOfTypeAll(R.Need("OrderDefinitionNode")));
            foreach (UnityEngine.Object order in all)
            {
                s = order == null ? null : TileModifier(order, step);
                if (s != null)
                {
                    stepIcons[step] = s;
                    return s;
                }
            }
            return null;
        }

        private static Sprite TileModifier(UnityEngine.Object order, UnityEngine.Object step)
        {
            Array tiles = R.Get(order, "m_orderGuiDescription") as Array;
            if (tiles == null || tiles.Length == 0)
            {
                return null;
            }
            List<Sprite> raws = new List<Sprite>();
            CookedIcons(order, step, raws, 0);
            foreach (object tile in tiles)
            {
                object def = tile == null ? null : R.Get(tile, "m_tileDefinition");
                IList mains = def == null ? null : R.Get(def, "m_mainPictures") as IList;
                IList modifiers = def == null ? null : R.Get(def, "m_modifierPictures") as IList;
                if (mains == null || modifiers == null || modifiers.Count == 0 || modifiers[0] == null)
                {
                    continue;
                }
                foreach (object main in mains)
                {
                    Sprite m = main as Sprite;
                    if (m != null && raws.Exists(r => r == m || r.name == m.name))
                    {
                        return (Sprite)modifiers[0];
                    }
                }
            }
            return null;
        }

        private static void CookedIcons(UnityEngine.Object node, UnityEngine.Object step, List<Sprite> raws, int depth)
        {
            if (node == null || depth > 6)
            {
                return;
            }
            Type cooked = R.Need("CookedCompositeOrderNode");
            Type composite = R.Need("CompositeOrderNode");
            if (cooked.IsInstanceOfType(node) && ReferenceEquals(R.Get(node, "m_cookingStep"), step))
            {
                RawIcons(node, raws, 0);
            }
            if (!composite.IsInstanceOfType(node))
            {
                return;
            }
            foreach (string field in new[] { "m_composition", "m_optional" })
            {
                Array parts = R.Get(node, field) as Array;
                for (int i = 0; parts != null && i < parts.Length; i++)
                {
                    CookedIcons(parts.GetValue(i) as UnityEngine.Object, step, raws, depth + 1);
                }
            }
        }

        private static void RawIcons(UnityEngine.Object node, List<Sprite> raws, int depth)
        {
            if (node == null || depth > 6)
            {
                return;
            }
            Sprite icon = R.T("IngredientOrderNode").IsInstanceOfType(node) ? R.Get(node, "m_iconSprite") as Sprite : null;
            if (icon != null)
            {
                raws.Add(icon);
                return;
            }
            Array parts = R.T("CompositeOrderNode").IsInstanceOfType(node) ? R.Get(node, "m_composition") as Array : null;
            for (int i = 0; parts != null && i < parts.Length; i++)
            {
                RawIcons(parts.GetValue(i) as UnityEngine.Object, raws, depth + 1);
            }
        }

        private static ContentItem StationItem(string prep)
        {
            foreach (ContentItem i in Content.Content.All)
            {
                StationDefinition s = i.Definition as StationDefinition;
                if (s != null && s.Prep == prep)
                {
                    return i;
                }
            }
            return null;
        }

        private static readonly Dictionary<string, string[]> verbs = new Dictionary<string, string[]>
        {
            { "fried", new[] { "fr" } },
            { "boiled", new[] { "boil" } },
            { "steamed", new[] { "steam" } },
            { "baked", new[] { "bak", "oven" } },
            { "grilled", new[] { "grill", "roast" } },
            { "mixed", new[] { "mix" } },
            { "blended", new[] { "blend" } },
        };

        private static bool Cooks(UnityEngine.Object step, string nodeName, string prep)
        {
            string[] words;
            if (!verbs.TryGetValue(prep, out words))
            {
                return false;
            }
            string a = step == null ? string.Empty : step.name.ToLowerInvariant();
            string b = nodeName.ToLowerInvariant();
            foreach (string w in words)
            {
                if (a.Contains(w) || b.StartsWith(w, StringComparison.Ordinal) || b.StartsWith("pan" + w, StringComparison.Ordinal))
                {
                    return true;
                }
            }
            return false;
        }

        internal static UnityEngine.Object BuiltInNode(string name, IList<UnityEngine.Object> kitchen)
        {
            UnityEngine.Object fromCrate = Templates.NodeOfCrate(name);
            if (fromCrate != null)
            {
                return fromCrate;
            }
            Type ingredient = R.Need("IngredientOrderNode");
            foreach (UnityEngine.Object o in kitchen)
            {
                if (o != null && ingredient.IsInstanceOfType(o) && string.Equals(o.name, name, StringComparison.OrdinalIgnoreCase))
                {
                    return o;
                }
            }
            return null;
        }

        private static object Plating(string container, IList<UnityEngine.Object> kitchen)
        {
            Type node = R.Need("OrderDefinitionNode");
            object any = null;
            foreach (UnityEngine.Object o in kitchen)
            {
                if (o == null || !node.IsInstanceOfType(o))
                {
                    continue;
                }
                UnityEngine.Object step = R.Get(o, "m_platingStep") as UnityEngine.Object;
                if (step == null)
                {
                    continue;
                }
                if (string.Equals(step.name, container, StringComparison.OrdinalIgnoreCase))
                {
                    return step;
                }
                if (any == null && string.Equals(container, "plate", StringComparison.OrdinalIgnoreCase) && step.name.ToLowerInvariant().Contains("plate"))
                {
                    any = step;
                }
            }
            return any;
        }

        private static GameObject PlatingPrefab(object plating, IList<UnityEngine.Object> kitchen)
        {
            Type node = R.Need("OrderDefinitionNode");
            Type overlap = R.T("OverlapModelsMealDecisions");
            GameObject subclass = null;
            GameObject any = null;
            foreach (UnityEngine.Object o in kitchen)
            {
                if (o == null || !node.IsInstanceOfType(o) || !ReferenceEquals(R.Get(o, "m_platingStep"), plating))
                {
                    continue;
                }
                GameObject prefab = R.Get(o, "m_platingPrefab") as GameObject;
                if (prefab == null)
                {
                    continue;
                }
                Component meal = overlap == null ? null : prefab.GetComponentInChildren(overlap, true);
                if (meal != null && meal.GetType() == overlap)
                {
                    return prefab;
                }
                if (meal != null && subclass == null)
                {
                    subclass = prefab;
                }
                if (any == null)
                {
                    any = prefab;
                }
            }
            return subclass ?? any;
        }

        private static Array Tiles(Sprite head, List<Sprite> icons, List<Sprite> mods)
        {
            Type dataType = R.Need("RecipeWidgetUIController+RecipeTileData");
            Type defType = R.Need("RecipeWidgetTile+TileDefinition");
            Array tiles = Array.CreateInstance(dataType, icons.Count + 1);
            object top = Activator.CreateInstance(dataType);
            object topDef = Activator.CreateInstance(defType);
            ((IList)R.Get(topDef, "m_mainPictures")).Add(head);
            R.Set(top, "m_tileDefinition", topDef);
            List<int> children = (List<int>)R.Get(top, "m_children");
            tiles.SetValue(top, 0);
            for (int i = 0; i < icons.Count; i++)
            {
                object tile = Activator.CreateInstance(dataType);
                object def = Activator.CreateInstance(defType);
                if (icons[i] != null)
                {
                    ((IList)R.Get(def, "m_mainPictures")).Add(icons[i]);
                }
                if (mods[i] != null)
                {
                    ((IList)R.Get(def, "m_modifierPictures")).Add(mods[i]);
                }
                R.Set(tile, "m_tileDefinition", def);
                tiles.SetValue(tile, i + 1);
                children.Add(i + 1);
            }
            return tiles;
        }

        internal static void ResetLevelOrders()
        {
            List<string> drop = new List<string>();
            foreach (string k in orders.Keys)
            {
                if (k.StartsWith("level:", StringComparison.Ordinal))
                {
                    drop.Add(k);
                }
            }
            foreach (string k in drop)
            {
                orders.Remove(k);
            }
        }
    }

    internal sealed class Templates
    {
        private static readonly Dictionary<string, GameObject> crates = new Dictionary<string, GameObject>(StringComparer.OrdinalIgnoreCase);

        public GameObject AnyPlateable;
        public GameObject AnyChoppable;
        public GameObject Counter;
        public GameObject Board;
        public GameObject Crate;
        public float Cell = 1.2f;

        internal static Templates From(KitchenScan scan)
        {
            Templates t = new Templates();
            crates.Clear();
            Type spawner = R.Need("PickupItemSpawner");
            foreach (UnityEngine.Object o in UnityEngine.Object.FindObjectsOfType(spawner))
            {
                GameObject item = R.Get(o, "m_itemPrefab") as GameObject;
                if (item != null && !crates.ContainsKey(item.name))
                {
                    crates[item.name] = item;
                }
                if (t.Crate == null)
                {
                    t.Crate = ((Component)o).gameObject;
                }
            }
            foreach (GameObject item in crates.Values)
            {
                if (item.GetComponent(R.Need("IngredientPropertiesComponent")) != null)
                {
                    t.AnyPlateable = t.AnyPlateable ?? item;
                }
                Component work = item.GetComponent(R.Need("WorkableItem"));
                GameObject next = work == null ? null : R.Get(work, "m_nextPrefab") as GameObject;
                if (next != null && next.GetComponent(R.Need("IngredientPropertiesComponent")) != null)
                {
                    t.AnyChoppable = t.AnyChoppable ?? item;
                    t.AnyPlateable = t.AnyPlateable ?? next;
                }
            }
            if (scan != null)
            {
                t.Counter = Go(scan, "counter");
                t.Board = Go(scan, "chopping_board");
                t.Crate = Go(scan, "crate") ?? t.Crate;
                t.Cell = Math.Max(0.5f, scan.CellSize.x);
            }
            return t;
        }

        private static GameObject Go(KitchenScan scan, string kind)
        {
            KitchenObject o;
            return scan.Templates.TryGetValue(kind, out o) ? o.Go : null;
        }

        internal GameObject Plateable(string name)
        {
            GameObject raw;
            if (!crates.TryGetValue(name, out raw))
            {
                return null;
            }
            if (raw.GetComponent(R.Need("IngredientPropertiesComponent")) != null)
            {
                return raw;
            }
            Component work = raw.GetComponent(R.Need("WorkableItem"));
            return work == null ? null : R.Get(work, "m_nextPrefab") as GameObject;
        }

        internal GameObject Raw(string name)
        {
            GameObject raw;
            return crates.TryGetValue(name, out raw) && raw.GetComponent(R.Need("WorkableItem")) != null ? raw : null;
        }

        internal static UnityEngine.Object NodeOfCrate(string name)
        {
            GameObject raw;
            if (name == null || !crates.TryGetValue(name, out raw))
            {
                return null;
            }
            Component ipc = raw.GetComponent(R.Need("IngredientPropertiesComponent"));
            if (ipc == null)
            {
                Component work = raw.GetComponent(R.Need("WorkableItem"));
                GameObject next = work == null ? null : R.Get(work, "m_nextPrefab") as GameObject;
                ipc = next == null ? null : next.GetComponent(R.Need("IngredientPropertiesComponent"));
            }
            return ipc == null ? null : R.Get(ipc, "m_ingredientOrderNode") as UnityEngine.Object;
        }

        internal static ICollection<string> CrateNames
        {
            get { return crates.Keys; }
        }
    }
}

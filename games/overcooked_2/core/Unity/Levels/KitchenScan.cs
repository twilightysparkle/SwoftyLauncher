using System;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.SceneManagement;

namespace Swofty.Overcooked2.Core
{
    internal sealed class KitchenObject
    {
        internal GameObject Go;
        internal LevelKind Kind;
        internal int X;
        internal int Z;
        internal string Item;
        internal int Order;
        internal float Lift;
    }

    internal sealed class KitchenScan
    {
        private static readonly string[] stationTypes =
        {
            "PlateStation", "PlateReturnStation", "WashingStation", "RubbishBin", "PickupItemSpawner", "Workstation",
            "CookingStation", "MixingStation", "AttachStation",
        };

        internal Component Grid;
        internal readonly List<KitchenObject> Objects = new List<KitchenObject>();
        internal readonly Dictionary<string, KitchenObject> Templates = new Dictionary<string, KitchenObject>();
        internal readonly SortedDictionary<string, GameObject> Ingredients = new SortedDictionary<string, GameObject>(StringComparer.Ordinal);
        internal readonly Dictionary<string, KitchenObject> Crates = new Dictionary<string, KitchenObject>();
        internal readonly HashSet<string> Elsewhere = new HashSet<string>();
        internal readonly List<GameObject> Chefs = new List<GameObject>();
        internal float FloorY;

        internal static KitchenScan Run()
        {
            KitchenScan scan = new KitchenScan();
            scan.Grid = FindGrid();
            if (scan.Grid == null)
            {
                throw new InvalidOperationException("the kitchen has no grid");
            }
            HashSet<GameObject> claimed = new HashSet<GameObject>();
            HashSet<GameObject> sinkRacks = new HashSet<GameObject>();
            Type washing = R.T("WashingStation");
            int order = 0;
            List<Transform> all = new List<Transform>();
            foreach (GameObject root in SceneManager.GetActiveScene().GetRootGameObjects())
            {
                all.AddRange(root.GetComponentsInChildren<Transform>(true));
            }
            if (washing != null)
            {
                foreach (Transform t in all)
                {
                    Component w = t.GetComponent(washing);
                    if (w != null)
                    {
                        Component rack = R.Get(w, "m_dryingStation") as Component;
                        if (rack != null)
                        {
                            sinkRacks.Add(rack.gameObject);
                        }
                    }
                }
            }
            foreach (Transform t in all)
            {
                GameObject go = t.gameObject;
                if (!go.activeInHierarchy || claimed.Contains(go) || sinkRacks.Contains(go))
                {
                    continue;
                }
                LevelKind kind = Classify(go);
                if (kind == null)
                {
                    continue;
                }
                if (GridOf(go.transform) != scan.Grid)
                {
                    scan.Elsewhere.Add(kind.Name);
                    continue;
                }
                Claim(go.transform, claimed);
                KitchenObject o = new KitchenObject();
                o.Go = go;
                o.Kind = kind;
                o.Order = order++;
                LevelCell cell = scan.CellOf(go.transform.position);
                o.X = cell.X;
                o.Z = cell.Z;
                if (kind.Name == "crate")
                {
                    GameObject prefab = R.Get(go.GetComponent(R.T("PickupItemSpawner")), "m_itemPrefab") as GameObject;
                    if (prefab == null)
                    {
                        continue;
                    }
                    o.Item = prefab.name;
                    if (!scan.Ingredients.ContainsKey(prefab.name))
                    {
                        scan.Ingredients.Add(prefab.name, prefab);
                        scan.Crates.Add(prefab.name, o);
                    }
                }
                scan.Objects.Add(o);
                if (!scan.Templates.ContainsKey(kind.Name))
                {
                    scan.Templates.Add(kind.Name, o);
                }
            }
            foreach (KitchenObject o in scan.Objects)
            {
                if (o.Kind.Layer != KindLayer.Item)
                {
                    continue;
                }
                foreach (KitchenObject s in scan.At(o.X, o.Z))
                {
                    if (s.Kind.Layer == KindLayer.Station)
                    {
                        o.Lift = o.Go.transform.position.y - LayoutApplier.AttachPoint(s.Go).y;
                        break;
                    }
                }
            }
            float floor = float.MaxValue;
            foreach (KitchenObject o in scan.Objects)
            {
                if (o.Kind.Layer == KindLayer.Station)
                {
                    floor = Math.Min(floor, o.Go.transform.position.y);
                }
            }
            scan.FloorY = floor == float.MaxValue ? scan.Grid.transform.position.y : floor;
            Type ids = R.T("PlayerIDProvider");
            if (ids != null)
            {
                List<KeyValuePair<int, GameObject>> chefs = new List<KeyValuePair<int, GameObject>>();
                foreach (Transform t in all)
                {
                    Component p = t.GetComponent(ids);
                    if (p != null)
                    {
                        chefs.Add(new KeyValuePair<int, GameObject>(Convert.ToInt32(R.Call(p, "GetID")), t.gameObject));
                    }
                }
                chefs.Sort((a, b) => a.Key.CompareTo(b.Key));
                foreach (KeyValuePair<int, GameObject> c in chefs)
                {
                    scan.Chefs.Add(c.Value);
                }
            }
            List<GameObject> roots = new List<GameObject>();
            KitchenObject counter;
            if (scan.Templates.TryGetValue("counter", out counter))
            {
                roots.Add(counter.Go);
            }
            foreach (KitchenObject o in scan.Objects)
            {
                if (o.Kind.Layer == KindLayer.Station)
                {
                    roots.Add(o.Go);
                }
            }
            Unbatched.Prime(roots);
            return scan;
        }

        private static void Claim(Transform t, HashSet<GameObject> claimed)
        {
            claimed.Add(t.gameObject);
            foreach (Transform child in t)
            {
                if (!Nested(child))
                {
                    Claim(child, claimed);
                }
            }
        }

        internal static bool Nested(Transform t)
        {
            LevelKind k = Classify(t.gameObject);
            return k != null && k.Layer == KindLayer.Item;
        }

        internal static void StripNested(GameObject clone)
        {
            List<GameObject> nested = new List<GameObject>();
            Collect(clone.transform, nested);
            foreach (GameObject n in nested)
            {
                UnityEngine.Object.DestroyImmediate(n);
            }
        }

        private static void Collect(Transform t, List<GameObject> into)
        {
            foreach (Transform child in t)
            {
                if (Nested(child))
                {
                    into.Add(child.gameObject);
                }
                else
                {
                    Collect(child, into);
                }
            }
        }

        internal static Component FindGrid()
        {
            Type gm = R.T("GridManager");
            if (gm == null)
            {
                return null;
            }
            foreach (GameObject root in SceneManager.GetActiveScene().GetRootGameObjects())
            {
                Component c = root.GetComponentInChildren(gm, true);
                if (c != null)
                {
                    return c;
                }
            }
            return null;
        }

        internal static Component GridOf(Transform t)
        {
            Type gm = R.T("GridManager");
            for (Transform p = t; p != null; p = p.parent)
            {
                Component c = p.GetComponent(gm);
                if (c != null)
                {
                    return c;
                }
            }
            return FindGrid();
        }

        internal static LevelKind Classify(GameObject go)
        {
            if (Has(go, "PlateStation"))
            {
                return LevelKinds.Find("serving");
            }
            if (Has(go, "WashingStation"))
            {
                return LevelKinds.Find("sink");
            }
            if (Has(go, "PlateReturnStation"))
            {
                return LevelKinds.Find("plate_return");
            }
            if (Has(go, "RubbishBin"))
            {
                return LevelKinds.Find("bin");
            }
            if (Has(go, "PickupItemSpawner"))
            {
                return LevelKinds.Find("crate");
            }
            if (Has(go, "Workstation"))
            {
                return LevelKinds.Find("chopping_board");
            }
            Component cooker = go.GetComponent(R.T("CookingStation") ?? typeof(Transform));
            if (cooker != null && !(cooker is Transform))
            {
                switch (R.Get(cooker, "m_stationType").ToString())
                {
                    case "Hob":
                        return LevelKinds.Find("hob");
                    case "Oven":
                        return LevelKinds.Find("oven");
                    case "DeepFatFryer":
                        return LevelKinds.Find("fryer");
                    case "Barbeque":
                        return LevelKinds.Find("grill");
                    default:
                        return null;
                }
            }
            if (Has(go, "MixingStation"))
            {
                return LevelKinds.Find("mixer");
            }
            if (Has(go, "AttachStation"))
            {
                return Has(go, "Plate") || Has(go, "CookingHandler") ? null : LevelKinds.Find("counter");
            }
            if (Has(go, "Plate"))
            {
                return LevelKinds.Find("plate");
            }
            if (Has(go, "FireExtinguishSpray"))
            {
                return LevelKinds.Find("extinguisher");
            }
            if (Has(go, "CookingHandler") || Has(go, "CookableContainer"))
            {
                string n = go.name.ToLowerInvariant();
                if (n.Contains("basket") || n.Contains("fryer"))
                {
                    return LevelKinds.Find("basket");
                }
                if (n.Contains("pan"))
                {
                    return LevelKinds.Find("pan");
                }
                if (n.Contains("pot"))
                {
                    return LevelKinds.Find("pot");
                }
                return null;
            }
            if (Has(go, "MixingHandler"))
            {
                return LevelKinds.Find("bowl");
            }
            return null;
        }

        private static bool Has(GameObject go, string type)
        {
            Type t = R.T(type);
            return t != null && go.GetComponent(t) != null;
        }

        internal KitchenObject TemplateFor(LevelPlacement p)
        {
            KitchenObject t;
            if (p.Kind == "crate" && p.Item != null && Crates.TryGetValue(p.Item, out t))
            {
                return t;
            }
            return Templates.TryGetValue(p.Kind, out t) ? t : null;
        }

        internal LevelCell CellOf(Vector3 pos)
        {
            object index = R.Call(Grid, "GetUnclampedGridLocationFromPos", pos);
            return new LevelCell((int)R.Get(index, "X"), (int)R.Get(index, "Z"));
        }

        internal Vector3 PosOf(int x, int z, float y)
        {
            Type gi = R.Need("GridIndex");
            object index = Activator.CreateInstance(gi, new object[] { x, 0, z });
            Vector3 p = (Vector3)R.Call(Grid, "GetPosFromGridLocation", index);
            return new Vector3(p.x, y, p.z);
        }

        internal Vector3 CellSize
        {
            get
            {
                Vector3 a = PosOf(0, 0, 0f);
                Vector3 b = PosOf(1, 1, 0f);
                return new Vector3(Math.Abs(b.x - a.x), 0f, Math.Abs(b.z - a.z));
            }
        }

        internal List<KitchenObject> At(int x, int z)
        {
            List<KitchenObject> found = new List<KitchenObject>();
            foreach (KitchenObject o in Objects)
            {
                if (o.X == x && o.Z == z)
                {
                    found.Add(o);
                }
            }
            return found;
        }

        internal List<string> Kinds()
        {
            List<string> kinds = new List<string>();
            foreach (LevelKind k in LevelKinds.All)
            {
                if (Templates.ContainsKey(k.Name))
                {
                    kinds.Add(k.Name);
                }
            }
            return kinds;
        }
    }
}

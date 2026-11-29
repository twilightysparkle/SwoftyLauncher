using System;
using System.Collections.Generic;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class LayoutApplier
    {
        internal static List<string> Apply(LevelFile level, KitchenScan scan)
        {
            List<string> problems = new List<string>();
            LevelPlanResult plan = LevelPlan.Build(level);
            GameObject holder = new GameObject("SwoftyLayoutHolder");
            holder.SetActive(false);
            try
            {
                List<GameObject> doomed = new List<GameObject>();
                foreach (LevelRemoval r in plan.Removals)
                {
                    foreach (KitchenObject o in scan.At(r.X, r.Z))
                    {
                        if (r.Layer == LevelRemoval.All || o.Kind.Layer == KindLayer.Item)
                        {
                            doomed.Add(o.Go);
                        }
                    }
                }
                HashSet<string> taken = new HashSet<string>();
                foreach (KitchenObject o in scan.Objects)
                {
                    if (o.Kind.Layer == KindLayer.Station && !doomed.Contains(o.Go))
                    {
                        taken.Add(o.X + "," + o.Z);
                    }
                }
                Dictionary<string, GameObject> stations = new Dictionary<string, GameObject>();
                foreach (KitchenObject o in scan.Objects)
                {
                    if (o.Kind.Layer == KindLayer.Station && !doomed.Contains(o.Go))
                    {
                        stations[o.X + "," + o.Z] = o.Go;
                    }
                }
                int n = 0;
                List<GameObject> placed = new List<GameObject>();
                foreach (LevelPlacement p in plan.Stations)
                {
                    string cell = p.X + "," + p.Z;
                    if (taken.Contains(cell))
                    {
                        problems.Add(p.Kind + " at " + cell + ": the cell has a station already");
                        continue;
                    }
                    GameObject made = Place(p, scan, holder, null, problems, n++);
                    if (made != null)
                    {
                        taken.Add(cell);
                        stations[cell] = made;
                        placed.Add(made);
                    }
                }
                foreach (LevelPlacement p in plan.Items)
                {
                    GameObject station;
                    stations.TryGetValue(p.X + "," + p.Z, out station);
                    Place(p, scan, holder, station, problems, n++);
                }
                foreach (GameObject go in doomed)
                {
                    if (go != null)
                    {
                        UnityEngine.Object.DestroyImmediate(go);
                    }
                }
                Regrid(placed);
                for (int i = 0; i < plan.Chefs.Count && i < scan.Chefs.Count; i++)
                {
                    Transform chef = scan.Chefs[i].transform;
                    chef.position = scan.PosOf(plan.Chefs[i].X, plan.Chefs[i].Z, chef.position.y);
                }
            }
            finally
            {
                UnityEngine.Object.DestroyImmediate(holder);
            }
            return problems;
        }

        private static void Regrid(List<GameObject> placed)
        {
            Type location = R.T("StaticGridLocation");
            if (location == null)
            {
                return;
            }
            foreach (GameObject go in placed)
            {
                Component c = go == null ? null : go.GetComponent(location);
                if (c != null && !(bool)R.Call(c, "IsGridOccupant"))
                {
                    R.Call(c, "Initialise");
                }
            }
        }

        private static GameObject Place(LevelPlacement p, KitchenScan scan, GameObject holder, GameObject station, List<string> problems, int n)
        {
            if (LevelKinds.IsContent(p.Kind))
            {
                return ContentPlacer.Place(p, scan, holder, station, problems, n);
            }
            KitchenObject template = scan.TemplateFor(p);
            if (template == null)
            {
                problems.Add(p.Kind + " at " + p.X + "," + p.Z + ": the base kitchen has no " + p.Kind);
                return null;
            }
            GameObject ingredient = p.Kind == "crate" ? CrateItem(scan, p.Item) : null;
            if (p.Kind == "crate" && ingredient == null)
            {
                problems.Add("crate at " + p.X + "," + p.Z + ": the base kitchen has no " + p.Item);
                return null;
            }
            Transform source = template.Go.transform;
            GameObject clone = UnityEngine.Object.Instantiate(template.Go, holder.transform, false);
            clone.name = template.Go.name + " (Swofty " + n + ")";
            Unbatch(template.Go, clone);
            KitchenScan.StripNested(clone);
            if (ingredient != null)
            {
                R.Set(clone.GetComponent(R.T("PickupItemSpawner")), "m_itemPrefab", ingredient);
            }
            Vector3 pos;
            if (template.Kind.Layer == KindLayer.Item && station != null)
            {
                pos = AttachPoint(station) + Vector3.up * template.Lift;
            }
            else
            {
                pos = scan.PosOf(p.X, p.Z, source.position.y);
            }
            Quaternion rot = Quaternion.Euler(0f, p.Rot, 0f) * Quaternion.Inverse(Quaternion.Euler(0f, source.eulerAngles.y, 0f)) * source.rotation;
            Transform parent = StillParent(source.parent);
            clone.transform.localPosition = parent == null ? pos : parent.InverseTransformPoint(pos);
            clone.transform.localRotation = parent == null ? rot : Quaternion.Inverse(parent.rotation) * rot;
            clone.transform.localScale = source.localScale;
            clone.transform.SetParent(parent, false);
            clone.transform.SetAsLastSibling();
            return clone;
        }

        internal static Transform StillParent(Transform parent)
        {
            Transform still = parent;
            for (Transform t = parent; t != null; t = t.parent)
            {
                if (t.GetComponent<Animator>() != null || t.GetComponent<Animation>() != null)
                {
                    still = t.parent;
                }
            }
            return still;
        }

        internal static GameObject CrateItem(KitchenScan scan, string item)
        {
            if (item == null)
            {
                return null;
            }
            if (item.IndexOf('/') >= 0)
            {
                return ContentKitchen.IngredientPrefab(item);
            }
            GameObject prefab;
            return scan.Ingredients.TryGetValue(item, out prefab) ? prefab : null;
        }

        private static void Unbatch(GameObject template, GameObject clone)
        {
            Renderer[] from = template.GetComponentsInChildren<Renderer>(true);
            Renderer[] to = clone.GetComponentsInChildren<Renderer>(true);
            for (int i = 0; i < from.Length && i < to.Length; i++)
            {
                if (from[i].name == to[i].name && Unbatched.Batched(from[i]))
                {
                    Unbatched.Replace(to[i], clone.transform, template.name);
                }
            }
        }

        internal static Vector3 AttachPoint(GameObject station)
        {
            Component attach = station.GetComponent(R.T("AttachStation"));
            Transform point = attach == null ? null : R.Get(attach, "m_attachPoint") as Transform;
            return point != null ? point.position : station.transform.position + Vector3.up;
        }
    }
}

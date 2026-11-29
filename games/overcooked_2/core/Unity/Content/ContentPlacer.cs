using System.Collections.Generic;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal sealed class ContentPrototype : MonoBehaviour
    {
        public bool HasTemplate;
        public float Y;
        public Transform Parent;
        public Quaternion Rotation = Quaternion.identity;
        public Vector3 Scale = Vector3.one;
        public bool Floor;

        internal static void Mark(GameObject go, GameObject template, bool floor)
        {
            ContentPrototype p = go.AddComponent<ContentPrototype>();
            p.Floor = floor && template == null;
            if (template != null)
            {
                p.HasTemplate = true;
                p.Y = template.transform.position.y;
                p.Parent = template.transform.parent;
                p.Rotation = template.transform.rotation;
                p.Scale = template.transform.localScale;
            }
        }
    }

    internal static class ContentPlacer
    {
        internal static GameObject Place(LevelPlacement p, KitchenScan scan, GameObject holder, GameObject station, List<string> problems, int n)
        {
            GameObject proto = ContentKitchen.Prototype(p.Kind);
            if (proto == null)
            {
                problems.Add(p.Kind + " at " + p.X + "," + p.Z + ": the content isn't loaded or couldn't be built");
                return null;
            }
            ContentPrototype info = proto.GetComponent<ContentPrototype>();
            GameObject clone = Object.Instantiate(proto, holder.transform, false);
            clone.name = proto.name + " (Swofty " + n + ")";
            Object.DestroyImmediate(clone.GetComponent<ContentPrototype>());
            KeepIds(proto, clone);
            Vector3 cell = scan.CellSize;
            Vector3 pos;
            Quaternion rot = Quaternion.Euler(0f, p.Rot, 0f);
            Transform parent = null;
            if (info.HasTemplate)
            {
                pos = scan.PosOf(p.X, p.Z, info.Y);
                rot = rot * Quaternion.Inverse(Quaternion.Euler(0f, info.Rotation.eulerAngles.y, 0f)) * info.Rotation;
                parent = LayoutApplier.StillParent(info.Parent);
            }
            else if (info.Floor)
            {
                pos = scan.PosOf(p.X, p.Z, scan.FloorY + 0.02f);
                clone.transform.localScale = new Vector3(Mathf.Max(0.5f, cell.x) * 0.98f, 0.04f, Mathf.Max(0.5f, cell.z) * 0.98f);
                RaycastHit hit;
                if (Physics.Raycast(pos + Vector3.up * 2f, Vector3.down, out hit, 4f))
                {
                    clone.layer = hit.collider.gameObject.layer;
                    pos.y = hit.point.y + 0.02f;
                }
            }
            else
            {
                pos = station != null ? LayoutApplier.AttachPoint(station) : scan.PosOf(p.X, p.Z, scan.FloorY);
            }
            clone.transform.localPosition = parent == null ? pos : parent.InverseTransformPoint(pos);
            clone.transform.localRotation = parent == null ? rot : Quaternion.Inverse(parent.rotation) * rot;
            if (info.HasTemplate)
            {
                clone.transform.localScale = info.Scale;
            }
            clone.transform.SetParent(parent, false);
            clone.transform.SetAsLastSibling();
            ContentProps.Placed(clone, p.X, p.Z);
            return clone;
        }

        private static void KeepIds(GameObject proto, GameObject clone)
        {
            Keep<ContentCooker>(proto, clone, c => c.Id, (c, id) => c.Id = id);
            Keep<ContentSurface>(proto, clone, c => c.Id, (c, id) => c.Id = id);
            Keep<ContentPickup>(proto, clone, c => c.Id, (c, id) => c.Id = id);
            Keep<ContentPropTag>(proto, clone, c => c.Id, (c, id) => c.Id = id);
        }

        private static void Keep<T>(GameObject proto, GameObject clone, System.Func<T, string> get, System.Action<T, string> set) where T : Component
        {
            T from = proto.GetComponent<T>();
            T to = clone.GetComponent<T>();
            if (from != null && to != null && string.IsNullOrEmpty(get(to)))
            {
                set(to, get(from));
            }
        }
    }
}

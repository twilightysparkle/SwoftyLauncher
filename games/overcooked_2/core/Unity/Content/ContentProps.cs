using System;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class ContentProps
    {
        internal static GameObject BuildPrototype(ContentItem item, Transform parent, GameObject counter)
        {
            PropDefinition def = (PropDefinition)item.Definition;
            GameObject go = new GameObject("Swofty " + item.Id);
            go.transform.SetParent(parent, false);
            if (def.Model != null && def.Model.Obj != null)
            {
                Texture2D tex = def.Model.Png == null ? null : ContentAssets.Texture(ContentAssets.PathOf(item, def.Model.Png));
                GameObject model = new GameObject("Swofty model");
                model.transform.SetParent(go.transform, false);
                model.AddComponent<MeshFilter>().sharedMesh = ContentAssets.Mesh(ContentAssets.PathOf(item, def.Model.Obj), def.Model.Scale);
                model.AddComponent<MeshRenderer>().sharedMaterial = ContentAssets.Material(null, tex, def.Tint);
            }
            if (def.Blocks)
            {
                BoxCollider box = go.AddComponent<BoxCollider>();
                box.size = new Vector3(1.1f, 1.2f, 1.1f);
                box.center = new Vector3(0f, 0.6f, 0f);
                if (counter != null)
                {
                    go.layer = counter.layer;
                }
            }
            go.AddComponent<ContentPropTag>().Id = item.Id;
            ContentPrototype.Mark(go, null, false);
            return go;
        }

        internal static void Placed(GameObject clone, int x, int z)
        {
            ContentPropTag tag = clone.GetComponent<ContentPropTag>();
            ContentItem item = tag == null ? null : Content.Content.Find(tag.Id);
            PropDefinition def = item == null ? null : item.Definition as PropDefinition;
            if (def == null)
            {
                return;
            }
            if (def.Blocks)
            {
                BoxCollider box = clone.GetComponent<BoxCollider>();
                Vector3 cell = Kitchen.Active ? Kitchen.CellSize : new Vector3(1.2f, 0f, 1.2f);
                box.size = new Vector3(Mathf.Max(0.5f, cell.x) * 0.95f, 1.2f, Mathf.Max(0.5f, cell.z) * 0.95f);
            }
            Cell at = Kitchen.Active ? Kitchen.CellOf(clone.transform.position) : new Cell(x, z);
            try
            {
                def.RaisePlaced(clone, at);
            }
            catch (Exception e)
            {
                ContentRuntime.Log.Error(item.Addon + ": " + item.Id + " OnPlaced at " + at + ": " + Events.Describe(e));
            }
        }
    }

    internal sealed class ContentPropTag : MonoBehaviour
    {
        public string Id;
    }
}

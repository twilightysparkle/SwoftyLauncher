using System;
using System.Collections.Generic;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class CrateLids
    {
        private static readonly Dictionary<string, Material> painted = new Dictionary<string, Material>();

        internal static void Paint(GameObject ghost, GameObject crate, GameObject item)
        {
            Type decisions = R.T("ItemCrateCosmeticDecisions");
            Component d = decisions == null || item == null ? null : crate.GetComponent(decisions);
            object sub = d == null ? null : SubTexture(item);
            Texture2D atlas = sub == null ? null : R.Get(sub, "m_atlasTexture") as Texture2D;
            if (atlas == null)
            {
                return;
            }
            string lid = (string)R.Get(d, "m_crateLidMeshName");
            int slot = (int)R.Get(d, "m_materialNumber");
            Vector2 uv = (Vector2)R.Get(d, "m_uvScale");
            Rect rect = (Rect)R.Get(sub, "m_subRect");
            foreach (Renderer r in ghost.GetComponentsInChildren<Renderer>(true))
            {
                Material[] mats = r.sharedMaterials;
                if (r.name != lid || slot >= mats.Length || mats[slot] == null)
                {
                    continue;
                }
                string key = mats[slot].GetInstanceID() + "|" + atlas.GetInstanceID() + "|" + rect;
                Material m;
                if (!painted.TryGetValue(key, out m) || m == null)
                {
                    m = new Material(mats[slot]);
                    m.hideFlags = HideFlags.DontSave;
                    float w = atlas.width;
                    float h = atlas.height;
                    m.mainTexture = atlas;
                    m.mainTextureOffset = new Vector2(rect.x / w, 1f / uv.y - rect.y / h);
                    m.mainTextureScale = new Vector2(uv.x * rect.width / w, -(uv.y * rect.height / h));
                    painted[key] = m;
                }
                mats[slot] = m;
                r.sharedMaterials = mats;
            }
        }

        private static object SubTexture(GameObject item)
        {
            Type workable = R.T("WorkableItem");
            Component w = workable == null ? null : item.GetComponent(workable);
            GameObject next = w == null ? null : R.Call(w, "GetNextPrefab") as GameObject;
            GameObject spawned = next ?? item;
            foreach (Component c in spawned.GetComponents<Component>())
            {
                if (c != null && c.GetType().GetInterface("ISpawnableItem") != null)
                {
                    return R.Call(c, "GetSubTexture");
                }
            }
            return null;
        }
    }
}

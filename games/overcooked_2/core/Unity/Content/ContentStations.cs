using System;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class ContentStations
    {
        internal static GameObject Build(ContentItem item, Templates t, Transform parent)
        {
            StationDefinition def = (StationDefinition)item.Definition;
            GameObject template = (def.Base == StationBase.Board ? t.Board : null) ?? t.Counter ?? t.Board;
            if (template == null)
            {
                throw new InvalidOperationException("the kitchen has no counter to build it on");
            }
            GameObject go = UnityEngine.Object.Instantiate(template, parent, false);
            go.name = "Swofty " + item.Id;
            Renderer[] from = template.GetComponentsInChildren<Renderer>(true);
            Renderer[] to = go.GetComponentsInChildren<Renderer>(true);
            for (int i = 0; i < from.Length && i < to.Length; i++)
            {
                if (from[i].name == to[i].name && Unbatched.Batched(from[i]))
                {
                    Unbatched.Replace(to[i], go.transform, template.name);
                }
            }
            ContentPrototype.Mark(go, template, true);
            Type cosmetic = R.T("ChoppingStationCosmeticDecisions");
            Type work = R.T("Workstation");
            if (cosmetic != null && go.GetComponent(cosmetic) != null)
            {
                UnityEngine.Object.DestroyImmediate(go.GetComponent(cosmetic));
            }
            if (work != null && go.GetComponent(work) != null)
            {
                UnityEngine.Object.DestroyImmediate(go.GetComponent(work));
            }
            ContentAssets.Tint(go, def.Tint);
            if (def.Model != null && def.Model.Obj != null)
            {
                Texture2D tex = def.Model.Png == null ? null : ContentAssets.Texture(ContentAssets.PathOf(item, def.Model.Png));
                Material mat = ContentAssets.Material(null, tex, null);
                Component station = go.GetComponent(R.T("AttachStation"));
                Transform point = station == null ? null : R.Get(station, "m_attachPoint") as Transform;
                GameObject model = new GameObject("Swofty model");
                model.layer = go.layer;
                model.transform.SetParent(go.transform, false);
                Mesh mesh = ContentAssets.Mesh(ContentAssets.PathOf(item, def.Model.Obj), def.Model.Scale);
                Vector3 at = point != null ? go.transform.InverseTransformPoint(point.position) : new Vector3(0f, 1f, 0f);
                model.transform.localPosition = at - new Vector3(0f, mesh.bounds.min.y + 0.02f, 0f);
                if (point != null)
                {
                    point.position += go.transform.TransformVector(new Vector3(0f, Mathf.Max(0f, mesh.bounds.size.y - 0.03f), 0f));
                }
                model.AddComponent<MeshFilter>().sharedMesh = mesh;
                model.AddComponent<MeshRenderer>().sharedMaterial = mat;
            }
            ContentCooker cooker = go.AddComponent<ContentCooker>();
            cooker.Id = item.Id;
            return go;
        }
    }

    internal sealed class ContentCooker : MonoBehaviour
    {
        public string Id;

        private StationDefinition def;
        private Transform attach;
        private Component server;
        private GameObject current;
        private float progress;
        private bool done;
        private Transform bar;
        private Transform fill;

        private void Start()
        {
            ContentItem item = Content.Content.Find(Id);
            def = item == null ? null : item.Definition as StationDefinition;
            Component station = GetComponent(R.T("AttachStation"));
            attach = station == null ? null : R.Get(station, "m_attachPoint") as Transform;
            server = GetComponent(R.T("ServerAttachStation"));
            BuildBar();
        }

        private void BuildBar()
        {
            GameObject back = GameObject.CreatePrimitive(PrimitiveType.Cube);
            UnityEngine.Object.Destroy(back.GetComponent<Collider>());
            back.name = "Swofty progress";
            back.transform.SetParent(transform, false);
            back.transform.localPosition = new Vector3(0f, 1.6f, 0f);
            back.transform.localScale = new Vector3(0.9f, 0.12f, 0.04f);
            back.GetComponent<Renderer>().sharedMaterial = ContentAssets.Material(null, null, "#1f1a1a");
            GameObject front = GameObject.CreatePrimitive(PrimitiveType.Cube);
            UnityEngine.Object.Destroy(front.GetComponent<Collider>());
            front.transform.SetParent(back.transform, false);
            front.transform.localPosition = new Vector3(-0.5f, 0f, -0.6f);
            front.transform.localScale = new Vector3(0f, 0.7f, 1f);
            front.GetComponent<Renderer>().sharedMaterial = ContentAssets.Material(null, null, "#5cd94d");
            bar = back.transform;
            fill = front.transform;
            bar.gameObject.SetActive(false);
        }

        private void Update()
        {
            if (def == null || attach == null)
            {
                return;
            }
            ContentItemTag item = null;
            for (int i = 0; i < attach.childCount; i++)
            {
                item = attach.GetChild(i).GetComponent<ContentItemTag>();
                if (item != null)
                {
                    break;
                }
            }
            GameObject go = item == null ? null : item.gameObject;
            if (go != current)
            {
                current = go;
                progress = 0f;
                done = false;
            }
            GameObject next = item == null ? null : item.VariantFor(def.Prep);
            bool takes = next != null && (def.AcceptList.Count == 0 || def.AcceptList.Contains(item.Id));
            if (!takes || done)
            {
                bar.gameObject.SetActive(false);
                return;
            }
            if (def.Base != StationBase.Board || ChefNear())
            {
                progress += Time.deltaTime;
            }
            float f = Mathf.Clamp01(progress / Mathf.Max(0.1f, def.Time));
            bar.gameObject.SetActive(true);
            Camera cam = Kitchen.Active ? Kitchen.Camera : Camera.main;
            if (cam != null)
            {
                bar.rotation = Quaternion.LookRotation(bar.position - cam.transform.position, Vector3.up);
            }
            fill.localScale = new Vector3(f, 0.7f, 1f);
            fill.localPosition = new Vector3(-0.5f + f * 0.5f, 0f, -0.6f);
            if (f >= 1f && IsServer())
            {
                done = true;
                Finish(go, next);
            }
        }

        private bool ChefNear()
        {
            Type controls = R.T("PlayerControls");
            if (controls == null)
            {
                return false;
            }
            foreach (UnityEngine.Object o in UnityEngine.Object.FindObjectsOfType(controls))
            {
                Vector3 d = ((Component)o).transform.position - transform.position;
                d.y = 0f;
                if (d.magnitude < 1.5f)
                {
                    return true;
                }
            }
            return false;
        }

        internal static bool IsServer()
        {
            Type status = R.T("ConnectionStatus");
            if (status == null)
            {
                return true;
            }
            return !(bool)R.SCall(status, "IsInSession") || (bool)R.SCall(status, "IsHost");
        }

        private void Finish(GameObject item, GameObject next)
        {
            try
            {
                if (server == null)
                {
                    server = GetComponent(R.Need("ServerAttachStation"));
                }
                Type net = R.Need("NetworkUtils");
                Vector3 pos = item.transform.localPosition;
                Quaternion rot = item.transform.localRotation;
                GameObject spawned = (GameObject)R.SCall(net, "ServerSpawnPrefab", item, next);
                R.Call(server, "TakeItem");
                object context = Activator.CreateInstance(R.Need("PlacementContext"), new object[] { Enum.ToObject(R.Need("PlacementContext+Source"), 1) });
                R.Call(server, "AddItem", spawned, Vector2.up, context);
                spawned.transform.localPosition = pos;
                spawned.transform.localRotation = rot;
                R.SCall(net, "DestroyObject", item);
                ContentRuntime.Log.Info("content: " + Id + " made " + next.name);
            }
            catch (Exception e)
            {
                ContentRuntime.Log.Error("content station " + Id + ": " + Events.Describe(e) + "\n" + e.StackTrace);
            }
        }
    }
}

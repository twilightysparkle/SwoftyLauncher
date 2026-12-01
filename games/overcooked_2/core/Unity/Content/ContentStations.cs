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
            float cookerLiquid = 0f;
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
                    float hold = def.Base == StationBase.Board ? mesh.bounds.size.y - 0.03f : mesh.bounds.size.y * 0.85f;
                    point.position += go.transform.TransformVector(new Vector3(0f, Mathf.Max(0f, hold), 0f));
                }
                cookerLiquid = def.Base == StationBase.Board ? 0f : Mathf.Min(mesh.bounds.extents.x, mesh.bounds.extents.z) * 0.8f;
                model.AddComponent<MeshFilter>().sharedMesh = mesh;
                model.AddComponent<MeshRenderer>().sharedMaterial = mat;
            }
            ContentCooker cooker = go.AddComponent<ContentCooker>();
            cooker.Id = item.Id;
            cooker.Liquid = cookerLiquid;
            return go;
        }
    }

    internal sealed class ContentCooker : MonoBehaviour
    {
        public string Id;
        public float Liquid;

        private StationDefinition def;
        private Renderer liquid;
        private string liquidTint;
        private readonly System.Collections.Generic.Dictionary<string, Material> liquids = new System.Collections.Generic.Dictionary<string, Material>();
        private Transform attach;
        private Component server;
        private GameObject current;
        private float progress;
        private bool done;
        private bool warned;
        private Transform bar;
        private Transform fill;
        private Renderer fillRenderer;
        private Material ready;
        private Material warning;
        private Transform sunk;
        private float sunkFloor;

        private void Start()
        {
            ContentItem item = Content.Content.Find(Id);
            def = item == null ? null : item.Definition as StationDefinition;
            Component station = GetComponent(R.T("AttachStation"));
            attach = station == null ? null : R.Get(station, "m_attachPoint") as Transform;
            server = GetComponent(R.T("ServerAttachStation"));
            BuildBar();
            BuildLiquid();
        }

        private void BuildLiquid()
        {
            if (Liquid <= 0f || attach == null)
            {
                return;
            }
            GameObject disc = GameObject.CreatePrimitive(PrimitiveType.Cylinder);
            UnityEngine.Object.Destroy(disc.GetComponent<Collider>());
            disc.name = "Swofty liquid";
            disc.layer = gameObject.layer;
            disc.transform.SetParent(transform, false);
            disc.transform.position = attach.position;
            disc.transform.localScale = new Vector3(Liquid * 2f, 0.002f, Liquid * 2f);
            liquid = disc.GetComponent<Renderer>();
            liquid.enabled = false;
        }

        private static readonly System.Collections.Generic.Dictionary<string, Color> iconColours = new System.Collections.Generic.Dictionary<string, Color>();

        private static Color IconColour(ContentItem item, IngredientDefinition food)
        {
            Color c;
            if (iconColours.TryGetValue(item.Id, out c))
            {
                return c;
            }
            c = new Color(0.45f, 0.4f, 0.35f);
            try
            {
                string path = ContentAssets.PathOf(item, food.CrateIcon ?? item.IconPath);
                Texture2D tex = path == null ? null : ContentAssets.Texture(path);
                if (tex != null)
                {
                    Color32[] px = tex.GetPixels32();
                    float r = 0f, g = 0f, b = 0f, w = 0f;
                    for (int i = 0; i < px.Length; i += 3)
                    {
                        float a = px[i].a / 255f;
                        float lum = (px[i].r + px[i].g + px[i].b) / 765f;
                        if (a < 0.5f || lum < 0.12f || lum > 0.92f)
                        {
                            continue;
                        }
                        r += px[i].r * a;
                        g += px[i].g * a;
                        b += px[i].b * a;
                        w += a;
                    }
                    if (w > 0f)
                    {
                        c = new Color(r / w / 255f, g / w / 255f, b / w / 255f);
                    }
                }
            }
            catch (Exception)
            {
            }
            iconColours[item.Id] = c;
            return c;
        }

        private void ShowLiquid(ContentItemTag item)
        {
            if (liquid == null)
            {
                return;
            }
            ContentItem ingredient = item == null ? null : Content.Content.Find(item.Id);
            IngredientDefinition food = ingredient == null ? null : ingredient.Definition as IngredientDefinition;
            if (food == null)
            {
                liquid.enabled = false;
                return;
            }
            Color c = food.Tint != null ? ContentAssets.Colour(food.Tint, Color.gray) : IconColour(ingredient, food);
            Color shown = item.Prep == ContentKitchen.BurntPrep ? new Color(0.12f, 0.1f, 0.09f) : item.Prep == def.Prep ? c * 0.8f : Color.Lerp(c, new Color(0.55f, 0.6f, 0.65f), 0.55f);
            string hex = "#" + ((int)(Mathf.Clamp01(shown.r) * 255)).ToString("x2") + ((int)(Mathf.Clamp01(shown.g) * 255)).ToString("x2") + ((int)(Mathf.Clamp01(shown.b) * 255)).ToString("x2");
            if (hex != liquidTint)
            {
                Material m;
                if (!liquids.TryGetValue(hex, out m))
                {
                    m = ContentAssets.Material(null, null, hex);
                    liquids[hex] = m;
                }
                liquid.sharedMaterial = m;
                liquidTint = hex;
            }
            liquid.enabled = true;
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
            ready = ContentAssets.Material(null, null, "#5cd94d");
            warning = ContentAssets.Material(null, null, "#e8402c");
            fillRenderer = front.GetComponent<Renderer>();
            fillRenderer.sharedMaterial = ready;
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
            ShowLiquid(item);
            GameObject go = item == null ? null : item.gameObject;
            if (go != current)
            {
                Sink(go);
                current = go;
                progress = 0f;
                done = false;
                warned = false;
            }
            if (item == null || done)
            {
                bar.gameObject.SetActive(false);
                return;
            }
            GameObject next = item.VariantFor(def.Prep);
            if (next != null && (def.AcceptList.Count == 0 || def.AcceptList.Contains(item.Id)))
            {
                Cook(go, next);
                return;
            }
            GameObject burnt = def.Base != StationBase.Board && item.Prep == def.Prep ? item.VariantFor(ContentKitchen.BurntPrep) : null;
            if (burnt != null)
            {
                Burn(go, burnt);
                return;
            }
            bar.gameObject.SetActive(false);
        }

        private void Sink(GameObject go)
        {
            if (sunk != null)
            {
                Vector3 back = sunk.localPosition;
                back.y = sunkFloor;
                sunk.localPosition = back;
            }
            sunk = null;
            Transform model = go == null || liquid == null ? null : go.transform.Find("Swofty model");
            if (model == null)
            {
                return;
            }
            sunk = model;
            sunkFloor = model.localPosition.y;
            Vector3 p = model.localPosition;
            p.y = 0f;
            model.localPosition = p;
        }

        private void Cook(GameObject go, GameObject next)
        {
            if (def.Base != StationBase.Board || ChefNear())
            {
                progress += Time.deltaTime;
            }
            float f = Mathf.Clamp01(progress / Mathf.Max(0.1f, def.Time));
            Show(f, ready);
            if (f >= 1f && IsServer())
            {
                done = true;
                Finish(go, next);
            }
        }

        private void Burn(GameObject go, GameObject burnt)
        {
            progress += Time.deltaTime;
            float burnAt = BurnTime(def.Time);
            float warnAt = burnAt * 0.5f;
            if (progress < warnAt)
            {
                bar.gameObject.SetActive(false);
                return;
            }
            if (!warned)
            {
                warned = true;
                Warn();
            }
            bool lit = Mathf.Repeat(Time.time * 4f, 1f) < 0.6f;
            Show(Mathf.Clamp01((progress - warnAt) / (burnAt - warnAt)), lit ? warning : ready);
            if (progress >= burnAt && IsServer())
            {
                done = true;
                Finish(go, burnt);
            }
        }

        internal static float BurnTime(float cookTime)
        {
            return Mathf.Max(8f, cookTime * 1.2f);
        }

        private static void Warn()
        {
            try
            {
                Kitchen.PlaySound("CookingWarning");
            }
            catch (Exception)
            {
            }
        }

        private void Show(float f, Material colour)
        {
            bar.gameObject.SetActive(true);
            Camera cam = Kitchen.Active ? Kitchen.Camera : Camera.main;
            if (cam != null)
            {
                bar.rotation = cam.transform.rotation;
            }
            fillRenderer.sharedMaterial = colour;
            fill.localScale = new Vector3(f, 0.7f, 1f);
            fill.localPosition = new Vector3(-0.5f + f * 0.5f, 0f, -0.6f);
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

using System;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class ContentMovement
    {
        private static readonly Dictionary<float, ScriptableObject> slippy = new Dictionary<float, ScriptableObject>();
        private static FieldInfo movementField;
        private static FieldInfo controlsField;

        internal static string LevelWide;

        internal static void Install(Harmony harmony)
        {
            Type impl = R.T("ClientPlayerControlsImpl_Default");
            MethodInfo surface = impl == null ? null : AccessTools.Method(impl, "GetSurfaceData");
            if (surface != null)
            {
                harmony.Patch(surface, postfix: new HarmonyMethod(typeof(ContentMovement), nameof(SurfacePostfix)));
            }
            else
            {
                ContentRuntime.Log.Warn("content: no GetSurfaceData; grip from pickups and level movement is off");
            }
            controlsField = impl == null ? null : AccessTools.Field(impl, "m_controls");
            Type controls = R.T("PlayerControls");
            movementField = controls == null ? null : AccessTools.Field(controls, "m_movement");
        }

        private static void SurfacePostfix(object __instance, ref object __result)
        {
            try
            {
                if (__result != null || controlsField == null)
                {
                    return;
                }
                Component controls = controlsField.GetValue(__instance) as Component;
                ChefFx fx = controls == null ? null : controls.GetComponent<ChefFx>();
                if (fx == null || fx.Grip >= 0.999f)
                {
                    return;
                }
                __result = Slippy(fx.Grip);
            }
            catch (Exception)
            {
            }
        }

        private static ScriptableObject Slippy(float grip)
        {
            float key = Mathf.Round(grip * 100f) / 100f;
            ScriptableObject s;
            if (!slippy.TryGetValue(key, out s) || s == null)
            {
                s = ScriptableObject.CreateInstance(R.Need("PlayerPhysicsSurfaceProperties"));
                s.hideFlags = HideFlags.DontUnloadUnusedAsset;
                R.Set(s, "SpeedMultiplier", 1f);
                R.Set(s, "Slippiness", Mathf.Clamp01(1f - key));
                slippy[key] = s;
            }
            return s;
        }

        internal static GameObject BuildPrototype(ContentItem item, Transform parent)
        {
            MovementDefinition def = (MovementDefinition)item.Definition;
            GameObject go;
            if (def.Use == MovementUse.Surface)
            {
                go = GameObject.CreatePrimitive(PrimitiveType.Cube);
                go.name = "Swofty " + item.Id;
                go.transform.SetParent(parent, false);
                go.transform.localScale = new Vector3(1.2f, 0.04f, 1.2f);
                BoxCollider box = go.GetComponent<BoxCollider>();
                box.size = new Vector3(1f, 3f, 1f);
                box.center = new Vector3(0f, -1.75f, 0f);
                Texture2D tex = def.Model == null || def.Model.Png == null ? null : ContentAssets.Texture(ContentAssets.PathOf(item, def.Model.Png));
                go.GetComponent<Renderer>().sharedMaterial = ContentAssets.Material(null, tex, def.Tint ?? "#a8d8ff");
                Component surface = go.AddComponent(R.Need("PlayerPhysicsSurface"));
                ScriptableObject props = ScriptableObject.CreateInstance(R.Need("PlayerPhysicsSurfaceProperties"));
                props.hideFlags = HideFlags.DontUnloadUnusedAsset;
                R.Set(props, "SpeedMultiplier", def.Speed);
                R.Set(props, "Slippiness", Mathf.Clamp01(1f - def.Grip));
                R.Set(surface, "Properties", props);
                go.AddComponent<ContentSurface>().Id = item.Id;
                ContentPrototype.Mark(go, null, true);
            }
            else
            {
                go = new GameObject("Swofty " + item.Id);
                go.transform.SetParent(parent, false);
                GameObject model;
                if (def.Model != null && def.Model.Obj != null)
                {
                    model = new GameObject("model");
                    model.AddComponent<MeshFilter>().sharedMesh = ContentAssets.Mesh(ContentAssets.PathOf(item, def.Model.Obj), def.Model.Scale);
                    Texture2D tex = def.Model.Png == null ? null : ContentAssets.Texture(ContentAssets.PathOf(item, def.Model.Png));
                    model.AddComponent<MeshRenderer>().sharedMaterial = ContentAssets.Material(null, tex, def.Tint);
                }
                else
                {
                    model = GameObject.CreatePrimitive(PrimitiveType.Capsule);
                    model.name = "model";
                    UnityEngine.Object.DestroyImmediate(model.GetComponent<Collider>());
                    model.transform.localScale = new Vector3(0.3f, 0.3f, 0.3f);
                    model.GetComponent<Renderer>().sharedMaterial = ContentAssets.Material(null, null, def.Tint ?? def.Glow ?? "#ff4020");
                }
                model.transform.SetParent(go.transform, false);
                model.transform.localPosition = new Vector3(0f, ContentPickup.Hover, 0f);
                GameObject ring = GameObject.CreatePrimitive(PrimitiveType.Cylinder);
                UnityEngine.Object.DestroyImmediate(ring.GetComponent<Collider>());
                ring.name = "ring";
                ring.transform.SetParent(go.transform, false);
                ring.transform.localPosition = new Vector3(0f, 0.03f, 0f);
                ring.transform.localScale = new Vector3(ContentPickup.RingSize, 0.015f, ContentPickup.RingSize);
                ring.GetComponent<Renderer>().sharedMaterial = ContentAssets.Material(null, null, def.Glow ?? def.Tint ?? "#ffd23f");
                go.AddComponent<ContentPickup>().Id = item.Id;
                ContentPrototype.Mark(go, null, false);
            }
            return go;
        }

        internal static ChefFx Fx(Component chef)
        {
            ChefFx fx = chef.GetComponent<ChefFx>();
            return fx != null ? fx : chef.gameObject.AddComponent<ChefFx>();
        }

        internal static void Apply(Component chef, MovementDefinition def, float seconds, string source)
        {
            ChefFx fx = Fx(chef);
            fx.Add(def, seconds, source);
        }

        internal static void Write(Component chef, float speed, float turn, float dash, float cooldown)
        {
            if (movementField == null)
            {
                return;
            }
            ChefFx fx = chef.GetComponent<ChefFx>();
            if (fx == null)
            {
                return;
            }
            object current = movementField.GetValue(chef);
            if (current == null)
            {
                return;
            }
            if (fx.BaseMovement == null)
            {
                fx.BaseMovement = current;
                fx.Mine = R.Clone(current);
                movementField.SetValue(chef, fx.Mine);
            }
            else if (!ReferenceEquals(current, fx.Mine))
            {
                fx.BaseMovement = current;
                fx.Mine = R.Clone(current);
                movementField.SetValue(chef, fx.Mine);
            }
            object b = fx.BaseMovement;
            object m = fx.Mine;
            R.Set(m, "RunSpeed", (float)R.Get(b, "RunSpeed") * speed);
            R.Set(m, "TurnSpeed", (float)R.Get(b, "TurnSpeed") * turn);
            R.Set(m, "DashSpeed", (float)R.Get(b, "DashSpeed") * dash);
            R.Set(m, "DashCooldown", (float)R.Get(b, "DashCooldown") * cooldown);
            R.Set(m, "MaxSpeed", Math.Max((float)R.Get(b, "MaxSpeed"), (float)R.Get(b, "DashSpeed") * dash + 1f));
        }

        private const float ChefRescan = 0.25f;
        private static readonly List<Component> knownChefs = new List<Component>();
        private static float chefsScanned = float.NegativeInfinity;

        internal static List<Component> Chefs()
        {
            bool stale = Time.realtimeSinceStartup - chefsScanned >= ChefRescan || Time.realtimeSinceStartup < chefsScanned;
            foreach (Component c in knownChefs)
            {
                stale |= c == null;
            }
            if (stale)
            {
                knownChefs.Clear();
                chefsScanned = Time.realtimeSinceStartup;
                Type controls = R.T("PlayerControls");
                if (controls != null)
                {
                    foreach (UnityEngine.Object o in UnityEngine.Object.FindObjectsOfType(controls))
                    {
                        knownChefs.Add((Component)o);
                    }
                    knownChefs.Sort((a, b) => string.CompareOrdinal(a.name, b.name));
                }
            }
            return new List<Component>(knownChefs);
        }
    }

    internal sealed class ChefFx : MonoBehaviour
    {
        private sealed class Effect
        {
            public MovementDefinition Def;
            public float Until;
            public string Source;
        }

        private readonly List<Effect> effects = new List<Effect>();
        private Renderer[] renderers;
        private Color glow;
        private bool glowing;

        public object BaseMovement;
        public object Mine;
        public float Grip = 1f;

        internal void Add(MovementDefinition def, float seconds, string source)
        {
            effects.RemoveAll(e => e.Source == source);
            effects.Add(new Effect { Def = def, Until = seconds <= 0f ? float.MaxValue : Time.time + seconds, Source = source });
            Refresh();
        }

        internal void Remove(string source)
        {
            if (effects.RemoveAll(e => e.Source == source) > 0)
            {
                Refresh();
            }
        }

        private void Update()
        {
            if (effects.RemoveAll(e => e.Until < Time.time) > 0)
            {
                Refresh();
            }
            if (glowing)
            {
                float pulse = 0.5f + 0.5f * Mathf.Sin(Time.time * 10f);
                SetGlow(glow * (0.4f + 0.6f * pulse));
            }
        }

        private void Refresh()
        {
            float speed = 1f;
            float turn = 1f;
            float dash = 1f;
            float cooldown = 1f;
            float grip = 1f;
            string glowHex = null;
            foreach (Effect e in effects)
            {
                speed *= e.Def.Speed;
                turn *= e.Def.Acceleration;
                dash *= e.Def.DashPower;
                cooldown *= e.Def.DashCooldown;
                grip *= e.Def.Grip;
                glowHex = e.Def.Glow ?? glowHex;
            }
            Grip = grip;
            ContentMovement.Write(GetComponent(R.Need("PlayerControls")), speed, turn, dash, cooldown);
            if (glowHex != null)
            {
                glow = ContentAssets.Colour(glowHex, Color.red);
                glowing = true;
            }
            else if (glowing)
            {
                glowing = false;
                SetGlow(Color.black);
            }
        }

        private void SetGlow(Color c)
        {
            if (renderers == null)
            {
                renderers = GetComponentsInChildren<Renderer>(true);
            }
            foreach (Renderer r in renderers)
            {
                if (r == null)
                {
                    continue;
                }
                foreach (Material m in r.materials)
                {
                    if (m.HasProperty("_EmissionColor"))
                    {
                        m.EnableKeyword("_EMISSION");
                        m.SetColor("_EmissionColor", c);
                    }
                }
            }
        }
    }

    internal sealed class ContentSurface : MonoBehaviour
    {
        public string Id;
    }

    internal sealed class ContentPickup : MonoBehaviour
    {
        public string Id;

        internal const float Hover = 0.35f;
        internal const float RingSize = 0.95f;

        private MovementDefinition def;
        private Transform model;
        private Transform ring;
        private float back;

        private void Start()
        {
            ContentItem item = Content.Content.Find(Id);
            def = item == null ? null : item.Definition as MovementDefinition;
            model = transform.Find("model") ?? (transform.childCount > 0 ? transform.GetChild(0) : null);
            ring = transform.Find("ring");
        }

        private void Update()
        {
            if (def == null || model == null)
            {
                return;
            }
            if (back > 0f)
            {
                float left = Mathf.Clamp01((back - Time.time) / Mathf.Max(0.1f, def.Respawn));
                Ring(0.25f + 0.55f * (1f - left));
                if (Time.time < back)
                {
                    return;
                }
                back = 0f;
                model.gameObject.SetActive(true);
            }
            Ring(1f + 0.08f * Mathf.Sin(Time.time * 5f));
            model.localPosition = new Vector3(0f, Hover + 0.08f * Mathf.Sin(Time.time * 3f), 0f);
            model.localRotation = Quaternion.Euler(0f, Time.time * 90f, 0f);
            foreach (Component chef in ContentMovement.Chefs())
            {
                Vector3 d = chef.transform.position - transform.position;
                d.y = 0f;
                if (d.magnitude < 0.75f)
                {
                    ContentMovement.Apply(chef, def, def.Duration, Id);
                    if (def.Animation != null)
                    {
                        ContentAnimations.Play(chef, def.Animation);
                    }
                    model.gameObject.SetActive(false);
                    back = Time.time + def.Respawn;
                    Ring(0.25f);
                    ContentRuntime.Log.Info("content: " + chef.name + " picked up " + Id);
                    break;
                }
            }
        }

        private void Ring(float size)
        {
            if (ring != null)
            {
                ring.localScale = new Vector3(RingSize * size, 0.015f, RingSize * size);
            }
        }
    }
}

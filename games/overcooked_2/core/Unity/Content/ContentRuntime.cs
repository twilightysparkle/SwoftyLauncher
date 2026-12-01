using System;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;
using Swofty.Overcooked2.Content;
using UnityEngine;
using UnityEngine.SceneManagement;

namespace Swofty.Overcooked2.Core
{
    internal static class ContentRuntime
    {
        private static CoreHost host;
        private static bool inKitchen;
        private static MovementDefinition surfaceDash;
        private static readonly KeyCode[] emoteKeys = { KeyCode.Alpha1, KeyCode.Alpha2, KeyCode.Alpha3, KeyCode.Alpha4 };

        internal static CoreLog Log
        {
            get { return host.Log; }
        }

        internal static void Install(Harmony harmony, CoreHost coreHost)
        {
            host = coreHost;
            ContentKitchen.Init(host.Log);
            ContentRegistry.Runtime = new Backend();
            Kitchen.Backend = new ContentKitchenApi();
            Scenery.Backend = new ContentScenery();
            ContentMovement.Install(harmony);
            Patch(harmony, "ClientKitchenFlowControllerBase", "OnSuccessfulDelivery", "DeliveredPrefix", null);
            Patch(harmony, "ClientFlowControllerBase", "OnGameStateChanged", null, "GameStatePostfix");
            ContentPlates.Install(harmony, host.Log);
            Type orderData = R.T("OrderController.ServerOrderData");
            ConstructorInfo ctor = orderData == null ? null : AccessTools.GetDeclaredConstructors(orderData).Find(c => c.GetParameters().Length == 3);
            if (ctor != null)
            {
                harmony.Patch(ctor, prefix: new HarmonyMethod(typeof(ContentRuntime), "OrderLifetimePrefix"));
            }
            else
            {
                host.Log.Warn("content: the game has no ServerOrderData(id, entry, lifetime); recipe times are the kitchen's");
            }
            Content.Content.Registered += OnRegistered;
            host.Log.Info("content runtime ready: " + Content.Content.All.Count + " item(s)");
        }

        private static void Patch(Harmony harmony, string type, string method, string prefix, string postfix)
        {
            Type t = R.T(type);
            MethodInfo m = t == null ? null : AccessTools.Method(t, method);
            if (m == null)
            {
                host.Log.Warn("content: the game has no " + type + "." + method);
                return;
            }
            harmony.Patch(m,
                prefix: prefix == null ? null : new HarmonyMethod(typeof(ContentRuntime), prefix),
                postfix: postfix == null ? null : new HarmonyMethod(typeof(ContentRuntime), postfix));
        }

        private static void OnRegistered(ContentItem item)
        {
            host.Log.Info("content: " + ContentRegistry.Describe(item) + (ContentRegistry.Sealed ? " (after the first kitchen)" : string.Empty));
        }

        internal static void OnSceneLoaded(Scene scene)
        {
            string name = scene.name;
            inKitchen = name.StartsWith("s_", StringComparison.Ordinal) || name.StartsWith("dlc", StringComparison.OrdinalIgnoreCase);
            ContentMovement.LevelWide = null;
            if (inKitchen)
            {
                ContentRegistry.Seal();
            }
        }

        internal static void LevelMovement(string id)
        {
            ContentMovement.LevelWide = string.IsNullOrEmpty(id) ? null : id;
        }

        internal static void BeforeLayout(KitchenScan scan)
        {
            ContentRegistry.Seal();
            ContentKitchen.Prepare(scan);
        }

        private static void ApplyLevelMovement(string id)
        {
            ContentItem item = Content.Content.Find(id);
            MovementDefinition def = item == null ? null : item.Definition as MovementDefinition;
            if (def == null)
            {
                host.Log.Warn("content: the level's movement " + id + " isn't loaded");
                return;
            }
            foreach (Component chef in ContentMovement.Chefs())
            {
                ContentMovement.Apply(chef, def, 0f, "level");
            }
            host.Log.Info("content: level movement " + id + " on " + ContentMovement.Chefs().Count + " chef(s)");
        }

        internal static void Tick()
        {
            if (!inKitchen)
            {
                return;
            }
            try
            {
                for (int i = 0; i < emoteKeys.Length; i++)
                {
                    if (Input.GetKeyDown(emoteKeys[i]))
                    {
                        Emote(i + 1);
                    }
                }
                Surfaces();
            }
            catch (Exception e)
            {
                host.Log.Error("content tick: " + Events.Describe(e));
                inKitchen = false;
            }
        }

        private static void Emote(int slot)
        {
            foreach (AnimationDefinition def in ContentAnimations.WithTrigger(AnimationTrigger.Emote, null))
            {
                if (def.EmoteSlot == slot)
                {
                    List<Component> chefs = ContentMovement.Chefs();
                    if (chefs.Count > 0)
                    {
                        ContentAnimations.Play(LocalChef(chefs), ContentAnimations.IdOf(def));
                    }
                    return;
                }
            }
        }

        private static Component LocalChef(List<Component> chefs)
        {
            foreach (Component c in chefs)
            {
                Behaviour b = c as Behaviour;
                if (b != null && b.enabled && c.gameObject.activeInHierarchy)
                {
                    return c;
                }
            }
            return chefs[0];
        }

        private static void Surfaces()
        {
            foreach (Component chef in ContentMovement.Chefs())
            {
                object surface = R.Get(chef, "PhysicsSurface");
                Component s = surface as Component;
                ContentSurface mine = s == null ? null : s.GetComponent<ContentSurface>();
                ChefFx fx = chef.GetComponent<ChefFx>();
                if (mine == null)
                {
                    if (fx != null)
                    {
                        fx.Remove("surface");
                    }
                    continue;
                }
                ContentItem item = Content.Content.Find(mine.Id);
                MovementDefinition def = item == null ? null : item.Definition as MovementDefinition;
                if (def == null || (def.DashPower == 1f && def.DashCooldown == 1f && def.Acceleration == 1f))
                {
                    continue;
                }
                if (surfaceDash == null || !ReferenceEquals(surfaceDash.Animation, mine.Id))
                {
                    surfaceDash = new MovementDefinition();
                    surfaceDash.DashPower = def.DashPower;
                    surfaceDash.DashCooldown = def.DashCooldown;
                    surfaceDash.Acceleration = def.Acceleration;
                    surfaceDash.Animation = mine.Id;
                }
                ContentMovement.Apply(chef, surfaceDash, 0.25f, "surface");
            }
        }

        private static void DeliveredPrefix(object __instance, object[] __args)
        {
            try
            {
                object team = __args[0];
                object order = __args[1];
                Component station = __args[5] as Component;
                object monitor = R.Call(__instance, "GetMonitorForTeam", team);
                object controller = R.Get(monitor, "OrdersController");
                object entry = R.Call(controller, "GetRecipe", order);
                UnityEngine.Object node = entry == null ? null : R.Get(entry, "m_order") as UnityEngine.Object;
                int uid = node == null ? 0 : (int)R.Get(node, "m_uID");
                string recipe = ContentKitchen.RecipeFor(uid);
                List<AnimationDefinition> anims = ContentAnimations.WithTrigger(AnimationTrigger.Serve, recipe);
                if (anims.Count == 0 || station == null)
                {
                    return;
                }
                Component chef = Nearest(station.transform.position);
                if (chef != null)
                {
                    foreach (AnimationDefinition def in anims)
                    {
                        ContentAnimations.Play(chef, ContentAnimations.IdOf(def));
                    }
                    host.Log.Info("content: " + (recipe ?? "order #" + uid.ToString("x")) + " served; " + anims.Count + " serve animation(s) on " + chef.name);
                }
            }
            catch (Exception e)
            {
                host.Log.Warn("content: serve trigger: " + e.Message);
            }
        }

        private static void OrderLifetimePrefix(object[] __args)
        {
            try
            {
                UnityEngine.Object node = R.Get(__args[1], "m_order") as UnityEngine.Object;
                int seconds = node == null ? 0 : ContentKitchen.TimeFor((int)R.Get(node, "m_uID"));
                if (seconds > 0)
                {
                    __args[2] = (float)seconds;
                }
            }
            catch (Exception e)
            {
                host.Log.Warn("content: order time: " + e.Message);
            }
        }

        private static void GameStatePostfix(object[] __args)
        {
            try
            {
                object message = __args[__args.Length - 1];
                string state = R.Get(message, "m_State").ToString();
                AnimationTrigger trigger = state == "InLevel" ? AnimationTrigger.LevelStart : state == "RunLevelOutro" ? AnimationTrigger.LevelEnd : AnimationTrigger.None;
                if (trigger == AnimationTrigger.None)
                {
                    return;
                }
                if (trigger == AnimationTrigger.LevelStart && ContentMovement.LevelWide != null)
                {
                    ApplyLevelMovement(ContentMovement.LevelWide);
                }
                foreach (AnimationDefinition def in ContentAnimations.WithTrigger(trigger, null))
                {
                    foreach (Component chef in ContentMovement.Chefs())
                    {
                        ContentAnimations.Play(chef, ContentAnimations.IdOf(def));
                    }
                }
            }
            catch (Exception e)
            {
                host.Log.Warn("content: level trigger: " + e.Message);
            }
        }

        private static Component Nearest(Vector3 pos)
        {
            Component best = null;
            float bestD = float.MaxValue;
            foreach (Component chef in ContentMovement.Chefs())
            {
                float d = (chef.transform.position - pos).sqrMagnitude;
                if (d < bestD)
                {
                    bestD = d;
                    best = chef;
                }
            }
            return best;
        }

        private sealed class Backend : IContentRuntime
        {
            public List<GameObject> Chefs()
            {
                List<GameObject> list = new List<GameObject>();
                foreach (Component c in ContentMovement.Chefs())
                {
                    list.Add(c.gameObject);
                }
                return list;
            }

            public Mesh LoadMesh(string path, float scale)
            {
                return ContentAssets.Mesh(path, scale);
            }

            public Texture2D LoadTexture(string path)
            {
                return ContentAssets.Texture(path);
            }

            public Sprite LoadSprite(string path)
            {
                return ContentAssets.Sprite(path);
            }

            public Material MakeMaterial(Texture2D texture, string tint)
            {
                return ContentAssets.Material(null, texture, tint);
            }

            public Material MakeClearMaterial(Texture2D texture, string tint, float alpha)
            {
                return ContentAssets.Clear(texture, tint, alpha);
            }

            public void PlayAnimation(string id, int chef)
            {
                List<Component> chefs = ContentMovement.Chefs();
                for (int i = 0; i < chefs.Count; i++)
                {
                    if (chef < 0 || chef == i)
                    {
                        ContentAnimations.Play(chefs[i], id);
                    }
                }
            }

            public void ApplyMovement(string id, int chef)
            {
                ContentItem item = Content.Content.Find(id);
                MovementDefinition def = item == null ? null : item.Definition as MovementDefinition;
                if (def == null)
                {
                    host.Log.Warn("content: no movement " + id);
                    return;
                }
                List<Component> chefs = ContentMovement.Chefs();
                for (int i = 0; i < chefs.Count; i++)
                {
                    if (chef < 0 || chef == i)
                    {
                        ContentMovement.Apply(chefs[i], def, def.Duration, id);
                    }
                }
            }
        }
    }
}

using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class Chalkboard
    {
        internal const string OnLabel = "On Swofty\nLauncher";
        internal const string OffLabel = "Not Using\nSwofty Launcher";
        internal const string OffWarning = "Things may break";
        internal const string MissingLine = "Missing addons";
        private const string BadgeName = "SwoftyPresence";
        private const float MessageShift = 34f;

        private static readonly Color Green = new Color(0.36f, 0.86f, 0.42f, 1f);
        private static readonly Color Red = new Color(0.95f, 0.33f, 0.30f, 1f);
        private static readonly Color Warning = new Color(1f, 0.72f, 0.68f, 1f);
        private static readonly Color Amber = new Color(1f, 0.78f, 0.32f, 1f);

        private static CoreHost host;
        private static Type slotType;
        private static Type userType;
        private static Type textType;
        private static Type imageType;
        private static FieldInfo slotIndexField;
        private static FieldInfo usersField;
        private static FieldInfo itemsField;
        private static PropertyInfo countProperty;
        private static MethodInfo setSlotForUser;
        private static Sprite dot;
        private static Font font;
        private static readonly List<MonoBehaviour> slots = new List<MonoBehaviour>();
        private static readonly Dictionary<int, float> shifted = new Dictionary<int, float>();
        private static bool warned;

        internal static void Install(Harmony harmony, CoreHost coreHost)
        {
            host = coreHost;
            slotType = AccessTools.TypeByName("FrontendPlayerSlot");
            userType = AccessTools.TypeByName("Team17.Online.User");
            Type users = AccessTools.TypeByName("Team17.Online.ClientUserSystem");
            textType = AccessTools.TypeByName("UnityEngine.UI.Text");
            imageType = AccessTools.TypeByName("UnityEngine.UI.Image");
            MethodInfo refresh = slotType == null ? null : AccessTools.Method(slotType, "RefreshCosmetics");
            usersField = users == null ? null : AccessTools.Field(users, "m_Users");
            if (refresh == null || userType == null || usersField == null || textType == null || imageType == null)
            {
                host.Log.Warn("no FrontendPlayerSlot.RefreshCosmetics or uGUI types; the chalkboard shows no Swofty status");
                return;
            }
            slotIndexField = AccessTools.Field(slotType, "m_EngagementSlot");
            setSlotForUser = AccessTools.Method(slotType, "SetSlotEnabledForUser");
            itemsField = AccessTools.Field(usersField.FieldType, "_items");
            countProperty = AccessTools.Property(usersField.FieldType, "Count");
            harmony.Patch(refresh, postfix: new HarmonyMethod(typeof(Chalkboard), nameof(RefreshPostfix)));
            Lobby.Changed += RefreshAll;
        }

        private static void RefreshPostfix(MonoBehaviour __instance)
        {
            try
            {
                if (!slots.Contains(__instance))
                {
                    slots.Add(__instance);
                }
                Update(__instance, true);
            }
            catch (Exception e)
            {
                host.Log.Warn("chalkboard status failed: " + Events.Describe(e));
            }
        }

        internal static void RefreshAll()
        {
            slots.RemoveAll(s => s == null);
            foreach (MonoBehaviour s in slots)
            {
                try
                {
                    Update(s, false);
                }
                catch (Exception e)
                {
                    if (!warned)
                    {
                        warned = true;
                        host.Log.Warn("chalkboard status failed: " + Events.Describe(e));
                    }
                    return;
                }
            }
        }

        private static void Update(MonoBehaviour slot, bool fromGame)
        {
            int index = Convert.ToInt32(slotIndexField.GetValue(slot));
            IList users = Users();
            object user = index < users.Count ? users[index] : null;
            SlotStatus status = SlotStatus.None;
            bool missing = false;
            List<FakeMember> fakes = OnlinePresence.Fakes;
            int fake = index - users.Count;
            if (user != null)
            {
                status = StatusOfUser(user, users);
                if ((bool)Traverse.Create(user).Property("IsLocal").GetValue())
                {
                    missing = OnlineLevels.HasMissing(OnlinePresence.LocalAddons, true);
                }
                else
                {
                    MemberInfo member = MemberOf(user, users);
                    missing = member != null && OnlineLevels.HasMissing(member.Addons, member.Core != null);
                }
            }
            else if (fake >= 0 && fake < fakes.Count)
            {
                if (fromGame && setSlotForUser != null)
                {
                    setSlotForUser.Invoke(slot, new[] { FakeUser(fakes[fake].Name, index) });
                }
                status = fakes[fake].OnSwofty ? SlotStatus.OnSwofty : SlotStatus.NotOnSwofty;
                MemberInfo member = OnlinePresence.FakeMember(fake);
                missing = member != null && OnlineLevels.HasMissing(member.Addons, member.Core != null);
            }
            Show(slot, status, missing);
        }

        private static IList Users()
        {
            object list = usersField.GetValue(null);
            Array items = (Array)itemsField.GetValue(list);
            int count = (int)countProperty.GetValue(list, null);
            List<object> users = new List<object>(count);
            for (int i = 0; i < count && i < items.Length; i++)
            {
                users.Add(items.GetValue(i));
            }
            return users;
        }

        internal static void CountPlayers(out int players, out int swofty)
        {
            players = 0;
            swofty = 0;
            if (usersField == null || itemsField == null)
            {
                return;
            }
            IList users = Users();
            players = users.Count;
            foreach (object u in users)
            {
                if (StatusOfUser(u, users) == SlotStatus.OnSwofty)
                {
                    swofty++;
                }
            }
        }

        private static SlotStatus StatusOfUser(object user, IList users)
        {
            if ((bool)Traverse.Create(user).Property("IsLocal").GetValue())
            {
                return SlotStatus.OnSwofty;
            }
            return OnlinePresence.StatusOf(MemberOf(user, users));
        }

        private static MemberInfo MemberOf(object user, IList users)
        {
            ulong id = SteamIdOf(user);
            MemberInfo member = id == 0 ? null : OnlinePresence.Find(id);
            if (member == null)
            {
                object machine = Traverse.Create(user).Property("Machine").GetValue();
                foreach (object other in users)
                {
                    if (other != user && Equals(Traverse.Create(other).Property("Machine").GetValue(), machine))
                    {
                        ulong otherId = SteamIdOf(other);
                        member = otherId == 0 ? null : OnlinePresence.Find(otherId);
                        if (member != null)
                        {
                            break;
                        }
                    }
                }
            }
            return member;
        }

        private static ulong SteamIdOf(object user)
        {
            object platform = Traverse.Create(user).Property("PlatformID").GetValue();
            if (platform == null)
            {
                return 0;
            }
            return Steam.Value(Traverse.Create(platform).Field("m_steamId").GetValue());
        }

        private static object FakeUser(string name, int index)
        {
            ConstructorInfo ctor = null;
            foreach (ConstructorInfo c in userType.GetConstructors())
            {
                if (ctor == null || c.GetParameters().Length > ctor.GetParameters().Length)
                {
                    ctor = c;
                }
            }
            ParameterInfo[] ps = ctor.GetParameters();
            object[] args = new object[ps.Length];
            for (int i = 0; i < ps.Length; i++)
            {
                switch (ps[i].Name)
                {
                    case "bLocal":
                        args[i] = false;
                        break;
                    case "machine":
                    case "engagement":
                        args[i] = Enum.ToObject(ps[i].ParameterType, Math.Min(index, 3));
                        break;
                    case "displayName":
                        args[i] = name;
                        break;
                    default:
                        args[i] = ps[i].DefaultValue is DBNull ? null : ps[i].DefaultValue;
                        break;
                }
            }
            return ctor.Invoke(args);
        }

        private static void Show(MonoBehaviour slot, SlotStatus status, bool missing)
        {
            Transform existing = slot.transform.Find(BadgeName);
            bool visible = status == SlotStatus.OnSwofty || status == SlotStatus.NotOnSwofty;
            if (!visible)
            {
                if (existing != null)
                {
                    existing.gameObject.SetActive(false);
                }
                ShiftMessage(slot);
                return;
            }
            Badge badge = existing == null ? Build(slot) : existing.GetComponent<Badge>();
            if (badge == null)
            {
                return;
            }
            badge.gameObject.SetActive(true);
            badge.Set(status == SlotStatus.OnSwofty, missing);
            ShiftMessage(slot);
        }

        private static void ShiftMessage(MonoBehaviour slot)
        {
            Transform lobby = FindLobby(slot.transform);
            if (lobby == null)
            {
                return;
            }
            Transform message = lobby.Find("ChalkboardMessage");
            if (message == null)
            {
                return;
            }
            bool any = false;
            foreach (Component s in lobby.GetComponentsInChildren(slotType, true))
            {
                Transform b = s.transform.Find(BadgeName);
                if (b != null && b.gameObject.activeSelf)
                {
                    any = true;
                    break;
                }
            }
            RectTransform rt = message as RectTransform;
            if (rt == null)
            {
                return;
            }
            int key = rt.GetInstanceID();
            float original;
            if (!shifted.TryGetValue(key, out original))
            {
                original = rt.anchoredPosition.y;
                shifted[key] = original;
            }
            float target = any ? original - MessageShift : original;
            if (Math.Abs(rt.anchoredPosition.y - target) > 0.01f)
            {
                rt.anchoredPosition = new Vector2(rt.anchoredPosition.x, target);
            }
        }

        private static Transform FindLobby(Transform t)
        {
            Type lobbyType = AccessTools.TypeByName("FrontendPlayerLobby");
            for (Transform p = t; p != null; p = p.parent)
            {
                if (lobbyType != null && p.GetComponent(lobbyType) != null)
                {
                    return p;
                }
            }
            return null;
        }

        private static Badge Build(MonoBehaviour slot)
        {
            RectTransform slotRect = slot.transform as RectTransform;
            if (slotRect == null)
            {
                return null;
            }
            GameObject go = new GameObject(BadgeName, typeof(RectTransform));
            go.layer = slot.gameObject.layer;
            RectTransform rt = (RectTransform)go.transform;
            rt.SetParent(slot.transform, false);
            rt.anchorMin = new Vector2(0.5f, 0f);
            rt.anchorMax = new Vector2(0.5f, 0f);
            rt.pivot = new Vector2(0.5f, 1f);
            rt.sizeDelta = new Vector2(slotRect.rect.width + 6f, 62f);
            rt.anchoredPosition = new Vector2(0f, -3f);

            GameObject dotGo = new GameObject("Dot", typeof(RectTransform));
            dotGo.layer = go.layer;
            RectTransform dotRect = (RectTransform)dotGo.transform;
            dotRect.SetParent(rt, false);
            dotRect.anchorMin = new Vector2(0.5f, 1f);
            dotRect.anchorMax = new Vector2(0.5f, 1f);
            dotRect.pivot = new Vector2(0.5f, 0.5f);
            dotRect.sizeDelta = new Vector2(12f, 12f);
            Component image = dotGo.AddComponent(imageType);
            Ui.SetSprite(image, DotSprite());
            SetProperty(image, "raycastTarget", false);

            GameObject textGo = new GameObject("Label", typeof(RectTransform));
            textGo.layer = go.layer;
            RectTransform textRect = (RectTransform)textGo.transform;
            textRect.SetParent(rt, false);
            textRect.anchorMin = new Vector2(0f, 0f);
            textRect.anchorMax = new Vector2(1f, 1f);
            textRect.offsetMin = Vector2.zero;
            textRect.offsetMax = Vector2.zero;
            Component text = textGo.AddComponent(textType);
            SetProperty(text, "font", ChalkFont(slot));
            SetProperty(text, "fontSize", 17);
            SetProperty(text, "lineSpacing", 0.82f);
            SetProperty(text, "supportRichText", true);
            SetProperty(text, "alignment", TextAnchor.UpperCenter);
            SetProperty(text, "horizontalOverflow", HorizontalWrapMode.Overflow);
            SetProperty(text, "verticalOverflow", VerticalWrapMode.Overflow);
            SetProperty(text, "raycastTarget", false);

            Badge badge = go.AddComponent<Badge>();
            badge.Dot = dotRect;
            badge.DotImage = image;
            badge.Text = text;
            return badge;
        }

        internal static void SetProperty(object target, string name, object value)
        {
            PropertyInfo p = AccessTools.Property(target.GetType(), name);
            if (p != null)
            {
                p.SetValue(target, value, null);
            }
        }

        internal static object GetProperty(object target, string name)
        {
            PropertyInfo p = AccessTools.Property(target.GetType(), name);
            return p == null ? null : p.GetValue(target, null);
        }

        private static Font ChalkFont(MonoBehaviour slot)
        {
            Transform lobby = FindLobby(slot.transform);
            Transform message = lobby == null ? null : lobby.Find("ChalkboardMessage");
            Component text = message == null ? null : message.GetComponentInChildren(textType, true);
            Font f = text == null ? null : GetProperty(text, "font") as Font;
            if (f != null)
            {
                font = f;
            }
            return font;
        }

        private static Sprite DotSprite()
        {
            if (dot != null)
            {
                return dot;
            }
            const int size = 64;
            Texture2D tex = new Texture2D(size, size, TextureFormat.ARGB32, false);
            tex.wrapMode = TextureWrapMode.Clamp;
            tex.filterMode = FilterMode.Bilinear;
            Color[] pixels = new Color[size * size];
            float r = size / 2f - 1f;
            for (int y = 0; y < size; y++)
            {
                for (int x = 0; x < size; x++)
                {
                    float dx = x + 0.5f - size / 2f;
                    float dy = y + 0.5f - size / 2f;
                    float d = Mathf.Sqrt(dx * dx + dy * dy);
                    float a = Mathf.Clamp01(r - d + 0.5f);
                    pixels[y * size + x] = new Color(1f, 1f, 1f, a);
                }
            }
            tex.SetPixels(pixels);
            tex.Apply(false, true);
            dot = Sprite.Create(tex, new Rect(0, 0, size, size), new Vector2(0.5f, 0.5f), 100f);
            return dot;
        }

        internal sealed class Badge : MonoBehaviour
        {
            internal RectTransform Dot;
            internal Component DotImage;
            internal Component Text;
            private int state = -1;

            internal void Set(bool on, bool missing)
            {
                int now = (on ? 1 : 0) | (on && missing ? 2 : 0);
                if (now == state)
                {
                    return;
                }
                state = now;
                string label = on ? OnLabel : OffLabel;
                string body = on ? label : label + "\n<size=14><color=#" + Hex(Warning) + ">" + OffWarning + "</color></size>";
                if (on && missing)
                {
                    body += "\n<size=14><color=#" + Hex(Amber) + ">" + MissingLine + "</color></size>";
                }
                SetProperty(Text, "text", body);
                SetProperty(Text, "color", on ? Green : Red);
                SetProperty(DotImage, "color", on ? Green : Red);
                float width = 0f;
                SetProperty(Text, "text", label);
                object preferred = GetProperty(Text, "preferredWidth");
                if (preferred is float)
                {
                    width = (float)preferred;
                }
                SetProperty(Text, "text", body);
                Dot.anchoredPosition = new Vector2(-width / 2f - 8f, -9f);
            }

            private static string Hex(Color c)
            {
                Color32 c32 = c;
                return c32.r.ToString("x2") + c32.g.ToString("x2") + c32.b.ToString("x2");
            }
        }
    }
}

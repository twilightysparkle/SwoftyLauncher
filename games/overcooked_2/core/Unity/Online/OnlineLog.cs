using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using System.Text;
using HarmonyLib;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class OnlineLog
    {
        private const int MaxLine = 400;
        private const float StatusInterval = 0.2f;

        private static readonly string[][] Traced =
        {
            new[] { "ConnectionModeSwitcher", "RequestConnectionState" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "Create" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "Join" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "Leave" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "ShowSendInviteDialog" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "OnLocalDisconnection" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "OnUserDisconnected" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "OnSteamLobbyCreated" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "OnSteamLobbyJoined" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "OnSteamLobbyMembersChanged" },
            new[] { "Team17.Online.SteamOnlineMultiplayerGameInviteCoordinator", "OnLobbyJoinRequested" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "ReceiveJoinRequestMessage" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionCoordinator", "ReceiveJoinRequestReplyMessage" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionTransportCoordinator", "Open" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionTransportCoordinator", "OnSteamConnectionRequest" },
            new[] { "Team17.Online.SteamOnlineMultiplayerSessionTransportCoordinator", "OnSteamConnectionFail" },
        };

        private static readonly Dictionary<ulong, string> p2p = new Dictionary<ulong, string>();
        private static FieldInfo lobbyField;

        private static CoreHost host;
        private static MethodInfo localize;
        private static Type locToken;
        private static MethodInfo switcherStatus;
        private static MethodInfo switcherState;
        private static FieldInfo sessionStatus;
        private static string lastSwitch;
        private static string lastSession;
        private static string lastDialog;
        private static bool? lastOverlay;
        private static bool overlayLogged;
        private static float nextStatus;

        internal static void Install(Harmony harmony, CoreHost coreHost)
        {
            host = coreHost;
            HarmonyMethod trace = new HarmonyMethod(typeof(OnlineLog), nameof(TracePrefix));
            trace.priority = Priority.First;
            int patched = 0;
            foreach (string[] t in Traced)
            {
                Type type = AccessTools.TypeByName(t[0]);
                if (type == null)
                {
                    host.Log.Warn("online log: no type " + t[0]);
                    continue;
                }
                foreach (MethodInfo m in AccessTools.GetDeclaredMethods(type))
                {
                    if (m.Name != t[1] || m.IsAbstract || m.ContainsGenericParameters)
                    {
                        continue;
                    }
                    try
                    {
                        harmony.Patch(m, prefix: trace);
                        patched++;
                    }
                    catch (Exception e)
                    {
                        host.Log.Warn("online log: could not trace " + t[0] + "." + t[1] + ": " + Events.Brief(e));
                    }
                }
            }
            Type transport = AccessTools.TypeByName("Team17.Online.SteamOnlineMultiplayerSessionTransportCoordinator");
            MethodInfo open = transport == null ? null : AccessTools.Method(transport, "Open");
            try
            {
                if (open != null)
                {
                    harmony.Patch(open, prefix: new HarmonyMethod(typeof(OnlineLog), nameof(ClearStalePrefix)));
                }
            }
            catch (Exception e)
            {
                host.Log.Warn("online: could not patch the Steam transport: " + Events.Brief(e));
            }
            Type dialog = AccessTools.TypeByName("T17DialogBox");
            MethodInfo init = dialog == null ? null : AccessTools.Method(dialog, "Initialize");
            MethodInfo message = dialog == null ? null : AccessTools.Method(dialog, "SetMessage", new[] { typeof(string), typeof(bool) });
            if (init != null)
            {
                harmony.Patch(init, postfix: new HarmonyMethod(typeof(OnlineLog), nameof(DialogInitPostfix)));
            }
            if (message != null)
            {
                harmony.Patch(message, postfix: new HarmonyMethod(typeof(OnlineLog), nameof(DialogMessagePostfix)));
            }
            Type loc = AccessTools.TypeByName("Localization");
            locToken = AccessTools.TypeByName("LocToken");
            localize = loc == null || locToken == null ? null : AccessTools.Method(loc, "Get", new[] { typeof(string), locToken.MakeArrayType() });
            Type switcher = AccessTools.TypeByName("ConnectionModeSwitcher");
            switcherStatus = switcher == null ? null : AccessTools.Method(switcher, "GetStatus");
            switcherState = switcher == null ? null : AccessTools.Method(switcher, "GetRequestedConnectionState");
            Type coordinator = AccessTools.TypeByName("Team17.Online.SteamOnlineMultiplayerSessionCoordinator");
            sessionStatus = coordinator == null ? null : AccessTools.Field(coordinator, "m_sessionStatus");
            lobbyField = coordinator == null ? null : AccessTools.Field(coordinator, "m_lobbyId");
            host.Log.Info("online log: tracing " + patched + " online method(s), game dialogs " + (init != null ? "on" : "off"));
        }

        internal static void Tick(object coordinator)
        {
            float now = Time.realtimeSinceStartup;
            if (now < nextStatus)
            {
                return;
            }
            nextStatus = now + StatusInterval;
            try
            {
                Switcher();
                Session(coordinator);
                Overlay();
            }
            catch (Exception e)
            {
                if (lastSwitch != "!")
                {
                    lastSwitch = "!";
                    host.Log.Warn("online log: status check failed: " + Events.Brief(e));
                }
            }
        }

        private static void Switcher()
        {
            if (switcherStatus == null || switcherState == null)
            {
                return;
            }
            object status = switcherStatus.Invoke(null, null);
            if (status == null)
            {
                return;
            }
            Type t = status.GetType();
            string progress = Str(Call(status, t, "GetProgress"));
            string result = Str(Call(status, t, "GetResult"));
            string line = Str(switcherState.Invoke(null, null)) + ": " + progress + ", " + result;
            if (line == lastSwitch)
            {
                return;
            }
            lastSwitch = line;
            string detail = progress == "Complete" && result != "Success" ? " (" + Str(Call(status, t, "GetLocalisedResultDescription")) + ")" : string.Empty;
            host.Log.Info("online: connection " + line + detail);
        }

        private static void Session(object coordinator)
        {
            if (sessionStatus == null || coordinator == null || !sessionStatus.DeclaringType.IsInstanceOfType(coordinator))
            {
                return;
            }
            string status = Str(sessionStatus.GetValue(coordinator));
            Peers(coordinator, status);
            if (status == lastSession)
            {
                return;
            }
            host.Log.Info("online: session " + (lastSession ?? "start") + " -> " + status);
            lastSession = status;
        }

        private static void ClearStalePrefix(object[] __args)
        {
            try
            {
                if (!Steam.Ready || __args == null || __args.Length == 0)
                {
                    return;
                }
                ulong lobby = Steam.Value(__args[0]);
                ulong me = Steam.LocalId();
                foreach (ulong member in Steam.Members(lobby))
                {
                    if (member != me && Steam.CloseSession(member))
                    {
                        host.Log.Info("online: closed an old Steam P2P connection with " + Steam.Name(member, false) + " before connecting");
                    }
                }
            }
            catch (Exception e)
            {
                host.Log.Warn("online: could not close old Steam P2P connections: " + Events.Brief(e));
            }
        }

        private static void Peers(object coordinator, string status)
        {
            if (lobbyField == null || !Steam.Ready || (status != "eJoining" && status != "eConnectingToHost" && status != "eRunning"))
            {
                p2p.Clear();
                return;
            }
            ulong lobby = Steam.Value(lobbyField.GetValue(coordinator));
            if (lobby == 0UL)
            {
                return;
            }
            ulong me = Steam.LocalId();
            foreach (ulong member in Steam.Members(lobby))
            {
                if (member == me)
                {
                    continue;
                }
                string state = Steam.SessionState(member);
                string old;
                if (state == null || (p2p.TryGetValue(member, out old) && old == state))
                {
                    continue;
                }
                p2p[member] = state;
                host.Log.Info("online: Steam P2P with " + Steam.Name(member, false) + ": " + state);
            }
        }

        private static void Overlay()
        {
            if (!Steam.Ready)
            {
                return;
            }
            bool? on = Steam.OverlayEnabled();
            if (overlayLogged && on == lastOverlay)
            {
                return;
            }
            overlayLogged = true;
            lastOverlay = on;
            host.Log.Info("online: Steam overlay " + (on == null ? "unknown" : on.Value ? "on" : "off") + ", SteamAppId " + Env("SteamAppId") + ", SteamOverlayGameId " + Env("SteamOverlayGameId"));
        }

        internal static void InviteDialogOpened()
        {
            bool? on = Steam.OverlayEnabled();
            if (on == false)
            {
                host.Log.Warn("online: the game asked Steam's overlay for the invite dialog, but the overlay is off, so nothing opens");
            }
        }

        private static void TracePrefix(MethodBase __originalMethod, object[] __args)
        {
            try
            {
                StringBuilder sb = new StringBuilder("online: ");
                sb.Append(__originalMethod.DeclaringType.Name).Append('.').Append(__originalMethod.Name).Append('(');
                ParameterInfo[] ps = __originalMethod.GetParameters();
                for (int i = 0; i < ps.Length && __args != null && i < __args.Length; i++)
                {
                    if (i > 0)
                    {
                        sb.Append(", ");
                    }
                    sb.Append(ps[i].Name).Append('=').Append(Describe(__args[i], 1));
                }
                sb.Append(')');
                host.Log.Info(Cap(sb.ToString()));
                if (__originalMethod.Name == "ShowSendInviteDialog")
                {
                    InviteDialogOpened();
                }
            }
            catch (Exception)
            {
            }
        }

        private static void DialogInitPostfix(string title, string message, bool bLocalizeTitle, bool bLocalizeMessage)
        {
            try
            {
                string text = Text(title, bLocalizeTitle) + ": " + Text(message, bLocalizeMessage);
                lastDialog = text;
                host.Log.Info(Cap("online: game dialog \"" + OneLine(text) + "\""));
            }
            catch (Exception)
            {
            }
        }

        private static void DialogMessagePostfix(string strMessage, bool bLocalizeMessage)
        {
            try
            {
                string text = Text(strMessage, bLocalizeMessage);
                if (text == lastDialog)
                {
                    return;
                }
                lastDialog = text;
                host.Log.Info(Cap("online: game dialog message \"" + OneLine(text) + "\""));
            }
            catch (Exception)
            {
            }
        }

        private static string Text(string key, bool localized)
        {
            if (string.IsNullOrEmpty(key) || !localized || localize == null)
            {
                return key ?? string.Empty;
            }
            try
            {
                string text = localize.Invoke(null, new object[] { key, Array.CreateInstance(locToken, 0) }) as string;
                return string.IsNullOrEmpty(text) ? key : text;
            }
            catch (Exception)
            {
                return key;
            }
        }

        internal static string Describe(object value, int depth)
        {
            if (value == null)
            {
                return "null";
            }
            if (value is string)
            {
                return "\"" + value + "\"";
            }
            Type t = value.GetType();
            if (t.IsPrimitive || t.IsEnum || value is decimal)
            {
                return value.ToString();
            }
            if (value is Delegate)
            {
                return "callback";
            }
            if (value is ICollection)
            {
                return t.Name + "[" + ((ICollection)value).Count + "]";
            }
            if (t.Name == "CSteamID" || t.Name == "CGameID")
            {
                return value.ToString();
            }
            if (depth <= 0)
            {
                return t.Name;
            }
            StringBuilder sb = new StringBuilder(t.Name).Append('{');
            bool first = true;
            foreach (FieldInfo f in t.GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic))
            {
                if (!first)
                {
                    sb.Append(", ");
                }
                first = false;
                sb.Append(f.Name.StartsWith("m_", StringComparison.Ordinal) ? f.Name.Substring(2) : f.Name).Append('=').Append(Describe(f.GetValue(value), depth - 1));
            }
            return sb.Append('}').ToString();
        }

        private static object Call(object target, Type t, string name)
        {
            MethodInfo m = AccessTools.Method(t, name);
            return m == null ? null : m.Invoke(target, null);
        }

        private static string Str(object o)
        {
            return o == null ? "null" : o.ToString();
        }

        private static string Env(string name)
        {
            string v = Environment.GetEnvironmentVariable(name);
            return string.IsNullOrEmpty(v) ? "unset" : v;
        }

        private static string OneLine(string s)
        {
            return s.Replace("\r", " ").Replace("\n", " ");
        }

        private static string Cap(string s)
        {
            return s.Length <= MaxLine ? s : s.Substring(0, MaxLine) + "...";
        }
    }
}

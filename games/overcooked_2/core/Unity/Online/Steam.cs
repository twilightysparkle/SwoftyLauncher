using System;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;

namespace Swofty.Overcooked2.Core
{
    internal static class Steam
    {
        private static Type steamIdType;
        private static ConstructorInfo steamIdCtor;
        private static FieldInfo steamIdValue;
        private static MethodInfo getNumMembers;
        private static MethodInfo getMemberByIndex;
        private static MethodInfo getMemberData;
        private static MethodInfo setMemberData;
        private static MethodInfo getLobbyData;
        private static MethodInfo setLobbyData;
        private static MethodInfo getLobbyOwner;
        private static MethodInfo getSteamId;
        private static MethodInfo getFriendName;
        private static MethodInfo getPersonaName;
        private static MethodInfo sendPacket;
        private static MethodInfo packetAvailable;
        private static MethodInfo readPacket;
        private static MethodInfo sessionState;
        private static MethodInfo closeSession;
        private static Type sessionStateType;
        private static object reliable;
        private static MethodInfo overlayEnabled;

        internal static bool Ready
        {
            get { return getNumMembers != null; }
        }

        internal static bool CanSendPackets
        {
            get { return sendPacket != null && packetAvailable != null && readPacket != null; }
        }

        internal static bool Resolve(Type idType)
        {
            if (getNumMembers != null)
            {
                return true;
            }
            if (idType == null)
            {
                return false;
            }
            steamIdType = idType;
            Assembly steamworks = idType.Assembly;
            Type mm = steamworks.GetType("Steamworks.SteamMatchmaking");
            Type user = steamworks.GetType("Steamworks.SteamUser");
            Type friends = steamworks.GetType("Steamworks.SteamFriends");
            if (mm == null || user == null)
            {
                return false;
            }
            steamIdCtor = steamIdType.GetConstructor(new[] { typeof(ulong) });
            steamIdValue = AccessTools.Field(steamIdType, "m_SteamID");
            getMemberData = AccessTools.Method(mm, "GetLobbyMemberData", new[] { steamIdType, steamIdType, typeof(string) });
            setMemberData = AccessTools.Method(mm, "SetLobbyMemberData", new[] { steamIdType, typeof(string), typeof(string) });
            getLobbyData = AccessTools.Method(mm, "GetLobbyData", new[] { steamIdType, typeof(string) });
            setLobbyData = AccessTools.Method(mm, "SetLobbyData", new[] { steamIdType, typeof(string), typeof(string) });
            getLobbyOwner = AccessTools.Method(mm, "GetLobbyOwner", new[] { steamIdType });
            getMemberByIndex = AccessTools.Method(mm, "GetLobbyMemberByIndex", new[] { steamIdType, typeof(int) });
            getSteamId = AccessTools.Method(user, "GetSteamID");
            if (friends != null)
            {
                getFriendName = AccessTools.Method(friends, "GetFriendPersonaName", new[] { steamIdType });
                getPersonaName = AccessTools.Method(friends, "GetPersonaName");
            }
            Type utils = steamworks.GetType("Steamworks.SteamUtils");
            overlayEnabled = utils == null ? null : AccessTools.Method(utils, "IsOverlayEnabled");
            Type networking = steamworks.GetType("Steamworks.SteamNetworking");
            Type sendType = steamworks.GetType("Steamworks.EP2PSend");
            if (networking != null && sendType != null)
            {
                sendPacket = AccessTools.Method(networking, "SendP2PPacket", new[] { steamIdType, typeof(byte[]), typeof(uint), sendType, typeof(int) });
                packetAvailable = AccessTools.Method(networking, "IsP2PPacketAvailable", new[] { typeof(uint).MakeByRefType(), typeof(int) });
                readPacket = AccessTools.Method(networking, "ReadP2PPacket", new[] { typeof(byte[]), typeof(uint), typeof(uint).MakeByRefType(), steamIdType.MakeByRefType(), typeof(int) });
                reliable = Enum.Parse(sendType, "k_EP2PSendReliable");
                sessionStateType = steamworks.GetType("Steamworks.P2PSessionState_t");
                sessionState = sessionStateType == null ? null : AccessTools.Method(networking, "GetP2PSessionState", new[] { steamIdType, sessionStateType.MakeByRefType() });
                closeSession = AccessTools.Method(networking, "CloseP2PSessionWithUser", new[] { steamIdType });
            }
            MethodInfo count = AccessTools.Method(mm, "GetNumLobbyMembers", new[] { steamIdType });
            if (steamIdCtor == null || steamIdValue == null || getMemberData == null || setMemberData == null || getLobbyData == null || setLobbyData == null
                || getLobbyOwner == null || getMemberByIndex == null || getSteamId == null || count == null)
            {
                return false;
            }
            getNumMembers = count;
            return true;
        }

        internal static object Id(ulong id)
        {
            return steamIdCtor.Invoke(new object[] { id });
        }

        internal static ulong Value(object steamId)
        {
            return steamId == null ? 0UL : (ulong)steamIdValue.GetValue(steamId);
        }

        internal static ulong LocalId()
        {
            return Value(getSteamId.Invoke(null, null));
        }

        internal static ulong Owner(ulong lobby)
        {
            return Value(getLobbyOwner.Invoke(null, new[] { Id(lobby) }));
        }

        internal static List<ulong> Members(ulong lobby)
        {
            object id = Id(lobby);
            int n = (int)getNumMembers.Invoke(null, new[] { id });
            List<ulong> list = new List<ulong>(n);
            for (int i = 0; i < n; i++)
            {
                ulong m = Value(getMemberByIndex.Invoke(null, new[] { id, (object)i }));
                if (m != 0)
                {
                    list.Add(m);
                }
            }
            return list;
        }

        internal static string MemberData(ulong lobby, ulong member, string key)
        {
            return getMemberData.Invoke(null, new[] { Id(lobby), Id(member), key }) as string ?? string.Empty;
        }

        internal static void SetMemberData(ulong lobby, string key, string value)
        {
            setMemberData.Invoke(null, new[] { Id(lobby), key, value });
        }

        internal static string LobbyData(ulong lobby, string key)
        {
            return getLobbyData.Invoke(null, new[] { Id(lobby), key }) as string ?? string.Empty;
        }

        internal static bool SetLobbyData(ulong lobby, string key, string value)
        {
            return (bool)setLobbyData.Invoke(null, new[] { Id(lobby), key, value });
        }

        internal static bool SendPacket(ulong to, byte[] data, int channel)
        {
            return (bool)sendPacket.Invoke(null, new object[] { Id(to), data, (uint)data.Length, reliable, channel });
        }

        internal static byte[] ReadPacket(int channel, out ulong from)
        {
            from = 0;
            object[] probe = { 0u, channel };
            if (!(bool)packetAvailable.Invoke(null, probe))
            {
                return null;
            }
            uint size = (uint)probe[0];
            byte[] buffer = new byte[size];
            object[] args = { buffer, size, 0u, null, channel };
            if (!(bool)readPacket.Invoke(null, args))
            {
                return null;
            }
            from = Value(args[3]);
            uint read = (uint)args[2];
            if (read < size)
            {
                byte[] exact = new byte[read];
                Array.Copy(buffer, exact, (int)read);
                return exact;
            }
            return buffer;
        }

        internal static bool CloseSession(ulong user)
        {
            return closeSession != null && (bool)closeSession.Invoke(null, new[] { Id(user) });
        }

        internal static string SessionState(ulong user)
        {
            if (sessionState == null)
            {
                return null;
            }
            object[] args = { Id(user), Activator.CreateInstance(sessionStateType) };
            if (!(bool)sessionState.Invoke(null, args))
            {
                return "no session";
            }
            object st = args[1];
            Func<string, object> f = n => AccessTools.Field(sessionStateType, n) == null ? null : AccessTools.Field(sessionStateType, n).GetValue(st);
            uint ip = Convert.ToUInt32(f("m_nRemoteIP") ?? 0u);
            return "active " + f("m_bConnectionActive") + ", connecting " + f("m_bConnecting") + ", relay " + f("m_bUsingRelay")
                + ", error " + f("m_eP2PSessionError") + ", queued " + (Convert.ToInt32(f("m_nPacketsQueuedForSend") ?? 0) > 0 ? "yes" : "no")
                + ", remote " + (ip == 0 ? "-" : ((ip >> 24) & 255) + "." + ((ip >> 16) & 255) + "." + ((ip >> 8) & 255) + "." + (ip & 255) + ":" + f("m_nRemotePort"));
        }

        internal static bool? OverlayEnabled()
        {
            if (overlayEnabled == null)
            {
                return null;
            }
            try
            {
                return (bool)overlayEnabled.Invoke(null, null);
            }
            catch (Exception)
            {
                return null;
            }
        }

        internal static string Name(ulong member, bool local)
        {
            try
            {
                if (local && getPersonaName != null)
                {
                    return getPersonaName.Invoke(null, null) as string ?? string.Empty;
                }
                return getFriendName == null ? string.Empty : getFriendName.Invoke(null, new[] { Id(member) }) as string ?? string.Empty;
            }
            catch (Exception)
            {
                return string.Empty;
            }
        }
    }

    internal sealed class SteamLobbyData : ILobbyData
    {
        private readonly ulong lobby;

        internal SteamLobbyData(ulong lobby)
        {
            this.lobby = lobby;
        }

        public string Get(string key)
        {
            return Steam.LobbyData(lobby, key);
        }

        public bool Set(string key, string value)
        {
            return Steam.SetLobbyData(lobby, key, value);
        }
    }
}

using System;
using System.Collections.Generic;
using System.Reflection;
using System.Text;
using HarmonyLib;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal enum SlotStatus
    {
        None,
        Unknown,
        OnSwofty,
        NotOnSwofty,
    }

    internal sealed class MemberInfo
    {
        internal ulong SteamId;
        internal string Name;
        internal bool IsLocal;
        internal bool IsHost;
        internal string Core;
        internal string Ack;
        internal float Since;
        internal bool Fake;
        internal List<AddonRef> Addons = new List<AddonRef>();
    }

    internal static class OnlinePresence
    {
        private const float Interval = 0.25f;
        private const float UnknownGrace = 3f;
        private const ulong FakeIdBase = 0x0110000100000000UL;

        private static CoreHost host;
        private static FieldInfo coordinatorField;
        private static FieldInfo lobbyIdField;
        private static float nextTick;
        private static ulong lobby;
        private static ulong localId;
        private static bool isHost;
        private static string presence;
        private static string presenceSet;
        private static List<AddonRef> localAddons = new List<AddonRef>();
        private static string addonsKey;
        private static readonly Dictionary<string, string> hashes = new Dictionary<string, string>();
        private static readonly Dictionary<ulong, string> names = new Dictionary<ulong, string>();
        private static readonly Dictionary<ulong, float> firstSeen = new Dictionary<ulong, float>();
        private static readonly Dictionary<ulong, string> announced = new Dictionary<ulong, string>();
        private static List<MemberInfo> members = new List<MemberInfo>();
        private static List<FakeMember> fakes = new List<FakeMember>();
        private static bool warned;
        private static float presenceSetAt = float.MinValue;
        private static int presenceSets;

        internal static ulong LobbyId
        {
            get { return lobby; }
        }

        internal static bool IsHost
        {
            get { return lobby != 0 && isHost; }
        }

        internal static List<MemberInfo> Members
        {
            get { return new List<MemberInfo>(members); }
        }

        internal static List<FakeMember> Fakes
        {
            get { return fakes; }
        }

        internal static ulong LocalId
        {
            get { return localId; }
        }

        internal static List<AddonRef> LocalAddons
        {
            get { return localAddons; }
        }

        internal static event Action AddonsChanged;

        internal static void Install(Harmony harmony, CoreHost coreHost)
        {
            host = coreHost;
            RefreshAddons();
            Type status = AccessTools.TypeByName("ConnectionStatus");
            coordinatorField = status == null ? null : AccessTools.Field(status, "m_iOnlineMultiplayerSessionCoordinator");
            Type steamCoordinator = AccessTools.TypeByName("Team17.Online.SteamOnlineMultiplayerSessionCoordinator");
            lobbyIdField = steamCoordinator == null ? null : AccessTools.Field(steamCoordinator, "m_lobbyId");
            if (coordinatorField == null || lobbyIdField == null || !Steam.Resolve(lobbyIdField.FieldType))
            {
                coordinatorField = null;
                host.Log.Warn("no Steam lobby access; Swofty presence is off");
            }
            fakes = FakeMembers.Parse(Environment.GetEnvironmentVariable(FakeMembers.Variable));
            if (fakes.Count > 0)
            {
                host.Log.Warn(FakeMembers.Variable + " is set: showing " + fakes.Count + " fake lobby member(s); debug only");
            }
            OnlineLog.Install(harmony, host);
            Chalkboard.Install(harmony, host);
            OnlineLevels.Install(harmony, host);
            LobbyMessages.Install(host);
            Publish();
        }

        internal static void Tick()
        {
            float now = Time.realtimeSinceStartup;
            if (now < nextTick)
            {
                return;
            }
            nextTick = now + Interval;
            try
            {
                RefreshAddons();
                Refresh(now);
            }
            catch (Exception e)
            {
                if (!warned)
                {
                    warned = true;
                    host.Log.Warn("lobby presence failed: " + Events.Describe(e));
                }
            }
            OnlineLog.Tick(coordinatorField == null ? null : coordinatorField.GetValue(null));
            OnlineLevels.Tick(now);
            LobbyMessages.Tick();
            Chalkboard.RefreshAll();
        }

        private static void RefreshAddons()
        {
            IList<AddonInfo> infos = Runtime.Addons;
            StringBuilder key = new StringBuilder();
            foreach (AddonInfo a in infos)
            {
                key.Append(a.Id).Append('@').Append(a.Version).Append(a.Loaded ? '+' : '-').Append(';');
            }
            if (key.ToString() == addonsKey)
            {
                return;
            }
            bool first = addonsKey == null;
            addonsKey = key.ToString();
            List<AddonRef> list = new List<AddonRef>();
            foreach (AddonInfo a in infos)
            {
                if (!a.Loaded)
                {
                    continue;
                }
                AddonRef r = new AddonRef();
                r.Id = a.Id;
                r.Version = a.Version;
                r.Name = a.Name;
                r.Sha = HashOf(a.Id, a.Version);
                list.Add(r);
            }
            localAddons = list;
            presence = Presence.Value(Runtime.CoreVersion, list);
            presenceSets = 0;
            if (!first)
            {
                host.Log.Info("loaded addons changed: " + list.Count + " loaded");
                Events.Raise(AddonsChanged, "OnlinePresence.AddonsChanged");
            }
        }

        private static string HashOf(string id, string version)
        {
            string dir = AddonDir(id);
            string cacheKey = id + "@" + version + "@" + dir;
            string sha;
            if (hashes.TryGetValue(cacheKey, out sha))
            {
                return sha;
            }
            try
            {
                sha = AddonHash.Of(dir);
            }
            catch (Exception e)
            {
                host.Log.Warn("could not hash the files of " + id + ": " + e.Message);
                sha = null;
            }
            hashes[cacheKey] = sha;
            return sha;
        }

        private static string AddonDir(string id)
        {
            Session s = host.Session;
            if (s == null)
            {
                return null;
            }
            foreach (SessionAddon a in s.Addons)
            {
                if (a.Id == id && !string.IsNullOrEmpty(a.Dir))
                {
                    return a.Dir;
                }
            }
            return string.IsNullOrEmpty(s.DataDir) ? null : System.IO.Path.Combine(System.IO.Path.Combine(s.DataDir, "addons"), id);
        }

        private static ulong CurrentLobby()
        {
            if (coordinatorField == null || lobbyIdField == null || !Steam.Ready)
            {
                return 0;
            }
            object coordinator = coordinatorField.GetValue(null);
            if (coordinator == null || !lobbyIdField.DeclaringType.IsInstanceOfType(coordinator))
            {
                return 0;
            }
            return Steam.Value(lobbyIdField.GetValue(coordinator));
        }

        private static void Refresh(float now)
        {
            ulong current = CurrentLobby();
            if (current != lobby)
            {
                if (current == 0)
                {
                    host.Log.Info("left the Steam lobby");
                }
                lobby = current;
                firstSeen.Clear();
                presenceSetAt = float.MinValue;
                presenceSets = 0;
                presenceSet = null;
                if (current != 0)
                {
                    localId = Steam.LocalId();
                    host.Log.Info("in Steam lobby " + current + (Steam.Owner(current) == localId ? " as host" : ""));
                }
            }
            List<MemberInfo> now2 = new List<MemberInfo>();
            if (lobby != 0)
            {
                if (presence != presenceSet || now - presenceSetAt > 5f && Steam.MemberData(lobby, localId, LevelShare.PresenceKey) != presence)
                {
                    presenceSet = presence;
                    Steam.SetMemberData(lobby, LevelShare.PresenceKey, presence);
                    presenceSetAt = now;
                    if (presenceSets++ < 3)
                    {
                        host.Log.Info("set lobby member data " + LevelShare.PresenceKey + " = " + presence);
                    }
                }
                ulong owner = Steam.Owner(lobby);
                isHost = owner == localId;
                foreach (ulong id in Steam.Members(lobby))
                {
                    MemberInfo m = new MemberInfo();
                    m.SteamId = id;
                    m.IsLocal = id == localId;
                    m.IsHost = id == owner;
                    m.Name = NameOf(id, m.IsLocal);
                    if (m.IsLocal)
                    {
                        m.Core = Runtime.CoreVersion;
                        m.Addons = localAddons;
                    }
                    else
                    {
                        PresenceInfo info = Presence.Parse(Steam.MemberData(lobby, id, LevelShare.PresenceKey));
                        m.Core = info.Core;
                        m.Addons = info.Addons;
                    }
                    m.Ack = m.IsLocal ? null : Steam.MemberData(lobby, id, LevelShare.AckKey);
                    float seen;
                    if (!firstSeen.TryGetValue(id, out seen))
                    {
                        seen = now;
                        firstSeen[id] = now;
                    }
                    m.Since = seen;
                    now2.Add(m);
                }
            }
            else
            {
                isHost = false;
            }
            for (int i = 0; i < fakes.Count; i++)
            {
                MemberInfo f = new MemberInfo();
                f.SteamId = FakeIdBase + (ulong)(i + 1);
                f.Name = fakes[i].Name;
                f.Core = fakes[i].OnSwofty ? Runtime.CoreVersion : null;
                f.Since = -UnknownGrace;
                f.Fake = true;
                f.Addons = fakes[i].OnSwofty && !fakes[i].NoAddons ? localAddons : new List<AddonRef>();
                now2.Add(f);
            }
            Announce(now2, now);
            members = now2;
            Publish();
        }

        private static void Announce(List<MemberInfo> now2, float now)
        {
            HashSet<ulong> here = new HashSet<ulong>();
            foreach (MemberInfo m in now2)
            {
                if (m.Fake)
                {
                    continue;
                }
                here.Add(m.SteamId);
                string state = m.IsLocal ? "local" : m.Core != null ? "swofty " + m.Core + " " + m.Addons.Count : now - m.Since < UnknownGrace ? "pending" : "vanilla";
                string was;
                bool known = announced.TryGetValue(m.SteamId, out was);
                if (known && was == state)
                {
                    continue;
                }
                announced[m.SteamId] = state;
                string who = (string.IsNullOrEmpty(m.Name) ? m.SteamId.ToString() : m.Name) + (m.IsHost ? " (host)" : "");
                if (!known)
                {
                    host.Log.Info("lobby: " + who + (m.IsLocal ? " (you)" : "") + " is in the lobby, " + now2.Count + " player(s)");
                }
                if (m.IsLocal || state == "pending")
                {
                    continue;
                }
                if (m.Core != null)
                {
                    host.Log.Info("lobby: " + who + " is on Swofty Launcher, core " + m.Core + ", " + m.Addons.Count + " addon(s): " + AddonList(m.Addons));
                }
                else
                {
                    host.Log.Info("lobby: " + who + " isn't on Swofty Launcher (no Swofty data after " + UnknownGrace + " s)");
                }
            }
            foreach (ulong id in new List<ulong>(announced.Keys))
            {
                if (here.Contains(id))
                {
                    continue;
                }
                announced.Remove(id);
                string name = NameOf(id, id == localId);
                host.Log.Info("lobby: " + (string.IsNullOrEmpty(name) ? id.ToString() : name) + " left");
            }
        }

        private static string AddonList(List<AddonRef> addons)
        {
            if (addons.Count == 0)
            {
                return "none";
            }
            StringBuilder sb = new StringBuilder();
            foreach (AddonRef a in addons)
            {
                if (sb.Length > 0)
                {
                    sb.Append(", ");
                }
                sb.Append(a.Id).Append(' ').Append(a.Version).Append(a.Sha == null ? string.Empty : " #" + a.Sha);
            }
            return sb.ToString();
        }

        private static void Publish()
        {
            List<LobbyMember> list = new List<LobbyMember>();
            foreach (MemberInfo m in members)
            {
                list.Add(new LobbyMember(m.SteamId, m.Name, m.IsLocal, m.IsHost, m.Core));
            }
            Lobby.Set(lobby != 0 || fakes.Count > 0, IsHost, list);
        }

        private static string NameOf(ulong id, bool local)
        {
            string name;
            if (names.TryGetValue(id, out name) && name.Length > 0)
            {
                return name;
            }
            name = Steam.Name(id, local);
            names[id] = name;
            return name;
        }

        internal static MemberInfo Find(ulong steamId)
        {
            foreach (MemberInfo m in members)
            {
                if (m.SteamId == steamId)
                {
                    return m;
                }
            }
            return null;
        }

        internal static SlotStatus StatusOf(MemberInfo m)
        {
            if (m == null)
            {
                return SlotStatus.Unknown;
            }
            if (m.IsLocal || m.Core != null)
            {
                return SlotStatus.OnSwofty;
            }
            return Time.realtimeSinceStartup - m.Since < UnknownGrace ? SlotStatus.Unknown : SlotStatus.NotOnSwofty;
        }

        internal static List<GateMember> GateMembers()
        {
            List<GateMember> list = new List<GateMember>();
            foreach (MemberInfo m in members)
            {
                if (m.Fake && lobby != 0)
                {
                    continue;
                }
                GateMember g = new GateMember();
                g.Name = string.IsNullOrEmpty(m.Name) ? "A player" : m.Name;
                g.IsLocal = m.IsLocal;
                g.OnSwofty = m.IsLocal || m.Core != null;
                g.Ack = m.Ack;
                list.Add(g);
            }
            return list;
        }

        internal static List<AddonPlayer> AddonPlayers()
        {
            List<AddonPlayer> list = new List<AddonPlayer>();
            foreach (MemberInfo m in members)
            {
                if (m.Fake && lobby != 0)
                {
                    continue;
                }
                AddonPlayer p = new AddonPlayer();
                p.Name = string.IsNullOrEmpty(m.Name) ? "A player" : m.Name;
                p.IsLocal = m.IsLocal;
                p.OnSwofty = m.IsLocal || m.Core != null;
                p.Addons = m.Addons;
                list.Add(p);
            }
            return list;
        }

        internal static MemberInfo FakeMember(int index)
        {
            return Find(FakeIdBase + (ulong)(index + 1));
        }

        internal static MemberInfo Host()
        {
            foreach (MemberInfo m in members)
            {
                if (m.IsHost)
                {
                    return m;
                }
            }
            return null;
        }

        internal static void SetAck(string value)
        {
            if (lobby == 0)
            {
                return;
            }
            if (Steam.MemberData(lobby, localId, LevelShare.AckKey) != (value ?? string.Empty))
            {
                Steam.SetMemberData(lobby, LevelShare.AckKey, value ?? string.Empty);
            }
        }
    }
}

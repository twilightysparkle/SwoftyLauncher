using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;

namespace Swofty.Overcooked2
{
    /// <summary>The online Steam lobby the game is in, and which of its members run Swofty Launcher.</summary>
    public static class Lobby
    {
        private static readonly object gate = new object();
        private static List<LobbyMember> members = new List<LobbyMember>();
        private static bool online;
        private static bool isHost;

        /// <summary>The game is in an online Steam lobby, as host or as a guest.</summary>
        public static bool Online
        {
            get
            {
                lock (gate)
                {
                    return online;
                }
            }
        }

        /// <summary>This machine hosts the lobby.</summary>
        public static bool IsHost
        {
            get
            {
                lock (gate)
                {
                    return isHost;
                }
            }
        }

        /// <summary>One entry per Steam account in the lobby, this machine included; empty when not online.</summary>
        public static IList<LobbyMember> Members
        {
            get
            {
                lock (gate)
                {
                    return new ReadOnlyCollection<LobbyMember>(new List<LobbyMember>(members));
                }
            }
        }

        /// <summary>Someone joined or left, a member's Swofty status changed, or the game went online or offline.</summary>
        public static event Action Changed;

        /// <summary>A message another Swofty player in the lobby sent with <see cref="Send"/>.</summary>
        public static event Action<LobbyMessage> Received;

        internal static Func<string, string, bool> SendBackend;

        /// <summary>Sends a small message (up to about 4 KB) to every other Swofty player in the lobby over Steam P2P.
        /// Prefix the kind with your addon id. False when not in an online lobby.</summary>
        public static bool Send(string kind, string data)
        {
            if (string.IsNullOrEmpty(kind) || kind.IndexOf('\n') >= 0)
            {
                throw new ArgumentException("kind must be one line, for example \"my.addon/emote\"", "kind");
            }
            Func<string, string, bool> backend = SendBackend;
            return backend != null && backend(kind, data ?? string.Empty);
        }

        internal static void RaiseReceived(LobbyMessage message)
        {
            Events.Raise(Received, message, "Lobby.Received");
        }

        internal static bool Set(bool nowOnline, bool nowHost, List<LobbyMember> nowMembers)
        {
            lock (gate)
            {
                if (online == nowOnline && isHost == nowHost && Same(members, nowMembers))
                {
                    return false;
                }
                online = nowOnline;
                isHost = nowHost;
                members = new List<LobbyMember>(nowMembers);
            }
            Events.Raise(Changed, "Lobby.Changed");
            return true;
        }

        internal static void RemoveHandlersOwnedBy(string owner)
        {
            Changed = Events.Without(Changed, owner);
            Received = Events.Without(Received, owner);
        }

        internal static void ResetForTests()
        {
            lock (gate)
            {
                members = new List<LobbyMember>();
                online = false;
                isHost = false;
            }
            Changed = null;
            Received = null;
            SendBackend = null;
        }

        private static bool Same(List<LobbyMember> a, List<LobbyMember> b)
        {
            if (a.Count != b.Count)
            {
                return false;
            }
            for (int i = 0; i < a.Count; i++)
            {
                if (!a[i].SameAs(b[i]))
                {
                    return false;
                }
            }
            return true;
        }
    }

    /// <summary>A Steam account in the lobby.</summary>
    public sealed class LobbyMember
    {
        internal LobbyMember(ulong steamId, string name, bool isLocal, bool isHost, string coreVersion)
        {
            SteamId = steamId;
            Name = name ?? string.Empty;
            IsLocal = isLocal;
            IsHost = isHost;
            CoreVersion = string.IsNullOrEmpty(coreVersion) ? null : coreVersion;
        }

        public ulong SteamId { get; private set; }

        /// <summary>The Steam persona name.</summary>
        public string Name { get; private set; }

        /// <summary>This machine.</summary>
        public bool IsLocal { get; private set; }

        public bool IsHost { get; private set; }

        /// <summary>The member runs the game through Swofty Launcher.</summary>
        public bool OnSwofty
        {
            get { return CoreVersion != null; }
        }

        /// <summary>The member's Swofty Core version, or null when not on Swofty Launcher.</summary>
        public string CoreVersion { get; private set; }

        internal bool SameAs(LobbyMember other)
        {
            return other != null && SteamId == other.SteamId && Name == other.Name && IsLocal == other.IsLocal && IsHost == other.IsHost && CoreVersion == other.CoreVersion;
        }
    }

    /// <summary>A message from another Swofty player in the lobby.</summary>
    public sealed class LobbyMessage
    {
        internal LobbyMessage(string kind, string data, ulong fromSteamId, string fromName)
        {
            Kind = kind;
            Data = data ?? string.Empty;
            FromSteamId = fromSteamId;
            FromName = fromName ?? string.Empty;
        }

        public string Kind { get; private set; }

        public string Data { get; private set; }

        public ulong FromSteamId { get; private set; }

        public string FromName { get; private set; }
    }
}

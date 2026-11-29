using System;
using System.Globalization;
using System.Text;

namespace Swofty.Overcooked2.Core
{
    internal static class LobbyMessages
    {
        private const int MaxPerTick = 32;

        private static CoreHost host;
        private static bool warned;

        internal static void Install(CoreHost coreHost)
        {
            host = coreHost;
            Lobby.SendBackend = Send;
        }

        internal static bool Send(string kind, string data)
        {
            ulong lobby = OnlinePresence.LobbyId;
            if (lobby == 0 || !Steam.CanSendPackets)
            {
                return false;
            }
            LobbyPacket packet = new LobbyPacket();
            packet.Kind = kind;
            packet.Data = data;
            packet.From = OnlinePresence.LocalId;
            byte[] bytes = packet.Encode();
            if (OnlinePresence.IsHost)
            {
                Relay(bytes, 0);
                return true;
            }
            MemberInfo owner = OnlinePresence.Host();
            return owner != null && Steam.SendPacket(owner.SteamId, bytes, LobbyPacket.Channel);
        }

        internal static void Tick()
        {
            ulong lobby = OnlinePresence.LobbyId;
            if (lobby == 0 || !Steam.CanSendPackets)
            {
                return;
            }
            try
            {
                for (int i = 0; i < MaxPerTick; i++)
                {
                    ulong from;
                    byte[] data = Steam.ReadPacket(LobbyPacket.Channel, out from);
                    if (data == null)
                    {
                        return;
                    }
                    Handle(data, from);
                }
            }
            catch (Exception e)
            {
                if (!warned)
                {
                    warned = true;
                    host.Log.Warn("lobby messages failed: " + Events.Describe(e));
                }
            }
        }

        private static void Handle(byte[] data, ulong from)
        {
            LobbyPacket packet = LobbyPacket.Decode(data);
            MemberInfo sender = OnlinePresence.Find(from);
            if (packet == null || sender == null)
            {
                return;
            }
            if (OnlinePresence.IsHost)
            {
                if (packet.From != from)
                {
                    return;
                }
                Relay(data, from);
            }
            else if (!sender.IsHost || packet.From == OnlinePresence.LocalId)
            {
                return;
            }
            MemberInfo origin = OnlinePresence.Find(packet.From);
            Lobby.RaiseReceived(new LobbyMessage(packet.Kind, packet.Data, packet.From, origin == null ? string.Empty : origin.Name));
        }

        private static void Relay(byte[] bytes, ulong except)
        {
            foreach (MemberInfo m in OnlinePresence.Members)
            {
                if (m.IsLocal || m.Fake || m.Core == null || m.SteamId == except)
                {
                    continue;
                }
                Steam.SendPacket(m.SteamId, bytes, LobbyPacket.Channel);
            }
        }
    }

    internal sealed class LobbyPacket
    {
        internal const int Version = 1;
        internal const int Channel = 6;
        internal const int MaxBytes = 4096;
        private const string Magic = "SWOFTYEV";

        internal string Kind;
        internal ulong From;
        internal string Data;

        internal byte[] Encode()
        {
            if (string.IsNullOrEmpty(Kind) || Kind.IndexOf('\n') >= 0)
            {
                throw new ArgumentException("a lobby message needs a one-line kind");
            }
            byte[] bytes = Encoding.UTF8.GetBytes(Magic + Version.ToString(CultureInfo.InvariantCulture) + "\n" + Kind + "\n" + From.ToString(CultureInfo.InvariantCulture) + "\n" + (Data ?? string.Empty));
            if (bytes.Length > MaxBytes)
            {
                throw new ArgumentException("a lobby message is at most " + MaxBytes + " bytes");
            }
            return bytes;
        }

        internal static LobbyPacket Decode(byte[] data)
        {
            if (data == null || data.Length > MaxBytes)
            {
                return null;
            }
            string text;
            try
            {
                text = new UTF8Encoding(false, true).GetString(data);
            }
            catch (ArgumentException)
            {
                return null;
            }
            string[] parts = text.Split(new[] { '\n' }, 4);
            ulong from;
            if (parts.Length != 4 || parts[0] != Magic + Version.ToString(CultureInfo.InvariantCulture) || parts[1].Length == 0
                || !ulong.TryParse(parts[2], NumberStyles.None, CultureInfo.InvariantCulture, out from))
            {
                return null;
            }
            LobbyPacket m = new LobbyPacket();
            m.Kind = parts[1];
            m.From = from;
            m.Data = parts[3];
            return m;
        }
    }
}

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;

namespace Swofty.Overcooked2.Core
{
    internal interface ILobbyData
    {
        string Get(string key);

        bool Set(string key, string value);
    }

    internal enum SharedLevelState
    {
        None,
        Incomplete,
        Remote,
        Ready,
    }

    internal sealed class SharedLevel
    {
        internal SharedLevelState State;
        internal string Json;
        internal string Sha;
    }

    internal static class LevelShare
    {
        internal const string PresenceKey = "swofty";
        internal const string AckKey = "swofty.ack";
        internal const string LevelKey = "swofty.level";
        internal const string ShaKey = "swofty.level.sha";
        internal const string BlockedKey = "swofty.level.blocked";
        internal const int MaxInlineBytes = 4000;
        internal const int MaxLevelBytes = 1000 * 1000;

        internal static string Sha256(string json)
        {
            using (SHA256 sha = SHA256.Create())
            {
                byte[] hash = sha.ComputeHash(Encoding.UTF8.GetBytes(json));
                StringBuilder sb = new StringBuilder(hash.Length * 2);
                foreach (byte b in hash)
                {
                    sb.Append(b.ToString("x2", CultureInfo.InvariantCulture));
                }
                return sb.ToString();
            }
        }

        internal static bool Fits(string json)
        {
            return Encoding.UTF8.GetByteCount(json) <= MaxInlineBytes;
        }

        internal static string Publish(ILobbyData lobby, string json)
        {
            if (string.IsNullOrEmpty(json))
            {
                throw new ArgumentException("no level JSON to publish");
            }
            int bytes = Encoding.UTF8.GetByteCount(json);
            if (bytes > MaxLevelBytes)
            {
                throw new InvalidOperationException("the level is " + bytes + " bytes, too big to send");
            }
            string sha = Sha256(json);
            Require(lobby, LevelKey, bytes <= MaxInlineBytes ? json : string.Empty);
            Require(lobby, ShaKey, sha);
            return sha;
        }

        private static void Require(ILobbyData lobby, string key, string value)
        {
            if (!lobby.Set(key, value))
            {
                throw new InvalidOperationException("Steam refused the lobby value " + key);
            }
        }

        internal static void Clear(ILobbyData lobby)
        {
            lobby.Set(LevelKey, string.Empty);
            lobby.Set(ShaKey, string.Empty);
        }

        internal static SharedLevel Read(ILobbyData lobby)
        {
            SharedLevel level = new SharedLevel();
            string sha = lobby.Get(ShaKey) ?? string.Empty;
            string json = lobby.Get(LevelKey);
            if (sha.Length == 0)
            {
                level.State = string.IsNullOrEmpty(json) ? SharedLevelState.None : SharedLevelState.Incomplete;
                return level;
            }
            if (string.IsNullOrEmpty(json))
            {
                level.State = SharedLevelState.Remote;
                level.Sha = sha.ToLowerInvariant();
                return level;
            }
            string actual = Sha256(json);
            if (!string.Equals(sha, actual, StringComparison.OrdinalIgnoreCase))
            {
                level.State = SharedLevelState.Incomplete;
                return level;
            }
            level.State = SharedLevelState.Ready;
            level.Json = json;
            level.Sha = actual;
            return level;
        }

        internal static string AckReady(string sha)
        {
            return sha ?? string.Empty;
        }

        internal static string AckFailed(string sha, string reason)
        {
            return "!" + sha + " " + OneLine(reason);
        }

        internal static bool IsAckFor(string ack, string sha, out string failure)
        {
            failure = null;
            if (string.IsNullOrEmpty(ack))
            {
                return string.IsNullOrEmpty(sha);
            }
            if (ack[0] == '!')
            {
                int space = ack.IndexOf(' ');
                string acked = space < 0 ? ack.Substring(1) : ack.Substring(1, space - 1);
                if (!string.Equals(acked, sha, StringComparison.OrdinalIgnoreCase))
                {
                    return false;
                }
                failure = space < 0 ? "unknown error" : ack.Substring(space + 1);
                return true;
            }
            return string.Equals(ack, sha ?? string.Empty, StringComparison.OrdinalIgnoreCase);
        }

        internal static string OneLine(string text)
        {
            if (string.IsNullOrEmpty(text))
            {
                return "unknown error";
            }
            string line = text.Replace('\r', ' ').Replace('\n', ' ').Trim();
            return line.Length > 200 ? line.Substring(0, 200) : line;
        }
    }

    internal sealed class LevelReceiver<T> where T : class
    {
        private readonly Func<string, T> parse;

        internal LevelReceiver(Func<string, T> parse)
        {
            this.parse = parse;
        }

        internal string Sha { get; private set; }

        internal T Level { get; private set; }

        internal LevelEnvelope Envelope { get; private set; }

        internal string Error { get; private set; }

        internal void Reset()
        {
            Sha = null;
            Level = null;
            Envelope = null;
            Error = null;
            Waiting = null;
        }

        internal string Waiting { get; private set; }

        internal bool Update(ILobbyData lobby, Func<string, string> fetch, out string ack)
        {
            ack = null;
            SharedLevel shared = LevelShare.Read(lobby);
            if (shared.State == SharedLevelState.Incomplete)
            {
                return false;
            }
            if (shared.State == SharedLevelState.None)
            {
                bool changed = Sha != null || Waiting != null;
                Reset();
                ack = string.Empty;
                return changed;
            }
            if (shared.Sha == Sha)
            {
                return false;
            }
            string json = shared.State == SharedLevelState.Ready ? shared.Json : fetch == null ? null : fetch(shared.Sha);
            if (json == null)
            {
                if (Waiting == shared.Sha)
                {
                    return false;
                }
                Reset();
                Waiting = shared.Sha;
                return true;
            }
            Reset();
            Sha = shared.Sha;
            try
            {
                Envelope = LevelEnvelope.Parse(json);
                Level = parse(json);
                if (Level == null)
                {
                    throw new FormatException("the level could not be read");
                }
                ack = LevelShare.AckReady(Sha);
            }
            catch (Exception e)
            {
                Level = null;
                Error = e.Message;
                ack = LevelShare.AckFailed(Sha, e.Message);
            }
            return true;
        }

        internal T LevelFor(string scene)
        {
            return Level != null && Envelope != null && !string.IsNullOrEmpty(scene) && Envelope.Scene == scene ? Level : null;
        }
    }

    internal static class LevelPacket
    {
        internal const int Channel = 5;
        private const string Magic = "SWOFTYLV1\n";

        internal static byte[] Encode(string sha, string json)
        {
            return Encoding.UTF8.GetBytes(Magic + sha + "\n" + json);
        }

        internal static bool Decode(byte[] data, out string sha, out string json)
        {
            sha = null;
            json = null;
            if (data == null || data.Length < Magic.Length)
            {
                return false;
            }
            string text;
            try
            {
                text = new UTF8Encoding(false, true).GetString(data);
            }
            catch (ArgumentException)
            {
                return false;
            }
            int newline = text.StartsWith(Magic, StringComparison.Ordinal) ? text.IndexOf('\n', Magic.Length) : -1;
            if (newline < 0)
            {
                return false;
            }
            string claimed = text.Substring(Magic.Length, newline - Magic.Length);
            string body = text.Substring(newline + 1);
            if (!string.Equals(claimed, LevelShare.Sha256(body), StringComparison.OrdinalIgnoreCase))
            {
                return false;
            }
            sha = claimed.ToLowerInvariant();
            json = body;
            return true;
        }
    }

    internal sealed class PacketStore
    {
        private const int Keep = 2;
        private readonly List<KeyValuePair<string, string>> levels = new List<KeyValuePair<string, string>>();

        internal void Add(string sha, string json)
        {
            levels.RemoveAll(kv => kv.Key == sha);
            levels.Add(new KeyValuePair<string, string>(sha, json));
            while (levels.Count > Keep)
            {
                levels.RemoveAt(0);
            }
        }

        internal string Get(string sha)
        {
            foreach (KeyValuePair<string, string> kv in levels)
            {
                if (kv.Key == sha)
                {
                    return kv.Value;
                }
            }
            return null;
        }

        internal void Clear()
        {
            levels.Clear();
        }
    }

    internal sealed class LevelEnvelope
    {
        internal string Id;
        internal string Name;
        internal string Scene;
        internal int Version;
        internal List<AddonRef> Addons = new List<AddonRef>();

        internal static LevelEnvelope Parse(string json)
        {
            Dictionary<string, object> obj;
            try
            {
                obj = Json.Parse(json) as Dictionary<string, object>;
            }
            catch (JsonException e)
            {
                throw new FormatException("the level is not JSON: " + e.Message);
            }
            if (obj == null)
            {
                throw new FormatException("the level is not a JSON object");
            }
            LevelEnvelope env = new LevelEnvelope();
            env.Id = Text(obj, "id");
            env.Name = Text(obj, "name") ?? env.Id;
            object version;
            if (obj.TryGetValue("version", out version) && version is double)
            {
                env.Version = (int)(double)version;
            }
            object b;
            Dictionary<string, object> baseObj = obj.TryGetValue("base", out b) ? b as Dictionary<string, object> : null;
            env.Scene = baseObj == null ? null : Text(baseObj, "scene");
            env.Addons = AddonCheck.ParseList(obj, "addons");
            if (string.IsNullOrEmpty(env.Id))
            {
                throw new FormatException("the level has no id");
            }
            if (string.IsNullOrEmpty(env.Scene))
            {
                throw new FormatException("the level has no base scene");
            }
            return env;
        }

        private static string Text(Dictionary<string, object> obj, string key)
        {
            object v;
            return obj.TryGetValue(key, out v) ? v as string : null;
        }
    }

    internal enum GateState
    {
        Ready,
        Waiting,
        Failed,
    }

    internal sealed class GateMember
    {
        internal string Name;
        internal bool IsLocal;
        internal bool OnSwofty;
        internal string Ack;
    }

    internal sealed class GateResult
    {
        internal GateState State;
        internal string Reason;
        internal List<string> Waiting = new List<string>();
    }

    internal static class LevelGate
    {
        internal static GateResult Check(IList<GateMember> members, string sha)
        {
            GateResult result = new GateResult();
            result.State = GateState.Ready;
            foreach (GateMember m in members)
            {
                if (m.IsLocal || !m.OnSwofty)
                {
                    continue;
                }
                string failure;
                if (!LevelShare.IsAckFor(m.Ack, sha, out failure))
                {
                    result.Waiting.Add(m.Name);
                    if (result.State == GateState.Ready)
                    {
                        result.State = GateState.Waiting;
                    }
                }
                else if (failure != null)
                {
                    result.State = GateState.Failed;
                    result.Reason = m.Name + " can't load this level: " + failure;
                    return result;
                }
            }
            return result;
        }

        internal static int NotOnSwofty(IList<GateMember> members)
        {
            int n = 0;
            foreach (GateMember m in members)
            {
                if (!m.IsLocal && !m.OnSwofty)
                {
                    n++;
                }
            }
            return n;
        }

        internal static string RefusalForMissing(int notOnSwofty)
        {
            if (notOnSwofty == 1)
            {
                return "One player isn't on Swofty Launcher";
            }
            return Number(notOnSwofty) + " players aren't on Swofty Launcher";
        }

        private static string Number(int n)
        {
            string[] words = { "No", "One", "Two", "Three", "Four" };
            return n >= 0 && n < words.Length ? words[n] : n.ToString(CultureInfo.InvariantCulture);
        }
    }

    internal sealed class FakeMember
    {
        internal string Name;
        internal bool OnSwofty;
        internal bool NoAddons;
    }

    internal static class FakeMembers
    {
        internal const string Variable = "SWOFTY_OC2_FAKE_MEMBERS";

        internal static List<FakeMember> Parse(string value)
        {
            List<FakeMember> list = new List<FakeMember>();
            if (string.IsNullOrEmpty(value))
            {
                return list;
            }
            foreach (string raw in value.Split(','))
            {
                string entry = raw.Trim();
                if (entry.Length == 0 || list.Count >= 3)
                {
                    continue;
                }
                int colon = entry.LastIndexOf(':');
                FakeMember m = new FakeMember();
                m.Name = colon < 0 ? entry : entry.Substring(0, colon).Trim();
                string state = colon < 0 ? "none" : entry.Substring(colon + 1).Trim().ToLowerInvariant();
                m.NoAddons = state == "missing";
                m.OnSwofty = m.NoAddons || state == "swofty" || state == "on" || state == "yes";
                if (m.Name.Length == 0)
                {
                    m.Name = "Player " + (list.Count + 2).ToString(CultureInfo.InvariantCulture);
                }
                list.Add(m);
            }
            return list;
        }
    }
}

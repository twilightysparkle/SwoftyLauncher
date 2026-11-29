using System;
using System.Collections.Generic;
using System.Text;

namespace Swofty.Overcooked2
{
    /// <summary>
    /// Things a gimmick can't work out from the round clock alone (a chef shooed the rat, the rat got the plate),
    /// decided once by the host and seen the same on every machine. Offline this machine is the host. Online the host's
    /// decisions go to every Swofty player in the lobby and go again every second, so a guest whose kitchen loads late
    /// still gets them all. Guests <see cref="Ask"/> the host, and only the host's word counts.
    /// </summary>
    public sealed class Decisions : IDisposable
    {
        private const float ResendEvery = 1f;
        private const int MaxMessage = 3500;

        private readonly Dictionary<string, string> decided = new Dictionary<string, string>(StringComparer.Ordinal);
        private readonly List<string> order = new List<string>();
        private readonly Action<LobbyMessage> onReceived;
        private string epoch;
        private float sinceResend;
        private bool disposed;

        /// <summary>
        /// A set of decisions sent as Lobby messages of this kind: prefix it with your addon id, and make one per level
        /// (a level restart makes a new set, and guests drop the old one when the host's new one reaches them).
        /// </summary>
        public Decisions(string kind)
        {
            if (string.IsNullOrEmpty(kind) || kind.IndexOf('\n') >= 0 || kind.IndexOf('\t') >= 0)
            {
                throw new ArgumentException("kind must be one line, for example \"my.addon/rat\"", "kind");
            }
            Kind = kind;
            epoch = NewEpoch();
            onReceived = OnReceived;
            Lobby.Received += onReceived;
        }

        /// <summary>The Lobby message kind.</summary>
        public string Kind { get; private set; }

        /// <summary>This machine decides: offline, or the host of the online lobby.</summary>
        public bool IsHost
        {
            get { return !Lobby.Online || Lobby.IsHost; }
        }

        /// <summary>
        /// Raised on every machine once for each key, with its value: on the host when it decides, on a guest when the
        /// host's decision reaches it. Handlers run on the game's main thread.
        /// </summary>
        public event Action<string, string> Decided;

        /// <summary>
        /// Raised on the host for each <see cref="Ask"/>, the host's own included, with the key, the value asked for and
        /// the Steam id of the machine that asked (0 for this one). Decide it or ignore it.
        /// </summary>
        public event Action<string, string, ulong> Asked;

        /// <summary>How many keys are decided.</summary>
        public int Count
        {
            get { return order.Count; }
        }

        /// <summary>The decision for a key, once there is one.</summary>
        public bool TryGet(string key, out string value)
        {
            return decided.TryGetValue(key ?? string.Empty, out value);
        }

        /// <summary>
        /// The host decides a key: the first decision stands, and it goes to every machine. False on a guest, and when
        /// the key is already decided.
        /// </summary>
        public bool Decide(string key, string value)
        {
            Check(key, value);
            if (disposed || !IsHost || decided.ContainsKey(key))
            {
                return false;
            }
            Record(key, value);
            Send(new[] { key });
            return true;
        }

        /// <summary>
        /// Asks the host to decide a key. On the host it raises <see cref="Asked"/> at once; on a guest it goes to the
        /// host, which raises it there. Nothing changes until the host decides.
        /// </summary>
        public void Ask(string key, string value)
        {
            Check(key, value);
            if (disposed)
            {
                return;
            }
            if (IsHost)
            {
                Events.Raise(Asked, key, value, 0UL, "Decisions.Asked");
                return;
            }
            Lobby.Send(Kind, "a\t" + key + "\t" + value);
        }

        /// <summary>Call every frame: the host sends its decisions again every second.</summary>
        public void Tick(float deltaSeconds)
        {
            if (disposed || !IsHost || !Lobby.Online || order.Count == 0)
            {
                return;
            }
            sinceResend += deltaSeconds;
            if (sinceResend >= ResendEvery)
            {
                sinceResend = 0f;
                Send(order);
            }
        }

        public void Dispose()
        {
            if (!disposed)
            {
                disposed = true;
                Lobby.Received -= onReceived;
            }
        }

        internal string Epoch
        {
            get { return epoch; }
        }

        private void Record(string key, string value)
        {
            decided[key] = value;
            order.Add(key);
            Events.Raise(Decided, key, value, "Decisions.Decided");
        }

        private void Send(IList<string> keys)
        {
            StringBuilder sb = new StringBuilder();
            foreach (string key in keys)
            {
                string line = "d\t" + epoch + "\t" + key + "\t" + decided[key];
                if (sb.Length > 0 && sb.Length + line.Length + 1 > MaxMessage)
                {
                    Lobby.Send(Kind, sb.ToString());
                    sb.Length = 0;
                }
                if (sb.Length > 0)
                {
                    sb.Append('\n');
                }
                sb.Append(line);
            }
            if (sb.Length > 0)
            {
                Lobby.Send(Kind, sb.ToString());
            }
        }

        private void OnReceived(LobbyMessage message)
        {
            if (disposed || message == null || message.Kind != Kind)
            {
                return;
            }
            foreach (string line in message.Data.Split('\n'))
            {
                string[] f = line.Split('\t');
                if (f.Length == 3 && f[0] == "a" && IsHost)
                {
                    Events.Raise(Asked, f[1], f[2], message.FromSteamId, "Decisions.Asked");
                }
                else if (f.Length == 4 && f[0] == "d" && !IsHost && FromHost(message.FromSteamId))
                {
                    Take(f[1], f[2], f[3]);
                }
            }
        }

        private void Take(string from, string key, string value)
        {
            if (from.Length == 0 || key.Length == 0)
            {
                return;
            }
            if (from != epoch)
            {
                epoch = from;
                decided.Clear();
                order.Clear();
            }
            if (!decided.ContainsKey(key))
            {
                Record(key, value);
            }
        }

        private static bool FromHost(ulong steamId)
        {
            foreach (LobbyMember m in Lobby.Members)
            {
                if (m.IsHost)
                {
                    return m.SteamId == steamId;
                }
            }
            return false;
        }

        private static void Check(string key, string value)
        {
            if (string.IsNullOrEmpty(key) || Bad(key) || value == null || Bad(value))
            {
                throw new ArgumentException("a decision's key and value are one line without tabs, and the key isn't empty");
            }
        }

        private static bool Bad(string s)
        {
            return s.IndexOf('\n') >= 0 || s.IndexOf('\t') >= 0 || s.IndexOf('\r') >= 0;
        }

        private static string NewEpoch()
        {
            return Guid.NewGuid().ToString("N").Substring(0, 12);
        }
    }
}

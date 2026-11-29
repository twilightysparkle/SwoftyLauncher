using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;

namespace Swofty.Overcooked2.Core
{
    internal sealed class AddonRef
    {
        internal string Id;
        internal string Version;
        internal string Sha;
        internal string Name;

        internal string Label
        {
            get { return (string.IsNullOrEmpty(Name) ? Id : Name) + " " + Version; }
        }
    }

    internal sealed class PresenceInfo
    {
        internal string Core;
        internal List<AddonRef> Addons = new List<AddonRef>();
    }

    internal static class Presence
    {
        internal static string Value(string coreVersion, IList<AddonRef> addons)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append("{\"core\":").Append(Json.Quote(coreVersion ?? "unknown")).Append(",\"addons\":[");
            for (int i = 0; i < addons.Count; i++)
            {
                AddonRef a = addons[i];
                if (i > 0)
                {
                    sb.Append(',');
                }
                sb.Append("{\"id\":").Append(Json.Quote(a.Id)).Append(",\"version\":").Append(Json.Quote(a.Version ?? string.Empty));
                sb.Append(",\"sha\":").Append(Json.Quote(a.Sha ?? string.Empty)).Append('}');
            }
            return sb.Append("]}").ToString();
        }

        internal static PresenceInfo Parse(string value)
        {
            PresenceInfo info = new PresenceInfo();
            if (string.IsNullOrEmpty(value))
            {
                return info;
            }
            info.Core = "unknown";
            Dictionary<string, object> obj;
            try
            {
                obj = Json.Parse(value) as Dictionary<string, object>;
            }
            catch (JsonException)
            {
                return info;
            }
            if (obj == null)
            {
                return info;
            }
            object core;
            if (obj.TryGetValue("core", out core) && core is string && ((string)core).Length > 0)
            {
                info.Core = (string)core;
            }
            info.Addons = AddonCheck.ParseList(obj, "addons");
            return info;
        }
    }

    internal static class AddonHash
    {
        internal const int Length = 16;

        internal static string Of(string dir)
        {
            if (string.IsNullOrEmpty(dir) || !Directory.Exists(dir))
            {
                return null;
            }
            List<string> files = new List<string>();
            Collect(dir, string.Empty, files);
            files.Sort(StringComparer.Ordinal);
            using (SHA256 all = SHA256.Create())
            using (SHA256 one = SHA256.Create())
            {
                StringBuilder manifest = new StringBuilder();
                foreach (string rel in files)
                {
                    byte[] hash = one.ComputeHash(File.ReadAllBytes(Path.Combine(dir, rel.Replace('/', Path.DirectorySeparatorChar))));
                    manifest.Append(rel).Append('\0').Append(Hex(hash, hash.Length)).Append('\n');
                }
                byte[] total = all.ComputeHash(Encoding.UTF8.GetBytes(manifest.ToString()));
                return Hex(total, Length / 2);
            }
        }

        private static void Collect(string root, string rel, List<string> files)
        {
            string here = rel.Length == 0 ? root : Path.Combine(root, rel.Replace('/', Path.DirectorySeparatorChar));
            foreach (string f in Directory.GetFiles(here))
            {
                string name = Path.GetFileName(f);
                if (!name.StartsWith(".", StringComparison.Ordinal))
                {
                    files.Add(rel.Length == 0 ? name : rel + "/" + name);
                }
            }
            foreach (string d in Directory.GetDirectories(here))
            {
                string name = Path.GetFileName(d);
                if (!name.StartsWith(".", StringComparison.Ordinal))
                {
                    Collect(root, rel.Length == 0 ? name : rel + "/" + name, files);
                }
            }
        }

        private static string Hex(byte[] bytes, int count)
        {
            StringBuilder sb = new StringBuilder(count * 2);
            for (int i = 0; i < count; i++)
            {
                sb.Append(bytes[i].ToString("x2", CultureInfo.InvariantCulture));
            }
            return sb.ToString();
        }
    }

    internal sealed class AddonGap
    {
        internal AddonRef Needed;
        internal string HasVersion;
        internal bool DifferentCopy;

        internal string Text
        {
            get
            {
                if (DifferentCopy)
                {
                    return Needed.Label + " (a different copy)";
                }
                return HasVersion == null ? Needed.Label : Needed.Label + " (has " + HasVersion + ")";
            }
        }
    }

    internal sealed class AddonPlayer
    {
        internal string Name;
        internal bool IsLocal;
        internal bool OnSwofty;
        internal List<AddonRef> Addons = new List<AddonRef>();
    }

    internal sealed class PlayerGaps
    {
        internal string Player;
        internal List<AddonGap> Gaps;

        internal string Line
        {
            get
            {
                List<string> parts = new List<string>();
                foreach (AddonGap g in Gaps)
                {
                    parts.Add(g.Text);
                }
                return Player + ": " + string.Join(", ", parts.ToArray());
            }
        }
    }

    internal sealed class AddonVerdict
    {
        internal List<string> NotOnSwofty = new List<string>();
        internal List<PlayerGaps> Missing = new List<PlayerGaps>();

        internal bool Ok
        {
            get { return NotOnSwofty.Count == 0 && Missing.Count == 0; }
        }

        internal string Reason
        {
            get
            {
                if (NotOnSwofty.Count > 0)
                {
                    return AddonCheck.Names(NotOnSwofty) + (NotOnSwofty.Count == 1 ? " isn't" : " aren't") + " on Swofty Launcher, and this level needs addons";
                }
                if (Missing.Count == 0)
                {
                    return null;
                }
                List<string> lines = new List<string>();
                foreach (PlayerGaps p in Missing)
                {
                    lines.Add(p.Line);
                }
                return "Missing addons: " + string.Join("; ", lines.ToArray());
            }
        }

        internal string Dialog
        {
            get
            {
                if (NotOnSwofty.Count > 0)
                {
                    return Reason + ".";
                }
                StringBuilder sb = new StringBuilder();
                foreach (PlayerGaps p in Missing)
                {
                    sb.Append(p.Line).Append('\n');
                }
                sb.Append("\nThey can get them from Discover in Swofty Launcher, or from the level's description.");
                return sb.ToString();
            }
        }
    }

    internal static class AddonCheck
    {
        internal const string MissingTitle = "Missing addons";
        internal const string RefusedTitle = "Can't start";

        internal static List<AddonRef> ParseList(Dictionary<string, object> obj, string key)
        {
            List<AddonRef> list = new List<AddonRef>();
            object raw;
            if (!obj.TryGetValue(key, out raw) || !(raw is List<object>))
            {
                return list;
            }
            foreach (object item in (List<object>)raw)
            {
                Dictionary<string, object> a = item as Dictionary<string, object>;
                string id = a == null ? null : Text(a, "id");
                if (string.IsNullOrEmpty(id))
                {
                    continue;
                }
                AddonRef r = new AddonRef();
                r.Id = id;
                r.Version = Text(a, "version") ?? string.Empty;
                r.Sha = Text(a, "sha");
                r.Name = Text(a, "name");
                list.Add(r);
            }
            return list;
        }

        internal static List<AddonRef> Required(IList<AddonRef> levelAddons, IList<AddonRef> hostLoaded)
        {
            List<AddonRef> list = new List<AddonRef>();
            foreach (AddonRef wanted in levelAddons)
            {
                AddonRef host = Find(hostLoaded, wanted.Id);
                AddonRef r = new AddonRef();
                r.Id = wanted.Id;
                r.Name = string.IsNullOrEmpty(wanted.Name) ? host == null ? null : host.Name : wanted.Name;
                r.Version = host == null ? wanted.Version : host.Version;
                r.Sha = host == null ? null : host.Sha;
                list.Add(r);
            }
            return list;
        }

        internal static List<AddonGap> Missing(IList<AddonRef> required, IList<AddonRef> has)
        {
            List<AddonGap> gaps = new List<AddonGap>();
            foreach (AddonRef need in required)
            {
                AddonRef mine = Find(has, need.Id);
                if (mine != null && mine.Version == need.Version)
                {
                    if (string.IsNullOrEmpty(need.Sha) || string.IsNullOrEmpty(mine.Sha) || string.Equals(need.Sha, mine.Sha, StringComparison.OrdinalIgnoreCase))
                    {
                        continue;
                    }
                }
                AddonGap g = new AddonGap();
                g.Needed = need;
                g.HasVersion = mine == null || mine.Version == need.Version ? null : mine.Version;
                g.DifferentCopy = mine != null && mine.Version == need.Version;
                gaps.Add(g);
            }
            return gaps;
        }

        internal static AddonVerdict Check(IList<AddonRef> required, IList<AddonPlayer> players)
        {
            AddonVerdict v = new AddonVerdict();
            if (required.Count == 0)
            {
                return v;
            }
            foreach (AddonPlayer p in players)
            {
                if (p.IsLocal)
                {
                    continue;
                }
                if (!p.OnSwofty)
                {
                    v.NotOnSwofty.Add(p.Name);
                    continue;
                }
                List<AddonGap> gaps = Missing(required, p.Addons);
                if (gaps.Count > 0)
                {
                    PlayerGaps pg = new PlayerGaps();
                    pg.Player = p.Name;
                    pg.Gaps = gaps;
                    v.Missing.Add(pg);
                }
            }
            return v;
        }

        internal static string GuestDialog(string hostName, string levelName, IList<AddonGap> gaps)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append(string.IsNullOrEmpty(hostName) ? "The host" : hostName).Append(" wants to play ").Append(string.IsNullOrEmpty(levelName) ? "a custom level" : levelName).Append(". You need:\n");
            foreach (AddonGap g in gaps)
            {
                sb.Append(g.Text).Append('\n');
            }
            sb.Append("\nGet them from Discover in Swofty Launcher, or from the level's description.");
            return sb.ToString();
        }

        internal static string GuestAck(string waiting, string sha, bool parsed, string error, IList<AddonGap> gaps)
        {
            if (waiting != null)
            {
                return null;
            }
            if (sha == null)
            {
                return string.Empty;
            }
            if (gaps.Count > 0)
            {
                List<string> names = new List<string>();
                foreach (AddonGap g in gaps)
                {
                    names.Add(g.Text);
                }
                return LevelShare.AckFailed(sha, "missing " + string.Join(", ", names.ToArray()));
            }
            return parsed ? LevelShare.AckReady(sha) : LevelShare.AckFailed(sha, error);
        }

        internal static string BlockedValue(int attempt, string levelId)
        {
            return attempt.ToString(CultureInfo.InvariantCulture) + " " + levelId;
        }

        internal static string BlockedLevel(string value)
        {
            int space = string.IsNullOrEmpty(value) ? -1 : value.IndexOf(' ');
            return space < 0 ? null : value.Substring(space + 1);
        }

        internal static string NeedAddons(string levelId, IList<AddonGap> gaps)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append("{\"event\": \"need_addons\", \"for\": \"lobby\", \"level\": ").Append(Json.Quote(levelId ?? string.Empty)).Append(", \"addons\": [");
            for (int i = 0; i < gaps.Count; i++)
            {
                if (i > 0)
                {
                    sb.Append(", ");
                }
                sb.Append("{\"id\": ").Append(Json.Quote(gaps[i].Needed.Id)).Append(", \"version\": ").Append(Json.Quote(gaps[i].Needed.Version)).Append('}');
            }
            return sb.Append("]}").ToString();
        }

        internal static string Names(IList<string> names)
        {
            if (names.Count == 1)
            {
                return names[0];
            }
            List<string> head = new List<string>(names);
            string last = head[head.Count - 1];
            head.RemoveAt(head.Count - 1);
            return string.Join(", ", head.ToArray()) + " and " + last;
        }

        internal static string Signature(IList<AddonRef> addons)
        {
            StringBuilder sb = new StringBuilder();
            foreach (AddonRef a in addons)
            {
                sb.Append(a.Id).Append('@').Append(a.Version).Append('#').Append(a.Sha).Append(';');
            }
            return sb.ToString();
        }

        private static AddonRef Find(IList<AddonRef> list, string id)
        {
            if (list == null)
            {
                return null;
            }
            foreach (AddonRef a in list)
            {
                if (a.Id == id)
                {
                    return a;
                }
            }
            return null;
        }

        private static string Text(Dictionary<string, object> obj, string key)
        {
            object v;
            return obj.TryGetValue(key, out v) ? v as string : null;
        }
    }
}

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace Swofty.Overcooked2.Core
{
    internal sealed class MissingAddon
    {
        public readonly LevelAddon Wanted;
        public readonly string Loaded;

        public MissingAddon(LevelAddon wanted, string loaded)
        {
            Wanted = wanted;
            Loaded = loaded;
        }

        public string Describe()
        {
            string name = string.IsNullOrEmpty(Wanted.Name) ? Wanted.Id : Wanted.Name;
            return Loaded == null ? name + " " + Wanted.Version : name + " " + Wanted.Version + " (you have " + Loaded + ")";
        }
    }

    internal static class LevelAddons
    {
        public static List<MissingAddon> Missing(LevelFile level, IEnumerable<AddonInfo> loaded)
        {
            Dictionary<string, string> have = new Dictionary<string, string>();
            if (loaded != null)
            {
                foreach (AddonInfo a in loaded)
                {
                    if (a != null && a.Loaded && a.Id != null)
                    {
                        have[a.Id] = a.Version;
                    }
                }
            }
            List<MissingAddon> missing = new List<MissingAddon>();
            foreach (LevelAddon want in level.Addons)
            {
                string version;
                if (!have.TryGetValue(want.Id, out version))
                {
                    missing.Add(new MissingAddon(want, null));
                }
                else if (!Satisfies(version, want.Version))
                {
                    missing.Add(new MissingAddon(want, version));
                }
            }
            return missing;
        }

        public static bool Satisfies(string have, string want)
        {
            int[] h = Parse(have);
            int[] w = Parse(want);
            if (h == null || w == null)
            {
                return string.Equals(have, want, StringComparison.Ordinal);
            }
            if (h[0] != w[0])
            {
                return false;
            }
            for (int i = 1; i < 3; i++)
            {
                if (h[i] != w[i])
                {
                    return h[i] > w[i];
                }
            }
            return true;
        }

        public static string Reason(LevelFile level, List<MissingAddon> missing)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append('"').Append(level.Name).Append("\" needs ");
            sb.Append(missing.Count == 1 ? "an addon you don't have: " : missing.Count + " addons you don't have: ");
            for (int i = 0; i < missing.Count; i++)
            {
                if (i > 0)
                {
                    sb.Append(", ");
                }
                sb.Append(missing[i].Describe());
            }
            sb.Append(". Get ").Append(missing.Count == 1 ? "it" : "them").Append(" from Discover in Swofty Launcher, or see the level's description.");
            return sb.ToString();
        }

        public static string NeedAddons(string forWhat, string levelId, List<MissingAddon> missing)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append("{\"event\": \"need_addons\", \"for\": ").Append(Json.Quote(forWhat));
            sb.Append(", \"level\": ").Append(Json.Quote(levelId ?? string.Empty)).Append(", \"addons\": [");
            for (int i = 0; i < missing.Count; i++)
            {
                if (i > 0)
                {
                    sb.Append(", ");
                }
                LevelAddon a = missing[i].Wanted;
                sb.Append("{\"id\": ").Append(Json.Quote(a.Id)).Append(", \"version\": ").Append(Json.Quote(a.Version));
                sb.Append(", \"name\": ").Append(Json.Quote(string.IsNullOrEmpty(a.Name) ? a.Id : a.Name)).Append('}');
            }
            sb.Append("]}");
            return sb.ToString();
        }

        private static int[] Parse(string version)
        {
            if (string.IsNullOrEmpty(version))
            {
                return null;
            }
            string core = version;
            int cut = core.IndexOfAny(new[] { '-', '+' });
            if (cut >= 0)
            {
                core = core.Substring(0, cut);
            }
            string[] parts = core.Split('.');
            if (parts.Length == 0 || parts.Length > 3)
            {
                return null;
            }
            int[] n = new int[3];
            for (int i = 0; i < parts.Length; i++)
            {
                if (!int.TryParse(parts[i], NumberStyles.None, CultureInfo.InvariantCulture, out n[i]))
                {
                    return null;
                }
            }
            return n;
        }
    }
}

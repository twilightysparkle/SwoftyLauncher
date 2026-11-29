using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;

namespace Swofty.Overcooked2.Core
{
    internal static class LevelStore
    {
        public const string LevelJsonName = "level.json";
        public const string ThumbnailName = "thumbnail.png";

        public static LevelFile Load(string dir)
        {
            if (string.IsNullOrEmpty(dir))
            {
                throw new FormatException("no level folder given");
            }
            string path = Path.Combine(dir, LevelJsonName);
            if (!File.Exists(path))
            {
                throw new FormatException("no level.json in " + dir);
            }
            if (new FileInfo(path).Length > LevelFile.MaxJsonBytes)
            {
                throw new FormatException("level.json is larger than 512 KB");
            }
            LevelFile level = LevelJson.Parse(File.ReadAllText(path, Encoding.UTF8));
            level.Dir = Path.GetFullPath(dir);
            return level;
        }

        public static string MineDir(string levelsDir)
        {
            return Path.Combine(levelsDir, "mine");
        }

        public static bool IsMine(string levelsDir, string dir)
        {
            if (string.IsNullOrEmpty(levelsDir) || string.IsNullOrEmpty(dir))
            {
                return false;
            }
            string mine = Path.GetFullPath(MineDir(levelsDir)).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
            return Path.GetFullPath(dir).StartsWith(mine, HostPaths.Comparison);
        }

        public static string Save(string levelsDir, LevelFile level, byte[] thumbnail, Random random)
        {
            if (string.IsNullOrEmpty(levelsDir))
            {
                throw new InvalidOperationException("the session has no levels_dir");
            }
            if (!LevelFile.IsId(level.Id) || (level.Dir != null && !IsMine(levelsDir, level.Dir)))
            {
                level.Id = FreshId(levelsDir, random);
                level.Version = 0;
            }
            string dir = Path.Combine(MineDir(levelsDir), level.Id);
            Directory.CreateDirectory(dir);
            int previous = PreviousVersion(dir);
            level.Version = Math.Max(level.Version, previous) + 1;
            level.PrepareSave();
            string json = LevelJson.Write(level);
            LevelJson.Parse(json);
            WriteAtomic(Path.Combine(dir, LevelJsonName), Encoding.UTF8.GetBytes(json));
            if (thumbnail != null && thumbnail.Length > 0)
            {
                if (thumbnail.Length > LevelFile.MaxThumbnailBytes)
                {
                    throw new InvalidOperationException("the thumbnail is larger than 2 MB");
                }
                WriteAtomic(Path.Combine(dir, ThumbnailName), thumbnail);
            }
            level.Dir = Path.GetFullPath(dir);
            return level.Dir;
        }

        private static string FreshId(string levelsDir, Random random)
        {
            for (int i = 0; i < 100; i++)
            {
                string id = LevelFile.NewId(random);
                if (!Directory.Exists(Path.Combine(MineDir(levelsDir), id)))
                {
                    return id;
                }
            }
            throw new InvalidOperationException("could not find a free level id");
        }

        private static int PreviousVersion(string dir)
        {
            string path = Path.Combine(dir, LevelJsonName);
            if (!File.Exists(path))
            {
                return 0;
            }
            try
            {
                Dictionary<string, object> obj = Json.Parse(File.ReadAllText(path, Encoding.UTF8)) as Dictionary<string, object>;
                object v;
                if (obj != null && obj.TryGetValue("version", out v) && v is double)
                {
                    return (int)(double)v;
                }
            }
            catch (JsonException)
            {
            }
            return 0;
        }

        public static void WriteAtomic(string path, byte[] bytes)
        {
            AtomicFile.Write(path, bytes);
        }
    }

    internal sealed class LevelCommand
    {
        public string File;
        public string Cmd;
        public string Dir;
        public List<string> Dirs;
    }

    internal sealed class LevelInbox
    {
        private readonly string inbox;
        private readonly string outbox;
        private readonly HashSet<string> undeleted = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        private int outCount;

        public LevelInbox(string inbox, string outbox)
        {
            this.inbox = inbox;
            this.outbox = outbox;
        }

        public string InboxDir
        {
            get { return inbox; }
        }

        public string OutboxDir
        {
            get { return outbox; }
        }

        public List<LevelCommand> Take(List<string> errors)
        {
            List<LevelCommand> commands = new List<LevelCommand>();
            if (string.IsNullOrEmpty(inbox) || !Directory.Exists(inbox))
            {
                return commands;
            }
            string[] files = Directory.GetFiles(inbox, "*.json");
            Array.Sort(files, StringComparer.Ordinal);
            foreach (string file in files)
            {
                string name = Path.GetFileName(file);
                if (undeleted.Contains(name))
                {
                    if (TryDelete(file))
                    {
                        undeleted.Remove(name);
                    }
                    continue;
                }
                try
                {
                    string text = System.IO.File.ReadAllText(file, Encoding.UTF8);
                    Dictionary<string, object> obj = Json.Parse(text) as Dictionary<string, object>;
                    object cmd;
                    object dir;
                    if (obj == null || !obj.TryGetValue("cmd", out cmd) || !(cmd is string))
                    {
                        errors.Add(name + ": no \"cmd\"");
                    }
                    else
                    {
                        LevelCommand c = new LevelCommand();
                        c.File = name;
                        c.Cmd = (string)cmd;
                        c.Dir = obj.TryGetValue("dir", out dir) ? dir as string : null;
                        c.Dirs = Strings(obj, "dirs");
                        commands.Add(c);
                    }
                }
                catch (Exception e)
                {
                    errors.Add(name + ": " + e.Message);
                }
                string why;
                if (!TryDelete(file, out why))
                {
                    undeleted.Add(name);
                    errors.Add(name + ": could not delete, so it is not handled again: " + why);
                }
            }
            return commands;
        }

        private static bool TryDelete(string file)
        {
            string why;
            return TryDelete(file, out why);
        }

        private static bool TryDelete(string file, out string why)
        {
            try
            {
                System.IO.File.Delete(file);
                why = null;
                return true;
            }
            catch (Exception e)
            {
                why = e.Message;
                return false;
            }
        }

        private static List<string> Strings(Dictionary<string, object> obj, string key)
        {
            object value;
            List<object> list = obj.TryGetValue(key, out value) ? value as List<object> : null;
            if (list == null)
            {
                return null;
            }
            List<string> strings = new List<string>();
            foreach (object o in list)
            {
                string s = o as string;
                if (!string.IsNullOrEmpty(s))
                {
                    strings.Add(s);
                }
            }
            return strings;
        }

        public string Send(string json)
        {
            if (string.IsNullOrEmpty(outbox))
            {
                return null;
            }
            Directory.CreateDirectory(outbox);
            long ms = (long)(DateTime.UtcNow - new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc)).TotalMilliseconds;
            outCount++;
            string path = Path.Combine(outbox, ms.ToString(CultureInfo.InvariantCulture) + "-" + outCount.ToString(CultureInfo.InvariantCulture) + ".json");
            LevelStore.WriteAtomic(path, Encoding.UTF8.GetBytes(json + "\n"));
            return path;
        }

        public static string LevelSaved(string dir, string id, int version)
        {
            return "{\"event\": \"level_saved\", \"dir\": " + Json.Quote(dir) + ", \"id\": " + Json.Quote(id) + ", \"version\": " + version.ToString(CultureInfo.InvariantCulture) + "}";
        }

        public static string LevelStarted(string id, bool online, int players, int swoftyPlayers)
        {
            return "{\"event\": \"level_started\", \"id\": " + Json.Quote(id) + ", \"online\": " + (online ? "true" : "false") + ", \"players\": "
                + players.ToString(CultureInfo.InvariantCulture) + ", \"swofty_players\": " + swoftyPlayers.ToString(CultureInfo.InvariantCulture) + "}";
        }

        public static string LevelRefused(string id, string reason)
        {
            return "{\"event\": \"level_refused\", \"id\": " + Json.Quote(id) + ", \"reason\": " + Json.Quote(reason) + "}";
        }
    }
}

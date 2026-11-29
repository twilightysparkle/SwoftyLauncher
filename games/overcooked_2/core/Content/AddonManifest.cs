using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

namespace Swofty.Overcooked2.Core
{
    internal static class AddonManifest
    {
        internal const string FileName = "swofty.json";
        internal const string GameId = "overcooked_2";

        internal static SessionAddon Read(string dir)
        {
            SessionAddon a = new SessionAddon();
            a.Dir = dir;
            a.Id = string.IsNullOrEmpty(dir) ? "?" : Path.GetFileName(dir.TrimEnd('/', '\\'));
            a.Name = a.Id;
            a.Version = "0.0.0";
            if (string.IsNullOrEmpty(dir) || !Path.IsPathRooted(dir))
            {
                a.Error = "the addon folder must be an absolute path";
                return a;
            }
            string path = Path.Combine(dir, FileName);
            if (!File.Exists(path))
            {
                a.Error = Directory.Exists(dir) ? "the addon folder " + dir + " has no " + FileName : "the addon folder " + dir + " does not exist";
                return a;
            }
            try
            {
                Parse(File.ReadAllText(path, Encoding.UTF8), a);
            }
            catch (Exception e)
            {
                a.Error = FileName + ": " + e.Message;
            }
            return a;
        }

        internal static void Parse(string json, SessionAddon a)
        {
            Dictionary<string, object> obj = Json.Parse(json) as Dictionary<string, object>;
            if (obj == null)
            {
                throw new FormatException("not a JSON object");
            }
            string id = Str(obj, "id");
            if (string.IsNullOrEmpty(id))
            {
                throw new FormatException("no \"id\"");
            }
            a.Id = id;
            a.Name = Str(obj, "name") ?? id;
            a.Version = Str(obj, "version") ?? "0.0.0";
            object lc;
            a.LevelContent = obj.TryGetValue("level_content", out lc) && lc is bool && (bool)lc;
            object compat;
            if (obj.TryGetValue("compat", out compat) && compat is Dictionary<string, object>)
            {
                string game = Str((Dictionary<string, object>)compat, "game");
                if (game != null && game != GameId)
                {
                    throw new FormatException("the addon is for " + game + ", not " + GameId);
                }
            }
            object list;
            if (obj.TryGetValue("assemblies", out list) && list != null)
            {
                List<object> items = list as List<object>;
                if (items == null)
                {
                    throw new FormatException("\"assemblies\" is not an array");
                }
                foreach (object item in items)
                {
                    string rel = item as string;
                    if (string.IsNullOrEmpty(rel))
                    {
                        throw new FormatException("\"assemblies\" has an entry that is not a path");
                    }
                    a.Assemblies.Add(rel);
                }
            }
        }

        private static string Str(Dictionary<string, object> obj, string key)
        {
            object v;
            if (!obj.TryGetValue(key, out v) || v == null)
            {
                return null;
            }
            string s = v as string;
            if (s == null)
            {
                throw new FormatException("\"" + key + "\" is not a string");
            }
            return s;
        }
    }
}

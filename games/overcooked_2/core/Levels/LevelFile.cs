using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using Swofty.Overcooked2.Content;

namespace Swofty.Overcooked2.Core
{
    internal sealed class LevelBase
    {
        public string Scene;
        public string Title;
    }

    internal sealed class LevelPlayers
    {
        public int Min = 1;
        public int Max = 4;
    }

    internal sealed class LevelCell
    {
        public int X;
        public int Z;

        public LevelCell(int x, int z)
        {
            X = x;
            Z = z;
        }

        public override string ToString()
        {
            return X.ToString(CultureInfo.InvariantCulture) + "," + Z.ToString(CultureInfo.InvariantCulture);
        }
    }

    internal sealed class LevelRemoval
    {
        public const string All = "all";
        public const string Item = "item";

        public int X;
        public int Z;
        public string Layer = All;
    }

    internal sealed class LevelPlacement
    {
        public string Kind;
        public int X;
        public int Z;
        public int Rot;
        public string Item;

        public LevelPlacement Clone()
        {
            return (LevelPlacement)MemberwiseClone();
        }
    }

    internal sealed class LevelRecipe
    {
        public string Order;
        public string Recipe;
        public float Weight = 1f;
        public int Score;

        public string Key
        {
            get { return Recipe ?? Order; }
        }
    }

    internal sealed class LevelAddon
    {
        public string Id;
        public string Version;
        public string Name;

        public LevelAddon Clone()
        {
            return (LevelAddon)MemberwiseClone();
        }

        public override string ToString()
        {
            return (string.IsNullOrEmpty(Name) ? Id : Name) + " " + Version;
        }
    }

    internal sealed class LevelInstructions
    {
        public string Set;
        public string Title;
        public string Label;
        public readonly List<InstructionsPage> Pages = new List<InstructionsPage>();

        public bool IsSet
        {
            get { return Set != null; }
        }

        public static LevelInstructions OfSet(string id)
        {
            LevelInstructions i = new LevelInstructions();
            i.Set = id;
            return i;
        }

        public LevelInstructions Clone()
        {
            LevelInstructions c = new LevelInstructions();
            c.Set = Set;
            c.Title = Title;
            c.Label = Label;
            c.Pages.AddRange(Pages);
            return c;
        }
    }

    internal sealed class LevelLayout
    {
        public readonly List<LevelRemoval> Remove = new List<LevelRemoval>();
        public readonly List<LevelPlacement> Place = new List<LevelPlacement>();
        public readonly List<LevelRecipe> Recipes = new List<LevelRecipe>();
        public readonly List<RecipeSpec> CustomRecipes = new List<RecipeSpec>();
        public readonly List<LevelCell> Chefs = new List<LevelCell>();
        public string Movement;

        public RecipeSpec FindCustom(string id)
        {
            return CustomRecipes.Find(r => r.Id == id);
        }
    }

    internal sealed class LevelFile
    {
        public const int SupportedSchema = 2;
        public const int MaxAddons = 16;
        public const string CoreV1 = ">=0.2.0";
        public const string CoreV2 = ">=0.3.0";
        public const string CoreV3 = ">=0.4.0";
        public const string GameId = "overcooked_2";
        public const int MaxJsonBytes = 512 * 1024;
        public const int MaxThumbnailBytes = 2 * 1024 * 1024;
        public const int GridLimit = 40;
        public const int MaxPlacements = 600;
        public const int MinTimeLimit = 30;
        public const int MaxTimeLimit = 1800;

        public int Schema = SupportedSchema;
        public string Game = GameId;
        public string Id;
        public string Name;
        public string Description = string.Empty;
        public string Author = string.Empty;
        public int Version = 1;
        public LevelBase Base = new LevelBase();
        public LevelPlayers Players = new LevelPlayers();
        public int TimeLimit = 180;
        public string Core = CoreV1;
        public readonly List<LevelAddon> Addons = new List<LevelAddon>();
        public LevelInstructions Instructions;
        public LevelLayout Layout = new LevelLayout();
        public string Dir;

        public static bool IsId(string id)
        {
            if (id == null || id.Length != 12)
            {
                return false;
            }
            foreach (char c in id)
            {
                if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f')))
                {
                    return false;
                }
            }
            return true;
        }

        public static string NewId(Random random)
        {
            StringBuilder sb = new StringBuilder(12);
            for (int i = 0; i < 12; i++)
            {
                sb.Append("0123456789abcdef"[random.Next(16)]);
            }
            return sb.ToString();
        }

        public LevelFile Copy()
        {
            return LevelJson.Parse(LevelJson.Write(this));
        }

        public bool UsesContent
        {
            get { return Addons.Count > 0 || Layout.CustomRecipes.Count > 0 || !string.IsNullOrEmpty(Layout.Movement); }
        }

        public void PrepareSave()
        {
            Schema = SupportedSchema;
            Core = Instructions != null ? CoreV3 : UsesContent ? CoreV2 : CoreV1;
        }

        public LevelAddon FindAddon(string id)
        {
            return Addons.Find(a => a.Id == id);
        }

        public static string AddonOf(string contentId)
        {
            if (contentId == null)
            {
                return null;
            }
            int slash = contentId.IndexOf('/');
            return slash <= 0 ? null : contentId.Substring(0, slash);
        }
    }

    internal static class LevelJson
    {
        public static LevelFile Parse(string json)
        {
            if (json == null)
            {
                throw new FormatException("the level has no JSON");
            }
            if (Encoding.UTF8.GetByteCount(json) > LevelFile.MaxJsonBytes)
            {
                throw new FormatException("level.json is larger than 512 KB");
            }
            object root;
            try
            {
                root = Json.Parse(json);
            }
            catch (JsonException e)
            {
                throw new FormatException("level.json is not JSON: " + e.Message);
            }
            Dictionary<string, object> obj = root as Dictionary<string, object>;
            if (obj == null)
            {
                throw new FormatException("level.json is not a JSON object");
            }
            LevelFile level = new LevelFile();
            level.Schema = Int(obj, "schema", -1);
            if (level.Schema < 1)
            {
                throw new FormatException("level.json has no schema number");
            }
            if (level.Schema > LevelFile.SupportedSchema)
            {
                throw new FormatException("level schema " + level.Schema + " needs a newer Swofty Core");
            }
            level.Game = Str(obj, "game", null);
            if (level.Game != LevelFile.GameId)
            {
                throw new FormatException("the level is for " + (level.Game ?? "no game") + ", not overcooked_2");
            }
            level.Id = Str(obj, "id", null);
            if (!LevelFile.IsId(level.Id))
            {
                throw new FormatException("the level id must be 12 lowercase hex characters");
            }
            level.Name = Str(obj, "name", null);
            if (string.IsNullOrEmpty(level.Name) || level.Name.Trim().Length == 0)
            {
                throw new FormatException("the level has no name");
            }
            level.Description = Str(obj, "description", string.Empty);
            level.Author = Str(obj, "author", string.Empty);
            level.Version = Int(obj, "version", 1);
            if (level.Version < 1)
            {
                throw new FormatException("the level version must be 1 or more");
            }
            Dictionary<string, object> b = Obj(obj, "base", true);
            level.Base.Scene = Str(b, "scene", null);
            if (string.IsNullOrEmpty(level.Base.Scene))
            {
                throw new FormatException("the level has no base scene");
            }
            level.Base.Title = Str(b, "title", level.Base.Scene);
            Dictionary<string, object> p = Obj(obj, "players", false);
            if (p != null)
            {
                level.Players.Min = Int(p, "min", 1);
                level.Players.Max = Int(p, "max", 4);
            }
            if (level.Players.Min < 1 || level.Players.Max > 4 || level.Players.Min > level.Players.Max)
            {
                throw new FormatException("players must be between 1 and 4 with min <= max");
            }
            level.TimeLimit = Int(obj, "time_limit", 180);
            if (level.TimeLimit < LevelFile.MinTimeLimit || level.TimeLimit > LevelFile.MaxTimeLimit)
            {
                throw new FormatException("time_limit must be between " + LevelFile.MinTimeLimit + " and " + LevelFile.MaxTimeLimit + " seconds");
            }
            level.Core = Str(obj, "core", LevelFile.CoreV1);
            List<object> addons = TopArr(obj, "addons");
            for (int i = 0; i < addons.Count; i++)
            {
                Dictionary<string, object> a = Item(addons, i, "addons");
                LevelAddon addon = new LevelAddon();
                addon.Id = Str(a, "id", null);
                addon.Version = Str(a, "version", null);
                addon.Name = Str(a, "name", null);
                level.Addons.Add(addon);
            }
            level.Instructions = ReadInstructions(obj);
            Dictionary<string, object> layout = Obj(obj, "layout", false);
            if (layout != null)
            {
                ReadLayout(layout, level.Layout);
            }
            LevelPlan.Validate(level);
            return level;
        }

        private static LevelInstructions ReadInstructions(Dictionary<string, object> obj)
        {
            object v;
            if (!obj.TryGetValue("instructions", out v) || v == null)
            {
                return null;
            }
            string id = v as string;
            if (id != null)
            {
                return LevelInstructions.OfSet(id);
            }
            Dictionary<string, object> d = v as Dictionary<string, object>;
            if (d == null)
            {
                throw new FormatException("\"instructions\" is not an instructions id or an object with pages");
            }
            LevelInstructions instructions = new LevelInstructions();
            instructions.Title = Str(d, "title", null);
            instructions.Label = Str(d, "label", null);
            object pagesValue;
            List<object> pages = d.TryGetValue("pages", out pagesValue) ? pagesValue as List<object> : null;
            if (pages == null)
            {
                throw new FormatException("instructions has no pages array");
            }
            for (int i = 0; i < pages.Count; i++)
            {
                Dictionary<string, object> page = Item(pages, i, "instructions.pages");
                if (page.ContainsKey("image"))
                {
                    throw new FormatException("instructions.pages[" + i + "] has an image; a level's own pages are text, and an addon's instructions have pictures");
                }
                instructions.Pages.Add(new InstructionsPage(Str(page, "text", null), null, Str(page, "title", null)));
            }
            return instructions;
        }

        private static void WriteInstructions(PrettyJson w, LevelInstructions instructions)
        {
            if (instructions.IsSet)
            {
                w.Field("instructions", instructions.Set);
                return;
            }
            w.Name("instructions");
            w.BeginObject();
            if (!string.IsNullOrEmpty(instructions.Title))
            {
                w.Field("title", instructions.Title);
            }
            if (!string.IsNullOrEmpty(instructions.Label))
            {
                w.Field("label", instructions.Label);
            }
            w.Name("pages");
            w.BeginArray();
            foreach (InstructionsPage page in instructions.Pages)
            {
                w.BeginObject(true);
                if (!string.IsNullOrEmpty(page.Title))
                {
                    w.Field("title", page.Title);
                }
                w.Field("text", page.Text ?? string.Empty);
                w.EndObject();
            }
            w.EndArray();
            w.EndObject();
        }

        private static void ReadLayout(Dictionary<string, object> obj, LevelLayout layout)
        {
            List<object> remove = Arr(obj, "remove");
            for (int i = 0; i < remove.Count; i++)
            {
                Dictionary<string, object> r = Item(remove, i, "remove");
                LevelRemoval removal = new LevelRemoval();
                removal.X = Int(r, "x", int.MinValue);
                removal.Z = Int(r, "z", int.MinValue);
                removal.Layer = Str(r, "layer", LevelRemoval.All);
                Cell(removal.X, removal.Z, "remove[" + i + "]");
                if (removal.Layer != LevelRemoval.All && removal.Layer != LevelRemoval.Item)
                {
                    throw new FormatException("remove[" + i + "] has an unknown layer " + removal.Layer);
                }
                layout.Remove.Add(removal);
            }
            List<object> place = Arr(obj, "place");
            for (int i = 0; i < place.Count; i++)
            {
                Dictionary<string, object> r = Item(place, i, "place");
                LevelPlacement placement = new LevelPlacement();
                placement.Kind = Str(r, "kind", null);
                placement.X = Int(r, "x", int.MinValue);
                placement.Z = Int(r, "z", int.MinValue);
                placement.Rot = Int(r, "rot", 0);
                placement.Item = Str(r, "item", null);
                layout.Place.Add(placement);
            }
            List<object> specs = Arr(obj, "custom_recipes");
            for (int i = 0; i < specs.Count; i++)
            {
                layout.CustomRecipes.Add(ReadSpec(Item(specs, i, "custom_recipes"), "custom_recipes[" + i + "]"));
            }
            layout.Movement = Str(obj, "movement", null);
            List<object> recipes = Arr(obj, "recipes");
            for (int i = 0; i < recipes.Count; i++)
            {
                Dictionary<string, object> r = Item(recipes, i, "recipes");
                LevelRecipe recipe = new LevelRecipe();
                recipe.Order = Str(r, "order", null);
                recipe.Recipe = Str(r, "recipe", null);
                if (string.IsNullOrEmpty(recipe.Order) == string.IsNullOrEmpty(recipe.Recipe))
                {
                    throw new FormatException("recipes[" + i + "] needs either an order or a recipe");
                }
                recipe.Weight = (float)Num(r, "weight", 1.0);
                recipe.Score = Int(r, "score", 0);
                if (recipe.Weight <= 0f || recipe.Score < 0)
                {
                    throw new FormatException("recipes[" + i + "] needs a weight above 0 and a score of 0 or more");
                }
                layout.Recipes.Add(recipe);
            }
            List<object> chefs = Arr(obj, "chefs");
            for (int i = 0; i < chefs.Count; i++)
            {
                Dictionary<string, object> r = Item(chefs, i, "chefs");
                LevelCell cell = new LevelCell(Int(r, "x", int.MinValue), Int(r, "z", int.MinValue));
                Cell(cell.X, cell.Z, "chefs[" + i + "]");
                layout.Chefs.Add(cell);
            }
        }

        internal static RecipeSpec ReadSpec(Dictionary<string, object> r, string where)
        {
            RecipeSpec spec = new RecipeSpec();
            spec.Id = Str(r, "id", null);
            spec.Name = Str(r, "name", null);
            spec.Container = Str(r, "container", RecipeSpec.DefaultContainer);
            spec.Score = Int(r, "score", 20);
            spec.Time = Int(r, "time", 60);
            object partsValue;
            List<object> parts = r.TryGetValue("parts", out partsValue) ? partsValue as List<object> : null;
            if (parts == null)
            {
                throw new FormatException(where + " has no parts array");
            }
            for (int i = 0; i < parts.Count; i++)
            {
                Dictionary<string, object> p = Item(parts, i, where + ".parts");
                spec.Parts.Add(new RecipePart(Str(p, "ingredient", null), Str(p, "prep", null)));
            }
            return spec;
        }

        internal static void WriteSpec(PrettyJson w, RecipeSpec spec)
        {
            w.BeginObject();
            w.Field("id", spec.Id);
            w.Field("name", spec.Name ?? spec.Id);
            w.Field("container", spec.Container ?? RecipeSpec.DefaultContainer);
            w.Name("parts");
            w.BeginArray();
            foreach (RecipePart p in spec.Parts)
            {
                w.BeginObject(true);
                w.Field("ingredient", p.Ingredient);
                if (!string.IsNullOrEmpty(p.Prep))
                {
                    w.Field("prep", p.Prep);
                }
                w.EndObject();
            }
            w.EndArray();
            w.Field("score", spec.Score);
            w.Field("time", spec.Time);
            w.EndObject();
        }

        private static void Cell(int x, int z, string where)
        {
            if (x == int.MinValue || z == int.MinValue)
            {
                throw new FormatException(where + " needs whole numbers x and z");
            }
            if (Math.Abs(x) > LevelFile.GridLimit || Math.Abs(z) > LevelFile.GridLimit)
            {
                throw new FormatException(where + " is outside the kitchen grid (|x|, |z| <= " + LevelFile.GridLimit + ")");
            }
        }

        public static string Write(LevelFile level)
        {
            PrettyJson w = new PrettyJson();
            w.BeginObject();
            w.Field("schema", level.Schema);
            w.Field("game", level.Game);
            w.Field("id", level.Id);
            w.Field("name", level.Name);
            w.Field("description", level.Description ?? string.Empty);
            w.Field("author", level.Author ?? string.Empty);
            w.Field("version", level.Version);
            w.Name("base");
            w.BeginObject();
            w.Field("scene", level.Base.Scene);
            w.Field("title", level.Base.Title ?? level.Base.Scene);
            w.EndObject();
            w.Name("players");
            w.BeginObject(true);
            w.Field("min", level.Players.Min);
            w.Field("max", level.Players.Max);
            w.EndObject();
            w.Field("time_limit", level.TimeLimit);
            w.Field("core", level.Core ?? LevelFile.CoreV1);
            if (level.Schema >= 2)
            {
                w.Name("addons");
                w.BeginArray();
                foreach (LevelAddon a in level.Addons)
                {
                    w.BeginObject(true);
                    w.Field("id", a.Id);
                    w.Field("version", a.Version);
                    w.Field("name", string.IsNullOrEmpty(a.Name) ? a.Id : a.Name);
                    w.EndObject();
                }
                w.EndArray();
            }
            if (level.Instructions != null)
            {
                WriteInstructions(w, level.Instructions);
            }
            w.Name("layout");
            w.BeginObject();
            w.Name("remove");
            w.BeginArray();
            foreach (LevelRemoval r in level.Layout.Remove)
            {
                w.BeginObject(true);
                w.Field("x", r.X);
                w.Field("z", r.Z);
                if (r.Layer != LevelRemoval.All)
                {
                    w.Field("layer", r.Layer);
                }
                w.EndObject();
            }
            w.EndArray();
            w.Name("place");
            w.BeginArray();
            foreach (LevelPlacement p in level.Layout.Place)
            {
                w.BeginObject(true);
                w.Field("kind", p.Kind);
                w.Field("x", p.X);
                w.Field("z", p.Z);
                w.Field("rot", p.Rot);
                if (!string.IsNullOrEmpty(p.Item))
                {
                    w.Field("item", p.Item);
                }
                w.EndObject();
            }
            w.EndArray();
            if (level.Layout.CustomRecipes.Count > 0)
            {
                w.Name("custom_recipes");
                w.BeginArray();
                foreach (RecipeSpec spec in level.Layout.CustomRecipes)
                {
                    WriteSpec(w, spec);
                }
                w.EndArray();
            }
            if (!string.IsNullOrEmpty(level.Layout.Movement))
            {
                w.Field("movement", level.Layout.Movement);
            }
            w.Name("recipes");
            w.BeginArray();
            foreach (LevelRecipe r in level.Layout.Recipes)
            {
                w.BeginObject(true);
                if (r.Recipe != null)
                {
                    w.Field("recipe", r.Recipe);
                }
                else
                {
                    w.Field("order", r.Order);
                }
                w.Field("weight", r.Weight);
                if (r.Score > 0)
                {
                    w.Field("score", r.Score);
                }
                w.EndObject();
            }
            w.EndArray();
            w.Name("chefs");
            w.BeginArray();
            foreach (LevelCell c in level.Layout.Chefs)
            {
                w.BeginObject(true);
                w.Field("x", c.X);
                w.Field("z", c.Z);
                w.EndObject();
            }
            w.EndArray();
            w.EndObject();
            w.EndObject();
            return w.ToString();
        }

        private static Dictionary<string, object> Obj(Dictionary<string, object> obj, string key, bool required)
        {
            object v;
            if (!obj.TryGetValue(key, out v) || v == null)
            {
                if (required)
                {
                    throw new FormatException("level.json has no \"" + key + "\" object");
                }
                return null;
            }
            Dictionary<string, object> d = v as Dictionary<string, object>;
            if (d == null)
            {
                throw new FormatException("\"" + key + "\" is not an object");
            }
            return d;
        }

        private static List<object> TopArr(Dictionary<string, object> obj, string key)
        {
            object v;
            if (!obj.TryGetValue(key, out v) || v == null)
            {
                return new List<object>();
            }
            List<object> list = v as List<object>;
            if (list == null)
            {
                throw new FormatException("\"" + key + "\" is not an array");
            }
            return list;
        }

        private static List<object> Arr(Dictionary<string, object> obj, string key)
        {
            object v;
            if (!obj.TryGetValue(key, out v) || v == null)
            {
                return new List<object>();
            }
            List<object> list = v as List<object>;
            if (list == null)
            {
                throw new FormatException("layout." + key + " is not an array");
            }
            return list;
        }

        private static Dictionary<string, object> Item(List<object> list, int i, string what)
        {
            Dictionary<string, object> d = list[i] as Dictionary<string, object>;
            if (d == null)
            {
                throw new FormatException(what + "[" + i + "] is not an object");
            }
            return d;
        }

        private static string Str(Dictionary<string, object> obj, string key, string fallback)
        {
            object v;
            if (!obj.TryGetValue(key, out v) || v == null)
            {
                return fallback;
            }
            string s = v as string;
            if (s == null)
            {
                throw new FormatException("\"" + key + "\" is not a string");
            }
            return s;
        }

        private static double Num(Dictionary<string, object> obj, string key, double fallback)
        {
            object v;
            if (!obj.TryGetValue(key, out v) || v == null)
            {
                return fallback;
            }
            if (!(v is double))
            {
                throw new FormatException("\"" + key + "\" is not a number");
            }
            return (double)v;
        }

        private static int Int(Dictionary<string, object> obj, string key, int fallback)
        {
            object v;
            if (!obj.TryGetValue(key, out v) || v == null)
            {
                return fallback;
            }
            if (!(v is double))
            {
                throw new FormatException("\"" + key + "\" is not a number");
            }
            double d = (double)v;
            if (d != Math.Floor(d) || d < int.MinValue + 1 || d > int.MaxValue)
            {
                throw new FormatException("\"" + key + "\" is not a whole number");
            }
            return (int)d;
        }
    }

    internal sealed class PrettyJson
    {
        private readonly StringBuilder sb = new StringBuilder();
        private readonly Stack<bool> inline = new Stack<bool>();
        private readonly Stack<bool> first = new Stack<bool>();
        private bool afterName;

        public void BeginObject()
        {
            BeginObject(false);
        }

        public void BeginObject(bool oneLine)
        {
            Open('{', oneLine);
        }

        public void EndObject()
        {
            Close('}');
        }

        public void BeginArray()
        {
            Open('[', false);
        }

        public void EndArray()
        {
            Close(']');
        }

        public void Name(string name)
        {
            Separate();
            sb.Append(Json.Quote(name)).Append(": ");
            afterName = true;
        }

        public void Field(string name, string value)
        {
            Name(name);
            Raw(Json.Quote(value));
        }

        public void Field(string name, int value)
        {
            Name(name);
            Raw(value.ToString(CultureInfo.InvariantCulture));
        }

        public void Field(string name, float value)
        {
            Name(name);
            Raw(((double)value).ToString("0.###", CultureInfo.InvariantCulture));
        }

        private void Raw(string text)
        {
            Separate();
            sb.Append(text);
        }

        private void Open(char c, bool oneLine)
        {
            bool parentInline = inline.Count > 0 && inline.Peek();
            Separate();
            sb.Append(c);
            inline.Push(oneLine || parentInline);
            first.Push(true);
        }

        private void Close(char c)
        {
            bool wasInline = inline.Pop();
            bool empty = first.Pop();
            if (!wasInline && !empty)
            {
                sb.Append('\n').Append(' ', inline.Count * 2);
            }
            sb.Append(c);
        }

        private void Separate()
        {
            if (afterName)
            {
                afterName = false;
                return;
            }
            if (first.Count == 0)
            {
                return;
            }
            bool isFirst = first.Pop();
            first.Push(false);
            bool oneLine = inline.Peek();
            if (!isFirst)
            {
                sb.Append(',');
                if (oneLine)
                {
                    sb.Append(' ');
                }
            }
            if (!oneLine)
            {
                sb.Append('\n').Append(' ', inline.Count * 2);
            }
        }

        public override string ToString()
        {
            return sb.ToString() + "\n";
        }
    }
}

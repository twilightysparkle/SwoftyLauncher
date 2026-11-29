using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using Swofty.Overcooked2.Content;

namespace Swofty.Overcooked2.Core
{
    internal sealed class BaseThing
    {
        internal string Kind;
        internal string Item;
        internal int X;
        internal int Z;
        internal int Rot;

        internal BaseThing(string kind, string item, int x, int z, int rot)
        {
            Kind = kind;
            Item = item;
            X = x;
            Z = z;
            Rot = rot;
        }
    }

    internal sealed class Thing
    {
        internal LevelKind Kind;
        internal string Item;
        internal int X;
        internal int Z;
        internal int Rot;
        internal BaseThing Base;
        internal LevelPlacement Placement;

        internal bool Placed
        {
            get { return Placement != null; }
        }

        internal LevelPlacement ToPlacement()
        {
            LevelPlacement p = new LevelPlacement();
            p.Kind = Kind.Name;
            p.Item = Item;
            p.X = X;
            p.Z = Z;
            p.Rot = Rot;
            return p;
        }
    }

    internal enum FitKind
    {
        Free,
        Replaces,
        Blocked,
    }

    internal struct Fit
    {
        internal FitKind Kind;
        internal string Reason;

        internal Fit(FitKind kind, string reason)
        {
            Kind = kind;
            Reason = reason;
        }

        internal bool Ok
        {
            get { return Kind != FitKind.Blocked; }
        }
    }

    internal sealed class LevelProblem
    {
        internal readonly bool Serious;
        internal readonly string Text;

        internal LevelProblem(bool serious, string text)
        {
            Serious = serious;
            Text = text;
        }

        public override string ToString()
        {
            return (Serious ? "! " : "- ") + Text;
        }
    }

    internal sealed class KitchenFacts
    {
        internal readonly HashSet<string> Kinds = new HashSet<string>();
        internal readonly HashSet<string> Elsewhere = new HashSet<string>();
        internal readonly Dictionary<string, string> ItemIngredient = new Dictionary<string, string>();
        internal readonly Dictionary<string, List<string>> ItemMakes = new Dictionary<string, List<string>>();
        internal readonly Dictionary<string, List<string>> RecipeNeeds = new Dictionary<string, List<string>>();
        internal readonly Dictionary<string, string> Titles = new Dictionary<string, string>();
        internal readonly List<string> BaseRecipes = new List<string>();
        internal readonly Dictionary<string, List<string>> PrepKinds = new Dictionary<string, List<string>>();
        internal readonly HashSet<string> ContentIngredients = new HashSet<string>();
        internal readonly HashSet<string> ContentRecipes = new HashSet<string>();
        internal readonly List<string> Containers = new List<string> { RecipeSpec.DefaultContainer };

        internal static readonly string[][] BuiltInPreps =
        {
            new[] { "chopped", "chopping_board" },
            new[] { "boiled", "pot" },
            new[] { "fried", "pan", "basket", "fryer" },
            new[] { "baked", "oven" },
            new[] { "mixed", "mixer", "bowl" },
            new[] { "grilled", "grill" },
        };

        internal KitchenFacts()
        {
            foreach (string[] p in BuiltInPreps)
            {
                List<string> kinds = new List<string>();
                for (int i = 1; i < p.Length; i++)
                {
                    kinds.Add(p[i]);
                }
                PrepKinds[p[0]] = kinds;
            }
        }

        internal List<string> Preps()
        {
            List<string> preps = new List<string> { "raw" };
            preps.AddRange(PrepKinds.Keys);
            return preps;
        }

        internal string PrepTitle(string prep)
        {
            return string.IsNullOrEmpty(prep) || prep == "raw" ? "Raw" : Title(prep);
        }

        internal string Title(string name)
        {
            string t;
            return name != null && Titles.TryGetValue(name, out t) ? t : Pretty(name);
        }

        internal static string Pretty(string name)
        {
            if (string.IsNullOrEmpty(name))
            {
                return string.Empty;
            }
            string s = name.Replace("(Clone)", string.Empty).Replace('_', ' ').Trim();
            StringBuilder sb = new StringBuilder(s.Length);
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                if (i > 0 && char.IsUpper(c) && char.IsLower(s[i - 1]))
                {
                    sb.Append(' ');
                }
                sb.Append(i == 0 || s[i - 1] == ' ' ? char.ToUpperInvariant(c) : c);
            }
            return sb.ToString();
        }
    }

    internal sealed class LevelEditModel
    {
        private const int UndoDepth = 200;

        private sealed class Snapshot
        {
            internal LevelFile Level;
            internal string Tag;
        }

        internal LevelFile Level;
        internal readonly List<BaseThing> Base;
        internal KitchenFacts Facts;
        private readonly List<Snapshot> undo = new List<Snapshot>();
        private readonly List<Snapshot> redo = new List<Snapshot>();
        private string saved;
        private string current;
        private LevelFile strokeStart;
        private bool stroking;

        internal LevelEditModel(LevelFile level, List<BaseThing> baseThings, KitchenFacts facts)
        {
            Level = level;
            Base = baseThings ?? new List<BaseThing>();
            Facts = facts ?? new KitchenFacts();
            current = Fingerprint(level);
            saved = current;
        }

        internal bool Dirty
        {
            get { return current != saved; }
        }

        internal int UndoCount
        {
            get { return undo.Count; }
        }

        internal int RedoCount
        {
            get { return redo.Count; }
        }

        internal event Action Changed;

        internal void MarkSaved()
        {
            current = Fingerprint(Level);
            saved = current;
        }

        internal void MarkDirty()
        {
            saved = null;
        }

        internal static string Fingerprint(LevelFile l)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append(l.Name).Append('\u0001').Append(l.Description).Append('\u0001').Append(l.TimeLimit).Append('\u0001')
                .Append(l.Players.Min).Append('-').Append(l.Players.Max).Append('\u0001');
            foreach (LevelRemoval r in l.Layout.Remove)
            {
                sb.Append('r').Append(r.X).Append(',').Append(r.Z).Append(r.Layer).Append(';');
            }
            foreach (LevelPlacement p in l.Layout.Place)
            {
                sb.Append('p').Append(p.Kind).Append(p.Item).Append(p.X).Append(',').Append(p.Z).Append('@').Append(p.Rot).Append(';');
            }
            sb.Append('m').Append(l.Layout.Movement).Append(';');
            foreach (LevelAddon a in l.Addons)
            {
                sb.Append('a').Append(a.Id).Append('@').Append(a.Version).Append(';');
            }
            foreach (RecipeSpec spec in l.Layout.CustomRecipes)
            {
                sb.Append('s').Append(spec.Id).Append('|').Append(spec.Name).Append('|').Append(spec.Container).Append('|').Append(spec.Score).Append('|').Append(spec.Time);
                foreach (RecipePart part in spec.Parts)
                {
                    sb.Append('|').Append(part.Ingredient).Append('~').Append(part.Prep);
                }
                sb.Append(';');
            }
            foreach (LevelRecipe r in l.Layout.Recipes)
            {
                sb.Append('o').Append(r.Order).Append('^').Append(r.Recipe).Append('*').Append(r.Weight.ToString(CultureInfo.InvariantCulture)).Append('$').Append(r.Score).Append(';');
            }
            foreach (LevelCell c in l.Layout.Chefs)
            {
                sb.Append('c').Append(c.X).Append(',').Append(c.Z).Append(';');
            }
            LevelInstructions i = l.Instructions;
            if (i != null)
            {
                sb.Append('i').Append(i.Set).Append('|').Append(i.Title).Append('|').Append(i.Label);
                foreach (InstructionsPage page in i.Pages)
                {
                    sb.Append('|').Append(page.Title).Append('~').Append(page.Text);
                }
                sb.Append(';');
            }
            return sb.ToString();
        }

        internal static LevelFile Clone(LevelFile l)
        {
            LevelFile c = new LevelFile();
            c.Schema = l.Schema;
            c.Game = l.Game;
            c.Id = l.Id;
            c.Name = l.Name;
            c.Description = l.Description;
            c.Author = l.Author;
            c.Version = l.Version;
            c.Base.Scene = l.Base.Scene;
            c.Base.Title = l.Base.Title;
            c.Players.Min = l.Players.Min;
            c.Players.Max = l.Players.Max;
            c.TimeLimit = l.TimeLimit;
            c.Core = l.Core;
            c.Dir = l.Dir;
            foreach (LevelRemoval r in l.Layout.Remove)
            {
                LevelRemoval n = new LevelRemoval();
                n.X = r.X;
                n.Z = r.Z;
                n.Layer = r.Layer;
                c.Layout.Remove.Add(n);
            }
            foreach (LevelPlacement p in l.Layout.Place)
            {
                c.Layout.Place.Add(p.Clone());
            }
            foreach (LevelRecipe r in l.Layout.Recipes)
            {
                LevelRecipe n = new LevelRecipe();
                n.Order = r.Order;
                n.Recipe = r.Recipe;
                n.Weight = r.Weight;
                n.Score = r.Score;
                c.Layout.Recipes.Add(n);
            }
            foreach (LevelCell cell in l.Layout.Chefs)
            {
                c.Layout.Chefs.Add(new LevelCell(cell.X, cell.Z));
            }
            foreach (LevelAddon a in l.Addons)
            {
                c.Addons.Add(a.Clone());
            }
            foreach (RecipeSpec spec in l.Layout.CustomRecipes)
            {
                c.Layout.CustomRecipes.Add(spec.Clone());
            }
            c.Layout.Movement = l.Layout.Movement;
            c.Instructions = l.Instructions == null ? null : l.Instructions.Clone();
            return c;
        }

        private void Restore(LevelFile from)
        {
            LevelFile c = Clone(from);
            c.Id = Level.Id;
            c.Version = Level.Version;
            c.Dir = Level.Dir;
            c.Author = Level.Author;
            Level = c;
        }

        internal bool Change(Func<bool> change)
        {
            return Change(null, change);
        }

        internal bool Change(string tag, Func<bool> change)
        {
            LevelFile before = Clone(Level);
            string was = current;
            bool ok;
            try
            {
                ok = change();
            }
            catch (Exception)
            {
                Restore(before);
                throw;
            }
            string now = Fingerprint(Level);
            if (!ok || now == was)
            {
                if (!ok)
                {
                    Restore(before);
                }
                return false;
            }
            current = now;
            if (!stroking)
            {
                bool coalesce = tag != null && undo.Count > 0 && undo[undo.Count - 1].Tag == tag && redo.Count == 0;
                if (!coalesce)
                {
                    Push(undo, before, tag);
                }
                redo.Clear();
            }
            if (Changed != null)
            {
                Changed();
            }
            return true;
        }

        internal void BeginStroke()
        {
            if (!stroking)
            {
                strokeStart = Clone(Level);
                stroking = true;
            }
        }

        internal void EndStroke()
        {
            if (!stroking)
            {
                return;
            }
            stroking = false;
            if (Fingerprint(strokeStart) != current)
            {
                Push(undo, strokeStart, null);
                redo.Clear();
            }
            strokeStart = null;
        }

        private static void Push(List<Snapshot> stack, LevelFile level, string tag)
        {
            Snapshot s = new Snapshot();
            s.Level = level;
            s.Tag = tag;
            stack.Add(s);
            if (stack.Count > UndoDepth)
            {
                stack.RemoveAt(0);
            }
        }

        internal bool Undo()
        {
            EndStroke();
            if (undo.Count == 0)
            {
                return false;
            }
            Snapshot s = undo[undo.Count - 1];
            undo.RemoveAt(undo.Count - 1);
            Push(redo, Clone(Level), null);
            Restore(s.Level);
            Touch();
            return true;
        }

        internal bool Redo()
        {
            EndStroke();
            if (redo.Count == 0)
            {
                return false;
            }
            Snapshot s = redo[redo.Count - 1];
            redo.RemoveAt(redo.Count - 1);
            Push(undo, Clone(Level), null);
            Restore(s.Level);
            Touch();
            return true;
        }

        private void Touch()
        {
            current = Fingerprint(Level);
            if (Changed != null)
            {
                Changed();
            }
        }

        private bool Removed(BaseThing b)
        {
            LevelKind k = LevelKinds.Find(b.Kind);
            foreach (LevelRemoval r in Level.Layout.Remove)
            {
                if (r.X == b.X && r.Z == b.Z && (r.Layer == LevelRemoval.All || k.Layer == KindLayer.Item))
                {
                    return true;
                }
            }
            return false;
        }

        private LevelPlacement PlacedAt(int x, int z, KindLayer layer)
        {
            foreach (LevelPlacement p in Level.Layout.Place)
            {
                if (p.X == x && p.Z == z && LevelKinds.Find(p.Kind).Layer == layer)
                {
                    return p;
                }
            }
            return null;
        }

        private BaseThing BaseAt(int x, int z, KindLayer layer)
        {
            foreach (BaseThing b in Base)
            {
                if (b.X == x && b.Z == z && LevelKinds.Find(b.Kind).Layer == layer && !Removed(b))
                {
                    return b;
                }
            }
            return null;
        }

        internal Thing At(int x, int z, KindLayer layer)
        {
            LevelPlacement p = PlacedAt(x, z, layer);
            if (p != null)
            {
                Thing t = new Thing();
                t.Kind = LevelKinds.Find(p.Kind);
                t.Item = p.Item;
                t.X = p.X;
                t.Z = p.Z;
                t.Rot = p.Rot;
                t.Placement = p;
                return t;
            }
            BaseThing b = BaseAt(x, z, layer);
            if (b != null)
            {
                Thing t = new Thing();
                t.Kind = LevelKinds.Find(b.Kind);
                t.Item = b.Item;
                t.X = b.X;
                t.Z = b.Z;
                t.Rot = b.Rot;
                t.Base = b;
                return t;
            }
            return null;
        }

        internal Thing Top(int x, int z)
        {
            return At(x, z, KindLayer.Item) ?? At(x, z, KindLayer.Station);
        }

        internal List<Thing> All()
        {
            List<Thing> all = new List<Thing>();
            HashSet<string> seen = new HashSet<string>();
            foreach (BaseThing b in Base)
            {
                foreach (KindLayer layer in new[] { KindLayer.Station, KindLayer.Item })
                {
                    if (seen.Add(b.X + "," + b.Z + "," + layer))
                    {
                        Thing t = At(b.X, b.Z, layer);
                        if (t != null)
                        {
                            all.Add(t);
                        }
                    }
                }
            }
            foreach (LevelPlacement p in Level.Layout.Place)
            {
                KindLayer layer = LevelKinds.Find(p.Kind).Layer;
                if (seen.Add(p.X + "," + p.Z + "," + layer))
                {
                    all.Add(At(p.X, p.Z, layer));
                }
            }
            return all;
        }

        internal static bool Holds(string station, string item)
        {
            switch (station)
            {
                case "bin":
                case "serving":
                case "plate_return":
                case "sink":
                    return false;
                case "hob":
                case "oven":
                case "fryer":
                case "grill":
                    return item == "pot" || item == "pan" || item == "basket";
                case "mixer":
                    return item == "bowl";
                default:
                    return true;
            }
        }

        internal static string Label(string kind, string item, KitchenFacts facts)
        {
            LevelKind k = LevelKinds.Find(kind);
            string label = k == null ? kind : k.Label;
            if (string.IsNullOrEmpty(item))
            {
                return label;
            }
            return (facts == null ? KitchenFacts.Pretty(item) : facts.Title(item)) + " " + label.ToLowerInvariant();
        }

        internal string Label(Thing t)
        {
            return Label(t.Kind.Name, t.Item, Facts);
        }

        internal Fit CanPlace(LevelPlacement p)
        {
            LevelKind k = LevelKinds.Find(p.Kind);
            if (k == null)
            {
                return new Fit(FitKind.Blocked, "unknown kind " + p.Kind);
            }
            if (Facts.Kinds.Count > 0 && !Facts.Kinds.Contains(p.Kind) && !LevelKinds.IsContent(p.Kind))
            {
                return new Fit(FitKind.Blocked, "this kitchen has no " + k.Label.ToLowerInvariant() + " to copy");
            }
            if (Math.Abs(p.X) > LevelFile.GridLimit || Math.Abs(p.Z) > LevelFile.GridLimit)
            {
                return new Fit(FitKind.Blocked, "outside the kitchen grid");
            }
            if (k.NeedsItem && string.IsNullOrEmpty(p.Item))
            {
                return new Fit(FitKind.Blocked, "pick an ingredient for the crate");
            }
            Thing station = At(p.X, p.Z, KindLayer.Station);
            Fit fit;
            if (k.Layer == KindLayer.Station)
            {
                if (station == null)
                {
                    fit = new Fit(FitKind.Free, null);
                }
                else if (station.Kind == k && station.Item == p.Item && station.Rot == p.Rot)
                {
                    return new Fit(FitKind.Blocked, "already here");
                }
                else
                {
                    Thing item = At(p.X, p.Z, KindLayer.Item);
                    fit = new Fit(FitKind.Replaces, "replaces the " + Label(station).ToLowerInvariant() + (item == null ? string.Empty : " and the " + Label(item).ToLowerInvariant()));
                }
            }
            else
            {
                if (station == null)
                {
                    return new Fit(FitKind.Blocked, k.Label.ToLowerInvariant() + " needs a counter or station under it");
                }
                if (!Holds(station.Kind.Name, p.Kind))
                {
                    return new Fit(FitKind.Blocked, "a " + station.Kind.Label.ToLowerInvariant() + " can't hold a " + k.Label.ToLowerInvariant());
                }
                Thing item = At(p.X, p.Z, KindLayer.Item);
                if (item == null)
                {
                    fit = new Fit(FitKind.Free, null);
                }
                else if (item.Kind == k && item.Rot == p.Rot)
                {
                    return new Fit(FitKind.Blocked, "already here");
                }
                else
                {
                    fit = new Fit(FitKind.Replaces, "replaces the " + Label(item).ToLowerInvariant());
                }
            }
            if (Level.Layout.Place.Count >= LevelFile.MaxPlacements && PlacedAt(p.X, p.Z, k.Layer) == null)
            {
                return new Fit(FitKind.Blocked, "a level places " + LevelFile.MaxPlacements + " objects at most");
            }
            return fit;
        }

        private void AddRemoval(int x, int z, string layer)
        {
            foreach (LevelRemoval r in Level.Layout.Remove)
            {
                if (r.X == x && r.Z == z && (r.Layer == layer || r.Layer == LevelRemoval.All))
                {
                    return;
                }
            }
            if (layer == LevelRemoval.All)
            {
                Level.Layout.Remove.RemoveAll(r => r.X == x && r.Z == z);
            }
            LevelRemoval removal = new LevelRemoval();
            removal.X = x;
            removal.Z = z;
            removal.Layer = layer;
            Level.Layout.Remove.Add(removal);
        }

        private void Drop(int x, int z, KindLayer layer)
        {
            LevelPlacement placed = PlacedAt(x, z, layer);
            if (placed != null)
            {
                Level.Layout.Place.Remove(placed);
            }
            BaseThing b = BaseAt(x, z, layer);
            if (b == null)
            {
                return;
            }
            if (layer == KindLayer.Item)
            {
                AddRemoval(x, z, LevelRemoval.Item);
                return;
            }
            BaseThing item = BaseAt(x, z, KindLayer.Item);
            AddRemoval(x, z, LevelRemoval.All);
            if (item != null && PlacedAt(x, z, KindLayer.Item) == null)
            {
                LevelPlacement keep = new LevelPlacement();
                keep.Kind = item.Kind;
                keep.Item = item.Item;
                keep.X = item.X;
                keep.Z = item.Z;
                keep.Rot = item.Rot;
                Level.Layout.Place.Add(keep);
            }
        }

        private bool PlaceNow(LevelPlacement p)
        {
            Fit fit = CanPlace(p);
            if (!fit.Ok)
            {
                return false;
            }
            KindLayer layer = LevelKinds.Find(p.Kind).Layer;
            if (layer == KindLayer.Station)
            {
                Drop(p.X, p.Z, KindLayer.Item);
                Drop(p.X, p.Z, KindLayer.Station);
                Drop(p.X, p.Z, KindLayer.Item);
            }
            else
            {
                Drop(p.X, p.Z, KindLayer.Item);
            }
            Level.Layout.Place.Add(p.Clone());
            NeedAddon(p.Kind);
            NeedAddon(p.Item);
            return true;
        }

        internal Func<string, LevelAddon> AddonFor;

        internal void NeedAddon(string contentId)
        {
            string id = LevelFile.AddonOf(contentId);
            if (id == null || Level.FindAddon(id) != null)
            {
                return;
            }
            Func<string, LevelAddon> resolve = AddonFor;
            LevelAddon a = resolve == null ? null : resolve(id);
            if (a != null)
            {
                Level.Addons.Add(a);
            }
        }

        internal int AddonUses(string addon)
        {
            int n = 0;
            foreach (LevelPlacement p in Level.Layout.Place)
            {
                if (LevelFile.AddonOf(p.Kind) == addon || LevelFile.AddonOf(p.Item) == addon)
                {
                    n++;
                }
            }
            foreach (RecipeSpec spec in Level.Layout.CustomRecipes)
            {
                foreach (RecipePart part in spec.Parts)
                {
                    if (LevelFile.AddonOf(part.Ingredient) == addon || LevelFile.AddonOf(part.Prep) == addon)
                    {
                        n++;
                    }
                }
            }
            foreach (LevelRecipe r in Level.Layout.Recipes)
            {
                if (LevelFile.AddonOf(r.Recipe) == addon)
                {
                    n++;
                }
            }
            if (LevelFile.AddonOf(Level.Layout.Movement) == addon)
            {
                n++;
            }
            if (Level.Instructions != null && LevelFile.AddonOf(Level.Instructions.Set) == addon)
            {
                n++;
            }
            return n;
        }

        internal bool Place(LevelPlacement p)
        {
            return Change(() => PlaceNow(p));
        }

        private bool RemoveNow(int x, int z, KindLayer layer)
        {
            if (At(x, z, layer) == null)
            {
                return false;
            }
            if (layer == KindLayer.Station)
            {
                Drop(x, z, KindLayer.Item);
            }
            Drop(x, z, layer);
            if (layer == KindLayer.Station)
            {
                Drop(x, z, KindLayer.Item);
            }
            return true;
        }

        internal Thing Remove(int x, int z)
        {
            Thing top = Top(x, z);
            if (top == null)
            {
                return null;
            }
            return Change(() => RemoveNow(x, z, top.Kind.Layer)) ? top : null;
        }

        internal bool Move(int x, int z, KindLayer layer, int toX, int toZ)
        {
            if (x == toX && z == toZ)
            {
                return false;
            }
            return Edit(x, z, layer, p =>
            {
                p.X = toX;
                p.Z = toZ;
            });
        }

        internal LevelPlacement PickUp(int x, int z)
        {
            Thing top = Top(x, z);
            if (top == null)
            {
                return null;
            }
            LevelPlacement carried = top.ToPlacement();
            return Change(() => RemoveNow(x, z, top.Kind.Layer)) ? carried : null;
        }

        internal bool Edit(int x, int z, KindLayer layer, Action<LevelPlacement> edit)
        {
            Thing t = At(x, z, layer);
            if (t == null)
            {
                return false;
            }
            LevelPlacement p = t.ToPlacement();
            edit(p);
            if (p.X == t.X && p.Z == t.Z && p.Rot == t.Rot && p.Item == t.Item)
            {
                return false;
            }
            return Change(() =>
            {
                if (layer == KindLayer.Station)
                {
                    LevelPlacement item = null;
                    Thing on = At(x, z, KindLayer.Item);
                    if (on != null && (p.X != x || p.Z != z))
                    {
                        item = on.ToPlacement();
                        item.X = p.X;
                        item.Z = p.Z;
                    }
                    else if (on != null)
                    {
                        item = on.ToPlacement();
                    }
                    RemoveNow(x, z, layer);
                    if (!PlaceNow(p))
                    {
                        return false;
                    }
                    if (item != null && PlacedAt(item.X, item.Z, KindLayer.Item) == null && At(item.X, item.Z, KindLayer.Item) == null)
                    {
                        PlaceNow(item);
                    }
                    return true;
                }
                RemoveNow(x, z, layer);
                return PlaceNow(p);
            });
        }

        internal bool Rotate(int x, int z, KindLayer layer, int by)
        {
            return Edit(x, z, layer, p => p.Rot = ((p.Rot + by) % 360 + 360) % 360);
        }

        internal bool ToggleChef(int x, int z)
        {
            return Change(() =>
            {
                int i = Level.Layout.Chefs.FindIndex(c => c.X == x && c.Z == z);
                if (i >= 0)
                {
                    Level.Layout.Chefs.RemoveAt(i);
                    return true;
                }
                if (Level.Layout.Chefs.Count >= LevelPlan.MaxChefs || At(x, z, KindLayer.Station) != null)
                {
                    return false;
                }
                Level.Layout.Chefs.Add(new LevelCell(x, z));
                return true;
            });
        }

        internal Fit CanChef(int x, int z)
        {
            if (Level.Layout.Chefs.FindIndex(c => c.X == x && c.Z == z) >= 0)
            {
                return new Fit(FitKind.Replaces, "clears this chef start");
            }
            if (At(x, z, KindLayer.Station) != null)
            {
                return new Fit(FitKind.Blocked, "chefs start on the floor");
            }
            if (Level.Layout.Chefs.Count >= LevelPlan.MaxChefs)
            {
                return new Fit(FitKind.Blocked, "four chef starts at most");
            }
            return new Fit(FitKind.Free, null);
        }

        internal List<string> Recipes()
        {
            List<string> orders = new List<string>();
            if (Level.Layout.Recipes.Count > 0)
            {
                foreach (LevelRecipe r in Level.Layout.Recipes)
                {
                    orders.Add(r.Key);
                }
            }
            else
            {
                orders.AddRange(Facts.BaseRecipes);
            }
            return orders;
        }

        internal HashSet<string> Ingredients()
        {
            HashSet<string> have = new HashSet<string>();
            foreach (Thing t in All())
            {
                if (t.Kind.Name != "crate" || t.Item == null)
                {
                    continue;
                }
                string ingredient;
                if (Facts.ItemIngredient.TryGetValue(t.Item, out ingredient))
                {
                    have.Add(ingredient);
                }
                List<string> makes;
                if (Facts.ItemMakes.TryGetValue(t.Item, out makes))
                {
                    have.UnionWith(makes);
                }
            }
            return have;
        }

        internal KitchenStock Stock()
        {
            KitchenStock stock = new KitchenStock();
            stock.Preps.Add("raw");
            foreach (Thing t in All())
            {
                if (t.Kind.Name == "crate" && !string.IsNullOrEmpty(t.Item))
                {
                    stock.Ingredients.Add(t.Item);
                }
                foreach (KeyValuePair<string, List<string>> prep in Facts.PrepKinds)
                {
                    if (prep.Value.Contains(t.Kind.Name))
                    {
                        stock.Preps.Add(prep.Key);
                    }
                }
            }
            return stock;
        }

        internal List<string> SpecMissing(RecipeSpec spec)
        {
            const string noStation = "no station in the kitchen makes ";
            List<string> missing = new List<string>();
            foreach (string problem in RecipeCheck.Problems(spec, Stock()))
            {
                string m = problem;
                List<string> kinds;
                if (m.StartsWith(noStation, StringComparison.Ordinal) && Facts.PrepKinds.TryGetValue(m.Substring(m.LastIndexOf(' ') + 1), out kinds) && kinds.Count > 0)
                {
                    m += " (place a " + Label(kinds[0], null, Facts).ToLowerInvariant() + ")";
                }
                if (!missing.Contains(m))
                {
                    missing.Add(m);
                }
            }
            return missing;
        }

        internal List<string> Missing(string order)
        {
            List<string> missing = new List<string>();
            RecipeSpec spec = Level.Layout.FindCustom(order);
            if (spec != null)
            {
                return SpecMissing(spec);
            }
            if (LevelFile.AddonOf(order) != null)
            {
                if (!Facts.ContentRecipes.Contains(order))
                {
                    missing.Add("its addon isn't loaded");
                }
                return missing;
            }
            List<string> needs;
            if (!Facts.RecipeNeeds.TryGetValue(order, out needs))
            {
                return missing;
            }
            HashSet<string> have = Ingredients();
            foreach (string n in needs)
            {
                if (!have.Contains(n) && !missing.Contains(n))
                {
                    missing.Add(n);
                }
            }
            return missing;
        }

        internal List<LevelProblem> Check()
        {
            List<LevelProblem> problems = new List<LevelProblem>();
            Dictionary<string, int> count = new Dictionary<string, int>();
            foreach (Thing t in All())
            {
                int n;
                count.TryGetValue(t.Kind.Name, out n);
                count[t.Kind.Name] = n + 1;
            }
            if (!count.ContainsKey("serving") && !Facts.Elsewhere.Contains("serving"))
            {
                problems.Add(new LevelProblem(true, "No serving hatch: orders can't be delivered."));
            }
            if (!count.ContainsKey("plate") && !count.ContainsKey("plate_return"))
            {
                problems.Add(new LevelProblem(true, "No plates: there is nothing to serve on."));
            }
            else if (!count.ContainsKey("plate"))
            {
                problems.Add(new LevelProblem(false, "No plates on the counters: the first order has nothing to go on."));
            }
            if (!count.ContainsKey("bin"))
            {
                problems.Add(new LevelProblem(false, "No bin: burnt food can't be thrown away."));
            }
            foreach (string order in Recipes())
            {
                List<string> missing = Missing(order);
                if (missing.Count > 0 && (Level.Layout.FindCustom(order) != null || LevelFile.AddonOf(order) != null))
                {
                    RecipeSpec spec = Level.Layout.FindCustom(order);
                    problems.Add(new LevelProblem(true, (spec != null ? spec.Name : Facts.Title(order)) + ": " + string.Join(", ", missing.ToArray()) + "."));
                }
                else if (missing.Count > 0)
                {
                    List<string> names = new List<string>();
                    foreach (string m in missing)
                    {
                        names.Add(Facts.Title(m));
                    }
                    problems.Add(new LevelProblem(true, Facts.Title(order) + " needs " + string.Join(", ", names.ToArray()) + ": no crate gives " + (missing.Count == 1 ? "it." : "them.")));
                }
            }
            if (Level.Players.Max > 1 && Level.Layout.Chefs.Count > 0 && Level.Layout.Chefs.Count < Level.Players.Max)
            {
                problems.Add(new LevelProblem(false, Level.Layout.Chefs.Count + " chef start(s) for up to " + Level.Players.Max + " players: the rest start where the base kitchen puts them."));
            }
            LevelInstructions own = Level.Instructions;
            for (int i = 0; own != null && !own.IsSet && i < own.Pages.Count; i++)
            {
                if (string.IsNullOrEmpty(own.Pages[i].Text) || own.Pages[i].Text.Trim().Length == 0)
                {
                    problems.Add(new LevelProblem(true, "Instructions page " + (i + 1) + " has no text: write some or take the page out."));
                }
            }
            return problems;
        }
    }
}

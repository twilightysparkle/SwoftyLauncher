using System;
using System.Collections.Generic;
using System.Globalization;

namespace Swofty.Overcooked2.Content
{
    /// <summary>Content an addon registered that can't be used; the addon fails to load with this message.</summary>
    public sealed class ContentException : Exception
    {
        public ContentException(string message)
            : base(message)
        {
        }
    }

    internal static class ContentRegistry
    {
        private static readonly object gate = new object();
        private static readonly List<ContentItem> published = new List<ContentItem>();
        private static readonly Dictionary<string, ContentItem> byId = new Dictionary<string, ContentItem>(StringComparer.Ordinal);
        private static readonly Dictionary<string, List<ContentItem>> pending = new Dictionary<string, List<ContentItem>>(StringComparer.Ordinal);
        private static bool sealed_;
        private static long sequence;

        internal static IContentRuntime Runtime { get; set; }

        internal static bool Sealed
        {
            get
            {
                lock (gate)
                {
                    return sealed_;
                }
            }
        }

        internal static ContentItem Begin(string localId, ContentKind kind)
        {
            string addon = AddonScope.Current;
            if (addon == null)
            {
                throw new InvalidOperationException("content can only be registered from an addon's Load");
            }
            string problem = LocalIdProblem(localId);
            if (problem != null)
            {
                throw new ArgumentException(problem, "localId");
            }
            ContentItem item = new ContentItem(addon, localId, kind, NewDefinition(kind));
            lock (gate)
            {
                List<ContentItem> list;
                if (!pending.TryGetValue(addon, out list))
                {
                    list = new List<ContentItem>();
                    pending[addon] = list;
                }
                string id = item.Id;
                if (byId.ContainsKey(id) || list.Exists(i => i.Id == id))
                {
                    throw new ArgumentException("the content id " + id + " is registered already", "localId");
                }
                item.Sequence = ++sequence;
                list.Add(item);
            }
            return item;
        }

        internal static string LocalIdProblem(string localId)
        {
            if (string.IsNullOrEmpty(localId))
            {
                return "a content id can't be empty";
            }
            if (localId.Length > 64)
            {
                return "the content id " + localId + " is longer than 64 characters";
            }
            foreach (char c in localId)
            {
                if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_' || c == '.'))
                {
                    return "the content id \"" + localId + "\" may only use a-z, 0-9, '-', '_' and '.'";
                }
            }
            return null;
        }

        private static ContentDefinition NewDefinition(ContentKind kind)
        {
            switch (kind)
            {
                case ContentKind.Ingredient:
                    return new IngredientDefinition();
                case ContentKind.Station:
                    return new StationDefinition();
                case ContentKind.Recipe:
                    return new RecipeSpec();
                case ContentKind.Animation:
                    return new AnimationDefinition();
                case ContentKind.Prop:
                    return new PropDefinition();
                case ContentKind.Instructions:
                    return new InstructionsDefinition();
                default:
                    return new MovementDefinition();
            }
        }

        internal static List<ContentItem> Commit(string addon, string name, string version, string directory)
        {
            List<ContentItem> items;
            lock (gate)
            {
                if (!pending.TryGetValue(addon, out items))
                {
                    return new List<ContentItem>();
                }
                pending.Remove(addon);
            }
            foreach (ContentItem item in items)
            {
                item.AddonVersion = version;
                item.AddonDirectory = directory;
                if (string.IsNullOrEmpty(item.Category))
                {
                    item.Category = name;
                }
            }
            ContentCheck.Validate(items);
            lock (gate)
            {
                foreach (ContentItem item in items)
                {
                    item.Definition.Frozen = true;
                    published.Add(item);
                    byId[item.Id] = item;
                }
                Renumber();
            }
            foreach (ContentItem item in items)
            {
                Content.RaiseRegistered(item);
            }
            return items;
        }

        internal static void Discard(string addon)
        {
            lock (gate)
            {
                pending.Remove(addon);
            }
        }

        internal static void Seal()
        {
            lock (gate)
            {
                if (!sealed_)
                {
                    Renumber();
                    sealed_ = true;
                }
            }
        }

        private static void Renumber()
        {
            if (sealed_)
            {
                int next = 0;
                foreach (ContentItem item in published)
                {
                    next = Math.Max(next, item.Number + 1);
                }
                foreach (ContentItem item in published)
                {
                    if (item.Number < 0)
                    {
                        item.Number = next++;
                    }
                }
                return;
            }
            published.Sort(Compare);
            for (int i = 0; i < published.Count; i++)
            {
                published[i].Number = i;
            }
        }

        private static int Compare(ContentItem a, ContentItem b)
        {
            int c = string.CompareOrdinal(a.Addon, b.Addon);
            return c != 0 ? c : a.Sequence.CompareTo(b.Sequence);
        }

        internal static List<ContentItem> Snapshot()
        {
            lock (gate)
            {
                List<ContentItem> copy = new List<ContentItem>(published);
                copy.Sort((a, b) => a.Number.CompareTo(b.Number));
                return copy;
            }
        }

        internal static ContentItem Find(string id)
        {
            if (string.IsNullOrEmpty(id))
            {
                return null;
            }
            lock (gate)
            {
                ContentItem item;
                return byId.TryGetValue(id, out item) ? item : null;
            }
        }

        internal static List<ContentItem> PendingOf(string addon)
        {
            lock (gate)
            {
                List<ContentItem> list;
                return pending.TryGetValue(addon, out list) ? new List<ContentItem>(list) : new List<ContentItem>();
            }
        }

        internal static string Describe(ContentItem item)
        {
            return item.Kind.ToString().ToLowerInvariant() + " " + item.Id + " #" + item.Number.ToString(CultureInfo.InvariantCulture);
        }

        internal static void ResetForTests()
        {
            lock (gate)
            {
                published.Clear();
                byId.Clear();
                pending.Clear();
                sealed_ = false;
                sequence = 0;
                Runtime = null;
            }
        }
    }
}

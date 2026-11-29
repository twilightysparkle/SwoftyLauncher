using System;
using System.Collections.Generic;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    using Content = Swofty.Overcooked2.Content.Content;

    internal sealed class ContentEntry
    {
        internal ContentItem Item;
        internal string AddonName;
        internal string Prep;
        internal string Template;

        internal string Id
        {
            get { return Item.Id; }
        }

        internal string Addon
        {
            get { return Item.Addon; }
        }

        internal string AddonVersion
        {
            get { return Item.AddonVersion; }
        }

        internal string Name
        {
            get { return string.IsNullOrEmpty(Item.Name) ? KitchenFacts.Pretty(Item.LocalId) : Item.Name; }
        }

        internal ContentKind Kind
        {
            get { return Item.Kind; }
        }

        internal bool Placeable
        {
            get { return Item.Placeable; }
        }

        internal Texture2D Icon
        {
            get { return Item.Icon; }
        }

        internal string Category
        {
            get { return string.IsNullOrEmpty(Item.Category) || Item.Category == AddonName || Item.Category == Item.Addon ? null : Item.Category; }
        }
    }

    internal static class ContentSeam
    {
        internal static List<ContentEntry> All()
        {
            List<ContentEntry> list = new List<ContentEntry>();
            try
            {
                foreach (ContentItem item in Content.All)
                {
                    list.Add(Entry(item));
                }
            }
            catch (Exception e)
            {
                CoreHost.Instance.Log.Warn("level editor: cannot read addon content: " + Events.Describe(e));
            }
            return list;
        }

        private static ContentEntry Entry(ContentItem item)
        {
            ContentEntry e = new ContentEntry();
            e.Item = item;
            if (item.Icon == null && item.IconPath != null)
            {
                ContentKitchen.IconFor(item);
            }
            e.AddonName = item.Addon;
            foreach (AddonInfo a in Runtime.Addons)
            {
                if (a.Id == item.Addon && !string.IsNullOrEmpty(a.Name))
                {
                    e.AddonName = a.Name;
                }
            }
            StationDefinition station = item.Definition as StationDefinition;
            if (station != null)
            {
                e.Prep = station.Prep;
                e.Template = TemplateKind(station.Base);
            }
            else if (item.Kind == ContentKind.Ingredient)
            {
                e.Template = "crate";
            }
            return e;
        }

        private static string TemplateKind(StationBase b)
        {
            switch (b)
            {
                case StationBase.Board:
                    return "chopping_board";
                case StationBase.Hob:
                    return "hob";
                case StationBase.Oven:
                    return "oven";
                case StationBase.Fryer:
                    return "fryer";
                case StationBase.Mixer:
                    return "mixer";
                default:
                    return "counter";
            }
        }
    }
}

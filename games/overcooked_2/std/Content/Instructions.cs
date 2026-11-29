using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;

namespace Swofty.Overcooked2.Content
{
    /// <summary>
    /// Builds a set of level instructions: the popup a level shows before its round starts, in the place of the game's
    /// own "how to cook" popup, with the same frame, fonts and hold-to-continue button. Give it 1 to 4 pages.
    /// </summary>
    public sealed class InstructionsBuilder : ContentBuilder<InstructionsBuilder>
    {
        internal InstructionsBuilder(ContentItem item)
            : base(item)
        {
        }

        private InstructionsDefinition Def
        {
            get { return (InstructionsDefinition)Item.Definition; }
        }

        /// <summary>The popup's title, on every page without its own; the set's <see cref="ContentBuilder{TSelf}.Name"/> when not set.</summary>
        public InstructionsBuilder Title(string title)
        {
            Open();
            Def.Title = Clean(title);
            return this;
        }

        /// <summary>The small heading over the title; the game's own, "NEW RECIPE", when not set.</summary>
        public InstructionsBuilder Label(string label)
        {
            Open();
            Def.Label = Clean(label);
            return this;
        }

        /// <summary>
        /// Adds a page: its text, an optional PNG from the addon folder in the place of the game's recipe steps
        /// picture, and an optional title of its own. Players hold the button to go to the next page.
        /// </summary>
        public InstructionsBuilder Page(string text, string image = null, string title = null)
        {
            Open();
            if (image != null && !image.EndsWith(".png", StringComparison.OrdinalIgnoreCase))
            {
                throw new ArgumentException(image + " is not a .png file", "image");
            }
            Def.PageList.Add(new InstructionsPage(Clean(text), image == null ? null : Paths.Relative(image, "Page"), Clean(title)));
            return this;
        }
    }

    /// <summary>A set of level instructions.</summary>
    public sealed class InstructionsDefinition : ContentDefinition
    {
        /// <summary>The most pages a set has.</summary>
        public const int MaxPages = 4;

        /// <summary>The longest title or page title, in characters.</summary>
        public const int MaxTitle = 60;

        /// <summary>The longest label, in characters.</summary>
        public const int MaxLabel = 40;

        /// <summary>The longest page text, in characters.</summary>
        public const int MaxText = 400;

        internal readonly List<InstructionsPage> PageList = new List<InstructionsPage>();

        /// <summary>The popup's title; null for the set's name.</summary>
        public string Title { get; internal set; }

        /// <summary>The heading over the title; null for the game's own.</summary>
        public string Label { get; internal set; }

        /// <summary>The pages, in order.</summary>
        public IList<InstructionsPage> Pages
        {
            get { return new ReadOnlyCollection<InstructionsPage>(PageList); }
        }

        internal static List<string> Problems(string title, string label, IList<InstructionsPage> pages)
        {
            List<string> p = new List<string>();
            if (title != null && title.Length > MaxTitle)
            {
                p.Add("the title is longer than " + MaxTitle + " characters");
            }
            if (label != null && label.Length > MaxLabel)
            {
                p.Add("the label is longer than " + MaxLabel + " characters");
            }
            if (pages.Count == 0 || pages.Count > MaxPages)
            {
                p.Add("instructions have 1 to " + MaxPages + " pages");
            }
            for (int i = 0; i < pages.Count; i++)
            {
                InstructionsPage page = pages[i];
                string where = "page " + (i + 1);
                if ((page.Text == null || page.Text.Trim().Length == 0) && page.Image == null)
                {
                    p.Add(where + " needs text or an image");
                }
                if (page.Text != null && page.Text.Length > MaxText)
                {
                    p.Add(where + "'s text is longer than " + MaxText + " characters");
                }
                if (page.Title != null && page.Title.Length > MaxTitle)
                {
                    p.Add(where + "'s title is longer than " + MaxTitle + " characters");
                }
            }
            return p;
        }
    }

    /// <summary>One page of level instructions.</summary>
    public sealed class InstructionsPage
    {
        internal InstructionsPage(string text, string image, string title)
        {
            Text = text ?? string.Empty;
            Image = image;
            Title = title;
        }

        /// <summary>The text under the picture.</summary>
        public string Text { get; private set; }

        /// <summary>The PNG in the place of the game's recipe steps picture, relative to the addon folder, or null.</summary>
        public string Image { get; private set; }

        /// <summary>This page's title, or null for the set's.</summary>
        public string Title { get; private set; }
    }
}

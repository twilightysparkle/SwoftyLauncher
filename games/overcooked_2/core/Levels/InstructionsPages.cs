using System;
using System.Collections.Generic;
using System.IO;
using Swofty.Overcooked2.Content;

namespace Swofty.Overcooked2.Core
{
    internal sealed class ShownPage
    {
        public string Title;
        public string Label;
        public string Text;
        public string Image;
        public int Number;
        public int Count;
    }

    internal static class InstructionsPages
    {
        public static List<ShownPage> For(LevelFile level, Func<string, ContentItem> find, out string problem)
        {
            problem = null;
            LevelInstructions instructions = level == null ? null : level.Instructions;
            if (instructions == null)
            {
                return null;
            }
            string title;
            string label;
            string dir = null;
            IList<InstructionsPage> pages;
            if (instructions.IsSet)
            {
                ContentItem item = find(instructions.Set);
                if (item == null || item.Kind != ContentKind.Instructions)
                {
                    problem = "the instructions " + instructions.Set + " aren't loaded";
                    return null;
                }
                InstructionsDefinition set = (InstructionsDefinition)item.Definition;
                title = set.Title ?? item.Name;
                label = set.Label;
                dir = item.AddonDirectory;
                pages = set.Pages;
            }
            else
            {
                title = instructions.Title ?? level.Name;
                label = instructions.Label;
                pages = instructions.Pages;
            }
            List<ShownPage> shown = new List<ShownPage>();
            for (int i = 0; i < pages.Count; i++)
            {
                InstructionsPage page = pages[i];
                ShownPage s = new ShownPage();
                s.Title = Caps(page.Title ?? title);
                s.Label = label == null ? null : Caps(label);
                s.Text = Caps(page.Text);
                s.Image = page.Image == null || dir == null ? null : Path.Combine(dir, page.Image);
                s.Number = i + 1;
                s.Count = pages.Count;
                shown.Add(s);
            }
            if (shown.Count == 0)
            {
                problem = "the instructions have no pages";
                return null;
            }
            return shown;
        }

        public static string Caps(string text)
        {
            return string.IsNullOrEmpty(text) ? string.Empty : text.ToUpperInvariant();
        }
    }
}

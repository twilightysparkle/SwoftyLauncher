using System;
using System.Collections.Generic;
using System.Text;

namespace Swofty.Overcooked2.Core
{
    internal sealed class EditorKey
    {
        internal readonly string Group;
        internal readonly string Action;
        internal readonly string Does;
        internal readonly string[] Keys;

        internal EditorKey(string group, string action, string does, params string[] keys)
        {
            Group = group;
            Action = action;
            Does = does;
            Keys = keys;
        }

        internal string Short
        {
            get { return Keys.Length == 0 ? string.Empty : Keys[0]; }
        }
    }

    internal static class EditorKeymap
    {
        internal const string DocsStart = "<!-- editor keys: generated from EditorKeymap.cs -->";
        internal const string DocsEnd = "<!-- /editor keys -->";

        internal static readonly EditorKey[] All =
        {
            new EditorKey("Cursor", "cursor", "Move the cursor one cell", "Arrows", "WASD", "Mouse"),
            new EditorKey("Cursor", "pan", "Pan the camera", "Shift+Arrows", "Middle drag", "Screen edge"),
            new EditorKey("Cursor", "center", "Centre the camera again", "Home"),
            new EditorKey("Build", "place", "Place the brush; with no brush, pick up or put down", "Enter", "Space", "Left click"),
            new EditorKey("Build", "paint", "Place along the drag", "Left drag"),
            new EditorKey("Build", "remove", "Remove the object under the cursor", "Delete", "Backspace", "X", "Right click"),
            new EditorKey("Build", "rotate", "Rotate the brush or the selection clockwise", "R", "Wheel down"),
            new EditorKey("Build", "rotate_back", "Rotate anticlockwise", "Shift+R", "Wheel up"),
            new EditorKey("Build", "move", "Pick up the object under the cursor, then put it down", "M", "Drag a selection"),
            new EditorKey("Build", "copy", "Copy the object under the cursor into the brush", "Ctrl+C", "Ctrl+D"),
            new EditorKey("Build", "paste", "Place the brush at the cursor", "Ctrl+V"),
            new EditorKey("Build", "chef", "Set or clear a chef start", "C"),
            new EditorKey("Palette", "slot", "Pick a slot of the open category", "1-9"),
            new EditorKey("Palette", "category_next", "Next category", "Tab"),
            new EditorKey("Palette", "category_prev", "Previous category", "Shift+Tab"),
            new EditorKey("Palette", "item_prev", "Previous object in the category", "Q"),
            new EditorKey("Palette", "item_next", "Next object in the category", "E"),
            new EditorKey("Palette", "select", "Select tool: drop the brush", "V"),
            new EditorKey("Palette", "filter", "Filter the palette by name", "F"),
            new EditorKey("Edit", "undo", "Undo", "Ctrl+Z"),
            new EditorKey("Edit", "redo", "Redo", "Ctrl+Y", "Ctrl+Shift+Z"),
            new EditorKey("Level", "save", "Save", "Ctrl+S"),
            new EditorKey("Level", "test", "Test-play; the end of the round comes back here", "F5", "T"),
            new EditorKey("Level", "level", "Jump to the level settings: name, players, time, movement, addons, recipes", "L"),
            new EditorKey("Level", "new_recipe", "Make a custom recipe", "N"),
            new EditorKey("Level", "addons", "Choose the level's addons", "U"),
            new EditorKey("View", "inspector", "Show or hide the card next to the selection", "I"),
            new EditorKey("View", "keys", "Show these keys", "F1", "?"),
            new EditorKey("View", "grid", "Show or hide the grid", "G"),
            new EditorKey("View", "panels", "Collapse or expand the panels", "H"),
            new EditorKey("View", "back", "Back out: close, drop, deselect, drop the brush, then leave", "Esc"),
        };

        internal static EditorKey Find(string action)
        {
            foreach (EditorKey k in All)
            {
                if (k.Action == action)
                {
                    return k;
                }
            }
            return null;
        }

        internal static string Short(string action)
        {
            EditorKey k = Find(action);
            return k == null ? string.Empty : k.Short;
        }

        internal static List<string> Groups()
        {
            List<string> groups = new List<string>();
            foreach (EditorKey k in All)
            {
                if (!groups.Contains(k.Group))
                {
                    groups.Add(k.Group);
                }
            }
            return groups;
        }

        internal static string Markdown()
        {
            StringBuilder sb = new StringBuilder();
            sb.Append(DocsStart).Append('\n');
            sb.Append("| | Keys | Does |\n|---|---|---|\n");
            string last = null;
            foreach (EditorKey k in All)
            {
                sb.Append("| ").Append(k.Group == last ? string.Empty : "**" + k.Group + "**").Append(" | ");
                last = k.Group;
                for (int i = 0; i < k.Keys.Length; i++)
                {
                    if (i > 0)
                    {
                        sb.Append(", ");
                    }
                    sb.Append(IsKeyboard(k.Keys[i]) ? "`" + k.Keys[i] + "`" : k.Keys[i].ToLowerInvariant());
                }
                sb.Append(" | ").Append(k.Does).Append(" |\n");
            }
            sb.Append(DocsEnd);
            return sb.ToString();
        }

        internal static bool IsKeyboard(string key)
        {
            foreach (string mouse in new[] { "Mouse", "click", "drag", "Wheel", "edge", "selection" })
            {
                if (key.IndexOf(mouse, StringComparison.Ordinal) >= 0)
                {
                    return false;
                }
            }
            return true;
        }
    }
}

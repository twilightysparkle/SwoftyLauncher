using System;
using System.Collections.Generic;
using System.Text;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    using Content = Swofty.Overcooked2.Content.Content;

    internal sealed partial class LevelEditor
    {
        private sealed class MenuChoice
        {
            internal string Key;
            internal string Title;
            internal string Sub;
            internal string Section;
            internal bool Custom;
            internal bool Addon;
        }

        private RecipeSpec draft;
        private string draftOf;
        private int draftRow;
        private bool focusDraftName;
        private int addonRow;
        private int listRow;
        private Vector2 listScroll;
        private Vector2 addonScroll;
        private float listContentH = 600f;
        private float addonContentH = 80f;
        private bool listFollow;

        private void OpenRecipe(string id)
        {
            RecipeSpec existing = id == null ? null : model.Level.Layout.FindCustom(id);
            if (existing != null)
            {
                draft = existing.Clone();
                draftOf = id;
            }
            else
            {
                if (model.Level.Layout.CustomRecipes.Count >= LevelPlan.MaxRecipes)
                {
                    Toast("A level has at most " + LevelPlan.MaxRecipes + " custom recipes", true);
                    return;
                }
                draft = new RecipeSpec();
                draft.Name = string.Empty;
                draftOf = null;
                List<string> foods = Foods();
                draft.Parts.Add(new RecipePart(foods.Count > 0 ? foods[0] : "Fish", null));
            }
            draftRow = 0;
            focusDraftName = existing == null;
            modal = Modal.Recipe;
        }

        private void OpenAddons()
        {
            addonRow = 0;
            modal = Modal.Addons;
        }

        private void OpenRecipeList()
        {
            listRow = 0;
            modal = Modal.RecipeList;
        }

        private List<string> Foods()
        {
            List<string> foods = new List<string>();
            if (scan != null)
            {
                foreach (string item in scan.Ingredients.Keys)
                {
                    foreach (string b in Content.BuiltInIngredients)
                    {
                        if (string.Equals(b, item, StringComparison.OrdinalIgnoreCase) && !foods.Contains(b))
                        {
                            foods.Add(b);
                        }
                    }
                }
            }
            foreach (ContentEntry e in content)
            {
                if (e.Kind == ContentKind.Ingredient && !foods.Contains(e.Id))
                {
                    foods.Add(e.Id);
                }
            }
            if (draft != null)
            {
                foreach (RecipePart p in draft.Parts)
                {
                    if (p.Ingredient != null && !foods.Contains(p.Ingredient))
                    {
                        foods.Add(p.Ingredient);
                    }
                }
            }
            return foods;
        }

        private List<string> PrepsFor(string food)
        {
            List<string> preps = new List<string> { "raw" };
            ContentItem item = food != null && food.IndexOf('/') >= 0 ? Content.Find(food) : null;
            IngredientDefinition own = item == null ? null : item.Definition as IngredientDefinition;
            foreach (string p in model.Facts.PrepKinds.Keys)
            {
                if (preps.Contains(p))
                {
                    continue;
                }
                if (own != null && own.Preps.Count > 0 && !Contains(own.Preps, p))
                {
                    continue;
                }
                StationDefinition station = p.IndexOf('/') >= 0 ? RecipeCheck.StationFor(p) : null;
                if (station != null && station.Accepts.Count > 0 && !Contains(station.Accepts, food))
                {
                    continue;
                }
                preps.Add(p);
            }
            return preps;
        }

        private static bool Contains(IList<string> list, string value)
        {
            foreach (string s in list)
            {
                if (string.Equals(s, value, StringComparison.OrdinalIgnoreCase))
                {
                    return true;
                }
            }
            return false;
        }

        private string FoodTitle(string food)
        {
            return string.IsNullOrEmpty(food) ? "?" : model.Facts.Title(food);
        }

        private EditorIcon FoodIcon(string food)
        {
            EditorIcon icon;
            string node;
            if (food != null && model.Facts.ItemIngredient.TryGetValue(food, out node) && ingredientIcons.TryGetValue(node, out icon))
            {
                return icon;
            }
            List<string> makes;
            if (food != null && model.Facts.ItemMakes.TryGetValue(food, out makes))
            {
                foreach (string m in makes)
                {
                    if (ingredientIcons.TryGetValue(m, out icon))
                    {
                        return icon;
                    }
                }
            }
            return food != null && ingredientIcons.TryGetValue(food, out icon) ? icon : IconFor("crate", food);
        }

        private void StepFood(int part, int by)
        {
            if (part < 0 || part >= draft.Parts.Count)
            {
                return;
            }
            List<string> foods = Foods();
            if (foods.Count == 0)
            {
                return;
            }
            RecipePart p = draft.Parts[part];
            int at = Math.Max(0, foods.IndexOf(p.Ingredient));
            p.Ingredient = foods[((at + by) % foods.Count + foods.Count) % foods.Count];
            if (!PrepsFor(p.Ingredient).Contains(p.PrepOrRaw))
            {
                p.Prep = null;
            }
        }

        private void StepPrep(int part, int by)
        {
            if (part < 0 || part >= draft.Parts.Count)
            {
                return;
            }
            RecipePart p = draft.Parts[part];
            List<string> preps = PrepsFor(p.Ingredient);
            int at = Math.Max(0, preps.IndexOf(p.PrepOrRaw));
            string next = preps[((at + by) % preps.Count + preps.Count) % preps.Count];
            p.Prep = next == "raw" ? null : next;
        }

        private void AddPart()
        {
            if (draft.Parts.Count >= RecipeSpec.MaxParts)
            {
                Toast("A recipe has at most " + RecipeSpec.MaxParts + " parts", true);
                return;
            }
            List<string> foods = Foods();
            string food = draft.Parts.Count > 0 ? draft.Parts[draft.Parts.Count - 1].Ingredient : foods.Count > 0 ? foods[0] : "Fish";
            draft.Parts.Add(new RecipePart(food, null));
            draftRow = draft.Parts.Count - 1;
        }

        private void RemovePart(int part)
        {
            if (draft.Parts.Count <= 1 || part < 0 || part >= draft.Parts.Count)
            {
                return;
            }
            draft.Parts.RemoveAt(part);
            draftRow = Math.Min(draftRow, draft.Parts.Count - 1);
        }

        private List<string> DraftProblems()
        {
            RecipeSpec probe = draft.Clone();
            probe.Id = draftOf ?? "draft";
            probe.Name = (probe.Name ?? string.Empty).Trim();
            return model.SpecMissing(probe);
        }

        private string NewRecipeId(string name)
        {
            StringBuilder sb = new StringBuilder();
            foreach (char c in name.ToLowerInvariant())
            {
                if ((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9'))
                {
                    sb.Append(c);
                }
                else if (sb.Length > 0 && sb[sb.Length - 1] != '-')
                {
                    sb.Append('-');
                }
            }
            string stem = sb.ToString().Trim('-');
            if (stem.Length == 0)
            {
                stem = "recipe";
            }
            if (stem.Length > 32)
            {
                stem = stem.Substring(0, 32).Trim('-');
            }
            string id = stem;
            for (int n = 2; model.Level.Layout.FindCustom(id) != null || model.Facts.BaseRecipes.Contains(id); n++)
            {
                id = stem + "-" + n;
            }
            return id;
        }

        private void SaveDraft()
        {
            draft.Name = (draft.Name ?? string.Empty).Trim();
            if (draft.Name.Length == 0)
            {
                Toast("Give the recipe a name first", true);
                focusDraftName = true;
                return;
            }
            RecipeSpec saved = draft.Clone();
            string of = draftOf;
            saved.Id = of ?? NewRecipeId(saved.Name);
            model.Change(() =>
            {
                List<RecipeSpec> specs = model.Level.Layout.CustomRecipes;
                int at = of == null ? -1 : specs.FindIndex(s => s.Id == of);
                if (at >= 0)
                {
                    specs[at] = saved;
                }
                else
                {
                    specs.Add(saved);
                }
                List<LevelRecipe> menu = model.Level.Layout.Recipes;
                if (!menu.Exists(m => m.Recipe == saved.Id))
                {
                    FillMenu(menu);
                    if (menu.Count < LevelPlan.MaxRecipes)
                    {
                        LevelRecipe r = new LevelRecipe();
                        r.Recipe = saved.Id;
                        menu.Add(r);
                    }
                }
                foreach (RecipePart p in saved.Parts)
                {
                    model.NeedAddon(p.Ingredient);
                    model.NeedAddon(p.Prep);
                }
                return true;
            });
            modal = Modal.None;
            Toast(of == null ? saved.Name + " is on the menu" : saved.Name + " saved", false);
        }

        private void DeleteDraft()
        {
            string of = draftOf;
            string name = draft.Name;
            model.Change(() =>
            {
                int n = model.Level.Layout.CustomRecipes.RemoveAll(s => s.Id == of);
                model.Level.Layout.Recipes.RemoveAll(m => m.Recipe == of);
                return n > 0;
            });
            modal = Modal.None;
            Toast(name + " deleted. Ctrl+Z brings it back", false);
        }

        private void FillMenu(List<LevelRecipe> menu)
        {
            if (menu.Count > 0)
            {
                return;
            }
            foreach (string order in model.Facts.BaseRecipes)
            {
                LevelRecipe r = new LevelRecipe();
                r.Order = order;
                menu.Add(r);
            }
        }

        private void RecipeKeys()
        {
            if (typing)
            {
                if (Input.GetKeyDown(KeyCode.Escape) || Input.GetKeyDown(KeyCode.Return) || Input.GetKeyDown(KeyCode.KeypadEnter) || Input.GetKeyDown(KeyCode.Tab))
                {
                    dropFocus = true;
                }
                return;
            }
            bool shift = Shift;
            if (Input.GetKeyDown(KeyCode.Escape))
            {
                modal = Modal.None;
            }
            else if (Input.GetKeyDown(KeyCode.Return) || Input.GetKeyDown(KeyCode.KeypadEnter))
            {
                SaveDraft();
            }
            else if (Input.GetKeyDown(KeyCode.Tab))
            {
                focusDraftName = true;
            }
            else if (Input.GetKeyDown(KeyCode.UpArrow))
            {
                draftRow = Math.Max(0, draftRow - 1);
            }
            else if (Input.GetKeyDown(KeyCode.DownArrow))
            {
                draftRow = Math.Min(draft.Parts.Count - 1, draftRow + 1);
            }
            else if (Input.GetKeyDown(KeyCode.LeftArrow) || Input.GetKeyDown(KeyCode.RightArrow))
            {
                int by = Input.GetKeyDown(KeyCode.LeftArrow) ? -1 : 1;
                if (shift)
                {
                    StepPrep(draftRow, by);
                }
                else
                {
                    StepFood(draftRow, by);
                }
            }
            else if (Input.GetKeyDown(KeyCode.Insert) || Input.GetKeyDown(KeyCode.Equals) || Input.GetKeyDown(KeyCode.KeypadPlus))
            {
                AddPart();
            }
            else if (Input.GetKeyDown(KeyCode.Delete) || Input.GetKeyDown(KeyCode.Backspace))
            {
                RemovePart(draftRow);
            }
        }

        private int Picker(Rect r, string text, EditorIcon icon, string tipPrev, string tipNext, string keyPrev, string keyNext)
        {
            int step = 0;
            if (KeyButton(new Rect(r.x, r.y, 40f, r.height), "<", null, tipPrev, skin.Soft, keyPrev))
            {
                step = -1;
            }
            Rect mid = new Rect(r.x + 46f, r.y, r.width - 92f, r.height);
            GUI.Box(mid, GUIContent.none, skin.Field);
            float tx = mid.x + 10f;
            if (icon != null)
            {
                icon.Draw(new Rect(mid.x + 8f, mid.y + (mid.height - 30f) / 2f, 30f, 30f));
                tx = mid.x + 44f;
            }
            FitLabel(new Rect(tx, mid.y, mid.xMax - 10f - tx, mid.height), text, Aligned(skin.LabelBold, icon != null ? TextAnchor.MiddleLeft : TextAnchor.MiddleCenter));
            if (KeyButton(new Rect(r.xMax - 40f, r.y, 40f, r.height), ">", null, tipNext, skin.Soft, keyNext))
            {
                step = 1;
            }
            return step;
        }

        private int Stepper(Rect r, string value, string tipLess, string tipMore)
        {
            int step = 0;
            if (KeyButton(new Rect(r.x, r.y, 40f, r.height), "-", null, tipLess, skin.Soft))
            {
                step = -1;
            }
            GUI.Label(new Rect(r.x + 44f, r.y, r.width - 88f, r.height), value, Aligned(skin.CardTitle, TextAnchor.MiddleCenter));
            if (KeyButton(new Rect(r.xMax - 40f, r.y, 40f, r.height), "+", null, tipMore, skin.Soft))
            {
                step = 1;
            }
            return step;
        }

        private float RecipeHeight()
        {
            float h = 374f + draft.Parts.Count * 56f + (draft.Parts.Count < RecipeSpec.MaxParts ? 52f : 0f);
            float w = Math.Min(W - 80f, 940f) - 64f;
            List<string> problems = DraftProblems();
            if (problems.Count == 0)
            {
                h += 26f;
            }
            foreach (string p in problems)
            {
                h += skin.Problem.CalcHeight(new GUIContent("! " + p), w) + 4f;
            }
            return Math.Max(520f, h);
        }

        private void RecipeGui()
        {
            Rect r = ModalRect(940f, RecipeHeight());
            GUI.Box(r, GUIContent.none, skin.Modal);
            float x = r.x + 32f;
            float w = r.width - 64f;
            float y = r.y + 22f;
            GUI.Label(new Rect(x, y, w - 220f, 48f), draftOf == null ? "NEW RECIPE" : "EDIT RECIPE", Aligned(skin.Big, TextAnchor.MiddleLeft));
            if (ModalClose(r, "CANCEL", "Close without saving"))
            {
                modal = Modal.None;
                GUIUtility.ExitGUI();
            }
            y += 62f;
            GUI.Label(new Rect(x, y, 70f, 44f), "NAME", Aligned(skin.Heading, TextAnchor.MiddleLeft));
            Rect nameRect = new Rect(x + 74f, y, Math.Min(360f, w * 0.45f), 44f);
            NoteField(nameRect);
            GUI.SetNextControlName("swofty.recipe-name");
            draft.Name = GUI.TextField(nameRect, draft.Name ?? string.Empty, 40, skin.FieldLine);
            Tip(nameRect, "What players see on the order", "Tab");
            if (focusDraftName)
            {
                GUI.FocusControl("swofty.recipe-name");
                focusDraftName = false;
            }
            if (string.IsNullOrEmpty(draft.Name) && GUI.GetNameOfFocusedControl() != "swofty.recipe-name")
            {
                GUI.Label(new Rect(nameRect.x + 12f, nameRect.y, nameRect.width - 24f, nameRect.height), "Taco, Fish Soup, ...", skin.Placeholder);
            }
            float sx = nameRect.xMax + 24f;
            GUIStyle head = Aligned(skin.Heading, TextAnchor.MiddleLeft);
            float sw = head.CalcSize(new GUIContent("SERVED ON")).x + 10f;
            GUI.Label(new Rect(sx, y, sw, 44f), "SERVED ON", head);
            List<string> dishes = new List<string>(Content.Containers);
            int dish = Picker(new Rect(sx + sw, y, x + w - sx - sw, 44f), KitchenFacts.Pretty(draft.Container), null, "Previous dish", "Next dish", null, null);
            if (dish != 0 && dishes.Count > 0)
            {
                int at = Math.Max(0, dishes.IndexOf(draft.Container));
                draft.Container = dishes[((at + dish) % dishes.Count + dishes.Count) % dishes.Count];
                GUIUtility.ExitGUI();
            }
            y += 58f;
            Heading(new Rect(x, y, w, 28f), "PARTS (" + draft.Parts.Count + " OF " + RecipeSpec.MaxParts + ")");
            y += 34f;
            float foodW = Math.Min(340f, (w - 40f - 56f - 32f) * 0.56f);
            float prepW = w - 40f - 56f - 32f - foodW;
            for (int i = 0; i < draft.Parts.Count; i++)
            {
                RecipePart p = draft.Parts[i];
                Rect row = new Rect(x - 8f, y - 4f, w + 16f, 52f);
                if (i == draftRow)
                {
                    GUI.Box(row, GUIContent.none, skin.TileOn);
                }
                if (GUI.Button(new Rect(x - 8f, y - 4f, 40f, 52f), GUIContent.none, GUIStyle.none))
                {
                    draftRow = i;
                }
                GUI.Label(new Rect(x, y, 32f, 44f), (i + 1).ToString(), Aligned(skin.CardTitle, TextAnchor.MiddleCenter));
                int part = i;
                int food = Picker(new Rect(x + 40f, y, foodW, 44f), FoodTitle(p.Ingredient), FoodIcon(p.Ingredient), "Previous ingredient", "Next ingredient", i == draftRow ? "Left" : null, i == draftRow ? "Right" : null);
                if (food != 0)
                {
                    draftRow = part;
                    StepFood(part, food);
                    GUIUtility.ExitGUI();
                }
                int prep = Picker(new Rect(x + 40f + foodW + 16f, y, prepW, 44f), model.Facts.PrepTitle(p.Prep), null, "Previous prep", "Next prep", i == draftRow ? "Shift+Left" : null, i == draftRow ? "Shift+Right" : null);
                if (prep != 0)
                {
                    draftRow = part;
                    StepPrep(part, prep);
                    GUIUtility.ExitGUI();
                }
                if (draft.Parts.Count > 1 && KeyButton(new Rect(x + w - 44f, y, 44f, 44f), "X", null, "Take this part out", skin.Soft, i == draftRow ? "Del" : null))
                {
                    RemovePart(part);
                    GUIUtility.ExitGUI();
                }
                y += 56f;
            }
            if (draft.Parts.Count < RecipeSpec.MaxParts)
            {
                if (KeyButton(new Rect(x + 40f, y, 240f, 42f), "+ ADD A PART", "Ins", "Another ingredient for the dish", skin.Soft))
                {
                    AddPart();
                    GUIUtility.ExitGUI();
                }
                y += 52f;
            }
            y += 6f;
            float half = (w - 24f) / 2f;
            GUI.Label(new Rect(x, y, 90f, 44f), "SCORE", head);
            int score = Stepper(new Rect(x + 96f, y, Math.Min(220f, half - 96f), 44f), draft.Score.ToString(), "10 points less", "10 points more");
            if (score != 0)
            {
                draft.Score = Mathf.Clamp(draft.Score + score * 10, RecipeSpec.MinScore, RecipeSpec.MaxScore);
                GUIUtility.ExitGUI();
            }
            float tx = x + half + 24f;
            float tl = head.CalcSize(new GUIContent("ORDER TIME")).x + 12f;
            GUI.Label(new Rect(tx, y, tl, 44f), "ORDER TIME", head);
            int time = Stepper(new Rect(tx + tl, y, Math.Min(220f, half - tl), 44f), draft.Time + "s", "10 seconds less", "10 seconds more");
            if (time != 0)
            {
                draft.Time = Mathf.Clamp(draft.Time + time * 10, RecipeSpec.MinTime, RecipeSpec.MaxTime);
                GUIUtility.ExitGUI();
            }
            y += 56f;
            Heading(new Rect(x, y, w, 28f), "CHECKS");
            y += 32f;
            float footY = r.yMax - 80f;
            List<string> problems = DraftProblems();
            if (problems.Count == 0)
            {
                GUI.Label(new Rect(x, y, w, 26f), "This kitchen can make it.", Aligned(skin.Good, TextAnchor.MiddleLeft));
            }
            else
            {
                foreach (string p in problems)
                {
                    string text = "! " + p;
                    float h = skin.Problem.CalcHeight(new GUIContent(text), w);
                    if (y + h > footY - 4f)
                    {
                        break;
                    }
                    GUI.Label(new Rect(x, y, w, h), text, skin.Problem);
                    y += h + 4f;
                }
            }
            float bx = x;
            float bw = ButtonWidth("SAVE RECIPE", "Enter", skin.Button);
            if (KeyButton(new Rect(bx, footY, bw, 48f), "SAVE RECIPE", "Enter", "Save it and put it on the menu", skin.Button))
            {
                SaveDraft();
                GUIUtility.ExitGUI();
            }
            bx += bw + 12f;
            if (draftOf != null)
            {
                float dw = ButtonWidth("DELETE", null, skin.Danger);
                if (KeyButton(new Rect(bx, footY, dw, 48f), "DELETE", null, "Delete the recipe and take it off the menu", skin.Danger))
                {
                    DeleteDraft();
                    GUIUtility.ExitGUI();
                }
                bx += dw + 12f;
            }
            KeyRow(new Rect(bx + 12f, footY, x + w - bx - 12f, 48f), skin.KeyCap, skin.Small, new[] { "Up Down", "part" }, new[] { "Left Right", "food" }, new[] { "Shift", "prep" }, new[] { "Del", "remove" });
        }

        private List<string> ContentAddons()
        {
            List<string> ids = new List<string>();
            foreach (ContentEntry e in content)
            {
                if (!ids.Contains(e.Addon))
                {
                    ids.Add(e.Addon);
                }
            }
            foreach (LevelAddon a in model.Level.Addons)
            {
                if (!ids.Contains(a.Id))
                {
                    ids.Add(a.Id);
                }
            }
            return ids;
        }

        private string AddonSummary(string id)
        {
            int[] n = new int[7];
            foreach (ContentEntry e in content)
            {
                if (e.Addon == id)
                {
                    n[(int)e.Kind]++;
                }
            }
            string[][] words =
            {
                new[] { "food", "foods" }, new[] { "station", "stations" }, new[] { "recipe", "recipes" }, new[] { "movement", "movements" },
                new[] { "floor", "floors" }, new[] { "pickup", "pickups" }, new[] { "animation", "animations" },
            };
            List<string> parts = new List<string>();
            for (int i = 0; i < n.Length; i++)
            {
                if (n[i] > 0)
                {
                    parts.Add(n[i] + " " + words[i][n[i] == 1 ? 0 : 1]);
                }
            }
            return parts.Count == 0 ? "No level content" : string.Join(", ", parts.ToArray());
        }

        private string AddonName(string id)
        {
            LevelAddon listed = model.Level.FindAddon(id);
            if (listed != null && !string.IsNullOrEmpty(listed.Name))
            {
                return listed.Name;
            }
            ContentEntry e = content.Find(c => c.Addon == id);
            return e != null ? e.AddonName : id;
        }

        private void ToggleAddon(string id)
        {
            LevelAddon have = model.Level.FindAddon(id);
            string name = AddonName(id);
            if (have != null)
            {
                int uses = model.AddonUses(id);
                if (uses > 0)
                {
                    Toast(name + " is used " + uses + (uses == 1 ? " time" : " times") + " in this level. Take those out first", true);
                    return;
                }
                model.Change(() => model.Level.Addons.RemoveAll(a => a.Id == id) > 0);
                return;
            }
            LevelAddon add = AddonFor(id);
            if (add == null)
            {
                Toast(name + " isn't loaded", true);
                return;
            }
            if (model.Level.Addons.Count >= LevelFile.MaxAddons)
            {
                Toast("A level uses at most " + LevelFile.MaxAddons + " addons", true);
                return;
            }
            model.Change(() =>
            {
                model.Level.Addons.Add(add);
                return true;
            });
        }

        private void AddonKeys()
        {
            List<string> ids = ContentAddons();
            if (Input.GetKeyDown(KeyCode.Escape) || Pressed("addons"))
            {
                modal = Modal.None;
            }
            else if (Input.GetKeyDown(KeyCode.UpArrow))
            {
                addonRow = Math.Max(0, addonRow - 1);
            }
            else if (Input.GetKeyDown(KeyCode.DownArrow))
            {
                addonRow = Math.Min(Math.Max(0, ids.Count - 1), addonRow + 1);
            }
            else if ((Input.GetKeyDown(KeyCode.Space) || Input.GetKeyDown(KeyCode.Return) || Input.GetKeyDown(KeyCode.KeypadEnter)) && addonRow < ids.Count)
            {
                ToggleAddon(ids[addonRow]);
            }
        }

        private void AddonsGui()
        {
            Rect r = ModalRect(880f, Math.Max(400f, 270f + Math.Max(addonContentH, 80f)));
            GUI.Box(r, GUIContent.none, skin.Modal);
            float x = r.x + 32f;
            float w = r.width - 64f;
            float y = r.y + 22f;
            GUI.Label(new Rect(x, y, w - 200f, 48f), "ADDONS", Aligned(skin.Big, TextAnchor.MiddleLeft));
            if (ModalClose(r, "DONE", "Back to the kitchen"))
            {
                modal = Modal.None;
                GUIUtility.ExitGUI();
            }
            y += 62f;
            const string intro = "Turn an addon on to use its foods, stations, recipes and movement in this level. Players need the same addons to play it; the Levels tab offers them from Discover.";
            float ih = skin.Small.CalcHeight(new GUIContent(intro), w);
            GUI.Label(new Rect(x, y, w, ih), intro, skin.Small);
            y += ih + 14f;
            List<string> ids = ContentAddons();
            List<MissingAddon> missing = LevelAddons.Missing(model.Level, Runtime.Addons);
            Rect list = new Rect(x - 8f, y, w + 16f, r.yMax - 80f - y);
            float cw = list.width - 18f;
            addonScroll = GUI.BeginScrollView(list, addonScroll, new Rect(0, 0, cw, Math.Max(list.height, addonContentH)), false, false, GUIStyle.none, GUI.skin.verticalScrollbar);
            tipClip = list;
            float ry = 0f;
            if (ids.Count == 0)
            {
                const string none = "No addon with level content is loaded. Install one from Discover in Swofty Launcher (Taco Stand is a good start), then open the editor again.";
                float h = skin.Label.CalcHeight(new GUIContent(none), cw - 16f);
                GUI.Label(new Rect(8f, 8f, cw - 16f, h), none, skin.Label);
                ry = h + 16f;
            }
            for (int i = 0; i < ids.Count; i++)
            {
                string id = ids[i];
                LevelAddon listed = model.Level.FindAddon(id);
                MissingAddon gone = missing.Find(m => m.Wanted.Id == id);
                Rect row = new Rect(0f, ry, cw, 72f);
                GUI.Box(row, GUIContent.none, i == addonRow ? skin.TileOn : skin.Tile);
                bool on = listed != null;
                string id2 = id;
                if (KeyButton(new Rect(row.x + 12f, row.y + 14f, 92f, 44f), on ? "ON" : "OFF", null, on ? "Take it off the level" : "Use it in this level", on ? skin.Selected : skin.Soft, i == addonRow ? "Space" : null))
                {
                    addonRow = i;
                    ToggleAddon(id2);
                    GUIUtility.ExitGUI();
                }
                float tx = row.x + 120f;
                float tw = row.xMax - 12f - tx;
                AddonInfo info = null;
                foreach (AddonInfo a in Runtime.Addons)
                {
                    if (a.Id == id && a.Loaded)
                    {
                        info = a;
                    }
                }
                string version = listed != null ? listed.Version : info != null ? info.Version : string.Empty;
                int uses = on ? model.AddonUses(id) : 0;
                string right = on ? (uses == 0 ? "not used yet" : "used " + uses + (uses == 1 ? " time" : " times")) : string.Empty;
                GUIStyle small = Aligned(skin.Small, TextAnchor.MiddleRight);
                float rw = right.Length == 0 ? 0f : small.CalcSize(new GUIContent(right)).x + 4f;
                FitLabel(new Rect(tx, row.y + 10f, tw - rw - 8f, 28f), AddonName(id) + "  " + version, Aligned(skin.LabelBold, TextAnchor.MiddleLeft));
                if (rw > 0f)
                {
                    GUI.Label(new Rect(row.xMax - 12f - rw, row.y + 10f, rw, 28f), right, small);
                }
                string line = gone != null ? (gone.Loaded == null ? "Not installed: get it from Discover in Swofty Launcher" : "You have " + gone.Loaded + "; this level wants " + gone.Wanted.Version + " or newer") : AddonSummary(id);
                FitLabel(new Rect(tx, row.y + 38f, tw, 24f), line, Aligned(gone != null ? skin.Problem : skin.Small, TextAnchor.MiddleLeft));
                ry += 80f;
            }
            GUI.EndScrollView();
            tipClip = Screenful;
            if (Event.current.type == EventType.Repaint)
            {
                addonContentH = ry;
            }
            KeyRow(new Rect(x, r.yMax - 66f, w, 40f), skin.KeyCap, skin.Small, new[] { "Up Down", "choose" }, new[] { "Space", "turn on or off" }, new[] { "Esc", "done" });
        }

        private List<MenuChoice> MenuChoices()
        {
            List<MenuChoice> list = new List<MenuChoice>();
            foreach (Recipe r in recipes)
            {
                MenuChoice c = new MenuChoice();
                c.Key = r.Order;
                c.Title = r.Title;
                c.Section = "THE GAME'S RECIPES FOR THIS KITCHEN";
                List<string> needs = new List<string>();
                foreach (string n in r.Needs)
                {
                    needs.Add(model.Facts.Title(n));
                }
                c.Sub = string.Join(", ", needs.ToArray());
                list.Add(c);
            }
            foreach (ContentEntry e in content)
            {
                if (e.Kind != ContentKind.Recipe)
                {
                    continue;
                }
                MenuChoice c = new MenuChoice();
                c.Key = e.Id;
                c.Title = e.Name;
                c.Addon = true;
                c.Section = "FROM ADDONS";
                RecipeSpec spec = e.Item.Definition as RecipeSpec;
                c.Sub = e.AddonName + (spec == null ? string.Empty : ": " + PartsText(spec));
                list.Add(c);
            }
            foreach (RecipeSpec spec in model.Level.Layout.CustomRecipes)
            {
                MenuChoice c = new MenuChoice();
                c.Key = spec.Id;
                c.Title = spec.Name;
                c.Custom = true;
                c.Section = "YOUR RECIPES";
                c.Sub = PartsText(spec);
                list.Add(c);
            }
            return list;
        }

        private string PartsText(RecipeSpec spec)
        {
            List<string> parts = new List<string>();
            foreach (RecipePart p in spec.Parts)
            {
                parts.Add(p.PrepOrRaw == "raw" ? FoodTitle(p.Ingredient) : model.Facts.PrepTitle(p.Prep).ToLowerInvariant() + " " + FoodTitle(p.Ingredient).ToLowerInvariant());
            }
            return string.Join(", ", parts.ToArray());
        }

        private bool OnMenu(string key)
        {
            List<LevelRecipe> menu = model.Level.Layout.Recipes;
            return menu.Count == 0 ? model.Facts.BaseRecipes.Contains(key) : menu.Exists(m => m.Key == key);
        }

        private void AddToMenu(MenuChoice c)
        {
            if (OnMenu(c.Key))
            {
                return;
            }
            if (model.Level.Layout.Recipes.Count >= LevelPlan.MaxRecipes)
            {
                Toast("A level has at most " + LevelPlan.MaxRecipes + " recipes", true);
                return;
            }
            model.Change(() =>
            {
                List<LevelRecipe> menu = model.Level.Layout.Recipes;
                FillMenu(menu);
                if (menu.Exists(m => m.Key == c.Key) || menu.Count >= LevelPlan.MaxRecipes)
                {
                    return true;
                }
                LevelRecipe r = new LevelRecipe();
                if (c.Custom || c.Addon)
                {
                    r.Recipe = c.Key;
                }
                else
                {
                    r.Order = c.Key;
                }
                menu.Add(r);
                model.NeedAddon(c.Key);
                return true;
            });
            Toast(c.Title + " is on the menu", false);
        }

        private void RecipeListKeys()
        {
            List<MenuChoice> choices = MenuChoices();
            if (Input.GetKeyDown(KeyCode.Escape))
            {
                modal = Modal.None;
            }
            else if (Pressed("new_recipe"))
            {
                OpenRecipe(null);
            }
            else if (Input.GetKeyDown(KeyCode.UpArrow))
            {
                listRow = Math.Max(0, listRow - 1);
                listFollow = true;
            }
            else if (Input.GetKeyDown(KeyCode.DownArrow))
            {
                listRow = Math.Min(Math.Max(0, choices.Count - 1), listRow + 1);
                listFollow = true;
            }
            else if ((Input.GetKeyDown(KeyCode.Return) || Input.GetKeyDown(KeyCode.KeypadEnter) || Input.GetKeyDown(KeyCode.Space)) && listRow < choices.Count)
            {
                AddToMenu(choices[listRow]);
            }
        }

        private void RecipeListGui()
        {
            Rect r = ModalRect(900f, 820f);
            GUI.Box(r, GUIContent.none, skin.Modal);
            float x = r.x + 32f;
            float w = r.width - 64f;
            float y = r.y + 22f;
            GUI.Label(new Rect(x, y, w - 200f, 48f), "ADD A RECIPE", Aligned(skin.Big, TextAnchor.MiddleLeft));
            if (ModalClose(r, "DONE", "Back to the kitchen"))
            {
                modal = Modal.None;
                GUIUtility.ExitGUI();
            }
            y += 64f;
            List<MenuChoice> choices = MenuChoices();
            Rect list = new Rect(x - 8f, y, w + 16f, r.yMax - 84f - y);
            float cw = list.width - 18f;
            float selY = 0f;
            listScroll = GUI.BeginScrollView(list, listScroll, new Rect(0, 0, cw, Math.Max(list.height, listContentH)), false, false, GUIStyle.none, GUI.skin.verticalScrollbar);
            tipClip = list;
            float ry = 0f;
            string section = null;
            for (int i = 0; i < choices.Count; i++)
            {
                MenuChoice c = choices[i];
                if (c.Section != section)
                {
                    section = c.Section;
                    Heading(new Rect(8f, ry + 4f, cw - 16f, 28f), section);
                    ry += 38f;
                }
                if (i == listRow)
                {
                    selY = ry;
                }
                Rect row = new Rect(0f, ry, cw, 64f);
                GUI.Box(row, GUIContent.none, i == listRow ? skin.TileOn : skin.Tile);
                float ix = Icons(row.x + 12f, row.y + 20f, c.Key, 4);
                float tx = Math.Max(row.x + 12f + 4f * 26f, ix) + 10f;
                bool on = OnMenu(c.Key);
                float bw = 120f;
                FitLabel(new Rect(tx, row.y + 6f, row.xMax - bw - 24f - tx, 28f), c.Title, Aligned(skin.LabelBold, TextAnchor.MiddleLeft));
                FitLabel(new Rect(tx, row.y + 34f, row.xMax - bw - 24f - tx, 24f), c.Sub ?? string.Empty, Aligned(skin.Small, TextAnchor.MiddleLeft));
                Rect b = new Rect(row.xMax - 12f - bw, row.y + 10f, bw, 44f);
                if (on)
                {
                    GUI.Label(b, "ON THE MENU", Aligned(skin.Good, TextAnchor.MiddleCenter));
                }
                else
                {
                    MenuChoice pick = c;
                    int at = i;
                    if (KeyButton(b, "ADD", i == listRow ? "Enter" : null, "Put " + c.Title + " on the menu", skin.Button))
                    {
                        listRow = at;
                        AddToMenu(pick);
                        GUIUtility.ExitGUI();
                    }
                }
                ry += 72f;
            }
            ry += 4f;
            if (KeyButton(new Rect(8f, ry, 320f, 44f), "+ NEW CUSTOM RECIPE", "N", "Make a recipe of your own", skin.Soft))
            {
                OpenRecipe(null);
                GUIUtility.ExitGUI();
            }
            ry += 54f;
            GUI.EndScrollView();
            tipClip = Screenful;
            if (Event.current.type == EventType.Layout && listFollow)
            {
                listFollow = false;
                if (selY < listScroll.y)
                {
                    listScroll.y = Math.Max(0f, selY - 40f);
                }
                else if (selY + 64f > listScroll.y + list.height)
                {
                    listScroll.y = selY + 64f - list.height + 8f;
                }
            }
            if (Event.current.type == EventType.Repaint)
            {
                listContentH = ry;
            }
            KeyRow(new Rect(x, r.yMax - 66f, w, 40f), skin.KeyCap, skin.Small, new[] { "Up Down", "choose" }, new[] { "Enter", "add" }, new[] { "N", "new custom recipe" }, new[] { "Esc", "done" });
        }
    }
}

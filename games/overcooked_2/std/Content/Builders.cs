using System;
using System.Collections.Generic;
using UnityEngine;

namespace Swofty.Overcooked2.Content
{
    /// <summary>What every content builder sets. Each call returns the builder, so calls chain.</summary>
    public abstract class ContentBuilder<TSelf> where TSelf : ContentBuilder<TSelf>
    {
        internal ContentBuilder(ContentItem item)
        {
            Item = item;
        }

        /// <summary>The item being built. It is published, with its <see cref="ContentItem.Number"/>, when the addon's Load returns.</summary>
        public ContentItem Item { get; private set; }

        /// <summary>The name players see.</summary>
        public TSelf Name(string name)
        {
            Open();
            Item.Name = string.IsNullOrEmpty(name) ? Item.LocalId : name;
            return (TSelf)this;
        }

        /// <summary>The editor palette section; the addon's name by default.</summary>
        public TSelf Category(string category)
        {
            Open();
            Item.Category = category;
            return (TSelf)this;
        }

        /// <summary>A PNG in the addon folder, square, 128 px or more.</summary>
        public TSelf Icon(string png)
        {
            Open();
            Item.IconPath = Paths.Relative(png, "Icon");
            return (TSelf)this;
        }

        internal void Open()
        {
            Item.Definition.CheckOpen();
        }

        internal static string Clean(string name)
        {
            return string.IsNullOrEmpty(name) ? null : name.Trim();
        }
    }

    /// <summary>Builds a new food. Give it a <see cref="Model"/> or <see cref="LooksLike"/>, and a <see cref="Crate"/> to place it.</summary>
    public sealed class IngredientBuilder : ContentBuilder<IngredientBuilder>
    {
        internal IngredientBuilder(ContentItem item)
            : base(item)
        {
        }

        private IngredientDefinition Def
        {
            get { return (IngredientDefinition)Item.Definition; }
        }

        /// <summary>An OBJ model (positions, UVs and normals) and its PNG texture from the addon folder.</summary>
        public IngredientBuilder Model(string obj, string png = null, float scale = 1f)
        {
            Open();
            Def.Model = Paths.Model(obj, png, scale);
            return this;
        }

        /// <summary>Borrow a built-in ingredient's model, for example "Tomato"; tint it with <see cref="Tint"/>.</summary>
        public IngredientBuilder LooksLike(string builtIn)
        {
            Open();
            Def.LooksLike = builtIn;
            return this;
        }

        /// <summary>A colour over the model, "#rrggbb".</summary>
        public IngredientBuilder Tint(string hex)
        {
            Open();
            Def.Tint = Paths.Colour(hex, "Tint");
            return this;
        }

        /// <summary>It comes from a crate the editor can place. The lid shows <paramref name="lidPng"/>, or the icon.</summary>
        public IngredientBuilder Crate(string lidPng = null)
        {
            Open();
            Def.HasCrate = true;
            Def.CrateIcon = lidPng == null ? null : Paths.Relative(lidPng, "Crate");
            Item.Placeable = true;
            return this;
        }

        /// <summary>
        /// The preps it takes: built-in names ("chopped", "fried", "boiled"), this addon's station preps by local id
        /// ("toasted" is "&lt;addon id&gt;/toasted"), or another addon's by full id.
        /// </summary>
        public IngredientBuilder Preps(params string[] preps)
        {
            Open();
            foreach (string p in preps ?? new string[0])
            {
                string id = Clean(p);
                if (string.IsNullOrEmpty(id) || string.Equals(id, "raw", StringComparison.OrdinalIgnoreCase))
                {
                    continue;
                }
                if (!Def.PrepList.Contains(id))
                {
                    Def.PrepList.Add(id);
                }
            }
            return this;
        }

        /// <summary>The model it shows once it has this prep, when it should look different.</summary>
        public IngredientBuilder PreparedModel(string prep, string obj, string png = null, float scale = 1f)
        {
            Open();
            Def.PreparedModelMap[Clean(prep) ?? "raw"] = Paths.Model(obj, png, scale);
            return this;
        }
    }

    /// <summary>Builds a prop: scenery or a marker the editor places in a cell.</summary>
    public sealed class PropBuilder : ContentBuilder<PropBuilder>
    {
        internal PropBuilder(ContentItem item)
            : base(item)
        {
            Item.Placeable = true;
        }

        private PropDefinition Def
        {
            get { return (PropDefinition)Item.Definition; }
        }

        /// <summary>An OBJ model and its PNG texture. Without one the prop is an invisible marker.</summary>
        public PropBuilder Model(string obj, string png = null, float scale = 1f)
        {
            Open();
            Def.Model = Paths.Model(obj, png, scale);
            return this;
        }

        /// <summary>A colour over the model, "#rrggbb".</summary>
        public PropBuilder Tint(string hex)
        {
            Open();
            Def.Tint = Paths.Colour(hex, "Tint");
            return this;
        }

        /// <summary>Chefs can't walk through its cell; true by default.</summary>
        public PropBuilder Blocks(bool blocks = true)
        {
            Open();
            Def.Blocks = blocks;
            return this;
        }

        /// <summary>
        /// Runs on every machine for each one a level places, while the level loads, with the placed object and its
        /// cell (see <see cref="Kitchen"/>). An exception is logged and the level carries on.
        /// </summary>
        public PropBuilder OnPlaced(Action<GameObject, Cell> placed)
        {
            Open();
            Def.Placed += placed;
            return this;
        }
    }

    /// <summary>Builds a new cooking type on one of the game's station kinds.</summary>
    public sealed class StationBuilder : ContentBuilder<StationBuilder>
    {
        internal StationBuilder(ContentItem item)
            : base(item)
        {
            Def.Base = StationBase.Hob;
            Def.Time = 8f;
            Item.Placeable = true;
        }

        private StationDefinition Def
        {
            get { return (StationDefinition)Item.Definition; }
        }

        /// <summary>The game station it works like: a board you work by hand, or a hob, oven, fryer or mixer that cooks by itself.</summary>
        public StationBuilder On(StationBase kind)
        {
            Open();
            Def.Base = kind;
            return this;
        }

        /// <summary>The prep it gives, a local id ("toasted" becomes "&lt;addon id&gt;/toasted"), and its display name.</summary>
        public StationBuilder Prep(string localPrep, string displayName = null)
        {
            Open();
            string problem = ContentRegistry.LocalIdProblem(localPrep);
            if (problem != null)
            {
                throw new ArgumentException(problem, "localPrep");
            }
            Def.Prep = Item.Addon + "/" + localPrep;
            Def.PrepName = string.IsNullOrEmpty(displayName) ? localPrep : displayName;
            return this;
        }

        /// <summary>Seconds to finish one item: of chopping on a board, of cooking on the others. The progress bar fills over it.</summary>
        public StationBuilder Time(float seconds)
        {
            Open();
            Def.Time = seconds;
            return this;
        }

        /// <summary>Its own OBJ model and PNG texture, drawn on the base station's worktop (a griddle on a counter).</summary>
        public StationBuilder Model(string obj, string png = null, float scale = 1f)
        {
            Open();
            Def.Model = Paths.Model(obj, png, scale);
            return this;
        }

        /// <summary>A colour over the base station's model, "#rrggbb".</summary>
        public StationBuilder Tint(string hex)
        {
            Open();
            Def.Tint = Paths.Colour(hex, "Tint");
            return this;
        }

        /// <summary>Only these ingredients go on it (built-in names or content ids); every ingredient that lists its prep without this.</summary>
        public StationBuilder Accepts(params string[] ingredients)
        {
            Open();
            foreach (string i in ingredients ?? new string[0])
            {
                string id = Clean(i);
                if (!string.IsNullOrEmpty(id) && !Def.AcceptList.Contains(id))
                {
                    Def.AcceptList.Add(id);
                }
            }
            return this;
        }
    }

    /// <summary>Builds a recipe: the same spec a level's custom recipes use.</summary>
    public sealed class RecipeBuilder : ContentBuilder<RecipeBuilder>
    {
        internal RecipeBuilder(ContentItem item)
            : base(item)
        {
            Spec.Id = item.Id;
            Spec.Name = item.LocalId;
        }

        /// <summary>The spec so far.</summary>
        public RecipeSpec Spec
        {
            get { return (RecipeSpec)Item.Definition; }
        }

        /// <summary>The dish: "plate" by default; see <see cref="Content.Containers"/>.</summary>
        public RecipeBuilder Container(string container)
        {
            Open();
            Spec.Container = BuiltIns.Canonical(BuiltIns.Containers, container) ?? container;
            return this;
        }

        /// <summary>
        /// An ingredient and its prep: this addon's local ids ("tortilla", "toasted"), built-in names ("Meat", "fried"),
        /// or another addon's full ids. A local id this addon registers wins over a built-in of the same name. Leave
        /// the prep out for as it comes from the crate.
        /// </summary>
        public RecipeBuilder Part(string ingredient, string prep = null)
        {
            Open();
            string p = Clean(prep);
            Spec.Parts.Add(new RecipePart(Clean(ingredient), string.Equals(p, "raw", StringComparison.OrdinalIgnoreCase) ? null : p));
            return this;
        }

        /// <summary>Points for serving it; 20 by default.</summary>
        public RecipeBuilder Score(int points)
        {
            Open();
            Spec.Score = points;
            return this;
        }

        /// <summary>Seconds the order waits; 60 by default.</summary>
        public RecipeBuilder Time(int seconds)
        {
            Open();
            Spec.Time = seconds;
            return this;
        }

        internal void SyncName()
        {
            Spec.Name = Item.Name;
        }
    }

    /// <summary>Builds a movement type. Multipliers are relative to the game's own handling (1).</summary>
    public sealed class MovementBuilder : ContentBuilder<MovementBuilder>
    {
        internal MovementBuilder(ContentItem item)
            : base(item)
        {
        }

        private MovementDefinition Def
        {
            get { return (MovementDefinition)Item.Definition; }
        }

        /// <summary>For the whole level: a level picks it as its movement. This is the default.</summary>
        public MovementBuilder LevelWide()
        {
            Open();
            Def.Use = MovementUse.LevelWide;
            Def.Duration = 0f;
            Item.Kind = ContentKind.Movement;
            Item.Placeable = false;
            return this;
        }

        /// <summary>A floor tile the editor places; chefs on it get the movement. Tinted, or textured with a PNG.</summary>
        public MovementBuilder Surface(string tint = null, string png = null)
        {
            Open();
            Def.Use = MovementUse.Surface;
            Def.Duration = 0f;
            Def.Tint = tint == null ? null : Paths.Colour(tint, "Surface");
            Def.Model = png == null ? null : Paths.Model(null, png, 1f);
            Item.Kind = ContentKind.Surface;
            Item.Placeable = true;
            return this;
        }

        /// <summary>An item the editor places; the chef who picks it up gets the movement for <paramref name="seconds"/>. It comes back after <see cref="Respawn"/>.</summary>
        public MovementBuilder Pickup(float seconds, string obj = null, string png = null, float scale = 1f)
        {
            Open();
            Def.Use = MovementUse.Pickup;
            Def.Duration = seconds;
            Def.Model = obj == null && png == null ? null : Paths.Model(obj, png, scale);
            Item.Kind = ContentKind.Pickup;
            Item.Placeable = true;
            return this;
        }

        /// <summary>Seconds before a used pickup appears again; 10 by default.</summary>
        public MovementBuilder Respawn(float seconds)
        {
            Open();
            Def.Respawn = seconds;
            return this;
        }

        /// <summary>Running speed.</summary>
        public MovementBuilder Speed(float multiplier)
        {
            Open();
            Def.Speed = multiplier;
            return this;
        }

        /// <summary>How quickly chefs turn to face where they run.</summary>
        public MovementBuilder Acceleration(float multiplier)
        {
            Open();
            Def.Acceleration = multiplier;
            return this;
        }

        /// <summary>How quickly chefs stop and turn; below 1 slides like ice.</summary>
        public MovementBuilder Grip(float multiplier)
        {
            Open();
            Def.Grip = multiplier;
            return this;
        }

        public MovementBuilder DashPower(float multiplier)
        {
            Open();
            Def.DashPower = multiplier;
            return this;
        }

        /// <summary>Below 1 dashes more often.</summary>
        public MovementBuilder DashCooldown(float multiplier)
        {
            Open();
            Def.DashCooldown = multiplier;
            return this;
        }

        /// <summary>A colour for the chef while it applies and for a pickup's ring, "#rrggbb".</summary>
        public MovementBuilder Glow(string hex)
        {
            Open();
            Def.Glow = Paths.Colour(hex, "Glow");
            return this;
        }

        /// <summary>An animation to play on the chef when it applies.</summary>
        public MovementBuilder PlayAnimation(string animation)
        {
            Open();
            Def.Animation = Clean(animation);
            return this;
        }
    }

    /// <summary>Builds a keyframed chef animation. Keys on each channel ease into each other.</summary>
    public sealed class AnimationBuilder : ContentBuilder<AnimationBuilder>
    {
        internal AnimationBuilder(ContentItem item)
            : base(item)
        {
        }

        private AnimationDefinition Def
        {
            get { return (AnimationDefinition)Item.Definition; }
        }

        /// <summary>A key: at <paramref name="time"/> seconds the channel is <paramref name="value"/>.</summary>
        public AnimationBuilder Key(float time, AnimationChannel channel, float value)
        {
            Open();
            Def.KeyList.Add(new AnimationKey(time, channel, value));
            return this;
        }

        /// <summary>A hop: up to <paramref name="height"/> metres and down again, starting at <paramref name="at"/>.</summary>
        public AnimationBuilder Hop(float at, float length, float height)
        {
            Key(at, AnimationChannel.OffsetY, 0f);
            Key(at + length * 0.5f, AnimationChannel.OffsetY, height);
            Key(at + length, AnimationChannel.OffsetY, 0f);
            Key(at, AnimationChannel.ScaleY, 1f);
            Key(at + length * 0.1f, AnimationChannel.ScaleY, 0.8f);
            Key(at + length * 0.3f, AnimationChannel.ScaleY, 1.15f);
            Key(at + length * 0.9f, AnimationChannel.ScaleY, 0.85f);
            return Key(at + length, AnimationChannel.ScaleY, 1f);
        }

        /// <summary>Full turns on the spot.</summary>
        public AnimationBuilder Spin(float at, float length, float turns = 1f)
        {
            Key(at, AnimationChannel.Yaw, 0f);
            return Key(at + length, AnimationChannel.Yaw, 360f * turns);
        }

        /// <summary>A side-to-side lean, <paramref name="times"/> times.</summary>
        public AnimationBuilder Wiggle(float at, float length, float degrees = 15f, int times = 2)
        {
            int n = Math.Max(1, times);
            float step = length / (n * 2);
            Key(at, AnimationChannel.Roll, 0f);
            for (int i = 0; i < n * 2; i++)
            {
                Key(at + step * (i + 0.5f), AnimationChannel.Roll, i % 2 == 0 ? degrees : -degrees);
            }
            return Key(at + length, AnimationChannel.Roll, 0f);
        }

        /// <summary>Seconds; the last key's time by default.</summary>
        public AnimationBuilder Duration(float seconds)
        {
            Open();
            Def.Duration = seconds;
            return this;
        }

        /// <summary>Plays on the chef who serves one of these recipes (ids or this addon's local ids), or any dish with none.</summary>
        public AnimationBuilder OnServe(params string[] recipes)
        {
            Open();
            Def.Triggers |= AnimationTrigger.Serve;
            foreach (string r in recipes ?? new string[0])
            {
                string id = Clean(r);
                if (!string.IsNullOrEmpty(id) && !Def.RecipeList.Contains(id))
                {
                    Def.RecipeList.Add(id);
                }
            }
            return this;
        }

        public AnimationBuilder OnLevelStart()
        {
            Open();
            Def.Triggers |= AnimationTrigger.LevelStart;
            return this;
        }

        public AnimationBuilder OnLevelEnd()
        {
            Open();
            Def.Triggers |= AnimationTrigger.LevelEnd;
            return this;
        }

        /// <summary>An emote in slot 1 to 4: the player on the keyboard plays it on their chef with that number key.</summary>
        public AnimationBuilder Emote(int slot)
        {
            Open();
            Def.Triggers |= AnimationTrigger.Emote;
            Def.EmoteSlot = slot;
            return this;
        }
    }

    internal static class Paths
    {
        internal static string Relative(string path, string what)
        {
            if (string.IsNullOrEmpty(path))
            {
                throw new ArgumentException(what + " needs a file path", "path");
            }
            string p = path.Replace('\\', '/');
            if (p.StartsWith("/", StringComparison.Ordinal) || (p.Length > 1 && p[1] == ':') || ("/" + p + "/").Contains("/../"))
            {
                throw new ArgumentException(what + ": " + path + " must be a path inside the addon folder", "path");
            }
            return p;
        }

        internal static ModelRef Model(string obj, string png, float scale)
        {
            if (obj == null && png == null)
            {
                throw new ArgumentException("a model needs an OBJ or a PNG");
            }
            if (obj != null && !obj.EndsWith(".obj", StringComparison.OrdinalIgnoreCase))
            {
                throw new ArgumentException(obj + " is not an .obj file", "obj");
            }
            if (png != null && !png.EndsWith(".png", StringComparison.OrdinalIgnoreCase))
            {
                throw new ArgumentException(png + " is not a .png file", "png");
            }
            if (scale <= 0f || float.IsNaN(scale) || float.IsInfinity(scale))
            {
                throw new ArgumentException("a model's scale must be above 0", "scale");
            }
            return new ModelRef(obj == null ? null : Relative(obj, "Model"), png == null ? null : Relative(png, "Model"), scale);
        }

        internal static string Colour(string hex, string what)
        {
            if (!IsColour(hex))
            {
                throw new ArgumentException(what + ": \"" + hex + "\" is not a colour like \"#e8b04a\"", "hex");
            }
            return hex.ToLowerInvariant();
        }

        internal static bool IsColour(string hex)
        {
            if (hex == null || hex.Length != 7 || hex[0] != '#')
            {
                return false;
            }
            for (int i = 1; i < 7; i++)
            {
                char c = char.ToLowerInvariant(hex[i]);
                if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f')))
                {
                    return false;
                }
            }
            return true;
        }
    }
}

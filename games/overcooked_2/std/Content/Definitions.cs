using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Globalization;
using UnityEngine;

namespace Swofty.Overcooked2.Content
{
    /// <summary>The settings a builder collected. Read only once published.</summary>
    public abstract class ContentDefinition
    {
        internal bool Frozen { get; set; }

        internal void CheckOpen()
        {
            if (Frozen)
            {
                throw new InvalidOperationException("this content is registered already and can't change");
            }
        }
    }

    /// <summary>A new food.</summary>
    public sealed class IngredientDefinition : ContentDefinition
    {
        internal readonly List<string> PrepList = new List<string>();
        internal readonly Dictionary<string, ModelRef> PreparedModelMap = new Dictionary<string, ModelRef>();

        /// <summary>The OBJ model and PNG texture in the addon folder, or null for <see cref="LooksLike"/>.</summary>
        public ModelRef Model { get; internal set; }

        /// <summary>The built-in ingredient whose model it borrows when it has no model of its own, for example "Tomato".</summary>
        public string LooksLike { get; internal set; }

        /// <summary>A tint over the model, "#rrggbb", or null.</summary>
        public string Tint { get; internal set; }

        /// <summary>It comes from a crate the editor can place.</summary>
        public bool HasCrate { get; internal set; }

        /// <summary>The picture on the crate lid, relative to the addon folder; the icon when null.</summary>
        public string CrateIcon { get; internal set; }

        /// <summary>Preps it takes: built-in names ("chopped", "fried") or station preps ("&lt;addon&gt;/toasted").</summary>
        public IList<string> Preps
        {
            get { return new ReadOnlyCollection<string>(PrepList); }
        }

        /// <summary>The model to show once it has a prep, when it differs.</summary>
        public ModelRef PreparedModel(string prep)
        {
            ModelRef m;
            return prep != null && PreparedModelMap.TryGetValue(prep, out m) ? m : null;
        }
    }

    /// <summary>A model file pair in an addon folder.</summary>
    public sealed class ModelRef
    {
        internal ModelRef(string obj, string png, float scale)
        {
            Obj = obj;
            Png = png;
            Scale = scale;
        }

        /// <summary>The OBJ file (positions, UVs and normals), relative to the addon folder.</summary>
        public string Obj { get; private set; }

        /// <summary>The PNG texture, relative to the addon folder, or null for a plain white model.</summary>
        public string Png { get; private set; }

        /// <summary>Metres per OBJ unit.</summary>
        public float Scale { get; private set; }
    }

    /// <summary>The game station kind a new cooking type is built on.</summary>
    public enum StationBase
    {
        /// <summary>A chopping board: the chef works the food by hand.</summary>
        Board,

        /// <summary>A hob with a pan on it: the food cooks by itself.</summary>
        Hob,

        /// <summary>An oven.</summary>
        Oven,

        /// <summary>A deep fryer.</summary>
        Fryer,

        /// <summary>A mixer.</summary>
        Mixer,
    }

    /// <summary>A new cooking type.</summary>
    public sealed class StationDefinition : ContentDefinition
    {
        internal readonly List<string> AcceptList = new List<string>();

        public StationBase Base { get; internal set; }

        /// <summary>The full prep id it gives, "&lt;addon&gt;/&lt;prep&gt;".</summary>
        public string Prep { get; internal set; }

        /// <summary>The prep's display name, for example "Toasted".</summary>
        public string PrepName { get; internal set; }

        /// <summary>Seconds of work (a board) or of cooking (the others) to finish one item.</summary>
        public float Time { get; internal set; }

        /// <summary>A model drawn on the base station's worktop, or null.</summary>
        public ModelRef Model { get; internal set; }

        /// <summary>A tint over the base station's model, "#rrggbb", or null.</summary>
        public string Tint { get; internal set; }

        /// <summary>Ingredient ids it takes; empty for every ingredient that lists its prep.</summary>
        public IList<string> Accepts
        {
            get { return new ReadOnlyCollection<string>(AcceptList); }
        }
    }

    /// <summary>One ingredient of a recipe and the prep it needs.</summary>
    public sealed class RecipePart
    {
        public RecipePart()
        {
        }

        public RecipePart(string ingredient, string prep)
        {
            Ingredient = ingredient;
            Prep = prep;
        }

        /// <summary>A built-in name ("Meat") or an addon ingredient id ("swofty.taco-stand/tortilla").</summary>
        public string Ingredient { get; set; }

        /// <summary>A built-in prep ("chopped", "fried") or a station prep id; null or "raw" for as it comes from the crate.</summary>
        public string Prep { get; set; }

        /// <summary><see cref="Prep"/>, with "raw" for null or empty.</summary>
        public string PrepOrRaw
        {
            get { return string.IsNullOrEmpty(Prep) ? "raw" : Prep; }
        }

        public override string ToString()
        {
            return PrepOrRaw == "raw" ? Ingredient : PrepOrRaw + " " + Ingredient;
        }
    }

    /// <summary>A recipe: what <see cref="Content.Recipe"/> builds and what a level's custom_recipes hold (section 3 of the content contract).</summary>
    public sealed class RecipeSpec : ContentDefinition
    {
        public const int MaxParts = 6;
        public const string DefaultContainer = "plate";
        public const int MinScore = 0;
        public const int MaxScore = 1000;
        public const int MinTime = 10;
        public const int MaxTime = 600;

        private readonly List<RecipePart> parts = new List<RecipePart>();

        public RecipeSpec()
        {
            Container = DefaultContainer;
            Score = 20;
            Time = 60;
        }

        /// <summary>A level-local id, or "&lt;addon id&gt;/&lt;id&gt;" for an addon recipe.</summary>
        public string Id { get; set; }

        public string Name { get; set; }

        /// <summary>The dish it is served on, one of <see cref="Content.Containers"/>.</summary>
        public string Container { get; set; }

        public List<RecipePart> Parts
        {
            get { return parts; }
        }

        /// <summary>Points for serving it.</summary>
        public int Score { get; set; }

        /// <summary>Seconds the order waits before it runs out.</summary>
        public int Time { get; set; }

        /// <summary>
        /// The problems that don't depend on the kitchen: no id or name, an unknown container, no parts or more than
        /// <see cref="MaxParts"/>, a part without an ingredient, an unknown built-in ingredient or prep, a score or time
        /// out of range. Empty when the spec is well formed. Content ids ("&lt;addon&gt;/&lt;id&gt;") aren't looked up
        /// here; <see cref="RecipeCheck"/> does that and checks a kitchen can make it.
        /// </summary>
        public IList<string> Problems()
        {
            List<string> p = new List<string>();
            if (string.IsNullOrEmpty(Id))
            {
                p.Add("the recipe has no id");
            }
            if (string.IsNullOrEmpty(Name) || Name.Trim().Length == 0)
            {
                p.Add("the recipe has no name");
            }
            if (BuiltIns.Canonical(BuiltIns.Containers, Container) == null)
            {
                p.Add("unknown container \"" + Container + "\"; use one of " + string.Join(", ", BuiltIns.Containers.ToArray()));
            }
            if (parts.Count == 0)
            {
                p.Add("the recipe has no parts");
            }
            if (parts.Count > MaxParts)
            {
                p.Add("a recipe has at most " + MaxParts.ToString(CultureInfo.InvariantCulture) + " parts");
            }
            for (int i = 0; i < parts.Count; i++)
            {
                RecipePart part = parts[i];
                string where = "part " + (i + 1).ToString(CultureInfo.InvariantCulture);
                if (part == null || string.IsNullOrEmpty(part.Ingredient))
                {
                    p.Add(where + " has no ingredient");
                    continue;
                }
                if (part.Ingredient.IndexOf('/') < 0 && BuiltIns.Canonical(BuiltIns.Ingredients, part.Ingredient) == null)
                {
                    p.Add(where + ": unknown ingredient \"" + part.Ingredient + "\"");
                }
                if (part.PrepOrRaw.IndexOf('/') < 0 && BuiltIns.Canonical(BuiltIns.Preps, part.PrepOrRaw) == null)
                {
                    p.Add(where + ": unknown prep \"" + part.Prep + "\"");
                }
            }
            if (Score < MinScore || Score > MaxScore)
            {
                p.Add("the score must be " + MinScore + " to " + MaxScore);
            }
            if (Time < MinTime || Time > MaxTime)
            {
                p.Add("the time must be " + MinTime + " to " + MaxTime + " seconds");
            }
            return p;
        }

        public RecipeSpec Clone()
        {
            RecipeSpec c = new RecipeSpec();
            c.Id = Id;
            c.Name = Name;
            c.Container = Container;
            c.Score = Score;
            c.Time = Time;
            foreach (RecipePart part in parts)
            {
                c.parts.Add(part == null ? null : new RecipePart(part.Ingredient, part.Prep));
            }
            return c;
        }

        public override string ToString()
        {
            List<string> names = new List<string>();
            foreach (RecipePart part in parts)
            {
                names.Add(part == null ? "?" : part.ToString());
            }
            return (Name ?? Id) + ": " + string.Join(" + ", names.ToArray()) + " on a " + Container;
        }
    }

    /// <summary>How a movement type reaches a chef.</summary>
    public enum MovementUse
    {
        /// <summary>Every chef for the whole level, when the level picks it.</summary>
        LevelWide,

        /// <summary>A floor tile the editor places; it applies while a chef stands on it.</summary>
        Surface,

        /// <summary>An item the editor places; a chef that picks it up gets the movement for its duration.</summary>
        Pickup,
    }

    /// <summary>A prop: a model in a cell that chefs walk around or through.</summary>
    public sealed class PropDefinition : ContentDefinition
    {
        internal PropDefinition()
        {
            Blocks = true;
        }

        public ModelRef Model { get; internal set; }

        public string Tint { get; internal set; }

        public bool Blocks { get; internal set; }

        internal Action<GameObject, Cell> Placed;

        internal void RaisePlaced(GameObject go, Cell cell)
        {
            Action<GameObject, Cell> placed = Placed;
            if (placed != null)
            {
                placed(go, cell);
            }
        }
    }

    /// <summary>A movement type. Multipliers are 1 for the game's own handling.</summary>
    public sealed class MovementDefinition : ContentDefinition
    {
        internal MovementDefinition()
        {
            Speed = 1f;
            Acceleration = 1f;
            Grip = 1f;
            DashPower = 1f;
            DashCooldown = 1f;
            Respawn = 10f;
        }

        public MovementUse Use { get; internal set; }

        /// <summary>Top running speed.</summary>
        public float Speed { get; internal set; }

        /// <summary>How fast a chef reaches its speed and turns.</summary>
        public float Acceleration { get; internal set; }

        /// <summary>How quickly a chef stops; below 1 slides like ice.</summary>
        public float Grip { get; internal set; }

        public float DashPower { get; internal set; }

        public float DashCooldown { get; internal set; }

        /// <summary>Seconds a pickup lasts; 0 for a surface or a level-wide type.</summary>
        public float Duration { get; internal set; }

        /// <summary>Seconds before a used pickup appears again.</summary>
        public float Respawn { get; internal set; }

        /// <summary>A colour on the chef while a pickup lasts, "#rrggbb", or null.</summary>
        public string Glow { get; internal set; }

        /// <summary>The tint of a surface tile or a pickup, "#rrggbb".</summary>
        public string Tint { get; internal set; }

        /// <summary>A surface's texture or a pickup's model, or null for the built-in look.</summary>
        public ModelRef Model { get; internal set; }

        /// <summary>An animation id to play when it applies, or null.</summary>
        public string Animation { get; internal set; }
    }

    /// <summary>What an animation key moves on the chef.</summary>
    public enum AnimationChannel
    {
        /// <summary>Sideways offset, metres.</summary>
        OffsetX,

        /// <summary>Height above the floor, metres.</summary>
        OffsetY,

        /// <summary>Forward offset, metres.</summary>
        OffsetZ,

        /// <summary>Lean forward and back, degrees.</summary>
        Pitch,

        /// <summary>Turn, degrees.</summary>
        Yaw,

        /// <summary>Lean sideways, degrees.</summary>
        Roll,

        /// <summary>Uniform scale, 1 is normal.</summary>
        Scale,

        /// <summary>Height scale for squash and stretch, 1 is normal.</summary>
        ScaleY,
    }

    /// <summary>When an animation plays by itself.</summary>
    [Flags]
    public enum AnimationTrigger
    {
        None = 0,

        /// <summary>The chef who served a dish whose recipe lists the animation, or any dish with no recipe filter.</summary>
        Serve = 1,

        /// <summary>Every chef when a level starts.</summary>
        LevelStart = 2,

        /// <summary>Every chef when a level ends.</summary>
        LevelEnd = 4,

        /// <summary>An emote: the chef plays it on its emote key.</summary>
        Emote = 8,
    }

    /// <summary>One key of an animation channel; values between keys ease in and out.</summary>
    public sealed class AnimationKey
    {
        internal AnimationKey(float time, AnimationChannel channel, float value)
        {
            Time = time;
            Channel = channel;
            Value = value;
        }

        public float Time { get; private set; }

        public AnimationChannel Channel { get; private set; }

        public float Value { get; private set; }
    }

    /// <summary>A keyframed chef animation.</summary>
    public sealed class AnimationDefinition : ContentDefinition
    {
        internal readonly List<AnimationKey> KeyList = new List<AnimationKey>();
        internal readonly List<string> RecipeList = new List<string>();

        /// <summary>Seconds; the last key's time when not set.</summary>
        public float Duration { get; internal set; }

        public AnimationTrigger Triggers { get; internal set; }

        /// <summary>The emote key slot (1-4) for <see cref="AnimationTrigger.Emote"/>.</summary>
        public int EmoteSlot { get; internal set; }

        public IList<AnimationKey> Keys
        {
            get { return new ReadOnlyCollection<AnimationKey>(KeyList); }
        }

        /// <summary>For <see cref="AnimationTrigger.Serve"/>: the recipe ids that play it; empty for every dish.</summary>
        public IList<string> Recipes
        {
            get { return new ReadOnlyCollection<string>(RecipeList); }
        }

        /// <summary>The value of a channel at a time, eased between keys; the channel's rest value without keys.</summary>
        public float Sample(AnimationChannel channel, float time)
        {
            AnimationKey before = null;
            AnimationKey after = null;
            foreach (AnimationKey k in KeyList)
            {
                if (k.Channel != channel)
                {
                    continue;
                }
                if (k.Time <= time && (before == null || k.Time >= before.Time))
                {
                    before = k;
                }
                if (k.Time >= time && (after == null || k.Time < after.Time))
                {
                    after = k;
                }
            }
            if (before == null && after == null)
            {
                return channel == AnimationChannel.Scale || channel == AnimationChannel.ScaleY ? 1f : 0f;
            }
            if (before == null)
            {
                return after.Value;
            }
            if (after == null || after.Time <= before.Time)
            {
                return before.Value;
            }
            float t = (time - before.Time) / (after.Time - before.Time);
            t = t * t * (3f - 2f * t);
            return before.Value + (after.Value - before.Value) * t;
        }
    }

    internal static class BuiltIns
    {
        internal static readonly List<string> Containers = new List<string> { "plate", "glass", "mug" };

        internal static readonly List<string> Preps = new List<string> { "raw", "chopped", "fried", "boiled", "steamed", "baked", "grilled", "mixed", "blended" };

        internal static readonly List<string> Ingredients = new List<string>
        {
            "Bun", "BurritoChicken", "BurritoMeat", "Carrot", "Cheese", "Chicken", "Chocolate", "Cucumber", "Dough", "Egg", "Flour",
            "Honeycomb", "Lettuce", "Meat", "Mushroom", "NuggetChicken", "Onion", "Pasta", "PastaTomato", "Pepperoni", "Potato", "Prawn",
            "Rice", "Seaweed", "SushiCarrot", "SushiFish", "SushiPrawn", "SushiRice", "Tomato", "Tortilla", "UncookedFish",
        };

        internal static string Canonical(IList<string> names, string name)
        {
            if (string.IsNullOrEmpty(name))
            {
                return null;
            }
            foreach (string n in names)
            {
                if (string.Equals(n, name, StringComparison.OrdinalIgnoreCase))
                {
                    return n;
                }
            }
            return null;
        }

        internal static void Add(List<string> list, IEnumerable<string> names)
        {
            lock (list)
            {
                foreach (string n in names)
                {
                    if (!string.IsNullOrEmpty(n) && n.IndexOf('/') < 0 && Canonical(list, n) == null)
                    {
                        list.Add(n);
                    }
                }
            }
        }

        internal static void Replace(List<string> list, IEnumerable<string> names)
        {
            List<string> fresh = new List<string>(names);
            lock (list)
            {
                list.Clear();
                list.AddRange(fresh);
            }
        }
    }
}

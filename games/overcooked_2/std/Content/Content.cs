using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using UnityEngine;

namespace Swofty.Overcooked2.Content
{
    /// <summary>What a piece of content is.</summary>
    public enum ContentKind
    {
        Ingredient,
        Station,
        Recipe,
        Movement,
        Surface,
        Pickup,
        Animation,
        Prop,
        Instructions,
    }

    /// <summary>
    /// Level content: new foods, cooking types, recipes, movement types and animations. Addons register content from
    /// <see cref="IAddon.Load"/>; local ids become "&lt;addon id&gt;/&lt;local id&gt;". Content an addon registers
    /// is published when its Load returns, and none of it is if Load throws.
    /// </summary>
    public static class Content
    {
        /// <summary>A model the editor places in a cell, for scenery and for markers a gimmick finds when the level loads.</summary>
        public static PropBuilder Prop(string localId)
        {
            return new PropBuilder(ContentRegistry.Begin(localId, ContentKind.Prop));
        }

        /// <summary>A new food with its own model or a tinted built-in one, an icon, an optional crate and the preps it takes.</summary>
        public static IngredientBuilder Ingredient(string localId)
        {
            return new IngredientBuilder(ContentRegistry.Begin(localId, ContentKind.Ingredient));
        }

        /// <summary>A new cooking type built on one of the game's station kinds, with its own prep.</summary>
        public static StationBuilder Station(string localId)
        {
            return new StationBuilder(ContentRegistry.Begin(localId, ContentKind.Station));
        }

        /// <summary>A recipe from built-in and addon ingredients; the same spec a level's custom recipes use.</summary>
        public static RecipeBuilder Recipe(string localId)
        {
            return new RecipeBuilder(ContentRegistry.Begin(localId, ContentKind.Recipe));
        }

        /// <summary>A movement type: level-wide, a placeable floor surface, or a placeable pickup.</summary>
        public static MovementBuilder Movement(string localId)
        {
            return new MovementBuilder(ContentRegistry.Begin(localId, ContentKind.Movement));
        }

        /// <summary>A keyframed chef animation, played on a trigger, as an emote, or from code.</summary>
        public static AnimationBuilder Animation(string localId)
        {
            return new AnimationBuilder(ContentRegistry.Begin(localId, ContentKind.Animation));
        }

        /// <summary>
        /// A set of level instructions: the popup a level shows before its round starts, in place of the game's own
        /// "how to cook" popup. A level names the set by its full id in its "instructions".
        /// </summary>
        public static InstructionsBuilder Instructions(string localId)
        {
            return new InstructionsBuilder(ContentRegistry.Begin(localId, ContentKind.Instructions));
        }

        /// <summary>Every published item: addons sorted by id, then each addon's items in registration order; content hot-loaded after the first kitchen comes after.</summary>
        public static IList<ContentItem> All
        {
            get { return new ReadOnlyCollection<ContentItem>(ContentRegistry.Snapshot()); }
        }

        /// <summary>The item with this full id, or null.</summary>
        public static ContentItem Find(string id)
        {
            return ContentRegistry.Find(id);
        }

        /// <summary>An item was published.</summary>
        public static event Action<ContentItem> Registered;

        /// <summary>Plays an animation on one local chef (0-3), or on every local chef with -1. Ignored outside a kitchen.</summary>
        public static void PlayAnimation(string id, int chef = -1)
        {
            IContentRuntime runtime = ContentRegistry.Runtime;
            if (runtime == null)
            {
                LogSink.Write(LogLevel.Warn, Events.CoreTag, "no content runtime; animation " + id + " not played");
                return;
            }
            runtime.PlayAnimation(id, chef);
        }

        /// <summary>Gives one local chef (0-3), or every local chef with -1, a movement type for its duration. Ignored outside a kitchen.</summary>
        public static void ApplyMovement(string id, int chef = -1)
        {
            IContentRuntime runtime = ContentRegistry.Runtime;
            if (runtime == null)
            {
                LogSink.Write(LogLevel.Warn, Events.CoreTag, "no content runtime; movement " + id + " not applied");
                return;
            }
            runtime.ApplyMovement(id, chef);
        }

        /// <summary>Plays an animation on the chef this GameObject is, or belongs to. Ignored for anything else.</summary>
        public static void PlayAnimation(string id, GameObject chef)
        {
            int i = ChefIndex(chef);
            if (i >= 0)
            {
                PlayAnimation(id, i);
            }
        }

        /// <summary>The chefs in the kitchen, in the order the chef numbers (0-3) of PlayAnimation and ApplyMovement use. Empty outside a kitchen.</summary>
        public static IList<GameObject> Chefs
        {
            get
            {
                IContentRuntime runtime = ContentRegistry.Runtime;
                return new ReadOnlyCollection<GameObject>(runtime == null ? new List<GameObject>() : runtime.Chefs());
            }
        }

        /// <summary>The chef number of the chef this GameObject is or is part of, or -1.</summary>
        public static int ChefIndex(GameObject go)
        {
            if (go == null)
            {
                return -1;
            }
            IList<GameObject> chefs = Chefs;
            for (Transform t = go.transform; t != null; t = t.parent)
            {
                for (int i = 0; i < chefs.Count; i++)
                {
                    if (chefs[i] == t.gameObject)
                    {
                        return i;
                    }
                }
            }
            return -1;
        }

        /// <summary>The game's own ingredient names a recipe part or <see cref="IngredientBuilder.LooksLike"/> can use.</summary>
        public static IList<string> BuiltInIngredients
        {
            get { return new ReadOnlyCollection<string>(BuiltIns.Ingredients); }
        }

        /// <summary>The game's own prep names: "raw" (as it comes from the crate), "chopped", "fried", "boiled", ...</summary>
        public static IList<string> BuiltInPreps
        {
            get { return new ReadOnlyCollection<string>(BuiltIns.Preps); }
        }

        /// <summary>The dishes a recipe can be served on.</summary>
        public static IList<string> Containers
        {
            get { return new ReadOnlyCollection<string>(BuiltIns.Containers); }
        }

        internal static void RaiseRegistered(ContentItem item)
        {
            Events.Raise(Registered, item, "Content.Registered");
        }

        internal static void RemoveHandlersOwnedBy(string owner)
        {
            Registered = Events.Without(Registered, owner);
        }

        internal static void ResetForTests()
        {
            Registered = null;
            ContentRegistry.ResetForTests();
        }
    }

    /// <summary>One piece of published content.</summary>
    public sealed class ContentItem
    {
        internal ContentItem(string addon, string localId, ContentKind kind, ContentDefinition definition)
        {
            Addon = addon;
            LocalId = localId;
            Id = addon + "/" + localId;
            Kind = kind;
            Definition = definition;
            Name = localId;
            Category = string.Empty;
            Number = -1;
        }

        /// <summary>"&lt;addon id&gt;/&lt;local id&gt;".</summary>
        public string Id { get; private set; }

        public string LocalId { get; private set; }

        /// <summary>The id of the addon that registered it.</summary>
        public string Addon { get; private set; }

        public string AddonVersion { get; internal set; }

        public string Name { get; internal set; }

        /// <summary>How the editor groups it in its palette; the addon's name when not set.</summary>
        public string Category { get; internal set; }

        public ContentKind Kind { get; internal set; }

        /// <summary>The editor can place it: an ingredient with a crate, a station, a surface or a pickup.</summary>
        public bool Placeable { get; internal set; }

        /// <summary>
        /// The same on every machine with the same addons: addons sorted by id, then items in registration order.
        /// Content hot-loaded after the first kitchen is numbered after everything before it. -1 until published.
        /// </summary>
        public int Number { get; internal set; }

        /// <summary>The icon, once the game has loaded it; null before that or without one.</summary>
        public Texture2D Icon
        {
            get { return IconObject as Texture2D; }
        }

        /// <summary>The icon file, relative to the addon folder, or null.</summary>
        public string IconPath { get; internal set; }

        /// <summary>The addon's folder.</summary>
        public string AddonDirectory { get; internal set; }

        /// <summary>What the builder set: an <see cref="IngredientDefinition"/>, <see cref="StationDefinition"/>, <see cref="RecipeSpec"/>, <see cref="MovementDefinition"/>, <see cref="AnimationDefinition"/> or <see cref="InstructionsDefinition"/>.</summary>
        public ContentDefinition Definition { get; private set; }

        internal object IconObject { get; set; }

        internal long Sequence { get; set; }

        public override string ToString()
        {
            return Kind + " " + Id;
        }
    }

    internal interface IContentRuntime
    {
        void PlayAnimation(string id, int chef);

        void ApplyMovement(string id, int chef);

        List<GameObject> Chefs();

        Mesh LoadMesh(string path, float scale);

        Texture2D LoadTexture(string path);

        Sprite LoadSprite(string path);

        Material MakeMaterial(Texture2D texture, string tint);

        Material MakeClearMaterial(Texture2D texture, string tint, float alpha);
    }
}

using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;

namespace Swofty.Overcooked2
{
    /// <summary>A custom level made in the Swofty Core level editor.</summary>
    public sealed class LevelInfo
    {
        internal LevelInfo(string id, string name, string author, string description, int version, string baseScene, string baseTitle, IEnumerable<string> addons = null)
        {
            Id = id;
            Name = name;
            Author = author;
            Description = description;
            Version = version;
            BaseScene = baseScene;
            BaseTitle = baseTitle;
            Addons = new ReadOnlyCollection<string>(addons == null ? new List<string>() : new List<string>(addons));
        }

        /// <summary>12 lowercase hex characters, kept across saves.</summary>
        public string Id { get; private set; }

        public string Name { get; private set; }

        public string Author { get; private set; }

        public string Description { get; private set; }

        public int Version { get; private set; }

        /// <summary>The Unity scene of the game's kitchen the level is built on.</summary>
        public string BaseScene { get; private set; }

        public string BaseTitle { get; private set; }

        /// <summary>The ids of the addons the level picked in the editor, in its order. Read only.</summary>
        public ReadOnlyCollection<string> Addons { get; private set; }

        /// <summary>True when the level picked the addon with this id, so the addon should run its gimmick here.</summary>
        public bool Picks(string addonId)
        {
            return addonId != null && Addons.Contains(addonId);
        }
    }

    /// <summary>Custom levels, read only.</summary>
    public static class Levels
    {
        private static LevelInfo current;

        /// <summary>The custom level being played, or null in the game's own levels and menus.</summary>
        public static LevelInfo Current
        {
            get { return current; }
        }

        /// <summary>True while a custom level that picked the addon with this id is being played.</summary>
        public static bool Picks(string addonId)
        {
            LevelInfo level = current;
            return level != null && level.Picks(addonId);
        }

        /// <summary>A custom level has started: its kitchen is built and the round is about to begin.</summary>
        public static event Action<LevelInfo> LevelStarted;

        /// <summary>A custom level has ended: its kitchen is unloading.</summary>
        public static event Action<LevelInfo> LevelEnded;

        internal static void RaiseStarted(LevelInfo level)
        {
            current = level;
            Events.Raise(LevelStarted, level, "Levels.LevelStarted");
        }

        internal static void RaiseEnded()
        {
            LevelInfo ended = current;
            current = null;
            if (ended != null)
            {
                Events.Raise(LevelEnded, ended, "Levels.LevelEnded");
            }
        }

        internal static void RemoveHandlersOwnedBy(string owner)
        {
            LevelStarted = Events.Without(LevelStarted, owner);
            LevelEnded = Events.Without(LevelEnded, owner);
        }

        internal static void ResetForTests()
        {
            LevelStarted = null;
            LevelEnded = null;
            current = null;
        }
    }
}

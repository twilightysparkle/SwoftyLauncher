using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using UnityEngine;

namespace Swofty.Overcooked2.Content
{
    /// <summary>
    /// The base kitchen's own scenery: the walls, floors, furniture, characters and lights around the counters. Find pieces
    /// by name and hide them to dress a kitchen as something else. Stations, chefs, items and content placed by a level
    /// are never scenery. Hiding lasts until the kitchen unloads, and every player who loads the level hides the same pieces
    /// when the addon does it from <see cref="Levels.LevelStarted"/>.
    /// </summary>
    public static class Scenery
    {
        internal static ISceneryRuntime Backend;

        /// <summary>
        /// The pieces of scenery whose name contains <paramref name="name"/>, ignoring case, in scene order. A piece whose
        /// parent also matches is left out, since hiding the parent hides it. Empty outside a kitchen.
        /// </summary>
        public static IList<GameObject> Find(string name)
        {
            if (string.IsNullOrEmpty(name))
            {
                throw new ArgumentException("name the scenery to find", "name");
            }
            List<GameObject> found = Backend == null || !Kitchen.Active ? new List<GameObject>() : Backend.Find(name);
            return new ReadOnlyCollection<GameObject>(found);
        }

        /// <summary>
        /// Hides a piece of scenery and everything under it: its renderers, lights and particles, including the parts
        /// the kitchen drew as one merged mesh with its neighbours. Colliders stay, so walls still stop chefs. Returns the
        /// number of meshes hidden; 0 when the piece is not scenery.
        /// </summary>
        public static int Hide(GameObject piece)
        {
            if (piece == null)
            {
                throw new ArgumentNullException("piece");
            }
            return Backend == null || !Kitchen.Active ? 0 : Backend.Hide(piece);
        }

        /// <summary>
        /// The names of the materials the kitchen's scenery is drawn with, sorted. Pieces the kitchen merged into one mesh
        /// can only be hidden or restyled by material: every piece drawn with it changes. Empty outside a kitchen.
        /// </summary>
        public static IList<string> Materials
        {
            get { return new ReadOnlyCollection<string>(Backend == null || !Kitchen.Active ? new List<string>() : Backend.Materials()); }
        }

        /// <summary>
        /// Hides everything in the scenery drawn with the material, merged pieces included: all the books of a kitchen are
        /// "mat_wizard_book_01". Returns the number of meshes changed.
        /// </summary>
        public static int HideMaterial(string material)
        {
            if (string.IsNullOrEmpty(material))
            {
                throw new ArgumentException("name the material", "material");
            }
            return Backend == null || !Kitchen.Active ? 0 : Backend.HideMaterial(material);
        }

        /// <summary>
        /// Draws everything in the scenery that uses the material with <paramref name="texture"/> instead, keeping the
        /// game's shader, baked light and shape: new stone on the same walls. <paramref name="tiling"/> repeats the texture
        /// that many times where the old one was drawn once, and <paramref name="tint"/> multiplies it. Returns the number
        /// of meshes changed.
        /// </summary>
        public static int Restyle(string material, Texture2D texture, float tiling, Color tint)
        {
            if (string.IsNullOrEmpty(material))
            {
                throw new ArgumentException("name the material", "material");
            }
            if (texture == null)
            {
                throw new ArgumentNullException("texture");
            }
            if (tiling <= 0f)
            {
                throw new ArgumentOutOfRangeException("tiling", "tiling is above 0");
            }
            return Backend == null || !Kitchen.Active ? 0 : Backend.Restyle(material, texture, tiling, tint);
        }

        /// <summary>Hides every piece <see cref="Find"/> returns for <paramref name="name"/>. Returns the number of meshes hidden.</summary>
        public static int Hide(string name)
        {
            int n = 0;
            foreach (GameObject piece in Find(name))
            {
                n += Hide(piece);
            }
            return n;
        }
    }

    internal interface ISceneryRuntime
    {
        List<GameObject> Find(string name);

        int Hide(GameObject piece);

        List<string> Materials();

        int HideMaterial(string name);

        int Restyle(string material, Texture2D texture, float tiling, Color tint);
    }
}

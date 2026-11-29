using System;
using System.IO;
using UnityEngine;

namespace Swofty.Overcooked2.Content
{
    /// <summary>
    /// The loaders the Content API uses for addon art, for gimmick props an addon builds itself. Paths are absolute
    /// (<c>Path.Combine(ctx.Directory, "models/bell.obj")</c>). OBJ models load the way content models do: X negated
    /// for Unity's left-handed space, winding flipped, normals from the file or recalculated. Each file is read once
    /// and cached. They work once the game has started (from <c>Load</c> on); materials look like the kitchen's own
    /// once a kitchen has loaded.
    /// </summary>
    public static class Assets
    {
        public static Mesh Mesh(string objPath, float scale = 1f)
        {
            string path = Absolute(objPath);
            return Backend().LoadMesh(path, scale);
        }

        public static Texture2D Texture(string pngPath)
        {
            string path = Absolute(pngPath);
            return Backend().LoadTexture(path);
        }

        public static Sprite Sprite(string pngPath)
        {
            string path = Absolute(pngPath);
            return Backend().LoadSprite(path);
        }

        /// <summary>A material for addon models: textured, tinted (<c>#rrggbb</c>) or both.</summary>
        public static Material Material(Texture2D texture, string tint = null)
        {
            if (tint != null && !Paths.IsColour(tint))
            {
                throw new ArgumentException("the tint must be a #rrggbb colour, not " + tint);
            }
            return Backend().MakeMaterial(texture, tint == null ? null : tint.ToLowerInvariant());
        }

        /// <summary>
        /// An unlit, see-through material for glows, flames, bulbs and ghosts: the texture (or white) times the tint
        /// (<c>#rrggbb</c>) at <paramref name="alpha"/> (0 to 1). It ignores the kitchen's lights, draws after its solid
        /// models and casts no shadow. Set its <c>color</c> to fade or pulse it.
        /// </summary>
        public static Material Clear(Texture2D texture = null, string tint = null, float alpha = 1f)
        {
            if (tint != null && !Paths.IsColour(tint))
            {
                throw new ArgumentException("the tint must be a #rrggbb colour, not " + tint);
            }
            if (float.IsNaN(alpha) || alpha < 0f || alpha > 1f)
            {
                throw new ArgumentException("the alpha must be from 0 to 1, not " + alpha.ToString(System.Globalization.CultureInfo.InvariantCulture));
            }
            return Backend().MakeClearMaterial(texture, tint == null ? null : tint.ToLowerInvariant(), alpha);
        }

        /// <summary>A new active GameObject named <paramref name="name"/> that draws the OBJ with the PNG (or a tint).</summary>
        public static GameObject Model(string name, string objPath, string pngPath = null, float scale = 1f, string tint = null)
        {
            GameObject go = new GameObject(name);
            go.AddComponent<MeshFilter>().sharedMesh = Mesh(objPath, scale);
            go.AddComponent<MeshRenderer>().sharedMaterial = Material(pngPath == null ? null : Texture(pngPath), tint);
            return go;
        }

        private static string Absolute(string path)
        {
            if (string.IsNullOrEmpty(path) || !Path.IsPathRooted(path))
            {
                throw new ArgumentException("asset paths are absolute: use Path.Combine(ctx.Directory, \"" + path + "\")");
            }
            if (!File.Exists(path))
            {
                throw new FileNotFoundException("no file " + path, path);
            }
            return path;
        }

        private static IContentRuntime Backend()
        {
            IContentRuntime r = ContentRegistry.Runtime;
            if (r == null)
            {
                throw new InvalidOperationException("assets load only inside the game");
            }
            return r;
        }
    }
}

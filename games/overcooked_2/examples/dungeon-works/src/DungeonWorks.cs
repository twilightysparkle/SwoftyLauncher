using System.Collections.Generic;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace DungeonWorks
{
    public sealed class DungeonWorksAddon : IAddon
    {
        internal const string Atlas = "art/atlas.png";

        internal static readonly List<Placed> Pending = new List<Placed>();

        public void Load(AddonContext ctx)
        {
            ContentApi.Prop("portcullis")
                .Name("Portcullis")
                .Category("Dungeon Works")
                .Icon("art/icon-portcullis.png")
                .Model("art/gate-frame.obj", Atlas)
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Gate, go, cell)));

            ContentApi.Prop("rat-hole")
                .Name("Rat Hole")
                .Category("Dungeon Works")
                .Icon("art/icon-rat-hole.png")
                .Model("art/rat-hole.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.RatHole, go, cell)));

            ContentApi.Prop("mine-rails")
                .Name("Mine Cart Rails")
                .Category("Dungeon Works")
                .Icon("art/icon-mine-rails.png")
                .Model("art/rails.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Rails, go, cell)));

            ContentApi.Prop("iron-bars")
                .Name("Iron Bars")
                .Category("Dungeon Works")
                .Icon("art/icon-iron-bars.png")
                .Model("art/wall-bars.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Bars, go, cell)));

            ContentApi.Prop("dungeon")
                .Name("Dungeon Dressing")
                .Category("Dungeon Works")
                .Icon("art/icon-dungeon.png")
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Dressing, go, cell)));

            ContentApi.Animation("shoo")
                .Name("Shoo!")
                .Key(0f, AnimationChannel.Pitch, 0f)
                .Key(0.12f, AnimationChannel.Pitch, -14f)
                .Key(0.3f, AnimationChannel.Pitch, 10f)
                .Key(0.55f, AnimationChannel.Pitch, 0f)
                .Key(0f, AnimationChannel.OffsetZ, 0f)
                .Key(0.15f, AnimationChannel.OffsetZ, 0.18f)
                .Key(0.55f, AnimationChannel.OffsetZ, 0f)
                .Hop(0.05f, 0.4f, 0.22f);

            ContentApi.Animation("rat-scare")
                .Name("Eek!")
                .Hop(0f, 0.5f, 0.7f)
                .Wiggle(0.45f, 0.6f, 16f, 3)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.12f, AnimationChannel.ScaleY, 1.25f)
                .Key(0.5f, AnimationChannel.ScaleY, 0.85f)
                .Key(0.7f, AnimationChannel.ScaleY, 1f);

            ContentApi.Animation("rattle")
                .Name("Rattle the Bars")
                .Emote(1)
                .Wiggle(0f, 1.2f, 9f, 6)
                .Key(0f, AnimationChannel.OffsetZ, 0f)
                .Key(0.2f, AnimationChannel.OffsetZ, 0.12f)
                .Key(1.0f, AnimationChannel.OffsetZ, 0.12f)
                .Key(1.2f, AnimationChannel.OffsetZ, 0f);

            Levels.LevelStarted += level =>
            {
                if (level.Picks(ctx.Id))
                {
                    Works.Begin(ctx, level);
                }
                else
                {
                    Pending.Clear();
                }
            };
            Levels.LevelEnded += level => Works.End();
        }
    }

    internal enum Kind
    {
        Gate,
        RatHole,
        Rails,
        Bars,
        Dressing,
    }

    internal struct Placed
    {
        internal readonly Kind Kind;
        internal readonly GameObject Go;
        internal readonly Cell Cell;

        internal Placed(Kind kind, GameObject go, Cell cell)
        {
            Kind = kind;
            Go = go;
            Cell = cell;
        }
    }
}

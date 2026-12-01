using System.Collections.Generic;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace SkyWorks
{
    public sealed class SkyWorksAddon : IAddon
    {
        internal const string Atlas = "art/atlas.png";

        internal static readonly List<Placed> Pending = new List<Placed>();

        public void Load(AddonContext ctx)
        {
            ContentApi.Prop("cargo-hatch")
                .Name("Cargo Hatch")
                .Category("Sky Works")
                .Icon("art/icon-hatch.png")
                .Model("art/hatch.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Hatch, go, cell)));

            ContentApi.Prop("gangplank")
                .Name("Gangplank")
                .Category("Sky Works")
                .Icon("art/icon-gangplank.png")
                .Model("art/gangplank.obj", Atlas)
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Plank, go, cell)));

            ContentApi.Prop("cargo-crane")
                .Name("Cargo Crane")
                .Category("Sky Works")
                .Icon("art/icon-crane.png")
                .Model("art/crane-mast.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Crane, go, cell)));

            ContentApi.Prop("weather-vane")
                .Name("Weather Vane")
                .Category("Sky Works")
                .Icon("art/icon-vane.png")
                .Model("art/vane-pole.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Vane, go, cell)));

            ContentApi.Prop("parrot-perch")
                .Name("Polly's Perch")
                .Category("Sky Works")
                .Icon("art/icon-polly.png")
                .Model("art/perch.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Perch, go, cell)));

            ContentApi.Prop("sail-mast")
                .Name("Sail Mast")
                .Category("Sky Works")
                .Icon("art/icon-sail.png")
                .Model("art/sail-mast.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Sail, go, cell)));

            ContentApi.Prop("cargo-stack")
                .Name("Cargo Stack")
                .Category("Sky Works")
                .Icon("art/icon-cargo.png")
                .Model("art/cargo-stack.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Cargo, go, cell)));

            ContentApi.Prop("sky-galley")
                .Name("Sky Galley Dressing")
                .Category("Sky Works")
                .Icon("art/icon-galley.png")
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Dressing, go, cell)));

            ContentApi.Animation("blown")
                .Name("Blown Away")
                .Key(0f, AnimationChannel.Pitch, 0f)
                .Key(0.15f, AnimationChannel.Pitch, -24f)
                .Key(0.9f, AnimationChannel.Pitch, -18f)
                .Key(1.2f, AnimationChannel.Pitch, 0f)
                .Wiggle(0.1f, 1.0f, 10f, 4)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.2f, AnimationChannel.ScaleY, 0.9f)
                .Key(1.2f, AnimationChannel.ScaleY, 1f);

            ContentApi.Animation("zapped")
                .Name("Zapped!")
                .Hop(0f, 0.35f, 0.55f)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.08f, AnimationChannel.ScaleY, 1.3f)
                .Key(0.35f, AnimationChannel.ScaleY, 0.8f)
                .Key(0.5f, AnimationChannel.ScaleY, 1.05f)
                .Key(0.8f, AnimationChannel.ScaleY, 1f)
                .Wiggle(0.3f, 0.9f, 20f, 6)
                .Spin(0.35f, 0.5f, 1f);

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
        Hatch,
        Plank,
        Crane,
        Vane,
        Perch,
        Sail,
        Cargo,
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

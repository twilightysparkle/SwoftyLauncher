using System.Collections.Generic;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace ClockworkWorks
{
    public sealed class ClockworkWorksAddon : IAddon
    {
        internal static readonly List<Placed> Pending = new List<Placed>();

        public void Load(AddonContext ctx)
        {
            ContentApi.Prop("cuckoo-clock")
                .Name("Cuckoo Clock")
                .Category("Clockwork Works")
                .Icon("art/icon-cuckoo-clock.png")
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Cuckoo, go, cell)));

            ContentApi.Prop("turntable")
                .Name("Turntable")
                .Category("Clockwork Works")
                .Icon("art/icon-turntable.png")
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Turntable, go, cell)));

            ContentApi.Prop("pendulum")
                .Name("Pendulum")
                .Category("Clockwork Works")
                .Icon("art/icon-pendulum.png")
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Pendulum, go, cell)));

            ContentApi.Prop("clock-tower")
                .Name("Clock Tower Dressing")
                .Category("Clockwork Works")
                .Icon("art/icon-clock-tower.png")
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Dressing, go, cell)));

            ContentApi.Animation("startled")
                .Name("Startled")
                .Hop(0f, 0.45f, 0.55f)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.1f, AnimationChannel.ScaleY, 1.3f)
                .Key(0.45f, AnimationChannel.ScaleY, 0.82f)
                .Key(0.65f, AnimationChannel.ScaleY, 1f)
                .Wiggle(0.45f, 0.7f, 20f, 3)
                .Spin(0.05f, 0.4f, 0.5f);

            ContentApi.Animation("tick-tock")
                .Name("Tick Tock")
                .Emote(1)
                .Key(0f, AnimationChannel.Roll, 0f)
                .Key(0.3f, AnimationChannel.Roll, 18f)
                .Key(0.9f, AnimationChannel.Roll, -18f)
                .Key(1.5f, AnimationChannel.Roll, 18f)
                .Key(2.1f, AnimationChannel.Roll, -18f)
                .Key(2.4f, AnimationChannel.Roll, 0f)
                .Hop(2.4f, 0.4f, 0.3f);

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
        Cuckoo,
        Turntable,
        Pendulum,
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

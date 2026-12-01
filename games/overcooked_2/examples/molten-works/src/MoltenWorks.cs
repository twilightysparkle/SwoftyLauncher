using System.Collections.Generic;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace MoltenWorks
{
    public sealed class MoltenWorksAddon : IAddon
    {
        internal const string Atlas = "art/atlas.png";

        internal static readonly List<Placed> Pending = new List<Placed>();

        public void Load(AddonContext ctx)
        {
            ContentApi.Prop("lava-vent")
                .Name("Lava Vent")
                .Category("Molten Works")
                .Icon("art/icon-vent.png")
                .Model("art/vent.obj", Atlas)
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Vent, go, cell)));

            ContentApi.Prop("lava-channel")
                .Name("Lava Channel")
                .Category("Molten Works")
                .Icon("art/icon-channel.png")
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Channel, go, cell)));

            ContentApi.Prop("ember-den")
                .Name("Ember's Den")
                .Category("Molten Works")
                .Icon("art/icon-ember.png")
                .Model("art/den.obj", Atlas)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Den, go, cell)));

            ContentApi.Prop("foundry")
                .Name("Foundry Dressing")
                .Category("Molten Works")
                .Icon("art/icon-foundry.png")
                .Blocks(false)
                .OnPlaced((go, cell) => Pending.Add(new Placed(Kind.Foundry, go, cell)));

            ContentApi.Animation("hot-foot-hop")
                .Name("Hot Foot!")
                .Hop(0f, 0.32f, 0.45f)
                .Hop(0.32f, 0.3f, 0.3f)
                .Wiggle(0f, 0.7f, 12f, 3)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.1f, AnimationChannel.ScaleY, 1.2f)
                .Key(0.35f, AnimationChannel.ScaleY, 0.85f)
                .Key(0.7f, AnimationChannel.ScaleY, 1f);

            ContentApi.Animation("scorched")
                .Name("Scorched!")
                .Hop(0f, 0.55f, 0.75f)
                .Spin(0.05f, 0.5f, 1f)
                .Key(0f, AnimationChannel.Pitch, 0f)
                .Key(0.15f, AnimationChannel.Pitch, -20f)
                .Key(0.55f, AnimationChannel.Pitch, 0f)
                .Wiggle(0.55f, 0.5f, 18f, 3);

            ContentApi.Movement("hot-foot")
                .Name("Hot Foot")
                .Icon("art/icon-hot-foot.png")
                .Pickup(5f, "art/flame.obj", "art/fx.png", 1.6f)
                .Respawn(20f)
                .Speed(1.45f)
                .DashCooldown(0.6f)
                .Glow("#ff6a14")
                .PlayAnimation("hot-foot-hop");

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
        Vent,
        Channel,
        Den,
        Foundry,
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

using Swofty.Maps;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace HauntedLarder
{
    public sealed class HauntedLarderAddon : IAddon
    {
        internal const string Atlas = "art/atlas.png";

        public void Load(AddonContext ctx)
        {
            ContentApi.Ingredient("pumpkin")
                .Name("Pumpkin")
                .Category("Haunted Larder")
                .Icon("art/pumpkin.png")
                .Model("art/pumpkin.obj", Atlas)
                .PreparedModel("chopped", "art/pumpkin-chopped.obj", Atlas)
                .Crate()
                .Preps("chopped", "brewed");

            ContentApi.Ingredient("eyeball")
                .Name("Eyeball")
                .Category("Haunted Larder")
                .Icon("art/eyeball.png")
                .Model("art/eyeball.obj", Atlas)
                .Crate()
                .Preps("brewed");

            ContentApi.Station("cauldron")
                .Name("Cauldron")
                .Category("Haunted Larder")
                .Icon("art/cauldron.png")
                .On(StationBase.Hob)
                .Prep("brewed", "Brewed")
                .Time(12f)
                .Model("art/cauldron.obj", Atlas);

            ContentApi.Recipe("pumpkin-soup")
                .Name("Pumpkin Soup")
                .Icon("art/pumpkin-soup.png")
                .Container("plate")
                .Part("pumpkin", "brewed")
                .Score(30)
                .Time(75);

            ContentApi.Recipe("witchs-stew")
                .Name("Witch's Stew")
                .Icon("art/witchs-stew.png")
                .Container("plate")
                .Part("pumpkin", "brewed")
                .Part("eyeball", "brewed")
                .Score(50)
                .Time(90);

            ContentApi.Animation("spooked")
                .Name("Spooked")
                .Hop(0f, 0.45f, 0.55f)
                .Wiggle(0.45f, 0.7f, 14f, 4)
                .Key(0.45f, AnimationChannel.Scale, 1f)
                .Key(0.6f, AnimationChannel.Scale, 0.88f)
                .Key(1.15f, AnimationChannel.Scale, 1f);

            ContentApi.Animation("boo")
                .Name("Boo!")
                .Emote(1)
                .Key(0f, AnimationChannel.OffsetY, 0f)
                .Key(0.35f, AnimationChannel.OffsetY, 0.3f)
                .Key(1.4f, AnimationChannel.OffsetY, 0.3f)
                .Key(1.7f, AnimationChannel.OffsetY, 0f)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.35f, AnimationChannel.ScaleY, 1.3f)
                .Key(1.4f, AnimationChannel.ScaleY, 1.3f)
                .Key(1.7f, AnimationChannel.ScaleY, 1f)
                .Wiggle(0.35f, 1.05f, 10f, 3);

            ContentApi.Animation("haunted-serve")
                .Name("Ghostly Float")
                .OnServe("pumpkin-soup", "witchs-stew")
                .Key(0f, AnimationChannel.OffsetY, 0f)
                .Key(0.4f, AnimationChannel.OffsetY, 0.6f)
                .Key(0.9f, AnimationChannel.OffsetY, 0.6f)
                .Key(1.3f, AnimationChannel.OffsetY, 0f)
                .Spin(0.2f, 0.9f, 1f);

            Levels.LevelStarted += level =>
            {
                if (level.Picks(ctx.Id))
                {
                    Haunt.Begin(ctx, level);
                }
            };
            Levels.LevelEnded += level => Haunt.End();
        }
    }
}

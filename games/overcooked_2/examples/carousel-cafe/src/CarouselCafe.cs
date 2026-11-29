using Swofty.Maps;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace CarouselCafe
{
    public sealed class CarouselCafeAddon : IAddon
    {
        internal const string Atlas = "art/atlas.png";

        public void Load(AddonContext ctx)
        {
            Sugar("pink-sugar", "Pink Sugar", "#ff7eb6", "art/sugar-pink.png");
            Sugar("blue-sugar", "Blue Sugar", "#5bc0ff", "art/sugar-blue.png");

            ContentApi.Station("floss-spinner")
                .Name("Floss Spinner")
                .Category("Carousel Cafe")
                .Icon("art/spinner.png")
                .On(StationBase.Mixer)
                .Prep("spun", "Spun")
                .Time(8f)
                .Model("art/spinner.obj", Atlas);

            ContentApi.Recipe("pink-floss")
                .Name("Pink Floss")
                .Icon("art/pink-floss.png")
                .Container("plate")
                .Part("pink-sugar", "spun")
                .Score(25)
                .Time(60);

            ContentApi.Recipe("blue-floss")
                .Name("Blue Floss")
                .Icon("art/blue-floss.png")
                .Container("plate")
                .Part("blue-sugar", "spun")
                .Score(25)
                .Time(60);

            ContentApi.Recipe("rainbow-floss")
                .Name("Rainbow Floss")
                .Icon("art/rainbow-floss.png")
                .Container("plate")
                .Part("pink-sugar", "spun")
                .Part("blue-sugar", "spun")
                .Score(45)
                .Time(80);

            ContentApi.Animation("dizzy")
                .Name("Dizzy")
                .Spin(0f, 0.7f, 1f)
                .Wiggle(0.7f, 0.8f, 12f, 3)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.35f, AnimationChannel.ScaleY, 0.9f)
                .Key(0.7f, AnimationChannel.ScaleY, 1f);

            ContentApi.Animation("horsey")
                .Name("Carousel Horse")
                .Emote(2)
                .Key(0f, AnimationChannel.OffsetY, 0f)
                .Key(0.4f, AnimationChannel.OffsetY, 0.35f)
                .Key(0.8f, AnimationChannel.OffsetY, 0f)
                .Key(1.2f, AnimationChannel.OffsetY, 0.35f)
                .Key(1.6f, AnimationChannel.OffsetY, 0f)
                .Key(0f, AnimationChannel.Pitch, 0f)
                .Key(0.4f, AnimationChannel.Pitch, -12f)
                .Key(0.8f, AnimationChannel.Pitch, 8f)
                .Key(1.2f, AnimationChannel.Pitch, -12f)
                .Key(1.6f, AnimationChannel.Pitch, 0f)
                .Key(0f, AnimationChannel.Yaw, 0f)
                .Key(1.6f, AnimationChannel.Yaw, 90f);

            ContentApi.Animation("floss-serve")
                .Name("Ta-da!")
                .OnServe("pink-floss", "blue-floss", "rainbow-floss")
                .Hop(0f, 0.5f, 0.45f)
                .Spin(0.1f, 0.6f, 1f)
                .Key(0.5f, AnimationChannel.Scale, 1f)
                .Key(0.7f, AnimationChannel.Scale, 1.15f)
                .Key(1f, AnimationChannel.Scale, 1f);

            Levels.LevelStarted += level =>
            {
                if (level.Picks(ctx.Id))
                {
                    Carousel.Begin(ctx, level);
                }
            };
            Levels.LevelEnded += level => Carousel.End();
        }

        private static void Sugar(string id, string name, string tint, string icon)
        {
            ContentApi.Ingredient(id)
                .Name(name)
                .Category("Carousel Cafe")
                .Icon(icon)
                .Model("art/sugar-bag.obj", Atlas)
                .Tint(tint)
                .PreparedModel("spun", "art/floss.obj", Atlas)
                .Crate()
                .Preps("spun");
        }
    }
}

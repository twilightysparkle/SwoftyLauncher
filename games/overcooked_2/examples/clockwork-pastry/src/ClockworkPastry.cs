using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace ClockworkPastry
{
    public sealed class ClockworkPastryAddon : IAddon
    {
        internal const string Atlas = "art/atlas.png";

        public void Load(AddonContext ctx)
        {
            ContentApi.Ingredient("dough")
                .Name("Dough")
                .Category("Clockwork Pastry")
                .Icon("art/icon-dough.png")
                .Model("art/dough.obj", Atlas)
                .PreparedModel("baked", "art/dough-baked.obj", Atlas)
                .Crate()
                .Preps("baked");

            ContentApi.Ingredient("cherry")
                .Name("Cherry")
                .Category("Clockwork Pastry")
                .Icon("art/icon-cherry.png")
                .Model("art/cherry.obj", Atlas)
                .PreparedModel("chopped", "art/cherry-chopped.obj", Atlas)
                .Crate()
                .Preps("chopped");

            ContentApi.Ingredient("cream")
                .Name("Cream")
                .Category("Clockwork Pastry")
                .Icon("art/icon-cream.png")
                .Model("art/cream.obj", Atlas)
                .PreparedModel("whipped", "art/cream-whipped.obj", Atlas)
                .Crate()
                .Preps("whipped");

            ContentApi.Station("clock-oven")
                .Name("Clockwork Oven")
                .Category("Clockwork Pastry")
                .Icon("art/icon-clock-oven.png")
                .On(StationBase.Oven)
                .Prep("baked", "Baked")
                .Time(10f)
                .Model("art/clock-oven.obj", Atlas)
                .Accepts("dough");

            ContentApi.Station("whisk-stand")
                .Name("Whisk Stand")
                .Category("Clockwork Pastry")
                .Icon("art/icon-whisk-stand.png")
                .On(StationBase.Board)
                .Prep("whipped", "Whipped")
                .Time(4f)
                .Model("art/whisk-stand.obj", Atlas)
                .Accepts("cream");

            ContentApi.Recipe("clock-bun")
                .Name("Clock Bun")
                .Icon("art/clock-bun.png")
                .Container("plate")
                .Part("dough", "baked")
                .Score(30)
                .Time(70);

            ContentApi.Recipe("cream-bun")
                .Name("Cream Bun")
                .Icon("art/cream-bun.png")
                .Container("plate")
                .Part("dough", "baked")
                .Part("cream", "whipped")
                .Score(45)
                .Time(85);

            ContentApi.Recipe("cuckoo-cake")
                .Name("Cuckoo Cake")
                .Icon("art/cuckoo-cake.png")
                .Container("plate")
                .Part("dough", "baked")
                .Part("cream", "whipped")
                .Part("cherry", "chopped")
                .Score(65)
                .Time(100);

            ContentApi.Animation("ta-da")
                .Name("Ta-da!")
                .OnServe("clock-bun", "cream-bun", "cuckoo-cake")
                .Hop(0f, 0.35f, 0.35f)
                .Key(0.35f, AnimationChannel.Pitch, 0f)
                .Key(0.6f, AnimationChannel.Pitch, 32f)
                .Key(1.05f, AnimationChannel.Pitch, 32f)
                .Key(1.35f, AnimationChannel.Pitch, 0f)
                .Key(0.35f, AnimationChannel.Scale, 1f)
                .Key(1.35f, AnimationChannel.Scale, 1f)
                .Key(1.5f, AnimationChannel.Scale, 1.12f)
                .Key(1.7f, AnimationChannel.Scale, 1f)
                .Spin(1.35f, 0.45f, 1f);

            ContentApi.Instructions("clockwork-bakery")
                .Name("Clockwork Bakery")
                .Title("Clockwork Bakery")
                .Label("NEW RECIPES")
                .Page("Bake dough in the clockwork oven: a Clock Bun. Whip cream at the whisk stand (stay next to it) and add it for a Cream Bun.", "art/howto-buns.png", "Buns")
                .Page("Bake a bun, whip the cream and chop the cherries, then plate all three: Cuckoo Cake!", "art/howto-cake.png", "Cuckoo Cake")
                .Page("Each time the big clock strikes the hour (every 30 seconds) the turntable turns a quarter, carrying what is on it. The pendulum swings across the doorway: time your run!", "art/howto-clockwork.png", "The Clockwork")
                .Page("On the hour the cuckoo pops out and dives along the front aisle. Clear the lane when it calls!", "art/howto-cuckoo.png", "The Cuckoo");

            Bakery.Hook(ctx);
        }
    }
}

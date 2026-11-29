using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;

namespace MyFood
{
    public sealed class MyFoodAddon : IAddon
    {
        public void Load(AddonContext ctx)
        {
            Content.Ingredient("dumpling")
                .Name("Dumpling")
                .Icon("icons/dumpling.png")
                .Model("models/dumpling.obj", "textures/dumpling.png")
                .Crate()
                .Preps("steamed");

            Content.Station("steamer")
                .Name("Steamer")
                .Icon("icons/dumpling.png")
                .On(StationBase.Hob)
                .Prep("steamed", "Steamed")
                .Time(5f)
                .Tint("#c8a165")
                .Accepts("dumpling");

            Content.Recipe("dumpling-plate")
                .Name("Dumpling Plate")
                .Icon("icons/dumpling-plate.png")
                .Part("dumpling", "steamed")
                .Part("Lettuce", "chopped")
                .Score(30);

            Content.Movement("ice")
                .Name("Icy Floor")
                .Surface("#bfe8ff")
                .Grip(0.2f);

            Content.Animation("happy-hop")
                .Name("Happy Hop")
                .Hop(0f, 0.5f, 0.5f)
                .OnServe("dumpling-plate");

            Content.Animation("wave")
                .Name("Wave")
                .Wiggle(0f, 1.2f, 20f, 3)
                .Emote(1);

            ctx.Log.Info("My Food registered its content");
        }
    }
}

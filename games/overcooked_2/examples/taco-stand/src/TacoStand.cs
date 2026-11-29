using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;

namespace TacoStand
{
    public sealed class TacoStandAddon : IAddon
    {
        public void Load(AddonContext ctx)
        {
            Content.Ingredient("tortilla")
                .Name("Tortilla")
                .Icon("icons/tortilla.png")
                .Model("models/tortilla.obj", "textures/tortilla.png")
                .PreparedModel("toasted", "models/tortilla.obj", "textures/tortilla-toasted.png")
                .Crate()
                .Preps("toasted");

            Content.Ingredient("avocado")
                .Name("Avocado")
                .Icon("icons/avocado.png")
                .Model("models/avocado.obj", "textures/avocado.png")
                .PreparedModel("chopped", "models/avocado-chopped.obj", "textures/avocado.png")
                .Crate()
                .Preps("chopped");

            Content.Station("comal")
                .Name("Comal")
                .Icon("icons/comal.png")
                .On(StationBase.Hob)
                .Prep("toasted", "Toasted")
                .Time(6f)
                .Model("models/comal.obj", "textures/comal.png", 0.9f)
                .Accepts("tortilla");

            Content.Recipe("taco")
                .Name("Taco")
                .Icon("icons/taco.png")
                .Part("tortilla", "toasted")
                .Part("Meat", "fried")
                .Part("Lettuce", "chopped")
                .Score(40)
                .Time(70);

            Content.Recipe("veggie-taco")
                .Name("Veggie Taco")
                .Icon("icons/veggie-taco.png")
                .Part("tortilla", "toasted")
                .Part("avocado", "chopped")
                .Part("Tomato", "chopped")
                .Score(36)
                .Time(70);

            Content.Recipe("fish-taco")
                .Name("Fish Taco")
                .Icon("icons/fish-taco.png")
                .Part("tortilla", "toasted")
                .Part("SushiFish", "chopped")
                .Part("avocado", "chopped")
                .Score(38)
                .Time(70);

            Content.Movement("hot-sauce")
                .Name("Hot Sauce")
                .Icon("icons/hot-sauce.png")
                .Pickup(5f, "models/hot-sauce.obj", "textures/hot-sauce.png", 2f)
                .Respawn(12f)
                .Speed(1.6f)
                .DashCooldown(0.5f)
                .Glow("#ff3a1a")
                .PlayAnimation("salsa-dance");

            Content.Movement("salsa-spill")
                .Name("Salsa Spill")
                .Icon("icons/salsa-spill.png")
                .Surface("#e2563f", "textures/salsa-spill.png")
                .Grip(0.15f)
                .Speed(1.1f);

            Content.Animation("taco-cheer")
                .Name("Taco Cheer")
                .Icon("icons/cheer.png")
                .Hop(0f, 0.5f, 0.6f)
                .Spin(0.5f, 0.5f)
                .Hop(1.0f, 0.4f, 0.35f)
                .OnServe("taco", "veggie-taco", "fish-taco");

            Content.Animation("salsa-dance")
                .Name("Salsa Dance")
                .Icon("icons/dance.png")
                .Wiggle(0f, 1.6f, 18f, 4)
                .Key(0f, AnimationChannel.OffsetY, 0f)
                .Key(0.4f, AnimationChannel.OffsetY, 0.12f)
                .Key(0.8f, AnimationChannel.OffsetY, 0f)
                .Key(1.2f, AnimationChannel.OffsetY, 0.12f)
                .Key(1.6f, AnimationChannel.OffsetY, 0f)
                .Emote(1);

            ctx.Log.Info("Taco Stand ready: " + Content.All.Count + " content items loaded in all");
        }
    }
}

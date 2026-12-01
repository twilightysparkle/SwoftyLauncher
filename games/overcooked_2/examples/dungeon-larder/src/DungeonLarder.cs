using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace DungeonLarder
{
    public sealed class DungeonLarderAddon : IAddon
    {
        internal const string Atlas = "art/atlas.png";

        public void Load(AddonContext ctx)
        {
            ContentApi.Ingredient("glowcap")
                .Name("Glowcap")
                .Category("Dungeon Larder")
                .Icon("art/glowcap.png")
                .Model("art/glowcap.obj", Atlas)
                .PreparedModel("chopped", "art/glowcap-chopped.obj", Atlas)
                .PreparedModel("stewed", "art/glowcap-stewed.obj", Atlas)
                .Crate()
                .Preps("chopped", "stewed");

            ContentApi.Ingredient("turnip")
                .Name("Turnip")
                .Category("Dungeon Larder")
                .Icon("art/turnip.png")
                .Model("art/turnip.obj", Atlas)
                .PreparedModel("chopped", "art/turnip-chopped.obj", Atlas)
                .PreparedModel("stewed", "art/turnip-stewed.obj", Atlas)
                .Crate()
                .Preps("chopped", "stewed");

            ContentApi.Station("stew-pot")
                .Name("Stew Pot")
                .Category("Dungeon Larder")
                .Icon("art/stewpot.png")
                .On(StationBase.Hob)
                .Prep("stewed", "Stewed")
                .Time(9f)
                .Model("art/stewpot.obj", Atlas)
                .Accepts("glowcap", "turnip");

            ContentApi.Recipe("glowcap-gruel")
                .Name("Glowcap Gruel")
                .Icon("art/glowcap-gruel.png")
                .Container("plate")
                .Part("glowcap", "stewed")
                .Score(30)
                .Time(75);

            ContentApi.Recipe("turnip-stew")
                .Name("Turnip Stew")
                .Icon("art/turnip-stew.png")
                .Container("plate")
                .Part("turnip", "stewed")
                .Part("glowcap", "chopped")
                .Score(50)
                .Time(95);

            ContentApi.Animation("gruel-slurp")
                .Name("Slurp")
                .OnServe("glowcap-gruel", "turnip-stew")
                .Key(0f, AnimationChannel.Pitch, 0f)
                .Key(0.25f, AnimationChannel.Pitch, -22f)
                .Key(0.9f, AnimationChannel.Pitch, -22f)
                .Key(1.2f, AnimationChannel.Pitch, 0f)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.5f, AnimationChannel.ScaleY, 1.12f)
                .Key(0.7f, AnimationChannel.ScaleY, 0.95f)
                .Key(0.9f, AnimationChannel.ScaleY, 1.1f)
                .Key(1.2f, AnimationChannel.ScaleY, 1f)
                .Hop(1.2f, 0.4f, 0.3f);

            ContentApi.Instructions("rat-run")
                .Name("Rat Run")
                .Title("Dungeon Kitchen")
                .Label("NEW RECIPES")
                .Page("Chop a glowcap, stew it in the stew pot and plate it: Glowcap Gruel.", "art/howto-gruel.png", "Glowcap Gruel")
                .Page("Chop and stew a turnip, chop a glowcap, and plate them together: Turnip Stew.", "art/howto-stew.png", "Turnip Stew")
                .Page("Every 40 seconds the portcullis slams shut. Pass food over the middle counters, or send it on the mine cart.", "art/howto-gates.png", "The Gates")
                .Page("A rat comes out of the hole in the middle to steal from the counters. Press any button next to it to shoo it away!", "art/howto-rat.png", "The Rat");
        }
    }
}

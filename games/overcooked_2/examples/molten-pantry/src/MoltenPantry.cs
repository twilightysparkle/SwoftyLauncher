using Swofty.Overcooked2;
using Swofty.Overcooked2.Content;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace MoltenPantry
{
    public sealed class MoltenPantryAddon : IAddon
    {
        internal const string Atlas = "art/atlas.png";

        public void Load(AddonContext ctx)
        {
            ContentApi.Ingredient("magma-pepper")
                .Name("Magma Pepper")
                .Category("Molten Pantry")
                .Icon("art/magma-pepper.png")
                .Model("art/magma-pepper.obj", Atlas)
                .PreparedModel("chopped", "art/magma-pepper-chopped.obj", Atlas)
                .PreparedModel("forged", "art/magma-pepper-forged.obj", Atlas)
                .Crate()
                .Preps("chopped", "forged");

            ContentApi.Ingredient("ember-potato")
                .Name("Ember Potato")
                .Category("Molten Pantry")
                .Icon("art/ember-potato.png")
                .Model("art/ember-potato.obj", Atlas)
                .PreparedModel("forged", "art/ember-potato-forged.obj", Atlas)
                .Crate()
                .Preps("forged");

            ContentApi.Station("forge")
                .Name("Basalt Forge")
                .Category("Molten Pantry")
                .Icon("art/forge.png")
                .On(StationBase.Hob)
                .Prep("forged", "Forged")
                .Time(8f)
                .Model("art/forge.obj", Atlas)
                .Accepts("magma-pepper", "ember-potato");

            ContentApi.Recipe("lava-jacket")
                .Name("Lava Jacket")
                .Icon("art/lava-jacket.png")
                .Container("plate")
                .Part("ember-potato", "forged")
                .Score(30)
                .Time(80);

            ContentApi.Recipe("molten-platter")
                .Name("Molten Platter")
                .Icon("art/molten-platter.png")
                .Container("plate")
                .Part("ember-potato", "forged")
                .Part("magma-pepper", "forged")
                .Score(60)
                .Time(100);

            ContentApi.Animation("anvil-strike")
                .Name("Anvil Strike")
                .OnServe("lava-jacket", "molten-platter")
                .Key(0f, AnimationChannel.Pitch, 0f)
                .Key(0.3f, AnimationChannel.Pitch, 18f)
                .Key(0.45f, AnimationChannel.Pitch, -26f)
                .Key(0.7f, AnimationChannel.Pitch, 0f)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.3f, AnimationChannel.ScaleY, 1.12f)
                .Key(0.45f, AnimationChannel.ScaleY, 0.82f)
                .Key(0.62f, AnimationChannel.ScaleY, 1.06f)
                .Key(0.8f, AnimationChannel.ScaleY, 1f)
                .Hop(0.85f, 0.45f, 0.35f)
                .Spin(0.85f, 0.45f, 1f);

            ContentApi.Animation("fan-the-flames")
                .Name("Fan the Flames")
                .Emote(1)
                .Wiggle(0f, 1.4f, 14f, 5)
                .Key(0f, AnimationChannel.ScaleY, 1f)
                .Key(0.35f, AnimationChannel.ScaleY, 0.9f)
                .Key(0.7f, AnimationChannel.ScaleY, 1.08f)
                .Key(1.05f, AnimationChannel.ScaleY, 0.9f)
                .Key(1.4f, AnimationChannel.ScaleY, 1f);

            ContentApi.Instructions("molten-forge")
                .Name("Molten Forge")
                .Title("Molten Forge")
                .Label("NEW RECIPES")
                .Page("Lay an ember potato on the basalt forge until it's forged, then plate it: a Lava Jacket.", "art/howto-jacket.png", "Lava Jacket")
                .Page("Chop a magma pepper and forge it, forge an ember potato, and plate them together: a Molten Platter.", "art/howto-platter.png", "Molten Platter")
                .Page("The vents glow and rumble, then erupt! Step off before they blow. The lava also surges over the moving walkways in turn: get off before it floods them.", "art/howto-lava.png", "Lava!")
                .Page("Ember the salamander scurries round the forge. Touch her for a hot-foot burst of speed!", "art/howto-ember.png", "Ember");
        }
    }
}

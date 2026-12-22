// std.left: a guest whose room is gone keeps the host's session on the screen, which stands still and which the game does
// not autosave. The native core says so in race.puppet_feed (`left`), and the player is told once each time.
define(["require", "exports", "../lib/log", "../lib/game"], function (require, exports, log, game) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const DIALOG = "project/modules/dialogsModule/components/HorizontalDialogBox";
    const DIALOG_TYPES = "project/modules/dialogsModule/data/DialogTypes";
    const LAYER_PRIORITY = "project/utils/VoltaLayerPriority";
    const FOCUS_PRIORITY = "project/utils/VoltaModuleFocusPriority";
    const EVENT = "race.puppet_feed";
    const TITLE = "You've left the room";
    const MESSAGE = "This session won't continue. Quit to the main menu and load your own career.";

    let m = null;
    let root = null;
    let shown = false;
    let told = false;

    function close() {
        shown = false;
        render();
    }

    function render() {
        if (!root || !m)
            return;
        m.preact.render(shown ? m.preact.h(m.Dialog.ModalHorizontalDialogBox, {
            showDialog: true,
            status: m.DialogTypes.EDialogStatus.DialogNegative,
            icon: "img/icons/warningDiamondSimple.svg",
            title: TITLE,
            richDescription: MESSAGE,
            defaultButtons: m.Dialog.DefaultDialogButtons.Confirm,
            onDefaultOK: close,
            layerPriority: m.LayerPriority.VoltaLayerPriority.ImportantDialogBox,
            focusModulePriority: m.Priority.VoltaModuleFocusPriority.ConfirmLoadSaveDialog,
        }) : null, root);
    }

    function feed(data) {
        const left = !!data && data.left === true;
        if (left === told)
            return;
        told = left;
        shown = left;
        if (left)
            log.core.info("the room is gone: this session stands still, and the player is told");
        render();
    }

    function install(context) {
        context.native.listen(EVENT, feed);
        return game.loadAll([DIALOG, DIALOG_TYPES, LAYER_PRIORITY, FOCUS_PRIORITY]).then((loaded) => {
            const found = {
                preact: context.modules.preact, Dialog: loaded[DIALOG], DialogTypes: loaded[DIALOG_TYPES],
                LayerPriority: loaded[LAYER_PRIORITY], Priority: loaded[FOCUS_PRIORITY],
            };
            if (!found.preact || !found.Dialog || !found.DialogTypes || !found.LayerPriority || !found.Priority) {
                log.core.warn("the notice for a room that was left is off: a game module it needs is not available");
                return false;
            }
            m = found;
            root = document.createElement("div");
            root.className = "swofty-left-root";
            document.body.appendChild(root);
            render();
            return true;
        });
    }

    exports.install = install;
    exports.TITLE = TITLE;
    exports.MESSAGE = MESSAGE;
});

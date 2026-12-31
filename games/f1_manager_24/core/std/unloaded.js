// std.unloaded: what a player reads when a career that a room or an addon put in did not get to its load. The native core says in
// career.load_failed whether the career that was open is whole again; when it is not, the core keeps autosave off.
// career.no_backup: an addon's career did not go in, because the running one could not be backed up.
define(["require", "exports", "../lib/log", "../lib/game"], function (require, exports, log, game) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const DIALOG = "project/modules/dialogsModule/components/HorizontalDialogBox";
    const DIALOG_TYPES = "project/modules/dialogsModule/data/DialogTypes";
    const LAYER_PRIORITY = "project/utils/VoltaLayerPriority";
    const FOCUS_PRIORITY = "project/utils/VoltaModuleFocusPriority";
    const EVENT = "career.load_failed";
    const NO_BACKUP_EVENT = "career.no_backup";
    const TITLE = "The room's career didn't load";
    const RESTORED = "The career you had open is back, and none of your saves were changed.";
    const LOST = "Don't save: this game now holds the room's data. Autosave is off. Quit to the main menu and load your own career.";
    const NO_BACKUP_TITLE = "Your career couldn't be backed up";

    let m = null;
    let root = null;
    let shown = null;

    function close() {
        shown = null;
        render();
    }

    function render() {
        if (!root || !m)
            return;
        m.preact.render(shown ? m.preact.h(m.Dialog.ModalHorizontalDialogBox, {
            showDialog: true,
            status: m.DialogTypes.EDialogStatus.DialogNegative,
            icon: "img/icons/warningDiamondSimple.svg",
            title: shown.title,
            richDescription: shown.text,
            defaultButtons: m.Dialog.DefaultDialogButtons.Confirm,
            onDefaultOK: close,
            layerPriority: m.LayerPriority.VoltaLayerPriority.ImportantDialogBox,
            focusModulePriority: m.Priority.VoltaModuleFocusPriority.ConfirmLoadSaveDialog,
        }) : null, root);
    }

    function failed(data) {
        shown = { title: TITLE, text: data && data.restored === true ? RESTORED : LOST };
        log.core.warn("a career did not load: " + shown.text);
        render();
    }

    function noBackup(data) {
        const addon = String((data && data.addon) || "An addon"), reason = String((data && data.reason) || "");
        shown = { title: NO_BACKUP_TITLE, text: addon + " wanted to put another career in. Your career stays as it is." + (reason ? " The backup failed: " + reason + "." : "") };
        log.core.warn("no backup of the running career: " + shown.text);
        render();
    }

    // Before the page's modules are there, as the core may say it at once.
    function listen(native) {
        native.listen(EVENT, failed);
        native.listen(NO_BACKUP_EVENT, noBackup);
    }

    function install(context) {
        return game.loadAll([DIALOG, DIALOG_TYPES, LAYER_PRIORITY, FOCUS_PRIORITY]).then((loaded) => {
            const found = {
                preact: context.modules.preact, Dialog: loaded[DIALOG], DialogTypes: loaded[DIALOG_TYPES],
                LayerPriority: loaded[LAYER_PRIORITY], Priority: loaded[FOCUS_PRIORITY],
            };
            if (!found.preact || !found.Dialog || !found.DialogTypes || !found.LayerPriority || !found.Priority) {
                log.core.warn("the notice for a room's career that did not load is off: a game module it needs is not available");
                return false;
            }
            m = found;
            root = document.createElement("div");
            root.className = "swofty-unloaded-root";
            document.body.appendChild(root);
            render();
            return true;
        });
    }

    exports.listen = listen;
    exports.install = install;
    exports.TITLE = TITLE;
    exports.RESTORED = RESTORED;
    exports.LOST = LOST;
    exports.NO_BACKUP_TITLE = NO_BACKUP_TITLE;
});

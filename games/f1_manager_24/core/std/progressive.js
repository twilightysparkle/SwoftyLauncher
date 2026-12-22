// std.progressive: the notice a Progressive career shows when the game rolls into a new season while it is open. The
// launcher's career/of reply carries the career's `progressive` marker ({start, settings, applied}); the dialog
// appears once per session when the game's season is past the marker's year, and is inert for any other career.
define(["require", "exports", "../lib/log", "../lib/game", "./career"], function (require, exports, log, game, career) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const DIALOG = "project/modules/dialogsModule/components/HorizontalDialogBox";
    const DIALOG_TYPES = "project/modules/dialogsModule/data/DialogTypes";
    const LAYER_PRIORITY = "project/utils/VoltaLayerPriority";
    const FOCUS_PRIORITY = "project/utils/VoltaModuleFocusPriority";
    const TITLE = "New season";
    const POLL_MS = 5000;

    let m = null;
    let root = null;
    let shown = null;
    let announced = false;
    let timer = null;

    function target(marker, season) {
        if (!marker || !(Number(marker.start) > 0) || !(Number(marker.year) > 0))
            return null;
        const now = Number(season);
        if (!(now > marker.year))
            return null;
        const end = marker.settings ? Number(marker.settings.end_year) : NaN;
        if (end > 0 && now > end)
            return null;
        return now;
    }

    function message(year) {
        return "New season: your Progressive career moves to " + year + ". Save, close the game and press Play in Swofty Launcher to load the " + year + " season.";
    }

    function season() {
        try {
            const race = m.DS.getValue(["Races"], "nextRaceID");
            if (race === undefined || race === null)
                return null;
            const id = m.DS.getValue(["Races", race + ""], "seasonID");
            return typeof id === "number" && id >= 1950 ? id : null;
        }
        catch (e) {
            return null;
        }
    }

    function close() {
        shown = null;
        render();
    }

    function render() {
        if (!root || !m.preact)
            return;
        const h = m.preact.h;
        if (!shown) {
            m.preact.render(null, root);
            return;
        }
        m.preact.render(h(m.Dialog.ModalHorizontalDialogBox, {
            showDialog: true,
            status: m.DialogTypes.EDialogStatus.DialogNegative,
            icon: "img/icons/crossOutline.svg",
            title: TITLE,
            richDescription: shown,
            defaultButtons: m.Dialog.DefaultDialogButtons.Confirm,
            onDefaultOK: close,
            layerPriority: m.LayerPriority.VoltaLayerPriority.ImportantDialogBox,
            focusModulePriority: m.Priority.VoltaModuleFocusPriority.ConfirmLoadSaveDialog,
        }), root);
    }

    function check() {
        if (announced)
            return;
        const year = target(career.progressive(), season());
        if (year === null)
            return;
        announced = true;
        log.core.info("progressive: the game is in " + year + ", the career file is not yet");
        shown = message(year);
        render();
    }

    function install(context) {
        return game.loadAll([DIALOG, DIALOG_TYPES, LAYER_PRIORITY, FOCUS_PRIORITY]).then((loaded) => {
            m = {
                DS: context.modules.DataStore, preact: context.modules.preact,
                Dialog: loaded[DIALOG], DialogTypes: loaded[DIALOG_TYPES],
                LayerPriority: loaded[LAYER_PRIORITY], Priority: loaded[FOCUS_PRIORITY],
            };
            if (!m.DS || !m.preact || !m.Dialog || !m.DialogTypes || !m.LayerPriority || !m.Priority) {
                log.core.warn("the progressive notice is off: a game module it needs is not available");
                return false;
            }
            root = document.createElement("div");
            root.className = "swofty-progressive-root";
            document.body.appendChild(root);
            timer = setInterval(check, POLL_MS);
            return true;
        });
    }

    exports.install = install;
    exports.target = target;
    exports.message = message;
    exports.check = check;
});

// The stop before a race weekend: the next race's track is named by the career's database but isn't in the game (its
// addon is off or not installed), so the Continue press that would load that weekend, which crashes the game, shows
// a message naming the track and the addon with one button back, and the weekend never starts.
define(["require", "exports", "./log", "./game"], function (require, exports, log, game) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const DIALOG = "project/modules/dialogsModule/components/HorizontalDialogBox";
    const DIALOG_TYPES = "project/modules/dialogsModule/data/DialogTypes";
    const LAYER_PRIORITY = "project/utils/VoltaLayerPriority";
    const FOCUS_PRIORITY = "project/utils/VoltaModuleFocusPriority";
    const WEEKEND_ADVANCES = [5, 17, 18, 19, 20, 21, 22, 39, 40, 41, 42];
    const WEEKEND_EVENTS = ["AdvanceToNextEvent", "ConfirmSponsorRaceBonuses", "GenerateRaceBonusOptions"];

    let m = null;
    let ctx = null;
    let root = null;
    let shown = null;
    let latched = null;
    let watching = null;

    function read(path, prop) {
        try {
            const value = m.DS.getValue(path, prop);
            return value === undefined ? null : value;
        }
        catch (e) {
            return null;
        }
    }

    function nextTrack() {
        const race = read(["Races"], "nextRaceID");
        if (race === null)
            return null;
        const id = read(["Races", race + ""], "trackID");
        return typeof id === "number" ? { race, id } : null;
    }

    function describe(id) {
        const off = ctx.registry.off_tracks.find((t) => t.id === id);
        if (off && off.addon_name)
            return { track: off.name, addon: off.addon_name, why: "off" };
        if (off)
            return { track: off.name.replace(/ \(not installed\)$/, ""), addon: null, why: "not installed" };
        const on = ctx.registry.records.track.find((r) => ctx.trackIdOf(r.data || {}) === id);
        if (on) {
            const owner = ctx.registry.addons.find((a) => a.id === on.addon);
            return { track: (on.data && on.data.name) || "track " + id, addon: owner ? owner.name : on.addon, why: "not loaded" };
        }
        return { track: "track " + id, addon: null, why: "not installed" };
    }

    function message(id) {
        const d = describe(id);
        const first = "This career's next race is at " + d.track + " (track id " + id + "), ";
        if (d.why === "off")
            return first + "which is in the addon " + d.addon + ", and that addon is off. Playing it would crash the game. Turn the addon on in Swofty Launcher, close the game and press Play again.";
        if (d.why === "not loaded")
            return first + "which is in the addon " + d.addon + ", but the game didn't load that track. Playing it would crash the game. Close the game and press Play again.";
        return first + "which no installed addon has. Playing it would crash the game. Install the addon that has that track and turn it on in Swofty Launcher, close the game and press Play again.";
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
            title: "This race can't be played",
            richDescription: shown,
            defaultButtons: m.Dialog.DefaultDialogButtons.Confirm,
            onDefaultOK: close,
            layerPriority: m.LayerPriority.VoltaLayerPriority.ImportantDialogBox,
            focusModulePriority: m.Priority.VoltaModuleFocusPriority.ConfirmLoadSaveDialog,
        }), root);
    }

    function blocks(advance, next, available) {
        if (WEEKEND_ADVANCES.indexOf(advance) < 0)
            return false;
        return !!next && !available(next.id);
    }

    function unavailable(id) {
        const listed = ctx.registry.off_tracks.some((t) => t.id === id);
        return listed || !ctx.tracks.available(id);
    }

    function stopFor() {
        const advance = read(["Calendar", "NextEvent"], "advanceType");
        const next = nextTrack();
        if (blocks(advance, next, (id) => !unavailable(id)))
            return next;
        if (latched !== null && next && next.race === latched && unavailable(next.id))
            return next;
        return null;
    }

    function show(next, why) {
        const text = message(next.id);
        log.core.warn("stopped before the weekend (" + why + "): race " + next.race + " is at track " + next.id + " (track.slots: " + ctx.tracks.slotStatus() + "); " + text);
        latched = next.race;
        shown = text;
        render();
    }

    function onAdvance(advance) {
        try {
            if (WEEKEND_ADVANCES.indexOf(advance) < 0)
                return;
            const next = nextTrack();
            if (next && unavailable(next.id) && shown === null)
                show(next, "weekend preparation, advance type " + advance);
        }
        catch (e) {
            log.core.error("the weekend stop failed on an advance type change", e);
        }
    }

    function hook() {
        const Engine = m.Engine;
        const send = Engine.sendEvent;
        if (send.__swoftyStop)
            return;
        Engine.sendEvent = function (name) {
            try {
                log.core.info("sendEvent " + name);
                if (WEEKEND_EVENTS.indexOf(name) >= 0) {
                    const next = stopFor();
                    if (next) {
                        show(next, "event " + name);
                        return undefined;
                    }
                }
            }
            catch (e) {
                log.core.error("the weekend stop failed for " + name, e);
            }
            return send.apply(this, arguments);
        };
        Engine.sendEvent.__swoftyStop = true;
    }

    function install(context) {
        ctx = context;
        return game.loadAll([DIALOG, DIALOG_TYPES, LAYER_PRIORITY, FOCUS_PRIORITY]).then((loaded) => {
            m = {
                Engine: ctx.modules.Engine, DS: ctx.modules.DataStore, preact: ctx.modules.preact,
                Dialog: loaded[DIALOG], DialogTypes: loaded[DIALOG_TYPES],
                LayerPriority: loaded[LAYER_PRIORITY], Priority: loaded[FOCUS_PRIORITY],
            };
            if (!m.Engine || !m.Engine.sendEvent || !m.DS || !m.preact || !m.Dialog || !m.DialogTypes || !m.LayerPriority || !m.Priority) {
                log.core.warn("the weekend stop is off: a game module it needs is not available");
                return false;
            }
            root = document.createElement("div");
            root.className = "swofty-stop-root";
            document.body.appendChild(root);
            hook();
            if (ctx.data && ctx.data.watch)
                watching = ctx.data.watch(["Calendar", "NextEvent"], "advanceType", onAdvance);
            log.core.info("the weekend stop is on");
            return true;
        });
    }

    exports.install = install;
    exports.blocks = blocks;
});

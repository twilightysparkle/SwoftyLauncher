// While the host's career loads into a guest's game, what the guest sets up is lost with the screen it is set up on. So the
// set-up screens take no input until the load is over, and the game's own start button says why. It opens as soon as
// anything is unclear: no room, no link, no word from the launcher, or a load that takes too long. The options menu and
// every dialog of the game stay usable, and so does all that lies over the game's page, such as the chat.
define(["./kit", "./native", "./note", "./words"], function (Kit, Native, Note, Words) {
    "use strict";

    // The core gives a load's wait up after 100 s.
    var LIMIT_MS = 110000;
    // The page asks the launcher every 2 s.
    var UNHEARD_MS = 10000;
    var LOOK_MS = 500;
    var SAY_AGAIN_MS = 6000;
    var CONTINUE = "project/components/ContinueButton";
    var INPUT = "common/core/Input";
    var OWN_INPUT = "project/utils/VoltaInput";
    var TOASTS = "project/utils/NotificationsService";
    var LOCK_ICON = "img/icons/lock.svg";
    var SETTINGS = "SettingsButton_root";
    var SCREENS = ["PreSession", "CarSetup", "PreSessionDriverSetup", "PreSessionCarStrategy", "StrategyViewSelection", "StrategyViewEditor",
        "Warehouse", "WarehouseAerodynamicPart", "WarehousePowerTrainPart", "WarehouseManufacture", "WarehouseNewDesign"];
    var MOUSE = ["mousedown", "click", "dblclick"];
    var TEXT = "Set up your cars when it is in your game";
    var REPLACED = "It replaces what you changed here";
    // Over the game's page: the mounts of every addon, and the menu page opened by itself.
    var OURS = ["swofty-root", "swofty-menu-root"];
    var CHAT = ["mp-chat-panel", "mp-chat-quick"];
    var OVERVIEW = "SessionOverview";
    // The game sends these only for a choice the player made.
    var CHANGES = ["setup_preview", "setup_update", "setup_best", "tyre_select", "fuel_load", "run_plan", "strategy", "strategy_update",
        "strategy_delete"];

    // What the room says: "loads" for a guest whose game takes the host's career, "done" when it surely doesn't, or null
    // when nobody knows. A career that waits until the player opens another save is not loading.
    function said(state) {
        if (!state || !state.room || state.error || !state.live || !state.link || state.link.state !== "live")
            return null;
        var live = state.live;
        var me = (live.members || []).filter(function (m) { return m.id === live.me; })[0];
        if (!me)
            return null;
        return live.not_live_kind === "importing" && live.career_held !== true && !me.host && !me.spectator && state.room.host !== true ? "loads" : "done";
    }

    // Locked from the first word of a load to its end. A word that is missing in between opens it, but the time goes on.
    function timer(limit) {
        var since = null;
        return function (word, now) {
            if (word === "done")
                since = null;
            if (word !== "loads")
                return false;
            if (since === null)
                since = now;
            return now - since < limit;
        };
    }

    function within(element, name) {
        for (var e = element; e; e = e.parentNode)
            if (e.classList && e.classList.contains(name))
                return true;
        return false;
    }

    function isPress(e) {
        return !e.button || typeof e.button.isPressed !== "function" || e.button.isPressed();
    }

    function clock() {
        return typeof performance !== "undefined" && performance.now ? performance.now() : Date.now();
    }

    function mount(std, store) {
        if (!std.screen || std.screen.view !== "RaceWeekend" || typeof store.heardAt !== "function")
            return function () { };
        var native = Native.create(std);
        var undo = [];
        var gone = false;
        var place = "";
        var locks = timer(LIMIT_MS);
        var locked = false;
        var signal = null;
        var pass = [];
        var toasts = null;
        var toldAt = null;
        var input = null;
        var changed = false;
        var loading = false;

        function title() {
            var live = store.get() && store.get().live;
            return Words.loading(((live && live.members) || []).filter(function (m) { return m.host; })[0]);
        }

        function word() {
            var age = Date.now() - store.heardAt();
            return age >= -UNHEARD_MS && age <= UNHEARD_MS ? said(store.get()) : null;
        }

        // Listens to the game's input only while the lock is on.
        function hold(on) {
            MOUSE.forEach(function (name) { document[on ? "addEventListener" : "removeEventListener"](name, onMouse, true); });
            if (signal)
                signal[on ? "add" : "remove"](onInput);
        }

        function look() {
            var heard = word();
            var now = !gone && locks(heard, clock()) && SCREENS.indexOf(place) >= 0;
            // The load took the changes with it, whatever screen it ended on.
            if (loading && heard === "done")
                changed = false;
            loading = heard === "loads" || (loading && heard === null);
            if (now === locked)
                return now;
            locked = now;
            hold(now);
            button.redraw();
            if (now && changed)
                toast(REPLACED);
            changed = false;
            return now;
        }

        function holds() {
            return look() && !(std.menu && std.menu.isOpen) && !Native.covered();
        }

        // The keys of someone who writes in the chat are no try to set a car up.
        function chatting() {
            return !!(input && input.isTextInputOccurring && input.isTextInputOccurring()) ||
                CHAT.some(function (name) { return document.getElementsByClassName(name).length > 0; });
        }

        function tell() {
            if (toldAt === null || clock() - toldAt >= SAY_AGAIN_MS)
                toast(TEXT);
        }

        function toast(text) {
            if (!toasts)
                return;
            toldAt = clock();
            try {
                toasts.show(title(), 0, LOCK_ICON, undefined, Note.description(std, text), { duration: SAY_AGAIN_MS });
            } catch (e) {
                toasts = null;
                std.log.warn("loadlock: the game's toast failed", e);
            }
        }

        function onInput(e) {
            if (!e || pass.indexOf(e.inputName) >= 0 || !holds())
                return false;
            if (isPress(e) && e.button && !chatting())
                tell();
            return true;
        }

        function onMouse(e) {
            if ([SETTINGS].concat(OURS).some(function (name) { return within(e.target, name); }) || !holds())
                return;
            e.stopImmediatePropagation();
            e.preventDefault();
            tell();
        }

        var button = native.wrap(CONTINUE, "_ContinueButton", {
            when: function () { return locked; },
            props: function (props) {
                props.label = Kit.model.gameText(title());
                props.subLabel = Kit.model.gameText(TEXT);
                props.disabled = true;
                return props;
            }
        });
        native.watchScreen(function (at) {
            place = at.name;
            if (SCREENS.indexOf(place) < 0 && place !== OVERVIEW)
                changed = false;
            look();
        });
        undo.push(store.watch(said, look));
        var orders = std.native.on("race.local_command", function (d) {
            if (d && !locked && SCREENS.indexOf(place) >= 0 && CHANGES.indexOf(d.command) >= 0)
                changed = true;
        });
        undo.push(function () { orders.remove(); });
        var every = std.every(LOOK_MS, look);
        undo.push(function () { every.remove(); });
        std.game.require(TOASTS).then(function (m) {
            toasts = m && typeof m.show === "function" ? m : null;
        }, function () { return null; });
        Promise.all([std.game.require(INPUT), std.game.require(OWN_INPUT)]).then(function (m) {
            var own = m[1] && m[1].VoltaInput;
            if (gone || !m[0] || !m[0].onShouldBlockInput || !own || !own.ToggleOptions)
                return;
            input = m[0];
            signal = input.onShouldBlockInput;
            pass = [own.ToggleOptions];
            hold(locked);
        }).then(null, function (e) { std.log.warn("loadlock: only the mouse is held: " + ((e && e.message) || e)); });
        look();

        return function () {
            gone = true;
            locked = false;
            hold(false);
            undo.splice(0).forEach(function (f) { f(); });
            native.remove();
        };
    }

    return { id: "loadlock", covers: [], mount: mount, model: { said: said, timer: timer, LIMIT_MS: LIMIT_MS, UNHEARD_MS: UNHEARD_MS } };
});

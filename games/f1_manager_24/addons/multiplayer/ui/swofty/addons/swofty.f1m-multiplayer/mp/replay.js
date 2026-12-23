// The game's banner for a crash, a spin or a slow stop offers its replay. A guest's game has it only in a room whose games
// all share their replays (`race.replays`); in any other the banner only says what happened.
define(["./native"], function (Native) {
    "use strict";

    var BANNER = "project/modules/raceWeekend/notifications/ReplayNotification";
    var PRESSES = ["onClick", "onMouseDown", "onMouseEnter", "onMouseLeave"];

    function guestIn(state) {
        var live = state && state.room ? state.live : null;
        var me = live ? (live.members || []).filter(function (m) { return m.id === live.me; })[0] : null;
        return !!(live && live.race && live.race.session && !live.not_live && me && !me.host);
    }

    function plainIn(state) { return guestIn(state) && state.live.race.replays !== true; }

    function without(vnode, box, name) {
        return Native.inside(vnode, box, function (v) {
            return Object.assign({}, v, { children: (v.children || []).filter(function (c) { return !Native.hasClass(c, name); }) });
        });
    }

    function plain(vnode) {
        var out = without(vnode, "ReplayNotification_text", "ReplayNotification_watchLabel");
        out = without(out, "ReplayNotification_inputContainer", "ReplayNotification_inputIcon");
        return Native.inside(out, "ReplayNotification_buttonBehaviour", function (v) {
            var a = Object.assign({}, v.attributes);
            PRESSES.forEach(function (name) { delete a[name]; });
            return Object.assign({}, v, { attributes: a });
        });
    }

    function mount(std, store) {
        if (!std.screen || std.screen.view !== "RaceWeekend")
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var wrap = native.wrap(BANNER, "ReplayNotification", {
            when: function () { return plainIn(store.get()); },
            render: function (vnode, it) {
                // The pad's button for it doesn't go through what is drawn.
                if (!it.self.f1mPlain) {
                    var own = it.self.onSelect;
                    it.self.f1mPlain = true;
                    it.self.onSelect = function () {
                        // The same banner can offer its replay again.
                        return !gone && plainIn(store.get()) ? undefined : own.apply(this, arguments);
                    };
                }
                return plain(vnode);
            }
        });
        var off = store.watch(plainIn, function () { wrap.redraw(); });
        return function () {
            gone = true;
            off();
            native.remove();
        };
    }

    return { id: "replay", covers: [], mount: mount, model: { guestIn: guestIn, plainIn: plainIn, plain: plain } };
});

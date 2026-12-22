// Keeps a room's players on their teams: while a room's career plays, the game's two "Switch team" buttons (the new
// season's target and the game over screen) stay but are off and say why. A room can't follow a career to another team.
define(["./native", "./teams"], function (Native, Teams) {
    "use strict";

    var SCREENS = [
        ["project/modules/fanfareModule/components/fanfares/FanfareNewSeasonTarget", "_FanfareNewSeasonObjectives"],
        ["project/modules/loadSave/GameOverScreen", "_GameOverScreen"]
    ];
    var SWITCH_ICON = "img/icons/swap.svg";
    var SWITCH_LABEL = "[TEAMPRINCIPAL_SWITCH_TEAM]";
    var LOCK_ICON = "img/icons/lock.svg";
    var model = Teams.model;

    // The room whose career plays, or null. Once it played it stays kept while the link or the live list is missing, until
    // the room is closed or left.
    function kept(state, before) {
        var room = state && state.room;
        if (!room || (state.link && state.link.state === "closed"))
            return null;
        var code = String(room.code || "");
        if (!state.live && !(before && before.code === code))
            return null;
        var seats = model.seats(state);
        var me = seats && seats.members.filter(function (m) { return m.id === seats.me; })[0];
        return { code: code, team: me ? me.team : before && before.code === code ? before.team : null, names: room.team_names || {} };
    }

    function reason(room, words) {
        return room.team ? "You keep " + model.teamName(room.names, room.team, words) + " in this room" : "Teams stay as they are in this room";
    }

    function literal(text) {
        return "[STRING_LITERAL:Value=|" + String(text).replace(/\|/g, "/") + "|]";
    }

    function isSwitch(vnode) {
        var a = vnode.attributes;
        return !!a && a.label === SWITCH_LABEL && a.icon === SWITCH_ICON;
    }

    // The tree with the switch button off. The game's own tree is never changed in place.
    function lock(vnode, why) {
        if (Array.isArray(vnode)) {
            var list = vnode.map(function (v) { return lock(v, why); });
            return list.some(function (v, i) { return v !== vnode[i]; }) ? list : vnode;
        }
        if (!vnode || typeof vnode !== "object" || vnode.nodeName === undefined)
            return vnode;
        if (isSwitch(vnode))
            return Object.assign({}, vnode, { attributes: Object.assign({}, vnode.attributes, { label: literal(why), icon: LOCK_ICON, disabled: true }) });
        var a = vnode.attributes;
        var children = lock(vnode.children, why);
        var buttons = a && Array.isArray(a.buttons) ? lock(a.buttons, why) : null;
        if (children === vnode.children && (!buttons || buttons === a.buttons))
            return vnode;
        return Object.assign({}, vnode, { children: children, attributes: buttons ? Object.assign({}, a, { buttons: buttons }) : a });
    }

    function mount(std, store) {
        if (!std.screen || std.screen.view !== "TeamManagement")
            return function () { };
        var native = Native.create(std);
        var room = null;
        var wraps = [];
        var redraw = function () { wraps.forEach(function (w) { w.redraw(); }); };
        var words = model.words(std, redraw);
        var look = function (state) { room = kept(state, room); };
        look(store.get());
        wraps = SCREENS.map(function (screen) {
            return native.wrap(screen[0], screen[1], {
                when: function () { return !!room; },
                render: function (vnode) { return lock(vnode, reason(room, words)); }
            });
        });
        var off = store.watch(function (state) { return state; }, function (state) {
            var before = room;
            look(state);
            if (!room !== !before || (room && room.team !== before.team))
                redraw();
        });
        return function () {
            room = null;
            off();
            native.remove();
        };
    }

    return { id: "keepteam", covers: [], mount: mount, model: { kept: kept, reason: reason, lock: lock } };
});

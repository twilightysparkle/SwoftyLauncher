// Keeps a guest's own careers: the game's save screen lists every save of the player, and overwriting one while the room's
// career is loaded would replace it. Only the room's own save, which the launcher names after reading the file, and the new
// saves this page saw the game make can be overwritten. The page can't read whose career any other save is, so those are
// off, with a line. "New save", deleting and the host's game stay as they are.
define(["./native"], function (Native) {
    "use strict";

    var INFO = "project/modules/loadSave/SaveFileInfo";
    var LIST = "project/modules/loadSave/SaveDataPanel";
    var OVERWRITE = "[LOADSAVE_OVERWRITE_DATA]";
    var NEW = "[LOADSAVE_NEWSAVE]";
    var LOCK_ICON = "img/icons/lock.svg";
    // Also true with a career of their own open, and after the room.
    var LINE = "This save can't be overwritten now. Use New save instead.";

    function isGuest(state) {
        var live = state && state.live;
        var me = ((live && live.members) || []).filter(function (m) { return m.id === live.me; })[0];
        return !!(state && state.room) && !(me ? me.host : state.room.host);
    }

    // The room's engine isn't sure that the career open is the room's: the player may have one of their own open, which must
    // not go into the room's save, but it can be the room's as well, so theirs stay off too. What was so (`before`) holds
    // while the engine says nothing.
    function unsure(state, before) {
        return state && state.live ? state.live.career_held === true : !!before;
    }

    // The game keeps the room's career after its room is closed or left, so a guest's page stays careful until it ends.
    function guards(state, before) {
        return state && state.room ? isGuest(state) : !!before;
    }

    // [ms, s, min, h, day, month, year], as the game's saves have it.
    function later(a, b) {
        for (var i = 6; i >= 0; i--)
            if ((Number(a[i]) || 0) !== (Number(b[i]) || 0))
                return (Number(a[i]) || 0) > (Number(b[i]) || 0);
        return false;
    }

    // The save that "New save" made: the only one that was not listed before, and written after every one that was. An
    // older save that only shows up late is not later than the others.
    function fresh(before, now) {
        var all = Object.keys(before);
        var made = Object.keys(now).filter(function (slot) {
            return !(slot in before) && Array.isArray(now[slot]) && all.every(function (s) { return Array.isArray(before[s]) && later(now[slot], before[s]); });
        });
        return all.length && made.length === 1 ? made[0] : null;
    }

    function mapped(vnode, fn) {
        if (Array.isArray(vnode)) {
            var list = vnode.map(function (v) { return mapped(v, fn); });
            return list.some(function (v, i) { return v !== vnode[i]; }) ? list : vnode;
        }
        if (!vnode || typeof vnode !== "object" || vnode.nodeName === undefined)
            return vnode;
        var own = fn(vnode);
        if (own !== vnode)
            return own;
        var children = mapped(vnode.children, fn);
        return children === vnode.children ? vnode : Object.assign({}, vnode, { children: children });
    }

    function has(vnode, label) {
        return !!vnode && ([].concat(vnode.children || [])).some(function (c) { return !!c && !!c.attributes && c.attributes.label === label; });
    }

    // The game's panel with its overwrite button off, and the line above its buttons in the look of the game's own warnings.
    function lock(vnode, h) {
        return mapped(vnode, function (v) {
            if (!has(v, OVERWRITE))
                return v;
            return h("div", {}, h("div", { className: "SaveFileInfo_dlcError" }, LINE), Object.assign({}, v, {
                children: [].concat(v.children).map(function (c) {
                    return c && c.attributes && c.attributes.label === OVERWRITE
                        ? Object.assign({}, c, { attributes: Object.assign({}, c.attributes, { icon: LOCK_ICON, disabled: true, onSelect: function () { } }) }) : c;
                })
            }));
        });
    }

    function mount(std, store) {
        if (!std.screen || ["TeamManagement", "RaceWeekend"].indexOf(std.screen.view) < 0 || !std.game || !std.game.data)
            return function () { };
        var native = Native.create(std);
        var data = std.game.data;
        var on = guards(store.get(), false);
        var other = unsure(store.get(), false);
        var made = {};
        var asked = null;
        var shown = {};

        // The saves the game's own list shows, with their times.
        function listed(items) {
            var out = {};
            (items || []).forEach(function (item) {
                var slot = item && item.context ? data.get(item.context, "slotName", null) : null;
                if (slot)
                    out[String(slot)] = data.get(item.context, "modificationTime", null);
            });
            return out;
        }

        function settle() {
            var slot = asked && fresh(asked, shown);
            if (!slot)
                return;
            made[slot] = true;
            asked = null;
        }

        function roomSave() {
            var room = (store.get() || {}).room;
            return room && room.slot ? String(room.slot) : null;
        }

        function allowed(info) {
            var slot = info && info.context ? data.get(info.context, "slotName", null) : null;
            if (!slot || other)
                return false;
            settle();
            return made[slot] === true || roomSave() === String(slot);
        }

        var saving = function (props) { return on && !!props.saveGameMode; };
        var panels = [
            native.wrap(INFO, "SaveFileInfo", {
                inner: true,
                when: saving,
                render: function (vnode, it) {
                    var ours = false;
                    try {
                        ours = allowed(it.props.slotData);
                    } catch (e) {
                        std.log.warn("own saves: the save's name can't be read, so it can't be overwritten", e);
                    }
                    return ours ? vnode : lock(vnode, it.h);
                }
            }),
            native.wrap(LIST, "SaveDataPanel", {
                inner: true,
                when: saving,
                render: function (vnode, it) {
                    shown = listed(it.state.filteredList);
                    settle();
                    return mapped(vnode, function (v) {
                        var make = v.attributes && v.attributes.label === NEW ? v.attributes.onSelect : null;
                        return typeof make !== "function" ? v : Object.assign({}, v, { attributes: Object.assign({}, v.attributes, { onSelect: function () {
                            // Without the room's save in the list it can't be told whether that list is whole.
                            asked = !other && roomSave() in shown ? shown : null;
                            return make.apply(this, arguments);
                        } }) });
                    });
                }
            })
        ];
        var off = store.watch(function (state) { return state; }, function (state) {
            var before = on;
            var had = other;
            on = guards(state, before);
            other = unsure(state, had);
            if (on !== before || other !== had)
                panels.forEach(function (p) { p.redraw(); });
        });
        return function () {
            on = false;
            off();
            native.remove();
        };
    }

    return { id: "ownsaves", covers: [], mount: mount, model: { isGuest: isGuest, guards: guards, later: later, fresh: fresh, lock: lock }, LINE: LINE };
});

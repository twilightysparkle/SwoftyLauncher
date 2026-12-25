// The room chat in the game: a side panel in the career, and during a session a narrow column beside the timing list,
// which is empty but for the last few messages until the player opens it.
//
// The game never listens to the page's key events. It reads its own buttons every frame (common/core/Input) and asks
// `onShouldBlockInput` before each one is used. So while a player types, that signal answers yes to everything, and the
// answer comes from the focused element itself: once the field is not focused any more, the keys are the game's again.
// The key that ends the typing stays blocked until it is up, because the game sees the same press a frame later.
//
// The game's own text field takes Enter from the page's key event and from its Select button alike, because a key the
// game has bound may reach the page as a button only. So does this one, and the same for the arrows that pick a phrase.
define(["./kit", "./motion", "./place", "./clock"], function (Kit, Motion, Place, Clock) {
    "use strict";

    var BODY_MAX = 300;
    var NAME_MAX = 24;
    var PIECE = 18;
    var COUNT_FROM = 240;
    var GROUP_MS = 5 * 60000;
    var FRESH_MS = 30000;
    var NOTHING = "0";
    var RACE_BUTTON = "UtilityBar_button options darkBorder tabStyle fullOpacity border";
    var FEED_MAX = 3;
    var RECENT = 3;
    var FEED_TEXT = 90;
    var FEED_CUT_TEXT = 36;
    var COG = ".MainNavigationBar_footerBar .MainNavigationBar_settingsButton";
    var COG_GAP = 0.35;
    var FOLLOW_MS = 400;
    var HOME_COLUMN = ".Dashboard_content .DashboardEventPanel_root";
    var FRAME_MS = 16;
    var LAID_OUT_MS = 100;
    var LAYOUT_TRIES = 10;
    var HUB_ENTRY = "mp-chat-entry-hub";
    var HUB_LINE = "mp-chat-heard";
    var RACE_ENTRY = "mp-chat-entry-race";
    var PANEL = "mp-chat-panel";
    var OPEN_HOLD_MS = 300;
    var CLOSE_HOLD_MS = 500;
    var UP_HOLD_MS = 120;
    // The two ways of one press are frames apart, not longer.
    var SAME_PRESS_MS = 300;
    // Two parts of the game's input can tell of one button at once.
    var SAME_BUTTON_MS = 20;
    // The game binds letters to its arrows too, so a letter gets the time to reach the field first.
    var ARROW_MS = 60;
    var MUTED_MAX = 40;
    var KEY = { enter: 13, escape: 27, up: 38, down: 40, tab: 9, t: 84 };
    var COMPOSING = 229;
    var NAMED = { Enter: KEY.enter, NumpadEnter: KEY.enter, Escape: KEY.escape, ArrowUp: KEY.up, ArrowDown: KEY.down, Tab: KEY.tab };
    var INPUT = "common/core/Input";
    var INPUT_TYPES = "common/core/InputTypes";
    var RACE_VIEW = "project/modules/raceWeekend/RaceView";
    var CAREER = ["Ready", "Nearly done", "Need a few minutes", "Well done"];
    var SESSION = ["Ready", "One minute", "Well done", "Sorry", "Good luck"];
    var CONTROL = /[\u0000-\u001f\u007f-\u009f\u2028\u2029]+/g;
    // Characters that hide text or turn its direction around, and piles of marks that draw over the lines above.
    var UNSEEN = /[\u00ad\u061c\u180e\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff\ufff9-\ufffb]+/g;
    var PILED = /([\u0300-\u036f]{2})[\u0300-\u036f]+/g;

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function clean(text, max) {
        var s = String(text === null || text === undefined ? "" : text)
            .replace(CONTROL, " ").replace(UNSEEN, "").replace(PILED, "$1").replace(/\s+/g, " ").trim();
        var chars = Array.from(s);
        return chars.length <= max ? s : chars.slice(0, max - 1).join("").trim() + "\u2026";
    }

    // Null when the text wraps by itself; else its words, with every long one cut into parts that fit a line.
    function pieces(text) {
        var words = text.split(" ");
        if (!words.some(function (w) { return w.length > PIECE; }))
            return null;
        var out = [];
        words.forEach(function (w) {
            var chars = Array.from(w);
            for (var i = 0; i < chars.length; i += PIECE)
                out.push({ text: chars.slice(i, i + PIECE).join(""), last: i + PIECE >= chars.length });
        });
        return out;
    }

    // As much of a message as two lines hold.
    function short(text) {
        return clean(text, pieces(text) ? FEED_CUT_TEXT : FEED_TEXT);
    }

    function clock(at, now, offset) {
        if (typeof at !== "number" || !isFinite(at) || at <= 0)
            return "";
        var when = Clock.read(at, offset);
        return when.day === Clock.read(now, offset).day ? when.time : when.date + "/" + (when.month + 1) + " " + when.time;
    }

    function keyOf(e) {
        return NAMED[e.key] || NAMED[e.code] || e.keyCode || e.which || 0;
    }

    function members(state) {
        return list(state && state.room && state.live && state.live.members);
    }

    function own(state) {
        var id = state && state.live ? state.live.me : null;
        return members(state).filter(function (m) { return m.id === id; })[0] || null;
    }

    // Today a line carries only a name. Two players with one name give nobody: no colour is better than a wrong one.
    function sender(state, line) {
        var all = members(state);
        var found = line.member !== undefined && line.member !== null
            ? all.filter(function (m) { return m.id === line.member; })
            : all.filter(function (m) { return m.name === line.name; });
        return found.length === 1 ? found[0] : null;
    }

    function isMine(state, line) {
        var me = own(state);
        var who = sender(state, line);
        return !!me && !!who && who.id === me.id;
    }

    function parseMuted(text) {
        var found = [];
        try {
            found = JSON.parse(text || "[]");
        } catch (e) {
            found = [];
        }
        return list(found).filter(function (p) {
            return p && typeof p === "object" && (p.id !== undefined || p.name !== undefined);
        }).map(function (p) {
            return { id: p.id === undefined ? null : p.id, name: String(p.name || "") };
        }).slice(-MUTED_MAX);
    }

    function samePerson(a, id, name) {
        return a.id !== null && id !== null && id !== undefined ? a.id === id : a.name === name;
    }

    function isMuted(state, line, muted) {
        if (!muted.length || line.system || isMine(state, line))
            return false;
        var who = sender(state, line);
        return muted.some(function (p) { return samePerson(p, who ? who.id : line.member, String(line.name || "")); });
    }

    function toggleMuted(muted, person) {
        var rest = muted.filter(function (p) { return !samePerson(p, person.id, person.name); });
        return rest.length < muted.length ? rest : muted.concat([{ id: person.id, name: person.name }]).slice(-MUTED_MAX);
    }

    function hasTeam(m) {
        return !!m && typeof m.team === "number" && m.team > 0;
    }

    function rowOf(state, line, now, offset) {
        var who = line.system ? null : sender(state, line);
        return {
            id: line.id,
            system: !!line.system,
            name: line.system ? "" : clean(line.name, NAME_MAX) || "Player",
            team: hasTeam(who) ? who.team : null,
            host: who ? !!who.host : !!line.host,
            me: isMine(state, line),
            text: clean(line.body, BODY_MAX),
            time: clock(line.at, now, offset),
            at: Number(line.at) || 0
        };
    }

    function rows(state, muted, now, offset) {
        var before = null;
        return list(state && state.chat && state.chat.lines).filter(function (l) {
            return l && !isMuted(state, l, muted);
        }).map(function (l) {
            var row = rowOf(state, l, now, offset);
            row.first = row.system || !before || before.system || before.name !== row.name || before.me !== row.me ||
                before.team !== row.team || row.at - before.at > GROUP_MS;
            before = row;
            return row;
        });
    }

    function unread(state, seen, muted) {
        if (!seen)
            return 0;
        var lines = list(state && state.chat && state.chat.lines);
        var at = -1;
        lines.forEach(function (l, i) { if (l && l.id === seen) at = i; });
        return lines.slice(at + 1).filter(function (l) {
            return l && !l.system && !isMine(state, l) && !isMuted(state, l, muted);
        }).length;
    }

    // Kept as "<room> <line>": what was read in another room says nothing about this one.
    function seenIn(saved, state) {
        var parts = String(saved || "").split(" ");
        var code = state && state.room ? String(state.room.code) : null;
        return parts.length === 2 && parts[0] === code ? parts[1] : null;
    }

    function newest(state) {
        var lines = list(state && state.chat && state.chat.lines);
        return lines.length ? lines[lines.length - 1].id : null;
    }

    // The lines that came since `known` and are worth showing over a session.
    function arrivals(known, state, muted, now) {
        return list(state && state.chat && state.chat.lines).filter(function (l) {
            return l && !known[l.id] && !l.system && now - (Number(l.at) || 0) < FRESH_MS && !isMuted(state, l, muted);
        });
    }

    function stay(text) {
        return Math.min(9000, 4000 + 45 * text.length);
    }

    function pickPhrase(at, step, count) {
        if (at < 0)
            return step > 0 ? 0 : count - 1;
        var next = at + step;
        return next < 0 || next >= count ? -1 : next;
    }

    // Which presses the chat keeps from the game around the typing itself.
    function createKeys(now) {
        var kind = null;
        var until = 0;
        var waiting = null;
        function on() {
            if (kind && now() >= until) {
                kind = null;
                waiting = null;
            }
            return !!kind;
        }
        return {
            opening: function () {
                kind = "open";
                waiting = null;
                until = now() + OPEN_HOLD_MS;
            },
            closing: function (code) {
                kind = "close";
                waiting = code || null;
                until = now() + (waiting ? CLOSE_HOLD_MS : UP_HOLD_MS);
            },
            up: function (code) {
                if (on() && kind === "close" && waiting === code) {
                    waiting = null;
                    until = now() + UP_HOLD_MS;
                }
            },
            holds: on,
            isClosing: function () { return on() && kind === "close"; },
            clear: function () {
                kind = null;
                waiting = null;
            }
        };
    }

    // One press of a key comes as the page's key event, as the game's button, or as both in any order. down() is true once
    // for each press; up() is true when the key comes up and nothing else ever told of the press.
    function createPresses(now) {
        var last = {};
        var told = {};
        function down(code, way) {
            var was = last[code];
            var at = now();
            told[code] = true;
            if (was && at - was.at < (was.way !== way ? SAME_PRESS_MS : way === "button" ? SAME_BUTTON_MS : 0)) {
                was.at = at;
                return false;
            }
            last[code] = { way: way, at: at };
            return true;
        }
        return {
            down: down,
            // The button came up. A controller's has no key that comes up after it, so the press is over a moment later.
            released: function (code) {
                var was = last[code];
                return function () { if (last[code] === was && (!was || now() - was.at >= SAME_PRESS_MS)) told[code] = false; };
            },
            up: function (code) {
                var known = told[code];
                var fresh = !known && down(code, "up");
                told[code] = false;
                return fresh;
            }
        };
    }

    var api = null;

    function mount(std, store, act) {
        var h = Kit.h;
        var gone = false;
        var now = function () { return Date.now(); };
        var keys = createKeys(now);
        var presses = createPresses(now);
        var undo = [typeof Kit.use === "function" ? Kit.use(std) : function () { }];
        var gameInput = null;
        var cancelName = null;
        // By the name of the game's button, the key it stands for in the field.
        var buttons = {};
        var enterCame = {};
        // An input method is putting a word together, and its last key is still down.
        var composing = false;
        var settled = false;
        var panel = null;
        var leaving = [];
        var feedMount = null;
        var columnTimer = null;
        var hubLine = null;
        var hubLineTimer = null;
        var entryMounts = [];
        var placed = 0;
        var feedTimer = null;
        var known = null;
        var roomCode = store.get() && store.get().room ? store.get().room.code : null;
        var armed = false;
        var shownUnread = 0;
        var sentAt = 0;
        var lastSendError = null;
        var muted = parseMuted(std.option ? std.option("chat_muted", "") : "");
        var seen = seenIn(std.option && std.option("chat_seen", ""), store.get());
        var ui = {
            quick: false, focus: false, want: false, draft: "", phrase: -1, sending: false, error: null,
            away: false, settings: false, feed: [], hidden: false,
            live: !(std.option && std.option("chat_live", true) === false),
            send: !!(std.option && std.option("chat_send", false) === true)
        };

        function canType() {
            return !!gameInput && ui.send;
        }

        function state() {
            return store.get();
        }

        function later(ms, fn) {
            return std.after(ms, function () { if (!gone) fn(); });
        }

        function save(key, value) {
            if (typeof std.setOption !== "function")
                return;
            try {
                std.setOption(key, value);
            } catch (e) {
                std.log.warn("chat: " + key + " was not saved: " + ((e && e.message) || e));
            }
        }

        function inSession() {
            return !!(std.screen && std.screen.is && std.screen.is("weekend"));
        }

        // The game's Preact keeps the elements of a part it takes out and uses them for the next one. It doesn't name them
        // again then, and can say last that the old one is gone. So an element is looked up when it is needed.
        function onScreen(names) {
            return document.querySelector ? document.querySelector("." + names) : null;
        }

        function inPanel(name_) {
            return panel ? onScreen(PANEL + " ." + name_) : null;
        }

        function field() {
            return panel ? inPanel("mp-chat-input") : ui.quick ? onScreen("mp-chat-quick .mp-chat-input") : null;
        }

        // The game's data or strategy page is open: a message waits behind the button's count, and T opens the panel.
        function onPage() {
            return Place.view(std) === "page";
        }

        function isField(el) {
            return !!el && typeof el.className === "string" && /(^|\s)mp-chat-input(\s|$)/.test(el.className);
        }

        function typing() {
            var el = document.activeElement;
            return isField(el) && el.isConnected !== false;
        }

        function open() {
            return !!panel || ui.quick;
        }

        function draw() {
            if (gone)
                return;
            if (panel)
                panel.update({});
            if (feedMount)
                feedMount.update({});
            entryMounts.forEach(function (m) { m.update({}); });
        }

        function markSeen() {
            var id = newest(state());
            if (id && id !== seen) {
                seen = id;
                return true;
            }
            return false;
        }

        function saveSeen() {
            var room = state() && state().room;
            if (seen && room)
                save("chat_seen", room.code + " " + seen);
        }

        // ---- typing

        function takeKeys() {
            if (!canType())
                return;
            keys.opening();
            ui.want = true;
            focusSoon();
        }

        function focusSoon() {
            later(0, function () {
                var el = ui.want ? field() : null;
                if (!el)
                    return;
                ui.want = false;
                fill(el);
                el.focus();
                // The page may not be told of the focus it has.
                if (typing() && !ui.focus)
                    onFocus();
            });
        }

        function giveKeysBack(code) {
            ui.want = false;
            keys.closing(code);
            if (typing())
                document.activeElement.blur();
            ui.focus = false;
        }

        function closeQuick() {
            if (!ui.quick)
                return;
            ui.quick = false;
            ui.phrase = -1;
            ui.error = null;
            later(0, dropFeed);
        }

        function cancel(code) {
            if (keys.isClosing())
                return;
            var wasTyping = typing() || ui.want;
            giveKeysBack(code);
            if (ui.quick)
                closeQuick();
            else if (!wasTyping)
                closePanel();
            draw();
        }

        function block(e) {
            var isCancel = !!e && cancelName !== null && e.inputName === cancelName;
            var pressed = !!(e && e.button && e.button.isPressed && e.button.isPressed());
            if (isCancel && pressed && !keys.isClosing() && (open() || typing()))
                later(0, function () { cancel(null); });
            var code = e && buttons[e.inputName];
            if (code && pressed && typing())
                button(code);
            else if (code && e.button && !pressed)
                later(SAME_PRESS_MS, presses.released(code));
            return typing() || keys.holds() || (isCancel && open());
        }

        function button(code) {
            if (composing || settled || !presses.down(code, "button"))
                return;
            if (code === KEY.enter)
                later(0, function () { if (typing() && !settled) enter("the game's button"); });
            else
                later(ARROW_MS, function () { if (typing() && !document.activeElement.value) pick(code); });
        }

        function pick(code) {
            ui.phrase = document.activeElement.value ? -1 : pickPhrase(ui.phrase, code === KEY.down ? 1 : -1, phrases().length);
            draw();
        }

        function onKeyDown(e) {
            var code = keyOf(e);
            var here = typing() || isField(e.target);
            armed = false;
            // Enter that only settles a word in an input method (Japanese, Chinese) sends nothing, and its key up doesn't either.
            if (here && (e.isComposing || e.keyCode === COMPOSING)) {
                settled = true;
                e.stopImmediatePropagation();
                return undefined;
            }
            if (code === KEY.escape && (typing() || open())) {
                e.stopImmediatePropagation();
                e.preventDefault();
                return cancel(code);
            }
            if (!here) {
                if (code === KEY.enter)
                    presses.down(code, "key");
                if (code === KEY.t && !e.ctrlKey && !e.altKey && !e.metaKey && !e.repeat && mayOpen())
                    armed = true;
                return undefined;
            }
            if (code === KEY.enter) {
                e.stopImmediatePropagation();
                e.preventDefault();
                if (presses.down(code, "key") && !e.repeat)
                    enter("the page's key");
            } else if (code === KEY.tab) {
                e.preventDefault();
            } else if (code === KEY.up || code === KEY.down) {
                e.preventDefault();
                if (presses.down(code, "key"))
                    pick(code);
            }
            // The letter still reaches the field; nobody else in the page may act on it.
            e.stopImmediatePropagation();
            return undefined;
        }

        // Opens when T comes up, so that letter is never typed into the field it opens.
        function onKeyUp(e) {
            var code = keyOf(e);
            keys.up(code);
            var word = settled;
            settled = false;
            if (code === KEY.enter && !word && presses.up(code) && typing())
                enter("the key coming up");
            if (code !== KEY.t || !armed)
                return;
            armed = false;
            if (!mayOpen())
                return;
            if (inSession() && !panel && !onPage())
                openQuick();
            else
                openPanel(true);
        }

        function onMouseDown(e) {
            if (!typing() && !ui.quick)
                return;
            for (var n = e.target; n; n = n.parentNode)
                if (typeof n.className === "string" && /(^|\s)mp-chat(\s|$)/.test(n.className))
                    return;
            giveKeysBack(null);
            closeQuick();
            draw();
        }

        function mayOpen() {
            if (!canType() || typing() || ui.hidden || !(state() && state().room))
                return false;
            if (gameInput.isTextInputOccurring && gameInput.isTextInputOccurring())
                return false;
            if (std.menu && std.menu.isOpen)
                return false;
            var view = std.screen && std.screen.view;
            return view === "TeamManagement" || (view === "RaceWeekend" && !std.screen.covered);
        }

        // ---- sending

        function phrases() {
            return inSession() ? SESSION : CAREER;
        }

        // Says once in the log how Enter came, because only the game can show which way it takes.
        function enter(way) {
            if (!enterCame[way] && std.log.info)
                std.log.info("chat: Enter came by " + way);
            enterCame[way] = true;
            var text = clean(typed(), BODY_MAX);
            var phrase = ui.phrase;
            // A race goes on: the next key is the game's again.
            if (ui.quick || inSession())
                giveKeysBack(KEY.enter);
            if (text)
                return send(text, true);
            if (phrase >= 0)
                return send(phrases()[phrase], false);
            closeQuick();
            return draw();
        }

        function send(text, fromField) {
            if (ui.sending || !ui.send)
                return;
            ui.sending = true;
            ui.error = null;
            ui.phrase = -1;
            sentAt = now();
            var was = typed();
            var done = function (r) {
                if (gone)
                    return;
                ui.sending = false;
                if (r && r.ok) {
                    if (fromField && typed() === was) {
                        ui.draft = "";
                        fill(field());
                    }
                    ui.away = false;
                    if (!typing())
                        closeQuick();
                } else {
                    ui.error = clean((r && r.reason) || "The message was not sent. Try again.", 160);
                }
                draw();
            };
            Promise.resolve(act.chat({ body: text })).then(done, function (e) { done({ ok: false, reason: e && e.message }); });
            draw();
        }

        function sendTyped() {
            var text = clean(typed(), BODY_MAX);
            if (text)
                send(text, true);
        }

        function sendPhrase(e, text) {
            if (e && e.preventDefault)
                e.preventDefault();
            if (typing() && ui.quick)
                giveKeysBack(null);
            send(text, false);
        }

        // ---- the field

        function typed() {
            var el = field();
            return el ? el.value : ui.draft;
        }

        function fill(el) {
            if (el && el.value !== ui.draft)
                el.value = ui.draft;
        }

        // A field that comes while its place is open, because the game's input is there only now or sending was turned on.
        function fieldCame(el) {
            if (el) {
                fill(el);
                if (ui.want)
                    focusSoon();
            } else if (!typing())
                ui.focus = false;
        }

        function onFocus() {
            ui.want = false;
            ui.focus = true;
            draw();
        }

        function onBlur() {
            if (ui.focus && !keys.isClosing())
                keys.closing(null);
            composing = settled = false;
            ui.focus = false;
            draw();
        }

        function onInput() {
            var before = ui.draft;
            ui.draft = typed();
            var hadPhrase = ui.phrase >= 0;
            ui.phrase = -1;
            if (hadPhrase || ui.error || !before !== !ui.draft || Math.max(before.length, ui.draft.length) > COUNT_FROM) {
                ui.error = null;
                draw();
            }
        }

        // The window hears a key first and keeps it. One that only reaches the field is taken here.
        function onFieldKey(e) {
            e.stopPropagation();
            onKeyDown(e);
        }

        function composer() {
            if (!ui.send)
                return h("div", { key: "reading", className: "mp-chat-composer" },
                    h("div", { key: "note", className: "mp-chat-note" }, "You can read here. Write from the launcher."));
            var left = BODY_MAX - ui.draft.length;
            var said = note();
            return h("div", { key: "composer", className: "mp-chat-composer" },
                gameInput ? h("div", { key: "write", className: "mp-chat-write" }, h("div", { key: "field", className: Kit.cls("mp-chat-field", ui.focus && "mp-chat-field-on"), onMouseDown: onFieldPress },
                    h("input", {
                        key: "input", className: "mp-chat-input", type: "text", maxLength: BODY_MAX, ref: fieldCame,
                        onFocus: onFocus, onBlur: onBlur, onInput: onInput, onKeyDown: onFieldKey
                    }),
                    !ui.draft ? h("div", { key: "prompt", className: "mp-chat-prompt" }, ui.focus ? "Enter sends, Esc leaves" : "Write, or press T") : null,
                    left <= BODY_MAX - COUNT_FROM ? h("div", { key: "left", className: "mp-chat-left" }, String(Math.max(0, left))) : null),
                    h(Kit.Button, { key: "send", label: "Send", className: "mp-chat-send", disabled: ui.sending || !ui.draft, onSelect: sendTyped })) : null,
                said ? h("div", { key: "note", className: Kit.cls("mp-chat-note", (ui.error || sendError()) && "mp-tone-lost") }, said) : null,
                h("div", { key: "phrases", className: "mp-chat-phrases" }, phrases().map(function (p, i) {
                    return h("div", {
                        key: p, className: Kit.cls("mp-chat-phrase", ui.phrase === i && "mp-chat-phrase-on", ui.sending && "mp-dim"),
                        onMouseDown: function (e) { sendPhrase(e, p); }
                    }, p);
                })));
        }

        // Anywhere in the field starts the typing, not only on its line of text.
        function onFieldPress() {
            if (!typing())
                takeKeys();
        }

        function sendError() {
            var c = state().chat;
            return c && c.send_error ? clean(c.send_error, 160) : null;
        }

        function note() {
            if (ui.error || sendError())
                return ui.error || sendError();
            if (ui.sending || (state().chat && state().chat.sending))
                return "Sending";
            return gameInput ? null : "Pick a phrase, or write from the launcher.";
        }

        // ---- the side panel

        function toEnd() {
            later(0, function () {
                var box = ui.away ? null : inPanel("mp-chat-box");
                if (box)
                    box.scrollTop = box.scrollHeight;
            });
        }

        function onScroll() {
            var box = inPanel("mp-chat-box");
            if (!box)
                return;
            var away = box.scrollTop + box.clientHeight < box.scrollHeight - 8;
            if (away === ui.away)
                return;
            ui.away = away;
            if (!away)
                markSeen();
            draw();
        }

        // The game stops the page's own wheel scrolling, so every list of its own moves itself. So does this one.
        function onWheel(e) {
            roll(inPanel("mp-chat-box"), e);
        }

        function onListWheel(e) {
            roll(inPanel("mp-chat-list"), e);
        }

        function roll(el, e) {
            if (el)
                el.scrollTop += (e.deltaY > 0 ? 1 : e.deltaY < 0 ? -1 : 0) * el.clientHeight / 6;
        }

        function latest() {
            ui.away = false;
            markSeen();
            toEnd();
            draw();
        }

        function body(row) {
            var cut = pieces(row.text);
            if (!cut)
                return h("div", { className: "mp-chat-text" }, row.text);
            return h("div", { className: "mp-chat-text mp-chat-text-cut" }, cut.map(function (p, i) {
                return h("div", { key: i, className: p.last ? "mp-chat-word" : "mp-chat-part" }, p.text);
            }));
        }

        function name(row, size) {
            return h(Kit.PlayerName, { name: row.name, team: row.team, tinted: true, host: row.host, me: row.me, size: size });
        }

        function lineOf(row) {
            if (row.system)
                return h("div", { key: row.id, className: "mp-chat-system" }, body(row));
            return h("div", { key: row.id, className: Kit.cls("mp-chat-line", row.first && "mp-chat-first") },
                row.first ? h("div", { key: "head", className: "mp-chat-head" }, name(row, "s"),
                    h("div", { className: "mp-chat-time" }, row.time)) : null,
                body(row));
        }

        function nothingYet() {
            var chat = state().chat;
            return chat && chat.ready ? "No messages yet." : chat && chat.error ? "" : "Reading the chat";
        }

        function messages() {
            var s = state();
            var chat = s.chat;
            var shown = rows(s, muted, now(), Clock.offset(std));
            var count = ui.away ? unread(s, seen, muted) : 0;
            return h("div", { key: "messages", className: "mp-chat-main" },
                chat && chat.error ? h("div", { key: "error", className: "mp-chat-error" },
                    h("div", { key: "why", className: "mp-chat-note mp-tone-lost" }, clean(chat.error, 160)),
                    act.readChat ? h("div", { key: "again", className: "mp-chat-again", onClick: act.readChat }, "Try again") : null) : null,
                h("div", { key: "box", className: "mp-chat-box", onScroll: onScroll, onWheel: onWheel },
                    shown.length ? shown.map(lineOf) : h("div", { key: "empty", className: "mp-chat-note" }, nothingYet())),
                count ? h("div", { key: "new", className: "mp-chat-new", onClick: latest },
                    count + (count === 1 ? " new message" : " new messages")) : null,
                composer());
        }

        function people() {
            var s = state();
            var me = own(s);
            var out = members(s).filter(function (m) { return !me || m.id !== me.id; }).map(function (m) {
                return { id: m.id, name: String(m.name || ""), team: hasTeam(m) ? m.team : null, here: true };
            });
            muted.forEach(function (p) {
                if (!out.some(function (o) { return samePerson(p, o.id, o.name); }))
                    out.push({ id: p.id, name: p.name, team: null, here: false });
            });
            return out;
        }

        function mute(person) {
            muted = toggleMuted(muted, person);
            save("chat_muted", JSON.stringify(muted));
            ui.feed = ui.feed.filter(function (f) { return !isMuted(state(), f.line, muted); });
            dropFeed();
            changed();
        }

        function switchLive() {
            ui.live = !ui.live;
            save("chat_live", ui.live);
            if (!ui.live)
                ui.feed = [];
            dropFeed();
            draw();
        }

        function mutes() {
            var all = people();
            return h("div", { key: "players", className: "mp-chat-players" },
                h("div", { key: "list", className: "mp-chat-list", onWheel: onListWheel }, all.length ? all.map(function (p) {
                    var off = muted.some(function (m) { return samePerson(m, p.id, p.name); });
                    return h(Kit.Row, {
                        key: "p" + (p.id === null ? p.name : p.id), className: "mp-chat-item", dim: off, userData: p, onSelect: mute,
                        lead: h(Kit.TeamMark, { team: p.team, size: "m" }),
                        title: h(Kit.PlayerName, { name: clean(p.name, NAME_MAX) || "Player", team: p.team, tinted: true, away: !p.here, size: "s" }),
                        stateText: off ? "Unmute" : "Mute", state: "text"
                    });
                }) : h("div", { key: "none", className: "mp-chat-note" }, "No other players in the room yet.")),
                h(Kit.Row, { key: "live", className: "mp-chat-item", title: "Messages in sessions", stateText: ui.live ? "On" : "Off", state: "text", dim: !ui.live, onSelect: switchLive }));
        }

        function switchSettings() {
            ui.settings = !ui.settings;
            if (ui.settings && (typing() || ui.want))
                giveKeysBack(null);
            draw();
            if (!ui.settings)
                toEnd();
        }

        function settingsButton() {
            return h(Kit.IconButton, { key: "settings", className: "mp-chat-settings", icon: "cog", selected: ui.settings, onSelect: switchSettings });
        }

        function Panel() {
            var inside = ui.settings ? mutes() : messages();
            if (!inSession())
                return h(Kit.Panel, { className: "mp-chat mp-chat-panel-side mp-chat-panel", title: "Room chat", end: settingsButton(), onClose: closePanel }, inside);
            return h("div", { className: Kit.cls("mp-chat mp-chat-panel-race mp-chat-panel", ui.settings && "mp-chat-panel-players") },
                h("div", { key: "top", className: "mp-chat-top" },
                    h("div", { key: "title", className: "mp-chat-title" }, "Room chat"),
                    settingsButton(),
                    h(Kit.IconButton, { key: "close", className: "mp-chat-close", icon: "cross", onSelect: closePanel, outcome: "close" })),
                inside);
        }

        function openPanel(write, settings) {
            if (gone)
                return;
            ui.settings = !!settings;
            dropHubLine();
            Place.opening("chat");
            closeQuick();
            ui.away = false;
            ui.error = null;
            markSeen();
            if (!panel) {
                leaving.slice().forEach(function (m) { m.remove(); });
                panel = std.ui.mount("screen", Panel, {}, { live: false });
                fill(field());
                onHomeColumn(0, false);
                Motion.enter(onScreen(PANEL), "rise");
            }
            if (write && !settings)
                takeKeys();
            changed();
        }

        // A screen wider than 16:9 has the game's home in its middle, so the panel goes in to the home's right column. Where
        // that column is no further in than the panel's own place, the panel keeps its place. The game lays out some frames
        // after a change: a new panel is 0 wide at first, and one put back can still show its old place. So it is measured
        // as soon as it has a width, to be right while it comes in, and once more when the layout is surely done.
        function onHomeColumn(wait, last, tries) {
            if (columnTimer)
                columnTimer.remove();
            columnTimer = later(wait, function () {
                columnTimer = null;
                var el = panel && onScreen(PANEL);
                var column = el && document.querySelector(HOME_COLUMN);
                if (!column)
                    return;
                var at = el.getBoundingClientRect();
                var to = column.getBoundingClientRect();
                if (at.width > 0 && to.width > 0) {
                    var moved = parseFloat(el.style.marginRight) || 0;
                    var off = Math.round(at.right + moved - to.right);
                    if (off <= 1)
                        off = 0;
                    if (Math.abs(off - moved) > 1)
                        el.style.marginRight = off ? off + "px" : "";
                    if (!last)
                        onHomeColumn(LAID_OUT_MS, true);
                } else if ((tries || 0) < LAYOUT_TRIES) {
                    onHomeColumn(FRAME_MS, last, (tries || 0) + 1);
                }
            });
        }

        function closePanel() {
            if (!panel)
                return;
            var old = panel;
            var el = onScreen(PANEL);
            panel = null;
            if (typing() || ui.want)
                giveKeysBack(null);
            ui.error = null;
            markSeen();
            saveSeen();
            var going = {
                remove: function () {
                    var i = leaving.indexOf(going);
                    if (i < 0)
                        return;
                    leaving.splice(i, 1);
                    // The next panel gets this element, with the class that hides it if that is still on.
                    if (el)
                        Motion.stop(el);
                    old.remove();
                }
            };
            leaving.push(going);
            Motion.leave(el, "fade").then(going.remove, going.remove);
            changed();
        }

        // ---- the lines during a session

        function needFeed() {
            if (!feedMount)
                feedMount = std.ui.mount("weekend", Feed, {}, { live: false });
        }

        function dropFeed() {
            if (!feedMount || ui.quick || ui.feed.length)
                return;
            var old = feedMount;
            feedMount = null;
            old.remove();
        }

        function openQuick() {
            Place.opening("chat");
            ui.quick = true;
            ui.error = null;
            ui.phrase = -1;
            takeKeys();
            needFeed();
            draw();
        }

        function nextFeed() {
            if (feedTimer)
                feedTimer.remove();
            feedTimer = null;
            var t = now();
            ui.feed.forEach(function (f) {
                if (f.until > t || f.out)
                    return;
                f.out = true;
                var remove = function () {
                    if (gone)
                        return;
                    ui.feed = ui.feed.filter(function (x) { return x !== f; });
                    dropFeed();
                    draw();
                };
                Motion.leave(f.el, "fade").then(remove, remove);
            });
            var next = ui.feed.filter(function (f) { return !f.out; }).map(function (f) { return f.until; });
            if (next.length)
                feedTimer = later(Math.max(50, Math.min.apply(null, next) - t), nextFeed);
        }

        function show(line, error) {
            var row = rowOf(state(), line, now(), Clock.offset(std));
            row.error = !!error;
            row.text = short(row.text);
            var item = { line: line, row: row, until: now() + stay(row.text), el: null, out: false, ref: null };
            item.ref = function (el) {
                if (el && !item.el)
                    Motion.enter(el, "rise", { sound: false });
                item.el = el || item.el;
            };
            ui.feed = ui.feed.concat([item]).slice(-FEED_MAX);
            needFeed();
            if (!row.me && !error)
                Motion.sound("join");
        }

        function Feed() {
            if (ui.quick) {
                var last = rows(state(), muted, now(), Clock.offset(std)).filter(function (row) { return !row.system; }).slice(-RECENT);
                return h("div", { className: "mp-chat mp-chat-quick" },
                    last.length ? h("div", { key: "recent", className: "mp-chat-recent" }, last.map(function (row, i) {
                        row.first = row.first || !i;
                        row.text = short(row.text);
                        return lineOf(row);
                    })) : null, composer());
            }
            return h("div", { className: "mp-chat mp-chat-live" }, ui.feed.map(function (f) {
                var row = f.row;
                return h("div", { key: row.id, className: "mp-chat-passing", ref: f.ref },
                    h(Kit.Rule, { key: "edge", upright: true, strong: true, team: row.team, tone: row.error ? "lost" : row.team ? undefined : "text", className: "mp-chat-edge" }),
                    row.error ? h("div", { key: "head", className: "mp-chat-unsent mp-tone-lost" }, "Not sent") : name(row, "s"),
                    h("div", { key: "text", className: "mp-chat-passing-text" }, body(row)));
            }));
        }

        // The newest message for a moment beside the chat's button, on the career's home.
        function HubLine() {
            var row = hubLine;
            return !row || placed || ui.hidden ? null : h("div", { className: "mp-chat mp-chat-heard", onClick: toggle },
                h(Kit.PlayerName, { name: row.name, team: row.team, tinted: true, size: "s" }), h("div", { key: "text", className: "mp-chat-heard-text" }, row.text));
        }

        function dropHubLine() {
            if (hubLineTimer)
                hubLineTimer.remove();
            hubLineTimer = null;
            hubLine = null;
        }

        function heardAtHome(line) {
            dropHubLine();
            hubLine = rowOf(state(), line, now(), Clock.offset(std));
            hubLineTimer = later(stay(hubLine.text), function () {
                dropHubLine();
                draw();
            });
            later(0, besideCog);
        }

        // ---- the way in

        function Entry(props) {
            if (gone || ui.hidden)
                return null;
            return h(Kit.IconButton, {
                className: Kit.cls("mp-chat mp-chat-entry", props && props.className),
                icon: "chat", count: unread(state(), seen, muted), selected: !!panel || ui.quick, modifiers: inSession() ? RACE_BUTTON : undefined, onSelect: toggle
            });
        }

        function HubEntry() {
            if (placed)
                return null;
            later(0, besideCog);
            return h(Entry, { className: HUB_ENTRY });
        }

        // The cog moves when a tab is added to the bar, so the entry follows it. Set on the element itself: that Preact
        // clears the style of one it puts back, and doesn't write an equal style again.
        function besideCog() {
            var cog = document.querySelector && document.querySelector(COG);
            var el = cog && onScreen(HUB_ENTRY);
            var at = el ? cog.getBoundingClientRect() : null;
            if (!at || !(at.width > 0))
                return;
            var off = Math.round(at.right + at.width * COG_GAP - el.getBoundingClientRect().left);
            if (Math.abs(off) > 1)
                el.style.left = el.offsetLeft + off + "px";
            var said = onScreen(HUB_LINE);
            if (said)
                said.style.left = Math.round(at.right + at.width * COG_GAP * 2 + el.getBoundingClientRect().width) + "px";
        }

        function followCog() {
            besideCog();
            later(FOLLOW_MS, followCog);
        }

        function RaceEntry() {
            return placed ? null : h(Entry, { className: RACE_ENTRY });
        }

        function toggle() {
            if (ui.quick) {
                giveKeysBack(null);
                closeQuick();
                draw();
            } else if (panel)
                closePanel();
            else
                openPanel(true);
        }

        // ---- what the room says

        function changed() {
            if (gone)
                return;
            var s = state();
            var chat = s && s.chat;
            var code = s && s.room ? s.room.code : null;
            if (code !== roomCode) {
                roomCode = code;
                seen = seenIn(std.option && std.option("chat_seen", ""), s);
                known = null;
            }
            if (!chat) {
                known = null;
            } else {
                var read = known !== null;
                var fresh = read ? arrivals(known, s, muted, now()) : [];
                if (read || chat.ready) {
                    known = {};
                    list(chat.lines).forEach(function (l) { if (l) known[l.id] = true; });
                    if (!seen) {
                        seen = newest(s) || NOTHING;
                        saveSeen();
                    }
                }
                if (panel && !ui.away)
                    markSeen();
                var error = chat.send_error || null;
                if (!inSession() && !panel && fresh.length && !isMine(s, fresh[fresh.length - 1]))
                    heardAtHome(fresh[fresh.length - 1]);
                if (inSession() && !panel && !ui.hidden && !onPage() && !Place.raceControl()) {
                    if (ui.live)
                        fresh.slice(-FEED_MAX).forEach(function (l) { show(l, false); });
                    if (error && error !== lastSendError && !ui.quick && now() - sentAt < FRESH_MS)
                        show({ id: "error-" + now(), body: error, at: now() }, true);
                    if (ui.feed.length)
                        nextFeed();
                }
                lastSendError = error;
            }
            draw();
            toEnd();
            var count = unread(s, seen, muted);
            var way = count > shownUnread ? onScreen(inSession() ? RACE_ENTRY : HUB_ENTRY) : null;
            if (way)
                Motion.enter(way, "pulse");
            shownUnread = count;
        }

        function closeAll() {
            ui.feed = [];
            dropHubLine();
            if (typing() || ui.want || ui.quick)
                giveKeysBack(null);
            closeQuick();
            closePanel();
            dropFeed();
            draw();
        }

        function loadInput() {
            if (!std.game || typeof std.game.require !== "function")
                return;
            Promise.all([std.game.require(INPUT), std.game.require(INPUT_TYPES)]).then(function (ms) {
                var names = ms[1] && ms[1].InputName;
                if (gone || !ms[0] || !ms[0].onShouldBlockInput || !names || names.Cancel === undefined)
                    return;
                gameInput = ms[0];
                cancelName = names.Cancel;
                [["Select", KEY.enter], ["Up", KEY.up], ["Down", KEY.down]].forEach(function (b) {
                    if (names[b[0]] !== undefined)
                        buttons[names[b[0]]] = b[1];
                });
                gameInput.onShouldBlockInput.add(block);
                undo.push(function () { ms[0].onShouldBlockInput.remove(block); });
                draw();
            }).then(null, function (e) { std.log.warn("chat: no typing in this view: " + ((e && e.message) || e)); });
        }

        function watchHiddenUi() {
            if (!std.game || typeof std.game.require !== "function" || !std.screen || std.screen.view !== "RaceWeekend")
                return;
            var onView = function (hidden) {
                ui.hidden = !!hidden;
                if (ui.hidden)
                    closeAll();
                draw();
            };
            std.game.require(RACE_VIEW).then(function (m) {
                var signal = m && m.onRaceScreenshotView;
                if (gone || !signal || !signal.add)
                    return;
                signal.add(onView);
                undo.push(function () { signal.remove(onView); });
            }).then(null, function () { return null; });
        }

        function listen(name_, fn) {
            window.addEventListener(name_, fn, true);
            undo.push(function () { window.removeEventListener(name_, fn, true); });
        }

        function hear(event, fn) {
            var on = std.events.on(event, fn);
            undo.push(function () { on.remove(); });
        }

        listen("keydown", onKeyDown);
        listen("keyup", onKeyUp);
        listen("mousedown", onMouseDown);
        listen("resize", function () { onHomeColumn(LAID_OUT_MS, true); });
        listen("compositionstart", function () { composing = typing(); });
        listen("compositionend", function () { composing = false; });
        loadInput();
        watchHiddenUi();
        entryMounts.push(std.ui.mount("hub", HubEntry, {}, { live: false }));
        entryMounts.push(std.ui.mount("hub", HubLine, {}, { live: false }));
        entryMounts.push(std.ui.mount("weekend", RaceEntry, {}, { live: false }));
        undo.push(Place.panel("chat", closeAll));
        hear("poll", function () {
            if ((ui.quick || ui.feed.length) && onPage())
                closeAll();
        });
        undo.push(store.watch(function (s) { return s && s.chat; }, changed));
        undo.push(store.watch(function (s) { return s && s.live && s.live.members; }, draw));
        if (typeof store.openChat === "function")
            undo.push(store.openChat());
        hear("screen", function (e) {
            if (!e || e.id !== e.previous || e.covered)
                closeAll();
        });
        hear("option", function (e) {
            if (!e || (e.addon && std.addon && e.addon !== std.addon.id))
                return;
            if (e.key === "chat_muted")
                muted = parseMuted(e.value);
            else if (e.key === "chat_live")
                ui.live = e.value !== false;
            else if (e.key === "chat_send") {
                ui.send = e.value === true;
                if (!ui.send) {
                    if (typing() || ui.want)
                        giveKeysBack(null);
                    closeQuick();
                }
            } else if (e.key === "chat_seen")
                seen = seen || seenIn(e.value, state());
            else if (e.key !== Clock.KEY)
                return;
            draw();
        });
        changed();
        Kit.ready().then(draw);
        if (!std.screen || std.screen.view !== "RaceWeekend")
            followCog();

        var mine = {
            open: function (tab) { openPanel(false, tab === "mute"); },
            close: closePanel,
            toggle: toggle,
            unread: function () { return unread(state(), seen, muted); },
            Entry: Entry,
            place: function () {
                var on = true;
                placed += 1;
                draw();
                return function () {
                    if (on)
                        placed -= 1;
                    on = false;
                    draw();
                };
            }
        };
        api = mine;

        return function () {
            if (gone)
                return;
            if (panel)
                markSeen();
            saveSeen();
            if (typing())
                document.activeElement.blur();
            gone = true;
            keys.clear();
            undo.slice().reverse().forEach(function (fn) {
                try {
                    fn();
                } catch (e) {
                    std.log.warn("chat: " + ((e && e.message) || e));
                }
            });
            if (feedTimer)
                feedTimer.remove();
            Motion.stop(onScreen(PANEL));
            [panel, feedMount].concat(leaving, entryMounts).forEach(function (m) { if (m) m.remove(); });
            leaving = [];
            if (api === mine)
                api = null;
        };
    }

    return {
        id: "chat",
        mount: mount,
        // For the header and the room page. Before the chat is there they do nothing.
        open: function (tab) { if (api) api.open(tab); },
        close: function () { if (api) api.close(); },
        toggle: function () { if (api) api.toggle(); },
        unread: function () { return api ? api.unread() : 0; },
        place: function () { return api ? api.place() : function () { }; },
        Entry: function (props) { return api ? api.Entry(props) : null; },
        model: {
            BODY_MAX: BODY_MAX, NAME_MAX: NAME_MAX, PIECE: PIECE, CAREER: CAREER, SESSION: SESSION,
            clean: clean, pieces: pieces, clock: clock, sender: sender, isMine: isMine, isMuted: isMuted,
            parseMuted: parseMuted, toggleMuted: toggleMuted, rows: rows, unread: unread, arrivals: arrivals,
            stay: stay, seenIn: seenIn, pickPhrase: pickPhrase, createKeys: createKeys
        }
    };
});

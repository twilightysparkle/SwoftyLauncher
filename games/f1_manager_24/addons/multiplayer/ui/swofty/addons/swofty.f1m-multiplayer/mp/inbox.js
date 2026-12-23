// Room events told by the game's own parts: its toast, or a row in its inbox that opens in its mail panel. Room mail
// lives in memory and is only drawn there: the game's mail data, its lists and its events never see it.
define(["./kit", "./native", "./teams", "./note"], function (Kit, Native, Teams, Note) {
    "use strict";

    var NOTE = "note";
    var MAIL = "mail";

    var BURST_MS = 1200;
    var BURST_MAX_MS = 3000;
    var MAIL_BURST_MS = 60000;
    var TOAST_OUT_MS = 1200;
    var NOTES_WAITING = 8;
    var MAILS_KEPT = 40;
    var NOTE_CHARS = 120;
    var OLD_MS = 600000;
    var ROWS = 8;

    var INBOX = "project/modules/inbox/Inbox";
    var SERVICE = "project/utils/NotificationsService";
    var MODULES = {
        row: ["project/modules/inbox/InboxItem", "InboxItemSkin"],
        panel: ["project/components/PanelWithFocusableChildren", "PanelWithFocusableChildren"],
        pane: ["common/components/ScrollPane", "ScrollPane"],
        icon: ["common/components/Icon", "Icon"],
        button: ["project/modules/inbox/inboxActions/InboxActionButton", "InboxActionButton"],
        focus: ["common/core/Focus", "set"],
        input: ["common/core/Input", "currentInputMethodIs"],
        inputs: ["common/core/InputTypes", "InputName"],
        scroll: ["project/utils/VoltaInput", "VoltaInput"],
        words: ["common/core/Localisation", "translate"],
        dates: ["common/util/DateTimeHelper", "daysMonthsWeeksYearsAgo_0DP"]
    };
    var WHOLE = ["focus", "input", "inputs", "words", "dates"];

    // Where each kind of room notice goes. No place: another part of the room's interface already shows it.
    var KINDS = {
        member: { place: NOTE, quiet: true },
        info: { place: NOTE, quiet: true },
        host: { place: NOTE, quiet: true, shownBy: function (live) { return !!live.host_left; } },
        paused: { place: NOTE, quiet: true, shownBy: function (live) { return !!live.paused; } },
        parts: { place: NOTE, quiet: true, shownBy: function (live) { return !!(live.race && live.race.gate); } },
        addons: { place: NOTE, quiet: true },
        signing: { place: NOTE, title: "Driver market", tone: "live", icon: "helmet" },
        deadline_near: { place: NOTE, title: "Deadline", tone: "waiting", icon: "timer" },
        deadline: { place: NOTE, title: "Deadline passed", tone: "waiting", icon: "timer" },
        blocked: {},
        order_refused: { place: NOTE, title: "Order refused", tone: "lost", icon: "cross", hubOnly: true },
        stuck: { place: NOTE, title: "The room is stuck", tone: "lost", icon: "warningTriangle" },
        host_edit: { place: MAIL, title: "Your career changed" },
        career: { place: MAIL, title: "Your career changed" },
        deal: {},
        race_control: {}
    };
    var NOTIFY = {
        fia: { title: "FIA", tone: "lost", icon: "FIA" },
        warn: { title: "Room", tone: "waiting", icon: "warningTriangle" }
    };
    // The letters the game's toast has in all three of its fonts.
    var TOAST_LETTERS = /^(?:(?![\u00ac\u00ad\u00b5\u00be\u0108\u0109\u011c\u011d\u0124\u0125\u0132-\u0135\u0138\u013f\u0140\u0149\u015c\u015d\u017f])[\u0020-\u007e\u00a0-\u017f\u2013\u2014\u2018-\u201a\u201c-\u201e\u2022\u2026\u20ac])*$/;
    var UNNAMED = "New room message";
    var STATUS = { waiting: 0, live: 1, ready: 2, lost: 3 };

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function text(v) {
        return String(v === null || v === undefined ? "" : v).replace(/\s+/g, " ").trim();
    }

    function names(who) {
        var shown = who.length > 4 ? who.slice(0, 3).concat([(who.length - 3) + " more"]) : who;
        if (shown.length <= 2)
            return shown.join(" and ");
        return shown.slice(0, -1).join(", ") + " and " + shown[shown.length - 1];
    }

    function hostOf(state) {
        var host = list(state && state.live && state.live.members).filter(function (m) { return m.host; })[0];
        return host ? { name: host.name || "The host", team: typeof host.team === "number" ? host.team : null } : { name: "The host", team: null };
    }

    function fromNotice(n, state, hub) {
        var body = text(n && n.text);
        if (!n || !body)
            return null;
        var rule = Object.prototype.hasOwnProperty.call(KINDS, n.kind) ? KINDS[n.kind] : KINDS.info;
        var live = (state && state.live) || {};
        if (!rule.place || (rule.hubOnly && !hub) || (rule.shownBy && rule.shownBy(live)))
            return null;
        var place = rule.place === NOTE && body.length > NOTE_CHARS ? MAIL : rule.place;
        var host = hostOf(state);
        return {
            id: "notice-" + n.id, place: place, group: n.kind, title: rule.title || "The room", text: body, tone: rule.tone || "live", icon: rule.icon || "info",
            quiet: !!rule.quiet, at: Number(n.at) * 1000 || 0, from: host.name, team: host.team
        };
    }

    function person(m, verb, back) {
        return { place: NOTE, group: "people-" + verb, id: m.id, who: [m.name || "A player"], verb: verb, undoes: back, tone: "live", icon: "team", quiet: true };
    }

    // What changed between two looks at the room's players. The player's own seat and a host who left are shown elsewhere.
    function changes(before, after) {
        var was = before && before.live;
        var is = after && after.live;
        if (!was || !is || !Array.isArray(was.members) || !Array.isArray(is.members))
            return [];
        var out = [];
        var had = {};
        var has = {};
        was.members.forEach(function (m) { had[m.id] = m; });
        is.members.forEach(function (m) {
            has[m.id] = true;
            var old = had[m.id];
            if (m.id === is.me)
                return;
            if (!old)
                out.push(person(m, "joined the room", "left the room"));
            else if (!m.host && old.connected && m.connected === false)
                out.push(person(m, "lost the connection", "is back"));
            else if (!m.host && old.connected === false && m.connected)
                out.push(person(m, "is back", "lost the connection"));
        });
        was.members.forEach(function (m) {
            if (!has[m.id] && m.id !== is.me)
                out.push(person(m, "left the room", "joined the room"));
        });
        return out;
    }

    // Who took, changed or left a team, in the words of teams.js.
    function seatChanges(before, after, nameOf) {
        return Teams.model.changes(Teams.model.seats(before), Teams.model.seats(after)).filter(function (c) { return !c.me; }).map(function (c) {
            var say = Teams.model.wording(c, nameOf);
            if (say && !Note.fits(say.title))
                say = Teams.model.wording(Object.assign({}, c, { name: Note.name(c.name) }), nameOf);
            return say && { place: NOTE, group: "team-" + c.team, id: c.id, had: c.had, title: say.title, text: text(say.sub), tone: "live", icon: "team" };
        }).filter(Boolean);
    }

    // One toast for each change: a team's says already who came or went with it. In a race weekend the race banner tells
    // who comes and goes.
    function happened(before, after, nameOf, hub) {
        var seats = seatChanges(before, after, nameOf);
        var people = !hub ? [] : changes(before, after).filter(function (e) {
            return !seats.some(function (s) { return s.id === e.id || (e.verb === "left the room" && s.had === e.who[0]); });
        });
        return seats.concat(people);
    }

    function fromNotify(o) {
        var opts = o || {};
        // Offers and their results are told by deals alone.
        if (opts.kind === "offer")
            return null;
        var rule = NOTIFY[opts.kind];
        var body = text(opts.body);
        var title = text(opts.title);
        if (opts.actions && opts.actions.length)
            return { place: MAIL, title: title || "The room", text: body, actions: opts.actions, team: opts.team };
        if (!rule)
            return { place: NOTE, group: "notify", title: title || "The room", text: body, tone: "live", icon: "info", quiet: true };
        return { place: NOTE, group: "notify-" + opts.kind, title: title || rule.title, text: body, tone: rule.tone, icon: rule.icon };
    }

    // Long names make way for what happened to them.
    function noteTitle(e) {
        if (!e.who)
            return e.title;
        var whole = names(e.who) + " " + e.verb;
        if (Note.fits(whole))
            return whole;
        var short = e.who.map(Note.name);
        var most = names(short) + " " + e.verb;
        return Note.fits(most) || short.length < 2 ? most : short[0] + " and " + (short.length - 1) + " more " + e.verb;
    }

    function noteText(e) {
        return text((e.text || "") + (e.more ? " And " + e.more + " more." : ""));
    }

    // What the toast says. A name it has no letters for is left out, or it would show boxes.
    function toastOf(e) {
        var title = noteTitle(e).normalize("NFC");
        var body = noteText(e).normalize("NFC");
        if (TOAST_LETTERS.test(title + body))
            return { title: title, text: body };
        return { title: TOAST_LETTERS.test(title) && title !== "The room" ? title : UNNAMED, text: "" };
    }

    // One toast, or one after the other for a text that needs more than its two rows.
    function pagesOf(e) {
        var say = toastOf(e);
        var texts = Note.pieces(say.title, say.text);
        return (texts.length ? texts : [""]).map(function (part) {
            return { title: Note.title(say.title, !part), text: part, tone: e.tone, icon: e.icon, ms: readMs(say.title + part) };
        });
    }

    function readMs(said) {
        return Math.max(3000, Math.min(7000, 1500 + said.length * 45));
    }

    function noteMs(e) {
        return readMs(noteTitle(e) + noteText(e));
    }

    // One event at a time. Events of one kind that arrive together become one.
    function createQueue() {
        var waiting = [];

        function forget(name, group) {
            var hit = false;
            waiting = waiting.filter(function (e) {
                if (e.group !== group || !e.who || e.who.indexOf(name) < 0)
                    return true;
                hit = true;
                e.who = e.who.filter(function (n) { return n !== name; });
                return e.who.length > 0;
            });
            return hit;
        }

        function add(event, now) {
            var e = Object.assign({}, event, { first: now, last: now, more: 0 });
            if (e.who && e.undoes && forget(e.who[0], "people-" + e.undoes))
                return;
            var same = waiting.filter(function (w) { return w.group === e.group; })[0];
            if (same && e.who) {
                same.who = same.who.concat(e.who.filter(function (n) { return same.who.indexOf(n) < 0; }));
                same.last = now;
                return;
            }
            if (same && same.title === e.title && same.text === e.text) {
                same.last = now;
                return;
            }
            if (same) {
                Object.assign(same, { title: e.title, text: e.text, last: now, more: same.more + 1 });
                return;
            }
            waiting.push(e);
            if (waiting.length > NOTES_WAITING)
                waiting.splice(waiting.indexOf(waiting.filter(function (w) { return w.quiet; })[0] || waiting[0]), 1);
        }

        // The next event to show, or how long until one is ready, or null when nothing waits.
        function next(now) {
            var soonest = null;
            var ready = waiting.filter(function (e) {
                var left = Math.min(e.last + BURST_MS, e.first + BURST_MAX_MS) - now;
                if (left > 0)
                    soonest = soonest === null ? left : Math.min(soonest, left);
                return left <= 0;
            });
            var pick = ready.filter(function (e) { return !e.quiet; })[0] || ready[0];
            if (pick) {
                waiting.splice(waiting.indexOf(pick), 1);
                return { event: pick };
            }
            return soonest === null ? null : { wait: soonest };
        }

        return { add: add, next: next, clear: function () { waiting = []; }, size: function () { return waiting.length; } };
    }

    function createMails(clock) {
        var now = clock || function () { return Date.now(); };
        var mails = [];
        var listeners = [];
        var serial = 0;

        function changed() {
            listeners.slice().forEach(function (fn) { fn(); });
        }

        function find(id) {
            return mails.filter(function (m) { return m.id === id; })[0] || null;
        }

        function open(m) {
            return m.actions.length > 0 && !m.answer && !m.ended;
        }

        function actionsOf(actions) {
            return list(actions).filter(function (a) { return a && a.id; }).slice(0, 3).map(function (a) {
                return { id: String(a.id), label: text(a.label) || "OK", kind: a.kind || null, disabled: !!a.disabled, why: a.why || "", confirm: a.confirm || "", done: a.done || "" };
            });
        }

        function put(mail) {
            var id = String(mail.id || "mail-" + (++serial));
            var old = find(id);
            var at = mail.at || (old ? old.at : now());
            var m = old || { id: id, read: false, answer: null, ended: null, error: null, busy: false, armed: null, lines: [], actions: [], group: null };
            m.at = at;
            if (mail.day !== undefined)
                m.day = mail.day;
            m.group = mail.group || m.group;
            m.subject = text(mail.subject) || m.subject || "The room";
            m.from = text(mail.from) || m.from || "Multiplayer Career";
            m.team = typeof mail.team === "number" ? mail.team : old ? m.team : null;
            if (mail.lines)
                m.lines = list(mail.lines).map(text).filter(Boolean);
            if (mail.actions)
                m.actions = actionsOf(mail.actions);
            if (mail.onAction)
                m.onAction = mail.onAction;
            if (mail.read !== undefined)
                m.read = !!mail.read;
            if (!old) {
                mails.unshift(m);
                mails.sort(function (a, b) { return b.at - a.at; });
                while (mails.length > MAILS_KEPT) {
                    var drop = mails.filter(function (x) { return !open(x) && x !== m; }).pop();
                    if (!drop)
                        break;
                    mails.splice(mails.indexOf(drop), 1);
                }
            }
            changed();
            return m;
        }

        // Host changes come in bursts: they join the unread mail of the last minute instead of making another.
        function tell(event) {
            if (find(event.id))
                return;
            var at = event.at || now();
            var same = mails.filter(function (m) {
                return m.group && m.group === event.group && !m.read && Math.abs(at - m.last) < MAIL_BURST_MS;
            })[0];
            if (same) {
                if (same.lines.indexOf(event.text) < 0)
                    same.lines.push(event.text);
                same.last = Math.max(same.last, at);
                changed();
                return;
            }
            put({ id: event.id, group: event.group, subject: event.title, from: event.from, team: event.team, day: event.day, lines: [event.text], at: at, read: now() - at > OLD_MS }).last = at;
        }

        function finish(m, answer) {
            m.busy = false;
            m.armed = null;
            if (answer && answer.ok === false) {
                m.error = text(answer.reason) || "The room refused it.";
                return changed();
            }
            m.answer = m.sent;
            changed();
        }

        function press(id, actionId) {
            var m = find(id);
            var a = m && m.actions.filter(function (x) { return x.id === actionId; })[0];
            if (!a || a.disabled || m.busy || !open(m))
                return false;
            m.error = null;
            if (a.confirm && m.armed !== a.id) {
                m.armed = a.id;
                changed();
                return false;
            }
            m.busy = true;
            m.sent = a.done || "Answered: " + a.label + ".";
            changed();
            var sent;
            try {
                sent = m.onAction ? m.onAction(a.id) : null;
            } catch (e) {
                sent = { ok: false, reason: e && e.message };
            }
            Promise.resolve(sent).then(function (r) { finish(m, r); }, function (e) { finish(m, { ok: false, reason: e && e.message }); });
            return true;
        }

        return {
            put: put,
            tell: tell,
            press: press,
            find: find,
            open: open,
            list: function () { return mails.slice(); },
            read: function (id) {
                var m = find(id);
                if (!m || m.read)
                    return;
                m.read = true;
                changed();
            },
            end: function (id, why) {
                var m = find(id);
                if (!m || m.ended || m.answer || m.busy)
                    return;
                m.ended = text(why) || "This is no longer open.";
                m.armed = null;
                changed();
            },
            counts: function () {
                var asks = mails.filter(open).length;
                return { asks: asks, unread: mails.filter(function (m) { return !m.read || open(m); }).length };
            },
            onChange: function (fn) {
                listeners.push(fn);
                return function () { listeners = listeners.filter(function (x) { return x !== fn; }); };
            },
            readAll: function () {
                mails.forEach(function (m) { m.read = true; });
                changed();
            },
            clear: function () {
                mails = [];
                changed();
            }
        };
    }

    // The tab keeps the game's own mark when the career needs an answer or attention; ours is added to the rest.
    function badge(props, career, ours) {
        if (!ours.unread)
            return props;
        var must = Number(career.unrespondedCountDilemma) > 0;
        var look = Number(career.unreadCountAttention) > 0;
        if (must || (look && !ours.asks))
            return Object.assign({}, props, { showNotification: true });
        if (ours.asks)
            return Object.assign({}, props, { showNotification: true, notificationLabel: "!", modifiers: "" });
        return Object.assign({}, props, { showNotification: true, notificationLabel: String((Number(career.unreadCount) || 0) + ours.unread) });
    }

    // Room mail stays at the top of the list until it is read and its day is over.
    function shown(all, day, selected, open) {
        return all.filter(function (m) { return open(m) || !m.read || m.id === selected || m.day === undefined || m.day === day; });
    }

    // Our rows are the top of one list with the career's: `skip` of them are scrolled away. The game draws eight rows.
    function rowsOf(ours, career, first, skip) {
        var top = first > 0 ? [] : ours.slice(Math.min(skip, ours.length));
        return { ours: top.slice(0, ROWS), career: career.slice(0, Math.max(0, ROWS - top.length)) };
    }

    // What the wheel does: true when it moves our rows, false when the game scrolls its own.
    function wheel(delta, ours, career, first, skip) {
        if (first > 0 || !ours)
            return null;
        if (delta > 0 && skip < ours && ours - skip + career > ROWS)
            return skip + 1;
        return delta < 0 && skip > 0 ? skip - 1 : null;
    }

    var mails = createMails();
    var current = null;

    // showMail({ id, subject, from, team, lines, actions, onAction }) puts one mail in the inbox. Offers are shown by deals, not here.
    // The same id again changes it; close(why) ends it when it was answered elsewhere or ran out.
    function showMail(mail) {
        var known = !!(mail && mail.id !== undefined && mails.find(String(mail.id)));
        var m = mails.put(mail || {});
        if (!known && current)
            current.arrived(m);
        return {
            id: m.id,
            update: function (next) { mails.put(Object.assign({}, next, { id: m.id })); },
            close: function (why) { mails.end(m.id, why); }
        };
    }

    var actionListeners = [];
    var toastSerial = 0;
    var notify = Object.freeze({
        show: function (o) {
            var e = fromNotify(o);
            var id = o && o.id !== undefined && o.id !== null && String(o.id) !== "" ? String(o.id) : "toast-" + (++toastSerial);
            if (!e)
                return id;
            if (e.place !== MAIL) {
                if (current && (e.text || text(o.title)))
                    current.tell(e);
                return id;
            }
            showMail({
                id: id, subject: e.title, team: e.team, lines: e.text ? [e.text] : [],
                actions: e.actions.map(function (a) {
                    return { id: a.id, label: a.label, kind: a.id === "decline" ? "quiet" : null, confirm: a.id === "accept" ? "Accept for sure?" : "" };
                }),
                onAction: function (action) { actionListeners.slice().forEach(function (fn) { fn(id, action); }); }
            });
            return id;
        },
        dismiss: function (id) { mails.end(String(id)); },
        onAction: function (fn) {
            if (typeof fn !== "function")
                return function () { };
            actionListeners.push(fn);
            return function () { actionListeners = actionListeners.filter(function (x) { return x !== fn; }); };
        }
    });

    // Draws our rows and the opened room mail inside the game's own inbox. `view` is what is selected and scrolled.
    function buildDrawing(parts, view) {
        var h = Kit.h;
        var actionsKey = Symbol("f1m-inbox-actions");

        // A name or text of a player is no key of the game's texts.
        function plain(v) {
            return text(v).replace(/[\[\]]/g, "");
        }

        // For the texts the game's components translate themselves.
        function literal(v) {
            return Kit.model.gameText(plain(v));
        }

        function date(m) {
            var days = m.day === undefined ? 0 : Number(view.day()) - Number(m.day);
            return !(days > 0) ? "[TODAY]" : days === 1 ? "[YESTERDAY]" : parts.dates.daysMonthsWeeksYearsAgo_0DP(days);
        }

        function pad() {
            return parts.input.currentInputMethodIs(parts.inputs.InputMethod.Gamepad);
        }

        function row(m, state, scrollBar) {
            var on = m.id === view.selected;
            var ask = mails.open(m);
            var focused = on && pad() && state.mailListFocused;
            var modifiers = [scrollBar && "useScrollBar", on && "toggled", focused && "focused", ask && "mustRespond", m.read ? "read" : "unread"].filter(Boolean).join(" ");
            return h(parts.row, {
                key: "f1m-" + m.id, rootClassName: "Inbox_item f1m-inbox-row", modifiers: modifiers, focusable: !pad(), toggled: on, showInputIcon: focused,
                senderStaffID: m.team || -1, label: literal(m.from), sublabel: literal(m.subject), dateLabel: date(m),
                icon: "../../../img/icons/team.svg", stateIcon: ask ? "../../../img/icons/dilemma.svg" : undefined,
                onSelect: function () { view.select(m.id); }
            });
        }

        function said(label, value) {
            return h("div", { className: "InboxBody_responseText" },
                h("div", { className: "InboxBody_responseLabel" }, label),
                h("div", { className: "InboxBody_responseValue" }, value));
        }

        function strip(m) {
            var ask = mails.open(m);
            var must = ask ? " mustRespond" : "";
            return h("div", { className: "InboxContent_responseState" + must },
                h("div", { className: "InboxContent_responseLabel" + must }, parts.words.translate(ask ? "[MAIL_REQUIRES_RESPONSE]" : "[MAIL_RESPONSE_SENT]")),
                h(parts.icon, ask ? { rootClassName: "InboxContent_responseIcon mustRespond", src: "../../../img/icons/dilemma.svg" }
                    : { rootClassName: "InboxContent_responseIcon", src: "../../../img/icons/tickCircle.svg", modifiers: "colorIcon highlight" }));
        }

        function mail(m) {
            var ask = mails.open(m);
            var must = ask ? " mustRespond" : "";
            return h(parts.panel, { key: "f1m-" + m.id, rootClassName: "InboxContent_root Inbox_mailContent f1m-inbox-mail fadeIn" + must, focusableIfEmpty: false },
                h("div", { className: "InboxContent_banner" + must },
                    h("div", { className: "InboxContent_bannerInfo" + must },
                        h("div", { className: "InboxContent_senderImageContainer" + must },
                            h(parts.icon, { rootClassName: "InboxContent_senderIcon", src: "../../../img/icons/team.svg" })),
                        h("div", { className: "InboxContent_bannerTextBox" },
                            h("div", { className: "InboxContent_subjectLabel" }, plain(m.subject)),
                            h("div", { className: "InboxContent_senderLabel" }, plain(m.from)),
                            h("div", { className: "InboxContent_senderPositionLabel" }, "Multiplayer Career")),
                        h("div", { className: "InboxContent_rightSideContent" },
                            h("div", { className: "InboxContent_date" }, parts.words.translate(date(m)))),
                        ask || m.answer ? strip(m) : null)),
                h("div", { className: "InboxContent_bodyArea" },
                    h(parts.pane, {
                        focusable: false, rootClassName: "InboxBody_root", hasGlobalInput: true, modifiers: "outside",
                        upInput: parts.scroll.Global_Scroll_Pane_Up, downInput: parts.scroll.Global_Scroll_Pane_Down, inputIconName: parts.inputs.InputName.Thumb_Right_Axis_Y
                    },
                    h("div", { className: "InboxBody_section" },
                        h("div", { className: "InboxBodySectionSegment_text" }, m.lines.map(function (l, i) { return h("p", { key: "l" + i }, l); })),
                        m.error ? said("Not sent", m.error) : null,
                        m.answer ? said(parts.words.translate("[MAIL_YOUR_RESPONSE]"), m.answer) : null,
                        m.ended ? said("Closed", m.ended) : null))),
                h("div", { className: "InboxContent_footer" + (ask ? " paddingTop-16" : "") },
                    ask ? h("div", { className: "InboxActionsRoot_root" }, h("div", { className: "InboxActionsRoot_section" }, m.actions.map(function (a, i) {
                        return h(parts.button, {
                            key: a.id, manualFocusKey: i === 0 ? actionsKey : undefined, disabled: a.disabled || m.busy,
                            label: literal(m.armed === a.id ? a.confirm : a.label), onSelect: function () { mails.press(m.id, a.id); }
                        });
                    }))) : null));
        }

        // The career's rows as the game drew them; a click on one closes our mail first.
        function career(v) {
            var a = v.attributes || {};
            return Object.assign({}, v, {
                attributes: Object.assign({}, a, {
                    toggled: view.selected ? false : a.toggled,
                    onSelect: function (index) {
                        view.select(null);
                        return a.onSelect(index);
                    }
                })
            });
        }

        function change(vnode, name, attributes, children) {
            return Native.inside(vnode, name, function (v) {
                return Object.assign({}, v, { attributes: Object.assign({}, v.attributes, attributes(v.attributes || {})) }, children ? { children: children(v.children || []) } : null);
            });
        }

        function draw(stock, self) {
            var state = self.state;
            var ours = view.rows(self);
            if (!ours.length)
                return stock;
            var first = state.currentLowestVisibleIndex;
            var total = state.itemsSortFiltered.length;
            var out = change(stock, "Inbox_scrollPane", function (a) {
                return {
                    onWheel: function (e) {
                        var next = wheel(e.deltaY, ours.length, total, first, view.skip);
                        if (next === null)
                            return a.onWheel(e);
                        view.skip = next;
                        view.redraw();
                    }
                };
            });
            out = change(out, "Inbox_scrollPaneFDiv", function () { return {}; }, function (rows) {
                var bar = !!rows[0] && /useScrollBar/.test(String(rows[0].attributes.modifiers));
                var cut = rowsOf(ours, Array.prototype.slice.call(rows), first, view.skip);
                return cut.ours.map(function (m) { return row(m, state, bar); }).concat(cut.career.map(career));
            });
            out = change(out, "Inbox_markAllAsReadButton", function (a) {
                return {
                    onSelect: function () {
                        mails.readAll();
                        return a.onSelect();
                    }
                };
            });
            var m = view.selected && mails.find(view.selected);
            return !m ? out : change(out, "Inbox_hContent", function () { return {}; }, function (both) { return [both[0], mail(m)]; });
        }

        // The pad walks our rows too. While one of them is open the game must not get the keys: it would move on and mark
        // a career mail as read that nobody saw.
        function key(self, e) {
            var names = parts.inputs.InputName;
            var b = e.button;
            var state = self.state;
            if (!b || !(b.isPressed() || b.isDown()) || !pad() || !state.mailListFocused || state.isFilterBoxOpen)
                return false;
            var ours = view.rows(self);
            var at = ours.map(function (m) { return m.id; }).indexOf(view.selected);
            if (e.inputName === names.Up) {
                var top = state.itemsVisible.length === 0 || (state.currentLowestVisibleIndex === 0 && state.itemsVisible[0] === state.currentSelectedItemIndex);
                if (at < 0 && (!top || !ours.length))
                    return false;
                view.select(ours[at < 0 ? ours.length - 1 : Math.max(0, at - 1)].id);
                return true;
            }
            if (at < 0)
                return false;
            if (e.inputName === names.Down) {
                if (at + 1 < ours.length)
                    view.select(ours[at + 1].id);
                else if (state.itemsVisible.length) {
                    view.select(null);
                    self.onSelectMailItem(state.itemsVisible[0]);
                }
                return true;
            }
            if (e.inputName === names.Select && mails.open(mails.find(view.selected)))
                parts.focus.set(actionsKey, parts.focus.ChangeReason.Dropping);
            return e.inputName === names.Select || e.inputName === names.Thumb_Left_Press;
        }

        return { draw: draw, key: key };
    }

    function mount(std, store) {
        var stopped = false;
        var native = Native.create(std);
        var hub = !!(std.screen && std.screen.view === "TeamManagement");
        var kitOff = hub ? Kit.use(std) : null;
        var queue = createQueue();
        var parts = null;
        var service = null;
        var pages = [];
        var timer = null;
        var cleanup = [];
        var seen = {};
        var last = store.get();
        var tabWrap = null;
        var boxWrap = null;
        var owner = null;
        var words = Teams.model.words(std, function () { });

        function nameOf(team) {
            var state = store.get();
            return Teams.model.teamName(state && state.room && state.room.team_names, team, words);
        }

        function day() {
            return hub ? std.game.data.get(["Calendar"], "currentDay") : undefined;
        }

        var view = {
            selected: null,
            skip: 0,
            stock: null,
            context: null,
            day: day,
            redraw: function () {
                if (boxWrap && owner)
                    boxWrap.redraw();
            },
            // The game's filter is about career mail: with one set, the list is the game's alone.
            rows: function (self) {
                return self.getNumOfActiveFilters() > 0 ? [] : shown(mails.list(), day(), view.selected, mails.open);
            },
            select: function (id) {
                if (view.selected === id)
                    return;
                view.selected = id;
                if (id) {
                    var at = shown(mails.list(), day(), id, mails.open).map(function (m) { return m.id; }).indexOf(id);
                    view.skip = Math.max(Math.min(view.skip, at), at - ROWS + 1);
                    mails.read(id);
                }
                view.redraw();
            }
        };

        function pump() {
            if (stopped || timer || !service)
                return;
            var step = pages.length ? {} : queue.next(Date.now());
            if (!step)
                return;
            var wait = step.wait + 10;
            if (step.event)
                pages = pagesOf(step.event);
            if (pages.length) {
                var page = pages.shift();
                wait = page.ms + TOAST_OUT_MS;
                try {
                    service.show(page.title, STATUS[page.tone], "img/icons/" + page.icon + ".svg", undefined, Note.description(std, page.text), { duration: page.ms });
                } catch (x) {
                    pages = [];
                    std.log.warn("room inbox: the game's toast failed", x);
                    return;
                }
            }
            timer = std.after(wait, function () {
                timer = null;
                pump();
            });
        }

        function tell(e) {
            if (stopped || !e)
                return;
            if (e.place === MAIL && parts)
                return mails.tell(Object.assign({ day: day() }, e));
            queue.add(e.place === MAIL ? Object.assign({}, e, { place: NOTE, tone: "live", icon: "inbox" }) : e, Date.now());
            pump();
        }

        function arrived(m) {
            if (m.day === undefined && parts)
                m.day = day();
            if (!parts && m.actions.length)
                tell({ place: NOTE, group: "mail", title: m.subject, text: hub ? "" : "It waits in your inbox until after the session.", tone: "live", icon: "inbox" });
        }

        function readNotices(notices, first) {
            list(notices).slice().sort(function (a, b) { return a.at - b.at; }).forEach(function (n) {
                if (!n || seen[n.id])
                    return;
                seen[n.id] = true;
                var e = fromNotice(n, store.get(), hub);
                if (e && (!first || (e.place === MAIL && hub)))
                    tell(e);
            });
        }

        function redraw() {
            if (tabWrap)
                tabWrap.redraw();
            view.redraw();
        }

        function release() {
            if (owner)
                delete owner.handleInput;
            owner = null;
            view.selected = null;
            view.skip = 0;
        }

        // The game's inbox on screen: its keys go through ours first.
        function own(self, drawing) {
            if (owner === self)
                return;
            release();
            owner = self;
            view.stock = self.state.currentSelectedItemIndex;
            view.context = self.props.context;
            var stock = self.handleInput;
            self.handleInput = function (e) {
                try {
                    if (!stopped && drawing.key(self, e))
                        return true;
                } catch (x) {
                    std.log.error("room inbox: a key failed", x);
                    view.select(null);
                }
                return stock.call(self, e);
            };
        }

        function wrapInbox() {
            var drawing = buildDrawing(parts, view);
            boxWrap = native.wrap(INBOX, "Inbox", {
                inner: true,
                render: function (stock, at) {
                    own(at.self, drawing);
                    var index = at.self.state.currentSelectedItemIndex;
                    if (index !== view.stock || at.self.props.context !== view.context)
                        view.selected = null;
                    view.stock = index;
                    view.context = at.self.props.context;
                    return drawing.draw(stock, at.self);
                }
            });
            tabWrap = native.wrap("project/modules/inbox/InboxNavTab", "InboxNavTab", {
                render: function (stock, at) {
                    return Object.assign({}, stock, { attributes: badge(stock.attributes || {}, at.state, mails.counts()) });
                }
            });
            native.watchScreen(function (at) {
                if (at.name !== "Inbox")
                    release();
            });
        }

        function load() {
            var wanted = hub ? Object.keys(MODULES) : [];
            return Promise.all([std.game.require(SERVICE)].concat(wanted.map(function (k) { return std.game.require(MODULES[k][0]); }))).then(function (found) {
                if (stopped)
                    return;
                service = found[0] && typeof found[0].show === "function" ? found[0] : null;
                if (!hub)
                    return;
                if (!wanted.every(function (k, i) { return found[i + 1] && found[i + 1][MODULES[k][1]]; })) {
                    std.log.warn("room inbox: the game's inbox is not the one we know, room mail shows as toasts");
                    return;
                }
                parts = {};
                wanted.forEach(function (k, i) { parts[k] = WHOLE.indexOf(k) < 0 ? found[i + 1][MODULES[k][1]] : found[i + 1]; });
                wrapInbox();
            });
        }

        current = { tell: tell, arrived: arrived };
        cleanup.push(mails.onChange(redraw));
        load().then(null, function (e) { std.log.error("room inbox: " + e); }).then(function () {
            if (stopped)
                return;
            readNotices((store.get() || {}).notices, true);
            mails.list().forEach(arrived);
            cleanup.push(store.watch(function (s) { return s && s.notices; }, function (notices) { readNotices(notices, false); }));
            cleanup.push(store.watch(function (s) { return s && s.live && s.live.members; }, function (members) {
                if (!members)
                    return;
                var now = store.get();
                happened(last, now, nameOf, hub).forEach(tell);
                last = now;
            }));
        });

        return function () {
            if (stopped)
                return;
            stopped = true;
            current = null;
            cleanup.forEach(function (fn) { fn(); });
            if (timer)
                timer.remove();
            queue.clear();
            release();
            native.remove();
            mails.clear();
            if (kitOff)
                kitOff();
        };
    }

    return {
        id: "inbox",
        covers: ["toasts"],
        model: {
            KINDS: KINDS, fromNotice: fromNotice, fromNotify: fromNotify, changes: changes, happened: happened, createQueue: createQueue,
            createMails: createMails, badge: badge, shown: shown, rowsOf: rowsOf, wheel: wheel, noteTitle: noteTitle, noteText: noteText, noteMs: noteMs, toastOf: toastOf, pagesOf: pagesOf, names: names
        },
        showMail: showMail,
        notify: notify,
        mount: mount
    };
});

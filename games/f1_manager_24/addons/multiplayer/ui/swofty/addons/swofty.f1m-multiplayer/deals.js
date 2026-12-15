define([], function () {
    "use strict";

    var OFFER = "deals.offer";
    var EXPIRED = "deals.expired";
    var KINDS = {
        loan: "Driver loan",
        reserve_loan: "Reserve loan",
        swap: "Driver swap",
        design: "Design copy",
        engine_supply: "Engine supply",
        hire: "Hire"
    };
    var ANSWERS = { accept: "deals.accept", decline: "deals.decline" };
    var PREFIX = "deal-";

    function kindLabel(kind) {
        return KINDS[kind] || String(kind || "Deal");
    }

    function latestById(topics) {
        var last = {};
        var ordered = (Array.isArray(topics) ? topics : []).map(function (t, i) { return { t: t, i: i }; });
        ordered.sort(function (a, b) {
            var x = a.t && typeof a.t.at === "number" ? a.t.at : 0;
            var y = b.t && typeof b.t.at === "number" ? b.t.at : 0;
            return x === y ? a.i - b.i : x - y;
        });
        ordered.map(function (o) { return o.t; }).forEach(function (t) {
            if (!t || typeof t.topic !== "string" || t.topic.indexOf("deals.") !== 0) return;
            if (!t.body || t.body.id === undefined || t.body.id === null) return;
            last[String(t.body.id)] = t;
        });
        return last;
    }

    function incoming(topics, me) {
        var last = latestById(topics);
        return Object.keys(last).map(function (k) { return last[k]; }).filter(function (t) {
            var b = t.body;
            return t.topic === OFFER && b.status === "offered" && b.by !== me && (b.from === me || b.to === me);
        }).map(function (t) {
            var b = t.body;
            return { id: b.id, kind: b.kind, from: b.from, to: b.to, by: b.by, note: b.note || "" };
        });
    }

    function expiries(topics, me) {
        var out = [];
        var seen = {};
        (Array.isArray(topics) ? topics : []).forEach(function (t) {
            if (!t || t.topic !== EXPIRED || !t.body || t.body.id === undefined) return;
            var b = t.body;
            if (b.from !== me && b.to !== me) return;
            var key = String(b.id);
            if (seen[key]) return;
            seen[key] = true;
            out.push({ id: b.id, kind: b.kind, note: b.note || "" });
        });
        return out;
    }

    function progress(topics, me, names) {
        var last = latestById(topics);
        var rows = [];
        Object.keys(last).forEach(function (k) {
            var b = last[k].body;
            if (b.from !== me && b.to !== me) return;
            var other = b.from === me ? b.to : b.from;
            var name = (names && names[other]) || other;
            if (b.status === "offered" && b.by === me) rows.push({
                key: "sent-" + k,
                title: "Offer sent",
                body: "Waiting for " + name + " to answer: " + kindLabel(b.kind)
            });
            if (b.status === "ready") rows.push({
                key: "agreed-" + k,
                title: "Agreed",
                body: kindLabel(b.kind) + " with " + name + ", waiting for the host to apply it"
            });
        });
        return rows;
    }

    function answer(act, id) {
        var topic = ANSWERS[act];
        if (!topic) return null;
        return { topic: topic, body: { id: id } };
    }

    function notice(item) {
        return {
            id: PREFIX + item.id,
            kind: "offer",
            title: kindLabel(item.kind) + " offer",
            body: item.note,
            ttl_ms: 0,
            actions: [{ id: "accept", label: "Accept" }, { id: "decline", label: "Decline" }]
        };
    }

    function createOffers(options) {
        var notify = options.notify;
        var send = options.send;
        var shown = {};
        var expiredShown = {};
        var progressShown = {};

        function dealId(id) {
            return typeof id === "string" && id.indexOf(PREFIX) === 0 ? id.slice(PREFIX.length) : null;
        }

        if (notify && typeof notify.onAction === "function") {
            notify.onAction(function (id, actionId) {
                var deal = dealId(id);
                if (deal === null) return;
                var m = answer(actionId, Number(deal));
                if (m) send(m);
                if (notify.dismiss) notify.dismiss(id);
            });
        }

        return {
            sync: function (items) {
                var now = {};
                items.forEach(function (item) {
                    var key = String(item.id);
                    now[key] = true;
                    if (!shown[key] && notify && typeof notify.show === "function") notify.show(notice(item));
                });
                Object.keys(shown).forEach(function (key) {
                    if (!now[key] && notify && typeof notify.dismiss === "function") notify.dismiss(PREFIX + key);
                });
                shown = now;
            },
            expired: function (topics, me) {
                expiries(topics, me).forEach(function (item) {
                    var key = "expired-" + String(item.id);
                    if (expiredShown[key]) return;
                    expiredShown[key] = true;
                    if (notify && typeof notify.show === "function") notify.show({
                        id: key,
                        kind: "offer",
                        title: kindLabel(item.kind) + " offer expired",
                        body: "Nobody answered it in time.",
                        ttl_ms: 9000
                    });
                });
            },
            progress: function (rows) {
                rows.forEach(function (row) {
                    if (progressShown[row.key]) return;
                    progressShown[row.key] = true;
                    if (notify && typeof notify.show === "function") notify.show({
                        id: "progress-" + row.key,
                        kind: "offer",
                        title: row.title,
                        body: row.body,
                        ttl_ms: 9000
                    });
                });
            },
            answer: function (act, id) {
                var m = answer(act, id);
                if (m) send(m);
            }
        };
    }

    function panel(h, button, items, onAnswer) {
        if (!items.length) return null;
        return h("div", { className: "f1m-mp-offers" }, items.map(function (item) {
            return h("div", { key: "deal-" + item.id, className: "f1m-mp-offer" },
                h("div", { className: "f1m-mp-offer-title" }, kindLabel(item.kind).toUpperCase() + " OFFER"),
                item.note ? h("div", { className: "f1m-mp-offer-text" }, item.note) : null,
                h("div", { className: "f1m-mp-row" },
                    button(h, "ACCEPT", function () { onAnswer("accept", item.id); }, {}),
                    button(h, "DECLINE", function () { onAnswer("decline", item.id); }, { light: true })));
        }));
    }

    return {
        kindLabel: kindLabel,
        incoming: incoming,
        expiries: expiries,
        progress: progress,
        answer: answer,
        notice: notice,
        createOffers: createOffers,
        panel: panel
    };
});
